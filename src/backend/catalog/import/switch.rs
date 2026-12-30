//! Convert a built-in Switch feed into an app-private, offline v4 catalog.
//! Only official artwork and fixed 4TU package endpoints are accepted.
use super::*;
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};

const INVALID_FEED: &str = "Invalid Switch catalog. Your saved copy is unchanged.";
const STORAGE: &str = "Could not save Switch catalog. Check free space.";
const MIB: u64 = 1024 * 1024;

// Deserialize one entry at a time. TitleDB's outer keys are storefront IDs,
// while favorites use the same title ID across successive snapshots.
#[derive(Deserialize)]
struct Title {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "isDemo")]
    demo: Option<bool>,
    #[serde(rename = "iconUrl")]
    icon: Option<String>,
}

#[derive(Deserialize)]
struct Apps {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    title: Option<String>,
    category: Option<String>,
    sha256: Option<String>,
    md5: Option<String>,
}

const CDN: &str = "https://switch.cdn.fortheusers.org";
const GAMES: &str = "4tu-games";
// Retire the old combined provider ID so a refresh cannot hide games.
const APPS: &str = "4tu-apps";

// https://hb-app.store/api-info documents the ZIP and icon paths. The
// package URL is a homepage, binary is a path on the console and filesize
// is rounded KiB, so none of these is a transfer instruction.
fn homebrew(db: &Connection, apps: Apps) -> rusqlite::Result<()> {
    let mut entry =
        db.prepare("INSERT OR IGNORE INTO entries VALUES(?1,?2,'Nintendo Switch',?3)")?;
    let mut link = db.prepare(
        "INSERT INTO links(entry,source_id,type,format,url,name,filename,requires_auth,romgi_sha256)
         VALUES(?1,?2,'download','zip',?3,?4,?5,0,?6)",
    )?;
    let mut metadata =
        db.prepare("INSERT INTO links(entry,source_id,type) VALUES(?1,?2,'metadata')")?;
    for app in apps.packages {
        let id = app.name.as_str();
        if id.len() > 160
            || !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            || id.contains("..")
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            continue;
        }
        let title = app
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        if title.len() > 1024 || title.chars().any(char::is_control) {
            continue;
        }
        let provider = if app.category.as_deref() == Some("game") {
            GAMES
        } else {
            APPS
        };
        let icon = format!("{CDN}/packages/{id}/icon.png");
        if entry.execute([id, title, &icon])? == 0 {
            continue;
        }
        // Older published packages have only an MD5 identifier. Never
        // downgrade an invalid SHA-256, or invent downloads for bare names.
        let published = app.sha256.is_some()
            || app
                .md5
                .as_deref()
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        if published {
            let filename = format!("{id}.zip");
            let mut url = format!("{CDN}/zips/{filename}");
            // Distinguish legacy revisions at the same endpoint. An MD5 value
            // here is a cache key only, never an integrity check.
            if let (None, Some(key)) = (&app.sha256, &app.md5) {
                url.push_str("?v=");
                url.push_str(&key.to_ascii_lowercase());
            }
            // Count only transfers the queue will accept, including the final
            // ZIP filename, URL path and any supplied SHA-256.
            if let Some(download) = queue::validated(Link {
                name: format!("Download {filename}"),
                url,
                filename,
                sha256: app.sha256,
                ..Link::default()
            }) {
                link.execute(rusqlite::params![
                    id,
                    provider,
                    download.url,
                    download.name,
                    download.filename,
                    download.sha256
                ])?;
                continue;
            }
        }
        metadata.execute([id, provider])?;
    }
    for (id, name, priority) in [(GAMES, "Games • 4TU", 2), (APPS, "Apps • 4TU", 1)] {
        db.execute(
            "INSERT INTO sources SELECT ?1,?2,'CC BY-SA 4.0',?3,0
             WHERE EXISTS(SELECT 1 FROM links WHERE source_id=?1)",
            rusqlite::params![id, name, priority],
        )?;
    }
    Ok(())
}

fn official_icon(url: &str) -> bool {
    url.strip_prefix("https://img-eshop.cdn.nintendo.net/i/")
        .and_then(|path| path.strip_suffix(".jpg"))
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn add(
    stmt: &mut rusqlite::Statement<'_>,
    slug: &str,
    title: &str,
    icon: Option<&str>,
) -> rusqlite::Result<()> {
    let title = title.trim();
    if !title.is_empty() && title.len() <= 1024 && !title.chars().any(char::is_control) {
        stmt.execute(rusqlite::params![
            slug,
            title,
            icon.filter(|url| official_icon(url))
        ])?;
    }
    Ok(())
}

// Some storefront editions share an original-format ID. Reject only an
// explicit platform edition, before insertion reserves the ID for favorites.
fn switch_two_edition(title: &str) -> bool {
    title.contains('2')
        && title
            .replace(['™', '®'], "")
            .to_ascii_lowercase()
            .contains("nintendo switch 2 edition")
}

struct Titles<'a, 'b>(&'a mut rusqlite::Statement<'b>);

impl<'de> Visitor<'de> for Titles<'_, '_> {
    type Value = ();

    fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str("a TitleDB region object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some((_, row)) = map.next_entry::<IgnoredAny, Option<Title>>()? {
            let Some(Title {
                id: Some(id),
                name: Some(name),
                demo,
                icon,
            }) = row
            else {
                continue;
            };
            // Only original Switch base applications. Skip updates, DLC,
            // marked demos, missing IDs and Switch 2 entries.
            if demo != Some(true)
                && crate::backend::switch_base_id(&id)
                && !switch_two_edition(&name)
            {
                add(self.0, &id.to_ascii_uppercase(), &name, icon.as_deref())
                    .map_err(|_| serde::de::Error::custom(STORAGE))?;
            }
        }
        Ok(())
    }
}

