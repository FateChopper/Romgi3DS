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
                switch_files: None,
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
    assert_eq!(meta.sources[0].id, "4tu-apps");
    assert!(db.links("sky", "4tu-apps").unwrap().is_empty());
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
        let mut titles = 0;
        let mut downloads = 0;
        for source in &meta.sources {
            titles += source.entries.unwrap();
            let count = source.links.unwrap();
            if name == "HB" {
                assert!(matches!(source.id.as_str(), "4tu-apps" | "4tu-games"));
            } else {
                assert_eq!(count, 0);
            }
            downloads += count;
        }
        assert_eq!(titles, meta.total as u64);
        // Check the whole snapshot without opening a network connection. A
        // bare-name fixture may legitimately have no published packages.
        let (files, bad): (u64, u64) = db
            .conn
            .query_row(
                "SELECT count(url), count(*) FILTER (WHERE torrent_infohash IS NOT NULL OR
                 (url IS NOT NULL AND (
                    source_id NOT IN ('4tu-apps','4tu-games') OR
                    type IS NOT 'download' OR format IS NOT 'zip' OR
                    filename IS NOT (entry || '.zip') OR
                    url IS NOT ('https://switch.cdn.fortheusers.org/zips/' || filename ||
                        CASE WHEN romgi_sha256 IS NULL THEN '?v=' || substr(url,-32) ELSE '' END) OR
                    (romgi_sha256 IS NULL AND substr(url,-32) GLOB '*[^0-9a-f]*')
                 ))) FROM links",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(files, downloads);
        assert_eq!(bad, 0);
        println!(
            "{name} snapshot: {len} bytes, {} titles, {downloads} downloadable links",
            meta.total
        );
    }
}

#[test]
fn switch_homebrew_games_open_offline_with_their_own_downloads() {
    // 4TU's documented schema, with a synthetic ZIP checksum and rounded KiB.
    let input = br#"{"packages":[
        {"name":"2048","title":"2048","category":"game","filesize":892,"version":"1.2.0",
         "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
         "url":"https://example.org/landing","binary":"/switch/2048.nro"},
        {"name":"tool","title":"Tool","category":"tool","md5":"00000000000000000000000000000000"},
        {"name":"2048","title":"Duplicate","category":"tool"},
        {"name":"unsafe/../id","title":"Bad","category":"game","md5":"00000000000000000000000000000000"}
    ]}"#;
    let (dir, path) = fixture(2, input, None).unwrap();
    index(&path).unwrap();
    let (db, meta) = Registry::initial(&dir.0).unwrap();
    let games = db
        .page(&Query {
            switch_files: None,
            platform: "Nintendo Switch".into(),
            provider: "4tu-games".into(),
            region: "World".into(),
            limit: 16,
            offset: 0,
            text: String::new(),
        })
        .unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(
        games[0].art,
        "https://switch.cdn.fortheusers.org/packages/2048/icon.png"
    );
    let links = db.links(&games[0].slug, "4tu-games").unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(
        links[0].url,
        "https://switch.cdn.fortheusers.org/zips/2048.zip"
    );
    assert_eq!(links[0].filename, "2048.zip");
    assert_eq!(links[0].size, 0);
    assert!(links[0].target.is_none());
    assert_eq!(
        links[0].sha256.as_deref(),
        Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
    );
    assert_eq!(db.links("2048", "").unwrap(), links);
    assert!(db.links("2048", "4tu-apps").unwrap().is_empty());
    assert!(db.links("unsafe/../id", "").unwrap().is_empty());
    // The old "4tu" filter included games and apps. It must retire when
    // this same slot is refreshed, so users see both new sources.
    assert!(!meta.sources.iter().any(|source| source.id == "4tu"));
    let games_source = meta.sources.iter().find(|s| s.id == "4tu-games").unwrap();
    assert_eq!(
        (games_source.entries, games_source.links),
        (Some(1), Some(1))
    );
    assert_eq!(
        db.links("tool", "4tu-apps").unwrap()[0].filename,
        "tool.zip"
    );
}

