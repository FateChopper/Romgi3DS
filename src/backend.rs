//! Asynchronous Romgi v4 catalog and durable direct-download queue.
//! Keep one instance for both displays. No networking or SQLite on the render thread.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::Duration,
};
use url::Url;

mod account;
mod catalog;
mod export;
pub(crate) use export::ExportSource;

// Built-in feeds are identified by their exact canonical URL. Other addresses
// continue through the existing v4 database or manifest importer.
pub(crate) const SWITCH_HOMEBREW: &str = "https://switch.cdn.fortheusers.org/repo.json";
pub(crate) const SWITCH_CATALOGS: [(&str, &str, &str); 3] = [
    (
        "https://raw.githubusercontent.com/blawar/titledb/master/US.en.json",
        "Switch games • US",
        "TitleDB • US English • About 100 MB",
    ),
    (
        "https://raw.githubusercontent.com/blawar/titledb/master/GB.en.json",
        "Switch games • UK",
        "TitleDB • UK English • About 100 MB",
    ),
    (
        SWITCH_HOMEBREW,
        "Switch homebrew",
        "4TU • Games and apps • Up to 16 MiB",
    ),
];
pub(crate) fn switch_base_id(id: &str) -> bool {
    id.len() == 16
        && id.starts_with("01")
        && id.ends_with("000")
        && id.bytes().all(|b| b.is_ascii_hexdigit())
}

// A filename is only a hint of ownership. Never guess from a title, use a
// directory name, or interpret a second ID as the base game for a bundle.
pub(crate) fn switch_file_id(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.contains(['/', '\\'])
        || !["nsp", "nsz", "xci", "xcz"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    {
        return None;
    }
    // The ID is ASCII hex, but adjacent letters and digits can be Unicode.
    let mut ids = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let id = ids.next()?;
    (switch_base_id(id) && ids.next().is_none()).then_some(id)
}

pub(crate) fn switch_cloud_id(link: &Link) -> Option<&str> {
    match &link.target {
        Some(Target::Cloud {
            remote_name: Some(name),
            ..
        }) if *name == link.name => switch_file_id(name),
        _ => None,
    }
}

mod torbox;
pub(crate) use account::Account;
type Keys = Arc<std::sync::RwLock<Option<String>>>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Target {
    Catalog {
        hash: String,
        path: String,
    },
    Cloud {
        torrent: u64,
        file: u64,
        // Old queue records stored only a sanitized filename. Never infer
        // that it was the exact remote leaf, even if it matches today.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remote_name: Option<String>,
    },
}
mod queue;
pub(crate) use catalog::raw_slug;
pub use catalog::{belongs_to, preview, Manifest, SourceInfo};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub slug: String,
    pub title: String,
    pub platform: String,
    pub region: String,
    pub art: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    // Only the explicit catalog fetch action grants this permission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) allow_uncached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    pub name: String,
    pub url: String,
    pub filename: String,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Queued,
    Downloading,
    Paused,
    Failed,
    Complete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    pub game: Game,
    pub link: Link,
    pub done: u64,
    pub total: u64,
    pub state: State,
    pub error: String,
    // Opaque folder selection, never an Android URI. A missing marker on
    // an older completed job means the user has not asked to copy it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) filing: Option<u64>,
    #[serde(skip)]
    pub path: PathBuf,
}

/// One completed private download for the host's SAF worker.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct Filing {
    pub id: u64,
    pub selection_id: u64,
    pub source: ExportSource,
    pub folder: String,
}

