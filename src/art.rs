//! A cover cache belongs to one renderer. Only egui texture registration and
//! lightweight lookups occur during layout. Workers never touch the GL context.
use egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader, Limits};
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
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

type ResultItem = (Arc<str>, Option<ColorImage>);

pub struct Art {
    jobs: SyncSender<Arc<str>>,
    ready: Receiver<ResultItem>,
    pending: HashSet<Arc<str>>,
    cache: HashMap<Arc<str>, Cover>,
    bytes: usize,
    owner: Option<Context>,
    pass: Option<u64>,
}

impl Art {
    pub fn new() -> Self {
        // Small queues limit memory and keep a quick page flip from generating
        // a long backlog. The render thread only uses try_send and try_recv.
        let (jobs, requests) = mpsc::sync_channel::<Arc<str>>(4);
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
                        let Ok(key) = request else { break };
                        let pixels = fetch(&http, &key);
                        if answers.send((key, pixels)).is_err() {
                            break;
                        }
                    }
                });
        }
        Self {
            jobs,
            ready,
            pending: HashSet::new(),
            cache: HashMap::new(),
            bytes: 0,
            owner: None,
            pass: None,
        }
    }

    pub fn get(&mut self, ctx: &Context, url: &str) -> Option<(TextureId, f32)> {
        if self.owner.as_ref() != Some(ctx) {
            // Texture IDs are scoped to a single egui texture manager.
            self.cache.clear();
            self.bytes = 0;
            self.pass = None;
            self.owner = Some(ctx.clone());
        }
        let pass = ctx.cumulative_pass_nr();
        if self.pass != Some(pass) {
            self.pass = Some(pass);
            // At most one texture upload per pass, even on a full grid.
            if let Ok((key, pixels)) = self.ready.try_recv() {
                self.pending.remove(&key);
                self.insert(ctx, key, pixels, pass);
            }
        }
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
        if !self.pending.contains(url) {
            let key: Arc<str> = Arc::from(url);
            if self.jobs.try_send(key.clone()).is_ok() {
                self.pending.insert(key);
            }
        }
        None
    }

    fn insert(&mut self, ctx: &Context, key: Arc<str>, pixels: Option<ColorImage>, pass: u64) {
        let handle = pixels.map(|image| {
            let options = TextureOptions {
                mipmap_mode: Some(TextureFilter::Linear),
                ..TextureOptions::LINEAR
            };
            // Do not expose signed URL query strings to texture diagnostics.
            ctx.load_texture("Cover", image, options)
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
    let deadline = Instant::now() + Duration::from_secs(15);
    for _ in 0..=4 {
        if !allowed(&url) {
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
