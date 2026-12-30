use super::*;
use crate::backend::tests::Folder;

fn fixture(i: usize, data: &[u8], length: Option<u64>) -> Result<(Folder, PathBuf), String> {
    let dir = Folder::new();
    let path = dir.0.join("catalog.db");
    let (tx, _rx) = mpsc::channel();
    convert(
        i,
        Box::new(io::Cursor::new(data.to_vec())),
        length,
        &path,
        &tx,
    )?;
    Ok((dir, path))
}

#[test]
fn switch_regions_import_only_original_base_titles_and_never_file_urls() {
    let input = br#"{
        "a":{"id":"0100abc123450000","name":" River Test ","isDemo":false,"url":"https://example.org/a","iconUrl":"https://example.org/art"},
        "b":{"id":"0100ABC123450000","name":"Duplicate"},
        "c":{"id":"0100ABC123450800","name":"Update"},
        "d":{"id":"0100ABC123451001","name":"DLC"},
        "e":{"id":"0400ABC123450000","name":"Newer hardware"},
        "f":{"id":"0100ABC123452000","name":"Trial","isDemo":true},
        "g":{"id":"0100!BC123452000","name":"Invalid"},
        "h":null,"i":{"id":null,"name":"Unassigned"}
    }"#;
    for (i, region) in ["US", "UK"].into_iter().enumerate() {
        let (_dir, path) = fixture(i, input, Some(input.len() as u64)).unwrap();
        index(&path).unwrap();
        let (db, meta) = Catalog::open(&path, SWITCH_CATALOGS[i].0.into()).unwrap();
        assert_eq!(meta.total, 1);
        assert_eq!(meta.platforms, ["Nintendo Switch"]);
        assert_eq!(meta.regions, [region]);
        let source = &meta.sources[0];
        assert_eq!((source.entries, source.links), (Some(1), Some(0)));
        let hits = db
            .page(&Query {
                offset: 0,
                limit: 10,
                text: "riv".into(),
                platform: "Nintendo Switch".into(),
                provider: source.id.clone(),
                region: region.into(),
            })
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "River Test");
        assert_eq!(hits[0].slug, "0100ABC123450000");
        assert!(hits[0].art.is_empty());
        assert!(db.links(&hits[0].slug, "").unwrap().is_empty());
    }
}

#[test]
fn switch_regions_skip_new_hardware_editions_before_reserving_the_title_id() {
    let input = r#"{
        "a":{"id":"0100ABC123450000","name":"Lake 2 – Nintendo Switch™ 2 Edition"},
        "b":{"id":"0100ABC123450000","name":"Lake 2"},
        "c":{"id":"0100ABC123452000","name":"Lake – Nintendo Switch 2 Edition"},
        "d":{"id":"0100ABC123454000","name":"Lake – NINTENDO SWITCH® 2 EDITION"}
    }"#;
    for feed in [0, 1] {
        let (_dir, path) = fixture(feed, input.as_bytes(), None).unwrap();
        let (db, meta) = Catalog::open(&path, SWITCH_CATALOGS[feed].0.into()).unwrap();
        assert_eq!(meta.total, 1);
        let title: String = db
            .conn
            .query_row(
                "SELECT title FROM entries WHERE slug='0100ABC123450000' AND boxart_url IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(title, "Lake 2");
        assert!(db.links("0100ABC123450000", "").unwrap().is_empty());
    }
}

#[test]
fn switch_homebrew_reopens_offline_with_no_download_targets() {
    let input = br#"{"packages":[{"name":"sky","title":"Sky Homebrew","binary":"other","url":"https://example.org/sky.zip"},
        {"name":"demo","title":null},{"name":"sky","title":"Same app"},{"name":""}]}"#;
    let (dir, path) = fixture(2, input, None).unwrap();
    index(&path).unwrap();
    let (db, meta) = Registry::initial(&dir.0).unwrap();
    assert_eq!(meta.regions, ["World"]);
    assert_eq!(meta.total, 2);
    assert_eq!(meta.sources[0].id, "4tu");
    assert!(db.links("sky", "4tu").unwrap().is_empty());
    assert_eq!(
        db.conn
            .query_row("SELECT title FROM entries WHERE slug='demo'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
        "demo"
    );
}

#[test]
fn switch_rejects_empty_truncated_oversized_and_trailing_data() {
    assert!(fixture(0, b"{}", None).is_err());
    assert!(fixture(0, b"{", None).is_err());
    assert!(fixture(1, b"", Some(128 * MIB + 1)).is_err());
    assert!(fixture(2, b"", Some(16 * MIB + 1)).is_err());
    let data = br#"{"packages":[{"name":"one"}]}"#;
    for bytes in [data.len() - 1, data.len() + 1] {
        assert!(fixture(2, data, Some(bytes as u64)).is_err());
    }
    assert!(fixture(2, br#"{"packages":[{"name":"one"}]}{}"#, None).is_err());
}

// Optional replay against locally obtained provider snapshots. No network
// requests, no binary downloads and no title strings in the test log.
#[test]
#[ignore = "set ROMGI_FEED_FIXTURES to a folder containing US.json, GB.json and HB.json"]
fn switch_snapshot_replay() {
    let root = PathBuf::from(std::env::var_os("ROMGI_FEED_FIXTURES").unwrap());
    for (i, name) in ["US", "GB", "HB"].into_iter().enumerate() {
        let dir = Folder::new();
        let path = dir.0.join("catalog.db");
        let (tx, _rx) = mpsc::channel();
        let file = File::open(root.join(format!("{name}.json"))).unwrap();
        let len = file.metadata().unwrap().len();
        convert(i, Box::new(file), Some(len), &path, &tx).unwrap();
        index(&path).unwrap();
        let (db, meta) = Registry::initial(&dir.0).unwrap();
        assert!(meta.total > 100);
        assert_eq!(meta.sources[0].entries, Some(meta.total as u64));
        let bad: usize = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM links WHERE url IS NOT NULL OR torrent_infohash IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bad, 0);
        println!(
            "{name} snapshot: {len} bytes, {} titles, {bad} downloadable links",
            meta.total
        );
    }
}
