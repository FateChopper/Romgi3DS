use super::*;
use flate2::read::GzDecoder;
use rusqlite::{config::DbConfig, limits::Limit, named_params, Connection, OpenFlags};
use std::io::{BufReader, Read};
use std::time::Instant;

const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const INVALID: &str = "This isn't a readable Romgi v4 catalog.";
const LINKS: &str = "
    SELECT substr(coalesce(l.name,''),1,256), substr(l.url,1,8193),
           substr(coalesce(l.filename,''),1,512), max(cast(coalesce(l.size,0) as integer),0)
    FROM links l LEFT JOIN sources s ON l.source_id=s.id
    WHERE l.entry=?1 AND l.url LIKE 'https://%'
      AND coalesce(l.requires_auth,0)=0 AND coalesce(s.auth_required,0)=0
      AND coalesce(l.torrent_infohash,'')=''
      AND lower(coalesce(l.type,'game')) IN ('game','rom','download','')
      AND lower(coalesce(l.format,'')) NOT IN ('rap','zrif','rif','torrent','key')
    LIMIT 128";

pub(super) fn run(
    root: PathBuf,
    requests: Receiver<Request>,
    tx: Sender<Notice>,
    current: Arc<AtomicU64>,
) {
    let path = root.join("catalog.db");
    let source_file = root.join("source.txt");
    let mut db = None;
    let initial = if !path.exists() {
        Err("Import a catalog to start browsing.".into())
    } else {
        let source = fs::read_to_string(&source_file).unwrap_or_default();
        Catalog::open(&path, source)
            .map(|(conn, meta)| {
                db = Some(conn);
                meta
            })
            .map_err(|_| INVALID.to_owned())
    };
    let _ = tx.send(Notice::Catalog(initial));
    for command in requests {
        let event = match command {
            Request::Import(source) => {
                let tmp = root.join("catalog.incoming");
                let result = install(&tmp, &path, &source, &tx).map(|(conn, meta)| {
                    db = Some(conn);
                    let _ = save(&source_file, source.as_bytes());
                    meta
                });
                if result.is_err() {
                    let _ = fs::remove_file(tmp);
                }
                Notice::Catalog(result)
            }
            Request::Search(id, query) => {
                if current.load(Ordering::Relaxed) != id {
                    continue;
                }
                let Some(db) = &db else {
                    continue;
                };
                db.deadline(8, Some((current.clone(), id)));
                let result = db
                    .page(&query)
                    .map_err(|_| "Search failed. Try a shorter query.".into());
                Notice::Results(id, result)
            }
            Request::Details(id, slug) => {
                let Some(db) = &db else {
                    continue;
                };
                db.deadline(8, None);
                Notice::Details(
                    id,
                    db.links(&slug)
                        .map_err(|_| "Couldn't read download links.".into()),
                )
            }
        };
        if tx.send(event).is_err() {
            break;
        }
    }
}

