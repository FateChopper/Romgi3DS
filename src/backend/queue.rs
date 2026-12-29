use super::*;
use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::Read,
    sync::atomic::AtomicBool,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const MAX_GAME: u64 = 128 * 1024 * 1024 * 1024;
const PARALLEL: usize = 2;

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
            | "txt"
            | "lic"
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

/// Only anonymous HTTPS file transfers. No credentials, licenses or torrent links.
pub(super) fn direct(mut link: Link) -> Option<Link> {
    let url = https(&link.url)?;
    if blocked(url.path()) || link.size > MAX_GAME {
        return None;
    }
    if link.filename.is_empty() {
        link.filename = url.path_segments()?.next_back()?.to_owned();
    }
    let file = &link.filename;
    if file.contains(['/', '\\']) || file.contains("..") || file.chars().any(char::is_control) {
        return None;
    }
    let name = component(file);
    if name.is_empty() || name.len() > 220 || blocked(&name) {
        return None;
    }
    if link.name.is_empty() {
        link.name = name.clone();
    }
    link.filename = name;
    link.url = url.into();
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

fn restore(root: &Path) -> io::Result<Vec<Job>> {
    let path = root.join("queue.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut jobs: Vec<Job> = serde_json::from_reader(File::open(path)?.take(64 * 1024 * 1024))?;
    for job in &mut jobs {
        // Never trust a previously serialized path. Reconstruct under the active root.
        job.link =
            direct(job.link.clone()).ok_or_else(|| io::Error::other("Invalid saved link"))?;
        job.path = destination(root, job);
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
}

pub(super) fn run(
    root: PathBuf,
    actions: Receiver<Action>,
    tx: Sender<Notice>,
    replies: Sender<Action>,
) {
    let Ok(jobs) = fs::create_dir_all(&root).and_then(|_| restore(&root)) else {
        let _ = tx.send(Notice::Status(
            "Can't load the download queue. Check app storage.".into(),
        ));
        return;
    };
    let mut queue = Queue {
        root,
        jobs,
        active: HashMap::new(),
        tx,
        replies,
        http: http(),
    };
    dispatch(&mut queue, actions);
}

fn dispatch(queue: &mut Queue, actions: Receiver<Action>) {
    queue.publish();
    for action in actions {
        match action {
            Action::Stop => {
                for slot in queue.active.values() {
                    slot.stopped.store(true, Ordering::Release);
                }
                return;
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
                let Some(link) = direct(link) else {
                    let _ = queue.tx.send(Notice::Status(
                        "This file isn't a direct HTTPS download.".into(),
                    ));
                    continue;
                };
                if queue.jobs.iter().any(|j| j.link.url == link.url) {
                    let _ = queue
                        .tx
                        .send(Notice::Status("Already in Downloads or Library.".into()));
                    continue;
                }
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                let id = queue
                    .jobs
                    .iter()
                    .map(|j| j.id)
                    .chain(queue.active.keys().copied())
                    .max()
                    .unwrap_or_default()
                    .saturating_add(1)
                    .max(now);
                let mut job = Job {
                    id,
                    game,
                    total: link.size,
                    link,
                    done: 0,
                    state: State::Queued,
                    error: String::new(),
                    path: PathBuf::new(),
                };
                job.path = destination(&queue.root, &job);
                queue.jobs.push(job);
            }
            Action::Pause(id) => {
                if let Some(job) = queue
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && matches!(j.state, State::Queued | State::Downloading))
                {
                    job.state = State::Paused;
                    if let Some(slot) = queue.active.get(&id) {
                        slot.stopped.store(true, Ordering::Release);
                    }
                }
            }
            Action::Resume(id) => {
                if let Some(job) = queue
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && matches!(j.state, State::Paused | State::Failed))
                {
                    job.state = State::Queued;
                    job.error.clear();
                }
            }
            Action::Cancel(id) => {
                if let Some(index) = queue
                    .jobs
                    .iter()
                    .position(|j| j.id == id && j.state != State::Complete)
                {
                    let job = queue.jobs.remove(index);
                    if let Some(slot) = queue.active.get(&id) {
                        slot.stopped.store(true, Ordering::Release);
                    }
                    clear_partial(&job.path);
                }
            }
            Action::Finished(id, result) => queue.finish(id, result),
        }
        queue.publish();
    }
}

impl Queue {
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
                job.error = e.into();
            }
        }
    }

    fn publish(&mut self) {
        let mut start = Vec::new();
        for job in &mut self.jobs {
            if self.active.len() + start.len() >= PARALLEL {
                break;
            }
            if job.state == State::Queued && !self.active.contains_key(&job.id) {
                job.state = State::Downloading;
                start.push(job.clone());
            }
        }
        if serde_json::to_vec(&self.jobs)
            .map_err(io::Error::from)
            .and_then(|data| save(&self.root.join("queue.json"), &data))
            .is_err()
        {
            for j in &mut self.jobs {
                if start.iter().any(|x| x.id == j.id) {
                    j.state = State::Failed;
                    j.error = "Can't save the queue. Check free space.".into();
                }
            }
            let _ = self.tx.send(Notice::Status(
                "Can't save the queue. Check free space.".into(),
            ));
            start.clear();
        }
        let _ = self.tx.send(Notice::Jobs(self.jobs.clone()));
        for job in start {
            let tx = self.replies.clone();
            let stopped = Arc::new(AtomicBool::new(false));
            let http = self.http.clone();
            self.active.insert(
                job.id,
                Slot {
                    stopped: stopped.clone(),
                    path: job.path.clone(),
                },
            );
            thread::spawn(move || {
                let result = transfer(&http, &job, &stopped, &tx);
                let _ = tx.send(Action::Finished(job.id, result));
            });
        }
    }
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

