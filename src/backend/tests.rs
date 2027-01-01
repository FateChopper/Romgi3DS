use super::*;
use flate2::{write::GzEncoder, Compression};
use rusqlite::Connection;
use std::time::Instant;

pub(crate) fn test_dir(prefix: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    create_test_dir(&std::env::temp_dir(), prefix, &NEXT)
}

fn create_test_dir(parent: &Path, prefix: &str, next: &AtomicU64) -> PathBuf {
    loop {
        let path = parent.join(format!(
            "romgi-{prefix}-{}-{}",
            std::process::id(),
            next.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("Cannot create fixture directory {}: {e}", path.display()),
        }
    }
}

#[test]
fn fixture_directories_skip_stale_entries_after_pid_reuse() {
    let parent = Folder::new();
    let stale = create_test_dir(&parent.0, "test", &AtomicU64::new(0));
    let marker = stale.join("preferences.json");
    fs::write(&marker, b"preserve").unwrap();

    // A second test process with the same PID restarts its counter at zero.
    let fresh = create_test_dir(&parent.0, "test", &AtomicU64::new(0));
    assert_ne!(fresh, stale);
    assert!(fresh.read_dir().unwrap().next().is_none());
    assert_eq!(fs::read(marker).unwrap(), b"preserve");
}

pub(super) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Self {
        Self(test_dir("test"))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait(app: &mut Backend, ready: impl Fn(&Backend) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        app.poll();
        if ready(app) {
            break;
        }
        assert!(
            Instant::now() < end,
            "Timeout waiting for backend: {}",
            app.status
        );
        thread::sleep(Duration::from_millis(3));
    }
}

// Generated rows in the upstream db/CATALOG.md v4 layout. Only the tables used
// by this reader are populated. No network or upstream artifact is required.
fn fixture(dir: &Path, fts: bool) -> PathBuf {
    let path = dir.join("fixture.db");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("
        PRAGMA user_version=4;
        CREATE TABLE platforms(id TEXT PRIMARY KEY, brand TEXT, name TEXT);
        INSERT INTO platforms VALUES ('gb','Test','Handheld'), ('gba','Test','Advance');
        CREATE TABLE entries(slug TEXT PRIMARY KEY, rom_id TEXT, search_key TEXT,
            title TEXT, platform TEXT, boxart_url TEXT, ra_game_id INTEGER, ra_num_achievements INTEGER);
        CREATE INDEX idx_entries_platform ON entries(platform);
        INSERT INTO entries(slug,title,platform,boxart_url) VALUES ('a','Alpha Lake','gba','https://example.org/a.png'),
                                   ('b','Azure Lake','gb',NULL), ('c','Blue Lake','gba','http://example.org/c.png');
        UPDATE entries SET search_key=lower(title);
        CREATE TABLE regions(id INTEGER PRIMARY KEY, name TEXT);
        INSERT INTO regions VALUES(1,'EU'),(2,'US');
        CREATE TABLE regions_entries(entry TEXT, region INTEGER);
        INSERT INTO regions_entries VALUES('a',1),('a',2),('b',2),('c',1);
        CREATE TABLE sources(id TEXT PRIMARY KEY, name TEXT, homepage TEXT, kind TEXT,
            auth_required INTEGER, priority INTEGER, manifest_json TEXT);
        INSERT INTO sources(id,auth_required) VALUES('live',0),('locked',1);
        CREATE TABLE links(entry TEXT,name TEXT,type TEXT, format TEXT,url TEXT,filename TEXT,host TEXT,
            size INTEGER,size_str TEXT,source_url TEXT,source_id TEXT,requires_auth INTEGER,
            torrent_infohash TEXT,torrent_file_index INTEGER,torrent_file_path TEXT);
        INSERT INTO links(entry,name,url,filename,size,source_id,requires_auth,torrent_infohash,type,format) VALUES
         ('a','Alpha','https://example.org/a.zip','a.zip',32,'live',0,NULL,'Game','zip'),
         ('a','Login','https://example.org/b.zip','b.zip',99,'live',1,NULL,'Game','zip'),
         ('a','Private','https://example.org/c.zip','c.zip',99,'locked',0,NULL,'Game','zip'),
         ('a','Torrent','https://example.org/d.zip','d.zip',99,'live',0,'xx','Game','zip'),
         ('a','Key','https://example.org/key.rap','key.rap',99,'live',0,NULL,'Game','rap'),
         ('a','Unsafe','https://example.org/e.zip','../e.zip',99,'live',0,NULL,'Game','zip');
    ").unwrap();
    if fts {
        conn.execute_batch(
            "CREATE VIRTUAL TABLE entries_fts USING fts4(search_key,tokenize=unicode61);
            INSERT INTO entries_fts(docid, search_key) SELECT rowid,search_key FROM entries;",
        )
        .unwrap();
    }
    path
}

#[test]
fn switch_base_id_must_stand_alone_in_multilingual_filenames() {
    const ID: &str = "0100ABCDEF123000";
    for ext in ["NSP", "nsz", "xCi", "xcz"] {
        for (stem, expected) in [
            (format!("遊び [{ID}]"), Some(ID)),
            (format!("{ID}９"), None),
            (format!("９{ID}"), None),
            (format!("É{ID}"), None),
            (format!("{ID}遊"), None),
        ] {
            let name = format!("{stem}.{ext}");
            assert_eq!(switch_file_id(&name), expected, "{name}");
            let local = queue::valid_filename(&name).unwrap();
            assert_eq!(switch_file_id(&local), expected, "{local}");
        }
    }

    // Cloud matches use the exact remote leaf even when the local queue
    // removes punctuation and joins the title to the ID.
    let name = format!("遊び【{ID}】.xci");
    let link = queue::validated(Link {
        filename: queue::valid_filename(&name).unwrap(),
        name: name.clone(),
        size: 12,
        target: Some(Target::Cloud {
            torrent: 1,
            file: 2,
            remote_name: Some(name),
        }),
        ..Link::default()
    })
    .unwrap();
    assert_eq!(switch_cloud_id(&link), Some(ID));
    assert_eq!(switch_file_id(&link.filename), None);
}

#[test]
fn cancel_ignores_old_request_failure_notices() {
    let folder = Folder::new();
    let mut app = Backend::new(folder.0.clone());
    // Use a controlled notice stream so a late reply from the first request
    // is deterministically delivered after the next cancellation is sent.
    let (tx, rx) = mpsc::channel();
    app.inbox = rx;
    app.cancel(8);
    app.cancel(9);
    tx.send(Notice::CancelFailed(8, 1)).unwrap();
    app.poll();
    assert_eq!(app.cancel_failed, None);
    tx.send(Notice::CancelFailed(9, 2)).unwrap();
    app.poll();
    assert_eq!(app.cancel_failed, Some(9));
    app.cancel(9);
    assert_eq!(app.cancel_failed, None);
    tx.send(Notice::CancelFailed(9, 2)).unwrap();
    app.poll();
    assert_eq!(app.cancel_failed, None);
}

#[test]
fn interrupted_import_cleanup_keeps_installed_active_and_unrelated_files() {
    let folder = Folder::new();
    let dir = folder.0.join("catalogs");
    fs::create_dir(&dir).unwrap();
    let old = format!("incoming-{}-7", u32::MAX);
    let journal = format!("{old}-journal");
    let current = format!("incoming-{}-9", std::process::id());
    let keep = ["7.db", "incoming-demo-1", "incoming-7-8-user", &current];
    for name in keep.into_iter().chain([old.as_str(), &journal]) {
        fs::write(dir.join(name), b"fixture").unwrap();
    }
    let mut app = Backend::new(folder.0.clone());
    wait(&mut app, |app| !app.loading);
    assert!(!dir.join(old).exists() && !dir.join(journal).exists());
    for name in keep {
        assert_eq!(fs::read(dir.join(name)).unwrap(), b"fixture");
    }
}

#[cfg(unix)]
#[test]
fn interrupted_publication_removes_only_proven_uncommitted_candidate() {
    let folder = Folder::new();
    let input = fixture(&folder.0, false);
    let root = folder.0.join("app");
    let mut app = Backend::new(root.clone());
    import(&mut app, &input);
    assert_eq!(app.slot, 0);
    let favorite = app.games[0].slug.clone();
    drop(app);
    let dir = root.join("catalogs");
    let old = u32::MAX;
    let marker = |pid, id| dir.join(format!("pending-{pid}-{id}"));
    let numbered = |id| dir.join(format!("{id}.db"));
    let active = numbered(0);
    let active_bytes = fs::read(&active).unwrap();
    // Crash after rename but before catalogs.json save, and before rename.
    fs::copy(&active, numbered(1)).unwrap();
    fs::hard_link(numbered(1), marker(old, 1)).unwrap();
    let incoming = dir.join(format!("incoming-{old}-2"));
    fs::copy(&active, &incoming).unwrap();
    fs::hard_link(&incoming, marker(old, 2)).unwrap();
    // Crash after the commit: preserve the registered file, drop only marker.
    fs::hard_link(&active, marker(old, 0)).unwrap();
    // A different inode, unmarked numbered file, current-PID work, symlink,
    // malformed name and marker with no sibling are not ownership proof.
    for id in 3..=6 {
        fs::copy(&active, numbered(id)).unwrap();
    }
    fs::copy(&active, marker(old, 3)).unwrap();
    fs::hard_link(numbered(5), marker(std::process::id(), 5)).unwrap();
    std::os::unix::fs::symlink(numbered(6), marker(old, 6)).unwrap();
    fs::write(dir.join(format!("pending-{old}-007")), b"keep").unwrap();
    fs::copy(&active, marker(old, 8)).unwrap();
    #[cfg(target_os = "linux")]
    {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let parent: u32 = status
            .lines()
            .find_map(|s| s.strip_prefix("PPid:"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        fs::copy(&active, numbered(9)).unwrap();
        fs::hard_link(numbered(9), marker(parent, 9)).unwrap();
    }
    let mut reopened = Backend::new(root);
    wait(&mut reopened, |s| !s.busy);
    assert!(reopened.available);
    assert_eq!(reopened.slot, 0);
    assert_eq!(reopened.games[0].slug, favorite);
    assert_eq!(fs::read(active).unwrap(), active_bytes);
    assert!(input.is_file());
    for path in [
        numbered(1),
        marker(old, 1),
        incoming,
        marker(old, 2),
        marker(old, 0),
    ] {
        assert!(!path.exists(), "publication recovery left {path:?}");
    }
    for path in [
        numbered(3),
        numbered(4),
        numbered(5),
        numbered(6),
        marker(old, 3),
        marker(std::process::id(), 5),
        marker(old, 6),
        marker(old, 8),
        dir.join(format!("pending-{old}-007")),
    ] {
        assert!(path.exists(), "recovery removed unproven file {path:?}");
    }
    #[cfg(target_os = "linux")]
    assert!(numbered(9).is_file());
}

#[cfg(unix)]
#[test]
fn unpublished_first_import_and_registry_failure_keep_original_data() {
    let folder = Folder::new();
    let input = fixture(&folder.0, false);
    let root = folder.0.join("app");
    let dir = root.join("catalogs");
    fs::create_dir_all(&dir).unwrap();
    let old = u32::MAX;
    let candidate = dir.join("0.db");
    let marker = dir.join(format!("pending-{old}-0"));
    fs::copy(&input, &candidate).unwrap();
    fs::hard_link(&candidate, &marker).unwrap();
    let index = root.join("catalogs.json");
    fs::write(&index, b"not-json").unwrap();
    let mut app = Backend::new(root.clone());
    wait(&mut app, |s| !s.busy);
    assert!(!app.available && app.catalog_error);
    assert!(candidate.is_file() && marker.is_file());
    drop(app);
    // A genuinely absent registry at first import is different from a corrupt one.
    fs::remove_file(index).unwrap();
    let mut app = Backend::new(root.clone());
    wait(&mut app, |s| !s.busy);
    assert!(!app.available);
    assert!(!candidate.exists() && !marker.exists());
    import(&mut app, &input);
    assert!(app.available);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let old_copy = fs::read(&candidate).unwrap();
    let old_source = app.source.clone();
    let next_index = root.join("catalogs.json.new");
    fs::create_dir(next_index).unwrap();
    // Force the index save to fail after candidate publication.
    let second = folder.0.join("second.db");
    fs::copy(&input, &second).unwrap();
    import(&mut app, &second);
    assert!(app.catalog_error);
    assert_eq!(app.source, old_source);
    assert_eq!(fs::read(&candidate).unwrap(), old_copy);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert!(input.is_file() && second.is_file());
}

#[cfg(unix)]
#[test]
fn oversized_registry_prefix_cannot_authorize_cleanup() {
    let folder = Folder::new();
    let input = fixture(&folder.0, false);
    let root = folder.0.join("app");
    let mut app = Backend::new(root.clone());
    import(&mut app, &input);
    assert!(app.available);
    drop(app);
    let dir = root.join("catalogs");
    let active = dir.join("0.db");
    let candidate = dir.join("1.db");
    let marker = dir.join(format!("pending-{}-1", u32::MAX));
    fs::copy(&active, &candidate).unwrap();
    fs::hard_link(&candidate, &marker).unwrap();
    let index = root.join("catalogs.json");
    let mut bytes = fs::read(&index).unwrap();
    bytes.resize(8 * 1024 * 1024, b' ');
    bytes.push(b'x');
    fs::write(&index, bytes).unwrap();
    let mut app = Backend::new(root);
    wait(&mut app, |s| !s.busy);
    assert!(!app.available && app.catalog_error);
    assert!(active.is_file() && candidate.is_file() && marker.is_file());
}

#[test]
fn import_gzip_and_filter_paged_results_and_links() {
    let folder = Folder::new();
    let path = fixture(&folder.0, true);
    let gzip = folder.0.join("fixture.db.gz");
    let mut out = GzEncoder::new(File::create(&gzip).unwrap(), Compression::fast());
    io::copy(&mut File::open(path).unwrap(), &mut out).unwrap();
    out.finish().unwrap();

    let mut app = Backend::new(folder.0.clone());
    app.refresh(gzip.display().to_string(), None);
    app.search("la".into(), "".into(), "".into(), 0, 2);
    wait(&mut app, |s| !s.busy);
    assert!(app.available, "{}", app.status);
    assert_eq!(app.total, 3);
    assert_eq!(app.games.len(), 2);
    assert!(app.more);
    assert_eq!(app.games[0].region, "EU,US");
    assert_eq!(app.games[0].art, "https://example.org/a.png");
    assert_eq!(app.platforms, ["gb", "gba"]);
    assert_eq!(app.regions, ["EU", "US"]);

    app.search("la".into(), "".into(), "".into(), 2, 2);
    wait(&mut app, |s| !s.busy);
    assert!(!app.more);
    assert_eq!(app.games[0].slug, "c");
    assert_eq!(app.games[0].art, "");

    for text in ["Alpha", "Azure", "Blue", "Az la"] {
        app.search(text.into(), "gb".into(), "US".into(), 0, 12);
    }
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games.len(), 1);
    assert_eq!(app.games[0].title, "Azure Lake");
    app.details("b".into());
    app.details("a".into());
    wait(&mut app, |s| !s.details_busy);
    assert_eq!(app.links.len(), 1);
    assert_eq!(app.links[0].filename, "a.zip");
}

#[test]
fn v4_pack_files_are_public_filtered_and_keep_only_stable_targets() {
    let dir = Folder::new();
    let input = fixture(&dir.0, true);
    let db = Connection::open(&input).unwrap();
    db.execute_batch("
        INSERT INTO sources(id,auth_required) VALUES ('packs',0);
        INSERT INTO links(entry, source_id, requires_auth, type, format, torrent_file_path, size) VALUES
            ('a','packs',0,'Game','gba','Pack/Folder/Demo!.zip',42),
            ('a','packs',1,'Game','gba','Pack/Login.zip',42),
            ('a','locked',0,'Game','gba','Pack/Locked.zip',42),
            ('a','packs',0,'Disc Key','gba','Pack/Key.zip',42),
            ('a','packs',0,'Game','pkg/rap','Pack/Licensed.zip',42),
            ('a','packs',0,'Game','gba','Pack/Keys.dkey',42),
            ('a','packs',0,'Game','gba','Pack/../Escape.zip',42),
            ('a','packs',0,'Game','gba','Pack/Oversize.zip',137438953473),
            ('a','packs',0,'Game','gba','Pack/Unknown.zip',NULL);
        UPDATE links SET url='https://invalid.example/ignored.torrent?token=redacted',
            torrent_infohash='ABCDEF0123456789ABCDEF0123456789ABCDEF01'
            WHERE torrent_file_path IS NOT NULL;
    ").unwrap();
    drop(db);
    let mut b = Backend::new(dir.0.clone());
    import(&mut b, &input);
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links.len(), 2);
    assert!(b.links[0].target.is_none());
    let pack = b.links[1].clone();
    assert_eq!(pack.filename, "Demo.zip");
    assert_eq!(pack.size, 42);
    assert!(pack.url.is_empty());
    assert_eq!(
        pack.target,
        Some(Target::Catalog {
            hash: "abcdef0123456789abcdef0123456789abcdef01".into(),
            path: "Pack/Folder/Demo!.zip".into()
        })
    );
    b.filter_source("packs".into());
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links, [pack]);
    b.filter_source("live".into());
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links.len(), 1);
    assert!(b.links[0].target.is_none());
}

#[test]
fn direct_catalog_without_file_paths_still_opens() {
    let dir = Folder::new();
    let input = fixture(&dir.0, false);
    Connection::open(&input)
        .unwrap()
        .execute_batch("ALTER TABLE links DROP COLUMN torrent_file_path;")
        .unwrap();
    let mut b = Backend::new(dir.0.clone());
    import(&mut b, &input);
    assert!(b.available);
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links.len(), 1);
    assert_eq!(b.links[0].filename, "a.zip");
}

