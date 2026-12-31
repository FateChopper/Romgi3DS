use super::*;
use std::{
    collections::{HashMap, HashSet},
    fs::OpenOptions,
    io::Read,
    sync::atomic::AtomicBool,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const MAX_GAME: u64 = 128 * 1024 * 1024 * 1024;
const MAX_QUEUE_BYTES: usize = 64 * 1024 * 1024;
const PARALLEL: usize = 2;
const CONNECT: &str = "Connect TorBox in Settings before downloading.";
const UNKNOWN_PACK_STATUS: &str = "Check TorBox. Pack status unknown.";
const UNSAVED_TIMEOUT: &str = "Timeout not saved. May retry on restart.";
const UNSAVED_PAUSE: &str = "Pause not saved. May resume on restart.";

fn component(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || " ._()-+[]'".contains(*c))
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_owned()
}

fn blocked(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit('.').next().unwrap_or("");
    matches!(
        extension,
        "torrent"
            | "rap"
            | "rif"
            | "zrif"
            | "key"
            | "keys"
            | "dkey"
            | "txt"
            | "lic"
            | "license"
            | "exe"
            | "apk"
            | "dll"
            | "sh"
            | "bat"
            | "cmd"
            | "html"
            | "js"
    ) || name.contains("/zrif")
        || name.contains("/raps/")
}

pub(super) fn valid_filename(file: &str) -> Option<String> {
    if file.contains(['/', '\\']) || file.contains("..") || file.chars().any(char::is_control) {
        return None;
    }
    let name = component(file);
    // The sanitized leaf must pass the same checks after a queue restore.
    (!name.is_empty() && name.len() <= 220 && !name.contains("..") && !blocked(&name))
        .then_some(name)
}

impl Job {
    pub(crate) fn stop_unsaved(&self) -> bool {
        matches!(
            (self.state, self.error.as_str()),
            (State::Paused, UNSAVED_PAUSE) | (State::Failed, UNSAVED_TIMEOUT)
        )
    }

    fn pause(&mut self) {
        self.state = State::Paused;
        self.error = UNSAVED_PAUSE.into();
    }

    pub(crate) fn cache_miss(&self) -> bool {
        self.state == State::Failed
            && matches!(
                self.error.as_str(),
                torbox::NOT_CACHED | UNKNOWN_PACK_STATUS
            )
            && !self.link.allow_uncached
            && matches!(self.link.target, Some(Target::Catalog { .. }))
    }

    pub(crate) fn retry_hint(&self) -> &'static str {
        if self.error == UNKNOWN_PACK_STATUS {
            "Check TorBox   •   Choose how to retry"
        } else {
            "Not cached   •   Choose how to retry"
        }
    }

    pub(crate) fn can_retry_miss(&self, link: &Link) -> bool {
        self.cache_miss() && self.same_download(link) && self.link.size == link.size
    }

    pub(crate) fn same_download(&self, link: &Link) -> bool {
        // A 4TU package can be updated in place at its original URL.
        if self.link.url == link.url
            && self.link.target == link.target
            && self.link.sha256 == link.sha256
        {
            // My files resolves an exact remote name, IDs and byte size.
            // A new reviewed size is a different selection: keep the old
            // private job, but don't block a fresh one. Other direct and catalog
            // downloads retain their existing deduplication semantics.
            return !matches!(self.link.target, Some(Target::Cloud { .. }))
                || self.link.size == link.size;
        }
        // A fresh exact selection may replace an ambiguous *incomplete*
        // legacy job without discarding its partial. But do not re-download
        // an existing complete legacy file with the same IDs, destination and size.
        self.state == State::Complete
            && self.link.filename == link.filename
            && self.link.size == link.size
            && matches!(
                (&self.link.target, &link.target),
                (
                    Some(Target::Cloud { torrent: old_torrent, file: old_file, remote_name: None }),
                    Some(Target::Cloud { torrent, file, remote_name: Some(_) })
                ) if old_torrent == torrent && old_file == file
            )
    }

    // My files can contain arbitrary account documents. Only catalog games
    // with an identifiable system and a supported ROM, image or archive can
    // leave private storage here. Android resolves the exact system aliases.
    fn rom_candidate(&self) -> bool {
        // Match RomFolders.Rules.key. Narrow the accepted alphabet before
        // deriving the source folder. Removing punctuation from arbitrary
        // catalog input could accidentally turn an invalid ID into a system.
        let platform = self.game.platform.trim_matches(' ');
        if matches!(self.link.target, Some(Target::Cloud { .. }))
            || platform.len() > 128
            || !platform
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !platform
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
            || matches!(
                platform.to_ascii_lowercase().as_str(),
                "other" | "unknown" | "torbox"
            )
        {
            return false;
        }
        let Some((_, ext)) = self.link.filename.rsplit_once('.') else {
            return false;
        };
        const FORMATS: &[&str] = &[
            "zip", "7z", "rar", "gz", "xz", "tar", "bz2", "zst", "iso", "chd", "cue", "bin", "img",
            "ccd", "gdi", "cdi", "mdf", "m3u", "nes", "unf", "unif", "fds", "sfc", "smc", "bs",
            "n64", "z64", "v64", "ndd", "gb", "gbc", "gba", "sgb", "nds", "dsi", "3ds", "3dsx",
            "cci", "cia", "cxi", "gcm", "gcz", "rvz", "wbfs", "wad", "wia", "wua", "wud", "wux",
            "rpx", "nro", "nsp", "nsz", "xci", "xcz", "nca", "vb", "sms", "sg", "gg", "md", "smd",
            "gen", "32x", "pce", "sgx", "cso", "zso", "pbp", "pkg", "vpk", "psx", "psf", "elf",
            "rom", "neo", "ngp", "ngc", "ws", "wsc", "col", "a26", "a52", "a78", "j64", "jag",
            "lnx", "atr", "d64", "g64", "adf", "adz", "ipf", "lha", "dsk", "tap", "tzx", "z80",
            "min", "3dz", "srl", "xiso", "nso", "hdf", "cas", "xex", "xdf", "d88", "hdm", "nrg",
            "int",
        ];
        FORMATS.contains(&ext.to_ascii_lowercase().as_str())
    }

    pub(crate) fn can_file(&self) -> bool {
        self.state == State::Complete
            && self.total > 0
            && self.done == self.total
            && self.rom_candidate()
    }
}

fn legacy_cloud_selection(link: &Link) -> bool {
    matches!(
        link.target,
        Some(Target::Cloud {
            remote_name: None,
            ..
        })
    )
}

/// A durable job has either a public HTTPS URL or a stable TorBox reference.
/// Never accept both, even when reloading an existing queue.
pub(crate) fn validated(mut link: Link) -> Option<Link> {
    if link.allow_uncached && !matches!(link.target, Some(Target::Catalog { .. })) {
        return None;
    }
    if link.size > MAX_GAME {
        return None;
    }
    if let Some(hash) = &mut link.sha256 {
        if link.target.is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        hash.make_ascii_lowercase();
    }
    if let Some(target) = &mut link.target {
        if !link.url.is_empty() || link.size == 0 {
            return None;
        }
        if let Target::Catalog { hash, path } = target {
            if hash.len() != 40
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                || path.len() > 4096
                || path.contains(['\\', ':', '?'])
                || path.chars().any(char::is_control)
                || path.split('/').any(|part| matches!(part, "" | "." | ".."))
                || blocked(path)
            {
                return None;
            }
            hash.make_ascii_lowercase();
            link.filename = path.rsplit('/').next()?.to_owned();
        } else if let Target::Cloud { remote_name, .. } = target {
            // Old records contain only the sanitized leaf; preserve them but
            // never infer that it was the exact remote name. For new records,
            // bind the displayed name and local destination to that exact leaf.
            let local = if let Some(name) = remote_name {
                if *name != link.name {
                    return None;
                }
                torbox::valid_cloud_name(name)?
            } else {
                if !link.name.is_empty() && link.name != link.filename {
                    return None;
                }
                valid_filename(&link.filename)?
            };
            if local != link.filename {
                return None;
            }
        }
    } else {
        let url = https(&link.url)?;
        if blocked(url.path()) {
            return None;
        }
        if link.filename.is_empty() {
            link.filename = url.path_segments()?.next_back()?.to_owned();
        }
        link.url = url.into();
    }
    link.filename = valid_filename(&link.filename)?;
    if link.name.is_empty() {
        link.name = link.filename.clone();
    }
    Some(link)
}

fn destination(root: &Path, job: &Job) -> PathBuf {
    let platform = component(&job.game.platform);
    let platform = if platform.is_empty() || platform.len() > 128 {
        "other"
    } else {
        &platform
    };
    root.join("Roms")
        .join(platform)
        .join(job.id.to_string())
        .join(&job.link.filename)
}

fn partial(path: &Path) -> PathBuf {
    path.with_file_name(".romgi-part")
}
fn validator(path: &Path) -> PathBuf {
    path.with_file_name(".romgi-range")
}
fn clear_partial(path: &Path) {
    let _ = fs::remove_file(partial(path));
    let _ = fs::remove_file(validator(path));
}

