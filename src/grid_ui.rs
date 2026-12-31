//! One metadata worker per session. The renderer never waits on the network,
//! key store or cache. Only a game opened by the user can trigger a lookup.
use super::{Action, ApiProvider, Game, Model, Route, Row};
use crate::{
    grid_api::{self, lookup_allowed, Metadata},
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
const SKIPPED: &str = "Skipped lookup to keep paths and links private.";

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
            || !lookup_allowed(title)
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
    fn title_status(&self, title: &str) -> &'static str {
        if self.attempted.as_deref().is_some_and(|last| last != title) {
            "Waiting to look up this title…"
        } else {
            self.status
        }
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
        if !lookup_allowed(&self.game.title) {
            return Row::new("SteamGridDB", SKIPPED, 20, Action::Go(Route::GridSettings));
        }
        let mut row = Row::new(
            "Refresh metadata",
            self.grid.title_status(&self.game.title),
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
            "SteamGridDB / Preferences / API",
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
        rows.push(Row::new(
            "Get API keys",
            "Open SteamGridDB in your browser",
            17,
            Action::GetKeys(ApiProvider::SteamGridDB),
        ));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Key;

    #[test]
    fn grid_settings_offer_the_provider_link_without_moving_existing_actions() {
        let mut m = super::super::tests::fixture();
        m.go(Route::GridSettings);
        m.grid.busy = false;
        for connected in [false, true] {
            m.grid.connected = connected;
            m.grid.status = if connected { ON } else { OFF };
            let rows = m.rows();
            assert_eq!(rows[0].action, Action::Go(Route::GridKey));
            if connected {
                assert_eq!(rows[1].action, Action::Go(Route::GridDisconnect));
            }
            let back = 1 + usize::from(connected);
            assert_eq!(rows[back].action, Action::Back);
            assert_eq!(rows[back + 1].label, "Get API keys");
            assert_eq!(
                rows[back + 1].action,
                Action::GetKeys(ApiProvider::SteamGridDB)
            );
            m.act(rows[back + 1].action);
            assert_eq!(m.key_page.take(), Some(ApiProvider::SteamGridDB));
            assert_eq!(m.route, Route::GridSettings);
        }
        m.go(Route::GridDisconnect);
        let rows = m.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].action, Action::Back);
        assert_eq!(rows[1].action, Action::GridForget);
    }

    #[test]
    fn grid_forget_requires_a_new_press_after_confirmation_is_visible() {
        use crate::{model::Role, view::View};
        let (mut m, _, _) = cached_game();
        let root = m.root.clone();
        vault::save_grid(&root, "synthetic-grid").unwrap();
        grid_cache::save(&root, &m.grid.cache).unwrap();
        m.grid = GridUi::new(root.clone());
        let wait = |m: &mut Model| {
            let start = Instant::now();
            while m.grid.busy {
                m.grid.poll(None);
                assert!(start.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        wait(&mut m);
        assert!(m.grid.connected && !m.grid.cache.is_empty());
        m.go(Route::GridSettings);
        m.input(Key::Down);
        assert_eq!(m.rows()[m.cursor].action, Action::Go(Route::GridDisconnect));
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let draw = |view: &mut View, m: &mut Model| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, Role::Solo, rect, 1.);
            });
            m.present_cloud_focus(view.cloud_focus(m), m.ticks);
        };
        m.set_input_origin(Some(0));
        draw(&mut view, &mut m);
        let batch = [Key::Ok, Key::Down, Key::Submit].map(|key| key.pressed_at(100_000_000));
        view.input(&mut m, &batch, 1., 0.2);
        wait(&mut m);
        let saved = || {
            (
                vault::load_grid(&root).unwrap().is_some(),
                grid_cache::load(&root).len(),
            )
        };
        assert_eq!(saved(), (true, 1));
        assert_eq!((m.route, m.cursor), (Route::GridDisconnect, 1));
        draw(&mut view, &mut m);
        view.input(&mut m, &[], 1., 0.3);
        view.input(
            &mut m,
            &[Key::Tap(450., 315.).pressed_at(100_000_000)],
            1.,
            0.6,
        );
        assert_eq!(m.route, Route::GridDisconnect);
        view.input(&mut m, &[Key::Back], 1., 0.7);
        assert_eq!((m.route, m.cursor), (Route::GridSettings, 1));
        view.input(&mut m, &[Key::Ok, Key::Ok], 1., 0.8);
        assert_eq!(m.route, Route::GridSettings);
        assert_eq!(saved(), (true, 1));
        view.input(&mut m, &[Key::Ok], 1., 0.9);
        draw(&mut view, &mut m);
        view.input(&mut m, &[Key::Down], 1., 1.);
        view.input(&mut m, &[Key::Submit.pressed_at(1_300_000_000)], 1., 1.4);
        assert_eq!(m.route, Route::GridDisconnect);
        draw(&mut view, &mut m);
        view.input(&mut m, &[Key::Submit.pressed_at(1_500_000_000)], 1., 1.6);
        wait(&mut m);
        assert_eq!(m.route, Route::GridSettings);
        assert_eq!(saved(), (false, 0));
    }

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

    const PORTRAIT: &str =
        "https://cdn2.steamgriddb.com/file/sgdb-cdn/grid/1234567890abcdef1234567890abcdef.png";

    fn cached_game() -> (Model, Receiver<Command>, Sender<Update>) {
        let mut m = super::super::tests::fixture();
        let (tx, requests) = mpsc::channel();
        let (answers, rx) = mpsc::channel();
        m.grid.tx = tx;
        m.grid.rx = rx;
        m.grid.busy = true;
        m.game.title = "Meadow (USA)".into();
        m.game.art = "https://example.org/details.jpg".into();
        let data = Metadata {
            id: 21,
            name: "Meadow".into(),
            year: Some(2001),
            verified: true,
            cover: Some(PORTRAIT.into()),
            author: Some("Artist".into()),
        };
        let cache = Cache::from([(m.game.title.clone(), data)]);
        assert!(answers.send(Update::Ready(cache)).is_ok());
        m.grid.poll(None);
        (m, requests, answers)
    }

    #[test]
    fn paths_and_signed_links_stay_local_even_on_refresh() {
        let (mut m, requests, _answers) = cached_game();
        for title in [
            "  /storage/emulated/0/Personal/Game.3ds",
            "~/Games/Game.3ds",
            "../Games/Game.3ds",
            "./Game.3ds",
            r"C:\Games\Game.3ds",
            "D:/Games/Game.3ds",
            "FILE:/private/Game.3ds",
            "content://provider/document/7",
            "cdn.example.org/file?signature=private",
            "magnet:?xt=private",
            "roms/Private/Game.3ds",
            "Games/My Game.zip",
            "personal/sub/folder",
            "cdn.example.org/path",
            "http:private.example.org/path",
            "https%3A%2F%2Fexample.org%2Fsecret",
            "file%3A%2Fprivate",
            "Game #token=private",
            "Game? Who?signature=private",
        ] {
            m.game.title = title.into();
            m.grid.poll(Some(title));
            m.act(Action::GridRefresh);
            assert!(requests.try_recv().is_err());
            assert_eq!(m.metadata_row().hint, SKIPPED);
        }
        assert!(m.grid.last_request.is_none());
        for title in [
            "Fate/stay night",
            ".hack//G.U.",
            "Who? Me!",
            "Game: Deluxe",
            "Pokémon Red/Blue",
        ] {
            assert!(lookup_allowed(title));
        }
    }

    #[test]
    fn preferred_cover_keeps_the_correct_original_for_each_screen() {
        let (mut m, _, _) = cached_game();
        let entry = |art: &str| Game {
            art: art.into(),
            ..m.game.clone()
        };
        m.backend.available = true;
        m.backend.games = vec![Game::default(), entry("https://example.org/browse.jpg")];
        m.prefs.stars = vec![Game::default(), entry("https://example.org/star.jpg")];
        for (route, action, original) in [
            (
                Route::Browse,
                Action::Open(1),
                "https://example.org/browse.jpg",
            ),
            (
                Route::Favorite,
                Action::Open(1),
                "https://example.org/star.jpg",
            ),
            (Route::Game, Action::Save, "https://example.org/details.jpg"),
        ] {
            m.go(route);
            let rows = m.rows();
            let index = rows.iter().position(|row| row.action == action).unwrap();
            assert_eq!(rows[index].art, PORTRAIT);
            assert_eq!(m.original_cover(index, action), Some(original));
            if route == Route::Browse {
                // Filter controls shift the row relative to its game index.
                assert_ne!(index, 1);
                assert_eq!(m.original_cover(0, rows[0].action), None);
            }
        }
    }

    #[test]
    fn refresh_retains_cached_cover_on_failure_and_honors_a_title_only_update() {
        let (mut m, requests, answers) = cached_game();
        m.go(Route::Game);
        let title = m.game.title.clone();
        m.grid.poll(Some(&title));
        assert!(requests.try_recv().is_err());
        m.act(Action::GridRefresh);
        assert!(matches!(requests.try_recv(), Ok(Command::Lookup(q)) if q == title));
        assert!(answers.send(Update::Failed("Offline")).is_ok());
        m.grid.poll(Some(&title));
        assert_eq!(m.cover(&m.game), PORTRAIT);
        assert_eq!(m.metadata_row().hint, "Offline");

        m.grid.last_request = None;
        m.act(Action::GridRefresh);
        assert!(matches!(requests.try_recv(), Ok(Command::Lookup(q)) if q == title));
        let mut updated = m.metadata(&m.game).unwrap().clone();
        updated.year = Some(2002);
        updated.cover = None;
        updated.author = None;
        assert!(answers
            .send(Update::Found(title.clone(), updated, None, true))
            .is_ok());
        m.grid.poll(Some(&title));
        assert_eq!(m.cover(&m.game), "https://example.org/details.jpg");
        assert!(m.metadata_row().hint.contains("2002"));
        assert!(requests.try_recv().is_err());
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
        assert_eq!(ui.title_status("Different"), "No unique match");
        assert_ne!(ui.title_status("Another"), "No unique match");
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
