use super::*;
mod import;
pub use import::{preview, Manifest};
mod registry;
use registry::Registry;
use rusqlite::{config::DbConfig, limits::Limit, Connection, OpenFlags};
use std::io::{BufReader, Read};
use std::time::Instant;

const SWITCH: &str = "Nintendo Switch";

fn is_switch(id: &str) -> bool {
    let id = id.trim();
    [
        "switch",
        "nsw",
        "nx",
        "nintendo-switch",
        "nintendo_switch",
        "nintendoswitch",
        SWITCH,
    ]
    .iter()
    .any(|alias| id.eq_ignore_ascii_case(alias))
}

const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const INVALID: &str = "This isn't a readable Romgi v4 catalog.";
// Only catalogs that ship the optional digest column opt into this extension.
// The SQL fragment is fixed locally, never read from a database.
fn direct_links_sql(conn: &Connection) -> String {
    let (digest, check) = if conn.prepare("SELECT romgi_sha256 FROM links").is_ok() {
        // SQLite text substr() stops at NUL. Keep the whole digest and skip
        // malformed rows without hiding valid links for the same entry.
        (
            "l.romgi_sha256",
            "AND (l.romgi_sha256 IS NULL OR
                 (typeof(l.romgi_sha256)='text' AND length(l.romgi_sha256)=64
                  AND instr(l.romgi_sha256,char(0))=0
                  AND l.romgi_sha256 NOT GLOB '*[^0-9A-Fa-f]*'))",
        )
    } else {
        ("NULL", "")
    };
    // Validate whole transfer fields. SQLite substr() would turn a NUL
    // followed by invalid data into an apparently usable URL or filename.
    format!(
        "
    SELECT substr(coalesce(l.name,''),1,256), l.url,
           coalesce(l.filename,''), max(cast(coalesce(l.size,0) as integer),0), {digest}
    FROM links l LEFT JOIN sources s ON l.source_id=s.id
    WHERE l.entry=?1 AND (?2='' OR l.source_id=?2) AND l.url LIKE 'https://%'
      AND typeof(l.url)='text' AND length(l.url)<=8192 AND instr(l.url,char(0))=0
      AND (l.filename IS NULL OR (typeof(l.filename)='text'
           AND length(l.filename)<=512 AND instr(l.filename,char(0))=0))
      AND coalesce(l.requires_auth,0)=0 AND coalesce(s.auth_required,0)=0
      AND coalesce(l.torrent_infohash,'')=''
      AND lower(coalesce(l.type,'game')) IN ('game','rom','download','')
      AND lower(coalesce(l.format,'')) NOT IN ('rap','zrif','rif','torrent','key')
      {check}
    LIMIT 128"
    )
}

// Pack URLs can point at an entire torrent, or may be missing altogether.
// Only retain a public file's hash, exact relative path and expected byte count.
// Read these separately so old catalogs and direct-link limits still work.
const PACK_FILES: &str = "
    SELECT substr(coalesce(l.name,''),1,256), l.torrent_infohash, l.torrent_file_path, l.size
    FROM links l JOIN sources s ON l.source_id=s.id
    WHERE l.entry=?1 AND (?2='' OR l.source_id=?2)
      AND coalesce(l.requires_auth,0)=0 AND coalesce(s.auth_required,0)=0
      AND lower(coalesce(l.type,'game')) IN ('game','rom','download','')
      AND lower(coalesce(l.format,'')) NOT IN ('rap','pkg/rap','zrif','rif','key','keys','dkey','lic')
      AND typeof(l.torrent_infohash)='text' AND length(cast(l.torrent_infohash AS blob))=40
      AND typeof(l.torrent_file_path)='text'
      AND length(cast(l.torrent_file_path AS blob)) BETWEEN 1 AND 4096
      AND typeof(l.size)='integer' AND l.size>0
    LIMIT 128";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub requires_auth: bool,
    pub entries: Option<u64>,
    pub links: Option<u64>,
}

