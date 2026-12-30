//! TorBox v1. Only a user-selected file reaches requestdl. The API key and the
//! resulting expiring CDN URL must never enter a Job, log or error message.
//! https://api-docs.torbox.app/docs/torrents
use super::{https, queue, Target};
use serde::{de::DeserializeOwned, Deserialize};
use std::time::Duration;
use ureq::{http::Response, Agent, Body};

const API: &str = "https://api.torbox.app/v1/api";
const BAD_KEY: &str = "Check your TorBox API key.";
const INVALID: &str = "Unexpected reply from TorBox.";
const NOT_READY: &str = "File unavailable on TorBox. Try again later.";
const NO_MATCH: &str = "No unique TorBox file matches this catalog entry.";
const NOT_CACHED: &str = "Not in the TorBox cache. Nothing was added.";
pub(super) const LEGACY_CLOUD: &str = "Old TorBox selection. Refresh My files and select again.";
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
    target: &Target,
    size: u64,
    name: &str,
    cancelled: impl Fn() -> bool,
) -> Reply<String> {
    Client::new(key)?.resolve(target, size, name, &cancelled)
}

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    data: Option<T>,
}

#[derive(Deserialize)]
struct Added {
    hash: String,
    torrent_id: u64,
    details: Option<Torrent>,
}

#[derive(Deserialize)]
struct Torrent {
    id: u64,
    hash: String,
    download_present: bool,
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
    fn ready_files(&self) -> &[Member] {
        if self.download_present && self.download_finished == Some(true) {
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
        // Some catalogs include the pack root, others leave it off. Never
        // select by array position or size alone, even for a single-file pack.
        let leaf = path.rsplit('/').next();
        let mut best = None;
        let mut rank = 0;
        let mut ambiguous = false;
        for file in files {
            if file.name.rsplit(['/', '\\']).next() != leaf {
                continue;
            }
            let name = file.name.replace('\\', "/");
            let name = name.trim_start_matches('/');
            let score = if name == path {
                2
            } else if suffix(name, path) || suffix(path, name) {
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
            if score == rank && file.usable() && file.size == size {
                ambiguous |= best.replace(file.id).is_some();
            }
        }
        let id = best.filter(|_| !ambiguous).ok_or(NO_MATCH)?;
        self.check_member(id, size)?;
        Ok(id)
    }
}

fn suffix(full: &str, path: &str) -> bool {
    full.strip_suffix(path).is_some_and(|s| s.ends_with('/'))
}

// Only show locally defined messages. Network errors, API detail strings and
// even the validation response can contain the URL or user credentials.
fn decode<T: DeserializeOwned>(result: Result<Response<Body>, ureq::Error>) -> Reply<T> {
    let mut response = result.map_err(|_| "Can't reach TorBox. Check your connection.")?;
    let status = response.status().as_u16();
    match status {
        200 => {}
        400 | 404 => {
            let code = response
                .body_mut()
                .with_config()
                .limit(16 * 1024)
                .read_to_vec()
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
            return Err(match code.as_ref().and_then(|v| v["error"].as_str()) {
                Some("DOWNLOAD_NOT_CACHED") => NOT_CACHED,
                Some("DOWNLOAD_TOO_LARGE") => "This pack exceeds your TorBox plan limit.",
                _ if status == 404 => NOT_READY,
                _ => "TorBox rejected this torrent.",
            });
        }
        401 => return Err(BAD_KEY),
        403 => return Err("Check your TorBox plan and permissions."),
        429 => return Err("TorBox limit reached. Try again later."),
        500..=599 => return Err("TorBox is unavailable. Try again later."),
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
    let reply: Envelope<T> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    reply.data.filter(|_| reply.success).ok_or(INVALID)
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

    fn files(&self) -> Reply<Vec<CloudFile>> {
        let list: Vec<Torrent> = decode(
            self.http
                .get(format!("{API}/torrents/mylist"))
                .header("Authorization", self.bearer())
                .query("limit", "100")
                .query("bypass_cache", "true")
                .call(),
        )?;
        let mut files = Vec::new();
        for torrent in list {
            let members = torrent.ready_files();
            // Count before filtering. Even a hidden member can make a
            // requestdl ID ambiguous. IDs are local to each torrent.
            let mut unique = std::collections::HashMap::with_capacity(members.len());
            for member in members {
                unique
                    .entry(member.id)
                    .and_modify(|only| *only = false)
                    .or_insert(true);
            }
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

    fn item(&self, id: u64, cancelled: &dyn Fn() -> bool) -> Reply<Torrent> {
        if cancelled() {
            return Err("Paused");
        }
        let item: Torrent = decode(
            self.http
                .get(format!("{API}/torrents/myitem"))
                .header("Authorization", self.bearer())
                .query("id", id.to_string())
                .query("bypass_cache", "true")
                .call(),
        )?;
        if item.id != id {
            return Err(INVALID);
        }
        Ok(item)
    }

    fn cached(&self, hash: &str, cancelled: &dyn Fn() -> bool) -> Reply<Torrent> {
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
            body.push_str(&format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n"
            ));
        }
        body.push_str(&format!("--{BOUNDARY}--\r\n"));
        if cancelled() {
            return Err("Paused");
        }
        let add: Added = decode(
            self.http
                .post(format!("{API}/torrents/createtorrent"))
                .header("Authorization", self.bearer())
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .send(body.as_bytes()),
        )?;
        if !add.hash.eq_ignore_ascii_case(hash) {
            return Err(INVALID);
        }
        let torrent = match add.details {
            Some(item) => item,
            None => self.item(add.torrent_id, cancelled)?,
        };
        if torrent.id != add.torrent_id || !torrent.hash.eq_ignore_ascii_case(hash) {
            return Err(INVALID);
        }
        Ok(torrent)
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
                let item = self.item(*torrent, cancelled)?;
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
    fn errors_and_redirects_never_return_server_text() {
        for (status, code, message) in [
            (401, "BAD_TOKEN", BAD_KEY),
            (404, "DOWNLOAD_NOT_CACHED", NOT_CACHED),
            (
                429,
                "ACTIVE_LIMIT",
                "TorBox limit reached. Try again later.",
            ),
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