fn transfer(
    http: &ureq::Agent,
    job: &Job,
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
    let mut req = http
        .get(&job.link.url)
        .header("Accept-Encoding", "identity");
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
    let strong = if tag.starts_with('"') {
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
            if len.is_some_and(|l| l != n - offset) || (!strong.is_empty() && strong != previous) {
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
                name: "Fixture".into(),
                filename: "data.zip".into(),
                url: "https://example.org/data.zip".into(),
                size: 6,
            },
            done: 0,
            total: 6,
            state: State::Downloading,
            error: String::new(),
            path: PathBuf::new(),
        };
        job.path = destination(root, &job);
        fs::create_dir_all(job.path.parent().unwrap()).unwrap();
        job
    }

    /// The test client bypasses production HTTPS-only routing to use six bytes
    /// served exclusively from loopback. No external files or catalogs are used.
    fn local_transfer(job: &Job, response: &'static str) -> Result<u64, &'static str> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut job = job.clone();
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
            assert!(headers.contains("if-range: \"test\""));
            stream.write_all(response.as_bytes()).unwrap();
        });
        let http = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let result = transfer(&http, &job, &AtomicBool::new(false), &mpsc::channel().0);
        server.join().unwrap();
        result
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
        fs::write(&job.path, b"abcdef").unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Complete);
        job.state = State::Complete;
        save(&ledger, &serde_json::to_vec(&[&job]).unwrap()).unwrap();
        fs::remove_file(job.path).unwrap();
        assert_eq!(restore(&folder.0).unwrap()[0].state, State::Failed);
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
            "game.torrent",
            "file.key",
        ] {
            assert!(direct(Link {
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
            assert!(direct(Link {
                url: value.into(),
                ..link.clone()
            })
            .is_none());
        }
        assert!(direct(link).is_some());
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
        };
        for action in [
            Action::Progress(id, 3, 6),
            Action::Pause(id),
            Action::Resume(id),
            Action::Cancel(id),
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
