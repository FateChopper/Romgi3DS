//! TorBox v1. Only a user-selected file reaches requestdl. The API key and the
//! resulting expiring CDN URL must never enter a Job, log or error message.
//! https://api-docs.torbox.app/docs/torrents
use super::{https, queue, Target};
use serde::{de::DeserializeOwned, Deserialize};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use ureq::{http::Response, Agent, Body};

const API: &str = "https://api.torbox.app/v1/api";
const BAD_KEY: &str = "Check your TorBox API key.";
const INVALID: &str = "Unexpected reply from TorBox.";
const NOT_READY: &str = "File unavailable on TorBox. Try again later.";
const NO_MATCH: &str = "No unique TorBox file matches this catalog entry.";
pub(super) const NOT_CACHED: &str = "Not cached. TorBox did not add this pack.";
pub(super) const LEGACY_CLOUD: &str = "Old TorBox selection. Refresh My files and select again.";
pub(super) const FETCH_TIMEOUT: &str = "TorBox made no progress for 30 minutes. Try Resume later.";
const NETWORK: &str = "Can't reach TorBox. Check your connection.";
const BUSY: &str = "TorBox limit reached. Try again later.";
const OFFLINE: &str = "TorBox is unavailable. Try again later.";
type Reply<T> = Result<T, &'static str>;

#[derive(Clone, Debug)]
pub(crate) struct CloudFile {
    pub name: String,
    pub size: u64,
    pub torrent: u64,
    pub file: u64,
}

pub(crate) fn verify(key: &str) -> Reply<()> {
    Client::new(key)?.verify()
}

pub(crate) fn files(key: &str) -> Reply<Vec<CloudFile>> {
    Client::new(key)?.files()
}

pub(crate) fn resolve(
    key: &str,
    link: &super::Link,
    status: impl Fn(Option<u8>),
    cancelled: impl Fn() -> bool,
) -> Reply<String> {
    let client = Client::new(key)?;
    let target = link.target.as_ref().ok_or(INVALID)?;
    if !link.allow_uncached {
        return client.resolve(target, link.size, &link.name, &cancelled);
    }
    let Target::Catalog { hash, path } = target else {
        return Err(INVALID);
    };
    let result = client.fetch(hash, path, link.size, &cancelled, |delay, progress| {
        status(Some(progress));
        let started = std::time::Instant::now();
        while started.elapsed() < delay {
            if cancelled() {
                return Err("Paused");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    });
    status(None);
    result
}

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    data: Option<T>,
}

#[derive(Deserialize)]
struct Added {
    hash: Option<String>,
    torrent_id: Option<u64>,
    details: Option<Torrent>,
}

#[derive(Deserialize)]
struct Torrent {
    id: u64,
    hash: String,
    download_present: Option<bool>,
    progress: Option<f64>,
    download_state: Option<String>,
    download_finished: Option<bool>,
    files: Option<Vec<Member>>,
}

#[derive(Deserialize)]
struct Member {
    id: u64,
    name: String,
    size: u64,
    infected: Option<bool>,
    zipped: Option<bool>,
}

impl Member {
    fn member_path(&self) -> &str {
        self.name.strip_prefix(['/', '\\']).unwrap_or(&self.name)
    }

    fn pack_root(&self) -> Option<&str> {
        let path = self.member_path();
        let (root, _) = path.split_once(['/', '\\'])?;
        if path.contains([':', '?'])
            || path.chars().any(char::is_control)
            || path
                .split(['/', '\\'])
                .any(|s| matches!(s.trim(), "" | "." | ".."))
        {
            return None;
        }
        Some(root)
    }

    fn filename(&self) -> Option<&str> {
        // Keep the exact remote leaf for cloud retries. Local filename
        // sanitization is lossy (e.g. "a!.zip" and "a?.zip" -> "a.zip").
        // Account links separately derive the safe local destination.
        let name = self.name.rsplit(['/', '\\']).next()?;
        valid_cloud_name(name).map(|_| name)
    }

    fn usable(&self) -> bool {
        self.infected != Some(true)
            && self.zipped != Some(true)
            && (1..=queue::MAX_GAME).contains(&self.size)
    }
}

// Validate the exact remote leaf and return its safe local filename. Both
// provider replies and persisted verified selections use the same policy.
pub(super) fn valid_cloud_name(name: &str) -> Option<String> {
    if name.len() > 512
        || name.chars().any(|c| {
            matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
        })
    {
        // The original leaf is also displayed; don't admit bidi controls.
        return None;
    }
    queue::valid_filename(name)
}

impl Torrent {
    fn failed(&self) -> bool {
        self.download_state.as_deref().is_some_and(|state| {
            let state = state.trim();
            ["failed", "error", "dead"]
                .iter()
                .any(|s| state.eq_ignore_ascii_case(s))
        })
    }

    fn ready_files(&self) -> &[Member] {
        if self.download_present == Some(true)
            && self.download_finished == Some(true)
            && !self.failed()
        {
            self.files.as_deref().unwrap_or_default()
        } else {
            &[]
        }
    }

    // requestdl identifies the member by ID alone. Reject duplicate IDs
    // even if the second member has a different name or is flagged unsafe.
    fn check_member(&self, id: u64, size: u64) -> Reply<&Member> {
        let mut matches = self.ready_files().iter().filter(|f| f.id == id);
        let member = matches.next().ok_or(NOT_READY)?;
        if matches.next().is_some() || !member.usable() || member.size != size {
            return Err(NO_MATCH);
        }
        Ok(member)
    }

    fn select(&self, path: &str, size: u64) -> Reply<u64> {
        let files = self.ready_files();
        if files.is_empty() {
            return Err(NOT_READY);
        }
        // A catalog can omit one directory shared by the entire pack.
        // Never drop a catalog component or search arbitrary nested suffixes.
        let shared_root = files[0]
            .pack_root()
            .is_some_and(|root| files[1..].iter().all(|file| file.pack_root() == Some(root)));
        let leaf = path.rsplit('/').next();
        let mut best = None;
        let mut rank = 0;
        let mut ambiguous = false;
        for file in files {
            if file.name.rsplit(['/', '\\']).next() != leaf {
                continue;
            }
            let name = file.member_path().replace('\\', "/");
            let score = if name == path {
                2
            } else if shared_root && name.split_once('/').is_some_and(|(_, rest)| rest == path) {
                1
            } else {
                continue;
            };
            // A rejected exact match must not fall through to a different
            // file in the same pack with a similar name.
            if score > rank {
                best = None;
                ambiguous = false;
                rank = score;
            }
            // Count all matching identities before checking usability. An
            // unsafe duplicate must not make another ID appear unique.
            if score == rank && file.size == size {
                ambiguous |= best.replace(file.id).is_some();
            }
        }
        let id = best.filter(|_| !ambiguous).ok_or(NO_MATCH)?;
        self.check_member(id, size)?;
        Ok(id)
    }
}

// Only show locally defined messages. Network errors, API detail strings and
// even the validation response can contain the URL or user credentials.
fn decode<T: DeserializeOwned>(result: Result<Response<Body>, ureq::Error>) -> Reply<T> {
    decode_data(result, RequestKind::Other)?.ok_or(INVALID)
}

enum RequestKind {
    CachedAdd,
    Item,
    List,
    Other,
}

fn rejection<T>(bytes: &[u8], status: u16, kind: RequestKind) -> Reply<Option<T>> {
    #[derive(Deserialize)]
    struct Rejection {
        success: Option<bool>,
        error: String,
    }
    // Error data need not have the type of a successful reply. For HTTP
    // 200 require an explicit failure before interpreting any error code.
    let code = serde_json::from_slice::<Rejection>(bytes)
        .ok()
        .filter(|reply| reply.success == Some(false) || (status != 200 && reply.success.is_none()));
    // Padding around a refusal must not turn a 404 into a pending lookup.
    match code.as_ref().map(|reply| reply.error.trim()) {
        // Only a rejected Cached only add can promise nothing was added
        // and offer the queue's reviewed switch to Fetch and download.
        Some("DOWNLOAD_NOT_CACHED") if matches!(kind, RequestKind::CachedAdd) => Err(NOT_CACHED),
        Some("DOWNLOAD_NOT_CACHED") => Err(NOT_READY),
        Some("DOWNLOAD_TOO_LARGE") => Err("This pack exceeds your TorBox plan limit."),
        // A newly accepted pack can briefly be missing. An explicit
        // DOWNLOAD_NOT_CACHED rejection above must still stop the fetch.
        _ if status == 404 && matches!(kind, RequestKind::Item | RequestKind::List) => Ok(None),
        _ if status == 404 => Err(NOT_READY),
        _ if status == 400 => Err("TorBox rejected this torrent."),
        _ => Err(INVALID),
    }
}

// A newly accepted torrent may have a successful but empty lookup before
// it becomes visible. Only an item lookup treats that as pending.
fn decode_data<T: DeserializeOwned>(
    result: Result<Response<Body>, ureq::Error>,
    kind: RequestKind,
) -> Reply<Option<T>> {
    let mut response = result.map_err(|_| NETWORK)?;
    let status = response.status().as_u16();
    match status {
        200 => {}
        400 | 404 => {
            // A failed read can hide an explicit rejection. Only a readable
            // 404 may signal that a newly added torrent is still pending.
            let bytes = response
                .body_mut()
                .with_config()
                .limit(16 * 1024)
                .read_to_vec()
                .map_err(|_| INVALID)?;
            return rejection(&bytes, status, kind);
        }
        401 => return Err(BAD_KEY),
        403 => return Err("Check your TorBox plan and permissions."),
        429 => return Err(BUSY),
        500..=599 => return Err(OFFLINE),
        _ => return Err(INVALID),
    }
    // A cached pack can contain thousands of files. Deserialize only the
    // fields needed for matching, with a hard upper bound on response bytes.
    let bytes = response
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| INVALID)?;
    match serde_json::from_slice::<Envelope<T>>(&bytes) {
        Ok(reply) if reply.success => {
            if reply.data.is_none() && !matches!(kind, RequestKind::Item) {
                return Err(INVALID);
            }
            Ok(reply.data)
        }
        _ => rejection(&bytes, status, kind),
    }
}