#[test]
fn failed_refresh_preserves_catalog_and_literal_search_is_safe() {
    let folder = Folder::new();
    let source = fixture(&folder.0, false).display().to_string();
    let mut app = Backend::new(folder.0.clone());
    app.refresh(source.clone(), None);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.total, 3);
    app.search(String::new(), String::new(), String::new(), 1, 1);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games[0].slug, "b");
    assert!(app.more);
    let invalid = folder.0.join("invalid.db");
    fs::write(&invalid, b"not a database").unwrap();
    app.refresh(invalid.display().to_string(), None);
    assert!(app.loading && app.games.is_empty() && !app.more);
    wait(&mut app, |s| !s.busy);
    assert!(app.status.contains("v4"));
    assert_eq!(app.source, source);
    assert_eq!(app.games[0].slug, "b");
    assert!(app.more);
    app.search("%' OR 1=1 --".into(), "".into(), "".into(), 0, 10);
    wait(&mut app, |s| !s.busy);
    assert!(app.games.is_empty());
    app.search("phA".into(), "gba".into(), "US".into(), 0, 10);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games[0].slug, "a");
    drop(app);
    let mut reopened = Backend::new(folder.0.clone());
    wait(&mut reopened, |s| !s.busy);
    assert_eq!(reopened.source, source);
    assert_eq!(reopened.games.len(), 3);
}