pub struct Backend {
    pub account: Account,
    pub games: Vec<Game>,
    pub platforms: Vec<String>,
    pub regions: Vec<String>,
    pub more: bool,
    pub busy: bool,
    pub loading: bool,
    pub details_busy: bool,
    pub status: String,
    pub source: String,
    pub catalogs: Vec<String>,
    pub sources: Vec<SourceInfo>,
    pub slot: u64,
    pub version: String,
    pub catalog_revision: u64,
    pub catalog_error: bool,
    pub jobs: Vec<Job>,
    pub(crate) caching: std::collections::HashMap<u64, u8>,
    pub(crate) completed: Vec<usize>,
    pub(crate) switch_library: std::collections::BTreeMap<String, Vec<usize>>,
    switch_cloud: std::cell::OnceCell<std::collections::BTreeMap<String, Vec<usize>>>,
    pub(crate) queue_loaded: bool,
    pub(crate) queue_error: bool,
    cancel_request: u64,
    pub(crate) cancel_failed: Option<u64>,
    filing_initialized: bool,
    filing_selection: Option<u64>,
    pending_filing: Option<Filing>,
    active_filing: Option<(u64, u64)>,
    pub links: Vec<Link>,
    pub available: bool,
    pub total: usize,
    catalog: Sender<Request>,
    queue: Sender<Action>,
    inbox: Receiver<Notice>,
    query: Query,
    generation: Arc<AtomicU64>,
    selection: u64,
    pending: Option<(String, Option<Manifest>)>,
}

#[derive(Clone)]
struct Query {
    text: String,
    platform: String,
    region: String,
    provider: String,
    switch_files: Option<String>,
    offset: usize,
    limit: usize,
}

enum Request {
    Import(String, Option<Manifest>),
    Switch(String),
    Remove(String),
    Search(u64, Query),
    Details(u64, String, String),
}

enum Action {
    Add(Game, Box<Link>),
    Pause(u64),
    Resume(u64),
    Cancel(u64, u64),
    Caching(u64, Option<u8>),
    Progress(u64, u64, u64),
    Finished(u64, Result<u64, &'static str>),
    SetFiling(Option<u64>),
    RequestFiling(u64, u64),
    FilingFinished(u64, u64, bool),
    Disconnect,
    Stop,
}

struct Metadata {
    total: usize,
    platforms: Vec<String>,
    regions: Vec<String>,
    source: String,
    catalogs: Vec<String>,
    sources: Vec<SourceInfo>,
    slot: u64,
    version: String,
}

enum Notice {
    Catalog(Result<Metadata, String>),
    ImportProgress(String),
    Results(u64, Result<Vec<Game>, String>),
    Details(u64, Result<Vec<Link>, String>),
    QueueUnavailable,
    CancelFailed(u64, u64),
    Jobs(Vec<Job>),
    FileRom(Filing),
    Caching(u64, Option<u8>),
    Progress(u64, u64, u64),
    Status(String),
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.queue.send(Action::Stop);
    }
}

impl Backend {
    pub fn new(root: PathBuf) -> Self {
        // The ring backend cross-compiles with the NDK, without a CMake toolchain.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let (deliver, inbox) = mpsc::channel();
        let (catalog, requests) = mpsc::channel();
        let (queue, actions) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        {
            let tx = deliver.clone();
            let folder = root.clone();
            let current = generation.clone();
            thread::spawn(move || catalog::run(folder, requests, tx, current));
        }
        let replies = queue.clone();
        let (account, init) = Account::start(root.clone(), queue.clone());
        thread::spawn(move || {
            // Recover the key before restarting any interrupted cloud transfers.
            let keys = init.recv().unwrap_or_default();
            queue::run(root, actions, deliver, replies, keys)
        });
        Self {
            account,
            games: Vec::new(),
            platforms: Vec::new(),
            regions: Vec::new(),
            busy: true,
            loading: true,
            more: false,
            status: "Opening catalog…".into(),
            source: String::new(),
            sources: Vec::new(),
            catalogs: Vec::new(),
            slot: 0,
            version: String::new(),
            catalog_revision: 0,
            catalog_error: false,
            jobs: Vec::new(),
            caching: Default::default(),
            completed: Vec::new(),
            switch_library: Default::default(),
            switch_cloud: Default::default(),
            queue_loaded: false,
            queue_error: false,
            cancel_request: 0,
            cancel_failed: None,
            filing_initialized: false,
            filing_selection: None,
            pending_filing: None,
            active_filing: None,
            links: Vec::new(),
            details_busy: false,
            available: false,
            total: 0,
            query: Query {
                text: String::new(),
                platform: String::new(),
                region: String::new(),
                provider: String::new(),
                switch_files: None,
                offset: 0,
                limit: 24,
            },
            selection: 0,
            pending: None,
            catalog,
            queue,
            inbox,
            generation,
        }
    }