fn install(
    tmp: &Path,
    path: &Path,
    source: &str,
    tx: &Sender<Notice>,
) -> Result<(Catalog, Metadata), String> {
    let reader: Box<dyn Read> = if let Some(url) = https(source) {
        let response = http()
            .get(url.as_str())
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| "Couldn't fetch catalog. Check the URL and connection.")?;
        if response.status().as_u16() != 200 {
            return Err("The catalog response was incomplete.".into());
        }
        Box::new(response.into_body().into_reader())
    } else if Path::new(source).is_file() && Path::new(source) != tmp {
        Box::new(File::open(source).map_err(|_| "Couldn't open that file.")?)
    } else {
        return Err("Enter an HTTPS address or readable catalog file path.".into());
    };

    let mut reader = BufReader::new(reader.take(MAX_BYTES + 1));
    let mut magic = [0; 2];
    reader.read_exact(&mut magic).map_err(|_| INVALID)?;
    let source_bytes = io::Cursor::new(magic).chain(reader);
    let mut unpacked: Box<dyn Read> = if magic == [0x1f, 0x8b] {
        Box::new(GzDecoder::new(source_bytes))
    } else {
        Box::new(source_bytes)
    };
    fs::create_dir_all(tmp.parent().ok_or("Invalid folder.")?)
        .map_err(|_| "Can't create the catalog folder.")?;
    let mut file = File::create(tmp).map_err(|_| "Can't write the catalog folder.")?;
    let mut size = 0;
    let mut last = Instant::now();
    loop {
        let n = io::copy(&mut unpacked.by_ref().take(1024 * 1024), &mut file)
            .map_err(|_| "Catalog import failed. Check free space and the source.")?;
        if n == 0 {
            break;
        }
        size += n;
        if size > MAX_BYTES {
            return Err("Catalog is larger than 1 GiB.".into());
        }
        if last.elapsed() > Duration::from_millis(150) {
            tx.send(Notice::Status(format!(
                "Importing {} MiB…",
                size / (1024 * 1024)
            )))
            .map_err(|_| "Import interrupted.")?;
            last = Instant::now();
        }
    }
    file.sync_all().map_err(|_| "Can't save catalog.")?;
    drop(file);
    let _ = tx.send(Notice::Status("Checking catalog…".into()));

    // Check an immutable candidate before atomically replacing the current database.
    // The old read-only connection remains available if any step fails.
    let (candidate, _) = Catalog::open(tmp, String::new()).map_err(|_| INVALID)?;
    candidate.deadline(90, None);
    let check = candidate
        .conn
        .query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0));
    if check.as_deref() != Ok("ok") {
        return Err(INVALID.into());
    }
    drop(candidate);
    // Write only to our private staging file. The published database and any
    // user-selected local file remain untouched. Reopen read-only for browsing.
    let _ = tx.send(Notice::Status("Indexing games…".into()));
    index(tmp).map_err(|_| "Can't index catalog. Check free space and the source.")?;
    let (indexed, metadata) = Catalog::open(tmp, source.to_string()).map_err(|_| INVALID)?;
    fs::rename(tmp, path).map_err(|_| "Can't install catalog.")?;
    Ok((indexed, metadata))
}

fn connect(path: &Path, mode: OpenFlags) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, 8 * 1024 * 1024)?;
    conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    conn.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cell_size_check=ON;",
    )?;
    Ok(conn)
}