fn import(app: &mut Backend, path: &Path) {
    let source = path.display().to_string();
    let reviewed = preview(&source).ok();
    app.refresh(source, reviewed);
    wait(app, |s| !s.busy);
}

#[test]
fn upgrade_offline_switch_and_remove_leave_original_files_intact() {
    let dir = Folder::new();
    let input = fixture(&dir.0, true);
    let primary = input.display().to_string();
    let second = dir.0.join("other.db");
    fs::copy(&input, &second).unwrap();
    let other = second.display().to_string();
    Connection::open(&second)
        .unwrap()
        .execute_batch(
            "
        UPDATE entries SET title='Another game' WHERE slug='a';
        DELETE FROM entries WHERE slug<>'a';
        UPDATE links SET filename='alternate.zip' WHERE name='Alpha';",
        )
        .unwrap();
    let root = dir.0.join("app");
    fs::create_dir(&root).unwrap();
    // Existing 0.2 installation. Slot zero must retain its old favorite keys.
    fs::copy(&input, root.join("catalog.db")).unwrap();
    fs::write(root.join("source.txt"), &primary).unwrap();
    let mut app = Backend::new(root.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.catalogs.as_slice(), std::slice::from_ref(&primary));
    assert_eq!(app.slot, 0);
    assert_eq!(app.games[0].slug, "a");
    assert_eq!(app.sources[0].status, "unknown");
    app.filter_source("live".into());
    wait(&mut app, |s| !s.busy);

    import(&mut app, &second);
    assert_eq!(app.total, 1);
    assert_eq!(app.filter_id(), "");
    assert_eq!(app.catalogs, [primary.clone(), other.clone()]);
    let saved = app.games[0].slug.clone();
    let slot = app.slot;
    assert!(!belongs_to("a", slot));
    assert!(belongs_to(&saved, slot));
    app.details("a".to_owned());
    wait(&mut app, |s| !s.details_busy);
    assert!(app.links.is_empty());
    app.details(saved.clone());
    wait(&mut app, |s| !s.details_busy);
    assert_eq!(app.links[0].filename, "alternate.zip");

    // Re-importing the same address keeps the slot and replaces its private copy.
    Connection::open(&second)
        .unwrap()
        .execute("UPDATE entries SET title='Updated'", [])
        .unwrap();
    import(&mut app, &second);
    assert_eq!(app.games[0].title, "Updated");
    assert_eq!(app.games[0].slug, saved);
    assert_eq!(app.catalogs.len(), 2);
    let original = fs::read(&second).unwrap();
    let hidden = second.with_extension("hidden");
    fs::rename(&second, &hidden).unwrap();
    app.switch(primary.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.slot, 0);
    assert_eq!(app.total, 3);
    app.switch(other.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games[0].title, "Updated");
    import(&mut app, &second);
    assert!(app.catalog_error);
    assert_eq!(app.games[0].slug, saved);
    fs::rename(hidden, &second).unwrap();
    drop(app);
    let mut app = Backend::new(root.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.slot, slot);
    app.remove(other.clone());
    wait(&mut app, |s| !s.busy);
    assert!(app.catalog_error);
    assert_eq!(app.catalogs.len(), 2);
    app.switch(primary.clone());
    wait(&mut app, |s| !s.busy);
    app.remove(other.clone());
    wait(&mut app, |s| !s.busy);
    assert!(!app.catalog_error);
    assert_eq!(app.catalogs, [primary]);
    assert_eq!(fs::read(&second).unwrap(), original);
    assert!(input.exists());
    assert_eq!(fs::read_dir(root.join("catalogs")).unwrap().count(), 0);
    app.switch(other);
    wait(&mut app, |s| !s.busy);
    assert!(app.catalog_error);
    assert_eq!(app.slot, 0);
    import(&mut app, &second);
    assert_ne!(
        app.slot, slot,
        "Removed identities must never alias old favorites"
    );
}

