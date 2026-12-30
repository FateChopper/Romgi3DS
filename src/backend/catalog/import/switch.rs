//! Convert a fixed metadata feed into an app-private, offline v4 catalog.
//! No URLs, credentials or file recipes from feed entries enter the database.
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
}

#[derive(Deserialize)]
struct Apps {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    title: Option<String>,
}

fn add(stmt: &mut rusqlite::Statement<'_>, slug: &str, title: &str) -> rusqlite::Result<()> {
    let title = title.trim();
    if !title.is_empty() && title.len() <= 1024 && !title.chars().any(char::is_control) {
        stmt.execute([slug, title])?;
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
            }) = row
            else {
                continue;
            };
            // Only original Switch base applications. Skip updates, DLC,
            // marked demos, missing IDs and Switch 2 entries.
            if demo != Some(true)
                && id.len() == 16
                && id.starts_with("01")
                && id.ends_with("000")
                && id.bytes().all(|b| b.is_ascii_hexdigit())
                && !switch_two_edition(&name)
            {
                add(self.0, &id.to_ascii_uppercase(), &name)
                    .map_err(|_| serde::de::Error::custom(STORAGE))?;
            }
        }
        Ok(())
    }
}

fn populate(feed: usize, db: &Connection, input: impl Read) -> Result<(), &'static str> {
    let mut stmt = db
        .prepare("INSERT OR IGNORE INTO entries VALUES(?1,?2,'Nintendo Switch',NULL)")
        .map_err(|_| STORAGE)?;
    if feed == 2 {
        let apps: Apps = serde_json::from_reader(input).map_err(|_| INVALID_FEED)?;
        for app in apps.packages {
            let id = app.name.trim();
            if id.is_empty() || id.len() > 160 || id.chars().any(char::is_control) {
                continue;
            }
            let name = app.title.as_deref().filter(|s| !s.trim().is_empty());
            add(&mut stmt, id, name.unwrap_or(id)).map_err(|_| STORAGE)?;
        }
    } else {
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
    let (source, publisher, region) = match feed {
        0 => ("titledb-us", "TitleDB US", "US"),
        1 => ("titledb-gb", "TitleDB UK", "UK"),
        2 => ("4tu", "ForTheUsers • CC BY-SA 4.0", "World"),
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
                 filename TEXT,size INTEGER,requires_auth INTEGER,torrent_infohash TEXT);",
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
    transaction
        .execute(
            "INSERT INTO sources VALUES(?1,?2,'Metadata',1,0)",
            [source, publisher],
        )
        .map_err(|_| STORAGE)?;
    // Source filtering uses EXISTS on links. Null targets ensure that neither
    // the direct downloader nor TorBox can treat membership as a file.
    transaction
        .execute(
            "INSERT INTO links(entry,source_id,type) SELECT slug,?1,'metadata' FROM entries",
            [source],
        )
        .map_err(|_| STORAGE)?;
    transaction
        .execute(
            "INSERT INTO source_health VALUES(?1,'ok',?2,0)",
            rusqlite::params![source, count],
        )
        .map_err(|_| STORAGE)?;
    transaction.commit().map_err(|_| STORAGE)?;
    Ok(())
}

#[cfg(test)]
mod tests;
