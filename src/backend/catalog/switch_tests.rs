use super::*;
use crate::backend::tests::Folder;

fn mixed(path: &Path, fts: bool) {
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "PRAGMA user_version=4;
         CREATE TABLE entries(slug TEXT PRIMARY KEY,title TEXT,platform TEXT,boxart_url TEXT);
         CREATE TABLE regions(id INTEGER PRIMARY KEY,name TEXT);
         CREATE TABLE regions_entries(entry TEXT,region INTEGER);
         CREATE TABLE sources(id TEXT PRIMARY KEY,auth_required INTEGER);
         CREATE TABLE links(entry TEXT,name TEXT,url TEXT,filename TEXT,size INTEGER,
             source_id TEXT,requires_auth INTEGER,torrent_infohash TEXT,type TEXT,format TEXT);
         INSERT INTO entries(slug,title,platform) VALUES
             ('a','Lake Alpha',' nx '),('b','Lake Beta','NSW'),('c','Lake Gamma','Switch'),
             ('d','Lake Delta','Nintendo Switch'),('e','Lake Echo','nintendo-switch'),
             ('f','Lake Fox','NINTENDO_SWITCH'),('g','Lake Golf','nintendoswitch'),
             ('h','Lake Hotel','Switch 2'),('i','Lake India','gb');
         INSERT INTO regions VALUES(1,'EU'),(2,'US');
         INSERT INTO regions_entries VALUES('a',1),('b',1),('c',1),('d',2),('h',1),('i',1);
         INSERT INTO sources VALUES('live',0),('other',0);
         INSERT INTO links(entry,source_id) VALUES
             ('b','live'),('b','live'),('c','other'),('d','live'),('h','live'),('i','live');
         INSERT INTO links(entry,source_id,url,filename) VALUES
             ('a','live','https://example.org/a.zip','a.zip');",
    )
    .unwrap();
    if fts {
        db.execute_batch(
            "CREATE VIRTUAL TABLE entries_fts USING fts4(search_key);
             INSERT INTO entries_fts(docid,search_key) SELECT rowid,lower(title) FROM entries;",
        )
        .unwrap();
    }
}

fn filter(platform: &str) -> Query {
    Query {
        platform: platform.into(),
        text: String::new(),
        region: String::new(),
        provider: String::new(),
        switch_files: None,
        offset: 0,
        limit: 16,
    }
}

#[test]
fn switch_aliases_group_on_open_and_compose_with_search_and_paging() {
    for fts in [false, true] {
        let dir = Folder::new();
        let path = dir.0.join("catalog.db");
        mixed(&path, fts);
        let (db, meta) = Registry::initial(&dir.0).unwrap();
        assert_eq!(meta.platforms, [SWITCH, "Switch 2", "gb"]);
        assert_eq!(db.page(&filter("")).unwrap().len(), 9);
        assert_eq!(db.page(&filter("Switch 2")).unwrap()[0].slug, "h");
        assert_eq!(db.page(&filter("gb")).unwrap()[0].slug, "i");
        assert!(db.page(&filter("switch2")).unwrap().is_empty());
        let all = db.page(&filter(SWITCH)).unwrap();
        assert_eq!(all.len(), 7);
        assert_eq!(all[0].slug, "a");
        assert_eq!(all[0].platform, " nx ");
        assert_eq!(db.page(&filter("  NsW\t")).unwrap(), all);

        let mut q = filter(SWITCH);
        q.text = "a ake".into();
        q.region = "EU".into();
        q.provider = "live".into();
        q.limit = 1;
        // The extra row is the next-page signal. Two links cannot duplicate b.
        let first = db.page(&q).unwrap();
        assert_eq!(first, all[..2]);
        q.offset = 1;
        assert_eq!(db.page(&q).unwrap(), all[1..2]);
        q.offset = 0;
        q.provider = "other".into();
        assert_eq!(db.page(&q).unwrap()[0].slug, "c");
    }
}

#[test]
fn catalog_page_never_shortens_a_slug_into_another_favorite_or_link() {
    let dir = Folder::new();
    let path = dir.0.join("catalog.db");
    mixed(&path, false);
    let conn = Connection::open(&path).unwrap();
    let boundary = "界".repeat(512);
    conn.execute(
        "INSERT INTO entries(slug,title,platform) VALUES
         (?1,'Lake A1','nx'),(?2,'Lake A2','nx'),(?3,'Lake A3','nx')",
        ["a\0other", &format!("{boundary}b"), &boundary],
    )
    .unwrap();
    drop(conn);
    let (db, _) = Registry::initial(&dir.0).unwrap();
    let mut q = filter(SWITCH);
    q.limit = 1;
    let first = db.page(&q).unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].title, "Lake A3");
    assert_eq!(first[0].slug, boundary);
    assert!(db.links(&first[0].slug, "").unwrap().is_empty());
    q.offset = 1;
    let second = db.page(&q).unwrap();
    assert_eq!(second[0], first[1]);
    assert_eq!(second[0].slug, "a");
    assert_eq!(db.links(&second[0].slug, "").unwrap()[0].filename, "a.zip");
}