pub(crate) fn fixture_manifest(dir: &Path) -> PathBuf {
    let input = fixture(dir, true);
    let archive = dir.join("romdb.db.gz");
    let mut gzip = GzEncoder::new(File::create(&archive).unwrap(), Compression::fast());
    io::copy(&mut File::open(&input).unwrap(), &mut gzip).unwrap();
    gzip.finish().unwrap();
    let bytes = archive.metadata().unwrap().len();
    let uncompressed = input.metadata().unwrap().len();
    let manifest = dir.join("version.json");
    let version = serde_json::json!({
        "version":"20261227", "schema_version":4, "min_app_version":"1.2.0",
        "entries":3,"size":bytes,"uncompressed_size":uncompressed
    });
    fs::write(&manifest, version.to_string()).unwrap();
    manifest
}

#[test]
fn explicit_manifest_checks_size_schema_count_and_persists_version() {
    let dir = Folder::new();
    let manifest = fixture_manifest(&dir.0);
    let version: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let bytes = version["size"].as_u64().unwrap();
    let uncompressed = version["uncompressed_size"].as_u64().unwrap();
    let store = dir.0.join("store");
    let mut app = Backend::new(store.clone());
    import(&mut app, &manifest);
    assert_eq!(app.version, "20261227", "{}", app.status);
    assert_eq!(app.total, 3);
    for (field, value) in [
        ("schema_version", serde_json::json!(5)),
        ("min_app_version", serde_json::json!("2.0.0")),
        ("entries", serde_json::json!(1)),
        ("size", serde_json::json!(bytes + 1)),
        ("uncompressed_size", serde_json::json!(uncompressed - 1)),
    ] {
        let mut bad = version.clone();
        bad[field] = value;
        bad["version"] = "20270101".into();
        fs::write(&manifest, bad.to_string()).unwrap();
        import(&mut app, &manifest);
        assert!(app.catalog_error, "unexpectedly accepted {field}");
        assert_eq!(app.version, "20261227");
        assert_eq!(app.total, 3);
        assert_eq!(app.catalogs.len(), 1);
    }
    drop(app);
    fs::remove_file(manifest).unwrap();
    fs::remove_file(dir.0.join("romdb.db.gz")).unwrap();
    let mut reopened = Backend::new(store);
    wait(&mut reopened, |s| !s.busy);
    assert_eq!(reopened.version, "20261227");
    assert_eq!(reopened.games[0].slug, "a");
}

