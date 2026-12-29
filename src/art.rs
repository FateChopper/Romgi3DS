//! A cover cache belongs to one renderer. Only egui texture registration and
//! lightweight lookups occur during layout. Workers never touch the GL context.
use egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader, Limits};
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, LazyLock, Mutex, OnceLock, Weak,
    },
    thread,
    time::{Duration, Instant},
};
use url::{Host, Url};

const BODY_LIMIT: u64 = 8 * 1024 * 1024;
const SIDE: u32 = 1024;
const CACHE_BYTES: usize = 96 * 1024 * 1024;
const RETRY: Duration = Duration::from_secs(60);

struct Cover {
    handle: Option<TextureHandle>,
    bytes: usize,
    used: u64,
    loaded: Instant,
}

type ResultItem = (Arc<str>, Option<Arc<ColorImage>>);

// Compare URL contents across panels, keeping each renderer's own request key
// for cancellation and completion. Only cover workers touch this registry.
type InFlight = HashMap<Arc<str>, Weak<Flight>>;
static FLIGHTS: LazyLock<Mutex<InFlight>> = LazyLock::new(Mutex::default);

struct Flight {
    url: Arc<str>,
    pixels: OnceLock<Option<Arc<ColorImage>>>,
}

impl Flight {
    fn join(url: &Arc<str>) -> Arc<Self> {
        let mut active = FLIGHTS.lock().unwrap();
        if let Some(other) = active.get(url).and_then(Weak::upgrade) {
            return other;
        }
        let job = Arc::new(Self {
            url: url.clone(),
            pixels: OnceLock::new(),
        });
        active.insert(url.clone(), Arc::downgrade(&job));
        job
    }

    fn load(&self, fetch: impl FnOnce() -> Option<ColorImage>) -> Option<Arc<ColorImage>> {
        // No registry lock during HTTP, decoding or waiting on this one URL.
        self.pixels.get_or_init(|| fetch().map(Arc::new)).clone()
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        // The last worker leaves before publishing to its bounded queue. A
        // new request could already have replaced our expired weak entry.
        let mut active = FLIGHTS.lock().unwrap();
        if active
            .get(&self.url)
            .is_some_and(|job| std::ptr::eq(job.as_ptr(), self))
        {
            active.remove(&self.url);
        }
    }
}

// Workers receive weak references so that scrolling past a queued cover can
// cancel it without locking the render thread or waiting for the network.
#[derive(Default)]
struct Pending {
    requested: HashMap<Arc<str>, u64>,
    full: bool,
}

impl Pending {
    fn begin_pass(&mut self, pass: u64) {
        self.full = false;
        // The current pass has not visited its rows yet. Keep requests from
        // the previous pass until we know which covers are still on screen.
        // A worker or its queued answer holds a second strong reference.
        // Reuse that in-flight fetch if the user scrolls back to the row.
        self.requested
            .retain(|key, seen| pass.saturating_sub(*seen) <= 1 || Arc::strong_count(key) > 1);
    }

    fn request(&mut self, jobs: &SyncSender<Weak<str>>, url: &str, pass: u64) {
        if let Some(seen) = self.requested.get_mut(url) {
            *seen = pass;
        } else if !self.full {
            let key: Arc<str> = Arc::from(url);
            if jobs.try_send(Arc::downgrade(&key)).is_ok() {
                self.requested.insert(key, pass);
            } else {
                // Avoid copying every other URL into an already full queue.
                self.full = true;
            }
        }
    }

    fn complete(&mut self, key: &Arc<str>, pass: u64) -> bool {
        // An answer from a previous renderer must never satisfy a newer job.
        self.requested
            .get_key_value(key)
            .is_some_and(|(current, _)| Arc::ptr_eq(current, key))
            && self
                .requested
                .remove(key)
                .is_some_and(|seen| pass.saturating_sub(seen) <= 1)
    }
}

pub struct Art {
    jobs: SyncSender<Weak<str>>,
    ready: Receiver<ResultItem>,
    pending: Pending,
    cache: HashMap<Arc<str>, Cover>,
    bytes: usize,
    owner: Option<Context>,
    pass: Option<u64>,
}

