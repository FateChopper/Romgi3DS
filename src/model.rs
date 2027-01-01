use crate::backend::{Backend, ExportSource, Game, State};
use serde::{Deserialize, Serialize};
#[path = "catalog_ui.rs"]
mod catalog_ui;
#[path = "grid_ui.rs"]
mod grid_ui;
#[path = "switch_ui.rs"]
mod switch_ui;
use grid_ui::GridUi;
pub(crate) use switch_ui::SwitchFiles;
#[path = "torbox_ui.rs"]
mod torbox_ui;
#[path = "update_ui.rs"]
mod update_ui;
use catalog_ui::{CatalogAction, CatalogUi};
use std::{fs, path::PathBuf};
use torbox_ui::{TorBoxAction, TorBoxUi};
use update_ui::UpdateUi;

fn caching_status(percent: u8) -> String {
    if percent == 0 {
        "Waiting for TorBox".into()
    } else {
        format!("TorBox caching   •   {percent}%")
    }
}

pub const HOME: [(&str, &str); 8] = [
    ("Browse", "Find games by system and region"),
    ("Search", "Look up a title"),
    ("Downloads", "Manage your queue"),
    ("Library", "Your downloaded games"),
    ("Favorites", "Games you saved for later"),
    ("Catalog", "Add or refresh a source"),
    ("Music", "Tide Pool"),
    ("Settings", "Screens, motion and sound"),
];
pub const PAGE: usize = 16;
pub const DEFAULT_CATALOG: &str =
    "https://raw.githubusercontent.com/caprado/romgi/main/db/version.json";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Solo,
    Controls,
    Hero,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiProvider {
    TorBox,
    SteamGridDB,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Browse,
    Search,
    Source,
    EditSource,
    Catalogs,
    CatalogOptions,
    CatalogSources,
    ReviewCatalog,
    RemoveCatalog,
    LocalGuide,
    TorBox,
    TorBoxKey,
    GridSettings,
    GridKey,
    GridDisconnect,
    TorBoxFiles,
    TorBoxReview,
    TorBoxDisconnect,
    Downloads,
    Library,
    Favorite,
    Music,
    Settings,
    Game,
    Transfer,
    Platform,
    Region,
    Confirm,
    Updates,
}
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Ok,
    Submit,
    Back,
    Prev,
    Next,
    Search,
    Star,
    Home,
    OneScreen,
    Reconnect,
    Delete,
    Char(char),
    Tap(f32, f32),
    // Native input retains the initial press time until the hit is resolved.
    TimedTap((f32, f32), (f32, f32), i64),
    TimedOk(i64),
    TimedSubmit(i64),
    TimedNext(i64),
}
impl Key {
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn pressed_at(self, nanos: i64) -> Self {
        match self {
            Self::Ok => Self::TimedOk(nanos),
            Self::Submit => Self::TimedSubmit(nanos),
            Self::Next => Self::TimedNext(nanos),
            Self::Tap(x, y) => Self::TimedTap((x, y), (x, y), nanos),
            _ => self,
        }
    }

    pub(crate) fn recovery_action(self) -> Option<Action> {
        match self {
            Self::OneScreen => Some(Action::OneScreen),
            Self::Reconnect => Some(Action::Reconnect),
            _ => None,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub reduce: bool,
    pub swap: bool,
    pub dual: bool,
    pub activity_first: bool,
    pub volume: u8,
    pub muted: bool,
    pub high: bool,
    pub auto_updates: bool,
    pub stars: Vec<Game>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            reduce: false,
            swap: false,
            dual: true,
            activity_first: false,
            volume: 40,
            muted: false,
            high: true,
            auto_updates: true,
            stars: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Go(Route),
    Back,
    Home,
    Edit,
    Catalog(CatalogAction),
    Cloud(TorBoxAction),
    ScanSwitch,
    CheckSwitchFiles,
    MatchedSwitch,
    SwitchCloud(usize),
    Open(usize),
    Link(usize),
    Job(u64),
    Pause,
    Resume,
    Cancel,
    Confirm,
    Save,
    Platform(usize),
    Region(usize),
    Clear,
    Toggle,
    Swap,
    Dual,
    OneScreen,
    Reconnect,
    SetActivityFirst(bool),
    GridRefresh,
    GridForget,
    Motion,
    Rate,
    Volume(i8),
    Page(i32),
    Key(usize),
    Select(usize),
    Focus(usize),
    Export,
    ChooseFolder,
    DisconnectFolder,
    CopyToFolder(u64),
    CheckUpdates,
    ApplyUpdate(u64),
    AutoUpdates,
    GetKeys(ApiProvider),
    Nothing,
}
impl Route {
    pub(crate) fn is_confirmation(self) -> bool {
        matches!(
            self,
            Self::TorBoxReview
                | Self::TorBoxDisconnect
                | Self::GridDisconnect
                | Self::Confirm
                | Self::RemoveCatalog
        )
    }
}

impl Action {
    pub(crate) fn file_destination(self) -> bool {
        matches!(self, Self::Export | Self::CopyToFolder(_))
    }

    pub(crate) fn confirms_choice(self) -> bool {
        matches!(
            self,
            Self::Confirm
                | Self::Catalog(CatalogAction::Delete)
                | Self::GridForget
                | Self::Cloud(
                    TorBoxAction::Download | TorBoxAction::Fetch | TorBoxAction::Disconnect
                )
        )
    }
}

pub struct Row {
    pub label: String,
    pub hint: String,
    pub icon: usize,
    pub art: String,
    pub action: Action,
}

/// A positional action describes where an item is, not which item was
/// rendered. Keep an exact identity only for the visible index-based rows.
#[derive(PartialEq, Eq)]
pub(crate) enum RowIdentity {
    Text(String),
    Link(crate::backend::Link),
    Transfer(u64),
}

impl Row {
    fn new(label: impl Into<String>, hint: impl Into<String>, icon: usize, action: Action) -> Self {
        Self {
            label: label.into(),
            hint: hint.into(),
            icon,
            art: String::new(),
            action,
        }
    }
    fn game(g: &Game, a: Action, cover: &str) -> Self {
        let mut r = Self::new(
            &g.title,
            format!("{}   {}", g.platform.to_uppercase(), g.region),
            20,
            a,
        );
        cover.clone_into(&mut r.art);
        r
    }
}
/// Only rows in the current viewport are formatted for unbounded lists.
/// Keep absolute indices so selection and touch remain stable while scrolling.
pub struct RowWindow {
    pub start: usize,
    pub total: usize,
    pub items: Vec<Row>,
}
impl RowWindow {
    fn start(first: usize, cursor: usize, count: usize, total: usize) -> usize {
        first
            .min(cursor)
            .max(cursor.saturating_add(1).saturating_sub(count))
            .min(total.saturating_sub(count))
    }

    pub fn get(&self, index: usize) -> Option<&Row> {
        self.items.get(index.checked_sub(self.start)?)
    }
}

// Shared by the two panels. Only a visible controls or solo frame can
// authorize the action belonging to this page and (for updates) revision.
#[derive(Clone, Copy)]
struct VisibleAction {
    serial: u64,
    action: Action,
    target: Option<u64>,
    after: f64,
}

struct VisibleLink {
    index: usize,
    link: crate::backend::Link,
    row_y: f32,
    since: f64,
    focused_since: Option<f64>,
}

// A frame can be in flight while the other panel changes the selection,
// even moving away and back to the same row within one input batch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CloudFocus {
    serial: u64,
    cursor: usize,
    revision: u64,
}

pub struct Model {
    pub backend: Backend,
    pub prefs: Prefs,
    pub root: PathBuf,
    pub route: Route,
    pub cursor: usize,
    history: Vec<(Route, usize)>,
    pub serial: u64,
    pub reverse: bool,
    pub offset: usize,
    pub query: String,
    pub platform: String,
    pub region: String,
    pub edit: String,
    input_origin_ns: Option<i64>,
    pub(crate) route_changed_at: f64,
    // Export and Copy can be visible together, with different start times.
    visible: [Option<VisibleAction>; 2],
    visible_links: Vec<VisibleLink>,
    cloud_focus_since: Option<f64>,
    focus_revision: u64,
    catalog: CatalogUi,
    cloud: TorBoxUi,
    grid: GridUi,
    updates: UpdateUi,
    pub game: Game,
    pub job: u64,
    pub exit: bool,
    pub linked: bool,
    pub reconnect: bool,
    pub(crate) recovery_id: u64,
    pub display_status: String,
    pub shift: bool,
    pub symbols: bool,
    pub keys: Vec<String>,
    pub clipboard: bool,
    pub(crate) key_page: Option<ApiProvider>,
    pub(crate) key_button_focused: bool,
    pub picked: f64,
    pub direction: f32,
    pub ticks: f64,
    pub hint: String,
    pub export: Option<ExportSource>,
    pub(crate) pending_folder: Option<i32>,
    pub(crate) folder_busy: bool,
    pub(crate) folder_ready: bool,
    pub(crate) folder_status: String,
    pub(crate) scan_switch_folder: bool,
    pub(crate) scanning_switch: bool,
    switch_files: Option<Result<SwitchFiles, String>>,
}
impl Model {
    pub fn new(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        let mut prefs: Prefs = fs::read(root.join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        prefs.volume = prefs.volume.min(100);
        let mut backend = Backend::new(root.clone());
        backend.search(String::new(), String::new(), String::new(), 0, PAGE);
        Self {
            grid: GridUi::new(root.clone()),
            updates: UpdateUi::new(prefs.auto_updates),
            backend,
            prefs,
            root,
            route: Route::Home,
            cursor: 0,
            history: vec![],
            serial: 1,
            reverse: false,
            offset: 0,
            query: String::new(),
            platform: String::new(),
            region: String::new(),
            edit: String::new(),
            input_origin_ns: None,
            route_changed_at: 0.,
            visible: [None; 2],
            visible_links: Vec::new(),
            cloud_focus_since: None,
            focus_revision: 0,
            catalog: CatalogUi::default(),
            cloud: TorBoxUi::default(),
            game: Game::default(),
            job: 0,
            exit: false,
            linked: false,
            reconnect: false,
            recovery_id: 0,
            display_status: "Looking for a second display".into(),
            shift: false,
            symbols: false,
            keys: vec![],
            clipboard: false,
            key_page: None,
            key_button_focused: false,
            picked: -2.,
            direction: 0.,
            ticks: 0.,
            hint: String::new(),
            export: None,
            pending_folder: None,
            folder_busy: false,
            folder_ready: false,
            folder_status: "Choose your ROMs folder".into(),
            scan_switch_folder: false,
            scanning_switch: false,
            switch_files: None,
        }
    }
    pub fn poll(&mut self) {
        let revision = self.backend.catalog_revision;
        let slot = self.backend.slot;
        let checking = self.backend.account.busy;
        let saved = self.backend.switch_library.len();
        self.backend.poll();
        if self.backend.matched_switch_only()
            && ((checking && !self.backend.account.busy)
                || saved != self.backend.switch_library.len())
        {
            self.apply_switch_filter();
        }
        self.poll_catalog(revision, slot);
        self.grid
            .poll((self.route == Route::Game).then_some(self.game.title.as_str()));
    }
    fn persist(&mut self) {
        let tmp = self.root.join("preferences.tmp");
        if fs::write(&tmp, serde_json::to_vec(&self.prefs).unwrap())
            .and_then(|_| fs::rename(tmp, self.root.join("preferences.json")))
            .is_err()
        {
            self.hint = "Could not save your settings".into();
        }
    }
    pub fn tint(&self) -> [f32; 3] {
        let i = self.icon();
        [
            [0.10, 0.78, 0.94],
            [1., 0.71, 0.13],
            [0.37, 0.54, 0.95],
            [0.19, 0.84, 0.62],
            [0.99, 0.42, 0.63],
            [0.05, 0.64, 0.99],
            [0.61, 0.42, 0.95],
            [0.45, 0.76, 0.95],
        ][i]
    }
    pub fn icon(&self) -> usize {
        match self.route {
            Route::Home => self.cursor,
            Route::Search => 1,
            Route::Downloads | Route::Transfer | Route::Confirm => 2,
            Route::Library | Route::Game => 3,
            Route::Favorite => 4,
            Route::Source
            | Route::EditSource
            | Route::Catalogs
            | Route::CatalogOptions
            | Route::CatalogSources
            | Route::ReviewCatalog
            | Route::RemoveCatalog
            | Route::LocalGuide => 5,
            Route::Music => 6,
            Route::GridSettings | Route::GridKey | Route::GridDisconnect => 7,
            Route::Settings
            | Route::Updates
            | Route::TorBox
            | Route::TorBoxKey
            | Route::TorBoxDisconnect => 7,
            Route::TorBoxReview | Route::TorBoxFiles => 2,
            _ => 0,
        }
    }
    pub fn title(&self) -> &str {
        match self.route {
            Route::Home => "Main menu",
            Route::EditSource => "Catalog address",
            Route::Catalogs => "Saved catalogs",
            Route::CatalogOptions => "Catalog options",
            Route::CatalogSources => "Sources",
            Route::ReviewCatalog => "Review catalog",
            Route::RemoveCatalog => "Remove catalog?",
            Route::LocalGuide => "Local files",
            Route::GridSettings => "SteamGridDB",
            Route::Updates => "App updates",
            Route::GridKey => "SteamGridDB API key",
            Route::GridDisconnect => "Disconnect SteamGridDB?",
            Route::TorBox => "TorBox",
            Route::TorBoxKey => "TorBox API key",
            Route::TorBoxFiles => "TorBox files",
            Route::TorBoxReview => "Download with TorBox?",
            Route::TorBoxDisconnect => "Disconnect TorBox?",
            Route::Game => "Game details",
            Route::Transfer => "File details",
            Route::Confirm => "Cancel download?",
            Route::Platform => "System",
            Route::Region => "Region",
            _ => HOME[self.icon()].0,
        }
    }
    pub fn starred(&self) -> bool {
        self.prefs.stars.iter().any(|g| g.slug == self.game.slug)
    }
    pub fn editing(&self) -> bool {
        matches!(
            self.route,
            Route::Search | Route::EditSource | Route::TorBoxKey | Route::GridKey
        )
    }
    pub(crate) fn key_provider(&self) -> Option<ApiProvider> {
        match self.route {
            Route::TorBox | Route::TorBoxKey => Some(ApiProvider::TorBox),
            Route::GridSettings | Route::GridKey => Some(ApiProvider::SteamGridDB),
            _ => None,
        }
    }
    pub fn window(&self, first: usize, cursor: usize, count: usize) -> RowWindow {
        self.large_window(first, cursor, count).unwrap_or_else(|| {
            let items = self.rows();
            RowWindow {
                start: 0,
                total: items.len(),
                items,
            }
        })
    }

    pub(crate) fn row_identity(&self, action: Action) -> Option<RowIdentity> {
        use Action::*;
        let b = &self.backend;
        let text = match action {
            Pause | Resume | Confirm | Export | CopyToFolder(_) => {
                return self.transfer_target(action).map(RowIdentity::Transfer)
            }
            Platform(i) => i.checked_sub(1).and_then(|i| b.platforms.get(i)),
            Region(i) => i.checked_sub(1).and_then(|i| b.regions.get(i)),
            Open(i) => (if self.route == Route::Favorite {
                &self.prefs.stars
            } else {
                &b.games
            })
            .get(i)
            .map(|game| &game.slug),
            Catalog(CatalogAction::Select(i)) => b.catalogs.get(i),
            Catalog(CatalogAction::Filter(i)) => i
                .checked_sub(1)
                .and_then(|i| b.sources.get(i))
                .map(|source| &source.id),
            Link(i) => return b.links.get(i).cloned().map(RowIdentity::Link),
            SwitchCloud(i) | Cloud(TorBoxAction::Select(i)) => {
                return b.account.files.get(i).cloned().map(RowIdentity::Link)
            }
            _ => None,
        };
        text.cloned().map(RowIdentity::Text)
    }

    fn large_window(&self, first: usize, cursor: usize, count: usize) -> Option<RowWindow> {
        let b = &self.backend;
        let total = match self.route {
            Route::Game => {
                return Some(self.switch_window(self.switch_title_id()?, first, cursor, count))
            }
            Route::Platform => b.platforms.len() + 1,
            Route::Region => b.regions.len() + 1,
            Route::Favorite => self.prefs.stars.len().max(1),
            Route::Downloads => b.jobs.len().max(1) + 1,
            Route::Library => b.completed.len().max(1),
            _ => return None,
        };
        let start = RowWindow::start(first, cursor, count, total);
        let items = (start..start.saturating_add(count).min(total))
            .map(|i| match self.route {
                Route::Platform | Route::Region => {
                    let platform = self.route == Route::Platform;
                    let choices = if platform { &b.platforms } else { &b.regions };
                    let text = if i == 0 {
                        "All"
                    } else {
                        choices[i - 1].as_str()
                    };
                    Row::new(
                        text,
                        "",
                        if platform { 11 } else { 17 },
                        if platform {
                            Action::Platform(i)
                        } else {
                            Action::Region(i)
                        },
                    )
                }
                Route::Favorite => {
                    let Some(game) = self.prefs.stars.get(i) else {
                        return Row::new(
                            "Browse games",
                            "Save a favorite in game details",
                            4,
                            Action::Go(Route::Browse),
                        );
                    };
                    let mut row = Row::game(game, Action::Open(i), self.cover(game));
                    if !crate::backend::belongs_to(&game.slug, b.slot) {
                        row.hint = "Saved in another catalog".into();
                    }
                    row
                }
                Route::Downloads if i + 1 == total => self.torbox_shortcut(),
                _ => {
                    let Some(job) = self.visible_job(i) else {
                        return Row::new(
                            "Browse games",
                            if self.route == Route::Library {
                                "No downloaded games yet"
                            } else {
                                "Your queue is empty"
                            },
                            0,
                            Action::Go(Route::Browse),
                        );
                    };
                    let mut r = Row::new(
                        &job.game.title,
                        format!(
                            "{}{:?}   {} / {}",
                            if job.link.target.is_some() {
                                "TorBox   •   "
                            } else {
                                ""
                            },
                            job.state,
                            bytes(job.done),
                            bytes(job.total)
                        ),
                        20,
                        Action::Job(job.id),
                    );
                    if job.stop_unsaved() {
                        r.hint.clone_from(&job.error);
                    } else if let Some(percent) = b.caching.get(&job.id) {
                        r.hint = caching_status(*percent);
                    } else if job.cache_miss() {
                        r.hint = job.retry_hint().into();
                    }
                    r.art = self.cover(&job.game).to_owned();
                    r
                }
            })
            .collect();
        Some(RowWindow {
            start,
            total,
            items,
        })
    }

    pub fn visible_job(&self, i: usize) -> Option<&crate::backend::Job> {
        let b = &self.backend;
        match self.route {
            Route::Library => b.jobs.get(*b.completed.get(i)?),
            Route::Downloads => b.jobs.iter().rev().nth(i),
            _ => None,
        }
    }

    // Resolve the original catalog cover only when the preferred image failed.
    // Avoid cloning another URL for every visible row on every display.
    pub fn original_cover(&self, index: usize, action: Action) -> Option<&str> {
        let game = match (self.route, action) {
            (Route::Game, _) => &self.game,
            (Route::Browse, Action::Open(i)) => self.backend.games.get(i)?,
            (Route::Favorite, Action::Open(i)) => self.prefs.stars.get(i)?,
            (Route::Library | Route::Downloads, Action::Job(id)) => {
                &self.visible_job(index).filter(|job| job.id == id)?.game
            }
            _ => return None,
        };
        (!game.art.is_empty()).then_some(game.art.as_str())
    }

    pub(crate) fn cancel_notice(&self) -> Option<&'static str> {
        let id = self.backend.cancel_failed?;
        (self.route == Route::Downloads
            || (matches!(self.route, Route::Transfer | Route::Confirm) && self.job == id))
            .then_some("Can't cancel. Check storage and retry.")
    }