#[test]
fn source_priority_recorded_health_and_infix_search_compose_with_filters() {
    let dir = Folder::new();
    let path = fixture(&dir.0, true);
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "
        UPDATE sources SET name='Archive',kind='web',priority=100 WHERE id='locked';
        UPDATE sources SET name='Public',kind='direct',priority=80 WHERE id='live';
        CREATE TABLE source_health(source_id TEXT PRIMARY KEY,status TEXT,last_checked INTEGER,
            reason TEXT,entry_count INTEGER,link_count INTEGER);
        INSERT INTO source_health VALUES('live','ok',1234,NULL,2,6);
        INSERT INTO links(entry,source_id) VALUES('b','live');
        INSERT INTO links(entry,source_id) VALUES('c','locked');
    ",
        )
        .unwrap();
    let mut app = Backend::new(dir.0.clone());
    import(&mut app, &path);
    assert_eq!(app.sources.len(), 2);
    let first = &app.sources[0];
    assert_eq!(first.name, "Archive");
    assert_eq!(first.status, "unknown");
    assert!(first.requires_auth);
    assert_eq!(app.sources[1].entries, Some(2));
    assert_eq!(app.sources[1].links, Some(6));
    assert_eq!(app.sources[1].status, "ok");

    app.filter_source("live".into());
    wait(&mut app, |s| !s.busy);
    assert_eq!(
        app.games.len(),
        2,
        "multiple matching links do not duplicate games"
    );
    app.search("aKe phA".into(), "gba".into(), "US".into(), 0, 16);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games[0].slug, "a");
    app.filter_source("locked".into());
    app.search("ake".into(), "gba".into(), "EU".into(), 0, 16);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games.len(), 2);
    app.filter_source("x' OR 1=1 --".into());
    wait(&mut app, |s| !s.busy);
    assert!(app.games.is_empty());
    app.filter_source("".into());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.games.len(), 2);
}