impl Art {
    pub fn new() -> Self {
        // Small queues limit memory and keep a quick page flip from generating
        // a long backlog. The render thread only uses try_send and try_recv.
        let (jobs, requests) = mpsc::sync_channel::<Weak<str>>(4);
        let (answers, ready) = mpsc::sync_channel(2);
        let requests = Arc::new(Mutex::new(requests));
        for n in 0..2 {
            let requests = requests.clone();
            let answers = answers.clone();
            let _ = thread::Builder::new()
                .name(format!("cover-{n}"))
                .spawn(move || {
                    let http = crate::backend::http();
                    loop {
                        // Release the receiver lock before network or CPU work.
                        let request = match requests.lock() {
                            Ok(rx) => rx.recv(),
                            Err(_) => break,
                        };
                        let Ok(request) = request else { break };
                        let Some(key) = request.upgrade() else {
                            continue;
                        };
                        let pixels = Flight::join(&key).load(|| fetch(&http, &key));
                        if answers.send((key, pixels)).is_err() {
                            break;
                        }
                    }
                });
        }
        Self {
            jobs,
            ready,
            pending: Pending::default(),
            cache: HashMap::new(),
            bytes: 0,
            owner: None,
            pass: None,
        }
    }

    pub fn begin_pass(&mut self, ctx: &Context) {
        if self.owner.as_ref() != Some(ctx) {
            // Texture IDs are scoped to a single egui texture manager.
            self.cache.clear();
            self.pending = Pending::default();
            self.bytes = 0;
            self.pass = None;
            self.owner = Some(ctx.clone());
        }
        let pass = ctx.cumulative_pass_nr();
        if self.pass != Some(pass) {
            self.pass = Some(pass);
            self.pending.begin_pass(pass);
            // Discard stale answers without spending the one upload per pass.
            while let Ok((key, pixels)) = self.ready.try_recv() {
                if self.pending.complete(&key, pass) {
                    self.insert(ctx, key, pixels, pass);
                    break;
                }
            }
        }
    }

    pub fn failed(&self, url: &str) -> bool {
        self.cache.get(url).is_some_and(|c| c.handle.is_none())
    }

    pub fn get(&mut self, url: &str) -> Option<(TextureId, f32)> {
        let pass = self.pass?;
        if url.is_empty() || url.len() > 8192 {
            return None;
        }
        if let Some(cover) = self.cache.get_mut(url) {
            cover.used = pass;
            if let Some(handle) = &cover.handle {
                let [w, h] = handle.size();
                return Some((handle.id(), w as f32 / h as f32));
            }
            if cover.loaded.elapsed() < RETRY {
                return None;
            }
            self.cache.remove(url);
        }
        self.pending.request(&self.jobs, url, pass);
        None
    }

    fn insert(&mut self, ctx: &Context, key: Arc<str>, pixels: Option<Arc<ColorImage>>, pass: u64) {
        let handle = pixels.map(|image| {
            let options = TextureOptions {
                mipmap_mode: Some(TextureFilter::Linear),
                ..TextureOptions::LINEAR
            };
            // Do not expose signed URL query strings to texture diagnostics.
            ctx.load_texture("Cover", egui::ImageData::Color(image), options)
        });
        let bytes = handle.as_ref().map_or(0, TextureHandle::byte_size);
        while self.cache.len() >= 48 || self.bytes + bytes > CACHE_BYTES {
            let Some(oldest) = self
                .cache
                .iter()
                .min_by_key(|(_, c)| c.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(removed) = self.cache.remove(&oldest) {
                self.bytes -= removed.bytes;
            }
        }
        self.bytes += bytes;
        self.cache.insert(
            key,
            Cover {
                handle,
                bytes,
                used: pass,
                loaded: Instant::now(),
            },
        );
    }
}

// Catalogs may come from third parties. Reject credentials, explicit local
// endpoints and insecure redirects before sending any request.
fn allowed(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.as_str().len() > 8192
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name.contains('.') && !name.ends_with(".localhost") && !name.ends_with(".local")
        }
        Some(Host::Ipv4(ip)) => {
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_broadcast())
        }
        Some(Host::Ipv6(ip)) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some())
        }
        None => false,
    }
}

fn fetch(http: &ureq::Agent, key: &str) -> Option<ColorImage> {
    let mut url = Url::parse(key).ok()?;
    let grid = crate::grid_api::valid_cover(key);
    let deadline = Instant::now() + Duration::from_secs(15);
    for _ in 0..=4 {
        if !allowed(&url) || grid && !crate::grid_api::valid_cover(url.as_str()) {
            return None;
        }
        url.set_fragment(None);
        let mut response = http
            .get(url.as_str())
            .config()
            .max_redirects(0)
            .timeout_global(Some(deadline.checked_duration_since(Instant::now())?))
            .build()
            .call()
            .ok()?;
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            url = url
                .join(response.headers().get("location")?.to_str().ok()?)
                .ok()?;
            continue;
        }
        if response.status().as_u16() != 200 {
            return None;
        }
        let data = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .ok()?;
        return decode(&data);
    }
    None
}