// Never publish a ledger the next launch cannot read. Limit the existing
// serialization pass itself so an oversized add cannot allocate a second copy.
fn save_queue(root: &Path, jobs: &[Job], limit: usize) -> io::Result<()> {
    struct Bounded {
        bytes: Vec<u8>,
        limit: usize,
    }
    impl Write for Bounded {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > self.limit - self.bytes.len() {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            self.bytes.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut data = Bounded {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut data, jobs)?;
    save(&root.join("queue.json"), &data.bytes)
}

fn restore(root: &Path) -> io::Result<Vec<Job>> {
    let file = match File::open(root.join("queue.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    // A valid JSON prefix at the read limit must not hide an oversized file.
    if file.metadata()?.len() > MAX_QUEUE_BYTES as u64 {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    // serde_json reads individual bytes from a reader. Buffer the bounded
    // stream so restoring a large library doesn't issue a syscall per byte.
    let mut jobs: Vec<Job> =
        serde_json::from_reader(io::BufReader::new(file.take(MAX_QUEUE_BYTES as u64)))?;
    let mut ids = HashSet::with_capacity(jobs.len());
    for job in &mut jobs {
        // Active workers, completion messages and output folders share this ID.
        if !ids.insert(job.id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Duplicate job ID",
            ));
        }
        // Never trust a previously serialized path. Reconstruct under the active root.
        job.link = validated(std::mem::take(&mut job.link))
            .ok_or_else(|| io::Error::other("Invalid saved link"))?;
        // Through 0.5.25 a lookup after a successful add could return the
        // same error as a rejected add. Keep the original retry mode.
        if job.state == State::Failed
            && job.link.target.is_some()
            && job.error == "Not in the TorBox cache. Nothing was added."
        {
            job.error = UNKNOWN_PACK_STATUS.into();
        }
        job.path = destination(root, job);
        // Use the catalog size for both completed and partial files. A stale
        // smaller total otherwise makes transfer() discard a valid resume offset.
        if job.link.size > 0 {
            job.total = job.link.size;
        }
        if let Ok(meta) = job.path.metadata() {
            if meta.is_file() && meta.len() > 0 && (job.total == 0 || meta.len() == job.total) {
                job.state = State::Complete;
                job.done = meta.len();
                job.total = meta.len();
                job.error.clear();
                continue;
            }
        }
        job.done = partial(&job.path)
            .metadata()
            .map(|m| m.len())
            .unwrap_or_default();
        // Old cloud jobs have no exact-name provenance. A complete private
        // file was reconciled above; leave all incomplete bytes and their
        // validator untouched, but require a new explicit selection.
        if legacy_cloud_selection(&job.link) {
            job.state = State::Failed;
            job.error = torbox::LEGACY_CLOUD.into();
            continue;
        }
        match job.state {
            State::Downloading => job.state = State::Queued,
            State::Complete => {
                job.state = State::Failed;
                job.error = "Saved file is missing or incomplete.".into();
            }
            _ => {}
        }
    }
    Ok(jobs)
}

struct Slot {
    stopped: Arc<AtomicBool>,
    path: PathBuf,
}

/// One owner of the ledger. Only this worker publishes finished files, so
/// cancel/pause racing with the last packet cannot create a ghost library entry.
struct Queue {
    root: PathBuf,
    jobs: Vec<Job>,
    active: HashMap<u64, Slot>,
    tx: Sender<Notice>,
    replies: Sender<Action>,
    http: ureq::Agent,
    keys: Keys,
    filing_selection: Option<u64>,
    copying: Option<u64>,
}

pub(super) fn run(
    root: PathBuf,
    actions: Receiver<Action>,
    tx: Sender<Notice>,
    replies: Sender<Action>,
    keys: Keys,
) {
    let Ok(jobs) = fs::create_dir_all(&root).and_then(|_| restore(&root)) else {
        let _ = tx.send(Notice::QueueUnavailable);
        return;
    };
    let mut queue = Queue {
        root,
        jobs,
        active: HashMap::new(),
        tx,
        replies,
        http: http(),
        keys,
        filing_selection: None,
        copying: None,
    };
    dispatch(&mut queue, actions);
}

enum Change<'a> {
    Update,
    Add,
    Retry(&'a Job),
}

fn dispatch(queue: &mut Queue, actions: Receiver<Action>) {
    queue.publish(Change::Update);
    for action in actions {
        let mut change = Change::Update;
        match action {
            Action::Disconnect => queue.pause_torbox(),
            Action::SetFiling(selection) => {
                if queue.filing_selection != selection {
                    queue.copying = None;
                    queue.filing_selection = selection;
                }
                for job in &mut queue.jobs {
                    if job.state == State::Complete {
                        // Never backfill the old Library into a newly chosen
                        // tree. Only recover copies bound to this same grant.
                        if job.filing.is_some() && (job.filing != selection || !job.can_file()) {
                            job.filing = None;
                        }
                    } else if matches!(job.state, State::Queued | State::Downloading) {
                        job.filing = selection.filter(|_| job.rom_candidate());
                    } else {
                        job.filing = None;
                    }
                }
            }
            Action::RequestFiling(id, selection) => {
                let Some(job) = queue.jobs.iter_mut().find(|job| job.id == id) else {
                    continue;
                };
                if Some(selection) != queue.filing_selection
                    || job.filing.is_some()
                    || !job.can_file()
                {
                    continue;
                }
                job.filing = Some(selection);
            }
            Action::FilingFinished(id, selection, saved) => {
                if Some(selection) != queue.filing_selection || queue.copying != Some(id) {
                    continue;
                }
                queue.copying = None;
                if let Some(job) = queue.jobs.iter_mut().find(|job| job.id == id) {
                    // Failures require explicit retry. The private download
                    // remains a complete, exportable Library item either way.
                    job.filing = None;
                    if !saved {
                        let _ = queue.tx.send(Notice::Status(
                            "ROM copy not saved. Retry from Library.".into(),
                        ));
                    }
                }
            }
            Action::Stop => {
                for slot in queue.active.values() {
                    slot.stopped.store(true, Ordering::Release);
                }
                return;
            }
            Action::Caching(id, progress) => {
                if queue
                    .jobs
                    .iter()
                    .any(|job| job.id == id && job.state == State::Downloading)
                {
                    let _ = queue.tx.send(Notice::Caching(id, progress));
                }
                continue;
            }
            Action::Progress(id, done, total) => {
                if let Some(job) = queue
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && j.state == State::Downloading)
                {
                    job.done = done;
                    job.total = total;
                    let _ = queue.tx.send(Notice::Progress(id, done, total));
                }
                continue;
            }
            Action::Add(game, link) => {
                let Some(link) = validated(*link) else {
                    let _ = queue.tx.send(Notice::Status(
                        "This download link is invalid or unsupported.".into(),
                    ));
                    continue;
                };
                if legacy_cloud_selection(&link) {
                    let _ = queue.tx.send(Notice::Status(torbox::LEGACY_CLOUD.into()));
                    continue;
                }
                if link.target.is_some() && !queue.connected() {
                    let _ = queue.tx.send(Notice::Status(CONNECT.into()));
                    continue;
                }
                if let Some(job) = queue.jobs.iter_mut().find(|j| j.same_download(&link)) {
                    // A reviewed retry keeps the original destination and any
                    // partial bytes. Never upgrade another or an active job.
                    if job.can_retry_miss(&link) {
                        let previous = job.clone();
                        job.link.allow_uncached = link.allow_uncached;
                        job.state = State::Queued;
                        job.error.clear();
                        job.filing = queue.filing_selection.filter(|_| job.rom_candidate());
                        queue.publish(Change::Retry(&previous));
                        continue;
                    }
                    let _ = queue
                        .tx
                        .send(Notice::Status("Already in Downloads or Library.".into()));
                    continue;
                }
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                let Some(next) = queue
                    .jobs
                    .iter()
                    .map(|j| j.id)
                    .chain(queue.active.keys().copied())
                    .max()
                    .unwrap_or_default()
                    .checked_add(1)
                else {
                    let _ = queue
                        .tx
                        .send(Notice::Status("No download IDs available.".into()));
                    continue;
                };
                let mut job = Job {
                    id: next.max(now),
                    game,
                    total: link.size,
                    link,
                    done: 0,
                    state: State::Queued,
                    error: String::new(),
                    filing: None,
                    path: PathBuf::new(),
                };
                job.path = destination(&queue.root, &job);
                job.filing = queue.filing_selection.filter(|_| job.rom_candidate());
                queue.jobs.push(job);
                change = Change::Add;
            }
            Action::Pause(id) => {
                if let Some(job) = queue
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && matches!(j.state, State::Queued | State::Downloading))
                {
                    job.pause();
                    if let Some(slot) = queue.active.get(&id) {
                        slot.stopped.store(true, Ordering::Release);
                    }
                }
            }
            Action::Resume(id) => {
                let connected = queue.connected();
                if let Some(job) = queue
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && matches!(j.state, State::Paused | State::Failed))
                {
                    if legacy_cloud_selection(&job.link) {
                        let _ = queue.tx.send(Notice::Status(torbox::LEGACY_CLOUD.into()));
                        continue;
                    }
                    if job.link.target.is_some() && !connected {
                        let _ = queue.tx.send(Notice::Status(CONNECT.into()));
                        continue;
                    }
                    // A failed Resume must not hide a restart warning.
                    let previous = job.stop_unsaved().then(|| job.clone());
                    job.state = State::Queued;
                    job.filing = queue.filing_selection.filter(|_| job.rom_candidate());
                    job.error.clear();
                    if let Some(previous) = previous {
                        queue.publish(Change::Retry(&previous));
                        continue;
                    }
                }
            }
            Action::Cancel(id, request) => {
                if let Some(index) = queue
                    .jobs
                    .iter()
                    .position(|j| j.id == id && j.state != State::Complete)
                {
                    let job = queue.jobs.remove(index);
                    // A cancellation must be durable before destroying data.
                    // If the ledger cannot be saved, keep both the job and its
                    // partial file so the user can try again after fixing storage.
                    if queue.persist().is_err() {
                        queue.jobs.insert(index, job);
                        let _ = queue.tx.send(Notice::CancelFailed(id, request));
                        continue;
                    }
                    if let Some(slot) = queue.active.get(&id) {
                        slot.stopped.store(true, Ordering::Release);
                    }
                    clear_partial(&job.path);
                }
            }
            Action::Finished(id, result) => queue.finish(id, result),
        }
        queue.publish(change);
    }
}

impl Queue {
    // A pause or idle timeout can leave a Downloading record on disk.
    // Save the durable result. Keep the restart warning in memory only
    // until a write succeeds, including cancellation of an unrelated job.
    fn persist(&mut self) -> io::Result<()> {
        let mut pending = Vec::new();
        for (index, job) in self.jobs.iter_mut().enumerate() {
            if job.stop_unsaved() {
                let durable = if job.state == State::Paused {
                    String::new()
                } else {
                    torbox::FETCH_TIMEOUT.into()
                };
                pending.push((index, std::mem::replace(&mut job.error, durable)));
            }
        }
        let result = save_queue(&self.root, &self.jobs, MAX_QUEUE_BYTES);
        if result.is_err() {
            for (index, warning) in pending {
                self.jobs[index].error = warning;
            }
        }
        result
    }

    fn connected(&self) -> bool {
        self.keys.read().is_ok_and(|key| key.is_some())
    }

    fn pause_torbox(&mut self) {
        for job in &mut self.jobs {
            if job.link.target.is_some() && matches!(job.state, State::Queued | State::Downloading)
            {
                job.pause();
                if let Some(slot) = self.active.get(&job.id) {
                    slot.stopped.store(true, Ordering::Release);
                }
            }
        }
    }