    // State and order change only on a Jobs snapshot. Progress messages
    // update byte counts in place and cannot invalidate the completed index.
    pub(crate) fn index_library(&mut self) {
        self.completed.clear();
        self.switch_library.clear();
        self.switch_cloud.take();
        for (i, job) in self.jobs.iter().enumerate().rev() {
            if job.state != State::Complete {
                continue;
            }
            self.completed.push(i);
            let id = match &job.link.target {
                Some(Target::Cloud {
                    remote_name: Some(_),
                    ..
                }) => switch_cloud_id(&job.link),
                // Completed legacy jobs have only their verified local leaf.
                // This is an offline match, never a remote transfer identity.
                _ => switch_file_id(&job.link.filename),
            };
            if let Some(id) = id {
                self.switch_library
                    .entry(id.to_ascii_uppercase())
                    .or_default()
                    .push(i);
            }
        }
    }

    // Keep absolute file indices so identity checks still use the live Link.
    // Rebuild once after an account or library change, shared by both panels.
    pub(crate) fn switch_cloud_matches(&self, id: &str) -> Option<&[usize]> {
        if self.account.busy || !self.account.connected || self.account.files.is_empty() {
            return None;
        }
        let matches = self.switch_cloud.get_or_init(|| {
            let mut matches = std::collections::BTreeMap::<String, Vec<usize>>::new();
            for (i, link) in self.account.files.iter().enumerate() {
                if let Some(title) = switch_cloud_id(link) {
                    matches
                        .entry(title.to_ascii_uppercase())
                        .or_default()
                        .push(i);
                }
            }
            // Narrow duplicate checks to the same torrent and file, then apply
            // the queue's exact identity check (including legacy jobs).
            for (title, indices) in &mut matches {
                let Some(entries) = self.switch_library.get(title) else {
                    continue;
                };
                let mut completed = std::collections::HashMap::<_, Vec<_>>::new();
                for &index in entries {
                    let job = &self.jobs[index];
                    if let Some(Target::Cloud { torrent, file, .. }) = &job.link.target {
                        completed.entry((*torrent, *file)).or_default().push(job);
                    }
                }
                indices.retain(|&i| {
                    let link = &self.account.files[i];
                    let Some(Target::Cloud { torrent, file, .. }) = &link.target else {
                        return false;
                    };
                    !completed
                        .get(&(*torrent, *file))
                        .is_some_and(|jobs| jobs.iter().any(|job| job.same_download(link)))
                });
            }
            matches
        });
        matches.get(id).map(Vec::as_slice)
    }