#[test]
fn rejects_views_and_retains_previous_catalog() {
    let dir = Folder::new();
    let original = fixture(&dir.0, true);
    let mut app = Backend::new(dir.0.clone());
    import(&mut app, &original);
    let changed = dir.0.join("changed.db");
    fs::copy(original, &changed).unwrap();
    Connection::open(&changed)
        .unwrap()
        .execute_batch(
            "
        ALTER TABLE entries RENAME TO originals;
        CREATE VIEW entries AS SELECT * FROM originals;
    ",
        )
        .unwrap();
    import(&mut app, &changed);
    assert!(app.catalog_error);
    assert_eq!(app.catalogs.len(), 1);
    assert_eq!(app.games.len(), 3);
}

#[test]
fn preview_reads_only_small_manifests_and_never_opens_archive() {
    let dir = Folder::new();
    let path = dir.0.join("version.json");
    let source = path.to_str().unwrap();
    // There is deliberately no sibling database on disk.
    fs::write(&path, br#"{"version":"20261227","schema_version":4,"entries":3,"size":128,"uncompressed_size":512}"#).unwrap();
    let info = preview(source).unwrap();
    assert_eq!(info.version, "20261227");
    assert_eq!(
        (info.entries, info.size, info.uncompressed_size),
        (3, 128, 512)
    );
    fs::write(&path, vec![b' '; 65537]).unwrap();
    assert!(preview(source).is_err());
    assert!(preview("http://example.org/version.json").is_err());
    assert!(preview("https://example.org/catalog.db").is_err());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn missing_active_copy_falls_back_to_another_local_catalog() {
    let dir = Folder::new();
    let original = fixture(&dir.0, true);
    let backup = dir.0.join("backup.db");
    fs::copy(&original, &backup).unwrap();
    let root = dir.0.join("app");
    let mut app = Backend::new(root.clone());
    import(&mut app, &original);
    import(&mut app, &backup);
    assert_eq!(app.slot, 1);
    drop(app);
    fs::remove_file(root.join("catalogs/1.db")).unwrap();
    fs::remove_file(&original).unwrap();
    let mut app = Backend::new(root);
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.slot, 0);
    assert_eq!(app.source, original.display().to_string());
    assert_eq!(app.total, 3);
    app.switch(backup.display().to_string());
    wait(&mut app, |s| !s.busy);
    assert!(app.catalog_error);
    assert_eq!(app.slot, 0);
    import(&mut app, &backup);
    assert_eq!(app.slot, 1);
    assert_eq!(app.catalogs.len(), 2);
}

#[test]
fn active_source_applies_to_details_and_clears_previous_results() {
    let dir = Folder::new();
    let input = fixture(&dir.0, true);
    let mut b = Backend::new(dir.0.clone());
    import(&mut b, &input);
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links.len(), 1);
    b.filter_source("locked".into());
    assert!(b.links.is_empty());
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert!(b.links.is_empty());
    b.filter_source("live".into());
    b.details("a".into());
    wait(&mut b, |s| !s.details_busy);
    assert_eq!(b.links.len(), 1);
}