    fn finish(&mut self, id: u64, result: Result<u64, &'static str>) {
        let Some(slot) = self.active.remove(&id) else {
            return;
        };
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else {
            clear_partial(&slot.path);
            return;
        };
        let tmp = partial(&job.path);
        job.done = tmp.metadata().map(|m| m.len()).unwrap_or_default();
        if job.state != State::Downloading {
            return;
        }
        let published = result.and_then(|size| {
            if job.path.exists() || job.done != size {
                return Err("File conflict. Check the download folder.");
            }
            fs::rename(&tmp, &job.path).map_err(|_| "Couldn't save the file.")?;
            let _ = fs::remove_file(validator(&job.path));
            Ok(size)
        });
        match published {
            Ok(size) => {
                job.state = State::Complete;
                job.total = size;
            }
            Err(e) => {
                job.state = State::Failed;
                job.error = if e == torbox::FETCH_TIMEOUT {
                    UNSAVED_TIMEOUT.into()
                } else {
                    e.into()
                };
            }
        }
    }

    fn publish(&mut self, change: Change<'_>) {
        if !self.connected() {
            self.pause_torbox();
        }
        let mut start = Vec::new();
        for (index, job) in self.jobs.iter_mut().enumerate() {
            if self.active.len() + start.len() >= PARALLEL {
                break;
            }
            if job.state == State::Queued && !self.active.contains_key(&job.id) {
                job.state = State::Downloading;
                start.push(index);
            }
        }
        if let Err(error) = self.persist() {
            // A new job can still be queued when all slots are occupied.
            // Don't let a later update start an addition we failed to save.
            if matches!(change, Change::Add) {
                self.jobs.pop();
            }
            let message = if error.kind() == io::ErrorKind::FileTooLarge {
                "Download queue full. Remove pending items to free space."
            } else {
                "Can't save the queue. Check free space."
            };
            for index in start.drain(..) {
                if let Some(j) = self.jobs.get_mut(index) {
                    j.state = State::Failed;
                    j.error = message.into();
                }
            }
            // A later unrelated save must not silently activate a retry
            // whose fetch permission could not be recorded.
            if let Change::Retry(previous) = change {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == previous.id) {
                    job.clone_from(previous);
                }
            }
            // A request we could not persist must not disable explicit retry.
            for job in &mut self.jobs {
                if job.state == State::Complete && self.copying != Some(job.id) {
                    job.filing = None;
                }
            }
            let _ = self.tx.send(Notice::Status(message.into()));
        } else {
            self.offer_filing();
        }
        let _ = self.tx.send(Notice::Jobs(self.jobs.clone()));
        for index in start {
            let job = self.jobs[index].clone();
            let tx = self.replies.clone();
            let stopped = Arc::new(AtomicBool::new(false));
            let http = self.http.clone();
            let keys = self.keys.clone();
            self.active.insert(
                job.id,
                Slot {
                    stopped: stopped.clone(),
                    path: job.path.clone(),
                },
            );
            thread::spawn(move || {
                let result = download(&http, &job, &stopped, &tx, &keys);
                let _ = tx.send(Action::Finished(job.id, result));
            });
        }
    }

    // Only the queue worker issues copy requests, one at a time, after
    // persisting the intent. If killed after the provider publishes a file,
    // Android checks the existing bytes before acknowledging the retry.
    fn offer_filing(&mut self) {
        let Some(selection_id) = self.filing_selection else {
            return;
        };
        if self.copying.is_some() {
            return;
        }
        if let Some(job) = self
            .jobs
            .iter()
            .find(|job| job.filing == Some(selection_id) && job.can_file())
        {
            self.copying = Some(job.id);
            let _ = self.tx.send(Notice::FileRom(Filing {
                id: job.id,
                selection_id,
                source: job.export_source(),
                folder: component(&job.game.platform),
            }));
        }
    }
}

// Resolve on each attempt, including a retry after process death. The token and
// short-lived signed URL never enter the Job, events, or queue.json.
fn download(
    agent: &ureq::Agent,
    job: &Job,
    stopped: &AtomicBool,
    tx: &Sender<Action>,
    keys: &Keys,
) -> Result<u64, &'static str> {
    if job.link.target.is_none() {
        return transfer(agent, job, &job.link.url, stopped, tx);
    }
    if stopped.load(Ordering::Acquire) {
        return Err("Paused");
    }
    let key = keys.read().ok().and_then(|k| k.clone()).ok_or(CONNECT)?;
    let cancelled =
        || stopped.load(Ordering::Acquire) || !keys.read().is_ok_and(|k| k.as_ref() == Some(&key));
    let url = torbox::resolve(
        &key,
        &job.link,
        |progress| {
            let _ = tx.send(Action::Caching(job.id, progress));
        },
        cancelled,
    )?;
    if cancelled() {
        return Err("Paused");
    }
    drop(key);
    let url = https(&url)
        .filter(|u| !blocked(u.path()))
        .ok_or("Invalid TorBox file link.")?;
    transfer(&http(), job, url.as_str(), stopped, tx)
}

fn range_total(header: &str, start: u64) -> Option<u64> {
    let (interval, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (left, right) = interval.split_once('-')?;
    let total = total.parse::<u64>().ok()?;
    (left.parse().ok() == Some(start)
        && right.parse::<u64>().ok()?.checked_add(1)? == total
        && total > start)
        .then_some(total)
}

// Never persist arbitrary CDN header content (for instance a signed URL
// reflected in an ETag). Keep conventional hex tags or HTTP dates only.
fn cloud_validator<'a>(tag: &'a str, date: &'a str, url: &str) -> &'a str {
    if let Some(id) = tag.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        if (8..=128).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && !url.contains(id)
        {
            return tag;
        }
    }
    let pattern = b"aaa, 00 aaa 0000 00:00:00 GMT";
    if date.len() == pattern.len()
        && date
            .bytes()
            .zip(pattern)
            .all(|(byte, pattern)| match pattern {
                b'a' => byte.is_ascii_alphabetic(),
                b'0' => byte.is_ascii_digit(),
                _ => byte == *pattern,
            })
    {
        return date;
    }
    ""
}

