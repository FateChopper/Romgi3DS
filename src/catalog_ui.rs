//! Catalog screens share a model across the two native windows. The preview
//! reads small manifests on demand; the database worker owns every installation.
use super::{bytes, Action, Model, Route, Row, DEFAULT_CATALOG};
use crate::backend::SWITCH_CATALOGS;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub(super) struct CatalogUi {
    target: String,
    preview: Option<Receiver<Result<Preview, String>>>,
    summary: Option<Result<Preview, String>>,
    offered: Option<PathBuf>,
    importing: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CatalogAction {
    CheckDefault,
    CheckCurrent,
    CheckSwitch(usize),
    Select(usize),
    Activate,
    Delete,
    Install,
    Retry,
    Filter(usize),
}

use crate::backend::Manifest as Preview;

// Only the registered endpoints have a known format and download size.
pub(super) fn switch_catalog(address: &str) -> Option<(&'static str, &'static str)> {
    SWITCH_CATALOGS
        .into_iter()
        .find_map(|(url, name, subtitle)| (address == url).then_some((name, subtitle)))
}

fn manifest(address: &str) -> bool {
    address
        .split(['?', '#'])
        .next()
        .is_some_and(|s| s.rsplit('/').next() == Some("version.json"))
}

fn label(address: &str) -> String {
    if let Some((name, _)) = switch_catalog(address) {
        return name.into();
    }
    if address == DEFAULT_CATALOG
        || address == "https://raw.githubusercontent.com/caprado/romgi/main/db/romdb.db.gz"
    {
        return "Romgi catalog".into();
    }
    if let Some(url) = crate::backend::https(address) {
        let host = url.host_str().unwrap_or_default();
        let mut path = url.path().trim_end_matches('/');
        if manifest(address) {
            path = path.strip_suffix("/version.json").unwrap_or(path);
        }
        return format!("{host}{path}");
    }
    let file = Path::new(address)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Local catalog");
    if let Some((hash, name)) = file.split_once('-') {
        if hash.len() == 24 && hash.bytes().all(|n| n.is_ascii_hexdigit()) {
            return name.into();
        }
    }
    file.to_owned()
}

fn delete_staging(path: Option<PathBuf>) {
    if let Some(p) = path {
        let _ = fs::remove_file(p);
    }
}

impl Drop for CatalogUi {
    fn drop(&mut self) {
        delete_staging(self.offered.take());
        // A catalog worker can still own the file in self.importing at shutdown.
    }
}

impl Model {
    pub fn catalog_heading(&self) -> String {
        let b = &self.backend;
        match self.route {
            Route::Source if b.loading || (b.catalog_error && b.catalog_revision > 1) => {
                b.status.clone()
            }
            Route::Source if !b.available => "Choose your first catalog".into(),
            Route::Source if !b.version.is_empty() => {
                format!("{}   •   {}", label(&b.source), b.version)
            }
            Route::Source => label(&b.source),
            Route::ReviewCatalog | Route::CatalogOptions | Route::RemoveCatalog => {
                label(&self.catalog.target)
            }
            Route::LocalGuide => "Import a database from your device".into(),
            _ => String::new(),
        }
    }

    pub(super) fn filter_name(&self) -> &str {
        let b = &self.backend;
        if b.matched_switch_only() {
            return "Matched games";
        }
        if self.retail_switch() {
            return "All games • Match my files";
        }
        b.sources
            .iter()
            .find(|s| s.id == b.filter_id())
            .map(|s| s.name.as_str())
            .unwrap_or("All sources")
    }

    pub(super) fn catalog_rows(&self) -> Vec<Row> {
        use Action::{Back, Catalog, Edit, Go, Nothing};
        use CatalogAction::*;
        use Route::*;
        let b = &self.backend;
        let c = &self.catalog;
        let mut rows = Vec::new();
        let add_options = |rows: &mut Vec<Row>| {
            if !b.catalogs.iter().any(|a| label(a) == "Romgi catalog") {
                rows.push(Row::new(
                    "Romgi catalog",
                    "Check the latest weekly catalog",
                    5,
                    Catalog(CheckDefault),
                ));
            }
            rows.push(Row::new(
                "Add by address",
                "HTTPS, version.json or a database path",
                19,
                Edit,
            ));
            rows.push(Row::new(
                "Open a local file",
                "Import a .db or .db.gz from Files",
                3,
                Go(LocalGuide),
            ));
            for (i, (url, name, subtitle)) in SWITCH_CATALOGS.into_iter().enumerate() {
                if !b.catalogs.iter().any(|saved| saved == url) {
                    rows.push(Row::new(name, subtitle, 11, Catalog(CheckSwitch(i))));
                }
            }
        };
        match self.route {
            Source if b.loading => {
                rows.push(Row::new(
                    "Import in progress",
                    "You can leave this page while Romgi3Ds works",
                    2,
                    Nothing,
                ));
                rows.push(Row::new(
                    "Return to menu",
                    "Keep working in the background",
                    0,
                    Action::Home,
                ));
            }
            Source if !b.available => {
                add_options(&mut rows);
                if !b.catalogs.is_empty() {
                    rows.push(Row::new(
                        "Saved catalogs",
                        "Open an installed database",
                        3,
                        Go(Catalogs),
                    ));
                }
            }
            Source => {
                rows.push(Row::new(
                    if switch_catalog(&b.source).is_some() {
                        "Browse Nintendo Switch"
                    } else {
                        "Browse"
                    },
                    format!("{} titles   •   {} systems", b.total, b.platforms.len()),
                    0,
                    Go(Browse),
                ));
                rows.push(Row::new(
                    "Sources",
                    format!("{} listed   •   {}", b.sources.len(), self.filter_name()),
                    17,
                    Go(CatalogSources),
                ));
                if Path::new(&b.source).parent() == Some(self.root.join("inbox").as_path()) {
                    rows.push(Row::new(
                        "Update from Files",
                        "Open the original file again in Romgi3Ds",
                        2,
                        Go(LocalGuide),
                    ));
                } else {
                    rows.push(Row::new(
                        if manifest(&b.source) {
                            "Check for updates"
                        } else {
                            "Refresh catalog"
                        },
                        "Review before installing",
                        2,
                        Catalog(CheckCurrent),
                    ));
                }
                rows.push(Row::new(
                    "Saved catalogs",
                    format!("{} saved   •   Add, switch or remove", b.catalogs.len()),
                    3,
                    Go(Catalogs),
                ));
            }
            Catalogs => {
                for (i, address) in b.catalogs.iter().enumerate() {
                    let active = b.source == *address;
                    rows.push(Row::new(
                        label(address),
                        if active {
                            "Active catalog"
                        } else {
                            "Saved on device"
                        },
                        if active { 5 } else { 3 },
                        Catalog(Select(i)),
                    ));
                }
                add_options(&mut rows);
            }
            CatalogOptions => {
                if c.target == b.source {
                    rows.push(Row::new(
                        "Active catalog",
                        "Open catalog settings",
                        5,
                        Go(Source),
                    ));
                } else {
                    rows.push(Row::new(
                        "Use this catalog",
                        "Open the saved copy offline",
                        5,
                        Catalog(Activate),
                    ));
                    rows.push(Row::new(
                        "Remove saved copy",
                        "Keep downloads and favorites",
                        22,
                        Go(RemoveCatalog),
                    ));
                }
                rows.push(Row::new("Back to saved catalogs", "", 21, Back));
            }
            RemoveCatalog => {
                rows.push(Row::new("Keep catalog", "Return without changes", 21, Back));
                rows.push(Row::new(
                    "Remove saved copy",
                    "The original file will stay in place",
                    22,
                    Catalog(Delete),
                ));
            }
            LocalGuide => {
                rows.push(Row::new(
                    "1. Open Files",
                    "Find a Romgi v4 SQLite database or gzip archive",
                    3,
                    Nothing,
                ));
                rows.push(Row::new(
                    "2. Open with Romgi3Ds",
                    "Review the local copy, then choose Import",
                    5,
                    Nothing,
                ));
                rows.push(Row::new(
                    "Enter a path instead",
                    "Use a file Romgi3Ds can read",
                    19,
                    Edit,
                ));
            }
            CatalogSources => {
                rows.push(Row::new(
                    "All sources",
                    if b.sources.is_empty() {
                        "No source metadata available"
                    } else {
                        "Show the full catalog"
                    },
                    5,
                    Catalog(Filter(0)),
                ));
                if self.retail_switch() {
                    rows.push(Row::new(
                        "Matched games",
                        "Only games found in your files",
                        11,
                        Action::MatchedSwitch,
                    ));
                    rows.push(self.switch_folder_row(None));
                    rows.push(self.switch_account_row(false));
                    return rows;
                }
                for (i, s) in b.sources.iter().enumerate() {
                    let status = match s.status.as_str() {
                        "ok" => "OK",
                        "degraded" => "Degraded",
                        "stale" => "Stale",
                        "down" | "offline" | "error" => "Offline",
                        _ => "Unknown",
                    };
                    let mut line = vec![status.to_owned()];
                    if let Some(n) = s.entries {
                        line.push(format!("{n} titles"));
                    }
                    if let Some(n) = s.links {
                        line.push(format!("{n} links"));
                    }
                    if s.requires_auth {
                        line.push("Login required".into());
                    }
                    if !s.kind.is_empty() && s.kind != "catalog" {
                        line.push(s.kind.clone());
                    }
                    rows.push(Row::new(
                        &s.name,
                        line.join("   •   "),
                        if s.id == b.filter_id() { 5 } else { 17 },
                        Catalog(Filter(i + 1)),
                    ));
                }
            }
            ReviewCatalog => {
                if let Some((_, subtitle)) = switch_catalog(&c.target) {
                    // Enter on a non-actionable row so repeated A presses cannot
                    // start a large transfer before the user reads the review.
                    let homebrew = c.target == crate::backend::SWITCH_HOMEBREW;
                    rows.push(Row::new(
                        if homebrew {
                            "Homebrew downloads"
                        } else {
                            "Switch game listings"
                        },
                        subtitle,
                        11,
                        Nothing,
                    ));
                    rows.push(Row::new(
                        if b.available && b.source == c.target {
                            "Update catalog"
                        } else {
                            "Import catalog"
                        },
                        if homebrew {
                            "Choose individual ZIPs in Browse"
                        } else {
                            "Match your own files by title ID"
                        },
                        2,
                        Catalog(Install),
                    ));
                } else if c.preview.is_some() {
                    rows.push(Row::new(
                        "Checking version…",
                        "Reading the catalog manifest",
                        17,
                        Nothing,
                    ));
                } else if let Some(Err(message)) = &c.summary {
                    rows.push(Row::new("Try again", message, 17, Catalog(Retry)));
                } else {
                    let updating = b.available && b.source == c.target;
                    let current = updating
                        && c.summary
                            .as_ref()
                            .and_then(|r| r.as_ref().ok())
                            .is_some_and(|p| p.version == b.version);
                    if current {
                        rows.push(Row::new(
                            "Up to date",
                            format!("Version {} is installed", b.version),
                            5,
                            Back,
                        ));
                    }
                    let summary = match &c.summary {
                        Some(Ok(info)) => format!(
                            "{}   •   {} titles   •   {}",
                            info.version,
                            info.entries,
                            bytes(info.size)
                        ),
                        _ if c.offered.is_some() => "Save a copy on this device".into(),
                        _ => "Validate and save a local copy".into(),
                    };
                    rows.push(Row::new(
                        if current {
                            "Reinstall catalog"
                        } else if updating {
                            "Update catalog"
                        } else {
                            "Import catalog"
                        },
                        summary,
                        2,
                        Catalog(Install),
                    ));
                    if let Some(Ok(info)) = &c.summary {
                        if info.uncompressed_size > 0 {
                            rows.push(Row::new(
                                "Storage",
                                format!("{} before indexing", bytes(info.uncompressed_size)),
                                3,
                                Nothing,
                            ));
                        }
                    }
                }
                rows.push(Row::new("Cancel", "Keep the current catalog", 21, Back));
            }
            _ => {}
        }
        rows
    }

    pub(super) fn poll_catalog(&mut self, revision: u64, slot: u64) {
        if let Some(rx) = &self.catalog.preview {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(Err("Catalog check interrupted.".into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(info) = result {
                // Pending rows are Checking and Cancel. Storage and version
                // details can move Cancel when the manifest arrives.
                let cancel = self.route == Route::ReviewCatalog && self.cursor == 1;
                self.catalog.preview = None;
                self.catalog.summary = Some(info);
                if self.route == Route::ReviewCatalog {
                    self.cursor = if cancel {
                        self.catalog_rows().len() - 1
                    } else {
                        0
                    };
                    self.serial += 1;
                }
            }
        }
        let b = &self.backend;
        if b.catalog_revision == revision || b.loading {
            return;
        }
        delete_staging(self.catalog.importing.take());
        if b.available && !b.catalog_error {
            self.offset = 0;
            if b.slot != slot {
                self.query.clear();
                self.region.clear();
                self.platform.clear();
            } else {
                // A refresh can retire a system or region without changing slots.
                // Keep valid filters and replace the page requested with stale ones.
                let stale_system =
                    !self.platform.is_empty() && !b.platforms.contains(&self.platform);
                let stale_region = !self.region.is_empty() && !b.regions.contains(&self.region);
                if stale_system {
                    self.platform.clear();
                }
                if stale_region {
                    self.region.clear();
                }
                if stale_system || stale_region {
                    self.search();
                }
            }
        }
        // A favorite can be opened while the catalog worker is busy. Its
        // initial details request was skipped. Resolve it against the catalog
        // that actually opened, including the previous copy after a failure.
        if self.route == Route::Game
            && self.backend.available
            && crate::backend::belongs_to(&self.game.slug, self.backend.slot)
        {
            self.backend.details(self.game.slug.clone());
        }
        if matches!(
            self.route,
            Route::Source | Route::Catalogs | Route::Browse | Route::CatalogSources
        ) {
            self.serial += 1;
            self.cursor = 0;
        }
    }

    pub(super) fn close_review(&mut self) {
        self.catalog.summary = None;
        self.catalog.preview = None;
        delete_staging(self.catalog.offered.take());
    }

    #[cfg(any(target_os = "android", test))]
    pub fn offer_catalog(&mut self, path: Result<PathBuf, String>) {
        match path {
            Ok(p) if p.parent() == Some(self.root.join("inbox").as_path()) => {
                if self.catalog.importing.is_some() || self.catalog.offered.is_some() {
                    if self.catalog.offered.as_ref() != Some(&p)
                        && self.catalog.importing.as_ref() != Some(&p)
                    {
                        delete_staging(Some(p));
                    }
                    self.hint = "Finish the current import first.".into();
                    return;
                }
                self.review_catalog(p.to_string_lossy().to_string(), Some(p));
            }
            result => {
                if self.catalog.offered.is_none() && self.catalog.importing.is_none() {
                    self.go(Route::Source);
                }
                self.hint = result
                    .err()
                    .unwrap_or_else(|| "Could not open this file.".into());
            }
        }
    }

    pub(super) fn review_catalog(&mut self, address: String, offered: Option<PathBuf>) {
        if self.backend.loading && self.backend.catalog_revision > 0 {
            delete_staging(offered);
            self.hint = "Wait for the current import to finish.".into();
            return;
        }
        self.close_review();
        // A built-in Switch review is entirely local, including on refresh.
        if switch_catalog(&address).is_none() && manifest(&address) {
            let (tx, rx) = mpsc::channel();
            let src = address.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::backend::preview(&src));
            });
            self.catalog.preview = Some(rx);
        }
        self.catalog.target = address;
        self.catalog.offered = offered;
        // A Files offer can replace a live review without changing route.
        if self.route == Route::ReviewCatalog {
            self.change(Route::ReviewCatalog, 0, false);
        } else {
            self.go(Route::ReviewCatalog);
        }
        #[cfg(all(target_os = "android", feature = "device-smoke"))]
        if self.catalog.target == SWITCH_CATALOGS[0].0 && self.catalog.preview.is_none() {
            log::info!("Switch games US review ready");
        }
    }

    pub(super) fn catalog_action(&mut self, action: CatalogAction) {
        use CatalogAction::*;
        if self.backend.loading {
            self.hint = "Please wait for the catalog.".into();
            return;
        }
        match action {
            CheckDefault => self.review_catalog(DEFAULT_CATALOG.into(), None),
            CheckCurrent => self.review_catalog(self.backend.source.clone(), None),
            CheckSwitch(i) => {
                if let Some(&(url, _, _)) = SWITCH_CATALOGS.get(i) {
                    self.review_catalog(url.into(), None);
                }
            }
            Retry => self.review_catalog(self.catalog.target.clone(), None),
            Select(i) => {
                if let Some(address) = self.backend.catalogs.get(i) {
                    self.catalog.target = address.clone();
                    self.go(Route::CatalogOptions);
                }
            }
            Filter(i) => {
                let id = i
                    .checked_sub(1)
                    .and_then(|n| self.backend.sources.get(n))
                    .map(|source| source.id.clone())
                    .unwrap_or_default();
                self.offset = 0;
                self.backend.filter_source(id);
                self.go(Route::Browse);
                self.cursor = 0;
            }
            Activate | Delete | Install => {
                let address = self.catalog.target.clone();
                match action {
                    Activate => self.backend.switch(address),
                    Delete => self.backend.remove(address),
                    Install => {
                        if self.route != Route::ReviewCatalog
                            || self.catalog.preview.is_some()
                            || self.catalog.summary.as_ref().is_some_and(Result::is_err)
                        {
                            return;
                        }
                        self.catalog.importing = self.catalog.offered.take();
                        let reviewed = self.catalog.summary.take().and_then(Result::ok);
                        self.backend.refresh(address, reviewed);
                    }
                    _ => unreachable!(),
                }
                // A completed import or switch must not leave the previous
                // catalog's detail views or submitted review in the back stack.
                self.history.clear();
                self.history.push((Route::Home, 5));
                self.change(Route::Source, 0, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Key, Role, Route::*};
    use crate::view::View;
    use std::time::{Duration, Instant};

    fn wait(m: &mut Model) {
        let now = Instant::now();
        loop {
            m.poll();
            if !m.backend.busy
                && !m.backend.loading
                && !m.backend.details_busy
                // The queue worker writes its initial snapshot independently.
                // Wait for that write before a test can remove its directory.
                && (m.backend.queue_loaded || m.backend.queue_error)
                && m.catalog.preview.is_none()
            {
                break;
            }
            assert!(
                now.elapsed() < Duration::from_secs(180),
                "Timed out: {}",
                m.backend.status
            );
            std::thread::sleep(Duration::from_millis(6));
        }
    }

    fn session() -> Model {
        let dir = crate::backend::test_dir("library");
        let mut m = Model::new(dir);
        wait(&mut m);
        m.act(Action::Go(Source));
        m
    }

    #[test]
    fn switch_reviews_are_offline_and_controller_cancel_restores_focus() {
        let mut m = session();
        let rows = m.rows();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].label, "Romgi catalog");
        assert_eq!(rows[1].action, Action::Edit);
        assert_eq!(rows[2].action, Action::Go(LocalGuide));
        m.input(Key::Down);
        m.input(Key::Down);
        for (i, (url, name, subtitle)) in SWITCH_CATALOGS.into_iter().enumerate() {
            m.input(Key::Down);
            assert_eq!(m.cursor, i + 3);
            assert_eq!(rows[m.cursor].label, name);
            m.input(Key::Ok);
            assert_eq!((m.route, m.cursor), (ReviewCatalog, 0));
            assert_eq!(m.catalog.target, url);
            assert_eq!(m.catalog_heading(), name);
            assert!(m.catalog.preview.is_none() && m.catalog.summary.is_none());
            let review = m.rows();
            assert_eq!(
                review[0].label,
                if i == 2 {
                    "Homebrew downloads"
                } else {
                    "Switch game listings"
                }
            );
            assert_eq!(review[0].hint, subtitle);
            assert!(subtitle.contains(if i == 2 { "16 MiB" } else { "100 MB" }));
            assert_eq!(review[1].label, "Import catalog");
            assert_eq!(review[1].action, Action::Catalog(CatalogAction::Install));
            assert_eq!(review[2].action, Action::Back);
            m.input(Key::Ok);
            assert_eq!(m.route, ReviewCatalog);
            assert!(!m.backend.loading);
            m.input(Key::Down);
            m.input(Key::Down);
            m.input(Key::Ok);
            assert_eq!((m.route, m.cursor), (Source, i + 3));
            m.act(review[1].action);
            assert!(!m.backend.loading && !m.backend.available);
        }
        let root = m.root.clone();
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn switch_labels_refresh_and_metadata_guidance_require_exact_urls() {
        let mut m = session();
        m.backend.available = true;
        m.game.slug = format!("rg::{}::sample", m.backend.slot);
        for (i, (url, name, _)) in SWITCH_CATALOGS.into_iter().enumerate() {
            m.backend.source = url.into();
            m.backend.catalogs = vec![url.into()];
            assert_eq!(m.catalog_heading(), name);
            assert_eq!(m.rows()[0].label, "Browse Nintendo Switch");
            m.input(Key::Ok);
            assert_eq!(m.route, Browse);
            m.input(Key::Back);
            m.input(Key::Down);
            m.input(Key::Down);
            m.input(Key::Ok);
            assert_eq!(m.route, ReviewCatalog);
            assert_eq!(m.rows()[1].label, "Update catalog");
            assert!(m.catalog.preview.is_none() && !m.backend.loading);
            m.input(Key::Back);
            m.input(Key::Down);
            m.input(Key::Ok);
            assert_eq!(m.route, Catalogs);
            let saved = m.rows();
            assert_eq!(saved[0].label, name);
            assert_eq!(saved[0].action, Action::Catalog(CatalogAction::Select(0)));
            assert_eq!(saved.iter().filter(|row| row.label == name).count(), 1);
            let lookalike = format!("{url}?other");
            m.backend.catalogs[0] = lookalike.clone();
            assert_ne!(label(&lookalike), name);
            assert!(m
                .rows()
                .iter()
                .any(|r| r.action == Action::Catalog(CatalogAction::CheckSwitch(i))));
            m.input(Key::Back);
            m.act(Action::Go(Game));
            if i == 2 {
                assert_eq!(m.rows()[1].label, "Refresh Switch homebrew");
                assert_eq!(
                    m.rows()[1].action,
                    Action::Catalog(CatalogAction::CheckCurrent)
                );
            } else {
                assert_eq!(m.rows()[1].label, "Metadata only");
                assert_eq!(m.rows()[1].action, Action::Go(Catalogs));
            }
            m.backend.source = lookalike;
            assert_eq!(m.rows()[1].label, "No compatible files");
            m.input(Key::Back);
            m.cursor = 0;
        }
        let root = m.root.clone();
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn refresh_drops_only_filters_missing_from_the_new_catalog() {
        let mut m = session();
        fs::create_dir_all(&m.root).unwrap();
        let path = m.root.join("fixture.db");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE entries(slug TEXT PRIMARY KEY, title TEXT, platform TEXT, boxart_url TEXT);
             CREATE TABLE regions(id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE regions_entries(entry TEXT, region INTEGER);
             CREATE TABLE sources(id TEXT PRIMARY KEY, auth_required INTEGER);
             CREATE TABLE links(entry TEXT, name TEXT, url TEXT, filename TEXT, size INTEGER,
                 source_id TEXT, requires_auth INTEGER, torrent_infohash TEXT, type TEXT, format TEXT);
             INSERT INTO entries VALUES('a','Lake','gb',NULL);
             INSERT INTO regions VALUES(1,'EU');
             INSERT INTO regions_entries VALUES('a',1);
             INSERT INTO links(entry,url,filename) VALUES('a','https://example.org/a.zip','a.zip');",
        )
        .unwrap();
        let refresh = |m: &mut Model| {
            m.backend.refresh(path.display().to_string(), None);
            wait(m);
            assert!(!m.backend.catalog_error, "{}", m.backend.status);
            assert_eq!(m.backend.games.len(), 1);
        };
        refresh(&mut m);
        m.query = "Lake".into();
        m.platform = "gb".into();
        m.region = "EU".into();
        m.search();
        wait(&mut m);
        db.execute_batch("UPDATE entries SET platform='gba'")
            .unwrap();
        refresh(&mut m);
        assert!(m.platform.is_empty());
        assert_eq!(m.region, "EU");
        m.platform = "gba".into();
        m.search();
        wait(&mut m);
        db.execute_batch("UPDATE regions SET name='US'").unwrap();
        refresh(&mut m);
        assert_eq!(m.platform, "gba");
        assert!(m.region.is_empty());
        assert_eq!(m.query, "Lake");
        m.prefs.stars.push(m.backend.games[0].clone());
        m.backend.refresh(path.display().to_string(), None);
        m.act(Action::Go(Favorite));
        m.act(Action::Open(0));
        assert_eq!(m.route, Game);
        assert!(m.backend.links.is_empty());
        wait(&mut m);
        assert_eq!(m.backend.links.len(), 1);
        assert_eq!(m.backend.links[0].filename, "a.zip");
        let root = m.root.clone();
        drop(db);
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn only_a_confirmed_private_copy_can_be_installed() {
        let mut m = session();
        let path = m
            .root
            .join("inbox")
            .join("000000000000000000000000-Test.db");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "Not SQLite").unwrap();
        let outside = m.root.join("other.db");
        fs::write(&outside, "Keep").unwrap();
        m.offer_catalog(Ok(outside.clone()));
        assert_ne!(m.route, ReviewCatalog);
        assert!(outside.exists());
        m.offer_catalog(Ok(path.clone()));
        assert_eq!(m.route, ReviewCatalog);
        assert_eq!(m.catalog_heading(), "Test.db");
        m.offer_catalog(Err("Already opening".into()));
        assert_eq!(m.route, ReviewCatalog);
        assert!(path.is_file());
        assert!(!m.backend.loading);
        m.input(Key::Back);
        assert!(!path.exists());
        fs::write(&path, "not SQLite").unwrap();
        m.offer_catalog(Ok(path.clone()));
        m.input(Key::Ok);
        assert_eq!(m.route, ReviewCatalog);
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        draw_review(&ctx, &mut view, &mut m, Role::Solo);
        view.input(&mut m, &[Key::Ok], 1., 1.);
        assert_eq!(m.route, Source);
        wait(&mut m);
        assert!(m.backend.catalog_error && !m.backend.available);
        assert!(!path.exists());
        assert!(outside.exists());
        let root = m.root.clone();
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn catalog_removal_requires_a_fresh_choice() {
        const ORIGIN: i64 = 10_000_000_000;
        let remove = Key::Tap(450., 300.);
        for role in [Role::Solo, Role::Controls] {
            for key in [remove, Key::Tap(815., 569.), Key::Ok, Key::Submit] {
                let mut m = session();
                let root = m.root.clone();
                let manifest = crate::backend::fixture_manifest(&root);
                let archive = root.join("romdb.db.gz");
                for input in [&manifest, &archive] {
                    let source = input.display().to_string();
                    let reviewed = crate::backend::preview(&source).ok();
                    m.backend.refresh(source, reviewed);
                    wait(&mut m);
                    assert!(!m.backend.catalog_error);
                }
                assert_eq!(m.backend.catalogs.len(), 2);
                m.act(Action::Go(Catalogs));
                m.input(Key::Ok);
                m.input(Key::Down);
                assert_eq!(m.rows()[m.cursor].action, Action::Go(RemoveCatalog));
                m.set_input_origin(Some(ORIGIN));
                let ctx = egui::Context::default();
                let mut view = View::new(&ctx);
                draw_review(&ctx, &mut view, &mut m, role);
                // Remove saved copy appears on both pages at the same point.
                let held = remove.pressed_at(ORIGIN + 1_100_000_000);
                view.input(&mut m, &[Key::Ok], 1., 1.2);
                assert_eq!((m.route, m.cursor), (RemoveCatalog, 0));
                draw_review(&ctx, &mut view, &mut m, role);
                view.input(&mut m, &[], 1., 1.3);
                let early = remove.pressed_at(ORIGIN + 1_400_000_000);
                view.input(&mut m, &[held, early], 1., 1.6);
                wait(&mut m);
                assert_eq!(
                    (m.route, m.cursor, m.backend.catalogs.len()),
                    (RemoveCatalog, 0, 2)
                );
                let crossed = Key::TimedTap((450., 263.), (450., 285.), ORIGIN + 1_700_000_000);
                view.input(&mut m, &[crossed], 1., 1.8);
                assert_eq!((m.route, m.cursor), (RemoveCatalog, 0));
                view.input(&mut m, &[Key::Down, Key::Submit], 1., 1.9);
                assert_eq!((m.route, m.cursor), (RemoveCatalog, 1));
                draw_review(&ctx, &mut view, &mut m, role);
                m.present_cloud_focus(view.cloud_focus(&m), 2.);
                if key != remove {
                    view.input(&mut m, &[key.pressed_at(ORIGIN + 1_950_000_000)], 1., 2.05);
                    assert_eq!((m.route, m.cursor), (RemoveCatalog, 1));
                }
                view.input(&mut m, &[key.pressed_at(ORIGIN + 2_100_000_000)], 1., 2.2);
                wait(&mut m);
                assert_eq!((m.route, m.backend.catalogs.len()), (Source, 1));
                assert_eq!(m.backend.source, archive.display().to_string());
                assert!(manifest.is_file() && archive.is_file());
                drop(m);
                let _ = fs::remove_dir_all(root);
            }
        }
    }

    #[test]
    fn saved_catalog_actions_keep_the_active_copy_safe() {
        let mut m = session();
        m.backend.available = true;
        m.backend.source = "https://example.org/a.db".into();
        m.backend.catalogs = vec![m.backend.source.clone(), "https://example.org/b.db".into()];
        m.act(Action::Go(Catalogs));
        m.input(Key::Ok);
        assert!(m
            .rows()
            .iter()
            .all(|r| r.action != Action::Go(RemoveCatalog)));
        m.input(Key::Back);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.route, CatalogOptions);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.route, RemoveCatalog);
        m.input(Key::Ok);
        assert_eq!(m.route, CatalogOptions);
        assert_eq!(m.backend.catalogs.len(), 2);
        assert!(!m.backend.loading);
        let root = m.root.clone();
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    fn draw_review(ctx: &egui::Context, view: &mut View, m: &mut Model, role: Role) {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, m, role, rect, 1.);
        });
    }

    fn resolve_preview(m: &mut Model, ctx: &egui::Context, view: &mut View, cancel: bool) {
        // Deliver a local manifest between drawing the pending review and
        // dispatching its next input batch, in Surface::layout order.
        let (tx, rx) = mpsc::channel();
        m.catalog.target = crate::backend::fixture_manifest(&m.root)
            .display()
            .to_string();
        m.catalog.preview = Some(rx);
        m.go(ReviewCatalog);
        if cancel {
            m.input(Key::Down);
            assert_eq!(m.rows()[m.cursor].label, "Cancel");
        }
        draw_review(ctx, view, m, Role::Controls);
        let serial = m.serial;
        tx.send(crate::backend::preview(&m.catalog.target)).unwrap();
        m.poll();
        assert_ne!(m.serial, serial);
        assert!(m.catalog.summary.as_ref().unwrap().is_ok());
    }

    #[test]
    fn manifest_preview_preserves_cancel_on_queued_confirmation() {
        for key in [Key::Ok, Key::Submit] {
            let mut m = session();
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            resolve_preview(&mut m, &ctx, &mut view, true);
            view.input(&mut m, &[key], 1., 1.);
            assert!(!m.backend.loading, "Cancel started an import");
            assert_eq!(m.route, Source);
            let root = m.root.clone();
            drop(m);
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn manifest_preview_requires_visible_controls_before_install() {
        let mut m = session();
        let ctx = egui::Context::default();
        let (mut controls, mut hero) = (View::new(&ctx), View::new(&ctx));
        resolve_preview(&mut m, &ctx, &mut controls, false);
        assert_eq!(
            m.rows()[m.cursor].action,
            Action::Catalog(CatalogAction::Install)
        );
        for key in [Key::Tap(450., 235.), Key::Ok, Key::Submit] {
            controls.input(&mut m, &[key], 1., 1.);
            assert_eq!(m.route, ReviewCatalog, "stale input {key:?}");
        }
        draw_review(&ctx, &mut hero, &mut m, Role::Hero);
        hero.input(&mut m, &[Key::Ok, Key::Submit], 1., 1.1);
        assert_eq!(m.route, ReviewCatalog);
        draw_review(&ctx, &mut controls, &mut m, Role::Controls);
        controls.move_targets(0., 0.);
        controls.input(&mut m, &[Key::Ok], 1., 1.2);
        assert!(!m.backend.loading);
        draw_review(&ctx, &mut controls, &mut m, Role::Controls);
        controls.input(&mut m, &[], 1., 1.3);
        assert_eq!(m.visible[0].map(|r| r.serial), Some(m.serial));
        m.reset_panel_review();
        controls.input(&mut m, &[Key::Tap(450., 210.)], 1., 1.4);
        hero.input(&mut m, &[Key::Submit], 1., 1.4);
        assert_eq!(m.route, ReviewCatalog);
        assert!(!m.backend.loading);
        draw_review(&ctx, &mut controls, &mut m, Role::Controls);
        controls.input(&mut m, &[], 1., 1.5);
        hero.input(&mut m, &[Key::Submit], 1., 1.6);
        assert!(m.backend.loading);
        wait(&mut m);
        assert!(m.backend.available);
        let root = m.root.clone();
        drop(m);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn changed_manifest_requires_another_review_before_opening_archive() {
        let mut m = session();
        let root = m.root.clone();
        let path = crate::backend::fixture_manifest(&root);
        let archive = root.join("romdb.db.gz");
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let mut version: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut confirm = |m: &mut Model, replacement: &serde_json::Value| {
            m.review_catalog(path.display().to_string(), None);
            wait(m);
            assert!(m.catalog.summary.as_ref().unwrap().is_ok());
            draw_review(&ctx, &mut view, m, Role::Solo);
            fs::write(&path, replacement.to_string()).unwrap();
            view.input(m, &[Key::Ok], 1., 1.);
            assert!(m.backend.loading);
            wait(m);
        };
        confirm(&mut m, &version);
        assert_eq!(m.backend.version, "20261227");
        let slot = m.backend.slot;
        version["version"] = "20270101".into();
        for field in [
            "version",
            "size",
            "uncompressed_size",
            "entries",
            "min_app_version",
        ] {
            fs::write(&path, version.to_string()).unwrap();
            let mut changed = version.clone();
            changed[field] = match field {
                "version" => "20270102".into(),
                "min_app_version" => "1.3.0".into(),
                _ => (version[field].as_u64().unwrap() + 1).into(),
            };
            // First swap in another valid release. For the other cases, the
            // mismatch must win over the missing archive even at the same version.
            if field == "size" {
                fs::rename(&archive, root.join("held.gz")).unwrap();
            }
            confirm(&mut m, &changed);
            assert!(m.backend.catalog_error, "accepted changed {field}");
            assert!(m.backend.status.contains("Review"), "{}", m.backend.status);
            assert_eq!(m.backend.version, "20261227");
            assert_eq!(m.backend.slot, slot);
            assert_eq!(m.backend.games.len(), 3);
        }
        fs::rename(root.join("held.gz"), archive).unwrap();
        fs::write(&path, version.to_string()).unwrap();
        confirm(&mut m, &version);
        assert_eq!(m.backend.version, "20270101");
        assert_eq!(m.backend.slot, slot);
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn check_full_catalog_offline() {
        let mut m = session();
        let root = m.root.clone();
        let external = std::env::var_os("ROMGI_TEST_MANIFEST");
        let address = match &external {
            Some(path) => path.to_str().unwrap().to_owned(),
            None => crate::backend::fixture_manifest(&root)
                .display()
                .to_string(),
        };
        assert!(Path::new(&address).is_file() && manifest(&address));
        let now = Instant::now();
        m.act(Action::Edit);
        m.edit = address.clone();
        m.input(Key::Submit);
        wait(&mut m);
        assert_eq!(m.route, ReviewCatalog);
        let preview = m
            .catalog
            .summary
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        assert!(!m.backend.available);
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        draw_review(&ctx, &mut view, &mut m, Role::Solo);
        view.input(&mut m, &[Key::Ok], 1., 1.);
        wait(&mut m);
        assert!(m.backend.available, "{}", m.backend.status);
        assert_eq!(m.backend.version, preview.version);
        assert_eq!(m.backend.total, preview.entries);
        assert!(!m.backend.games.is_empty());
        if external.is_none() {
            assert_eq!(m.backend.sources.len(), 2);
            fs::remove_file(root.join("romdb.db.gz")).unwrap();
            fs::remove_file(&address).unwrap();
        }
        eprintln!(
            "{} entries, {} systems, {} sources. Import time {:.2?}",
            m.backend.total,
            m.backend.platforms.len(),
            m.backend.sources.len(),
            now.elapsed()
        );
        // The optional capture contains only source metadata, no game covers.
        if std::env::var_os("ROMGI_TEST_CAPTURE").is_some() {
            use crate::{graphics::Surface, model::Role};
            std::env::set_var("EGL_PLATFORM", "surfaceless");
            fs::create_dir_all("captures").unwrap();
            m.act(Action::Go(CatalogSources));
            for (role, size) in [(Role::Controls, [1240, 1080]), (Role::Hero, [1920, 1080])] {
                let mut surface = unsafe { Surface::new(std::ptr::null_mut(), size) }.unwrap();
                for time in [10., 10.4] {
                    let frame = surface.layout(&mut m, role, time, &[]);
                    surface.render(frame);
                }
                surface
                    .pixels()
                    .save(format!("captures/{role:?}-sources.png"))
                    .unwrap();
            }
            m.input(Key::Back);
        }
        for i in 0..m.backend.sources.len() {
            let now = Instant::now();
            let id = m.backend.sources[i].id.clone();
            m.act(Action::Go(CatalogSources));
            m.cursor = i + 1;
            m.input(Key::Ok);
            wait(&mut m);
            assert_eq!(m.backend.filter_id(), id);
            assert_eq!(m.route, Browse);
            assert!(!m.backend.games.is_empty(), "{}", m.backend.status);
            eprintln!(
                "Filter {id} returned {} titles on page one in {:.2?}",
                m.backend.games.len(),
                now.elapsed()
            );
        }
        m.act(Action::Clear);
        wait(&mut m);
        assert!(m.backend.filter_id().is_empty());
        m.input(Key::Search);
        m.edit = m
            .backend
            .games
            .iter()
            .find_map(|game| {
                game.title
                    .split_whitespace()
                    .find(|s| s.chars().all(char::is_alphabetic) && s.len() >= 3)
            })
            .unwrap()
            .to_string();
        m.input(Key::Submit);
        wait(&mut m);
        assert!(!m.backend.games.is_empty(), "{}", m.backend.status);
        drop(m);
        let mut m = Model::new(root.clone());
        wait(&mut m);
        assert_eq!(m.backend.catalogs, vec![address]);
        assert_eq!(m.backend.total, preview.entries);
        assert_eq!(m.backend.version, preview.version);
        assert!(!m.backend.games.is_empty());
        drop(m);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn catalog_import_requires_a_press_begun_after_the_offer_is_visible() {
        let row = Key::Tap(450., 235.);
        let footer = Key::Tap(815., 569.);
        for (variant, fresh) in [
            ("manifest", footer),
            ("manifest", Key::Submit),
            ("direct", row),
            ("direct", Key::Ok),
            ("files", footer),
            ("files", Key::Ok),
        ] {
            let mut m = session();
            m.set_input_origin(Some(20_000_000_000));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let held =
                [footer, row, Key::Ok, Key::Submit].map(|key| key.pressed_at(20_900_000_000));
            if variant == "manifest" {
                resolve_preview(&mut m, &ctx, &mut view, false);
            } else {
                crate::backend::fixture_manifest(&m.root);
                let db = m.root.join("romdb.db.gz");
                if variant == "files" {
                    // A Files offer replaces an already visible direct review.
                    m.review_catalog(db.display().to_string(), None);
                    draw_review(&ctx, &mut view, &mut m, Role::Controls);
                    view.input(&mut m, &[], 1., 0.8);
                    let offered = m.root.join("inbox/000000000000000000000000-Test.db.gz");
                    fs::create_dir_all(offered.parent().unwrap()).unwrap();
                    fs::copy(&db, &offered).unwrap();
                    m.offer_catalog(Ok(offered));
                } else {
                    m.review_catalog(db.display().to_string(), None);
                }
            }
            view.input(&mut m, &[Key::Submit], 1., 1.);
            assert_eq!(m.route, ReviewCatalog);
            draw_review(&ctx, &mut view, &mut m, Role::Controls);
            view.input(&mut m, &[], 1., 1.1);
            draw_review(&ctx, &mut view, &mut m, Role::Controls);
            view.input(&mut m, &held, 1., 1.51);
            wait(&mut m);
            assert!(!m.backend.available, "A held press installed a catalog");
            assert_eq!(m.route, ReviewCatalog);
            // Catalog presses need no additional delay after controls appear.
            view.input(&mut m, &[fresh.pressed_at(21_150_000_000)], 1., 1.6);
            assert_eq!(m.route, Source);
            wait(&mut m);
            assert!(m.backend.available, "{variant}: {}", m.backend.status);
        }
    }

    #[test]
    fn switch_catalog_press_must_follow_its_review() {
        for (url, _, _) in SWITCH_CATALOGS {
            let mut m = session();
            m.set_input_origin(Some(20_000_000_000));
            m.review_catalog(url.into(), None);
            m.input(Key::Down);
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            draw_review(&ctx, &mut view, &mut m, Role::Solo);
            // Keep the worker unavailable so no test can contact a live feed.
            m.backend.loading = true;
            view.input(&mut m, &[], 1., 1.);
            let stale =
                [Key::Ok, Key::Submit, Key::Tap(815., 569.)].map(|k| k.pressed_at(20_900_000_000));
            view.input(&mut m, &stale, 1., 1.1);
            assert!(m.hint.is_empty());
            for fresh in [Key::Ok, Key::Tap(815., 569.)] {
                view.input(&mut m, &[fresh.pressed_at(21_010_000_000)], 1., 1.2);
                assert_eq!(m.hint, "Please wait for the catalog.");
                m.hint.clear();
            }
            view.input(&mut m, &[Key::Back], 1., 1.3);
            assert_eq!(m.route, Source);
        }
    }
}