#[test]
fn legacy_default_now_offers_manifest_checks_without_network() {
    let dir = Folder::new();
    let input = fixture(&dir.0, true);
    fs::copy(input, dir.0.join("catalog.db")).unwrap();
    fs::write(
        dir.0.join("source.txt"),
        "https://raw.githubusercontent.com/caprado/romgi/main/db/romdb.db.gz",
    )
    .unwrap();
    let mut app = Backend::new(dir.0.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.source, crate::model::DEFAULT_CATALOG);
    assert_eq!(app.games[0].slug, "a");
}

#[test]
fn held_pause_cannot_retry_rejected_fetch_after_redraw() {
    use crate::{
        model::{Action as UiAction, Key, Model, Role},
        view::View,
    };
    let root = Folder::new();
    let mut m = Model::new(root.0.clone());
    m.set_input_origin(Some(0));
    // Capture UI commands without sending any synthetic job to a worker.
    let (tx, actions) = mpsc::channel();
    let _ = m.backend.queue.send(Action::Stop);
    m.backend.queue = tx;
    m.backend.account.connected = true;
    m.backend.jobs = vec![Job {
        id: 8,
        game: Game::default(),
        link: Link {
            allow_uncached: true,
            target: Some(Target::Catalog {
                hash: "a".repeat(40),
                path: "pack/data.zip".into(),
            }),
            filename: "data.zip".into(),
            size: 6,
            ..Link::default()
        },
        done: 3,
        total: 6,
        state: State::Downloading,
        error: String::new(),
        filing: None,
        path: root.0.join("data.zip"),
    }];
    m.act(UiAction::Job(8));
    let ctx = egui::Context::default();
    let mut v = View::new(&ctx);
    let mut frame = |m: &mut Model, t, keys: &[Key]| {
        v.input(m, keys, 1., t);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            v.draw(ctx, m, Role::Solo, rect, t);
        });
    };
    frame(&mut m, 1., &[]);
    assert_eq!(m.rows()[0].action, UiAction::Pause);
    m.backend.jobs[0].state = State::Failed;
    m.backend.jobs[0].error = "Unexpected reply from TorBox.".into();
    frame(&mut m, 1.2, &[]);
    frame(&mut m, 1.3, &[]);
    assert_eq!(m.rows()[0].action, UiAction::Resume);
    let tap = Key::Tap(450., 235.);
    for key in [tap, Key::Tap(815., 569.), Key::Ok, Key::Submit] {
        frame(&mut m, 1.4, &[key.pressed_at(1_100_000_000)]);
        assert!(
            matches!(actions.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "{key:?}"
        );
    }
    frame(&mut m, 1.5, &[tap.pressed_at(1_450_000_000)]);
    assert!(matches!(actions.try_recv(), Ok(Action::Resume(8))));

    // The reverse transition must not pause a newly resumed transfer.
    m.backend.jobs[0].state = State::Downloading;
    m.backend.jobs[0].error.clear();
    frame(&mut m, 1.6, &[]);
    frame(&mut m, 1.7, &[]);
    frame(&mut m, 1.8, &[Key::TimedOk(1_550_000_000)]);
    assert!(matches!(actions.try_recv(), Err(mpsc::TryRecvError::Empty)));
    frame(&mut m, 1.9, &[Key::TimedOk(1_850_000_000)]);
    assert!(matches!(actions.try_recv(), Ok(Action::Pause(8))));
    assert_eq!(m.backend.jobs[0].done, 3);
    assert!(m.backend.jobs[0].link.allow_uncached);
}