// Existing favorites have plain slugs. Reserve slot 0 for those, and escape any
// literal that would otherwise parse as a different store's identifier.
pub(crate) fn raw_slug(value: &str, slot: u64) -> Option<&str> {
    if let Some((id, slug)) = value.strip_prefix("rg::").and_then(|v| v.split_once("::")) {
        return (id.parse::<u64>().ok() == Some(slot)).then_some(slug);
    }
    (slot == 0).then_some(value)
}
pub fn belongs_to(slug: &str, slot: u64) -> bool {
    raw_slug(slug, slot).is_some()
}

pub(super) fn run(
    root: PathBuf,
    requests: Receiver<Request>,
    tx: Sender<Notice>,
    current: Arc<AtomicU64>,
) {
    let mut db = None;
    let apply = |active: &mut Option<Catalog>, result: Result<(Catalog, Metadata), String>| {
        Notice::Catalog(result.map(|(conn, meta)| {
            *active = Some(conn);
            meta
        }))
    };
    let _ = tx.send(apply(&mut db, Registry::initial(&root)));
    for command in requests {
        let event = match command {
            Request::Import(source, reviewed) => apply(
                &mut db,
                Registry::import(&root, source, reviewed.as_ref(), &tx),
            ),
            Request::Switch(source) => apply(&mut db, Registry::change(&root, source, false)),
            Request::Remove(source) => apply(&mut db, Registry::change(&root, source, true)),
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
            Request::Details(id, slug, provider) => {
                let Some(db) = &db else {
                    continue;
                };
                db.deadline(8, None);
                Notice::Details(
                    id,
                    db.links(&slug, &provider)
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
    source: &str,
    reviewed: Option<&Manifest>,
    tx: &Sender<Notice>,
) -> Result<(Catalog, Metadata), String> {
    let manifest = import::stage(source, reviewed, tmp, tx)?;
    let _ = tx.send(Notice::ImportProgress("Checking catalog…".into()));

    // Check an immutable candidate before atomically replacing the current database.
    // The old read-only connection remains available if any step fails.
    let (candidate, before) = Catalog::open(tmp, String::new()).map_err(|_| INVALID)?;
    if manifest.as_ref().is_some_and(|m| m.entries != before.total) {
        return Err("Catalog entry count differs from the manifest.".into());
    }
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
    let _ = tx.send(Notice::ImportProgress("Indexing games…".into()));
    index(tmp).map_err(|_| "Can't index catalog. Check free space and the source.")?;
    let (indexed, mut metadata) = Catalog::open(tmp, source.to_string()).map_err(|_| INVALID)?;
    metadata.version = manifest.map(|m| m.version).unwrap_or_default();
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
        CREATE INDEX IF NOT EXISTS romgi_source_entries ON links(source_id,entry);
        COMMIT;")
}

struct Catalog {
    slot: u64,
    conn: Connection,
    switch_ids: Vec<String>,
    fts: bool,
    region_index: bool,
    pack_files: bool,
    direct_links: String,
}

impl Catalog {
    fn open(path: &Path, source: String) -> rusqlite::Result<(Self, Metadata)> {
        let conn = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        let mut db = Self {
            slot: 0,
            conn,
            switch_ids: Vec::new(),
            fts: false,
            region_index: false,
            pack_files: false,
            direct_links: String::new(),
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
        db.direct_links = direct_links_sql(conn);
        conn.prepare(&db.direct_links)?;
        db.pack_files = conn.prepare(PACK_FILES).is_ok();
        db.fts = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='entries_fts' AND sql LIKE 'CREATE VIRTUAL TABLE%USING fts4%')",
            [], |r| r.get(0))?;
        db.region_index = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='romgi_region_by_entry')",
            [], |r| r.get(0))?;
        let list = |sql: &str| -> rusqlite::Result<Vec<String>> {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect()
        };
        // Group the picker only. The original IDs still identify game records
        // and download folders, including in catalogs installed before 0.5.8.
        let ids = list(
            "SELECT substr(platform,1,64) FROM (SELECT DISTINCT platform FROM entries
             WHERE platform<>'' ORDER BY platform LIMIT 512)",
        )?;
        let (switch_ids, mut platforms): (Vec<_>, Vec<_>) =
            ids.into_iter().partition(|id| is_switch(id));
        if !switch_ids.is_empty() {
            db.switch_ids = switch_ids;
            platforms.push(SWITCH.to_owned());
            platforms.sort_unstable();
        }
        let meta = Metadata {
            total: conn.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?,
            platforms,
            regions: list(
                "SELECT DISTINCT substr(name,1,64) FROM regions
                 WHERE name<>'' ORDER BY 1 LIMIT 512",
            )?,
            source,
            catalogs: Vec::new(),
            sources: read_sources(conn)?,
            slot: 0,
            version: String::new(),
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
        let words = q
            .text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .take(16)
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let mut values = vec![q.platform.clone(), q.region.clone(), q.provider.clone()];
        let mut search = String::from("1");
        if !q.text.is_empty() {
            if words.is_empty() {
                values.push(q.text.clone());
                search = "instr(lower(e.title),?4)>0".to_owned();
            } else {
                // Upstream also accepts infixes and separate, out-of-order words.
                // Match them even when the FTS prefix branch has other matches.
                let mut terms = Vec::new();
                for term in &words {
                    values.push(term.clone());
                    terms.push(format!("instr(lower(e.title),?{})>0", values.len()));
                }
                search = terms.join(" AND ");
                if self.fts {
                    values.push(
                        words
                            .iter()
                            .map(|w| format!("{w}*"))
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                    search = format!(
                        "({search}) OR e.rowid IN (SELECT docid FROM entries_fts
                         WHERE entries_fts MATCH ?{})",
                        values.len()
                    );
                }
            }
        }
        // One bound array works for large folders without hitting SQLite's
        // variable limit. Apply it before pagination, including the FTS branch.
        if let Some(ids) = &q.switch_files {
            values.push(ids.clone());
            search = format!(
                "({search}) AND e.slug IN (SELECT value FROM json_each(?{}))",
                values.len()
            );
        }
        let provider = if q.provider.is_empty() {
            "?3=''"
        } else {
            "EXISTS (SELECT 1 FROM links l WHERE l.entry=e.slug AND l.source_id=?3)"
        };
        // An OR around each optional filter prevents SQLite from using the
        // platform/order index. Bind raw IDs to keep the column indexable.
        // Append aliases after all text and FTS parameters.
        let platform = if q.platform.is_empty() {
            "?1=''".to_owned()
        } else if is_switch(&q.platform) && !self.switch_ids.is_empty() {
            values[0].clone_from(&self.switch_ids[0]);
            let mut ids = vec!["?1".to_owned()];
            for id in &self.switch_ids[1..] {
                values.push(id.clone());
                ids.push(format!("?{}", values.len()));
            }
            format!("e.platform IN ({})", ids.join(","))
        } else {
            "e.platform=?1".to_owned()
        };
        let region = if q.region.is_empty() {
            "?2=''"
        } else if self.region_index {
            "EXISTS (SELECT 1 FROM regions_entries re JOIN regions r ON r.id=re.region
                WHERE re.entry=e.slug AND r.name=?2)"
        } else {
            "e.slug IN (SELECT re.entry FROM regions_entries re JOIN regions r
                ON r.id=re.region WHERE r.name=?2)"
        };
        // Limit and offset are bounded usize values, no search text is interpolated.
        let limit = q.limit + 1;
        let offset = q.offset;
        // A shortened slug could resolve a different title's favorite and
        // links. Skip invalid identities before paging. Bad art is optional.
        let sql = format!(
            "
            SELECT e.slug, substr(e.title,1,256), substr(e.platform,1,64),
                   CASE WHEN typeof(e.boxart_url)='text' AND length(e.boxart_url)<=8192
                        AND instr(e.boxart_url,char(0))=0 THEN e.boxart_url ELSE '' END
            FROM entries e
            WHERE ({search}) AND {platform} AND {region} AND {provider}
              AND typeof(e.slug)='text' AND length(e.slug) BETWEEN 1 AND 512
              AND instr(e.slug,char(0))=0
            ORDER BY e.title COLLATE NOCASE,e.slug
            LIMIT {limit} OFFSET {offset}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let hits = stmt.query_map(rusqlite::params_from_iter(values.iter()), |r| {
            let art: String = r.get(3)?;
            Ok(Game {
                slug: r.get(0)?,
                title: r.get(1)?,
                platform: r.get(2)?,
                region: String::new(),
                art: https(&art).map(String::from).unwrap_or_default(),
            })
        })?;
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
            if self.slot != 0 || game.slug.starts_with("rg::") {
                game.slug = format!("rg::{}::{}", self.slot, game.slug);
            }
        }
        Ok(games)
    }

    fn links(&self, slug: &str, provider: &str) -> rusqlite::Result<Vec<Link>> {
        let Some(slug) = raw_slug(slug, self.slot) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(&self.direct_links)?;
        let rows = stmt.query_map([slug, provider], |r| {
            Ok(Link {
                allow_uncached: false,
                name: r.get(0)?,
                url: r.get(1)?,
                filename: r.get(2)?,
                size: r.get(3)?,
                target: None,
                sha256: r.get(4)?,
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            if let Some(link) = queue::validated(row?) {
                links.push(link);
            }
        }
        if self.pack_files {
            let mut stmt = self.conn.prepare(PACK_FILES)?;
            let rows = stmt.query_map([slug, provider], |r| {
                Ok(Link {
                    name: r.get(0)?,
                    size: r.get(3)?,
                    target: Some(Target::Catalog {
                        hash: r.get(1)?,
                        path: r.get(2)?,
                    }),
                    ..Link::default()
                })
            })?;
            for row in rows {
                if let Some(link) = queue::validated(row?) {
                    links.push(link);
                }
            }
        }
        Ok(links)
    }
}

// Source health is a timestamped snapshot recorded by the publisher. This
// screen does not contact the hosts or attempt to log into any service.
fn read_sources(conn: &Connection) -> rusqlite::Result<Vec<SourceInfo>> {
    let extra = conn
        .prepare("SELECT name,kind,priority FROM sources")
        .is_ok();
    let health: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list
         WHERE schema='main' AND type='table' AND name='source_health')",
        [],
        |row| row.get(0),
    )?;
    let (name, kind, priority) = if extra {
        (
            "coalesce(nullif(s.name,''),s.id)",
            "coalesce(s.kind,'')",
            "coalesce(s.priority,0) DESC,",
        )
    } else {
        ("s.id", "''", "")
    };
    let (health_fields, join) = if health
        && conn
            .prepare("SELECT source_id,status,entry_count,link_count FROM source_health")
            .is_ok()
    {
        (
            "lower(coalesce(h.status,'unknown')),h.entry_count,h.link_count",
            "LEFT JOIN source_health h ON h.source_id=s.id",
        )
    } else {
        ("'unknown',NULL,NULL", "")
    };
    let sql = format!(
        "SELECT s.id,substr({name},1,120),substr({kind},1,48),
        coalesce(s.auth_required,0)<>0,{health_fields}
        FROM sources s {join} WHERE length(s.id) BETWEEN 1 AND 128
        ORDER BY {priority}s.id LIMIT 512"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        let status: String = r.get(4)?;
        Ok(SourceInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            requires_auth: r.get(3)?,
            status: match status.as_str() {
                "ok" | "degraded" | "stale" | "down" => status,
                _ => "unknown".into(),
            },
            entries: r.get(5).unwrap_or(None),
            links: r.get(6).unwrap_or(None),
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod switch_tests;
