//! SteamGridDB v2. Only explicit lookups send a title. The artwork loader
//! receives a public image URL and never the API credential.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::time::Duration;
use ureq::Agent;

const API: &str = "https://www.steamgriddb.com/api/v2";
const BAD_KEY: &str = "Check your SteamGridDB API key.";
const INVALID: &str = "Unexpected reply from SteamGridDB.";
const NO_MATCH: &str = "No unique exact title match on SteamGridDB.";
const LIMIT: u64 = 512 * 1024;
type Reply<T> = Result<T, &'static str>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Metadata {
    pub id: u64,
    pub name: String,
    pub year: Option<i32>,
    pub verified: bool,
    pub cover: Option<String>,
    pub author: Option<String>,
}

#[derive(Deserialize)]
struct Game {
    id: u64,
    name: String,
    verified: bool,
    release_date: Option<i64>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

#[derive(Deserialize)]
struct Grid {
    url: String,
    width: u32,
    height: u32,
    mime: String,
    nsfw: bool,
    humor: bool,
    epilepsy: bool,
    #[serde(default)]
    animated: bool,
    author: Option<Author>,
}

fn client(key: &str) -> Reply<Agent> {
    if !(8..=512).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(BAD_KEY);
    }
    Ok(Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into())
}

fn get<T: DeserializeOwned>(http: &Agent, key: &str, path: &str) -> Reply<Vec<T>> {
    let mut response = http
        .get(format!("{API}/{path}"))
        .header("Authorization", format!("Bearer {key}"))
        .call()
        .map_err(|_| "Can't reach SteamGridDB. Check your connection.")?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(BAD_KEY),
        404 => return Err(NO_MATCH),
        429 => return Err("SteamGridDB limit reached. Try again later."),
        500..=599 => return Err("SteamGridDB is unavailable. Try again later."),
        _ => return Err(INVALID),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()
        .map_err(|_| INVALID)?;
    decode(&bytes)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Reply<Vec<T>> {
    #[derive(Deserialize)]
    struct Response<T> {
        success: bool,
        data: Vec<T>,
    }
    let reply: Response<T> = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if !reply.success || reply.data.len() > 200 {
        return Err(INVALID);
    }
    Ok(reply.data)
}

pub(crate) fn verify(key: &str) -> Reply<()> {
    get::<Game>(&client(key)?, key, "search/autocomplete/Portal").map(|_| ())
}

pub(crate) fn lookup(key: &str, title: &str) -> Reply<Metadata> {
    let term = lookup_term(title).ok_or(NO_MATCH)?;
    let http = client(key)?;
    let encoded = url::form_urlencoded::byte_serialize(term.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    let games = get(&http, key, &format!("search/autocomplete/{encoded}"))?;
    let game = unique(games, &term)?;
    let path = format!(
        "grids/game/{}?dimensions=600x900&types=static&nsfw=false&humor=false&epilepsy=false",
        game.id
    );
    // A title record is still useful if there is no suitable cover.
    let grids = match get(&http, key, &path) {
        Ok(grids) => parse_grids(grids)?,
        Err(NO_MATCH) => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(metadata(game, grids))
}

fn parse_grids(records: Vec<serde_json::Value>) -> Reply<Vec<Grid>> {
    // A malformed artist or flag invalidates that image. If the entire reply
    // is malformed, keep the previous match so refresh cannot erase a cover.
    let empty = records.is_empty();
    let grids: Vec<Grid> = records
        .into_iter()
        .filter_map(|record| serde_json::from_value(record).ok())
        .collect();
    if !empty && grids.is_empty() {
        return Err(INVALID);
    }
    Ok(grids)
}

// Imported catalogs sometimes use a path or a signed link as the title.
// Check before enqueueing and at the network boundary, including refreshes.
pub(crate) fn lookup_allowed(title: &str) -> bool {
    lookup_term(title).is_some()
}

fn lookup_term(title: &str) -> Option<String> {
    // Removing region tags or trademarks can expose a path, while collapsing
    // whitespace can hide a control character. Check both forms.
    if !safe_title(title) {
        return None;
    }
    let term = normalized(title).filter(|term| safe_title(term))?;
    // A bare query or fragment and stacked region tags can hide a filename
    // extension. Check the path separately without changing the search term.
    let mut base = match term.split_once(['?', '#']) {
        Some((path, _)) if path.contains('/') => path.trim_end(),
        _ => term.as_str(),
    };
    while let Some(shorter) = strip_region(base) {
        base = shorter;
    }
    (base == term || safe_title(base)).then_some(term)
}

fn safe_title(title: &str) -> bool {
    if title.len() > 512 || title.chars().any(char::is_control) {
        return false;
    }
    let title = title.trim();
    if title.is_empty()
        || title.contains('\\')
        || title.contains("://")
        || title.split(['?', '#']).skip(1).any(|s| s.contains('='))
    {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    // An encoded percent can hide another escape, e.g. Games%252FPrivate.zip.
    if ["%2f", "%5c", "%3a", "%3f", "%23", "%25"]
        .iter()
        .any(|escape| lower.contains(escape))
    {
        return false;
    }
    // Even one escaped byte can disguise a file extension or a signed
    // query. A literal percent in a title like "Red/Blue 100%" is fine.
    if title.contains(['/', '?', '#'])
        && title
            .as_bytes()
            .windows(3)
            .any(|s| s[0] == b'%' && s[1].is_ascii_hexdigit() && s[2].is_ascii_hexdigit())
    {
        return false;
    }
    if lower.split_whitespace().any(|part| {
        part.starts_with('/') && part.len() > 1
            || part.starts_with("~/")
            || part.starts_with("./")
            || part.starts_with("../")
            || part.starts_with("www.")
            || part.split_once(':').is_some_and(|(scheme, rest)| {
                rest.starts_with('/')
                    || matches!(
                        scheme,
                        "http" | "https" | "ftp" | "file" | "content" | "magnet" | "mailto"
                    )
            })
    }) {
        return false;
    }
    // A single slash also appears in titles like Fate/stay night. Look
    // for a host, nested directories or a filename with an extension.
    if let Some((head, tail)) = title.split_once('/') {
        let leaf = tail.rsplit('/').next().unwrap_or_default();
        if head.is_empty()
            || head.trim_start_matches('.').contains('.')
            || tail.trim_start_matches('/').contains('/')
            || leaf.rsplit_once('.').is_some_and(|(_, ext)| {
                !ext.is_empty() && ext.bytes().all(|c| c.is_ascii_alphanumeric())
            })
        {
            return false;
        }
    }
    true
}

pub(crate) fn normalized(title: &str) -> Option<String> {
    if title.len() > 512 || title.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return None;
    }
    let mut name = title
        .replace(['™', '®', '℠'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    // Keep editions, sequels, years and unknown parentheses significant.
    if let Some(base) = strip_region(&name) {
        name.truncate(base.len());
    }
    (!matches!(name.as_str(), "" | "." | "..")).then_some(name)
}

fn strip_region(name: &str) -> Option<&str> {
    for (open, close) in [(" (", ')'), (" [", ']')] {
        if let Some((base, region)) = name.strip_suffix(close).and_then(|s| s.rsplit_once(open)) {
            if region.split(',').all(|part| {
                matches!(
                    part.trim(),
                    "usa"
                        | "us"
                        | "europe"
                        | "eu"
                        | "japan"
                        | "jp"
                        | "world"
                        | "australia"
                        | "canada"
                        | "korea"
                        | "china"
                        | "brazil"
                        | "france"
                        | "germany"
                        | "italy"
                        | "spain"
                        | "uk"
                )
            }) {
                return Some(base);
            }
        }
    }
    None
}

fn unique(games: Vec<Game>, term: &str) -> Reply<Game> {
    let mut matches = games
        .into_iter()
        .filter(|g| normalized(&g.name).as_deref() == Some(term));
    let game = matches.next().ok_or(NO_MATCH)?;
    if game.id == 0 || game.name.chars().any(char::is_control) || matches.next().is_some() {
        return Err(NO_MATCH);
    }
    Ok(game)
}

pub(crate) fn valid_cover(url: &str) -> bool {
    // Match canonical public grid paths literally. No query credentials,
    // percent escapes, ports, alternate authorities or parent segments.
    let Some(file) = url
        .strip_prefix("https://cdn2.steamgriddb.com/file/sgdb-cdn/grid/")
        .or_else(|| url.strip_prefix("https://cdn.steamgriddb.com/file/sgdb-cdn/grid/"))
    else {
        return false;
    };
    file.rsplit_once('.').is_some_and(|(stem, ext)| {
        stem.len() == 32
            && stem.bytes().all(|b| b.is_ascii_hexdigit())
            && matches!(ext, "png" | "jpg" | "jpeg")
    })
}

fn metadata(game: Game, grids: Vec<Grid>) -> Metadata {
    let grid = grids.into_iter().find(|g| {
        (g.width, g.height) == (600, 900)
            && !g.nsfw
            && !g.humor
            && !g.epilepsy
            && !g.animated
            && matches!(g.mime.as_str(), "image/png" | "image/jpeg")
            && valid_cover(&g.url)
    });
    let author = grid
        .as_ref()
        .and_then(|g| g.author.as_ref())
        .map(|a| a.name.trim())
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        .map(str::to_owned);
    Metadata {
        id: game.id,
        name: game.name,
        verified: game.verified,
        year: game.release_date.and_then(release_year),
        cover: grid.map(|g| g.url),
        author,
    }
}

fn release_year(seconds: i64) -> Option<i32> {
    if seconds == 0 {
        return None;
    }
    // Unix seconds, in UTC. Ignore implausible dates and millisecond values.
    let mut days = seconds.div_euclid(86400) + 7305; // days since 1950-01-01
    if days < 0 {
        return None;
    }
    (1950..=2099).find(|y| {
        days -= if y % 4 == 0 { 366 } else { 365 };
        days < 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const COVER: &str =
        "https://cdn2.steamgriddb.com/file/sgdb-cdn/grid/1234567890abcdef1234567890abcdef.png";

    #[test]
    fn filename_queries_stay_local() {
        for title in [
            "Games/Private.zip?download",
            "Games/Private.3ds?",
            "Games/Private.zip™?download#file",
        ] {
            // An empty key prevents transport even if the guard regresses.
            assert_eq!(lookup("", title), Err(NO_MATCH), "{title:?}");
            assert!(!lookup_allowed(title), "{title:?}");
        }
    }

    #[test]
    fn filename_fragments_stay_local() {
        for title in ["Games/Private.zip#private", "Games/Private.ZIP#"] {
            assert_eq!(lookup("", title), Err(NO_MATCH), "{title:?}");
            assert!(!lookup_allowed(title), "{title:?}");
        }
        for title in ["Fate/stay night", "Red/Blue?", "Red/Blue #2", "Who? Me!"] {
            assert!(lookup_allowed(title), "{title:?}");
            assert_eq!(lookup("", title), Err(BAD_KEY), "{title:?}");
        }
    }

    #[test]
    fn encoded_paths_and_signed_links_stay_local() {
        for title in [
            "Games/Private%2Ezip (USA) [Europe]",
            "Games/Private.z%69p",
            "Games/Private.zip?signature%3dprivate",
            "Game%23token=private",
            "Games%252FPrivate.zip",
        ] {
            // An empty key stops before transport even if the privacy guard fails.
            assert_eq!(lookup("", title), Err(NO_MATCH), "{title:?}");
            assert!(!lookup_allowed(title), "{title:?}");
        }
        for title in [
            "Fate/stay night",
            "100% Orange Juice",
            "Red/Blue 100% complete",
        ] {
            assert!(lookup_allowed(title), "{title:?}");
        }
    }

    #[test]
    fn lookup_checks_the_original_title_and_the_normalized_search_term() {
        for title in [
            "Games/Private.zip (USA)",
            "Games/Private.zip (USA) [Europe]",
            "Games/Private.3ds™ [UK] (Japan) [US, Europe]",
            "Games/Private.3ds [Europe]",
            "Games/Private.zip™",
            "™/private",
            "Game\nTitle",
        ] {
            assert!(!lookup_allowed(title), "{title:?}");
            // An invalid key makes this check offline even if the guard regresses.
            assert_eq!(lookup("", title), Err(NO_MATCH), "{title:?}");
        }
        for title in [
            "Fate/stay night (USA)",
            "Fate/stay night (USA) [Europe]",
            ".hack//G.U.",
            "Pokémon™ Red/Blue [Europe]",
            "Who? Me!",
        ] {
            assert!(lookup_allowed(title), "{title:?}");
            assert_eq!(lookup("", title), Err(BAD_KEY), "{title:?}");
        }
        assert_eq!(
            lookup_term("Meadow (USA) [Europe]").as_deref(),
            Some("meadow (usa)")
        );
    }

    #[test]
    fn exact_match_does_not_guess_at_editions_or_ambiguous_names() {
        let term = normalized(" Meadow™   Days (USA, Europe)").unwrap();
        assert_eq!(term, "meadow days");
        let titles = |names: &[&str]| {
            names
                .iter()
                .enumerate()
                .map(|(i, n)| Game {
                    id: i as u64 + 1,
                    name: n.to_string(),
                    verified: i == 0,
                    release_date: None,
                })
                .collect()
        };
        assert_eq!(
            unique(titles(&["MEADOW DAYS 2", "Meadow Days®"]), &term)
                .unwrap()
                .id,
            2
        );
        assert!(unique(titles(&["Meadow Days", "Meadow Days (Japan)"]), &term).is_err());
        assert!(unique(
            titles(&["Meadow Days (2021)", "Meadow Days Deluxe", "Meadow: Days"]),
            &term
        )
        .is_err());
        assert!(normalized("..").is_none());
    }

    #[test]
    fn public_portrait_and_artist_only() {
        let game = decode::<Game>(br#"{"success":true,"data":[{"id":42,"name":"Meadow","verified":true,"release_date":1191974400}]}"#).unwrap().pop().unwrap();
        let grid = json!({"width":600,"height":900,"nsfw":false,"epilepsy":false,"humor":false,"mime":"image/png","url":COVER,"author":{"name":"Artist"}});
        let malformed = json!({"url":COVER, "nsfw":null});
        assert_eq!(parse_grids(vec![malformed.clone()]).err(), Some(INVALID));
        assert!(parse_grids(Vec::new()).unwrap().is_empty());
        let mut grids = vec![malformed];
        for (field, value) in [
            ("width", json!(900)),
            ("animated", json!(true)),
            ("nsfw", json!(true)),
            ("epilepsy", json!(true)),
            ("humor", json!(true)),
            ("url", json!("https://example.org/a.png")),
        ] {
            let mut bad = grid.clone();
            bad[field] = value;
            bad["author"]["name"] = json!("Skipped");
            grids.push(bad);
        }
        grids.push(grid);
        let bytes = serde_json::to_vec(&json!({"success":true,"data":grids})).unwrap();
        let result = metadata(game, parse_grids(decode(&bytes).unwrap()).unwrap());
        assert_eq!(result.year, Some(2007));
        assert_eq!(result.cover.as_deref(), Some(COVER));
        assert_eq!(result.author.as_deref(), Some("Artist"));
        assert_eq!(release_year(0), None);
        assert_eq!(release_year(978307200), Some(2001));
        assert_eq!(release_year(i64::MAX), None);
    }

    #[test]
    fn rejects_unexpected_hosts_paths_and_invalid_replies() {
        assert!(valid_cover(COVER));
        for url in [
            COVER.replace("https:", "http:"),
            COVER.replace(".com/", ".com.example/"),
            COVER.replace(".com/", ".com@host.example/"),
            COVER.replace("/grid/", "/grid/../"),
            COVER.replace(".png", ".svg"),
            format!("{COVER}?secret=value"),
        ] {
            assert!(!valid_cover(&url));
        }
        for bytes in [
            r#"{"success":false,"data":[],"error":"private text"}"#,
            r#"{"success":true,"data":null}"#,
            r#"{"success":true,"data":[{"name":"incomplete"}]}"#,
        ] {
            assert_eq!(decode::<Game>(bytes.as_bytes()).err(), Some(INVALID));
        }
        assert!(client("bad\nheader").is_err());
    }
}