// Reject the same bearer in any URL component, including percent-encoded
// path bytes or query parameter names. A separate GET with no Authorization
// header is still credentialed if its request target contains the API key.
fn contains_bearer(input: &str, key: &str) -> bool {
    if input.contains(key) {
        return true;
    }
    if !input.contains('%') {
        return false;
    }
    let mut remaining = input.as_bytes();
    let mut decoded = Vec::with_capacity(remaining.len());
    while let Some((&byte, rest)) = remaining.split_first() {
        if let [b'%', hi, lo, tail @ ..] = remaining {
            if let (Some(hi), Some(lo)) = ((*hi as char).to_digit(16), (*lo as char).to_digit(16)) {
                decoded.push((16 * hi + lo) as u8);
                remaining = tail;
                continue;
            }
        }
        decoded.push(byte);
        remaining = rest;
    }
    decoded
        .windows(key.len())
        .any(|part| part == key.as_bytes())
}

// requestdl uses only the torrent and file IDs. Count each namespace
// before filtering rows by readiness, hash or member safety.
fn unique_ids(ids: impl ExactSizeIterator<Item = u64>) -> HashMap<u64, bool> {
    let mut unique = HashMap::with_capacity(ids.len());
    for id in ids {
        unique
            .entry(id)
            .and_modify(|only| *only = false)
            .or_insert(true);
    }
    unique
}

struct Client<'a> {
    key: &'a str,
    http: Agent,
}