    fn folder_row(&self, job: Option<&crate::backend::Job>) -> Row {
        if self.folder_busy {
            Row::new("ROMs folder", &self.folder_status, 3, Action::Nothing)
        } else if !self.folder_ready {
            Row::new(
                "Choose ROMs folder",
                "New downloads copy into system subfolders",
                3,
                Action::ChooseFolder,
            )
        } else if let Some(job) = job {
            if job.filing.is_some() {
                Row::new(
                    "Copying to ROMs folder…",
                    &self.folder_status,
                    3,
                    Action::Nothing,
                )
            } else {
                Row::new(
                    "Copy to ROMs folder",
                    &self.folder_status,
                    3,
                    Action::CopyToFolder(job.id),
                )
            }
        } else {
            Row::new(
                "Disconnect ROMs folder",
                &self.folder_status,
                3,
                Action::DisconnectFolder,
            )
        }
    }

    fn game_save_row(&self) -> Row {
        let mut row = Row::new(
            if self.starred() {
                "Remove from favorites"
            } else {
                "Add to favorites"
            },
            &self.game.platform,
            4,
            Action::Save,
        );
        row.art = self.cover(&self.game).to_owned();
        row
    }

    fn game_link_row(&self, i: usize) -> Row {
        let b = &self.backend;
        let link = &b.links[i];
        if link.target.is_some() {
            Row::new(
                format!("TorBox   •   {}", link.filename),
                if b.account.connected {
                    format!("Review download options   •   {}", bytes(link.size))
                } else {
                    "Connect your TorBox account".into()
                },
                26,
                Action::Link(i),
            )
        } else {
            Row::new(
                &link.name,
                if b.source == crate::backend::SWITCH_HOMEBREW {
                    if link.sha256.is_some() {
                        "4TU   •   Direct ZIP   •   SHA-256".to_owned()
                    } else {
                        "4TU   •   Direct ZIP".to_owned()
                    }
                } else {
                    format!("Direct download   •   {}", bytes(link.size))
                },
                2,
                Action::Link(i),
            )
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        use Action::*;
        use Route::*;
        let b = &self.backend;
        let mut rows = vec![];
        match self.route {
            Route::Home => {
                for (i, (label, hint)) in HOME.iter().enumerate() {
                    rows.push(Row::new(
                        *label,
                        *hint,
                        i,
                        Go([
                            Browse, Search, Downloads, Library, Favorite, Source, Music, Settings,
                        ][i]),
                    ))
                }
            }
            Browse => {
                if !b.available {
                    rows.push(Row::new("Connect a catalog", &b.status, 5, Go(Source)))
                } else {
                    rows.push(Row::new(
                        "Search",
                        or(&self.query, "All titles"),
                        1,
                        Go(Search),
                    ));
                    rows.push(Row::new(
                        "System",
                        or(&self.platform, "All systems"),
                        11,
                        Go(Route::Platform),
                    ));
                    rows.push(Row::new(
                        "Region",
                        or(&self.region, "All regions"),
                        17,
                        Go(Route::Region),
                    ));
                    if !b.sources.is_empty() {
                        rows.push(Row::new(
                            "Source",
                            self.filter_name(),
                            5,
                            Go(CatalogSources),
                        ));
                    }
                    for (i, g) in b.games.iter().enumerate() {
                        rows.push(Row::game(g, Open(i), self.cover(g)))
                    }
                    if !b.busy && b.games.is_empty() {
                        rows.push(Row::new("No matches", "Clear search and filters", 1, Clear));
                    }
                    if self.offset > 0 {
                        rows.push(Row::new("Previous page", "L", 0, Page(-1)))
                    }
                    if b.more {
                        rows.push(Row::new("Next page", "R", 0, Page(1)))
                    }
                }
            }
            Route::Platform | Route::Region | Favorite | Downloads | Library => {
                return self.large_window(0, 0, usize::MAX).unwrap().items;
            }
            Game => {
                if let Some(id) = self.switch_title_id() {
                    return self.switch_window(id, 0, 0, usize::MAX).items;
                }
                rows.push(self.game_save_row());
                if !crate::backend::belongs_to(&self.game.slug, b.slot) {
                    rows.push(Row::new(
                        "Open saved catalogs",
                        "Choose this favorite’s original catalog",
                        5,
                        Go(Catalogs),
                    ));
                    rows.push(self.metadata_row());
                    return rows;
                }
                rows.extend((0..b.links.len()).map(|i| self.game_link_row(i)));
                if !b.details_busy
                    && b.links.is_empty()
                    && b.source == crate::backend::SWITCH_HOMEBREW
                {
                    if !b.sources.iter().any(|source| source.links.unwrap_or(0) > 0) {
                        rows.push(Row::new(
                            "Refresh Switch homebrew",
                            "Update the list to get download links",
                            2,
                            Catalog(CatalogAction::CheckCurrent),
                        ));
                    } else {
                        rows.push(Row::new(
                            "No compatible files",
                            "Check the source filter or refresh the list",
                            5,
                            Go(Source),
                        ));
                    }
                } else if !b.details_busy && b.links.is_empty() {
                    let (label, hint, target) = if catalog_ui::switch_catalog(&b.source).is_some() {
                        (
                            "Metadata only",
                            "No game files • Open saved catalogs",
                            Catalogs,
                        )
                    } else if b.filter_id().is_empty() {
                        (
                            "No compatible files",
                            "Check the catalog or try another title",
                            Source,
                        )
                    } else {
                        (
                            "No compatible files",
                            "Try a different catalog source",
                            CatalogSources,
                        )
                    };
                    rows.push(Row::new(label, hint, 5, Go(target)));
                }
                rows.push(self.metadata_row());
            }
            Transfer => {
                if let Some(j) = b.jobs.iter().find(|j| j.id == self.job) {
                    match j.state {
                        State::Paused | State::Failed
                            if j.link.target.is_some() && !b.account.connected =>
                        {
                            let mut row = self.torbox_shortcut();
                            if j.stop_unsaved() {
                                row.hint.clone_from(&j.error);
                            }
                            rows.push(row)
                        }
                        State::Paused | State::Failed => rows.push(Row::new(
                            if j.cache_miss() {
                                "Review download options"
                            } else {
                                "Resume"
                            },
                            or(&j.error, "Continue this download"),
                            23,
                            Resume,
                        )),
                        State::Queued | State::Downloading => rows.push(Row::new(
                            "Pause",
                            b.caching
                                .get(&j.id)
                                .map(|p| caching_status(*p))
                                .unwrap_or_else(|| {
                                    format!("{} of {}", bytes(j.done), bytes(j.total))
                                }),
                            24,
                            Pause,
                        )),
                        State::Complete => rows.push(Row::new(
                            "Save to Downloads",
                            j.path.display().to_string(),
                            25,
                            Export,
                        )),
                    }
                    if j.can_file() {
                        rows.push(self.folder_row(Some(j)));
                    } else if j.state != State::Complete {
                        rows.push(Row::new(
                            "Cancel download",
                            if j.link.allow_uncached {
                                "Local only. TorBox may keep fetching."
                            } else {
                                "Remove the partial file"
                            },
                            22,
                            Cancel,
                        ))
                    }
                } else {
                    rows.push(Row::new(
                        "Back to queue",
                        "This job is no longer available",
                        21,
                        Back,
                    ));
                }
            }
            Route::Confirm => {
                rows.push(Row::new(
                    "Keep download",
                    "Return to file details",
                    21,
                    Back,
                ));
                rows.push(Row::new(
                    "Cancel download",
                    if b.jobs
                        .iter()
                        .any(|j| j.id == self.job && j.link.allow_uncached)
                    {
                        "Local only. TorBox may keep fetching."
                    } else {
                        "Delete the partial file"
                    },
                    22,
                    Action::Confirm,
                ))
            }
            Source | Catalogs | CatalogOptions | CatalogSources | ReviewCatalog | RemoveCatalog
            | LocalGuide => return self.catalog_rows(),
            Music => {
                rows.push(Row::new(
                    "Tide Pool",
                    if self.prefs.muted {
                        "Play music"
                    } else {
                        "Mute music"
                    },
                    6,
                    Toggle,
                ));
                rows.push(Row::new(
                    "Volume",
                    format!("{}%   •   Left / Right", self.prefs.volume),
                    18,
                    Volume(5),
                ));
                rows.push(Row::new("Quieter", "−5%", 18, Volume(-5)));
            }
            Settings => {
                rows.push(Row::new(
                    "Dual screen",
                    if !self.prefs.dual {
                        "Off"
                    } else if self.linked {
                        "Frames arriving • Android may cover app"
                    } else {
                        "On • Single-screen controls"
                    },
                    13,
                    Dual,
                ));
                rows.push(Row::new(
                    "Swap screens",
                    if self.prefs.swap {
                        "Controls on main"
                    } else {
                        "Preview on main"
                    },
                    14,
                    Swap,
                ));
                rows.push(Row::new(
                    "Refresh rate",
                    if self.prefs.high {
                        "Prefer 120 Hz"
                    } else {
                        "Prefer 60 Hz"
                    },
                    15,
                    Rate,
                ));
                rows.push(self.torbox_shortcut());
                rows.push(Row::new(
                    "Reconnect screen",
                    format!(
                        "{}\nR3 reconnect • L3 one screen",
                        if self.prefs.dual {
                            &self.display_status
                        } else {
                            "Look for the lower display again"
                        }
                    ),
                    13,
                    Reconnect,
                ));
                rows.push(Row::new(
                    "SteamGridDB",
                    self.grid_status(),
                    20,
                    Go(GridSettings),
                ));
                rows.push(Row::new(
                    "Reduce motion",
                    if self.prefs.reduce { "On" } else { "Off" },
                    16,
                    Motion,
                ));
                rows.push(Row::new(
                    "Music",
                    if self.prefs.muted {
                        "Muted"
                    } else {
                        "Tide Pool"
                    },
                    6,
                    Go(Music),
                ));
                rows.push(Row::new("Catalog", &b.status, 5, Go(Source)));
                rows.push(Row::new(
                    "App updates",
                    self.update_status(),
                    2,
                    Go(Updates),
                ));
                rows.push(self.folder_row(None));
                rows.push(Row::new(
                    "Lower screen startup",
                    if self.prefs.activity_first {
                        "Activity first • Applies on next app start"
                    } else {
                        "Auto • Applies on next app start"
                    },
                    13,
                    SetActivityFirst(!self.prefs.activity_first),
                ));
            }
            Updates => return self.update_rows(),
            TorBox | TorBoxFiles | TorBoxReview | TorBoxDisconnect => return self.torbox_rows(),
            GridSettings | GridDisconnect => return self.grid_rows(),
            Search | EditSource | TorBoxKey | GridKey => {}
        }
        rows
    }
    fn change(&mut self, route: Route, cursor: usize, back: bool) {
        self.cloud_focus_since = None;
        self.visible_links.clear();
        self.key_page = None;
        self.key_button_focused = false;
        if self.route == Route::ReviewCatalog && route != Route::ReviewCatalog {
            self.close_review();
            self.history.retain(|(r, _)| *r != Route::ReviewCatalog);
        }
        if self.private_input() {
            self.edit = String::new();
            self.clipboard = false;
            self.history
                .retain(|(r, _)| !matches!(r, Route::TorBoxKey | Route::GridKey));
        }
        if self.route == Route::TorBoxReview {
            self.cloud.pending = None;
            self.history.retain(|(r, _)| *r != Route::TorBoxReview);
        }
        self.cursor = cursor;
        self.route = route;
        self.route_changed_at = self.ticks;
        self.serial += 1;
        self.reverse = back;
        self.direction = 0.;
        self.hint.clear();
        if self.editing() {
            self.shift = false;
            self.symbols = false;
            self.edit = if route == Route::Search {
                self.query.clone()
            } else {
                String::new()
            };
            self.make_keys();
        }
    }
    fn go(&mut self, route: Route) {
        if self.route == route {
            return;
        }
        // Jumping between shortcuts should not build an unbounded back stack.
        if let Some(i) = self.history.iter().rposition(|(r, _)| *r == route) {
            let (_, index) = self.history[i];
            self.history.truncate(i);
            self.change(route, index, true);
            return;
        }
        self.history.push((self.route, self.cursor));
        self.change(route, 0, false);
    }
    fn back(&mut self) {
        if let Some((r, i)) = self.history.pop() {
            self.change(r, i, true)
        } else {
            self.exit = true;
        }
    }
    fn search(&mut self) {
        self.backend.search(
            self.query.clone(),
            self.platform.clone(),
            self.region.clone(),
            self.offset,
            PAGE,
        );
    }
    fn make_keys(&mut self) {
        let s = if self.symbols {
            "1234567890-/:;()$&@\".,?!'#%+=_~[]*^<>|{\\"
        } else {
            "1234567890qwertyuiopasdfghjkl-zxcvbnm./:"
        };
        self.keys = s
            .chars()
            .map(|c| {
                if self.shift {
                    c.to_ascii_uppercase().to_string()
                } else {
                    c.to_string()
                }
            })
            .collect();
        self.keys.extend(
            [
                "Shift", "Symbols", "Space", "Delete", "Clear", "Paste", "Done",
            ]
            .map(String::from),
        );
    }
    fn submit(&mut self) {
        let text = self.edit.trim().to_owned();
        if self.route == Route::GridKey {
            self.back();
            self.grid.connect(text);
        } else if self.route == Route::TorBoxKey {
            self.back();
            self.backend.account.connect(text);
        } else if self.route == Route::EditSource {
            if !text.is_empty() {
                self.back();
                self.review_catalog(text, None);
            }
        } else {
            self.query = text;
            self.offset = 0;
            self.search();
            self.back();
            if self.route != Route::Browse {
                self.go(Route::Browse)
            }
            self.cursor = 0;
        }
    }
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn set_input_origin(&mut self, ns: Option<i64>) {
        self.input_origin_ns = ns;
    }

    fn transfer_target(&self, action: Action) -> Option<u64> {
        match action {
            Action::Pause | Action::Resume | Action::Confirm | Action::Export => Some(self.job),
            Action::CopyToFolder(_) => self.backend.filing_selection(),
            _ => None,
        }
    }

    // A held tap belongs to one exact file at one row position. Select and
    // controller actions also follow the focus drawn on the controls.
    pub(crate) fn mark_visible_links<'a>(
        &mut self,
        links: impl Iterator<Item = (usize, &'a crate::backend::Link, f32, bool)> + Clone,
    ) {
        self.visible_links.retain(|old| {
            links.clone().any(|(index, link, y, _)| {
                old.index == index && old.link == *link && old.row_y == y
            })
        });
        for (index, link, row_y, focused) in links {
            if let Some(old) = self.visible_links.iter_mut().find(|old| old.index == index) {
                if focused {
                    old.focused_since.get_or_insert(self.ticks);
                } else {
                    old.focused_since = None;
                }
            } else {
                self.visible_links.push(VisibleLink {
                    index,
                    link: link.clone(),
                    row_y,
                    since: self.ticks,
                    focused_since: focused.then_some(self.ticks),
                });
            }
        }
    }

    pub(crate) fn mark_visible_actions<'a>(
        &mut self,
        rows: impl Iterator<Item = (Action, Option<&'a RowIdentity>)>,
    ) {
        let mut visible = [None; 2];
        let mut has_rows = false;
        for (action, identity) in rows {
            has_rows = true;
            let delay = match (self.route, action) {
                (route, action) if route.is_confirmation() && action.confirms_choice() => 0.2,
                (Route::Updates, Action::ApplyUpdate(revision))
                    if revision == self.updates.revision =>
                {
                    0.2
                }
                (Route::ReviewCatalog, Action::Catalog(CatalogAction::Install))
                | (
                    Route::Transfer,
                    Action::Pause | Action::Resume | Action::Export | Action::CopyToFolder(_),
                ) => 0.,
                _ => continue,
            };
            let target = self.transfer_target(action);
            if identity != target.map(RowIdentity::Transfer).as_ref() {
                continue;
            }
            // Redraws and the footer alias must not move an existing deadline.
            let index = usize::from(matches!(
                action,
                Action::CopyToFolder(_) | Action::Cloud(TorBoxAction::Fetch)
            ));
            visible[index] = Some(
                self.visible[index]
                    .filter(|r| r.serial == self.serial && r.action == action && r.target == target)
                    .unwrap_or(VisibleAction {
                        serial: self.serial,
                        action,
                        target,
                        after: self.ticks + delay,
                    }),
            );
        }
        // A hero frame has no row targets and cannot retire the controls.
        if has_rows {
            self.visible = visible;
        }
    }

    pub(crate) fn accepts_press(&self, action: Action, down_ns: Option<i64>) -> bool {
        if let (Action::Link(index), Some(ns)) = (action, down_ns) {
            return self.press_time(ns).is_some_and(|down| {
                self.visible_links.iter().any(|old| {
                    old.index == index
                        && self.backend.links.get(index) == Some(&old.link)
                        && down >= old.since
                        && down <= self.ticks
                })
            });
        }
        let confirmation = action.confirms_choice();
        if !confirmation
            && !matches!(
                action,
                Action::ApplyUpdate(_)
                    | Action::Catalog(CatalogAction::Install)
                    | Action::Pause
                    | Action::Resume
                    | Action::Export
                    | Action::CopyToFolder(_)
            )
        {
            return true;
        }
        let Some(review) = self.visible.iter().flatten().find(|r| r.action == action) else {
            return false;
        };
        if review.serial != self.serial
            || review.target != self.transfer_target(action)
            || self.ticks < review.after
        {
            return false;
        }
        // Native events can arrive long after the physical press began.
        // Untimed callers still need the same visible action and frame guard.
        // A held Select tap or queued A/Enter must not follow focus
        // from Cached only to Fetch, or Stay connected to Disconnect.
        let pressed = down_ns.map_or(Some(self.ticks), |down| self.press_time(down));
        pressed.is_some_and(|when| {
            when >= review.after && when <= self.ticks && (!confirmation || when > self.picked)
        })
    }

    pub(crate) fn cloud_focus(&self) -> Option<CloudFocus> {
        (self.route.is_confirmation() || self.route == Route::Transfer).then_some(CloudFocus {
            serial: self.serial,
            cursor: self.cursor,
            revision: self.focus_revision,
        })
    }

    pub(crate) fn present_cloud_focus(&mut self, focus: Option<CloudFocus>, time: f64) {
        if focus.is_some() && focus == self.cloud_focus() {
            self.cloud_focus_since.get_or_insert(time);
        }
    }

    // The preview may move focus before the controls swap. Only Select,
    // A and Submit follow focus. Direct row taps name their own choice.
    pub(crate) fn focus_ready(&self, action: Action, down_ns: Option<i64>) -> bool {
        if let (Action::Link(index), Some(ns)) = (action, down_ns) {
            return self.press_time(ns).is_some_and(|down| {
                down > self.picked
                    && self.visible_links.iter().any(|old| {
                        old.index == index && old.focused_since.is_some_and(|since| down >= since)
                    })
            });
        }
        // Export and Copy can stay visible together. A delayed native press
        // belongs to the destination focused when the user pressed Select.
        if !(action.confirms_choice() || (action.file_destination() && down_ns.is_some())) {
            return true;
        }
        let pressed = down_ns.map_or(Some(self.ticks), |down| self.press_time(down));
        self.cloud_focus_since
            .is_some_and(|since| pressed.is_some_and(|when| when > since))
    }

    pub(crate) fn press_time(&self, down: i64) -> Option<f64> {
        let origin = self.input_origin_ns?;
        Some(down.saturating_sub(origin) as f64 / 1e9)
    }

    // Only the isolated emulator checks synthetic input. No event values are logged.
    #[cfg(all(target_os = "android", feature = "device-smoke"))]
    pub(crate) fn check_input_clock(&self, keys: &[Key], now: f64, source: &str) {
        for key in keys {
            let down = match *key {
                Key::TimedTap(_, _, ns)
                | Key::TimedOk(ns)
                | Key::TimedSubmit(ns)
                | Key::TimedNext(ns) => ns,
                _ => continue,
            };
            if self
                .press_time(down)
                .is_some_and(|when| when >= 0. && when <= now && now - when < 10.)
            {
                log::info!("Input clock verified for {source}");
                break;
            }
        }
    }

    pub fn input(&mut self, k: Key) {
        self.input_at(k, None)
    }
    pub(crate) fn input_at(&mut self, k: Key, down_ns: Option<i64>) {
        use Key::*;
        if let Some(action) = k.recovery_action() {
            self.act(action);
            return;
        }
        if k == Back {
            self.back();
            return;
        }
        if k == Home {
            self.act(Action::Home);
            return;
        }
        if self.editing() {
            let n = self.keys.len();
            // This control sits above the keypad. Keep the original cursor
            // so returning to the keys restores the same letter or command.
            if let Some(provider) = self.key_provider() {
                if k == Prev || (k == Up && self.cursor < 10) {
                    self.key_button_focused = true;
                    return;
                }
                if self.key_button_focused {
                    match k {
                        Ok | Submit => self.act(Action::GetKeys(provider)),
                        Left | Right | Down | Next => self.key_button_focused = false,
                        _ => {}
                    }
                    if !matches!(k, Delete | Char(_)) {
                        return;
                    }
                    self.key_button_focused = false;
                }
            }
            match k {
                Left => self.cursor = (self.cursor + n - 1) % n,
                Right => self.cursor = (self.cursor + 1) % n,
                Up => self.cursor = self.cursor.saturating_sub(10),
                Down => self.cursor = (self.cursor + 10).min(n - 1),
                Ok => self.act(Action::Key(self.cursor)),
                Next | Submit => self.submit(),
                Delete => {
                    self.edit.pop();
                }
                Char(c) if self.edit.len() < 2048 && !c.is_control() => self.edit.push(c),
                _ => {}
            }
            return;
        }
        let rows = self.window(self.cursor, self.cursor, 1);
        let len = rows.total;
        if len == 0 {
            return;
        }
        self.cursor = self.cursor.min(len - 1);
        let Some(current) = rows.get(self.cursor).map(|row| row.action) else {
            return;
        };
        match k {
            Search => self.go(Route::Search),
            Star if self.route == Route::Game => self.act(Action::Save),
            Ok | Submit
                if self.focus_ready(current, down_ns) && self.accepts_press(current, down_ns) =>
            {
                self.act(current)
            }
            Left | Right if matches!(current, Action::Volume(_)) => {
                self.act(Action::Volume(if k == Left { -5 } else { 5 }))
            }
            Prev | Next if self.route == Route::Browse => {
                self.act(Action::Page(if k == Prev { -1 } else { 1 }))
            }
            Left | Up | Prev | Right | Down | Next => {
                let plus = matches!(k, Right | Down | Next);
                let delta = if matches!(k, Prev | Next) && self.route != Route::Home {
                    4
                } else {
                    1
                };
                let index = if self.route == Route::Home {
                    if plus {
                        (self.cursor + 1) % len
                    } else {
                        (self.cursor + len - 1) % len
                    }
                } else if plus {
                    (self.cursor + delta).min(len - 1)
                } else {
                    self.cursor.saturating_sub(delta)
                };
                self.pick(index, if plus { 1. } else { -1. });
            }
            _ => {}
        }
    }
    pub(crate) fn set_row_focus(&mut self, index: usize) {
        if self.cursor != index {
            self.cloud_focus_since = None;
            self.focus_revision += 1;
            self.cursor = index;
        }
    }
    fn pick(&mut self, index: usize, dir: f32) {
        if self.cursor != index {
            self.set_row_focus(index);
            self.direction = dir;
            self.picked = self.ticks;
        }
    }
    // A lower panel hidden behind Android may have armed a confirmation.
    // Require a fresh controls frame and delay on the replacement panel.
    pub(crate) fn reset_panel_review(&mut self) {
        self.cloud_focus_since = None;
        self.visible_links.clear();
        if self.route.is_confirmation()
            || matches!(
                self.route,
                Route::Updates | Route::ReviewCatalog | Route::Transfer
            )
        {
            self.serial += 1;
        }
    }
    pub fn act(&mut self, a: Action) {
        use Action::*;
        if !self.accepts_press(a, None) {
            return;
        }
        // Reconnecting can replace a panel without changing dual or swap.
        // Invalidate both hit maps without restarting the current editor.
        if matches!(a, OneScreen | Reconnect) {
            self.recovery_id += 1;
        }
        if matches!(a, OneScreen | Swap | Dual | Reconnect) {
            self.reset_panel_review();
        }
        match a {
            Focus(i) => {
                let index = i.min(self.window(i, i, 1).total.saturating_sub(1));
                self.pick(index, if index > self.cursor { 1. } else { -1. });
            }
            Select(i) => {
                let move_by = (i + 8 - self.cursor) % 8;
                self.pick(
                    i,
                    if move_by > 4 {
                        move_by as f32 - 8.
                    } else {
                        move_by as f32
                    },
                )
            }
            Go(r) => self.go(r),
            Back => self.back(),
            Home => {
                self.history.clear();
                self.change(Route::Home, self.icon(), true)
            }
            Edit => self.go(Route::EditSource),
            Catalog(action) => self.catalog_action(action),
            Cloud(action) => self.torbox_action(action),
            ScanSwitch | CheckSwitchFiles | MatchedSwitch | SwitchCloud(_) => self.switch_action(a),
            CheckUpdates | ApplyUpdate(_) | AutoUpdates => self.update_action(a),
            GetKeys(provider) => {
                if self.key_provider() == Some(provider) && self.key_page.is_none() {
                    self.hint.clear();
                    self.key_button_focused = self.private_input();
                    self.key_page = Some(provider);
                }
            }
            Platform(i) | Region(i) => {
                if matches!(a, Platform(_)) {
                    self.platform = i
                        .checked_sub(1)
                        .and_then(|i| self.backend.platforms.get(i))
                        .cloned()
                        .unwrap_or_default()
                } else {
                    self.region = i
                        .checked_sub(1)
                        .and_then(|i| self.backend.regions.get(i))
                        .cloned()
                        .unwrap_or_default()
                }
                self.offset = 0;
                self.search();
                self.back()
            }
            Page(d) => {
                if self.backend.busy || d > 0 && !self.backend.more || d < 0 && self.offset == 0 {
                    return;
                }
                self.offset = self
                    .offset
                    .saturating_add_signed(d as isize * PAGE as isize);
                self.search();
                self.cursor = 0;
                self.serial += 1;
                self.reverse = d < 0;
            }
            Clear => {
                self.offset = 0;
                self.query.clear();
                self.platform.clear();
                self.region.clear();
                self.backend.filter_source(String::new());
                self.cursor = 0;
                self.search()
            }
            Open(i) => {
                let games = if self.route == Route::Favorite {
                    &self.prefs.stars
                } else {
                    &self.backend.games
                };
                if let Some(g) = games.get(i) {
                    self.game = g.clone();
                    if crate::backend::belongs_to(&g.slug, self.backend.slot) {
                        self.backend.details(g.slug.clone());
                    }
                    self.go(Route::Game)
                }
            }
            Save => {
                if self.starred() {
                    self.prefs.stars.retain(|g| g.slug != self.game.slug)
                } else {
                    self.prefs.stars.push(self.game.clone())
                }
                self.persist()
            }
            Link(i) => {
                if let Some(link) = self.backend.links.get(i).cloned() {
                    if link.target.is_some() {
                        self.review_torbox(self.game.clone(), link);
                    } else {
                        self.backend.enqueue(self.game.clone(), link);
                        self.go(Route::Downloads)
                    }
                }
            }
            Job(id) => {
                self.job = id;
                self.go(Route::Transfer)
            }
            Pause => self.backend.pause(self.job),
            Resume => {
                if let Some(job) = self
                    .backend
                    .jobs
                    .iter()
                    .find(|j| j.id == self.job && j.cache_miss())
                {
                    self.review_torbox(job.game.clone(), job.link.clone());
                } else {
                    self.backend.resume(self.job);
                }
            }
            Cancel => self.go(Route::Confirm),
            Confirm => {
                self.backend.cancel(self.job);
                self.back();
                self.back()
            }
            GridRefresh => self.grid.lookup(&self.game.title, true),
            GridForget => {
                self.back();
                self.grid.disconnect();
            }
            OneScreen => {
                self.reconnect = false;
                if self.prefs.dual {
                    self.prefs.dual = false;
                    self.persist();
                }
            }
            Reconnect => {
                if !self.prefs.dual {
                    self.prefs.dual = true;
                    self.persist();
                }
                self.reconnect = true;
                self.display_status = "Looking for a second display".into();
            }
            SetActivityFirst(enabled) => {
                if self.route == Route::Settings && self.prefs.activity_first != enabled {
                    self.prefs.activity_first = enabled;
                    self.persist();
                }
            }
            Toggle | Swap | Dual | Motion | Rate | Volume(_) => {
                let p = &mut self.prefs;
                match a {
                    Toggle => p.muted = !p.muted,
                    Swap => p.swap = !p.swap,
                    Dual => {
                        p.dual = !p.dual;
                        self.reconnect = p.dual;
                    }
                    Motion => p.reduce = !p.reduce,
                    Rate => p.high = !p.high,
                    Volume(d) => {
                        p.volume = p.volume.saturating_add_signed(d).min(100);
                        p.muted = false;
                    }
                    _ => {}
                }
                self.persist()
            }
            Key(i) => {
                self.key_button_focused = false;
                self.cursor = i;
                if let Some(s) = self.keys.get(i) {
                    match s.as_str() {
                        "Shift" => {
                            self.shift = !self.shift;
                            self.make_keys()
                        }
                        "Symbols" => {
                            self.symbols = !self.symbols;
                            self.make_keys()
                        }
                        "Space" => self.input(crate::model::Key::Char(' ')),
                        "Delete" => {
                            self.edit.pop();
                        }
                        "Clear" => self.edit.clear(),
                        "Paste" => self.clipboard = true,
                        "Done" => self.submit(),
                        _ => {
                            if self.edit.len() < 2048 {
                                self.edit.push_str(s)
                            }
                        }
                    }
                }
            }
            Export => {
                if let Some(j) = self
                    .backend
                    .jobs
                    .iter()
                    .find(|j| j.id == self.job && j.state == State::Complete)
                {
                    self.export = Some(j.export_source());
                }
            }
            ChooseFolder | DisconnectFolder => {
                let eligible = self.route == Route::Settings
                    || (a == ChooseFolder && self.switch_file_screen())
                    || (self.route == Route::Transfer
                        && a == ChooseFolder
                        && self
                            .backend
                            .jobs
                            .iter()
                            .any(|j| j.id == self.job && j.can_file()));
                if eligible
                    && !self.folder_busy
                    && self.pending_folder.is_none()
                    && self.folder_ready == (a == DisconnectFolder)
                {
                    self.hint.clear();
                    self.pending_folder = Some(if self.folder_ready { 2 } else { 1 });
                }
            }
            CopyToFolder(id) => {
                if self.route == Route::Transfer
                    && id == self.job
                    && !self.folder_busy
                    && self.folder_ready
                    && self.pending_folder.is_none()
                {
                    self.hint.clear();
                    if !self.backend.request_filing(self.job) {
                        self.hint = "Copy unavailable or already queued.".into();
                    }
                }
            }
            Nothing => {}
        }
    }
}

#[cfg(any(target_os = "android", test))]
pub fn preferred_rate(rates: &[f32], high: bool) -> f32 {
    let limit = if high { 120.5 } else { 60.5 };
    rates
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 24. && *v <= limit)
        .fold(0., f32::max)
}

fn or<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    if s.is_empty() {
        fallback
    } else {
        s
    }
}
fn bytes(v: u64) -> String {
    if v == 0 {
        "—".into()
    } else if v >= 1 << 30 {
        format!("{:.2} GiB", v as f64 / (1 << 30) as f64)
    } else if v < 1048576 {
        format!("{:.1} KiB", v as f64 / 1024.)
    } else {
        format!("{:.1} MiB", v as f64 / 1048576.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn fixture() -> Model {
        let dir = crate::backend::test_dir("nav");
        let mut m = Model::new(dir);
        for _ in 0..400 {
            m.poll();
            if !m.backend.loading {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!m.backend.loading);
        m
    }

    #[test]
    fn cloud_select_requires_focus_presented_before_press_begins() {
        use crate::backend::{Link, Target};
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        for key in [Key::Tap(815., 569.), Key::Ok, Key::Submit] {
            let mut m = fixture();
            m.linked = true;
            m.set_input_origin(Some(ORIGIN));
            m.backend.account.busy = false;
            m.backend.account.connected = true;
            m.review_torbox(
                Game::default(),
                Link {
                    target: Some(Target::Catalog {
                        hash: "a".repeat(40),
                        path: "Pack/one.zip".into(),
                    }),
                    filename: "one.zip".into(),
                    ..Link::default()
                },
            );
            let ctx = egui::Context::default();
            let (mut controls, mut hero) = (View::new(&ctx), View::new(&ctx));
            let draw = |view: &mut View, m: &mut Model, role, time| {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                    view.draw(ctx, m, role, rect, time);
                });
            };
            draw(&mut controls, &mut m, Role::Controls, 0.);
            m.present_cloud_focus(controls.cloud_focus(&m), 0.);
            controls.input(&mut m, &[], 1., 0.1);
            hero.input(&mut m, &[Key::Down], 1., 1.);
            draw(&mut hero, &mut m, Role::Hero, 1.);
            assert!(hero.cloud_focus(&m).is_none());
            assert_eq!(
                m.rows()[m.cursor].action,
                Action::Cloud(TorBoxAction::Fetch)
            );

            // Controls still show Cached only when the press begins. Release
            // after the new focus has replaced the old Select target.
            let held = key.pressed_at(ORIGIN + 1_010_000_000);
            controls.input(&mut m, &[], 1., 1.05);
            draw(&mut controls, &mut m, Role::Controls, 1.05);
            let frame = controls.cloud_focus(&m);
            assert!(frame.is_some());
            // Until a swap succeeds, no frame may authorize this focus.
            hero.input(&mut m, &[Key::TimedOk(ORIGIN + 1_060_000_000)], 1., 1.07);
            assert_eq!(m.route, Route::TorBoxReview);

            // Layout completed at 1.05, but the swap succeeds only at 1.15.
            let in_flight = key.pressed_at(ORIGIN + 1_110_000_000);
            m.present_cloud_focus(frame, 1.15);
            controls.input(&mut m, &[held], 1., 1.17);
            assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 1), "{key:?}");
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
            controls.input(&mut m, &[in_flight], 1., 1.2);
            assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 1), "{key:?}");
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());

            let fresh = key.pressed_at(ORIGIN + 1_210_000_000);
            m.present_cloud_focus(frame, 1.25);
            controls.input(&mut m, &[fresh], 1., 1.3);
            assert_eq!(m.route, Route::Downloads);
            assert!(m.cloud.pending.is_none());
        }
    }

    #[test]
    fn picker_rejects_replaced_catalog_rows_until_redraw() {
        use crate::view::View;
        use std::time::{Duration, Instant};
        let mut m = fixture();
        let path = m.root.join("fixture.db");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE entries(slug TEXT PRIMARY KEY, title TEXT, platform TEXT, boxart_url TEXT);
             CREATE TABLE regions(id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE regions_entries(entry TEXT, region INTEGER);
             CREATE TABLE sources(id TEXT PRIMARY KEY, auth_required INTEGER);
             CREATE TABLE links(entry TEXT, name TEXT, url TEXT, filename TEXT, size INTEGER,
                 source_id TEXT, requires_auth INTEGER, torrent_infohash TEXT, type TEXT, format TEXT);
             INSERT INTO entries VALUES('a','Sample','gb',NULL);
             INSERT INTO regions VALUES(1,'EU');
             INSERT INTO regions_entries VALUES('a',1);",
        )
        .unwrap();
        let wait = |m: &mut Model| {
            let end = Instant::now() + Duration::from_secs(8);
            while m.backend.loading || m.backend.busy {
                assert!(Instant::now() < end, "timeout: {}", m.backend.status);
                m.poll();
                std::thread::sleep(Duration::from_millis(3));
            }
            assert!(!m.backend.catalog_error, "{}", m.backend.status);
        };
        let address = path.to_string_lossy().into_owned();
        m.backend.refresh(address.clone(), None);
        wait(&mut m);
        let ctx = egui::Context::default();
        let (mut view, mut hero) = (View::new(&ctx), View::new(&ctx));
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let draw = |view: &mut View, m: &mut Model, role| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, role, rect, 1.);
            });
        };
        for (route, old, new, action, statement) in [
            (
                Route::Platform,
                "gb",
                "gba",
                Action::Platform(1),
                "UPDATE entries SET platform='gba'",
            ),
            (
                Route::Region,
                "EU",
                "US",
                Action::Region(1),
                "UPDATE regions SET name='US'",
            ),
        ] {
            db.execute_batch(statement).unwrap();
            // Start the refreshed copy via the same review action as the UI,
            // then browse its previous system/region choices during import.
            m.review_catalog(address.clone(), None);
            draw(&mut view, &mut m, Role::Solo);
            view.input(&mut m, &[Key::Ok], 1., 0.5);
            assert!(m.backend.loading);
            m.input(Key::Home);
            m.act(Action::Go(Route::Browse));
            m.input(Key::Down);
            if route == Route::Region {
                m.input(Key::Down);
            }
            m.input(Key::Ok);
            assert_eq!(m.route, route);
            assert_eq!(m.rows()[1].label, old);
            assert_eq!(m.rows()[1].action, action);
            m.input(Key::Down);
            draw(&mut view, &mut m, Role::Solo);
            draw(&mut hero, &mut m, Role::Hero);
            let serial = m.serial;
            // The import can complete before the next panel frame dispatches
            // a touch on the old row. Its index-bearing action is unchanged.
            wait(&mut m);
            assert_eq!(m.serial, serial);
            assert_eq!(m.rows()[1].label, new);
            assert_eq!(m.rows()[1].action, action);
            let tap = Key::Tap(450., 280.);
            view.input(&mut m, &[tap], 1., 1.);
            assert_eq!(m.route, route, "stale {old} tap selected {new}");
            view.input(&mut m, &[Key::Ok], 1., 1.01);
            assert_eq!(m.route, route, "stale {old} controller selected {new}");
            hero.input(&mut m, &[Key::Submit], 1., 1.02);
            assert_eq!(m.route, route, "stale {old} hero controller selected {new}");
            draw(&mut view, &mut m, Role::Solo);
            if route == Route::Platform {
                view.input(&mut m, &[tap], 1., 1.1);
            } else {
                // A new D-pad selection and acceptance can share a batch.
                view.input(&mut m, &[Key::Up], 1., 1.1);
                draw(&mut view, &mut m, Role::Solo);
                view.input(&mut m, &[Key::Down, Key::Ok], 1., 1.2);
            }
            assert_eq!(m.route, Route::Browse);
            assert_eq!(
                if route == Route::Platform {
                    &m.platform
                } else {
                    &m.region
                },
                new
            );
            wait(&mut m);
        }
    }

    #[test]
    fn cloud_picker_rejects_a_replaced_same_name_and_size_row() {
        use crate::{
            backend::{Link, Target},
            view::View,
        };
        let mut m = fixture();
        // Simulate the account's published result only: the worker has no
        // saved key, and neither provider nor download is ever requested.
        m.backend.account.connected = true;
        m.backend.account.busy = false;
        let old = Link {
            target: Some(Target::Cloud {
                torrent: 1,
                file: 2,
                remote_name: Some("sample.zip".into()),
            }),
            name: "sample.zip".into(),
            filename: "sample.zip".into(),
            size: 6,
            ..Link::default()
        };
        let new = Link {
            target: Some(Target::Cloud {
                torrent: 3,
                file: 4,
                remote_name: Some("sample.zip".into()),
            }),
            ..old.clone()
        };
        m.backend.account.files = vec![old];
        m.go(Route::TorBoxFiles);
        m.input(Key::Down);
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let draw = |view: &mut View, m: &mut Model| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, Role::Solo, rect, 1.);
            });
        };
        draw(&mut view, &mut m);
        let action = m.rows()[1].action;
        m.backend.account.files = vec![new.clone()];
        assert_eq!(m.rows()[1].action, action);
        let tap = Key::Tap(450., 315.);
        let footer = Key::Tap(815., 569.);
        view.input(&mut m, &[tap, footer, Key::Ok, Key::Submit], 1., 1.);
        assert_eq!(m.route, Route::TorBoxFiles);
        assert!(m.cloud.pending.is_none());
        draw(&mut view, &mut m);
        view.input(&mut m, &[tap], 1., 1.1);
        assert_eq!(m.route, Route::TorBoxReview);
        assert_eq!(m.cloud.pending.as_ref().map(|(_, link)| link), Some(&new));
        assert!(m.backend.jobs.is_empty());
    }

    #[test]
    fn download_progress_does_not_invalidate_a_visible_job_tap() {
        use crate::{backend::Job, view::View};
        let mut m = fixture();
        m.backend.jobs = vec![Job {
            id: 8,
            game: Game {
                title: "Synthetic job".into(),
                ..Game::default()
            },
            link: Default::default(),
            done: 3,
            total: 6,
            state: State::Downloading,
            error: String::new(),
            filing: None,
            path: m.root.join("sample.zip"),
        }];
        m.go(Route::Downloads);
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, &mut m, Role::Solo, rect, 1.);
        });
        m.backend.jobs[0].done = 4;
        view.input(&mut m, &[Key::Tap(450., 200.)], 1., 1.);
        assert_eq!((m.route, m.job), (Route::Transfer, 8));
    }

    #[test]
    fn held_controls_cannot_export_or_file_a_just_completed_job() {
        use crate::{
            backend::{Job, Link},
            view::View,
        };
        let origin = 74_811_000_000_000;
        for (index, fresh) in [
            (0, Key::Tap(450., 235.)),
            (0, Key::Ok),
            (1, Key::Tap(450., 315.)),
            (1, Key::Submit),
        ] {
            let mut m = fixture();
            m.set_input_origin(Some(origin));
            m.folder_ready = true;
            m.backend.set_filing_enabled(Some(44));
            let path = m.root.join("sample.gba");
            fs::write(&path, b"sample").unwrap();
            m.backend.jobs = vec![Job {
                id: 8,
                game: Game {
                    platform: "gba".into(),
                    ..Game::default()
                },
                link: Link {
                    filename: "sample.gba".into(),
                    ..Link::default()
                },
                done: 3,
                total: 6,
                state: State::Downloading,
                error: String::new(),
                filing: None,
                path: path.clone(),
            }];
            m.act(Action::Job(8));
            m.cursor = index;
            assert_eq!(
                m.rows()[index].action,
                [Action::Pause, Action::Cancel][index]
            );
            let ctx = egui::Context::default();
            let mut controls = View::new(&ctx);
            let draw = |view: &mut View, m: &mut Model| {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                    view.draw(ctx, m, Role::Controls, rect, 1.);
                });
                m.present_cloud_focus(view.cloud_focus(m), m.ticks);
            };
            draw(&mut controls, &mut m);
            let held = [fresh, Key::Tap(815., 569.), Key::Ok, Key::Submit]
                .map(|key| key.pressed_at(origin + 1_020_000_000));
            controls.input(&mut m, &[], 1., 1.05);
            m.backend.jobs[0].done = 6;
            m.backend.jobs[0].state = State::Complete;
            assert_eq!(
                m.rows()[index].action,
                [Action::Export, Action::CopyToFolder(8)][index]
            );
            controls.input(&mut m, &[], 1., 1.1);
            draw(&mut controls, &mut m);
            controls.input(&mut m, &held, 1., 1.4);
            assert!(m.export.is_none() && m.backend.jobs[0].filing.is_none());
            controls.input(&mut m, &[fresh.pressed_at(origin + 1_510_000_000)], 1., 1.6);
            assert_eq!(
                m.export.take(),
                (index == 0).then_some(ExportSource {
                    path,
                    expected: 6,
                    sha256: None
                })
            );
            assert_eq!(m.backend.jobs[0].filing, (index == 1).then_some(44));
        }
    }

    #[test]
    fn completed_transfer_requires_redraw_before_controller_exports() {
        use crate::{backend::Job, view::View};
        let mut m = fixture();
        m.linked = true;
        let path = m.root.join("sample.zip");
        fs::write(&path, b"sample").unwrap();
        m.backend.jobs = vec![Job {
            id: 8,
            game: Game {
                title: "Synthetic job".into(),
                ..Game::default()
            },
            link: Default::default(),
            done: 3,
            total: 6,
            state: State::Downloading,
            error: String::new(),
            filing: None,
            path: path.clone(),
        }];
        m.go(Route::Downloads);
        m.input(Key::Ok);
        assert_eq!((m.route, m.job, m.cursor), (Route::Transfer, 8, 0));
        assert_eq!(m.rows()[0].action, Action::Pause);
        let (upper, lower) = (egui::Context::default(), egui::Context::default());
        let (mut hero, mut controls) = (View::new(&upper), View::new(&lower));
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let draw = |view: &mut View, ctx: &egui::Context, m: &mut Model, role| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, role, rect, 1.);
            });
        };
        draw(&mut hero, &upper, &mut m, Role::Hero);
        draw(&mut controls, &lower, &mut m, Role::Controls);
        let serial = m.serial;
        // Simulate the published queue snapshot on download completion.
        // Neither the worker nor the system export UI is invoked by this test.
        m.backend.jobs[0].done = 6;
        m.backend.jobs[0].state = State::Complete;
        assert_eq!(m.serial, serial);
        assert_eq!(m.rows()[0].action, Action::Export);
        let tap = Key::Tap(450., 235.);
        controls.input(&mut m, &[tap], 1., 1.);
        assert!(m.export.is_none(), "stale Pause tap exported the file");
        controls.input(&mut m, &[Key::Ok, Key::Submit], 1., 1.01);
        assert!(
            m.export.is_none(),
            "stale Pause controller exported the file"
        );
        hero.input(&mut m, &[Key::Submit], 1., 1.02);
        assert!(
            m.export.is_none(),
            "stale hero controller exported the file"
        );
        draw(&mut controls, &lower, &mut m, Role::Controls);
        controls.input(&mut m, &[Key::Ok], 1., 1.1);
        assert_eq!(
            m.export.take(),
            Some(ExportSource {
                path,
                expected: 6,
                sha256: None
            })
        );
        controls.input(&mut m, &[Key::Back], 1., 1.2);
        assert_eq!((m.route, m.cursor), (Route::Downloads, 0));
    }

    #[test]
    fn cancel_download_requires_a_fresh_press_on_the_confirmation() {
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        let cancel = Key::Tap(450., 315.);
        for role in [Role::Solo, Role::Controls] {
            for key in [cancel, Key::Tap(815., 569.), Key::Ok, Key::Submit] {
                let (mut m, _) = completed_export(b"abcdef", None);
                m.backend.jobs[0].state = State::Paused;
                m.backend.jobs[0].done = 3;
                m.set_input_origin(Some(ORIGIN));
                m.cursor = 1;
                assert_eq!(m.rows()[1].action, Action::Cancel);
                let ctx = egui::Context::default();
                let mut view = View::new(&ctx);
                let draw = |view: &mut View, m: &mut Model, t| {
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                    let _ = ctx.run(egui::RawInput::default(), |ctx| {
                        view.draw(ctx, m, role, rect, t);
                    });
                    m.present_cloud_focus(view.cloud_focus(m), t);
                };
                draw(&mut view, &mut m, 0.);
                // Both pages put Cancel download under the same finger.
                let held = cancel.pressed_at(ORIGIN + 500_000_000);
                view.input(&mut m, &[Key::Ok], 1., 1.);
                draw(&mut view, &mut m, 1.);
                view.input(&mut m, &[], 1., 1.1);
                let early = cancel.pressed_at(ORIGIN + 1_200_000_000);
                let crossed = Key::TimedTap((450., 263.), (450., 285.), ORIGIN + 1_400_000_000);
                view.input(&mut m, &[held, early, crossed], 1., 1.5);
                assert_eq!((m.route, m.cursor), (Route::Confirm, 0));
                view.input(&mut m, &[Key::Down, Key::Submit], 1., 1.6);
                assert_eq!((m.route, m.cursor), (Route::Confirm, 1));
                draw(&mut view, &mut m, 1.7);
                if key != cancel {
                    view.input(&mut m, &[key.pressed_at(ORIGIN + 1_650_000_000)], 1., 1.8);
                    assert_eq!(m.route, Route::Confirm);
                }
                view.input(&mut m, &[key.pressed_at(ORIGIN + 1_850_000_000)], 1., 1.9);
                assert_eq!(m.route, Route::Home);
            }
        }
    }

    #[test]
    fn failed_cancel_is_visible_and_retry_clears_the_error() {
        use crate::{
            backend::{Job, Link},
            view::View,
        };
        use std::{
            thread,
            time::{Duration, Instant},
        };
        let root = crate::backend::test_dir("cancel");
        let path = root.join("Roms/gba/8/game.gba");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let part = path.with_file_name(".romgi-part");
        fs::write(&part, b"abc").unwrap();
        let job = Job {
            id: 8,
            game: Game {
                title: "Synthetic game".into(),
                platform: "gba".into(),
                ..Game::default()
            },
            link: Link {
                filename: "game.gba".into(),
                url: "https://example.org/game.gba".into(),
                size: 6,
                ..Link::default()
            },
            done: 3,
            total: 6,
            state: State::Paused,
            error: String::new(),
            filing: None,
            path,
        };
        let mut other = job.clone();
        other.id = 9;
        other.path = root.join("Roms/gba/9/other.gba");
        other.link.filename = "other.gba".into();
        other.link.url = "https://example.org/other.gba".into();
        fs::create_dir_all(other.path.parent().unwrap()).unwrap();
        fs::write(other.path.with_file_name(".romgi-part"), b"xyz").unwrap();
        fs::write(
            root.join("queue.json"),
            serde_json::to_vec(&[job, other]).unwrap(),
        )
        .unwrap();
        let mut m = Model::new(root.clone());
        let wait = |m: &mut Model, ready: &dyn Fn(&Model) -> bool| {
            let end = Instant::now() + Duration::from_secs(3);
            while !ready(m) {
                assert!(Instant::now() < end, "timeout: {}", m.backend.status);
                m.poll();
                thread::sleep(Duration::from_millis(3));
            }
        };
        wait(&mut m, &|m| m.backend.queue_loaded && !m.backend.loading);
        let confirm = |m: &mut Model| {
            m.mark_visible_actions(std::iter::once((
                Action::Confirm,
                Some(&RowIdentity::Transfer(m.job)),
            )));
            m.ticks += 0.25;
            m.act(Action::Confirm);
        };
        // Force a real ledger-save failure after successful startup restore.
        fs::create_dir(root.join("queue.json.new")).unwrap();
        m.go(Route::Downloads);
        m.act(Action::Job(8));
        m.act(Action::Cancel);
        confirm(&mut m);
        assert_eq!(m.route, Route::Downloads);
        // Deliver the failure while the user is editing an unrelated credential.
        let catalog_status = m.backend.status.clone();
        m.go(Route::GridKey);
        m.edit = "synthetic-key-not-real".into();
        m.cursor = 3;
        m.hint = "Editor hint".into();
        let serial = m.serial;
        wait(&mut m, &|m| m.backend.cancel_failed == Some(8));
        assert_eq!(m.backend.status, catalog_status);
        assert_eq!(m.route, Route::GridKey);
        assert_eq!((m.serial, m.cursor), (serial, 3));
        assert_eq!(m.edit, "synthetic-key-not-real");
        assert_eq!(m.hint, "Editor hint");
        assert_eq!(m.backend.jobs.len(), 2);
        assert_eq!(fs::read(&part).unwrap(), b"abc");
        let visible = |m: &mut Model, role| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(686., 540.));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ctx| view.draw(ctx, m, role, rect, 1.),
            );
            frame.shapes.iter().any(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley.text() == "Can't cancel. Check storage and retry."
                        && !text.galley.elided
                        && rect.contains_rect(text.visual_bounding_rect())
                        && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                } else {
                    false
                }
            })
        };
        for role in [Role::Controls, Role::Solo, Role::Hero] {
            assert!(!visible(&mut m, role));
        }
        m.back();
        assert_eq!(m.route, Route::Downloads);
        for role in [Role::Controls, Role::Solo, Role::Hero] {
            assert!(
                visible(&mut m, role),
                "cancel error not readable in {role:?}"
            );
        }
        m.act(Action::Job(9));
        assert!(!visible(&mut m, Role::Solo));
        m.act(Action::Cancel);
        assert!(!visible(&mut m, Role::Solo));
        m.back();
        m.back();
        m.act(Action::Job(8));
        for role in [Role::Controls, Role::Solo, Role::Hero] {
            assert!(visible(&mut m, role));
        }
        m.act(Action::Cancel);
        for role in [Role::Controls, Role::Solo, Role::Hero] {
            assert!(visible(&mut m, role));
        }
        fs::remove_dir(root.join("queue.json.new")).unwrap();
        confirm(&mut m);
        assert!(
            !visible(&mut m, Role::Solo),
            "retry must clear the old error immediately"
        );
        wait(&mut m, &|m| {
            m.backend.jobs.len() == 1 && m.backend.jobs[0].id == 9
        });
        assert!(!part.exists());
        assert!(!visible(&mut m, Role::Solo));
    }

    #[test]
    fn busy_folder_shows_progress_and_rejects_stale_choices() {
        let mut m = fixture();
        assert!(!m.folder_busy);
        m.go(Route::Settings);
        m.cursor = 10;
        m.folder_busy = true;
        for status in [
            "Loading folder…",
            "Choosing folder…",
            "Disconnecting folder…",
        ] {
            m.folder_status = status.into();
            let rows = m.rows();
            assert_eq!(rows[m.cursor].action, Action::Nothing);
            assert_eq!(rows[m.cursor].hint, status);
            m.input(Key::Ok);
            m.act(Action::ChooseFolder);
            assert_eq!(m.pending_folder, None);
        }
        m.folder_ready = true;
        m.act(Action::DisconnectFolder);
        assert_eq!(m.pending_folder, None);
        m.folder_busy = false;
        m.input(Key::Ok);
        assert_eq!(m.pending_folder.take(), Some(2));
    }

    #[test]
    fn folder_settings_append_without_moving_updates_and_reject_stale_taps() {
        use crate::view::View;
        let mut m = fixture();
        assert_eq!(m.pending_folder, None);
        assert!(!m.folder_ready);
        m.act(Action::ChooseFolder);
        assert_eq!(m.pending_folder, None);
        for key in [
            Key::Left,
            Key::Ok,
            Key::Next,
            Key::Next,
            Key::Down,
            Key::Down,
        ] {
            m.input(key);
        }
        assert_eq!((m.route, m.cursor), (Route::Settings, 10));
        assert_eq!(m.rows()[9].action, Action::Go(Route::Updates));
        assert_eq!(m.rows()[10].action, Action::ChooseFolder);
        assert!(m.rows()[10].hint.contains("system subfolders"));
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, &mut m, Role::Controls, rect, 1.);
        });
        let tap = Key::Tap(450., 445.);
        m.folder_busy = true;
        view.input(&mut m, &[tap], 1., 1.);
        assert_eq!(m.pending_folder, None);
        m.folder_busy = false;
        view.input(&mut m, &[tap, tap], 1., 1.);
        assert_eq!(m.pending_folder.take(), Some(1));
        m.folder_ready = true;
        m.folder_status = "Handheld ROMs".into();
        assert_eq!(m.rows()[10].hint, "Handheld ROMs");
        assert_eq!(m.rows()[10].action, Action::DisconnectFolder);
        // A tap on the previous frame must not disconnect the new folder.
        view.input(&mut m, &[tap], 1., 1.1);
        m.act(Action::ChooseFolder);
        assert_eq!(m.pending_folder, None);
        m.input(Key::Ok);
        assert_eq!(m.pending_folder.take(), Some(2));
    }

    #[test]
    fn lower_screen_startup_defaults_to_auto_and_persists_without_reconnecting() {
        let m = fixture();
        assert!(!m.prefs.activity_first);
        let root = m.root.clone();
        drop(m);
        let legacy = br#"{"swap":true,"volume":25}"#;
        fs::write(root.join("preferences.json"), legacy).unwrap();
        let mut m = Model::new(root.clone());
        assert!(!m.prefs.activity_first && m.prefs.swap);
        assert_eq!(m.prefs.volume, 25);
        m.linked = true;
        for key in [Key::Left, Key::Ok, Key::Next, Key::Next, Key::Next] {
            m.input(key);
        }
        assert_eq!((m.route, m.cursor), (Route::Settings, 11));
        let rows = m.rows();
        assert_eq!(rows[11].label, "Lower screen startup");
        assert_eq!(rows[11].hint, "Auto • Applies on next app start");
        m.input(Key::Ok);
        assert!(m.prefs.activity_first && m.prefs.dual && m.prefs.swap);
        assert!(m.linked && !m.reconnect);
        assert_eq!((m.route, m.cursor), (Route::Settings, 11));
        assert_eq!(
            m.rows()[11].hint,
            "Activity first • Applies on next app start"
        );
        let stale = m.rows()[11].action;
        m.input(Key::Back);
        assert_eq!((m.route, m.cursor), (Route::Home, 7));
        m.act(stale);
        assert!(m.prefs.activity_first);
        drop(m);

        let mut m = Model::new(root.clone());
        assert!(m.prefs.activity_first && m.prefs.swap);
        m.go(Route::Settings);
        m.cursor = 11;
        m.input(Key::Submit);
        assert!(!m.prefs.activity_first && !m.reconnect);
        drop(m);
        let m = Model::new(root);
        assert!(!m.prefs.activity_first && m.prefs.swap);
        assert_eq!(m.prefs.volume, 25);
    }

    #[test]
    fn lower_screen_startup_rejects_repeated_taps_on_the_old_value() {
        use crate::view::View;
        let mut m = fixture();
        m.go(Route::Settings);
        m.cursor = 11;
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, &mut m, Role::Controls, rect, 1.);
        });
        let tap = Key::Tap(450., 445.);
        view.input(&mut m, &[tap, tap], 1., 1.);
        assert!(m.prefs.activity_first);
        view.input(&mut m, &[tap, Key::Back], 1., 1.1);
        assert!(m.prefs.activity_first);
        assert_eq!(m.route, Route::Home);
    }

    #[test]
    fn settings_explains_frames_are_not_visibility_and_shows_recovery_shortcuts() {
        use crate::view::View;
        let mut m = fixture();
        m.go(Route::Settings);
        let frames = "Presentation • Frames on 0 and 4";
        let warning = "Frames arriving • Android may cover app";
        let hint = "R3 reconnect • L3 one screen";
        m.prefs.dual = true;
        m.linked = true;
        m.display_status = frames.into();
        assert_eq!(m.rows()[0].hint, warning);
        assert_eq!(m.rows()[4].hint, format!("{frames}\n{hint}"));

        // Check the actual laid-out glyphs (not just the untruncated source
        // string) on the narrow supported panel as well as a wider panel.
        // The row position and both existing recovery actions stay unchanged.
        for width in [686., 1080.] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 540.));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            for role in [Role::Controls, Role::Solo, Role::Hero] {
                for (cursor, expected) in [(0, vec![warning]), (4, vec![frames, hint])] {
                    m.cursor = cursor;
                    let frame = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(rect),
                            ..Default::default()
                        },
                        |ctx| view.draw(ctx, &mut m, role, rect, 1.),
                    );
                    for value in expected {
                        assert!(
                            frame.shapes.iter().any(|shape| {
                                if let egui::Shape::Text(text) = &shape.shape {
                                    text.galley.text() == value
                                        && !text.galley.elided
                                        && rect.contains_rect(text.visual_bounding_rect())
                                        && shape
                                            .clip_rect
                                            .contains_rect(text.visual_bounding_rect())
                                } else {
                                    false
                                }
                            }),
                            "missing or truncated {value:?} at {width} / {role:?}"
                        );
                    }
                }
            }
            // Actual hero tap targets stay operable; a stale tap on the old
            // reconnect hit map after L3 must not re-enable dual mode.
            view.input(&mut m, &[Key::OneScreen], 1., 1.);
            assert!(!m.prefs.dual && !m.reconnect);
            assert_eq!(m.rows()[0].hint, "Off");
            assert_eq!(
                m.rows()[4].hint,
                format!("Look for the lower display again\n{hint}")
            );
            view.input(&mut m, &[Key::Tap(width - 80., 514.)], 1., 1.01);
            assert!(!m.prefs.dual && !m.reconnect);
            view.input(&mut m, &[Key::Reconnect], 1., 1.02);
            assert!(m.prefs.dual && m.reconnect);
            m.linked = false;
            assert_eq!(m.rows()[0].hint, "On • Single-screen controls");
            assert_eq!(
                m.rows()[4].hint,
                format!("Looking for a second display\n{hint}")
            );
            m.linked = true;
            m.display_status = frames.into();
        }
    }

    #[test]
    fn unsaved_pause_is_visible_in_downloads_and_disconnected_file_details() {
        let (mut m, _) = completed_export(b"abcdef", None);
        let warning = "Pause not saved. May resume on restart.";
        m.backend.jobs[0].state = State::Paused;
        m.backend.jobs[0].done = 3;
        m.backend.jobs[0].error = warning.into();
        assert_eq!(m.rows()[0].hint, warning);
        m.backend.jobs[0].link.target = Some(crate::backend::Target::Catalog {
            hash: "a".repeat(40),
            path: "pack/export.zip".into(),
        });
        m.backend.account.connected = false;
        assert_eq!(m.rows()[0].action, Action::Go(Route::TorBox));
        assert_eq!(m.rows()[0].hint, warning);
        m.go(Route::Downloads);
        assert_eq!(m.rows()[0].hint, warning);
        m.backend.jobs[0].error.clear();
        assert!(m.rows()[0].hint.contains("Paused"));
    }

    #[test]
    fn unsaved_timeout_is_visible_in_downloads_and_file_details() {
        let (mut m, _) = completed_export(b"abcdef", None);
        let warning = "Timeout not saved. May retry on restart.";
        let job = &mut m.backend.jobs[0];
        job.state = State::Failed;
        job.done = 3;
        job.error = warning.into();
        job.link.allow_uncached = true;
        job.link.target = Some(crate::backend::Target::Catalog {
            hash: "a".repeat(40),
            path: "pack/export.zip".into(),
        });
        m.backend.account.connected = true;
        assert_eq!(m.rows()[0].action, Action::Resume);
        assert_eq!(m.rows()[0].hint, warning);
        m.backend.account.connected = false;
        assert_eq!(m.rows()[0].action, Action::Go(Route::TorBox));
        assert_eq!(m.rows()[0].hint, warning);
        m.go(Route::Downloads);
        assert_eq!(m.rows()[0].hint, warning);
        m.backend.jobs[0].error =
            "TorBox made no progress for 30 minutes. Try Resume later.".into();
        assert!(m.rows()[0].hint.contains("Failed"));
    }

    #[test]
    fn queue_fetch_shows_remote_progress_and_warns_before_local_cancel() {
        let (mut m, _) = completed_export(b"abcdef", None);
        m.backend.jobs[0].state = State::Downloading;
        m.backend.jobs[0].done = 3;
        m.backend.jobs[0].link = crate::backend::Link {
            allow_uncached: true,
            target: Some(crate::backend::Target::Catalog {
                hash: "a".repeat(40),
                path: "pack/export.zip".into(),
            }),
            filename: "export.zip".into(),
            size: 6,
            ..Default::default()
        };
        m.backend.caching.insert(m.job, 0);
        assert_eq!(m.rows()[0].hint, "Waiting for TorBox");
        m.backend.caching.insert(m.job, 25);
        assert!(m.rows()[0].hint.contains("25%"));
        assert_eq!(m.backend.jobs[0].done, 3);
        m.act(Action::Cancel);
        assert_eq!(m.route, Route::Confirm);
        assert_eq!(m.rows()[0].action, Action::Back);
        assert!(m.rows()[1].hint.contains("TorBox may keep fetching"));
        m.act(Action::Back);
        m.backend.caching.remove(&m.job);
        assert_eq!(m.rows()[0].hint, format!("{} of {}", bytes(3), bytes(6)));
        m.backend.jobs[0].link.allow_uncached = false;
        m.act(Action::Cancel);
        assert_eq!(m.rows()[1].hint, "Delete the partial file");
    }

    #[test]
    fn completed_games_keep_export_and_offer_a_separate_manual_folder_copy() {
        let mut m = fixture();
        m.backend.jobs = vec![crate::backend::Job {
            id: 8,
            game: Game {
                platform: "gba".into(),
                title: "Test game".into(),
                ..Game::default()
            },
            link: crate::backend::Link {
                filename: "game.gba".into(),
                ..Default::default()
            },
            done: 6,
            total: 6,
            state: State::Complete,
            error: String::new(),
            path: m.root.join("game.gba"),
            filing: None,
        }];
        m.act(Action::Job(8));
        assert_eq!(m.rows()[0].action, Action::Export);
        assert_eq!(m.rows()[1].action, Action::ChooseFolder);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.pending_folder.take(), Some(1));
        m.folder_ready = true;
        m.backend.set_filing_enabled(Some(44));
        assert_eq!(m.rows()[1].action, Action::CopyToFolder(8));
        m.folder_busy = true;
        m.folder_status = "Disconnecting folder…".into();
        assert_eq!(m.rows()[0].action, Action::Export);
        assert_eq!(m.rows()[1].hint, m.folder_status);
        assert_eq!(m.rows()[1].action, Action::Nothing);
        m.act(Action::CopyToFolder(8));
        assert_eq!(m.backend.jobs[0].filing, None);
        m.folder_busy = false;
        m.act(Action::DisconnectFolder);
        m.act(Action::CopyToFolder(9));
        assert_eq!(m.pending_folder, None);
        assert_eq!(m.backend.jobs[0].filing, None);
        let ctx = egui::Context::default();
        let mut view = crate::view::View::new(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            view.draw(ctx, &mut m, Role::Solo, rect, 1.);
        });
        view.input(&mut m, &[Key::Ok], 1., 1.);
        assert!(m.export.is_none());
        assert_eq!(m.backend.jobs[0].filing, Some(44));
        assert_eq!(m.rows()[1].action, Action::Nothing);
        m.backend.jobs[0].filing = None;
        m.backend.jobs[0].link.name = "game.gba".into();
        m.backend.jobs[0].link.target = Some(crate::backend::Target::Cloud {
            torrent: 1,
            file: 2,
            remote_name: Some("game.gba".into()),
        });
        assert_eq!(m.rows().len(), 1);
        assert_eq!(m.rows()[0].action, Action::Export);
        m.backend.jobs[0].state = State::Downloading;
        assert_eq!(m.rows()[1].action, Action::Cancel);
    }

    fn completed_export(data: &[u8], sha256: Option<String>) -> (Model, PathBuf) {
        let mut m = fixture();
        let path = m.root.join("export.zip");
        fs::write(&path, data).unwrap();
        m.job = 1;
        m.backend.jobs.push(crate::backend::Job {
            id: m.job,
            game: Game::default(),
            link: crate::backend::Link {
                sha256,
                ..Default::default()
            },
            done: data.len() as u64,
            total: data.len() as u64,
            state: State::Complete,
            error: String::new(),
            path: path.clone(),
            filing: None,
        });
        m.go(Route::Transfer);
        m.mark_visible_actions(std::iter::once((
            Action::Export,
            Some(&RowIdentity::Transfer(m.job)),
        )));
        (m, path)
    }

    fn completed_transfer_with_folder(start: usize) -> Model {
        let (mut m, _) = completed_export(b"sample", None);
        m.set_input_origin(Some(0));
        m.linked = true;
        m.folder_ready = true;
        m.backend.set_filing_enabled(Some(44));
        m.backend.jobs[0].game.platform = "gba".into();
        m.backend.jobs[0].link.filename = "game.gba".into();
        m.cursor = start;
        assert_eq!(m.rows()[1].action, Action::CopyToFolder(1));
        m
    }

    fn draw_transfer(ctx: &egui::Context, view: &mut crate::view::View, m: &mut Model, t: f64) {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            view.draw(ctx, m, Role::Controls, rect, t);
        });
        m.present_cloud_focus(view.cloud_focus(m), t + 0.05);
    }

    #[test]
    fn transfer_tap_stays_on_its_original_destination() {
        let mut actual = vec![];
        for (start, from, to) in [
            (0, 265., 285.),
            (1, 285., 265.),
            (0, 235., 235.),
            (1, 315., 315.),
        ] {
            let mut m = completed_transfer_with_folder(start);
            let ctx = egui::Context::default();
            let mut controls = crate::view::View::new(&ctx);
            draw_transfer(&ctx, &mut controls, &mut m, 1.);
            controls.input(&mut m, &[], 1., 1.1);
            let tap = crate::touch::gesture(450., from, 450., to, 1_200_000_000);
            controls.input(&mut m, &[tap], 1., 1.3);
            actual.push((m.export.is_some(), m.backend.jobs[0].filing));
        }
        assert_eq!(
            actual,
            [
                (false, None),
                (false, None),
                (true, None),
                (false, Some(44))
            ]
        );
    }

    #[test]
    fn reversing_focus_cannot_slide_a_transfer_destination_under_a_stationary_tap() {
        let mut m = completed_transfer_with_folder(0);
        let ctx = egui::Context::default();
        let mut controls = crate::view::View::new(&ctx);
        draw_transfer(&ctx, &mut controls, &mut m, 1.);
        controls.input(&mut m, &[Key::Down], 1., 1.1);
        draw_transfer(&ctx, &mut controls, &mut m, 1.1);
        // With a +8 point shift this pixel belongs to Save. A reversal
        // to -8 points would put Copy under the same stationary finger.
        let held = Key::Tap(450., 275.).pressed_at(1_200_000_000);
        controls.input(&mut m, &[Key::Up], 1., 1.25);
        draw_transfer(&ctx, &mut controls, &mut m, 1.25);
        controls.input(&mut m, &[held], 1., 1.35);
        assert!(m.export.is_none());
        assert_eq!(m.backend.jobs[0].filing, None);
    }

    #[test]
    fn held_select_cannot_redirect_a_completed_transfer_after_focus_moves() {
        use crate::view::View;
        for (start, direction) in [(0, Key::Down), (1, Key::Up)] {
            let mut m = completed_transfer_with_folder(start);
            let ctx = egui::Context::default();
            let (mut controls, mut hero) = (View::new(&ctx), View::new(&ctx));
            draw_transfer(&ctx, &mut controls, &mut m, 1.);
            controls.input(&mut m, &[], 1., 1.1);
            // Both destinations stay visible while the other panel moves focus.
            hero.input(&mut m, &[direction], 1., 1.3);
            draw_transfer(&ctx, &mut controls, &mut m, 1.4);
            for down in [1_200_000_000, 1_420_000_000] {
                for key in [Key::Tap(815., 569.), Key::Ok, Key::Submit] {
                    controls.input(&mut m, &[key.pressed_at(down)], 1., 1.6);
                    assert!(m.export.is_none(), "stale {key:?} exported");
                    assert_eq!(m.backend.jobs[0].filing, None, "stale {key:?} copied");
                }
            }
            controls.input(&mut m, &[Key::TimedOk(1_650_000_000)], 1., 1.7);
            assert_eq!(m.export.is_some(), start == 1);
            assert_eq!(m.backend.jobs[0].filing, (start == 0).then_some(44));
        }
    }

    #[test]
    fn export_checks_completed_length_again_when_worker_opens_file() {
        let (mut m, path) = completed_export(b"abcdef", None);
        fs::write(&path, b"abcde").unwrap();
        m.act(Action::Export);
        let mut source = m.export.take().unwrap();
        assert_eq!(source.path, path);
        assert_eq!(source.expected, 6);
        assert!(source.open().is_none());
        assert_eq!(fs::read(&path).unwrap(), b"abcde");
        fs::write(&path, b"abcdef").unwrap();
        let mut copy = Vec::new();
        source
            .copy_pending(&mut source.open().unwrap(), &mut copy)
            .unwrap();
        assert_eq!(copy, b"abcdef");
        fs::write(&path, b"abcdefg").unwrap();
        assert!(source.open().is_none());
        fs::write(&path, b"").unwrap();
        source.expected = 0;
        assert!(source.open().is_none());
        source.expected = 6;
        fs::remove_file(path).unwrap();
        assert!(source.open().is_none());
    }

    #[test]
    fn export_checks_package_bytes_after_open_and_preserves_source_for_retry() {
        let package = vec![b'P'; 131_073];
        let checksum = "c5976da7c29dae342d8967b9b4010b76b430e3b860f9955695f248eadbbd547e";
        let (mut m, path) = completed_export(&package, Some(checksum.into()));
        m.act(Action::Export);
        let source = m.export.take().unwrap();
        for offset in [0, 65_536, 131_072] {
            let mut input = source.open().unwrap();
            let mut altered = package.clone();
            altered[offset] ^= 1;
            fs::write(&path, &altered).unwrap();
            let mut pending = Vec::new();
            let error = source.copy_pending(&mut input, &mut pending).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert_eq!(pending, altered);
            assert_eq!(fs::read(&path).unwrap(), altered);
            fs::write(&path, &package).unwrap();
        }
        let mut retry = Vec::new();
        source
            .copy_pending(&mut source.open().unwrap(), &mut retry)
            .unwrap();
        assert_eq!(retry, package);
    }

    #[test]
    fn large_lists_format_only_the_requested_window_without_changing_indices() {
        let mut m = fixture();
        m.prefs.stars = (0..4096)
            .map(|i| Game {
                title: format!("Game {i}"),
                ..Game::default()
            })
            .collect();
        m.go(Route::Favorite);
        let rows = m.window(0, 2048, 5);
        assert_eq!((rows.start, rows.total, rows.items.len()), (2044, 4096, 5));
        assert_eq!(rows.get(2048).unwrap().action, Action::Open(2048));
        assert!(rows.get(2043).is_none());
        let last = m.window(0, 5000, 1);
        assert_eq!(last.items[0].label, "Game 4095");
        m.cursor = 2048;
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.game.title, "Game 2049");
        m.go(Route::Downloads);
        assert_eq!(m.window(0, 0, 5).total, 2);
        m.go(Route::Library);
        assert_eq!(m.window(0, 0, 5).items[0].action, Action::Go(Route::Browse));
    }

    #[test]
    fn panels_negotiate_independently() {
        assert_eq!(preferred_rate(&[60., 90., 120., 144.], true), 120.);
        assert_eq!(preferred_rate(&[59.94], true), 59.94);
        assert_eq!(preferred_rate(&[60., 120.], false), 60.);
        assert_eq!(preferred_rate(&[], true), 0.);
    }
    #[test]
    fn every_tile_opens_and_returns_with_focus_and_a_new_transition() {
        let mut m = fixture();
        for expected in [
            Route::Browse,
            Route::Search,
            Route::Downloads,
            Route::Library,
            Route::Favorite,
            Route::Source,
            Route::Music,
            Route::Settings,
        ] {
            let cursor = m.cursor;
            let old = m.serial;
            m.input(Key::Ok);
            assert_eq!(m.route, expected);
            assert!(m.serial > old && !m.reverse);
            m.input(Key::Back);
            assert_eq!((m.route, m.cursor), (Route::Home, cursor));
            assert!(m.serial >= old + 2 && m.reverse);
            m.input(Key::Right);
        }
        assert_eq!(m.cursor, 0);
        m.input(Key::Left);
        assert_eq!(m.cursor, 7);
    }
    #[test]
    fn subroutes_back_confirm_and_no_catalog() {
        use Route::*;
        let mut m = fixture();
        m.input(Key::Ok);
        m.input(Key::Ok);
        assert_eq!(m.route, Source);
        m.act(Action::Edit);
        assert_eq!(m.route, EditSource);
        m.input(Key::Back);
        m.input(Key::Back);
        assert_eq!(m.route, Browse);
        for target in [Platform, Region, Game, Transfer, Confirm] {
            let serial = m.serial;
            m.act(Action::Go(target));
            assert_eq!(m.route, target);
            assert!(m.serial > serial && !m.reverse);
            m.input(Key::Back);
            assert!(m.reverse);
            assert_eq!(m.route, Browse);
        }
        m.input(Key::Home);
        assert_eq!(m.route, Home);
        assert!(m.history.is_empty());
    }
    #[test]
    fn edits_commit_only_on_submit() {
        let mut m = fixture();
        m.input(Key::Search);
        assert_eq!(m.keys.len(), 47);
        m.act(Action::Key(41));
        assert_eq!(m.keys.len(), 47);
        m.input(Key::Char('λ'));
        m.input(Key::Char('y'));
        m.input(Key::Delete);
        m.input(Key::Submit);
        assert_eq!(m.route, Route::Browse);
        assert_eq!(m.query, "λ");
        m.input(Key::Search);
        m.input(Key::Char('t'));
        m.input(Key::Back);
        assert_eq!(m.query, "λ");
    }
    #[test]
    fn browser_failure_reaches_both_keyboards_without_exposing_the_key() {
        use crate::view::View;
        let mut m = fixture();
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(686., 540.));
        let error = "No browser available. Open the provider's settings on another device.";
        let secret = "synthetic-editor-value";
        for editor in [Route::TorBoxKey, Route::GridKey] {
            m.go(editor);
            m.edit = secret.into();
            m.input(Key::Up);
            m.input(Key::Ok);
            assert_eq!(m.key_page.take(), m.key_provider());
            m.hint = error.into();
            for role in [Role::Controls, Role::Solo, Role::Hero] {
                let frame = ctx.run(egui::RawInput::default(), |ctx| {
                    view.draw(ctx, &mut m, role, rect, 1.);
                });
                let mut visible = false;
                for shape in &frame.shapes {
                    if let egui::Shape::Text(text) = &shape.shape {
                        assert!(!text.galley.text().contains(secret));
                        visible |= text.galley.text().contains("No browser available");
                    }
                }
                assert!(
                    visible,
                    "missing browser recovery hint on {editor:?} / {role:?}"
                );
            }
            m.input(Key::Ok);
            assert!(m.hint.is_empty());
            assert_eq!(m.edit, secret);
            assert_eq!(m.key_page.take(), m.key_provider());
            m.hint = error.into();
            m.input(Key::Back);
            assert!(m.hint.is_empty() && m.edit.is_empty());
        }
    }

    #[test]
    fn provider_links_use_the_correct_editor_and_keep_keyboard_focus() {
        use crate::view::View;
        let mut m = fixture();
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        for (settings, editor, provider, other) in [
            (
                Route::TorBox,
                Route::TorBoxKey,
                ApiProvider::TorBox,
                ApiProvider::SteamGridDB,
            ),
            (
                Route::GridSettings,
                Route::GridKey,
                ApiProvider::SteamGridDB,
                ApiProvider::TorBox,
            ),
        ] {
            m.act(Action::GetKeys(provider));
            assert!(m.key_page.is_none());
            m.go(settings);
            m.act(Action::GetKeys(other));
            assert!(m.key_page.is_none());
            m.act(Action::GetKeys(provider));
            assert_eq!(m.key_page.take(), Some(provider));
            m.go(editor);
            assert_eq!((m.keys.len(), m.cursor), (47, 0));
            m.input(Key::Ok);
            assert_eq!(m.edit, "1");
            m.act(Action::GetKeys(other));
            assert!(m.key_page.is_none());
            for key in [Key::Right, Key::Up, Key::Ok] {
                m.input(key);
            }
            assert!(m.key_button_focused);
            assert_eq!(m.key_page.take(), Some(provider));
            assert_eq!(m.masked_key(), "•");
            m.input(Key::Down);
            m.input(Key::Ok);
            assert_eq!(m.edit, "12");
            m.input(Key::Down);
            m.input(Key::Prev);
            assert!(m.key_button_focused);
            m.input(Key::Down);
            assert_eq!(m.cursor, 11);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, &mut m, Role::Controls, rect, 1.);
            });
            let tap = Key::Tap(770., 121.);
            view.input(&mut m, &[tap, tap], 1., 1.);
            assert_eq!((m.route, m.key_page), (editor, Some(provider)));
            assert_eq!(m.masked_key(), "••");
            m.input(Key::Back);
            view.input(&mut m, &[tap], 1., 1.1);
            assert_eq!(m.route, settings);
            assert!(m.edit.is_empty() && m.key_page.is_none() && !m.key_button_focused);
            m.input(Key::Home);
        }
    }

    #[test]
    fn rapid_a_opening_settings_cannot_toggle_dual_screen() {
        let mut m = fixture();
        m.set_input_origin(Some(0));
        m.input(Key::Left);
        let mut view = crate::view::View::new(&egui::Context::default());
        let batch = [Key::TimedOk(950_000_000), Key::TimedOk(990_000_000)];
        view.input(&mut m, &batch, 1., 1.);
        assert_eq!((m.route, m.cursor), (Route::Settings, 0));
        assert!(m.prefs.dual);
    }

    #[test]
    fn held_search_input_cannot_swap_screens_after_back() {
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        for key in [Key::Tap(410., 207.), Key::Ok, Key::Submit] {
            let mut m = fixture();
            m.linked = true;
            m.set_input_origin(Some(ORIGIN));
            m.go(Route::Settings);
            m.cursor = 1;
            m.input(Key::Search);
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let mut frame = |m: &mut Model, t, keys: &[Key]| {
                view.input(m, keys, 1., t);
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                    view.draw(ctx, m, Role::Controls, rect, t);
                });
            };
            frame(&mut m, 1., &[]);
            // The keypad's 5 and the Swap screens row share these pixels.
            let held = key.pressed_at(ORIGIN + 1_100_000_000);
            frame(&mut m, 1.2, &[Key::Back]);
            frame(&mut m, 1.5, &[]);
            frame(&mut m, 1.6, &[held]);
            assert_eq!((m.route, m.cursor), (Route::Settings, 1));
            assert!(!m.prefs.swap, "{key:?}");
            frame(&mut m, 1.7, &[key.pressed_at(ORIGIN + 1_650_000_000)]);
            assert!(m.prefs.swap, "{key:?}");
        }
    }

    #[test]
    fn held_tap_cannot_submit_after_panel_loss_swap_or_reconnect() {
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        for action in [
            None,
            Some(Action::OneScreen),
            Some(Action::Swap),
            Some(Action::Reconnect),
        ] {
            let mut m = fixture();
            m.linked = true;
            m.set_input_origin(Some(ORIGIN));
            m.go(Route::Search);
            m.input(Key::Char('z'));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let mut frame = |m: &mut Model, role, t, keys: &[Key]| {
                view.input(m, keys, 1., t);
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    view.draw(ctx, m, role, rect, t);
                });
            };
            // Reconnect can replace the peer without changing our role.
            let reconnect = action == Some(Action::Reconnect);
            let before = if reconnect {
                Role::Controls
            } else {
                Role::Hero
            };
            frame(&mut m, before, 1., &[]);
            let done = Key::Tap(810., 467.);
            let held = done.pressed_at(ORIGIN + 1_100_000_000);
            if let Some(action) = action {
                m.act(action);
            }
            if action.is_none() || !m.prefs.dual {
                m.linked = false;
                m.reset_panel_review();
            }
            let after = if m.linked { Role::Controls } else { Role::Solo };
            frame(&mut m, after, 1.2, &[]);
            frame(&mut m, after, 1.5, &[]);
            frame(&mut m, after, 1.6, &[held]);
            assert_eq!(m.route, Route::Search, "{action:?}");
            assert!(m.query.is_empty());
            assert_eq!(m.edit, "z");
            let fresh = done.pressed_at(ORIGIN + 1_650_000_000);
            frame(&mut m, after, 1.7, &[]);
            frame(&mut m, after, 1.8, &[fresh]);
            assert_eq!(m.route, Route::Browse);
            assert_eq!(m.query, "z");
        }
    }

    #[test]
    fn delayed_editor_activation_cannot_cross_the_recovery_redraw() {
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        for key in [Key::Submit, Key::Ok, Key::Next] {
            let mut m = fixture();
            m.linked = true;
            m.set_input_origin(Some(ORIGIN));
            m.go(Route::Search);
            m.input(Key::Char('z'));
            m.input(Key::Left);
            assert_eq!(m.keys[m.cursor], "Done");
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let mut frame = |m: &mut Model, role, t, keys: &[Key]| {
                view.input(m, keys, 1., t);
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    view.draw(ctx, m, role, rect, t);
                });
            };
            frame(&mut m, Role::Hero, 1., &[]);
            let queued = key.pressed_at(ORIGIN + 1_100_000_000);
            frame(&mut m, Role::Hero, 1.2, &[Key::OneScreen]);
            m.linked = false;
            frame(&mut m, Role::Solo, 1.25, &[]);
            frame(&mut m, Role::Solo, 1.3, &[queued]);
            assert_eq!(m.route, Route::Search, "{key:?}");
            assert_eq!(m.edit, "z");
            assert!(m.query.is_empty());
            let fresh = key.pressed_at(ORIGIN + 1_350_000_000);
            frame(&mut m, Role::Solo, 1.4, &[fresh]);
            assert_eq!(m.route, Route::Browse);
            assert_eq!(m.query, "z");
        }
    }

    #[test]
    fn stick_recovery_preserves_keypad_focus_text_and_history() {
        let mut m = fixture();
        m.prefs.swap = true;
        m.prefs.activity_first = true;
        m.cursor = 3;
        for route in [
            Route::Search,
            Route::EditSource,
            Route::TorBoxKey,
            Route::GridKey,
        ] {
            m.go(route);
            m.act(Action::Key(40)); // Shift
            m.act(Action::Key(41)); // Symbols
            m.input(Key::Char('z'));
            m.input(Key::Prev);
            let provider = m.key_provider().is_some();
            let serial = m.serial;
            m.reconnect = true;
            for (key, dual) in [(Key::OneScreen, false), (Key::Reconnect, true)] {
                m.input(key);
                assert_eq!((m.prefs.dual, m.reconnect), (dual, dual));
                assert_eq!((m.route, m.cursor, m.serial), (route, 41, serial));
                assert_eq!(m.edit, "z");
                assert!(m.shift && m.symbols && m.key_page.is_none());
                assert_eq!(m.key_button_focused, provider);
                let saved = fs::read(m.root.join("preferences.json")).unwrap();
                let prefs: Prefs = serde_json::from_slice(&saved).unwrap();
                assert_eq!(prefs.dual, dual);
                assert!(prefs.swap && prefs.activity_first);
            }
            m.input(Key::Back);
            assert_eq!((m.route, m.cursor), (Route::Home, 3));
        }
    }

    #[test]
    fn stick_recovery_blocks_stale_r1_submission_but_keeps_list_navigation() {
        use crate::view::View;
        for (shortcut, editor) in [
            (Key::OneScreen, Route::TorBoxKey),
            (Key::Reconnect, Route::GridKey),
        ] {
            let mut m = fixture();
            m.linked = true;
            m.go(Route::Settings);
            m.go(editor);
            m.input(Key::Char('z'));
            m.input(Key::Left);
            assert_eq!(m.keys[m.cursor], "Done");
            let ctx = egui::Context::default();
            let (mut top, mut bottom) = (View::new(&ctx), View::new(&ctx));
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                top.draw(ctx, &mut m, Role::Hero, rect, 1.);
                bottom.draw(ctx, &mut m, Role::Controls, rect, 1.);
            });
            top.input(&mut m, &[shortcut], 1., 1.);
            bottom.input(&mut m, &[Key::Next], 1., 1.01);
            assert_eq!(m.route, editor);
            let done = Key::Tap(810., 467.);
            bottom.input(&mut m, &[Key::Submit, Key::Ok, done], 1., 1.02);
            assert_eq!(m.route, editor);
            assert_eq!(m.masked_key(), "•");
            assert_eq!(m.keys[m.cursor], "Done");
            assert!(!m.key_button_focused);
            bottom.input(&mut m, &[Key::Back, Key::Next.pressed_at(1)], 1., 1.03);
            assert_eq!((m.route, m.cursor), (Route::Settings, 4));
        }
    }

    #[test]
    fn stick_reconnect_retires_both_hit_maps_even_when_still_linked() {
        use crate::view::View;
        let mut m = fixture();
        m.linked = true;
        m.go(Route::Settings);
        m.cursor = 2;
        let ctx = egui::Context::default();
        let (mut top, mut bottom) = (View::new(&ctx), View::new(&ctx));
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            top.draw(ctx, &mut m, Role::Hero, rect, 1.);
            bottom.draw(ctx, &mut m, Role::Controls, rect, 1.);
        });
        let swap = Key::Tap(80., 574.);
        let batch = [Key::Ok, Key::Reconnect, Key::OneScreen, Key::Submit, swap];
        top.input(&mut m, &batch, 1., 1.);
        assert!(m.reconnect && m.prefs.dual);
        top.input(&mut m, &[swap], 1., 1.01);
        bottom.input(&mut m, &[Key::Ok], 1., 1.02);
        assert!(m.prefs.high && !m.prefs.swap);
        assert_eq!((m.route, m.cursor), (Route::Settings, 2));
        // A fresh shortcut can still recover controls before either redraw.
        bottom.input(&mut m, &[Key::OneScreen, Key::Reconnect], 1., 1.03);
        assert!(!m.reconnect && !m.prefs.dual);
    }

    #[test]
    fn hero_reconnect_keeps_the_active_editor_and_expires_on_unlink() {
        use crate::view::View;
        let mut m = fixture();
        m.linked = true;
        m.go(Route::Search);
        m.input(Key::Char('A'));
        m.input(Key::Right);
        let ctx = egui::Context::default();
        let mut top = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 540.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            top.draw(ctx, &mut m, Role::Hero, rect, 1.);
        });
        let tap = Key::Tap(1760., 1028.);
        top.input(&mut m, &[tap, tap], 2., 1.);
        assert!(m.reconnect && m.prefs.dual && !m.prefs.swap);
        assert_eq!((m.route, m.cursor), (Route::Search, 1));
        assert_eq!(m.edit, "A");

        m.reconnect = false;
        m.linked = false;
        top.input(&mut m, &[tap], 2., 1.01);
        assert!(!m.reconnect);
        m.input(Key::Back);
        assert_eq!(m.route, Route::Home);
    }

    #[test]
    fn hero_one_screen_preserves_input_and_stays_off_until_reconnect() {
        use crate::view::View;
        for width in [686., 1080.] {
            let mut m = fixture();
            m.linked = true;
            m.reconnect = true;
            m.go(Route::Search);
            m.input(Key::Char('A'));
            m.input(Key::Right);
            let ctx = egui::Context::default();
            let mut top = View::new(&ctx);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 540.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                top.draw(ctx, &mut m, Role::Hero, rect, 1.);
            });
            let solo = Key::Tap((width - 240.) * 2., 1028.);
            let reconnect = Key::Tap((width - 80.) * 2., 1028.);
            top.input(&mut m, &[solo, solo, reconnect], 2., 1.);
            top.input(&mut m, &[reconnect], 2., 1.01);
            assert!(!m.prefs.dual && !m.reconnect);
            assert_eq!((m.route, m.cursor), (Route::Search, 1));
            assert_eq!(m.edit, "A");
            m.input(Key::Back);
            assert_eq!(m.route, Route::Home);

            let root = m.root.clone();
            drop(m);
            let mut m = Model::new(root.clone());
            assert!(!m.prefs.dual);
            m.go(Route::Settings);
            m.cursor = 4;
            m.input(Key::Ok);
            assert!(m.prefs.dual && m.reconnect);
            drop(m);
            assert!(Model::new(root).prefs.dual);
        }
    }

    #[test]
    fn queued_controller_press_cannot_reverse_a_redrawn_panel_change() {
        use crate::view::View;
        const ORIGIN: i64 = 10_000_000_000;
        for key in [Key::Ok, Key::Submit] {
            for (row, change, after) in [(0, Key::OneScreen, Role::Solo), (1, Key::Ok, Role::Hero)]
            {
                let mut m = fixture();
                m.linked = true;
                m.set_input_origin(Some(ORIGIN));
                m.go(Route::Settings);
                m.cursor = row;
                let ctx = egui::Context::default();
                let mut view = View::new(&ctx);
                let mut frame = |m: &mut Model, role, time, keys: &[Key]| {
                    view.input(m, keys, 1., time);
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                    let _ = ctx.run(egui::RawInput::default(), |ctx| {
                        view.draw(ctx, m, role, rect, time);
                    });
                };
                frame(&mut m, Role::Controls, 1., &[]);
                let queued = key.pressed_at(ORIGIN + 1_100_000_000);
                frame(&mut m, Role::Controls, 1.2, &[change]);
                m.linked = m.prefs.dual;
                frame(&mut m, after, 1.3, &[]);
                frame(&mut m, after, 1.4, &[]);
                frame(&mut m, after, 1.5, &[queued]);
                assert_eq!((m.prefs.dual, m.prefs.swap), (row == 1, row == 1));
                assert!(!m.reconnect);
                let fresh = key.pressed_at(ORIGIN + 1_550_000_000);
                frame(&mut m, after, 1.6, &[fresh]);
                assert!(m.prefs.dual && !m.prefs.swap);
                frame(&mut m, after, 1.7, &[Key::Back]);
                assert_eq!(m.route, Route::Home);
            }
        }
    }

    #[test]
    fn swapping_retires_both_panels_old_tap_targets() {
        use crate::view::View;
        let mut m = fixture();
        m.linked = true;
        m.go(Route::Settings);
        let (upper, lower) = (egui::Context::default(), egui::Context::default());
        let (mut top, mut bottom) = (View::new(&upper), View::new(&lower));
        let draw = |view: &mut View, ctx: &egui::Context, m: &mut Model, role| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, role, rect, 1.);
            });
        };
        let swap = Key::Tap(80., 574.);
        let rate = Key::Tap(450., 285.);
        draw(&mut top, &upper, &mut m, Role::Hero);
        draw(&mut bottom, &lower, &mut m, Role::Controls);
        top.input(&mut m, &[swap, swap], 1., 1.);
        assert!(m.prefs.swap);

        // The layout in progress still renders its pre-input role.
        draw(&mut top, &upper, &mut m, Role::Hero);
        bottom.input(&mut m, &[rate], 1., 1.01);
        top.input(&mut m, &[swap], 1., 1.02);
        assert!(m.prefs.swap && m.prefs.high);
        draw(&mut top, &upper, &mut m, Role::Controls);
        top.input(&mut m, &[rate], 1., 1.03);
        assert!(!m.prefs.high);

        // A controller activation queued twice still swaps only once.
        draw(&mut bottom, &lower, &mut m, Role::Hero);
        top.input(&mut m, &[Key::Up, Key::Ok, Key::Ok], 1., 1.04);
        assert!(!m.prefs.swap);

        // The second press can land on the other panel before it redraws.
        bottom.input(&mut m, &[Key::Ok], 1., 1.05);
        assert!(!m.prefs.swap);
        bottom.input(&mut m, &[Key::Submit], 1., 1.06);
        assert!(!m.prefs.swap);
        draw(&mut bottom, &lower, &mut m, Role::Controls);
        bottom.input(&mut m, &[Key::Ok], 1., 1.07);
        assert!(m.prefs.swap);
        bottom.input(&mut m, &[Key::Back], 1., 1.08);
        assert_eq!(m.route, Route::Home);
    }

    #[test]
    fn restored_volume_stays_in_range_without_discarding_other_settings() {
        let m = fixture();
        let root = m.root.clone();
        drop(m);
        fs::write(
            root.join("preferences.json"),
            br#"{"volume":255,"muted":true,"swap":true,"high":false}"#,
        )
        .unwrap();
        let mut m = Model::new(root);
        assert_eq!(m.prefs.volume, 100);
        assert!(m.prefs.muted && m.prefs.swap && !m.prefs.high);
        m.act(Action::Volume(-5));
        assert_eq!(m.prefs.volume, 95);
        assert!(!m.prefs.muted);
    }

    #[test]
    fn persistence_and_saved_games() {
        let mut m = fixture();
        let root = m.root.clone();
        m.game = Game {
            title: "Island".into(),
            slug: "island".into(),
            ..Game::default()
        };
        m.act(Action::Save);
        m.act(Action::Swap);
        m.act(Action::Motion);
        m.act(Action::Volume(-125));
        drop(m);
        let m = Model::new(root);
        assert_eq!(m.prefs.stars[0].slug, "island");
        assert!(m.prefs.swap && m.prefs.reduce);
        assert_eq!(m.prefs.volume, 0);
    }
}