fn populate(feed: usize, db: &Connection, input: impl Read) -> Result<(), &'static str> {
    if feed == 2 {
        let apps: Apps = serde_json::from_reader(input).map_err(|_| INVALID_FEED)?;
        homebrew(db, apps).map_err(|_| STORAGE)?;
    } else {
        let mut stmt = db
            .prepare("INSERT OR IGNORE INTO entries VALUES(?1,?2,'Nintendo Switch',?3)")
            .map_err(|_| STORAGE)?;
        let mut de = serde_json::Deserializer::from_reader(input);
        de.deserialize_map(Titles(&mut stmt))
            .map_err(|_| INVALID_FEED)?;
        de.end().map_err(|_| INVALID_FEED)?;
    }
    Ok(())
}

// The catalog worker already removes the staging file and retains the old DB
// on every failure, including a bad/truncated response or a failed quick_check.
pub(super) fn convert(
    feed: usize,
    input: Box<dyn Read>,
    length: Option<u64>,
    tmp: &Path,
    tx: &Sender<Notice>,
) -> Result<(), String> {
    let (listing, region) = match feed {
        0 => (Some(("titledb-us", "TitleDB US")), "US"),
        1 => (Some(("titledb-gb", "TitleDB UK")), "UK"),
        2 => (None, "World"),
        _ => return Err(INVALID_FEED.into()),
    };
    let limit = if feed == 2 { 16 * MIB } else { 128 * MIB };
    if length.is_some_and(|n| n == 0 || n > limit) {
        return Err("Switch catalog size is outside the import limit.".into());
    }
    let mut meter = Meter {
        input: Box::new(input.take(limit + 1)),
        received: 0,
        total: length,
        last: Instant::now(),
        tx,
    };
    File::create_new(tmp).map_err(|_| STORAGE)?;
    let mut db = connect(tmp, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|_| STORAGE)?;
    let transaction = db.transaction().map_err(|_| STORAGE)?;
    transaction
        .execute_batch(
            "PRAGMA user_version=4;
             CREATE TABLE entries(slug TEXT PRIMARY KEY,title TEXT,platform TEXT,boxart_url TEXT);
             CREATE TABLE regions(id INTEGER PRIMARY KEY,name TEXT);
             CREATE TABLE regions_entries(entry TEXT,region INTEGER);
             CREATE TABLE sources(id TEXT PRIMARY KEY,name TEXT,kind TEXT,priority INTEGER,auth_required INTEGER);
             CREATE TABLE source_health(source_id TEXT,status TEXT,entry_count INTEGER,link_count INTEGER);
             CREATE TABLE links(entry TEXT,source_id TEXT,type TEXT,format TEXT,url TEXT,name TEXT,
                 filename TEXT,size INTEGER,requires_auth INTEGER,torrent_infohash TEXT,romgi_sha256 TEXT);",
        )
        .map_err(|_| STORAGE)?;
    populate(
        feed,
        &transaction,
        BufReader::with_capacity(128 * 1024, &mut meter),
    )?;
    if meter.received > limit || length.is_some_and(|n| n != meter.received) {
        return Err(INVALID_FEED.into());
    }
    transaction
        .execute("INSERT INTO regions VALUES(1,?1)", [region])
        .map_err(|_| STORAGE)?;
    let count = transaction
        .execute("INSERT INTO regions_entries SELECT slug,1 FROM entries", [])
        .map_err(|_| STORAGE)?;
    if count == 0 {
        return Err("No Switch titles found. Your saved copy is unchanged.".into());
    }
    if let Some((source, publisher)) = listing {
        transaction
            .execute(
                "INSERT INTO sources VALUES(?1,?2,'Metadata',1,0)",
                [source, publisher],
            )
            .map_err(|_| STORAGE)?;
        // TitleDB only supplies regional listings. Null links preserve source filtering.
        transaction
            .execute(
                "INSERT INTO links(entry,source_id,type) SELECT slug,?1,'metadata' FROM entries",
                [source],
            )
            .map_err(|_| STORAGE)?;
    }
    transaction
        .execute(
            "INSERT INTO source_health SELECT source_id,'ok',count(*),count(url)
         FROM links GROUP BY source_id",
            [],
        )
        .map_err(|_| STORAGE)?;
    transaction.commit().map_err(|_| STORAGE)?;
    Ok(())
}

#[cfg(test)]
mod tests;
