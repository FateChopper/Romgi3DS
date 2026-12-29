use super::*;
use flate2::{write::GzEncoder, Compression};
use rusqlite::Connection;
use std::time::Instant;

pub(super) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "romgi-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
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
fn import_gzip_and_filter_paged_results_and_links() {
    let folder = Folder::new();
    let path = fixture(&folder.0, true);
    let gzip = folder.0.join("fixture.db.gz");
    let mut out = GzEncoder::new(File::create(&gzip).unwrap(), Compression::fast());
    io::copy(&mut File::open(path).unwrap(), &mut out).unwrap();
    out.finish().unwrap();

    let mut app = Backend::new(folder.0.clone());
    app.refresh(gzip.display().to_string());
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
fn failed_refresh_preserves_catalog_and_literal_search_is_safe() {
    let folder = Folder::new();
    let source = fixture(&folder.0, false).display().to_string();
    let mut app = Backend::new(folder.0.clone());
    app.refresh(source.clone());
    wait(&mut app, |s| !s.busy);
    assert_eq!(app.total, 3);
    let invalid = folder.0.join("invalid.db");
    fs::write(&invalid, b"not a database").unwrap();
    app.refresh(invalid.display().to_string());
    wait(&mut app, |s| !s.busy);
    assert!(app.status.contains("v4"));
    assert_eq!(app.source, source);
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
