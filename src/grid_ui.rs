//! One metadata worker per session. The renderer never waits on the network,
//! key store or cache. Only a game opened by the user can trigger a lookup.
use super::{Action, Game, Model, Route, Row};
use crate::{
    grid_api::{self, Metadata},
    grid_cache::{self, Cache},
    vault,
};
use std::{
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, MutexGuard, Weak,
    },
    time::{Duration, Instant},
};

const OFF: &str = "Connect to look up games you open";
const ON: &str = "Connected • Game details and covers";
const BUSY: &str = "Contacting SteamGridDB…";
const ERROR: &str = "Metadata unavailable. Reopen Romgi3Ds.";
enum Command {
    Connect(String),
    Disconnect,
    Lookup(String),
}
enum Update {
    Ready(Cache),
    Off(&'static str),
    Found(String, Metadata, Option<String>, bool),
    Failed(&'static str),
}

// A request may outlive its activity. Serialize only storage access on the
// worker threads, then check the UI lifetime *inside* the lock. A new session
// will read any write in progress and a late reply cannot undo a disconnect.
fn storage(owner: &Weak<()>) -> Result<MutexGuard<'static, ()>, &'static str> {
    static STORAGE: Mutex<()> = Mutex::new(());
    let guard = STORAGE.lock().map_err(|_| ERROR)?;
    if owner.strong_count() == 0 {
        return Err(ERROR);
    }
    Ok(guard)
}

fn worker(root: PathBuf, rx: Receiver<Command>, tx: Sender<Update>, owner: Weak<()>) {
    let Ok(guard) = storage(&owner) else { return };
    let saved = vault::load_grid(&root);
    let mut key = None;
    let mut cache = Cache::new();
    let initial = match saved {
        Ok(Some(saved)) => {
            key = Some(saved);
            cache = grid_cache::load(&root);
            Update::Ready(cache.clone())
        }
        Ok(None) => Update::Off(OFF),
        Err(e) => Update::Failed(e),
    };
    drop(guard);
    if tx.send(initial).is_err() {
        return;
    }
    while let Ok(command) = rx.recv() {
        let reply = match command {
            Command::Connect(candidate) => match grid_api::verify(&candidate).and_then(|_| {
                let _guard = storage(&owner)?;
                vault::save_grid(&root, &candidate)
            }) {
                Ok(()) => {
                    key = Some(candidate);
                    Update::Ready(cache.clone())
                }
                Err(e) => Update::Failed(e),
            },
            Command::Disconnect => {
                let Ok(_guard) = storage(&owner) else { return };
                key = None;
                cache.clear();
                let removed = vault::clear_grid(&root);
                let deleted = grid_cache::clear(&root);
                Update::Off(if let Err(e) = removed {
                    e
                } else if deleted.is_err() {
                    "Key removed. Could not clear all cached titles."
                } else {
                    OFF
                })
            }
            Command::Lookup(title) => {
                let Some(secret) = key.as_deref() else {
                    if tx.send(Update::Off(OFF)).is_err() {
                        break;
                    }
                    continue;
                };
                match grid_api::lookup(secret, &title) {
                    Ok(data) if !grid_cache::valid(&title, &data) => {
                        Update::Failed("Invalid SteamGridDB metadata.")
                    }
                    Ok(data) => {
                        let Ok(_guard) = storage(&owner) else { return };
                        let evicted = grid_cache::insert(&mut cache, title.clone(), data.clone());
                        let saved = grid_cache::save(&root, &cache).is_ok();
                        Update::Found(title, data, evicted, saved)
                    }
                    Err(e) => Update::Failed(e),
                }
            }
        };
        if tx.send(reply).is_err() {
            break;
        }
    }
}

pub(super) struct GridUi {
    _lifetime: Arc<()>,
    tx: Sender<Command>,
    rx: Receiver<Update>,
    cache: Cache,
    connected: bool,
    busy: bool,
    attempted: Option<String>,
    last_request: Option<Instant>,
    pub(super) status: &'static str,
}

impl GridUi {
    pub(super) fn new(root: PathBuf) -> Self {
        let (tx, requests) = mpsc::channel();
        let (answers, rx) = mpsc::channel();
        let lifetime = Arc::new(());
        let owner = Arc::downgrade(&lifetime);
        let _ = std::thread::Builder::new()
            .name("steamgriddb".into())
            .spawn(move || worker(root, requests, answers, owner));
        Self {
            _lifetime: lifetime,
            tx,
            rx,
            cache: Cache::new(),
            connected: false,
            busy: true,
            attempted: None,
            last_request: None,
            status: "Checking saved key…",
        }
    }
    fn send(&mut self, command: Command) {
        if self.busy {
            return;
        }
        self.busy = self.tx.send(command).is_ok();
        self.status = if self.busy { BUSY } else { ERROR };
    }
    pub(super) fn connect(&mut self, key: String) {
        self.send(Command::Connect(key));
    }
    pub(super) fn disconnect(&mut self) {
        self.send(Command::Disconnect);
    }
    pub(super) fn lookup(&mut self, title: &str, refresh: bool) {
        if self.busy
            || !self.connected
            || title.len() > 512
            || !refresh
                && (self.attempted.as_deref() == Some(title) || self.cache.contains_key(title))
            || title.trim().is_empty()
            || title.contains("://")
            || title.chars().any(char::is_control)
        {
            return;
        }
        if self
            .last_request
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            if refresh {
                self.status = "Wait a moment before refreshing.";
            }
            return;
        }
        self.last_request = Some(Instant::now());
        self.attempted = Some(title.to_owned());
        self.send(Command::Lookup(title.to_owned()));
    }
    pub(super) fn poll(&mut self, current: Option<&str>) {
        if self.busy {
            let update = match self.rx.try_recv() {
                Ok(update) => update,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Update::Failed(ERROR),
            };
            self.busy = false;
            match update {
                Update::Ready(cache) => {
                    self.connected = true;
                    self.cache = cache;
                    self.attempted = None;
                    self.status = ON;
                }
                Update::Off(msg) => {
                    self.cache.clear();
                    self.connected = false;
                    self.attempted = None;
                    self.status = msg;
                }
                Update::Found(title, data, evicted, saved) => {
                    if let Some(old) = evicted {
                        self.cache.remove(&old);
                    }
                    self.cache.insert(title, data);
                    self.status = if saved {
                        ON
                    } else {
                        "Metadata available for this session only."
                    };
                }
                Update::Failed(e) => self.status = e,
            }
        }
        if let Some(title) = current {
            self.lookup(title, false);
        }
    }
}

impl Model {
    pub fn private_input(&self) -> bool {
        matches!(self.route, Route::TorBoxKey | Route::GridKey)
    }
    pub fn grid_status(&self) -> &'static str {
        self.grid.status
    }
    pub fn metadata(&self, game: &Game) -> Option<&Metadata> {
        self.grid.cache.get(&game.title)
    }
    pub fn cover<'a>(&'a self, game: &'a Game) -> &'a str {
        self.metadata(game)
            .and_then(|v| v.cover.as_deref())
            .unwrap_or(&game.art)
    }
    pub(super) fn metadata_row(&self) -> Row {
        if !self.grid.connected {
            return Row::new("SteamGridDB", OFF, 20, Action::Go(Route::GridSettings));
        }
        let mut row = Row::new(
            "Refresh metadata",
            self.grid.status,
            20,
            Action::GridRefresh,
        );
        if let Some(data) = self.metadata(&self.game) {
            row.label = format!("{}  •  SteamGridDB #{}", data.name, data.id);
            let mut hints = Vec::new();
            if let Some(year) = data.year {
                hints.push(year.to_string());
            }
            if data.verified {
                hints.push("Verified".into());
            }
            if let Some(author) = &data.author {
                hints.push(format!("Cover by {author}"));
            }
            hints.push("Refresh".into());
            if self.grid.status == ON || self.grid.attempted.as_deref() != Some(&self.game.title) {
                row.hint = hints.join("   •   ");
            }
            row.art = self.cover(&self.game).to_owned();
        }
        row
    }
    pub(super) fn grid_rows(&self) -> Vec<Row> {
        use Action::{Back, Go};
        if self.grid.busy {
            return vec![Row::new("Back", "You can keep browsing", 21, Back)];
        }
        if self.route == Route::GridDisconnect {
            return vec![
                Row::new("Keep SteamGridDB", "Return to settings", 21, Back),
                Row::new(
                    "Disconnect",
                    "Forget the key and cached metadata",
                    22,
                    Action::GridForget,
                ),
            ];
        }
        let mut rows = vec![Row::new(
            if self.grid.connected {
                "Replace API key"
            } else {
                "Enter API key"
            },
            "SteamGridDB → Preferences → API",
            26,
            Go(Route::GridKey),
        )];
        if self.grid.connected || self.grid.status != OFF {
            rows.push(Row::new(
                "Disconnect",
                "Remove key and metadata from this device",
                22,
                Go(Route::GridDisconnect),
            ));
        }
        rows.push(Row::new("Back", "Return to Romgi3Ds", 21, Back));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Key;
    #[test]
    fn masked_grid_key_never_reaches_history_or_search() {
        let mut m = super::super::tests::fixture();
        m.go(Route::GridSettings);
        m.go(Route::GridKey);
        for c in "private-value".chars() {
            m.input(Key::Char(c));
        }
        assert!(m.private_input());
        assert_eq!(m.masked_key(), "•".repeat(13));
        m.clipboard = true;
        m.input(Key::Back);
        assert!(m.edit.is_empty() && m.query.is_empty() && !m.clipboard);
        assert_eq!(m.route, Route::GridSettings);
    }

    #[test]
    fn deduplicates_lookups_and_keeps_mismatched_results_off_the_current_game() {
        let (tx, rx) = mpsc::channel();
        let (answers, results) = mpsc::channel();
        let mut ui = GridUi {
            _lifetime: Arc::new(()),
            tx,
            rx: results,
            cache: Cache::new(),
            connected: false,
            busy: false,
            attempted: None,
            last_request: None,
            status: OFF,
        };
        ui.poll(Some("Original"));
        assert!(rx.try_recv().is_err());
        ui.connected = true;
        ui.poll(Some("Original"));
        ui.poll(Some("Different"));
        assert!(matches!(rx.try_recv(),Ok(Command::Lookup(q)) if q=="Original"));
        assert!(rx.try_recv().is_err());
        let meta = Metadata {
            id: 10,
            name: "Original".into(),
            year: Some(2001),
            verified: true,
            cover: None,
            author: None,
        };
        assert!(answers
            .send(Update::Found("Original".into(), meta, None, true))
            .is_ok());
        ui.poll(Some("Different"));
        assert!(!ui.cache.contains_key("Different"));
        ui.last_request = None;
        ui.poll(Some("Original"));
        assert!(rx.try_recv().is_err());
        ui.poll(Some("Different"));
        assert!(matches!(rx.try_recv(),Ok(Command::Lookup(q)) if q=="Different"));
        assert!(answers.send(Update::Failed("No unique match")).is_ok());
        ui.poll(Some("Different"));
        ui.last_request = None;
        ui.poll(Some("Different"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn late_reply_loses_storage_access_when_its_session_ends() {
        let session = Arc::new(());
        let owner = Arc::downgrade(&session);
        assert!(storage(&owner).is_ok());
        drop(session);
        let replacement = Arc::new(());
        assert!(storage(&Arc::downgrade(&replacement)).is_ok());
        assert!(storage(&owner).is_err());
    }
}