impl<'a> Client<'a> {
    fn new(key: &'a str) -> Reply<Self> {
        if !(8..=512).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(BAD_KEY);
        }
        // Credentials go only to this API. A CDN receives a separate unauthenticated GET.
        let http = Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_global(Some(Duration::from_secs(35)))
            .build()
            .into();
        Ok(Self { key, http })
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.key)
    }

    fn verify(&self) -> Reply<()> {
        #[derive(Deserialize)]
        struct Account {
            #[serde(rename = "id")]
            _id: u64,
        }
        let _: Account = decode(
            self.http
                .get(format!("{API}/user/me"))
                .header("Authorization", self.bearer())
                .call(),
        )?;
        Ok(())
    }

    fn recent(&self) -> Reply<Option<Vec<Torrent>>> {
        decode_data(
            self.http
                .get(format!("{API}/torrents/mylist"))
                .header("Authorization", self.bearer())
                .query("limit", "100")
                .query("bypass_cache", "true")
                .call(),
            RequestKind::List,
        )
    }

    fn files(&self) -> Reply<Vec<CloudFile>> {
        let list = self.recent()?.ok_or(NOT_READY)?;
        let torrents = unique_ids(list.iter().map(|t| t.id));
        let mut files = Vec::new();
        for torrent in list {
            if !torrents[&torrent.id] {
                continue;
            }
            let members = torrent.ready_files();
            let unique = unique_ids(members.iter().map(|m| m.id));
            for member in members {
                if !unique[&member.id] || !member.usable() {
                    continue;
                }
                if let Some(name) = member.filename() {
                    files.push(CloudFile {
                        name: name.to_owned(),
                        size: member.size,
                        torrent: torrent.id,
                        file: member.id,
                    });
                    if files.len() == 250 {
                        return Ok(files);
                    }
                }
            }
        }
        Ok(files)
    }

    fn item(&self, id: u64, cancelled: &dyn Fn() -> bool) -> Reply<Option<Torrent>> {
        if cancelled() {
            return Err("Paused");
        }
        let item: Option<Torrent> = decode_data(
            self.http
                .get(format!("{API}/torrents/myitem"))
                .header("Authorization", self.bearer())
                .query("id", id.to_string())
                .query("bypass_cache", "true")
                .call(),
            RequestKind::Item,
        )?;
        if item.as_ref().is_some_and(|item| item.id != id) {
            return Err(INVALID);
        }
        Ok(item)
    }

    fn add(&self, hash: &str, cached_only: bool, cancelled: &dyn Fn() -> bool) -> Reply<Added> {
        // Only a fixed-size hex hash ever enters the multipart body. Never
        // forward an arbitrary magnet, tracker, URL or filename from a catalog.
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid catalog torrent hash.");
        }
        const BOUNDARY: &str = "----Romgi3DsTorBox";
        let magnet = format!("magnet:?xt=urn:btih:{hash}");
        let mut body = String::new();
        for (field, value) in [
            ("magnet", magnet.as_str()),
            ("add_only_if_cached", "true"),
            ("allow_zip", "false"),
            ("seed", "3"),
            ("details", "true"),
        ] {
            if field == "add_only_if_cached" && !cached_only {
                continue;
            }
            body.push_str(&format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n"
            ));
        }
        body.push_str(&format!("--{BOUNDARY}--\r\n"));
        if cancelled() {
            return Err("Paused");
        }
        let add: Added = decode_data(
            self.http
                .post(format!("{API}/torrents/createtorrent"))
                .header("Authorization", self.bearer())
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .send(body.as_bytes()),
            if cached_only {
                RequestKind::CachedAdd
            } else {
                RequestKind::Other
            },
        )?
        .ok_or(INVALID)?;
        if add
            .hash
            .as_ref()
            .is_some_and(|h| !h.eq_ignore_ascii_case(hash))
        {
            return Err(INVALID);
        }
        Ok(add)
    }

    fn cached(&self, hash: &str, cancelled: &dyn Fn() -> bool) -> Reply<Torrent> {
        let add = self.add(hash, true, cancelled)?;
        let id = add.torrent_id.ok_or(INVALID)?;
        let torrent = match add.details {
            Some(item) => item,
            None => self.item(id, cancelled)?.ok_or(NOT_READY)?,
        };
        if add.hash.is_none() || torrent.id != id || !torrent.hash.eq_ignore_ascii_case(hash) {
            return Err(INVALID);
        }
        Ok(torrent)
    }

    // Submit once per attempt. A new pack may not yet be listed, and some
    // create replies have no ID. Pin the ID after a unique exact hash match.
    fn fetch(
        &self,
        hash: &str,
        path: &str,
        size: u64,
        cancelled: &dyn Fn() -> bool,
        wait: impl FnMut(Duration, u8) -> Reply<()>,
    ) -> Reply<String> {
        self.fetch_with_clock(hash, path, size, cancelled, wait, Instant::now)
    }

    fn fetch_with_clock(
        &self,
        hash: &str,
        path: &str,
        size: u64,
        cancelled: &dyn Fn() -> bool,
        mut wait: impl FnMut(Duration, u8) -> Reply<()>,
        now: impl Fn() -> Instant,
    ) -> Reply<String> {
        let added = self.add(hash, false, cancelled)?;
        let mut id = added.torrent_id;
        let mut details = added.details;
        let mut best = 0.0_f64;
        let mut delay = Duration::from_secs(2);
        let timeout = Duration::from_secs(30 * 60);
        let mut deadline = now() + timeout;
        let remaining = |deadline: Instant| {
            deadline
                .checked_duration_since(now())
                .filter(|left| !left.is_zero())
                .ok_or(FETCH_TIMEOUT)
        };
        loop {
            if cancelled() {
                return Err("Paused");
            }
            // The previous wait may have spent the entire idle budget.
            // Don't let a new poll turn an expired attempt into a download.
            remaining(deadline)?;
            let reply = if let Some(item) = details.take() {
                Ok(Some(item))
            } else if let Some(id) = id {
                self.item(id, cancelled)
            } else {
                self.recent().and_then(|list| {
                    let Some(list) = list else { return Ok(None) };
                    let torrents = unique_ids(list.iter().map(|t| t.id));
                    let mut matches = list
                        .into_iter()
                        .filter(|t| t.hash.eq_ignore_ascii_case(hash));
                    let Some(item) = matches.next() else {
                        return Ok(None);
                    };
                    if matches.next().is_some() || !torrents[&item.id] {
                        return Err(NO_MATCH);
                    }
                    Ok(Some(item))
                })
            };
            // The lookup itself can exhaust the budget. A late reply cannot
            // restart the timer or authorize a download.
            if cancelled() {
                return Err("Paused");
            }
            remaining(deadline)?;
            match reply {
                Ok(Some(item)) => {
                    if id.is_some_and(|expected| item.id != expected)
                        || !item.hash.eq_ignore_ascii_case(hash)
                    {
                        return Err(INVALID);
                    }
                    id = Some(item.id);
                    if item.failed() {
                        return Err("TorBox could not fetch this pack. Check your account.");
                    }
                    if !item.ready_files().is_empty() {
                        let file = item.select(path, size)?;
                        remaining(deadline)?;
                        return self.request_link(item.id, file, cancelled);
                    }
                    if let Some(progress) = item.progress.filter(|p| *p > best && *p <= 1.) {
                        best = progress;
                        deadline = now() + timeout;
                    }
                }
                Ok(None) | Err(NETWORK | OFFLINE) => {}
                Err(BUSY) => delay = Duration::from_secs(30),
                Err(error) => return Err(error),
            }
            wait(delay.min(remaining(deadline)?), (best * 100.) as u8)?;
            delay = (delay * 2).min(Duration::from_secs(30));
        }
    }

    fn resolve(
        &self,
        target: &Target,
        size: u64,
        name: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Reply<String> {
        let (torrent, file) = match target {
            Target::Cloud {
                torrent,
                file,
                remote_name,
            } => {
                let expected = remote_name.as_deref().ok_or(LEGACY_CLOUD)?;
                if expected != name || valid_cloud_name(expected).is_none() {
                    return Err(NO_MATCH);
                }
                // A paused job can outlive the account listing that created it.
                let item = self.item(*torrent, cancelled)?.ok_or(NOT_READY)?;
                if item.check_member(*file, size)?.filename() != Some(expected) {
                    return Err(NO_MATCH);
                }
                (*torrent, *file)
            }
            Target::Catalog { hash, path } => {
                let item = self.cached(hash, cancelled)?;
                (item.id, item.select(path, size)?)
            }
        };
        self.request_link(torrent, file, cancelled)
    }

    fn request_link(&self, torrent: u64, file: u64, cancelled: &dyn Fn() -> bool) -> Reply<String> {
        // TorBox requires token in the query for requestdl only. Explicitly
        // request JSON so the queue can never forward a credentialed request.
        if cancelled() {
            return Err("Paused");
        }
        let link: String = decode(
            self.http
                .get(format!("{API}/torrents/requestdl"))
                .query("token", self.key)
                .query("torrent_id", torrent.to_string())
                .query("file_id", file.to_string())
                .query("redirect", "false")
                .call(),
        )?;
        self.cdn_url(link)
    }

    fn cdn_url(&self, link: String) -> Reply<String> {
        let url = https(&link).ok_or(INVALID)?;
        if url
            .host_str()
            .is_some_and(|host| host.trim_end_matches('.') == "api.torbox.app")
            || contains_bearer(&link, self.key)
            || contains_bearer(url.as_str(), self.key)
            || url
                .query_pairs()
                .any(|(name, value)| name.contains(self.key) || value.contains(self.key))
        {
            return Err(INVALID);
        }
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use ureq::{http::Request, middleware::MiddlewareNext, SendBody};

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const KEY: &str = "test-key-not-real";
    const LINK: &str = "https://cdn.example.org/file?expires=123";

    fn response(status: u16, value: Value) -> Result<Response<Body>, ureq::Error> {
        Ok(Response::builder()
            .status(status)
            .body(Body::builder().data(value.to_string()))
            .unwrap())
    }

    fn pack() -> Value {
        json!({
            "id": 13, "hash": HASH, "download_present": true, "download_finished": true,
            "files": [
                {"id": 7, "name": "Pack/en/sample.zip", "size": 6},
                {"id": 0, "name": "Pack/fr/sample.zip", "size": 6},
                {"id": 2, "name": "Pack/other.zip", "size": 12, "infected": true},
                {"id": 5, "name": "Pack/readme.txt", "size": 12},
                {"id": 9, "name": "Pack/pack.zip", "size": 24, "zipped": true}
            ]
        })
    }

    // This middleware intercepts every request before DNS or the network.
    fn mock(req: Request<SendBody>, _: MiddlewareNext) -> Result<Response<Body>, ureq::Error> {
        assert_eq!(req.uri().host(), Some("api.torbox.app"));
        assert_eq!(req.uri().scheme_str(), Some("https"));
        if req.uri().path() != "/v1/api/torrents/requestdl" {
            assert_eq!(req.headers()["Authorization"], format!("Bearer {KEY}"));
            assert!(!req.uri().to_string().contains(KEY));
        }
        let data = match req.uri().path() {
            "/v1/api/user/me" => json!({"id": 44}),
            "/v1/api/torrents/mylist" => json!([
                {"id": 12, "hash": HASH, "download_present": false, "files": null},
                pack()
            ]),
            "/v1/api/torrents/createtorrent" => {
                assert_eq!(req.method(), "POST");
                let body = std::io::read_to_string(req.into_body().into_reader()).unwrap();
                assert!(body.contains(&format!("magnet:?xt=urn:btih:{HASH}\r\n")));
                assert!(body.contains("name=\"add_only_if_cached\"\r\n\r\ntrue\r\n"));
                assert!(body.contains("name=\"allow_zip\"\r\n\r\nfalse\r\n"));
                assert!(!body.contains("as_queued") && !body.contains(KEY));
                json!({"hash": HASH, "torrent_id": 13})
            }
            "/v1/api/torrents/myitem" => {
                assert!(req.uri().query().unwrap().starts_with("id=13&"));
                pack()
            }
            "/v1/api/torrents/requestdl" => {
                assert!(!req.headers().contains_key("Authorization"));
                let query = req.uri().query().unwrap();
                assert_eq!(
                    query,
                    format!("token={KEY}&torrent_id=13&file_id=0&redirect=false")
                );
                json!(LINK)
            }
            _ => panic!("Unexpected TorBox endpoint"),
        };
        response(200, json!({"success": true, "data": data}))
    }

    fn pending_client(mode: &'static str) -> Client<'static> {
        let http = Agent::config_builder()
            .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                let data = match req.uri().path() {
                    "/v1/api/torrents/createtorrent" => json!({"hash": HASH}),
                    "/v1/api/torrents/mylist" => {
                        let mut item = pack();
                        item["download_finished"] = json!(false);
                        if mode == "reused-id" {
                            item["hash"] = json!("f".repeat(40));
                            json!([item, pack()])
                        } else if mode == "ambiguous" {
                            item["id"] = json!(14);
                            json!([item, pack()])
                        } else {
                            json!([item])
                        }
                    }
                    "/v1/api/torrents/myitem" => match mode {
                        "cancel" => panic!("a cancelled transfer must stop polling"),
                        "timeout" => return response(503, json!({})),
                        "wrong" => {
                            let mut item = pack();
                            item["hash"] = json!("f".repeat(40));
                            item
                        }
                        "auth" => return response(401, json!({})),
                        "failed" => {
                            let mut item = pack();
                            item["download_state"] = json!("Failed");
                            item
                        }
                        _ => return mock(req, next),
                    },
                    "/v1/api/torrents/requestdl" if mode == "ready" => return mock(req, next),
                    _ => panic!("unexpected request"),
                };
                response(200, json!({"success":true,"data":data}))
            })
            .build()
            .into();
        Client { key: KEY, http }
    }

    #[test]
    fn uncached_requires_one_hash_match_and_keeps_checking_identity() {
        for (mode, expected) in [
            ("ready", Ok(LINK.into())),
            ("ambiguous", Err(NO_MATCH)),
            ("reused-id", Err(NO_MATCH)),
            ("wrong", Err(INVALID)),
            ("auth", Err(BAD_KEY)),
            (
                "failed",
                Err("TorBox could not fetch this pack. Check your account."),
            ),
        ] {
            let client = pending_client(mode);
            assert_eq!(
                client.fetch(HASH, "fr/sample.zip", 6, &|| false, |_, _| Ok(())),
                expected
            );
        }
        let client = pending_client("wrong");
        assert_eq!(
            client.fetch(HASH, "fr/sample.zip", 6, &|| true, |_, _| panic!()),
            Err("Paused")
        );
    }

    #[test]
    fn uncached_wait_stops_on_cancel_or_stall_without_a_link() {
        let stopped = std::cell::Cell::new(false);
        let result =
            pending_client("cancel").fetch(HASH, "fr/sample.zip", 6, &|| stopped.get(), |_, _| {
                stopped.set(true);
                Ok(())
            });
        assert_eq!(result, Err("Paused"));
        let start = Instant::now();
        let elapsed = std::cell::Cell::new(Duration::ZERO);
        let result = pending_client("timeout").fetch_with_clock(
            HASH,
            "fr/sample.zip",
            6,
            &|| false,
            |delay, _| {
                assert!(delay.as_secs() <= 30);
                elapsed.set(elapsed.get() + delay);
                Ok(())
            },
            || start + elapsed.get(),
        );
        assert!(result.unwrap_err().contains("30 minutes"));
        assert_eq!(elapsed.get(), Duration::from_secs(1800));
    }

    #[test]
    fn uncached_timeout_stops_before_a_late_poll_can_issue_a_link() {
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };
        let elapsed = Arc::new(AtomicU64::new(0));
        let clock = elapsed.clone();
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                    match req.uri().path() {
                        "/v1/api/torrents/createtorrent" => response(
                            200,
                            json!({"success": true, "data": {"hash": HASH, "torrent_id": 13}}),
                        ),
                        "/v1/api/torrents/myitem" if clock.load(Ordering::SeqCst) < 1800 => {
                            response(200, json!({"success": true, "data": null}))
                        }
                        _ => mock(req, next),
                    }
                })
                .build()
                .into(),
        };
        let start = Instant::now();
        let result = client.fetch_with_clock(
            HASH,
            "fr/sample.zip",
            6,
            &|| false,
            |delay, _| {
                elapsed.fetch_add(delay.as_secs(), Ordering::SeqCst);
                Ok(())
            },
            || start + Duration::from_secs(elapsed.load(Ordering::SeqCst)),
        );
        assert_eq!(elapsed.load(Ordering::SeqCst), 1800);
        assert_eq!(
            result,
            Err("TorBox made no progress for 30 minutes. Try Resume later.")
        );
    }

    #[test]
    fn uncached_deadline_applies_to_in_flight_lookups() {
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };
        let timeout = Err("TorBox made no progress for 30 minutes. Try Resume later.");
        for (latency, expected) in [(29, Ok(LINK.into())), (30, timeout.clone()), (31, timeout)] {
            let elapsed = Arc::new(AtomicU64::new(0));
            let clock = elapsed.clone();
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                        match req.uri().path() {
                            "/v1/api/torrents/createtorrent" => response(
                                200,
                                json!({"success": true, "data": {"hash": HASH, "torrent_id": 13}}),
                            ),
                            "/v1/api/torrents/myitem" => {
                                if clock.load(Ordering::SeqCst) < 1770 {
                                    return response(200, json!({"success": true, "data": null}));
                                }
                                assert_eq!(clock.fetch_add(latency, Ordering::SeqCst), 1770);
                                mock(req, next)
                            }
                            "/v1/api/torrents/requestdl" => {
                                assert!(clock.load(Ordering::SeqCst) < 1800, "late requestdl");
                                mock(req, next)
                            }
                            _ => panic!("unexpected request"),
                        }
                    })
                    .build()
                    .into(),
            };
            let start = Instant::now();
            let result = client.fetch_with_clock(
                HASH,
                "fr/sample.zip",
                6,
                &|| false,
                |delay, _| {
                    elapsed.fetch_add(delay.as_secs(), Ordering::SeqCst);
                    Ok(())
                },
                || start + Duration::from_secs(elapsed.load(Ordering::SeqCst)),
            );
            assert_eq!(result, expected, "lookup took {latency}s");
        }
    }

    #[test]
    fn uncached_lookup_rejection_stops_without_another_poll() {
        for id in [Some(13), None] {
            let endpoint = if id.is_some() { "/myitem" } else { "/mylist" };
            for status in [200, 400, 404] {
                let client = Client {
                    key: KEY,
                    http: Agent::config_builder()
                        .middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
                            let path = req.uri().path();
                            if path.ends_with("/createtorrent") {
                                return response(
                                    200,
                                    json!({"success":true,"data":{"hash":HASH,"torrent_id":id}}),
                                );
                            }
                            assert!(path.ends_with(endpoint));
                            response(
                                status,
                                json!({"success":false,"error":"DOWNLOAD_NOT_CACHED","data":[]}),
                            )
                        })
                        .build()
                        .into(),
                };
                let mut waits = 0;
                let result = client.fetch(HASH, "fr/sample.zip", 6, &|| false, |_, _| {
                    waits += 1;
                    Ok(())
                });
                assert_eq!((result, waits), (Err(NOT_READY), 0), "{id:?} {status}");
            }
        }
    }

    #[test]
    fn uncached_padded_rejection_stops_after_a_plain_404() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        for id in [Some(13), None] {
            let polls = AtomicUsize::new(0);
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                        let path = req.uri().path();
                        if path.ends_with("/createtorrent") {
                            return response(
                                200,
                                json!({"success": true, "data": {"hash": HASH, "torrent_id": id}}),
                            );
                        }
                        if path.ends_with("/requestdl") {
                            return mock(req, next);
                        }
                        assert!(path.ends_with(if id.is_some() { "/myitem" } else { "/mylist" }));
                        match polls.fetch_add(1, Ordering::SeqCst) {
                            0 => response(404, json!({"success": false})),
                            1 => response(
                                404,
                                json!({"success": false, "error": " \tDOWNLOAD_NOT_CACHED\r\n"}),
                            ),
                            2 if id.is_none() => {
                                response(200, json!({"success": true, "data": [pack()]}))
                            }
                            2 => mock(req, next),
                            _ => panic!("unexpected poll"),
                        }
                    })
                    .build()
                    .into(),
            };
            let mut waits = vec![];
            let result = client.fetch(HASH, "fr/sample.zip", 6, &|| false, |delay, _| {
                waits.push(delay.as_secs());
                Ok(())
            });
            assert_eq!((result, waits), (Err(NOT_READY), vec![2]), "{id:?}");
        }
    }

    #[test]
    fn uncached_oversized_rejection_is_not_a_pending_lookup() {
        for id in [Some(13), None] {
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
                        let path = req.uri().path();
                        if path.ends_with("/createtorrent") {
                            return response(
                                200,
                                json!({"success":true,"data":{"hash":HASH,"torrent_id":id}}),
                            );
                        }
                        assert!(path.ends_with(if id.is_some() { "/myitem" } else { "/mylist" }));
                        response(
                            404,
                            json!({"success":false,"error":"DOWNLOAD_NOT_CACHED",
                                   "detail":"x".repeat(16 * 1024)}),
                        )
                    })
                    .build()
                    .into(),
            };
            let result = client.fetch(HASH, "fr/sample.zip", 6, &|| false, |_, _| {
                panic!("an unreadable rejection must stop polling")
            });
            assert_eq!(result, Err(INVALID));
        }
    }

    #[test]
    fn uncached_list_waits_for_visibility_before_matching() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = AtomicUsize::new(0);
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                    let data = match count.fetch_add(1, Ordering::SeqCst) {
                        0 => {
                            assert!(req.uri().path().ends_with("/createtorrent"));
                            json!({"hash": HASH})
                        }
                        step @ 1..=3 => {
                            assert!(req.uri().path().ends_with("/mylist"));
                            match step {
                                1 => return response(404, json!({"success": false})),
                                2 => json!([]),
                                _ => json!([pack()]),
                            }
                        }
                        4 => {
                            assert!(req.uri().path().ends_with("/requestdl"));
                            return mock(req, next);
                        }
                        _ => panic!("duplicate request"),
                    };
                    response(200, json!({"success": true, "data": data}))
                })
                .build()
                .into(),
        };
        let mut waits = vec![];
        let result = client.fetch(HASH, "fr/sample.zip", 6, &|| false, |delay, _| {
            waits.push(delay.as_secs());
            Ok(())
        });
        assert_eq!(result, Ok(LINK.into()));
        assert_eq!(waits, [2, 4]);
    }

    #[test]
    fn uncached_pack_waits_for_both_flags_before_requesting_the_exact_member() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = AtomicUsize::new(0);
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                    let step = count.fetch_add(1, Ordering::SeqCst);
                    let data = match step {
                        0 => {
                            assert!(req.uri().path().ends_with("/createtorrent"));
                            let body =
                                std::io::read_to_string(req.into_body().into_reader()).unwrap();
                            if body.contains("add_only_if_cached") {
                                return response(
                                    404,
                                    json!({"success":false,"error":"DOWNLOAD_NOT_CACHED"}),
                                );
                            }
                            assert!(body.contains(&format!("magnet:?xt=urn:btih:{HASH}\r\n")));
                            assert!(body.contains("name=\"allow_zip\"\r\n\r\nfalse"));
                            json!({"hash":HASH,"torrent_id":13})
                        }
                        1 => {
                            assert!(req.uri().path().ends_with("/myitem"));
                            return response(404, json!({"success":false}));
                        }
                        2 | 3 => {
                            assert!(req.uri().path().ends_with("/myitem"));
                            let mut pack = pack();
                            pack["download_present"] = json!(step == 3);
                            pack["download_finished"] = json!(step == 2);
                            pack["progress"] = json!(0.25);
                            pack
                        }
                        4 => Value::Null,
                        5 => return response(429, json!({"success": false})),
                        6 | 7 => return mock(req, next),
                        _ => panic!("duplicate request"),
                    };
                    response(200, json!({"success":true,"data":data}))
                })
                .build()
                .into(),
        };
        let mut polls = vec![];
        assert_eq!(
            client.fetch(HASH, "fr/sample.zip", 6, &|| false, |delay, progress| {
                polls.push((delay.as_secs(), progress));
                Ok(())
            }),
            Ok(LINK.into())
        );
        assert_eq!(polls, [(2, 0), (4, 25), (8, 25), (16, 25), (30, 25)]);
    }

    #[test]
    fn legacy_cloud_name_cannot_be_an_exact_identity() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        // Old jobs persisted only the ID pair and a sanitized local leaf.
        // For example, sample!.zip could become sample.zip; after a rename
        // to the literal sanitized leaf even an exact comparison is unsafe.
        let legacy: Target = serde_json::from_value(json!({
            "Cloud":{"torrent": 13, "file": 0}
        }))
        .unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    mock(req, next)
                })
                .build()
                .into(),
        };
        assert_eq!(
            client.resolve(&legacy, 6, "sample.zip", &|| false),
            Err("Old TorBox selection. Refresh My files and select again.")
        );
        assert_eq!(requests.load(Ordering::SeqCst), 0);

        let fresh: Target = serde_json::from_value(json!({
            "Cloud":{"torrent":13,"file":0,"remote_name":"sample.zip"}
        }))
        .unwrap();
        assert_eq!(
            client.resolve(&fresh, 6, "sample.zip", &|| false),
            Ok(LINK.into())
        );
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        assert_eq!(
            client.resolve(&fresh, 6, "renamed.zip", &|| false),
            Err(NO_MATCH)
        );
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn cloud_list_hides_reused_torrent_ids_before_filtering_readiness() {
        let http = Agent::config_builder()
            .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                assert_eq!(req.uri().path(), "/v1/api/torrents/mylist");
                let mut other = pack();
                other["id"] = json!(14);
                let conflict = json!({
                    "id": 13, "hash": "f".repeat(40), "download_present": false
                });
                response(
                    200,
                    json!({"success": true, "data": [pack(), other, conflict]}),
                )
            })
            .build()
            .into();
        let files = Client { key: KEY, http }.files().unwrap();
        let ids: Vec<_> = files.iter().map(|f| (f.torrent, f.file)).collect();
        assert_eq!(ids, [(14, 7), (14, 0)]);
    }

    #[test]
    fn cloud_list_hides_ambiguous_ids_even_when_one_copy_is_unsafe() {
        let http = Agent::config_builder()
            .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                assert_eq!(req.uri().path(), "/v1/api/torrents/mylist");
                let mut other = pack();
                other["id"] = json!(14);
                other["files"] = json!([
                    {"id": 7, "name": "a.zip", "size": 6},
                    {"id": 7, "name": "b.zip", "size": 6},
                    {"id": 0, "name": "bad.zip", "size": 6, "infected": true},
                    {"id": 0, "name": "c.zip", "size": 6},
                    {"id": 8, "name": "keep.zip", "size": 6}
                ]);
                response(200, json!({"success": true, "data": [other, pack()]}))
            })
            .build()
            .into();
        let files = Client { key: KEY, http }.files().unwrap();
        let ids: Vec<_> = files.iter().map(|f| (f.torrent, f.file)).collect();
        assert_eq!(ids, [(14, 8), (13, 7), (13, 0)]);
    }

    #[test]
    fn verify_list_and_download_only_ready_files() {
        let client = Client {
            key: KEY,
            http: Agent::config_builder().middleware(mock).build().into(),
        };
        client.verify().unwrap();
        let cloud = client.files().unwrap();
        assert_eq!(cloud.len(), 2);
        let item = &cloud[1];
        assert_eq!(item.name, "sample.zip");
        let target = Target::Cloud {
            torrent: item.torrent,
            file: item.file,
            remote_name: Some(item.name.clone()),
        };
        assert_eq!(
            client.resolve(&target, item.size, &item.name, &|| false),
            Ok(LINK.into())
        );
        let target = Target::Catalog {
            hash: HASH.into(),
            path: "fr/sample.zip".into(),
        };
        assert_eq!(
            client.resolve(&target, 6, "sample.zip", &|| false),
            Ok(LINK.into())
        );
        assert!(client.cached("xyz&tr=bad", &|| false).is_err());
    }

    #[test]
    fn cancellation_between_requests_skips_followup_and_link_generation() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        for target in [
            Target::Catalog {
                hash: HASH.into(),
                path: "fr/sample.zip".into(),
            },
            Target::Cloud {
                torrent: 13,
                file: 0,
                remote_name: Some("sample.zip".into()),
            },
        ] {
            let requests = Arc::new(AtomicUsize::new(0));
            let counter = requests.clone();
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                        assert_eq!(counter.fetch_add(1, Ordering::SeqCst), 0);
                        mock(req, next)
                    })
                    .build()
                    .into(),
            };
            assert_eq!(
                client.resolve(&target, 6, "sample.zip", &|| true),
                Err("Paused")
            );
            assert_eq!(requests.load(Ordering::SeqCst), 0);
            assert_eq!(
                client.resolve(&target, 6, "sample.zip", &|| requests
                    .load(Ordering::SeqCst)
                    != 0),
                Err("Paused")
            );
            assert_eq!(requests.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn cloud_retry_rechecks_member_before_issuing_a_download_link() {
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                    assert_eq!(req.uri().path(), "/v1/api/torrents/myitem");
                    assert_eq!(req.uri().query(), Some("id=13&bypass_cache=true"));
                    assert_eq!(req.headers()["Authorization"], format!("Bearer {KEY}"));
                    response(200, json!({"success": true, "data": pack()}))
                })
                .build()
                .into(),
        };
        let renamed = Target::Cloud {
            torrent: 13,
            file: 0,
            remote_name: Some("previous.zip".into()),
        };
        assert_eq!(
            client.resolve(&renamed, 6, "previous.zip", &|| false),
            Err(NO_MATCH)
        );
        for (file, size, error) in [
            (0, 7, NO_MATCH),   // changed size
            (2, 12, NO_MATCH),  // infected
            (9, 24, NO_MATCH),  // archive assembled by TorBox
            (11, 6, NOT_READY), // removed
        ] {
            let target = Target::Cloud {
                torrent: 13,
                file,
                remote_name: Some("sample.zip".into()),
            };
            assert_eq!(
                client.resolve(&target, size, "sample.zip", &|| false),
                Err(error)
            );
        }
    }

    #[test]
    fn cloud_retry_rejects_renames_hidden_by_local_filename_sanitization() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let links = Arc::new(AtomicUsize::new(0));
        let counter = links.clone();
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
                    let mut item = pack();
                    let data = match req.uri().path() {
                        "/v1/api/torrents/mylist" => {
                            item["files"][1]["name"] = json!("Pack/fr/sample!.zip");
                            json!([item])
                        }
                        "/v1/api/torrents/myitem" => {
                            assert_eq!(req.uri().query(), Some("id=13&bypass_cache=true"));
                            item["files"][1]["name"] = json!("Pack/fr/sample?.zip");
                            item
                        }
                        "/v1/api/torrents/requestdl" => {
                            counter.fetch_add(1, Ordering::SeqCst);
                            json!(LINK)
                        }
                        _ => panic!("Unexpected TorBox endpoint"),
                    };
                    response(200, json!({"success": true, "data": data}))
                })
                .build()
                .into(),
        };
        let files = client.files().unwrap();
        let item = files.iter().find(|f| f.file == 0).unwrap();
        let target = Target::Cloud {
            torrent: item.torrent,
            file: item.file,
            remote_name: Some(item.name.clone()),
        };
        assert_eq!(
            client.resolve(&target, item.size, &item.name, &|| false),
            Err(NO_MATCH)
        );
        assert_eq!(links.load(Ordering::SeqCst), 0);
        assert_eq!(item.name, "sample!.zip");
        // A legacy job stored only the sanitized name; it must fail closed.
        let legacy = Target::Cloud {
            torrent: item.torrent,
            file: item.file,
            remote_name: None,
        };
        assert_eq!(
            client.resolve(&legacy, item.size, "sample.zip", &|| false),
            Err(LEGACY_CLOUD)
        );
        assert_eq!(links.load(Ordering::SeqCst), 0);
        // A freshly selected, unchanged exact name still resolves normally.
        let fresh = Target::Cloud {
            torrent: item.torrent,
            file: item.file,
            remote_name: Some("sample?.zip".into()),
        };
        assert_eq!(
            client.resolve(&fresh, item.size, "sample?.zip", &|| false),
            Ok(LINK.into())
        );
        assert_eq!(links.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn cloud_remote_leaf_is_bounded_and_display_safe() {
        let mut item: Torrent = serde_json::from_value(pack()).unwrap();
        let file = &mut item.files.as_mut().unwrap()[0];
        for unsafe_name in [
            "sample\n.zip".to_owned(),
            "sample\u{202e}.zip".to_owned(),
            "sample\u{2067}.zip".to_owned(),
            format!("sample{}.zip", "!".repeat(512)),
        ] {
            file.name = format!("Pack/{unsafe_name}");
            assert_eq!(file.filename(), None);
        }
        file.name = "Pack/fr/sample!.zip".into();
        assert_eq!(file.filename(), Some("sample!.zip"));
        file.name = "Pack\\fr\\sample?.zip".into();
        assert_eq!(file.filename(), Some("sample?.zip"));
    }

    #[test]
    fn member_ids_must_be_unique_and_ready_for_both_transfer_types() {
        let mut item: Torrent = serde_json::from_value(pack()).unwrap();
        item.files.as_mut().unwrap()[0].id = 0;
        assert_eq!(item.select("Pack/fr/sample.zip", 6), Err(NO_MATCH));
        assert_eq!(item.check_member(0, 6).err(), Some(NO_MATCH));
        item.download_finished = Some(false);
        assert_eq!(item.check_member(0, 6).err(), Some(NOT_READY));
        item.download_finished = None;
        assert_eq!(item.check_member(0, 6).err(), Some(NOT_READY));
    }

    #[test]
    fn match_by_path_and_size_or_fail_closed() {
        let item: Torrent = serde_json::from_value(pack()).unwrap();
        assert_eq!(item.select("sample.zip", 6), Err(NO_MATCH));
        assert_eq!(item.select("Pack/fr/sample.zip", 6), Ok(0));
        assert_eq!(item.select("en/sample.zip", 6), Ok(7));
        assert_eq!(item.select("en/sample.zip", 7), Err(NO_MATCH));
        assert_eq!(item.select("wrong/sample.zip", 6), Err(NO_MATCH));
        assert_eq!(item.select("other.zip", 12), Err(NO_MATCH));
        assert_eq!(item.select("pack.zip", 24), Err(NO_MATCH));
    }

    #[test]
    fn catalog_nested_backup_never_gets_a_cached_or_fetch_link() {
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                    assert_eq!(req.uri().path(), "/v1/api/torrents/createtorrent");
                    let mut item = pack();
                    item["files"] = json!([
                        {"id": 7, "name": "Pack/fr/sample.zip", "size": 7},
                        {"id": 8, "name": "Pack/backup/fr/sample.zip", "size": 6}
                    ]);
                    let data = json!({"hash": HASH, "torrent_id": 13, "details": item});
                    response(200, json!({"success": true, "data": data}))
                })
                .build()
                .into(),
        };
        let path = "fr/sample.zip";
        let target = Target::Catalog {
            hash: HASH.into(),
            path: path.into(),
        };
        assert_eq!(
            client.resolve(&target, 6, "sample.zip", &|| false),
            Err(NO_MATCH)
        );
        assert_eq!(
            client.fetch(HASH, path, 6, &|| false, |_, _| panic!()),
            Err(NO_MATCH)
        );
    }

    #[test]
    fn catalog_only_omits_one_shared_pack_root() {
        let mut item: Torrent = serde_json::from_value(pack()).unwrap();
        item.files.as_mut().unwrap()[1].name = "/Pack\\fr/sample.zip".into();
        assert_eq!(item.select("Pack/fr/sample.zip", 6), Ok(0));
        assert_eq!(item.select("fr/sample.zip", 6), Ok(0));
        assert_eq!(item.select("Other/Pack/fr/sample.zip", 6), Err(NO_MATCH));

        item.files.as_mut().unwrap()[2].name = "Other/ignored.zip".into();
        assert_eq!(item.select("Pack/fr/sample.zip", 6), Ok(0));
        assert_eq!(item.select("fr/sample.zip", 6), Err(NO_MATCH));
        item.files.as_mut().unwrap()[1].name = "sample.zip".into();
        assert_eq!(item.select("Pack/fr/sample.zip", 6), Err(NO_MATCH));
        assert_eq!(item.select("fr/sample.zip", 6), Err(NO_MATCH));
    }

    #[test]
    fn catalog_missing_or_unsafe_member_cannot_be_replaced_by_a_deeper_path() {
        let mut item: Torrent = serde_json::from_value(pack()).unwrap();
        item.files.as_mut().unwrap()[0].name = "Pack/backup/fr/sample.zip".into();
        item.files.as_mut().unwrap()[1].infected = Some(true);
        assert_eq!(item.select("fr/sample.zip", 6), Err(NO_MATCH));
        item.files.as_mut().unwrap().remove(1);
        assert_eq!(item.select("fr/sample.zip", 6), Err(NO_MATCH));
        assert_eq!(item.select("backup/fr/sample.zip", 6), Ok(7));
    }

    #[test]
    fn catalog_malformed_roots_do_not_authorize_path_shortening() {
        let mut item: Torrent = serde_json::from_value(pack()).unwrap();
        item.files.as_mut().unwrap().truncate(1);
        for root in [".", "..", " ", "C:", "bad\nroot", "//Pack", "Pack/"] {
            item.files.as_mut().unwrap()[0].name = format!("{root}/fr/sample.zip");
            assert_eq!(item.select("fr/sample.zip", 6), Err(NO_MATCH), "{root:?}");
        }
        item.files.as_mut().unwrap()[0].name = "Pack/fr/sample.zip".into();
        assert_eq!(item.select("fr/sample.zip", 6), Ok(7));
    }

    #[test]
    fn catalog_rejects_duplicate_identity_even_if_one_member_is_unsafe() {
        for flag in ["infected", "zipped"] {
            let mut item = pack();
            item["files"][0]["name"] = json!("Pack/fr/sample.zip");
            item["files"][0][flag] = json!(true);
            let item: Torrent = serde_json::from_value(item).unwrap();
            for path in ["Pack/fr/sample.zip", "fr/sample.zip"] {
                assert_eq!(item.select(path, 6), Err(NO_MATCH));
            }
        }
    }

    #[test]
    fn terminal_torrent_overrides_stale_ready_flags_on_all_paths() {
        for state in ["Failed", "ERROR", "dead", " Failed ", "\tERROR", "dead\r\n"] {
            let mut item = pack();
            item["download_state"] = json!(state);
            let item: Torrent = serde_json::from_value(item).unwrap();
            assert!(item.ready_files().is_empty());
            assert_eq!(item.check_member(0, 6).err(), Some(NOT_READY));
            assert_eq!(item.select("fr/sample.zip", 6), Err(NOT_READY));
        }
    }

    #[test]
    fn padded_failure_never_lists_a_file_or_requests_a_link() {
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                    let mut item = pack();
                    item["download_state"] = json!(" Failed ");
                    let data = match req.uri().path() {
                        "/v1/api/torrents/mylist" => json!([item]),
                        "/v1/api/torrents/createtorrent" => json!({"hash":HASH,"torrent_id":13}),
                        "/v1/api/torrents/myitem" => item,
                        _ => panic!("a failed pack must not reach requestdl"),
                    };
                    response(200, json!({"success":true,"data":data}))
                })
                .build()
                .into(),
        };
        assert!(client.files().unwrap().is_empty());
        let path = "fr/sample.zip";
        for target in [
            Target::Cloud {
                torrent: 13,
                file: 0,
                remote_name: Some("sample.zip".into()),
            },
            Target::Catalog {
                hash: HASH.into(),
                path: path.into(),
            },
        ] {
            assert_eq!(
                client.resolve(&target, 6, "sample.zip", &|| false),
                Err(NOT_READY)
            );
        }
        assert_eq!(
            client.fetch(HASH, path, 6, &|| false, |_, _| panic!("should not poll")),
            Err("TorBox could not fetch this pack. Check your account.")
        );
    }

    #[test]
    fn cached_only_recognizes_unsuccessful_cache_miss_envelopes_without_retry() {
        for (status, data) in [
            (200, json!(null)),
            (200, json!([])),
            (400, json!(null)),
            (404, json!(null)),
        ] {
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
                        assert_eq!(req.uri().path(), "/v1/api/torrents/createtorrent");
                        let body = std::io::read_to_string(req.into_body().into_reader()).unwrap();
                        assert!(body.contains("name=\"add_only_if_cached\"\r\n\r\ntrue\r\n"));
                        response(
                            status,
                            json!({
                                "success":false, "error":"DOWNLOAD_NOT_CACHED",
                                "data":data, "detail": KEY
                            }),
                        )
                    })
                    .build()
                    .into(),
            };
            assert_eq!(client.cached(HASH, &|| false).err(), Some(NOT_CACHED));
        }
    }

    #[test]
    fn only_a_cached_add_rejection_can_report_nothing_was_added() {
        let client = Client {
            key: KEY,
            http: Agent::config_builder()
                .middleware(|req: Request<SendBody>, _: MiddlewareNext| {
                    assert!(req.uri().path().ends_with("/createtorrent"));
                    response(
                        400,
                        json!({"success": false, "error": "DOWNLOAD_NOT_CACHED"}),
                    )
                })
                .build()
                .into(),
        };
        assert_eq!(
            client.fetch(HASH, "fr/sample.zip", 6, &|| false, |_, _| panic!()),
            Err(NOT_READY)
        );
        for endpoint in ["myitem", "requestdl"] {
            let client = Client {
                key: KEY,
                http: Agent::config_builder()
                    .middleware(move |req: Request<SendBody>, next: MiddlewareNext| {
                        if req.uri().path().ends_with(endpoint) {
                            return response(
                                404,
                                json!({"success": false, "error": "DOWNLOAD_NOT_CACHED"}),
                            );
                        }
                        mock(req, next)
                    })
                    .build()
                    .into(),
            };
            let target = Target::Catalog {
                hash: HASH.into(),
                path: "fr/sample.zip".into(),
            };
            assert_eq!(
                client.resolve(&target, 6, "sample.zip", &|| false),
                Err(NOT_READY)
            );
        }
    }

    #[test]
    fn errors_and_redirects_never_return_server_text() {
        for body in [
            json!({"success":true,"error":"DOWNLOAD_NOT_CACHED","data":[]}),
            json!({"error":"DOWNLOAD_NOT_CACHED","data":[]}),
            json!({"success":false,"error":" DOWNLOAD_NOT_CACHED_EXTRA ","data":[]}),
        ] {
            assert_eq!(
                decode_data::<Added>(response(200, body), RequestKind::CachedAdd).err(),
                Some(INVALID)
            );
        }
        for (status, code, message) in [
            (401, "BAD_TOKEN", BAD_KEY),
            (404, "DOWNLOAD_NOT_CACHED", NOT_READY),
            (429, "ACTIVE_LIMIT", BUSY),
            (307, "", INVALID),
            (200, "", INVALID),
        ] {
            let body = json!({"success":false, "error":code, "detail":KEY, "data":LINK});
            assert_eq!(decode::<String>(response(status, body)), Err(message));
        }
        assert!(verify("invalid\nkey").is_err());
        let client = Client::new(KEY).unwrap();
        assert_eq!(client.http.config().max_redirects(), 0);
        assert!(client.http.config().https_only());
    }

    #[test]
    fn requestdl_rejects_encoded_bearer_in_cdn_url() {
        // Every request is intercepted, including the download-link reply.
        // A successful resolve hands that URL to the standalone CDN GET.
        // It must not include the API credential even in percent-encoded form.
        for (link, allowed) in [
            ("https://cdn.example.org/file/test%2Dkey%2Dnot-real", false),
            (
                "https://cdn.example.org/file?test%2dkey%2dnot-real=ignored",
                false,
            ),
            (
                "https://cdn.example.org/file?token=%74est-key-not-real",
                false,
            ),
            ("https://api.torbox.app./v1/api/torrents/requestdl", false),
            (
                "https://cdn.example.org/file%20sample?token=other%2Dopaque",
                true,
            ),
            (LINK, true),
        ] {
            let http = Agent::config_builder()
                .middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
                    let data = match req.uri().path() {
                        "/v1/api/torrents/myitem" => pack(),
                        "/v1/api/torrents/requestdl" => {
                            assert_eq!(req.uri().query(), Some("token=test-key-not-real&torrent_id=13&file_id=0&redirect=false"));
                            json!(link)
                        }
                        _ => panic!("Unexpected TorBox endpoint"),
                    };
                    response(200, json!({"success": true, "data": data}))
                })
                .build()
                .into();
            let client = Client { key: KEY, http };
            let target = Target::Cloud {
                torrent: 13,
                file: 0,
                remote_name: Some("sample.zip".into()),
            };
            let expected = if allowed {
                Ok(link.into())
            } else {
                Err(INVALID)
            };
            assert_eq!(
                client.resolve(&target, 6, "sample.zip", &|| false),
                expected,
                "Synthetic requestdl reply: {link}"
            );
        }
    }

    #[test]
    fn rejects_permalinks_insecure_urls_and_echoed_credentials() {
        let client = Client::new(KEY).unwrap();
        for link in [
            "http://cdn.example.org/download",
            "https://user:pass@cdn.example.org/file",
            "https://api.torbox.app/v1/api/torrents/requestdl",
            "https://cdn.example.org/?token=test-key-not-real",
            "https://cdn.example.org/?token=test%2Dkey%2Dnot-real",
        ] {
            assert_eq!(client.cdn_url(link.into()), Err(INVALID));
        }
    }
}