#[test]
fn switch_homebrew_rejects_bad_ids_and_never_downgrades_a_bad_checksum() {
    let md5 = "ab".repeat(16);
    let mut packages = vec![
        serde_json::json!({"name":"bad-sha","sha256":"0".repeat(63), "md5":md5}),
        serde_json::json!({"name":"nonhex","sha256":"G".repeat(64), "md5":md5}),
        serde_json::json!({"name":"bad-md5","md5":"g".repeat(32)}),
        serde_json::json!({"name":"bare","url":"https://example.org/stale.zip"}),
        serde_json::json!({"name":"bare","md5":md5,"category":"game"}),
        serde_json::json!({"name":"ok-1.0_test","title":"First","md5":md5,
            "url":"https://example.org/untrusted.zip","binary":"../../other.nro",
            "iconUrl":"https://example.org/untrusted.png"}),
        serde_json::json!({"name":"ok-1.0_test","title":"Second","category":"game","sha256":"ab".repeat(32)}),
    ];
    for bad in [
        "../bad",
        "ab..cd",
        "/path",
        "a/b",
        "a\\b",
        "id#url",
        "id?q",
        "id%2fother",
        "abc\n",
        ".hidden",
        "https://example.org",
        &"a".repeat(161),
    ] {
        packages.push(serde_json::json!({"name":bad,"md5":md5}));
    }
    let input = serde_json::to_vec(&serde_json::json!({"packages":packages})).unwrap();
    let (dir, path) = fixture(2, &input, None).unwrap();
    index(&path).unwrap();
    let (db, meta) = Registry::initial(&dir.0).unwrap();
    assert_eq!(meta.total, 5);
    assert_eq!(meta.sources.len(), 1);
    assert_eq!(meta.sources[0].links, Some(1));
    for slug in ["bad-sha", "nonhex", "bad-md5", "bare"] {
        assert!(db.links(slug, "").unwrap().is_empty());
    }
    let links = db.links("ok-1.0_test", "").unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(
        links[0].url,
        format!("https://switch.cdn.fortheusers.org/zips/ok-1.0_test.zip?v={md5}")
    );
    assert!(links[0].sha256.is_none());
}

#[test]
fn retail_switch_lists_use_only_recognized_storefront_images() {
    let icon = format!(
        "https://img-eshop.cdn.nintendo.net/i/{}.jpg",
        "ab".repeat(32)
    );
    let input = serde_json::json!({
        "a":{"id":"0100ABC123450000","name":"Lake","iconUrl":icon},
        "b":{"id":"0100ABC123452000","name":"Sun","iconUrl":format!("{icon}?secret=value")},
        "c":{"id":"0100ABC123453000","name":"Valley","iconUrl":icon.replace(".net/",".net.example.org/")}
    }).to_string();
    let (_dir, path) = fixture(0, input.as_bytes(), None).unwrap();
    let (db, _) = Catalog::open(&path, SWITCH_CATALOGS[0].0.into()).unwrap();
    let page = db
        .page(&Query {
            switch_files: None,
            platform: "Nintendo Switch".into(),
            provider: String::new(),
            region: "US".into(),
            text: String::new(),
            offset: 0,
            limit: 16,
        })
        .unwrap();
    assert_eq!(page[0].art, icon);
    assert!(page[1].art.is_empty() && page[2].art.is_empty());
    assert!(db.links(&page[0].slug, "").unwrap().is_empty());
}

#[test]
fn switch_homebrew_counts_only_usable_zip_links() {
    let hash = "ab".repeat(32);
    let input = serde_json::json!({"packages":[
        {"name":"demo.","sha256":hash},
        {"name":"zrif-example","sha256":hash},
        {"name":"safe","sha256":hash}
    ]})
    .to_string();
    let (dir, _path) = fixture(2, input.as_bytes(), None).unwrap();
    let (db, meta) = Registry::initial(&dir.0).unwrap();
    assert_eq!(meta.sources[0].entries, Some(3));
    assert_eq!(meta.sources[0].links, Some(1));
    assert!(db.links("demo.", "").unwrap().is_empty());
    assert!(db.links("zrif-example", "").unwrap().is_empty());
    assert_eq!(db.links("safe", "").unwrap().len(), 1);
}