#[test]
fn switch_refresh_keeps_the_favorite_slot_and_rebuilds_aliases() {
    let dir = Folder::new();
    let input = dir.0.join("input.db");
    let source = input.display().to_string();
    mixed(&dir.0.join("catalog.db"), false);
    mixed(&input, true);
    let (legacy, _) = Registry::initial(&dir.0).unwrap();
    let (tx, _rx) = mpsc::channel();
    let (db, meta) = Registry::import(&dir.0, source.clone(), None, &tx).unwrap();
    let saved = db.page(&filter(SWITCH)).unwrap()[0].slug.clone();
    assert!(belongs_to(&saved, meta.slot));
    assert!(legacy.links(&saved, "").unwrap().is_empty());
    drop(db);

    Connection::open(&input)
        .unwrap()
        .execute("UPDATE entries SET platform='nSw' WHERE slug='a'", [])
        .unwrap();
    Registry::import(&dir.0, source, None, &tx).unwrap();
    fs::remove_file(input).unwrap();
    let (reopened, current) = Registry::initial(&dir.0).unwrap();
    assert_eq!(current.slot, meta.slot);
    assert_eq!(current.platforms, meta.platforms);
    let games = reopened.page(&filter(SWITCH)).unwrap();
    assert_eq!(games[0].platform, "nSw");
    assert_eq!(games[0].slug, saved);
    assert_eq!(reopened.links(&saved, "live").unwrap()[0].filename, "a.zip");
}

#[test]
fn switch_file_filter_limits_whole_search_before_paging() {
    for fts in [true, false] {
        let dir = Folder::new();
        mixed(&dir.0.join("catalog.db"), fts);
        let (db, _) = Registry::initial(&dir.0).unwrap();
        let mut q = filter(SWITCH);
        q.text = "Lake".into();
        q.limit = 1;
        q.switch_files = Some(r#"["c","f","h"]"#.into());
        let first = db.page(&q).unwrap();
        assert_eq!(
            first.iter().map(|g| g.slug.as_str()).collect::<Vec<_>>(),
            ["f", "c"]
        );
        q.offset = 1;
        assert_eq!(db.page(&q).unwrap()[0].slug, "c");
        q.offset = 0;
        q.switch_files = Some("[]".into());
        assert!(db.page(&q).unwrap().is_empty());
    }
}

#[test]
fn catalog_urls_with_embedded_nuls_do_not_become_valid_prefixes() {
    let dir = Folder::new();
    let path = dir.0.join("catalog.db");
    mixed(&path, false);
    let conn = Connection::open(&path).unwrap();
    conn.execute(
        "UPDATE entries SET boxart_url=CASE slug WHEN 'a' THEN ?1 ELSE ?2 END",
        [
            "https://example.org/a.png\0bad",
            "https://example.org/b.png",
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO links(entry,source_id,url,filename) VALUES
         ('a','live',?1,'bad.zip'),('a','live','https://example.org/c.zip',?2)",
        ["https://example.org/b.zip\0bad", "c.zip\0bad"],
    )
    .unwrap();
    drop(conn);
    let (db, _) = Registry::initial(&dir.0).unwrap();
    let games = db.page(&filter(SWITCH)).unwrap();
    let links = db.links("a", "live").unwrap();
    assert_eq!((games[0].art.as_str(), links.len()), ("", 1));
    assert_eq!(games[1].art, "https://example.org/b.png");
    assert_eq!(links[0].filename, "a.zip");
}

#[test]
fn direct_links_ignore_malformed_digests_without_losing_valid_siblings() {
    let dir = Folder::new();
    let path = dir.0.join("catalog.db");
    mixed(&path, false);
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("ALTER TABLE links ADD COLUMN romgi_sha256 TEXT")
        .unwrap();
    let hash = "AB".repeat(32);
    conn.execute(
        "INSERT INTO links(entry,source_id,url,filename,romgi_sha256) VALUES
         ('a','live','https://example.org/b.zip','b.zip',?1),
         ('a','live','https://example.org/c.zip','c.zip',?2),
         ('a','live','https://example.org/d.zip','d.zip',cast(?1 AS blob))",
        [&hash, &format!("{hash}\0junk")],
    )
    .unwrap();
    drop(conn);
    let (db, _) = Registry::initial(&dir.0).unwrap();
    let links = db.links("a", "live").unwrap();
    assert_eq!(links.len(), 2);
    assert!(links
        .iter()
        .any(|l| l.filename == "a.zip" && l.sha256.is_none()));
    assert!(links
        .iter()
        .any(|l| l.filename == "b.zip" && l.sha256 == Some("ab".repeat(32))));
}