    pub fn poll(&mut self) {
        if self.account.busy {
            self.switch_cloud.take();
        }
        self.account.poll();
        while let Ok(message) = self.inbox.try_recv() {
            match message {
                Notice::ImportProgress(text) => self.status = text,
                Notice::Catalog(result) => {
                    self.catalog_error = result.is_err();
                    self.catalog_revision += 1;
                    self.loading = false;
                    self.busy = false;
                    match result {
                        Ok(data) => {
                            let switched = self.available && self.slot != data.slot;
                            if switched {
                                self.query.platform.clear();
                                self.query.region.clear();
                                self.query.text.clear();
                                self.query.switch_files = None;
                            }
                            if switched || !data.sources.iter().any(|s| s.id == self.query.provider)
                            {
                                self.query.provider.clear();
                            }
                            self.catalogs = data.catalogs;
                            self.sources = data.sources;
                            self.slot = data.slot;
                            self.version = data.version;
                            self.total = data.total;
                            self.source = data.source;
                            self.platforms = data.platforms;
                            self.regions = data.regions;
                            self.status = format!("{} titles in catalog", self.total);
                            self.available = true;
                            self.games.clear();
                            self.query.offset = 0;
                            self.request_page();
                        }
                        Err(e) => {
                            self.status = e;
                            if self.available {
                                self.request_page();
                            }
                        }
                    }
                    if let Some((source, reviewed)) = self.pending.take() {
                        self.refresh(source, reviewed);
                    }
                }
                Notice::Results(id, result) if id == self.generation.load(Ordering::Relaxed) => {
                    self.busy = false;
                    match result {
                        Ok(mut games) => {
                            self.more = games.len() > self.query.limit;
                            games.truncate(self.query.limit);
                            self.games = games;
                        }
                        Err(e) => self.status = e,
                    }
                }
                Notice::Details(id, result) if id == self.selection => {
                    self.details_busy = false;
                    match result {
                        Ok(links) => self.links = links,
                        Err(e) => self.status = e,
                    }
                }
                Notice::QueueUnavailable => {
                    self.queue_error = true;
                    self.status = "Can't load the download queue. Check app storage.".into();
                }
                Notice::Jobs(jobs) => {
                    self.queue_error = false;
                    self.queue_loaded = true;
                    self.caching.retain(|id, _| {
                        jobs.iter()
                            .any(|j| j.id == *id && j.state == State::Downloading)
                    });
                    self.jobs = jobs;
                    // A job may finish while cancellation is being attempted.
                    if self.cancel_failed.is_some_and(|id| {
                        !self
                            .jobs
                            .iter()
                            .any(|j| j.id == id && j.state != State::Complete)
                    }) {
                        self.cancel_failed = None;
                    }
                    self.index_library();
                }
                Notice::CancelFailed(id, request) if request == self.cancel_request => {
                    self.cancel_failed = Some(id);
                }
                Notice::FileRom(task) if Some(task.selection_id) == self.filing_selection => {
                    self.pending_filing = Some(task);
                }
                Notice::Caching(id, percent) => {
                    if let Some(percent) = percent {
                        self.caching.insert(id, percent);
                    } else {
                        self.caching.remove(&id);
                    }
                }
                Notice::Progress(id, done, total) => {
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                        job.done = done;
                        job.total = total;
                    }
                }
                Notice::Status(text) => self.status = text,
                _ => {} // A newer page or detail selection has superseded this result.
            }
        }
    }

    /// Accept a local path or HTTPS URL to a v4 SQLite database, optionally gzipped.
    /// No background fetches until explicitly requested, even on restart.
    pub fn refresh(&mut self, source: String, reviewed: Option<Manifest>) {
        if self.loading {
            self.pending = Some((source, reviewed));
            return;
        }
        self.catalog_change(
            Request::Import(source.trim().to_owned(), reviewed),
            "Importing catalog…",
        );
    }

    pub fn switch(&mut self, source: String) {
        self.catalog_change(Request::Switch(source), "Opening saved catalog…");
    }

    pub fn remove(&mut self, source: String) {
        self.catalog_change(Request::Remove(source), "Removing saved copy…");
    }

    fn catalog_change(&mut self, command: Request, message: &str) {
        if self.loading {
            return;
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.selection += 1;
        self.details_busy = false;
        self.links.clear();
        self.catalog_error = false;
        self.status = message.into();
        self.loading = true;
        self.busy = true;
        if self.catalog.send(command).is_ok() {
            // Browse is reachable during import. Retire the old page while its
            // links are unavailable. A failed change reissues the same query.
            self.games.clear();
            self.more = false;
        } else {
            self.status = "Catalog unavailable. Restart Romgi3Ds.".into();
            self.catalog_error = true;
            self.busy = false;
            self.loading = false;
        }
    }

    pub fn filter_source(&mut self, provider: String) {
        self.set_filter(provider, None);
    }

    pub(crate) fn filter_switch_files<'a>(&mut self, local: impl Iterator<Item = &'a str>) {
        let mut ids: Vec<_> = local.collect();
        ids.extend(self.switch_library.keys().map(String::as_str));
        let cloud: Vec<_> = self
            .account
            .files
            .iter()
            .filter(|_| self.account.connected && !self.account.busy)
            .filter_map(switch_cloud_id)
            .map(str::to_ascii_uppercase)
            .collect();
        ids.extend(cloud.iter().map(String::as_str));
        let json = serde_json::to_string(&ids).unwrap();
        self.set_filter(String::new(), Some(json));
    }

    pub(crate) fn matched_switch_only(&self) -> bool {
        self.query.switch_files.is_some()
    }

    fn set_filter(&mut self, provider: String, files: Option<String>) {
        self.query.switch_files = files;
        self.selection += 1;
        self.details_busy = false;
        self.links.clear();
        self.query.provider = provider;
        self.query.offset = 0;
        if self.available && !self.loading {
            self.request_page();
        }
    }

    pub fn filter_id(&self) -> &str {
        &self.query.provider
    }

    pub fn search(
        &mut self,
        query: String,
        platform: String,
        region: String,
        offset: usize,
        limit: usize,
    ) {
        self.query = Query {
            text: query.trim().chars().take(128).collect(),
            platform,
            region,
            provider: std::mem::take(&mut self.query.provider),
            switch_files: self.query.switch_files.take(),
            offset: offset.min(i32::MAX as usize),
            limit: limit.clamp(1, 200),
        };
        if self.available && !self.loading {
            self.request_page();
        }
    }

    fn request_page(&mut self) {
        self.games.clear();
        self.more = false;
        let id = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.busy = true;
        let _ = self.catalog.send(Request::Search(id, self.query.clone()));
    }

    pub fn details(&mut self, slug: String) {
        self.selection += 1;
        self.links.clear();
        self.details_busy = self.available && !self.loading;
        if self.details_busy {
            let _ = self.catalog.send(Request::Details(
                self.selection,
                slug,
                self.query.provider.clone(),
            ));
        }
    }

    pub fn enqueue(&mut self, game: Game, link: Link) {
        let _ = self.queue.send(Action::Add(game, Box::new(link)));
    }
    pub fn pause(&mut self, id: u64) {
        let _ = self.queue.send(Action::Pause(id));
    }
    pub fn resume(&mut self, id: u64) {
        let _ = self.queue.send(Action::Resume(id));
    }
    pub fn cancel(&mut self, id: u64) {
        // New intent supersedes the previous failure even if its notice is
        // still in flight. Never use catalog status or a global UI hint.
        self.cancel_request = self.cancel_request.wrapping_add(1);
        self.cancel_failed = None;
        if self
            .queue
            .send(Action::Cancel(id, self.cancel_request))
            .is_err()
        {
            self.cancel_failed = Some(id);
        }
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Backend {
    pub(crate) fn filing_selection(&self) -> Option<u64> {
        self.filing_selection
    }

    /// Only call after Android has resolved the persisted tree grant.
    pub(crate) fn set_filing_enabled(&mut self, selection: Option<u64>) {
        let selection = selection.filter(|id| (1..=i64::MAX as u64).contains(id));
        if self.filing_initialized && self.filing_selection == selection {
            return;
        }
        self.filing_initialized = true;
        self.pending_filing = None;
        self.filing_selection = selection;
        let _ = self.queue.send(Action::SetFiling(selection));
    }

    pub(crate) fn request_filing(&mut self, id: u64) -> bool {
        let Some(selection) = self.filing_selection else {
            return false;
        };
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
            return false;
        };
        if !job.can_file()
            || job.filing.is_some()
            || self
                .queue
                .send(Action::RequestFiling(id, selection))
                .is_err()
        {
            return false;
        }
        job.filing = Some(selection);
        true
    }

    pub(crate) fn next_filing(&mut self) -> Option<Filing> {
        if self.active_filing.is_some() {
            return None;
        }
        let task = self.pending_filing.take()?;
        self.active_filing = Some((task.id, task.selection_id));
        Some(task)
    }

    pub(crate) fn filing_finished(&mut self, id: u64, saved: bool) {
        if let Some((active, selection)) = self.active_filing {
            if active == id {
                self.active_filing = None;
                let _ = self
                    .queue
                    .send(Action::FilingFinished(id, selection, saved));
            }
        }
    }
}

/// Shared transport policy, including every redirect. No unbounded server waits.
pub fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(25)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .build()
        .into()
}

pub(crate) fn https(input: &str) -> Option<Url> {
    if input.len() > 8192 || input.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(input).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn save(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".new");
    let mut out = File::create(&tmp)?;
    out.write_all(data)?;
    out.sync_all()?;
    fs::rename(tmp, path)
}

#[cfg(test)]
pub(crate) use tests::{fixture_manifest, test_dir};
#[cfg(test)]
mod tests;