fn transfer(
    http: &ureq::Agent,
    job: &Job,
    url: &str,
    stopped: &AtomicBool,
    tx: &Sender<Action>,
) -> Result<u64, &'static str> {
    let path = &job.path;
    let tmp = partial(path);
    let tag_path = validator(path);
    fs::create_dir_all(path.parent().ok_or("Invalid folder.")?)
        .map_err(|_| "Can't create the download folder.")?;
    let mut offset = tmp.metadata().map(|m| m.len()).unwrap_or_default();
    let previous = fs::read_to_string(&tag_path).unwrap_or_default();
    if previous.is_empty() || (job.total != 0 && offset >= job.total) {
        offset = 0;
    }
    let mut req = http.get(url).header("Accept-Encoding", "identity");
    if offset > 0 {
        req = req
            .header("Range", format!("bytes={offset}-"))
            .header("If-Range", &previous);
    }
    if stopped.load(Ordering::Acquire) {
        return Err("Paused");
    }
    let response = req.call().map_err(|err| {
        if offset > 0 && matches!(err, ureq::Error::StatusCode(416)) {
            let _ = fs::remove_file(&tag_path);
            "Server rejected the range. Resume to restart."
        } else {
            "Download failed. Check the connection or source."
        }
    })?;
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let mime = header("Content-Type").to_ascii_lowercase();
    if mime.starts_with("text/")
        || mime.starts_with("application/json")
        || !matches!(header("Content-Encoding"), "" | "identity")
    {
        return Err("The server didn't return a game file.");
    }
    let len = header("Content-Length").parse::<u64>().ok();
    let tag = header("ETag");
    let strong = if job.link.target.is_some() {
        cloud_validator(tag, header("Last-Modified"), url)
    } else if tag.starts_with('"') {
        tag
    } else {
        header("Last-Modified")
    };
    let total = match response.status().as_u16() {
        206 if offset > 0 => {
            let Some(n) = range_total(header("Content-Range"), offset) else {
                let _ = fs::remove_file(&tag_path);
                return Err("Invalid range. Resume to restart.");
            };
            // A retry can resolve to a different TorBox CDN URL. A range
            // alone cannot establish that its bytes match the partial file.
            if len.is_some_and(|l| l != n - offset)
                || ((job.link.target.is_some() || !strong.is_empty()) && strong != previous)
            {
                let _ = fs::remove_file(&tag_path);
                return Err("File changed. Resume to restart.");
            }
            n
        }
        // A server ignoring Range or rejecting a stale If-Range validator returns
        // a complete 200 body. Start over instead of appending to old data.
        200 => {
            offset = 0;
            len.unwrap_or(job.link.size)
        }
        _ => return Err("Unexpected server response."),
    };
    if total > MAX_GAME || (job.link.size > 0 && total != job.link.size) {
        return Err("The file size doesn't match the catalog.");
    }
    if stopped.load(Ordering::Acquire) {
        return Err("Paused");
    }
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .append(offset > 0)
        .open(&tmp)
        .map_err(|_| "Can't open the download file.")?;
    if offset == 0 {
        save(&tag_path, strong.as_bytes()).map_err(|_| "Can't save resume data.")?;
    }
    let mut input = response.into_body().into_reader();
    let mut last = Instant::now();
    let mut done = offset;
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        if stopped.load(Ordering::Acquire) {
            return Err("Paused");
        }
        let n = input
            .read(&mut buf)
            .map_err(|_| "Connection interrupted. Resume to retry.")?;
        // A pause or shutdown can arrive while a slow body read is blocked.
        // Leave the partial file untouched when that read eventually returns.
        if stopped.load(Ordering::Acquire) {
            return Err("Paused");
        }
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > MAX_GAME || (total > 0 && done > total) {
            return Err("The server sent too much data.");
        }
        out.write_all(&buf[..n])
            .map_err(|_| "Can't write the file. Check free space.")?;
        if last.elapsed() >= Duration::from_millis(100) {
            let _ = tx.send(Action::Progress(job.id, done, total));
            last = Instant::now();
        }
    }
    if done == 0 || (total > 0 && done != total) {
        return Err("Incomplete file. Resume to retry.");
    }
    out.sync_all()
        .map_err(|_| "Couldn't finish saving the file.")?;
    if let Some(expected) = &job.link.sha256 {
        // Verify the whole staged file on the transfer worker, including any
        // bytes saved before a pause or process restart. Only finish() publishes.
        drop(out);
        let mut file = File::open(&tmp).map_err(|_| "Can't verify the saved file.")?;
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        loop {
            if stopped.load(Ordering::Acquire) {
                return Err("Paused");
            }
            let n = file
                .read(&mut buf)
                .map_err(|_| "Can't verify the saved file.")?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        if !export::checksum_matches(digest, expected) {
            drop(file);
            clear_partial(path);
            return Err("Package checksum mismatch. Refresh the catalog and try again.");
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::tests::Folder;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    fn fixture(root: &Path) -> Job {
        let mut job = Job {
            id: 8,
            game: Game {
                platform: "../../gb/a".into(),
                ..Game::default()
            },
            link: Link {
                allow_uncached: false,
                name: "Fixture".into(),
                filename: "data.zip".into(),
                url: "https://example.org/data.zip".into(),
                size: 6,
                target: None,
                sha256: None,
            },
            done: 0,
            total: 6,
            state: State::Downloading,
            error: String::new(),
            filing: None,
            path: PathBuf::new(),
        };
        job.path = destination(root, &job);
        fs::create_dir_all(job.path.parent().unwrap()).unwrap();
        job
    }

    fn game_job(root: &Path, id: u64) -> Job {
        let mut job = fixture(root);
        job.id = id;
        job.game.platform = "gba".into();
        job.link.filename = format!("game{id}.GBA");
        job.path = destination(root, &job);
        fs::create_dir_all(job.path.parent().unwrap()).unwrap();
        job
    }

    // A real queue and ledger, but all candidate downloads are already local.
    fn filing_run(root: &Path, actions: impl IntoIterator<Item = Action>) -> Vec<Filing> {
        let (cmd, rx) = mpsc::channel();
        let (tx, notices) = mpsc::channel();
        for action in actions {
            cmd.send(action).unwrap();
        }
        cmd.send(Action::Stop).unwrap();
        run(root.to_owned(), rx, tx, cmd, Keys::default());
        notices
            .try_iter()
            .filter_map(|n| match n {
                Notice::FileRom(task) => Some(task),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn unsaved_new_fetch_cannot_survive_a_later_queue_update() {
        for occupied in [PARALLEL, PARALLEL - 1] {
            let folder = Folder::new();
            let jobs: Vec<_> = (1..=occupied)
                .map(|id| {
                    let mut job = game_job(&folder.0, id as u64);
                    job.link.url = format!("https://example.org/{id}.gba");
                    job
                })
                .collect();
            let active = jobs
                .iter()
                .map(|job| {
                    (
                        job.id,
                        Slot {
                            stopped: Arc::new(AtomicBool::new(false)),
                            path: job.path.clone(),
                        },
                    )
                })
                .collect();
            let (tx, notices) = mpsc::channel();
            let mut queue = Queue {
                root: folder.0.clone(),
                active,
                jobs,
                tx,
                replies: mpsc::channel().0,
                http: http(),
                keys: Arc::new(std::sync::RwLock::new(Some("test-key".into()))),
                filing_selection: None,
                copying: None,
            };
            let ledger = folder.0.join("queue.json");
            save_queue(&folder.0, &queue.jobs, MAX_QUEUE_BYTES).unwrap();
            let original = fs::read(&ledger).unwrap();
            let blocked = folder.0.join("queue.json.new");
            fs::create_dir(&blocked).unwrap();
            let fetch = Link {
                allow_uncached: true,
                size: 6,
                target: Some(Target::Catalog {
                    hash: "a".repeat(40),
                    path: "pack/new.gba".into(),
                }),
                ..Default::default()
            };
            let (cmd, actions) = mpsc::channel();
            cmd.send(Action::Add(Game::default(), Box::new(fetch)))
                .unwrap();
            drop(cmd);
            dispatch(&mut queue, actions);
            assert_eq!(fs::read(&ledger).unwrap(), original);
            assert_eq!(queue.jobs.len(), occupied);
            assert!(notices
                .try_iter()
                .all(|n| !matches!(n, Notice::Jobs(snapshot) if snapshot.len() != occupied)));

            // A successful unrelated update must only write the original jobs.
            fs::remove_dir(blocked).unwrap();
            queue.publish(Change::Update);
            assert_eq!(fs::read(&ledger).unwrap(), original);
        }
    }

    #[test]
    fn restored_legacy_cache_errors_keep_the_reviewed_mode_without_claiming_an_add_result() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.link.url.clear();
        job.link.target = Some(Target::Catalog {
            hash: "a".repeat(40),
            path: "pack/data.zip".into(),
        });
        job.state = State::Failed;
        job.error = "Not in the TorBox cache. Nothing was added.".into();
        fs::write(partial(&job.path), b"abc").unwrap();
        fs::write(validator(&job.path), b"tag").unwrap();
        let mut retry = job.link.clone();
        retry.allow_uncached = true;
        for link in [job.link.clone(), retry.clone(), cloud(7)] {
            job.link = link;
            save_queue(&folder.0, std::slice::from_ref(&job), MAX_QUEUE_BYTES).unwrap();
            for _ in 0..2 {
                let old = restore(&folder.0).unwrap().remove(0);
                assert_eq!(old.error, "Check TorBox. Pack status unknown.");
                assert_eq!(old.state, State::Failed);
                assert_eq!(old.link, job.link);
                assert_eq!((old.id, old.done), (job.id, 3));
                assert_eq!(fs::read(partial(&old.path)).unwrap(), b"abc");
                assert_eq!(fs::read(validator(&old.path)).unwrap(), b"tag");
                let cached = !job.link.allow_uncached
                    && matches!(job.link.target, Some(Target::Catalog { .. }));
                assert_eq!(old.cache_miss(), cached);
                assert_eq!(old.can_retry_miss(&retry), cached);
                if cached {
                    assert_eq!(old.retry_hint(), "Check TorBox   •   Choose how to retry");
                }
                save_queue(&folder.0, &[old], MAX_QUEUE_BYTES).unwrap();
            }
        }
    }

    #[test]
    fn uncached_retry_upgrades_only_the_reviewed_cache_miss_in_place() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        let mut direct = job.link.clone();
        direct.allow_uncached = true;
        assert!(validated(direct).is_none());
        job.link.url.clear();
        job.link.target = Some(Target::Catalog {
            hash: "a".repeat(40),
            path: "pack/data.zip".into(),
        });
        job.state = State::Failed;
        job.error = torbox::NOT_CACHED.into();
        let legacy = serde_json::to_string(&job).unwrap();
        assert!(!legacy.contains("allow_uncached"));
        let old: Job = serde_json::from_str(&legacy).unwrap();
        assert!(!old.link.allow_uncached);
        let mut retry = old.link.clone();
        retry.allow_uncached = true;
        let mut other = retry.clone();
        other.size += 1;
        assert!(!old.can_retry_miss(&other));
        assert!(old.can_retry_miss(&retry));
        assert_eq!(old.retry_hint(), "Not cached   •   Choose how to retry");
        job.state = State::Downloading;
        assert!(!job.can_retry_miss(&retry));

        // Reserve the slot to inspect the persisted retry without any network.
        let (cmd, actions) = mpsc::channel();
        let (tx, _) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs: vec![old],
            active: HashMap::from([(
                job.id,
                Slot {
                    stopped: Arc::new(AtomicBool::new(false)),
                    path: job.path.clone(),
                },
            )]),
            tx,
            replies: cmd.clone(),
            http: http(),
            keys: Arc::new(std::sync::RwLock::new(Some("test-key".into()))),
            filing_selection: None,
            copying: None,
        };
        // A storage error must leave the original miss reviewable, even if
        // no transfer slot is free and the failed retry would just be queued.
        fs::write(partial(&job.path), b"abc").unwrap();
        save_queue(&folder.0, &queue.jobs, MAX_QUEUE_BYTES).unwrap();
        let blocked = folder.0.join("queue.json.new");
        fs::create_dir(&blocked).unwrap();
        let (failed, requests) = mpsc::channel();
        failed
            .send(Action::Add(job.game.clone(), Box::new(retry.clone())))
            .unwrap();
        failed.send(Action::Stop).unwrap();
        dispatch(&mut queue, requests);
        assert!(queue.jobs[0].cache_miss());
        assert!(restore(&folder.0).unwrap()[0].cache_miss());
        fs::remove_dir(blocked).unwrap();

        cmd.send(Action::Add(job.game, Box::new(retry))).unwrap();
        cmd.send(Action::Stop).unwrap();
        dispatch(&mut queue, actions);
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].id, job.id);
        assert_eq!(restored[0].state, State::Queued);
        assert_eq!(restored[0].done, 3);
        assert!(restored[0].error.is_empty() && restored[0].link.allow_uncached);
    }

    #[test]
    fn uncached_wait_discards_late_progress_on_pause_disconnect_or_cancel() {
        for action in [Action::Pause(8), Action::Disconnect, Action::Cancel(8, 1)] {
            let folder = Folder::new();
            let mut job = game_job(&folder.0, 8);
            job.link.url.clear();
            job.link.allow_uncached = true;
            job.link.target = Some(Target::Catalog {
                hash: "a".repeat(40),
                path: format!("pack/{}", job.link.filename),
            });
            let part = partial(&job.path);
            fs::write(&part, b"abc").unwrap();
            let stopped = Arc::new(AtomicBool::new(false));
            let (tx, notices) = mpsc::channel();
            let (cmd, actions) = mpsc::channel();
            let mut queue = Queue {
                root: folder.0.clone(),
                active: HashMap::from([(
                    8,
                    Slot {
                        stopped: stopped.clone(),
                        path: job.path.clone(),
                    },
                )]),
                jobs: vec![job],
                tx,
                replies: cmd.clone(),
                http: http(),
                keys: Arc::new(std::sync::RwLock::new(Some("test-key".into()))),
                filing_selection: None,
                copying: None,
            };
            let cancelled = matches!(action, Action::Cancel(..));
            for event in [
                Action::Caching(8, Some(25)),
                action,
                Action::Caching(8, Some(90)),
                Action::Finished(8, Err("Paused")),
                Action::Stop,
            ] {
                cmd.send(event).unwrap();
            }
            dispatch(&mut queue, actions);
            let progress: Vec<_> = notices
                .try_iter()
                .filter_map(|n| match n {
                    Notice::Caching(8, progress) => progress,
                    _ => None,
                })
                .collect();
            assert_eq!(progress, [25]);
            assert!(stopped.load(Ordering::Acquire));
            let saved = restore(&folder.0).unwrap();
            if cancelled {
                assert!(saved.is_empty() && !part.exists());
            } else {
                assert_eq!(saved[0].state, State::Paused);
                assert!(saved[0].link.allow_uncached);
                assert_eq!(saved[0].done, 3);
                assert_eq!(fs::read(part).unwrap(), b"abc");
            }
        }
    }

    #[test]
    fn filing_is_durable_serial_and_bound_to_the_selected_folder() {
        let dir = Folder::new();
        let root = &dir.0;
        let old = game_job(root, 1);
        let first = game_job(root, 2);
        let mut second = game_job(root, 3);
        second.link.url.clear();
        second.link.allow_uncached = true;
        second.link.target = Some(Target::Catalog {
            hash: "a".repeat(40),
            path: format!("pack/{}", second.link.filename),
        });
        fs::write(&old.path, b"legacy").unwrap();
        for job in [&first, &second] {
            fs::write(partial(&job.path), b"abcdef").unwrap();
        }
        let active = [&first, &second].map(|job| {
            (
                job.id,
                Slot {
                    path: job.path.clone(),
                    stopped: Arc::new(AtomicBool::new(false)),
                },
            )
        });
        let (tx, notices) = mpsc::channel();
        let (cmd, actions) = mpsc::channel();
        let mut queue = Queue {
            root: root.clone(),
            jobs: vec![old.clone(), first.clone(), second.clone()],
            active: HashMap::from(active),
            tx,
            replies: cmd.clone(),
            http: http(),
            keys: Arc::new(std::sync::RwLock::new(Some("test-key".into()))),
            filing_selection: None,
            copying: None,
        };
        queue.jobs[0].state = State::Complete;
        queue.jobs[0].done = 6;
        for event in [
            Action::SetFiling(Some(44)),
            Action::Finished(2, Ok(6)),
            Action::Finished(3, Ok(6)),
            Action::RequestFiling(2, 44),
            Action::FilingFinished(2, 99, true),
            Action::Stop,
        ] {
            cmd.send(event).unwrap();
        }
        dispatch(&mut queue, actions);
        let offered: Vec<_> = notices
            .try_iter()
            .filter_map(|n| match n {
                Notice::FileRom(task) => Some(task),
                _ => None,
            })
            .collect();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].id, first.id);
        assert_eq!(offered[0].selection_id, 44);
        assert_eq!(offered[0].source.path, first.path);
        assert_eq!(offered[0].folder, "gba");
        assert_eq!(offered[0].source.expected, 6);
        assert_eq!(offered[0].source.sha256, None);
        let jobs = restore(root).unwrap();
        assert_eq!(jobs[0].filing, None);
        assert_eq!(jobs[1].filing, Some(44));
        assert_eq!(jobs[2].filing, Some(44));
        assert!(jobs[2].link.allow_uncached);
        let export = jobs[2].export_source();
        let mut copy = Vec::new();
        export
            .copy_pending(&mut export.open().unwrap(), &mut copy)
            .unwrap();
        assert_eq!(copy, b"abcdef");

        // Simulate process death before Java could acknowledge the first copy.
        assert!(filing_run(root, []).is_empty());
        let offers = filing_run(
            root,
            [
                Action::SetFiling(Some(44)),
                Action::FilingFinished(2, 44, true),
                Action::FilingFinished(2, 44, true),
                Action::FilingFinished(3, 44, false),
            ],
        );
        assert_eq!(offers.iter().map(|t| t.id).collect::<Vec<_>>(), [2, 3]);
        assert!(filing_run(root, [Action::SetFiling(Some(44))]).is_empty());
        let offers = filing_run(
            root,
            [
                Action::SetFiling(Some(44)),
                Action::RequestFiling(3, 44),
                Action::RequestFiling(3, 44),
            ],
        );
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].id, 3);

        // Even a crash between disconnect and a new pick cannot redirect
        // the interrupted copy into the replacement tree.
        assert!(filing_run(root, [Action::SetFiling(Some(55))]).is_empty());
        let offers = filing_run(
            root,
            [
                Action::SetFiling(Some(55)),
                Action::RequestFiling(1, 44),
                Action::RequestFiling(1, 55),
                Action::SetFiling(None),
            ],
        );
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].id, 1);
        assert!(filing_run(root, [Action::SetFiling(Some(55))]).is_empty());
        assert!(restore(root)
            .unwrap()
            .iter()
            .all(|job| { job.state == State::Complete && job.filing.is_none() }));
        assert_eq!(fs::read(old.path).unwrap(), b"legacy");
        assert_eq!(fs::read(first.path).unwrap(), b"abcdef");
        assert_eq!(fs::read(second.path).unwrap(), b"abcdef");
    }

    #[test]
    fn filing_uses_the_same_folder_as_the_private_source_after_restart() {
        let dir = Folder::new();
        let root = &dir.0;
        let mut job = game_job(root, 3);
        job.game.platform = " nx ".into();
        job.link.filename = "game.nro".into();
        job.link.sha256 = Some("AB".repeat(32));
        job.path = destination(root, &job);
        job.filing = Some(42);
        fs::create_dir_all(job.path.parent().unwrap()).unwrap();
        // Simulate process death just after the download rename.
        fs::write(&job.path, b"abcdef").unwrap();
        save_queue(root, &[job], MAX_QUEUE_BYTES).unwrap();
        let offers = filing_run(root, [Action::SetFiling(Some(42))]);
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].folder, "nx");
        assert_eq!(offers[0].source.sha256, Some("ab".repeat(32)));
        assert_eq!(offers[0].source.path, root.join("Roms/nx/3/game.nro"));
    }

    #[test]
    fn filing_skips_partial_files_unknown_systems_and_personal_cloud_files() {
        let dir = Folder::new();
        let mut job = game_job(&dir.0, 3);
        assert!(!job.can_file());
        job.state = State::Complete;
        assert!(!job.can_file());
        job.done = job.total;
        for name in [
            "game.GBA", "Game.7z", "game.chd", "game.3ds", "game.nro", "game.xci",
        ] {
            job.link.filename = name.into();
            assert!(job.can_file(), "{name}");
        }
        for name in [
            "readme.pdf",
            "cover.png",
            "video.mp4",
            "installer.apk",
            "untitled",
        ] {
            job.link.filename = name.into();
            assert!(!job.can_file(), "{name}");
        }
        job.link.filename = "game.zip".into();
        for platform in [
            "", "TorBox", "UNKNOWN", "other", "../gba", "gba\npsx", "\tnx", "n?x", ".nx", "_nx",
        ] {
            job.game.platform = platform.into();
            assert!(!job.can_file(), "{platform}");
        }
        job.game.platform = "Nintendo Switch".into();
        job.link.target = Some(Target::Catalog {
            hash: "a".repeat(40),
            path: "game.zip".into(),
        });
        assert!(job.can_file());
        job.link = cloud(12);
        assert!(!job.can_file());
    }

    /// The test client bypasses production HTTPS-only routing to use six bytes
    /// served exclusively from loopback. No external files or catalogs are used.
    fn local_transfer(job: &Job, response: &'static str) -> Result<u64, &'static str> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut job = job.clone();
        let expected = fs::read_to_string(validator(&job.path)).unwrap();
        job.link.url = format!("http://{}/fixture", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let headers = BufReader::new(&stream)
                .lines()
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            assert!(headers.contains("range: bytes=3-"));
            assert!(headers.contains(&format!("if-range: {expected}")));
            stream.write_all(response.as_bytes()).unwrap();
        });
        let http = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let result = transfer(
            &http,
            &job,
            &job.link.url,
            &AtomicBool::new(false),
            &mpsc::channel().0,
        );
        server.join().unwrap();
        result
    }

    #[test]
    fn package_checksum_covers_the_entire_resumed_file_before_publication() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.link.size = 0;
        job.total = 0;
        // SHA-256 of the known six-byte response "abcdef".
        job.link.sha256 =
            Some("bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721".into());
        let part = partial(&job.path);
        let sidecar = validator(&job.path);
        let resume = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef";
        fs::write(&part, b"XYZ").unwrap();
        fs::write(&sidecar, b"\"test\"").unwrap();
        assert!(local_transfer(&job, resume).is_err());
        assert!(!part.exists() && !sidecar.exists() && !job.path.exists());

        fs::write(&part, b"abc").unwrap();
        fs::write(&sidecar, b"\"test\"").unwrap();
        assert_eq!(local_transfer(&job, resume), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");

        // A server ignoring Range must not include any old bytes in the digest.
        fs::write(&part, b"XYZ").unwrap();
        let fresh = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabcdef";
        assert_eq!(local_transfer(&job, fresh), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");
        fs::write(&part, b"abc").unwrap();
        fs::write(&sidecar, b"\"test\"").unwrap();
        let bad = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabcdex";
        assert!(local_transfer(&job, bad).is_err());
        assert!(!part.exists() && !sidecar.exists() && !job.path.exists());
    }

    #[test]
    fn resume_validates_ranges_and_restarts_if_ignored() {
        let folder = Folder::new();
        let job = fixture(&folder.0);
        let part = partial(&job.path);
        fs::write(&part, b"abc").unwrap();
        fs::write(validator(&job.path), b"\"test\"").unwrap();
        let invalid = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-2/6\r\nContent-Length: 3\r\n\r\ndef";
        assert!(local_transfer(&job, invalid).is_err());
        assert_eq!(fs::read(&part).unwrap(), b"abc");
        assert!(!validator(&job.path).exists());
        fs::write(validator(&job.path), b"\"test\"").unwrap();

        let valid = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef";
        assert_eq!(local_transfer(&job, valid), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");
        fs::write(&part, b"abc").unwrap();
        let fresh = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n123456";
        assert_eq!(local_transfer(&job, fresh), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"123456");
        assert!(!job.path.exists());
    }

    #[test]
    fn cloud_resume_requires_matching_validator_before_appending() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.link = cloud(0);
        let part = partial(&job.path);
        let sidecar = validator(&job.path);
        fs::write(&part, b"abc").unwrap();
        for reply in [
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\nxyz",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\nETag: \"abcd1234\"\r\n\r\nxyz",
        ] {
            fs::write(&sidecar, b"\"01234567\"").unwrap();
            assert!(local_transfer(&job, reply).is_err());
            assert_eq!(fs::read(&part).unwrap(), b"abc");
            assert!(!sidecar.exists());
        }
        fs::write(&sidecar, b"\"01234567\"").unwrap();
        let valid = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\nETag: \"01234567\"\r\n\r\ndef";
        assert_eq!(local_transfer(&job, valid), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");
    }

    #[test]
    fn invalid_queue_does_not_replace_or_delete_saved_data() {
        let folder = Folder::new();
        let ledger = folder.0.join("queue.json");
        let job = fixture(&folder.0);
        fs::write(partial(&job.path), b"abc").unwrap();
        let duplicate = serde_json::to_vec(&[&job, &job]).unwrap();
        fs::write(&ledger, &duplicate).unwrap();
        assert_eq!(
            restore(&folder.0).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        cmd.send(Action::Stop).unwrap();
        run(folder.0.clone(), actions, tx, cmd, Keys::default());
        assert!(matches!(rx.try_recv(), Ok(Notice::QueueUnavailable)));
        assert_eq!(fs::read(&ledger).unwrap(), duplicate);
        assert_eq!(fs::read(partial(&job.path)).unwrap(), b"abc");

        File::create(&ledger)
            .unwrap()
            .set_len(MAX_QUEUE_BYTES as u64 + 1)
            .unwrap();
        assert_eq!(
            restore(&folder.0).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
    }

    #[test]
    fn oversized_update_keeps_the_last_readable_queue() {
        let folder = Folder::new();
        let ledger = folder.0.join("queue.json");
        let mut jobs = [fixture(&folder.0)];
        let bytes = serde_json::to_vec(&jobs).unwrap();
        save_queue(&folder.0, &jobs, bytes.len()).unwrap();
        jobs[0].game.title.push('x');
        assert_eq!(
            save_queue(&folder.0, &jobs, bytes.len())
                .unwrap_err()
                .kind(),
            io::ErrorKind::FileTooLarge
        );
        assert_eq!(fs::read(&ledger).unwrap(), bytes);
        assert_eq!(restore(&folder.0).unwrap().len(), 1);
    }

    #[test]
    fn exhausted_id_space_cannot_reuse_an_existing_job() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        let mut link = job.link.clone();
        link.url = "https://example.org/other.zip".into();
        job.id = u64::MAX;
        job.state = State::Paused;
        save_queue(&folder.0, &[job], MAX_QUEUE_BYTES).unwrap();
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        cmd.send(Action::Add(Game::default(), Box::new(link)))
            .unwrap();
        cmd.send(Action::Stop).unwrap();
        run(folder.0.clone(), actions, tx, cmd, Keys::default());
        assert!(rx.try_iter().any(|n| matches!(n, Notice::Status(_))));
        let jobs = restore(&folder.0).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, u64::MAX);
        assert_eq!(jobs[0].state, State::Paused);
    }

    #[test]
    fn restore_recovers_resume_offset_when_saved_total_is_stale() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        let ledger = folder.0.join("queue.json");
        let part = partial(&job.path);
        fs::write(&part, b"abc").unwrap();
        fs::write(validator(&job.path), b"\"test\"").unwrap();
        job.total = 3;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();

        let restored = restore(&folder.0).unwrap().remove(0);
        assert_eq!(restored.state, State::Queued);
        assert_eq!((restored.done, restored.total), (3, 6));
        let valid = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef";
        assert_eq!(local_transfer(&restored, valid), Ok(6));
        assert_eq!(fs::read(&part).unwrap(), b"abcdef");

        // A direct link without a catalog size still uses the saved HTTP total.
        job.link.size = 0;
        job.total = 9;
        job.state = State::Paused;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        let paused = restore(&folder.0).unwrap().remove(0);
        assert_eq!(paused.state, State::Paused);
        assert_eq!((paused.done, paused.total), (6, 9));
    }

    #[test]
    fn restore_keeps_paused_data_and_reconciles_library() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        assert!(job.path.starts_with(folder.0.join("Roms/gba/8")));
        let partial = partial(&job.path);
        fs::write(&partial, b"abc").unwrap();
        let ledger = folder.0.join("queue.json");
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored[0].done, 3);
        assert_eq!(restored[0].state, State::Queued);
        job.state = State::Paused;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Paused);
        // A stale ledger total cannot override the catalog's known size.
        job.total = 5;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        fs::write(&job.path, b"abcde").unwrap();
        // A size mismatch must never promote the file, and the user's
        // paused state survives the restart.
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Paused);
        fs::remove_file(&job.path).unwrap();

        fs::write(&job.path, b"abcdef").unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Complete);
        job.state = State::Complete;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        fs::remove_file(job.path).unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Failed);
    }

    #[test]
    fn package_checksum_identifies_revisions_and_is_only_valid_for_direct_files() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        for bad in ["".into(), "0".repeat(63), "0".repeat(65), "g".repeat(64)] {
            assert!(validated(Link {
                sha256: Some(bad),
                ..job.link.clone()
            })
            .is_none());
        }
        let checksum = Some("AB".repeat(32));
        assert!(validated(Link {
            sha256: checksum.clone(),
            ..cloud(1)
        })
        .is_none());
        let old = job.link.clone();
        job.link = validated(Link {
            sha256: checksum,
            ..old.clone()
        })
        .unwrap();
        assert_eq!(job.link.sha256, Some("ab".repeat(32)));
        assert!(job.same_download(&job.link));
        assert!(!job.same_download(&old));
        assert!(!job.same_download(&Link {
            sha256: Some("12".repeat(32)),
            ..old
        }));
        save_queue(&folder.0, std::slice::from_ref(&job), MAX_QUEUE_BYTES).unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].link, job.link);
    }

    #[test]
    fn rejects_credentials_traversal_and_non_direct_links() {
        let folder = Folder::new();
        let link = fixture(&folder.0).link;
        for value in [
            "../bad.zip",
            "..",
            "a/b",
            "a\\b",
            "game.rap",
            "game.apk",
            "game.!.zip",
            "game.torrent",
            "file.key",
        ] {
            assert!(validated(Link {
                filename: value.into(),
                ..link.clone()
            })
            .is_none());
        }
        for value in [
            "http://example.org/file",
            "https://x:y@example.org/file",
            "magnet:?xt=test",
            "file:///tmp/x",
        ] {
            assert!(validated(Link {
                url: value.into(),
                ..link.clone()
            })
            .is_none());
        }
        assert!(validated(link).is_some());
    }

    #[test]
    fn pack_targets_reject_traversal_bad_hashes_and_signed_urls() {
        let target = |hash: &str, path: &str| Link {
            size: 6,
            target: Some(Target::Catalog {
                hash: hash.into(),
                path: path.into(),
            }),
            ..Link::default()
        };
        let hash = "a".repeat(40);
        for path in [
            "",
            "/absolute.zip",
            "dir/../x.zip",
            "dir/./x.zip",
            "file/",
            "dir//x.zip",
            "dir\\x.zip",
            "dir/bad\0file.zip",
            "dir/raps/file.zip",
            "dir/file.key",
            "dir/file.torrent",
            "dir/file.zip?token=redacted",
        ] {
            assert!(validated(target(&hash, path)).is_none(), "{path:?}");
        }
        for bad in ["", "abc", &"z".repeat(40), &"1".repeat(41)] {
            assert!(validated(target(bad, "data.zip")).is_none());
        }
        let mut link = target(&hash, "dir/data.zip");
        assert!(validated(link.clone()).is_some());
        link.url = "https://example.org/data.zip?token=redacted".into();
        assert!(validated(link).is_none());
    }

    fn cloud(file: u64) -> Link {
        Link {
            target: Some(Target::Cloud {
                torrent: 10,
                file,
                remote_name: Some("data.zip".into()),
            }),
            name: "data.zip".into(),
            filename: "data.zip".into(),
            size: 6,
            ..Link::default()
        }
    }

    fn legacy_cloud(file: u64) -> Link {
        serde_json::from_value(serde_json::json!({
            "target": {"Cloud": {"torrent": 10, "file": file}},
            "name": "data.zip",
            "filename": "data.zip",
            "url": "",
            "size": 6,
        }))
        .unwrap()
    }

    fn verified_cloud(file: u64, raw: &str) -> Link {
        let mut link = serde_json::to_value(legacy_cloud(file)).unwrap();
        link["target"]["Cloud"]["remote_name"] = serde_json::json!(raw);
        link["name"] = serde_json::json!(raw);
        serde_json::from_value(link).unwrap()
    }

    #[test]
    fn cloud_queue_validates_persisted_name_binding() {
        let fresh = verified_cloud(0, "data!.zip");
        assert_eq!(validated(fresh.clone()), Some(fresh.clone()));
        for link in [
            Link {
                name: "data?.zip".into(),
                ..fresh.clone()
            },
            Link {
                filename: "other.zip".into(),
                ..fresh.clone()
            },
            Link {
                filename: "data?.zip".into(),
                ..fresh.clone()
            },
            verified_cloud(0, "data\u{202e}.zip"),
            verified_cloud(0, "../data.zip"),
            Link {
                name: "bad\nname.zip".into(),
                ..legacy_cloud(0)
            },
        ] {
            assert!(validated(link).is_none());
        }
        assert!(validated(legacy_cloud(0)).is_some());
    }

    #[test]
    fn legacy_cloud_queue_keeps_partial_and_complete_jobs() {
        let folder = Folder::new();
        let mut jobs = Vec::new();
        for (file, id, state) in [
            (0, 8, State::Downloading),
            (1, 9, State::Paused),
            (2, 10, State::Complete),
        ] {
            let mut job = fixture(&folder.0);
            job.id = id;
            job.link = legacy_cloud(file);
            job.state = state;
            job.path = destination(&folder.0, &job);
            fs::create_dir_all(job.path.parent().unwrap()).unwrap();
            if state == State::Complete {
                fs::write(&job.path, b"abcdef").unwrap();
            } else {
                fs::write(partial(&job.path), b"abc").unwrap();
                fs::write(validator(&job.path), b"\"01234567\"").unwrap();
            }
            jobs.push(job);
        }
        let mut paused = fixture(&folder.0);
        paused.id = 11;
        paused.link = verified_cloud(3, "data!.zip");
        paused.state = State::Paused;
        paused.path = destination(&folder.0, &paused);
        fs::create_dir_all(paused.path.parent().unwrap()).unwrap();
        fs::write(partial(&paused.path), b"123").unwrap();
        jobs.push(paused);
        save_queue(&folder.0, &jobs, MAX_QUEUE_BYTES).unwrap();
        let path = folder.0.join("queue.json");
        let old_ledger = fs::read(&path).unwrap();
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 4);
        for job in &restored[..2] {
            assert_eq!(job.state, State::Failed);
            assert_eq!(
                job.error,
                "Old TorBox selection. Refresh My files and select again."
            );
            assert_eq!((job.done, job.total), (3, 6));
            assert_eq!(fs::read(partial(&job.path)).unwrap(), b"abc");
            assert_eq!(fs::read(validator(&job.path)).unwrap(), b"\"01234567\"");
            assert!(!serde_json::to_string(&job.link)
                .unwrap()
                .contains("remote_name"));
        }
        assert_eq!(restored[2].state, State::Complete);
        assert_eq!((restored[2].done, restored[2].total), (6, 6));
        assert_eq!(fs::read(&restored[2].path).unwrap(), b"abcdef");
        assert_eq!(restored[3].state, State::Paused);
        assert_eq!(fs::read(partial(&restored[3].path)).unwrap(), b"123");
        assert_eq!(fs::read(&path).unwrap(), old_ledger);

        // Reserve both worker slots. No provider request, cached transfer,
        // or real download can start; only actions and durable state execute.
        let active = [100_u64, 101].map(|id| {
            (
                id,
                Slot {
                    stopped: Arc::new(AtomicBool::new(false)),
                    path: folder.0.join(format!("reserved-{id}")),
                },
            )
        });
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs: restored,
            active: HashMap::from(active),
            tx,
            replies: cmd.clone(),
            http: http(),
            keys: Arc::new(std::sync::RwLock::new(Some("synthetic-test-key".into()))),
            filing_selection: None,
            copying: None,
        };
        cmd.send(Action::Resume(8)).unwrap();
        cmd.send(Action::Add(Game::default(), Box::new(legacy_cloud(4))))
            .unwrap();
        cmd.send(Action::Add(
            Game::default(),
            Box::new(verified_cloud(0, "data!.zip")),
        ))
        .unwrap();
        // Fresh identical selection is blocked. An already completed legacy
        // job with the same IDs, destination and size is also not redownloaded.
        cmd.send(Action::Add(
            Game::default(),
            Box::new(verified_cloud(0, "data!.zip")),
        ))
        .unwrap();
        cmd.send(Action::Add(
            Game::default(),
            Box::new(verified_cloud(2, "data.zip")),
        ))
        .unwrap();
        cmd.send(Action::Disconnect).unwrap();
        cmd.send(Action::Stop).unwrap();
        dispatch(&mut queue, actions);
        let status: Vec<_> = rx
            .try_iter()
            .filter_map(|n| match n {
                Notice::Status(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(status.iter().filter(|s| s.as_str() == "Old TorBox selection. Refresh My files and select again.").count(), 2);
        assert_eq!(
            status
                .iter()
                .filter(|s| s.as_str() == "Already in Downloads or Library.")
                .count(),
            2
        );
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 5);
        assert_eq!(restored[0].state, State::Failed);
        assert_eq!(restored[1].state, State::Failed);
        assert_eq!(restored[2].state, State::Complete);
        assert_eq!(restored[3].state, State::Paused);
        assert_eq!(restored[4].state, State::Paused);
        assert_eq!(restored[4].link, verified_cloud(0, "data!.zip"));
        assert_ne!(restored[4].path, restored[0].path);
        assert_eq!(fs::read(partial(&restored[0].path)).unwrap(), b"abc");
        assert_eq!(
            fs::read(validator(&restored[0].path)).unwrap(),
            b"\"01234567\""
        );
        assert_eq!(fs::read(&restored[2].path).unwrap(), b"abcdef");
        assert!(restored[4].link.url.is_empty());
        assert!(!fs::read_to_string(path)
            .unwrap()
            .contains("synthetic-test-key"));
    }

    #[test]
    fn fresh_cloud_size_change_does_not_require_discarding_private_files() {
        let folder = Folder::new();
        let mut jobs = Vec::new();
        for (file, id, state) in [(0, 8, State::Failed), (1, 9, State::Complete)] {
            let mut job = fixture(&folder.0);
            job.id = id;
            job.link = cloud(file);
            job.game.platform = "TorBox".into();
            job.state = state;
            job.path = destination(&folder.0, &job);
            fs::create_dir_all(job.path.parent().unwrap()).unwrap();
            if state == State::Complete {
                job.done = 6;
                fs::write(&job.path, b"abcdef").unwrap();
            } else {
                job.done = 3;
                job.error = "File changed".into();
                fs::write(partial(&job.path), b"abc").unwrap();
                fs::write(validator(&job.path), b"\"01234567\"").unwrap();
            }
            jobs.push(job);
        }
        let old_paths: Vec<_> = jobs.iter().map(|job| job.path.clone()).collect();
        save_queue(&folder.0, &jobs, MAX_QUEUE_BYTES).unwrap();
        let jobs = restore(&folder.0).unwrap();
        // Keep both download slots occupied: fresh reviewed selections and
        // duplicate rejection exercise the real ledger without any requests.
        let active = [100_u64, 101].map(|id| {
            (
                id,
                Slot {
                    stopped: Arc::new(AtomicBool::new(false)),
                    path: folder.0.join(format!("reserved-{id}")),
                },
            )
        });
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs,
            active: HashMap::from(active),
            tx,
            replies: cmd.clone(),
            http: http(),
            keys: Arc::new(std::sync::RwLock::new(Some("synthetic-test-key".into()))),
            filing_selection: None,
            copying: None,
        };
        for file in [0, 1] {
            let original = cloud(file);
            let fresh = Link {
                size: 9,
                ..original.clone()
            };
            // Both the Model review and the worker use same_download.
            assert!(queue.jobs.iter().any(|job| job.same_download(&original)));
            assert!(
                !queue.jobs.iter().any(|job| job.same_download(&fresh)),
                "changed-size review must not be blocked by the old private job"
            );
            let game = Game {
                platform: "TorBox".into(),
                ..Game::default()
            };
            cmd.send(Action::Add(game.clone(), Box::new(fresh.clone())))
                .unwrap();
            cmd.send(Action::Add(game.clone(), Box::new(fresh)))
                .unwrap();
            cmd.send(Action::Add(game, Box::new(original))).unwrap();
        }
        cmd.send(Action::Disconnect).unwrap();
        cmd.send(Action::Stop).unwrap();
        dispatch(&mut queue, actions);
        let duplicate_count = rx
            .try_iter()
            .filter(|n| {
                matches!(
                    n, Notice::Status(text) if text == "Already in Downloads or Library."
                )
            })
            .count();
        assert_eq!(duplicate_count, 4);
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 4);
        assert_eq!(restored[0].state, State::Failed);
        assert_eq!(restored[1].state, State::Complete);
        assert_eq!(fs::read(partial(&old_paths[0])).unwrap(), b"abc");
        assert_eq!(fs::read(validator(&old_paths[0])).unwrap(), b"\"01234567\"");
        assert_eq!(fs::read(&old_paths[1]).unwrap(), b"abcdef");
        for (new, old) in restored[2..].iter().zip(&old_paths) {
            assert_ne!(&new.path, old);
            assert_eq!(new.state, State::Paused);
            assert_eq!((new.done, new.total, new.link.size), (0, 9, 9));
            assert!(!new.path.exists());
        }

        // Catalog and direct duplicate semantics remain unchanged.
        let mut direct = fixture(&folder.0);
        let changed = Link {
            size: 9,
            ..direct.link.clone()
        };
        assert!(direct.same_download(&changed));
        direct.link = Link {
            target: Some(Target::Catalog {
                hash: "a".repeat(40),
                path: "data.zip".into(),
            }),
            url: String::new(),
            ..direct.link.clone()
        };
        let changed = Link {
            size: 9,
            ..direct.link.clone()
        };
        assert!(direct.same_download(&changed));
    }

    #[test]
    fn disconnect_pauses_only_cloud_jobs_and_preserves_distinct_files() {
        let folder = Folder::new();
        let direct = fixture(&folder.0);
        let mut remote = direct.clone();
        remote.id += 1;
        remote.link = cloud(0);
        remote.path = destination(&folder.0, &remote);
        let active = [&direct, &remote].map(|j| {
            (
                j.id,
                Slot {
                    stopped: Arc::new(AtomicBool::new(false)),
                    path: j.path.clone(),
                },
            )
        });
        let (tx, rx) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs: vec![direct, remote],
            active: HashMap::from(active),
            tx,
            replies: mpsc::channel().0,
            http: http(),
            keys: Arc::new(std::sync::RwLock::new(Some("private-test-key".into()))),
            filing_selection: None,
            copying: None,
        };
        // Simulate two occupied slots so no external requests are possible.
        let (cmd, actions) = mpsc::channel();
        for file in [0, 1, 1] {
            cmd.send(Action::Add(Game::default(), Box::new(cloud(file))))
                .unwrap();
        }
        cmd.send(Action::Disconnect).unwrap();
        drop(cmd);
        dispatch(&mut queue, actions);
        assert_eq!(
            rx.try_iter()
                .filter(|n| matches!(n, Notice::Status(_)))
                .count(),
            2
        );
        assert!(!queue.active[&8].stopped.load(Ordering::Acquire));
        assert!(queue.active[&9].stopped.load(Ordering::Acquire));
        assert_eq!(queue.jobs[0].state, State::Downloading);
        let saved = fs::read_to_string(folder.0.join("queue.json")).unwrap();
        assert!(!saved.contains("private-test-key"));
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 3);
        for (job, file) in restored[1..].iter().zip([0, 1]) {
            assert_eq!(job.state, State::Paused);
            assert_eq!(job.link.target, cloud(file).target);
            assert!(job.link.url.is_empty());
        }
    }

    #[test]
    fn missing_key_pauses_restored_jobs_and_rejects_new_ones() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.link = cloud(0);
        save(
            &folder.0.join("queue.json"),
            &serde_json::to_vec(&[job]).unwrap(),
        )
        .unwrap();
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        cmd.send(Action::Resume(8)).unwrap();
        cmd.send(Action::Add(Game::default(), Box::new(cloud(1))))
            .unwrap();
        cmd.send(Action::Stop).unwrap();
        run(folder.0.clone(), actions, tx, cmd, Keys::default());
        assert_eq!(
            rx.try_iter()
                .filter(|n| matches!(n, Notice::Status(text) if text == CONNECT))
                .count(),
            2
        );
        let jobs = restore(&folder.0).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].state, State::Paused);
    }

    #[test]
    fn signed_cdn_transfer_does_not_send_bearer_or_save_reflected_link() {
        use ureq::{http::Request, middleware::MiddlewareNext, Body, SendBody};
        const SIGNED: &str = "https://cdn.example.org/data.zip?token=short-lived";
        let http = ureq::Agent::config_builder()
            .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                assert_eq!(req.uri().to_string(), SIGNED);
                assert!(!req.headers().contains_key("Authorization"));
                Ok(ureq::http::Response::builder()
                    .header("Content-Length", "6")
                    .header("ETag", format!("\"{SIGNED}\""))
                    .body(Body::builder().data("abcdef"))
                    .unwrap())
            })
            .build()
            .into();
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.link = cloud(0);
        let (tx, _) = mpsc::channel();
        assert_eq!(
            transfer(&http, &job, SIGNED, &AtomicBool::new(false), &tx),
            Ok(6)
        );
        assert_eq!(fs::read(partial(&job.path)).unwrap(), b"abcdef");
        assert!(fs::read(validator(&job.path)).unwrap().is_empty());
        assert!(!serde_json::to_string(&job).unwrap().contains("short-lived"));
    }

    #[test]
    fn cloud_resume_metadata_omits_signed_urls() {
        let url = "https://example.org/data?token=deadbeef";
        assert_eq!(cloud_validator("\"deadbeef\"", "", url), "");
        assert_eq!(cloud_validator(&format!("\"{url}\""), url, url), "");
        let tag = "\"0123456789abcdef\"";
        let date = "Tue, 29 Dec 2026 10:00:00 GMT";
        assert_eq!(cloud_validator(tag, date, url), tag);
        assert_eq!(cloud_validator("W/\"weak\"", date, url), date);
    }

    #[test]
    fn unsaved_timeout_must_warn_before_fetch_can_resume_on_restart() {
        let timeout = "TorBox made no progress for 30 minutes. Try Resume later.";
        for blocked in [false, true] {
            let folder = Folder::new();
            let mut job = game_job(&folder.0, 8);
            job.link.url.clear();
            job.link.allow_uncached = true;
            job.link.target = Some(Target::Catalog {
                hash: "a".repeat(40),
                path: format!("pack/{}", job.link.filename),
            });
            fs::write(partial(&job.path), b"abc").unwrap();
            let (tx, notices) = mpsc::channel();
            let (cmd, actions) = mpsc::channel();
            let mut queue = Queue {
                root: folder.0.clone(),
                jobs: vec![job.clone()],
                active: HashMap::from([(
                    job.id,
                    Slot {
                        stopped: Arc::new(AtomicBool::new(false)),
                        path: job.path.clone(),
                    },
                )]),
                tx,
                replies: cmd.clone(),
                http: http(),
                keys: Arc::new(std::sync::RwLock::new(Some("test-key".into()))),
                filing_selection: None,
                copying: None,
            };
            save_queue(&folder.0, &queue.jobs, MAX_QUEUE_BYTES).unwrap();
            if blocked {
                fs::create_dir(folder.0.join("queue.json.new")).unwrap();
            }
            cmd.send(Action::Finished(job.id, Err(timeout))).unwrap();
            cmd.send(Action::Stop).unwrap();
            dispatch(&mut queue, actions);
            let latest = notices
                .try_iter()
                .filter_map(|n| match n {
                    Notice::Jobs(snapshot) => Some(snapshot),
                    _ => None,
                })
                .last()
                .unwrap()
                .remove(0);
            let restored = restore(&folder.0).unwrap().remove(0);
            assert_eq!(latest.state, State::Failed);
            assert!(restored.link.allow_uncached);
            assert_eq!(restored.done, 3);
            eprintln!(
                "blocked={blocked} live={:?} error={:?} restored={:?} fetch={} done={}",
                latest.state,
                latest.error,
                restored.state,
                restored.link.allow_uncached,
                restored.done
            );
            if !blocked {
                assert_eq!(restored.state, State::Failed);
                assert_eq!(restored.error, timeout);
            } else {
                assert_eq!(restored.state, State::Queued);
                assert_eq!(latest.error, "Timeout not saved. May retry on restart.");
                let (cmd, actions) = mpsc::channel();
                cmd.send(Action::Resume(job.id)).unwrap();
                cmd.send(Action::Stop).unwrap();
                dispatch(&mut queue, actions);
                assert_eq!(queue.jobs[0].error, latest.error);
                fs::remove_dir(folder.0.join("queue.json.new")).unwrap();
                queue.publish(Change::Update);
                assert_eq!(queue.jobs[0].error, timeout);
                let saved = restore(&folder.0).unwrap().remove(0);
                assert_eq!(saved.state, State::Failed);
                assert_eq!(saved.error, timeout);
                assert_eq!(saved.done, 3);
            }
        }
    }

    #[test]
    fn unsaved_pause_warns_until_the_pause_is_durable() {
        let folder = Folder::new();
        let job = fixture(&folder.0);
        let mut already_paused = game_job(&folder.0, 9);
        already_paused.state = State::Paused;
        fs::write(partial(&job.path), b"abc").unwrap();
        fs::write(validator(&job.path), b"\"test\"").unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let (tx, notices) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs: vec![job.clone(), already_paused],
            active: HashMap::from([(
                job.id,
                Slot {
                    stopped: stopped.clone(),
                    path: job.path.clone(),
                },
            )]),
            tx,
            replies: mpsc::channel().0,
            http: http(),
            keys: Keys::default(),
            filing_selection: None,
            copying: None,
        };
        save_queue(&folder.0, &queue.jobs, MAX_QUEUE_BYTES).unwrap();
        let blocked = folder.0.join("queue.json.new");
        fs::create_dir(&blocked).unwrap();
        let (cmd, actions) = mpsc::channel();
        cmd.send(Action::Pause(job.id)).unwrap();
        cmd.send(Action::Finished(job.id, Err("Paused"))).unwrap();
        drop(cmd);
        dispatch(&mut queue, actions);
        assert!(stopped.load(Ordering::Acquire));
        let reloaded = restore(&folder.0).unwrap().remove(0);
        assert_eq!((reloaded.state, reloaded.done), (State::Queued, 3));
        assert_eq!(fs::read(partial(&job.path)).unwrap(), b"abc");
        assert_eq!(fs::read(validator(&job.path)).unwrap(), b"\"test\"");
        let snapshots: Vec<_> = notices
            .try_iter()
            .filter_map(|n| match n {
                Notice::Jobs(snapshot) => Some(snapshot),
                _ => None,
            })
            .collect();
        assert_eq!(snapshots.len(), 3);
        assert_eq!(snapshots[0][0].state, State::Downloading);
        for snapshot in &snapshots[1..] {
            assert_eq!(snapshot[0].state, State::Paused);
            assert_eq!(snapshot[0].error, "Pause not saved. May resume on restart.");
            assert!(snapshot[1].error.is_empty());
        }
        fs::remove_dir(blocked).unwrap();
        queue.publish(Change::Update);
        assert!(queue.jobs[0].error.is_empty());
        let saved = restore(&folder.0).unwrap();
        assert_eq!(saved[0].state, State::Paused);
        assert!(saved[0].error.is_empty());
    }

    #[test]
    fn cancel_keeps_partial_when_removal_cannot_be_persisted() {
        let folder = Folder::new();
        let mut job = fixture(&folder.0);
        job.state = State::Paused;
        let part = partial(&job.path);
        let tag = validator(&job.path);
        fs::write(&part, b"abc").unwrap();
        fs::write(&tag, b"\"fixture\"").unwrap();
        save_queue(&folder.0, std::slice::from_ref(&job), MAX_QUEUE_BYTES).unwrap();
        // Force ledger publication to fail without modifying the readable
        // previous ledger or the partial download.
        fs::create_dir(folder.0.join("queue.json.new")).unwrap();
        let (cmd, actions) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        cmd.send(Action::Cancel(job.id, 1)).unwrap();
        cmd.send(Action::Stop).unwrap();
        run(folder.0.clone(), actions, tx, cmd, Keys::default());
        assert!(rx
            .try_iter()
            .any(|n| matches!(n, Notice::CancelFailed(id, 1) if id == job.id)));
        let restored = restore(&folder.0).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].state, State::Paused);
        assert_eq!(restored[0].done, 3);
        assert_eq!(fs::read(&part).unwrap(), b"abc");
        assert_eq!(fs::read(&tag).unwrap(), b"\"fixture\"");

        // The user can retry cancellation after resolving the storage failure.
        fs::remove_dir(folder.0.join("queue.json.new")).unwrap();
        let (cmd, actions) = mpsc::channel();
        let (tx, _) = mpsc::channel();
        cmd.send(Action::Cancel(job.id, 2)).unwrap();
        cmd.send(Action::Stop).unwrap();
        run(folder.0.clone(), actions, tx, cmd, Keys::default());
        assert!(restore(&folder.0).unwrap().is_empty());
        assert!(!part.exists());
        assert!(!tag.exists());
    }

    #[test]
    fn cancel_during_completion_never_publishes_partial_file() {
        let folder = Folder::new();
        let job = fixture(&folder.0);
        let id = job.id;
        let part = partial(&job.path);
        fs::write(&part, b"abcdef").unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        // A simulated in-flight slot lets us schedule the exact last-packet race.
        let (tx, rx) = mpsc::channel();
        let (cmd, actions) = mpsc::channel();
        let mut queue = Queue {
            root: folder.0.clone(),
            jobs: vec![job.clone()],
            active: HashMap::from([(
                id,
                Slot {
                    stopped: stopped.clone(),
                    path: job.path.clone(),
                },
            )]),
            tx,
            replies: cmd.clone(),
            http: http(),
            keys: Keys::default(),
            filing_selection: None,
            copying: None,
        };
        for action in [
            Action::Progress(id, 3, 6),
            Action::Pause(id),
            Action::Resume(id),
            Action::Cancel(id, 1),
            Action::Finished(id, Ok(6)),
            Action::Stop,
        ] {
            cmd.send(action).unwrap();
        }
        dispatch(&mut queue, actions);
        let states = rx
            .try_iter()
            .filter_map(|msg| match msg {
                Notice::Jobs(jobs) => jobs.first().map(|j| j.state),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(states, [State::Downloading, State::Paused, State::Queued]);
        assert!(stopped.load(Ordering::Acquire));
        assert!(restore(&folder.0).unwrap().is_empty());
        assert!(!job.path.exists());
        assert!(!part.exists());
    }
}