fn decode(data: &[u8]) -> Option<ColorImage> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 8 * 1024 * 1024
        || decoder.total_bytes() > 32 * 1024 * 1024
    {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if w.max(h) > SIDE {
        image = image.resize(SIDE, SIDE, FilterType::Triangle);
    }
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let rgba = image.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_panels_share_only_the_in_flight_decode() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Barrier,
        };
        let ready = Barrier::new(2);
        let calls = AtomicUsize::new(0);
        let url = "https://images.example.org/dual.png";
        thread::scope(|s| {
            let request = || {
                let key: Arc<str> = Arc::from(url);
                let job = Flight::join(&key);
                ready.wait();
                let pixels = job.load(|| {
                    calls.fetch_add(1, Ordering::Relaxed);
                    Some(ColorImage::from_rgba_unmultiplied([1, 1], &[0; 4]))
                });
                (key, pixels.unwrap())
            };
            let first = s.spawn(request);
            let second = s.spawn(request);
            let (a, x) = first.join().unwrap();
            let (b, y) = second.join().unwrap();
            assert!(!Arc::ptr_eq(&a, &b));
            assert!(Arc::ptr_eq(&x, &y));
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            // Uploads can outlive the flight, but the registry cannot retain
            // an image or URL once its workers have finished.
            assert!(!FLIGHTS.lock().unwrap().contains_key(url));
        });
    }

    #[test]
    fn failed_flight_does_not_prevent_later_retries_or_mix_distinct_urls() {
        let key = Arc::from("https://images.example.org/one.jpg");
        let a = Flight::join(&key);
        let b = Flight::join(&key);
        let other = Flight::join(&Arc::from("https://images.example.org/two.jpg"));
        assert!(!Arc::ptr_eq(&a, &other));
        assert!(a.load(|| None).is_none());
        assert!(b.load(|| panic!("duplicate fetch")).is_none());
        drop((a, b));
        assert!(Flight::join(&key)
            .load(|| Some(ColorImage::from_rgba_unmultiplied([1, 1], &[0; 4])))
            .is_some());
    }

    #[test]
    fn scroll_cancels_queued_covers_and_discards_hidden_replies() {
        let (jobs, requests) = mpsc::sync_channel(2);
        let mut pending = Pending::default();
        pending.request(&jobs, "fetching", 1);
        let old = requests.try_recv().unwrap().upgrade().unwrap();
        pending.request(&jobs, "queued", 1);
        pending.begin_pass(2);
        pending.begin_pass(3);
        assert!(requests.try_recv().unwrap().upgrade().is_none());
        assert!(!pending.complete(&old, 3));
        pending.request(&jobs, "fetching", 3);
        assert!(!pending.complete(&old, 3));
        let current = requests.try_recv().unwrap().upgrade().unwrap();
        assert!(pending.complete(&current, 3));
    }

    #[test]
    fn return_to_an_in_flight_cover_reuses_the_original_fetch() {
        let (jobs, requests) = mpsc::sync_channel(1);
        let mut pending = Pending::default();
        pending.request(&jobs, "cover", 1);
        let fetching = requests.try_recv().unwrap().upgrade().unwrap();
        pending.begin_pass(5);
        pending.request(&jobs, "cover", 5);
        assert!(requests.try_recv().is_err());
        assert!(pending.complete(&fetching, 5));
    }

    #[test]
    fn visible_cover_survives_queue_pressure_and_skipped_work_retries_next_pass() {
        let (jobs, requests) = mpsc::sync_channel(1);
        let mut pending = Pending::default();
        pending.request(&jobs, "visible", 1);
        pending.begin_pass(2);
        pending.request(&jobs, "next", 2);
        pending.request(&jobs, "visible", 2);
        let visible = requests.try_recv().unwrap();
        pending.request(&jobs, "next", 2);
        assert!(requests.try_recv().is_err());
        pending.begin_pass(3);
        assert!(pending.complete(&visible.upgrade().unwrap(), 3));
        pending.request(&jobs, "next", 3);
        assert!(pending.complete(&requests.try_recv().unwrap().upgrade().unwrap(), 3));
    }

    #[test]
    fn checks_redirects_and_direct_urls() {
        let base = Url::parse("https://images.example.org/game.png").unwrap();
        assert!(allowed(&base.join("covers/other.webp").unwrap()));
        for url in [
            "http://images.example.org/game.png",
            "https://user:pass@images.example.org/game.png",
            "//127.0.0.1/private",
            "https://[::1]/private",
            "https://192.168.1.1/",
            "https://localhost/",
        ] {
            assert!(!allowed(&base.join(url).unwrap()));
        }
    }

    #[test]
    fn decode_preserves_aspect_ratio_and_rejects_bad_data() {
        let mut data = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2048, 128)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(decode(data.get_ref()).unwrap().size, [1024, 64]);
        assert!(decode(b"not an image").is_none());
        data.set_position(0);
        DynamicImage::new_rgba8(4097, 1)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        assert!(decode(data.get_ref()).is_none());
    }
}