fn index(path: &Path) -> rusqlite::Result<()> {
    let conn = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let deadline = Instant::now() + Duration::from_secs(90);
    conn.progress_handler(10_000, Some(move || Instant::now() > deadline));
    conn.execute_batch("PRAGMA journal_mode=DELETE;
        BEGIN IMMEDIATE;
        CREATE INDEX IF NOT EXISTS romgi_title_order ON entries(title COLLATE NOCASE,slug);
        CREATE INDEX IF NOT EXISTS romgi_platform_order ON entries(platform,title COLLATE NOCASE,slug);
        CREATE INDEX IF NOT EXISTS romgi_region_by_entry ON regions_entries(entry,region);
        CREATE INDEX IF NOT EXISTS romgi_file_by_entry ON links(entry);
        COMMIT;")
}

struct Catalog {
    conn: Connection,
    fts: bool,
    region_index: bool,
}

impl Catalog {
    fn open(path: &Path, source: String) -> rusqlite::Result<(Self, Metadata)> {
        let conn = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        let mut db = Self {
            conn,
            fts: false,
            region_index: false,
        };
        db.deadline(10, None);
        let conn = &db.conn;
        // Only accept concrete catalog tables. Never execute user-supplied views.
        let tables: usize = conn.query_row(
            "SELECT count(*) FROM pragma_table_list WHERE schema='main' AND type='table'
              AND name IN ('entries','regions','regions_entries','sources','links')",
            [],
            |r| r.get(0),
        )?;
        if tables != 5 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        conn.prepare("SELECT slug,title,platform,boxart_url FROM entries")?;
        conn.prepare("SELECT entry,region FROM regions_entries JOIN regions r ON r.id=region")?;
        conn.prepare(LINKS)?;
        db.fts = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='entries_fts' AND sql LIKE '%USING fts4%')",
            [], |r| r.get(0))?;
        db.region_index = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='romgi_region_by_entry')",
            [], |r| r.get(0))?;
        let list = |sql: &str| -> rusqlite::Result<Vec<String>> {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect()
        };
        let meta = Metadata {
            total: conn.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?,
            platforms: list("SELECT substr(platform,1,64) FROM (SELECT DISTINCT platform FROM entries WHERE platform<>'' ORDER BY platform LIMIT 512)")?,
            regions: list("SELECT DISTINCT substr(name,1,64) FROM regions WHERE name<>'' ORDER BY 1 LIMIT 512")?,
            source,
        };
        Ok((db, meta))
    }

    fn deadline(&self, seconds: u64, selection: Option<(Arc<AtomicU64>, u64)>) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        self.conn.progress_handler(
            10_000,
            Some(move || {
                Instant::now() > deadline
                    || selection
                        .as_ref()
                        .is_some_and(|(current, id)| current.load(Ordering::Relaxed) != *id)
            }),
        );
    }

    fn page(&self, q: &Query) -> rusqlite::Result<Vec<Game>> {
        // Never insert raw user text into SQL or FTS syntax. FTS4 prefix matching
        // gives type-ahead on full catalogs. Small catalogs need no FTS index.
        let tokens = q
            .text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .take(16)
            .map(|t| format!("{}*", t.to_lowercase()))
            .collect::<Vec<_>>()
            .join(" ");
        let (search, term) = if self.fts && !tokens.is_empty() {
            (
                "e.rowid IN (SELECT docid FROM entries_fts WHERE entries_fts MATCH :query)",
                tokens,
            )
        } else {
            (
                "(:query='' OR instr(lower(e.title),lower(:query))>0)",
                q.text.clone(),
            )
        };
        // An OR around each optional filter prevents SQLite from using the
        // platform/order index. Only select between fixed clauses here.
        let platform = if q.platform.is_empty() {
            ":platform=''"
        } else {
            "e.platform=:platform"
        };
        let region = if q.region.is_empty() {
            ":region=''"
        } else if self.region_index {
            "EXISTS (SELECT 1 FROM regions_entries re JOIN regions r ON r.id=re.region
                WHERE re.entry=e.slug AND r.name=:region)"
        } else {
            "e.slug IN (SELECT re.entry FROM regions_entries re JOIN regions r
                ON r.id=re.region WHERE r.name=:region)"
        };
        let sql = format!(
            "
            SELECT substr(e.slug,1,512), substr(e.title,1,256), substr(e.platform,1,64),
                   substr(coalesce(e.boxart_url,''),1,8193)
            FROM entries e
            WHERE {search} AND {platform} AND {region}
            ORDER BY e.title COLLATE NOCASE,e.slug
            LIMIT :limit OFFSET :offset"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let hits = stmt.query_map(
            named_params! {
                ":query": term, ":platform": q.platform, ":region": q.region,
                ":limit": q.limit + 1, ":offset": q.offset,
            },
            |r| {
                let art: String = r.get(3)?;
                Ok(Game {
                    slug: r.get(0)?,
                    title: r.get(1)?,
                    platform: r.get(2)?,
                    region: String::new(),
                    art: https(&art).map(String::from).unwrap_or_default(),
                })
            },
        )?;
        let mut games = hits.collect::<rusqlite::Result<Vec<_>>>()?;
        if games.is_empty() {
            return Ok(games);
        }

        // Resolve just this page's region badges in one pass, even on catalogs
        // without an index on regions_entries.entry.
        let placeholders = vec!["?"; games.len()].join(",");
        let mut stmt = self.conn.prepare(&format!(
            "
            SELECT re.entry, substr(group_concat(DISTINCT r.name),1,128)
            FROM regions_entries re JOIN regions r ON re.region=r.id
            WHERE re.entry IN ({placeholders}) GROUP BY re.entry"
        ))?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(games.iter().map(|g| &g.slug)),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )?;
        let mut regions = rows.collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
        for game in &mut games {
            game.region = regions.remove(&game.slug).unwrap_or_default();
        }
        Ok(games)
    }

    fn links(&self, slug: &str) -> rusqlite::Result<Vec<Link>> {
        let mut stmt = self.conn.prepare(LINKS)?;
        let rows = stmt.query_map([slug], |r| {
            Ok(Link {
                name: r.get(0)?,
                url: r.get(1)?,
                filename: r.get(2)?,
                size: r.get(3)?,
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            if let Some(link) = queue::direct(row?) {
                links.push(link);
            }
        }
        Ok(links)
    }
}
