use super::*;
use flate2::read::MultiGzDecoder;

mod switch;

/// A version.json denotes only the fixed sibling romdb.db.gz, never arbitrary
/// URLs supplied through JSON. Direct database and gzip addresses remain valid.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    schema_version: u32,
    min_app_version: Option<String>,
    pub size: u64,
    pub uncompressed_size: u64,
    pub entries: usize,
}

impl Manifest {
    fn validate(&self) -> Result<(), String> {
        if self.schema_version != 4 {
            return Err("This catalog requires a different schema. Use Romgi v4.".into());
        }
        // Compatibility is measured against the upstream catalog reader at
        // caprado/romgi 1.8.0, independently of this fork's package version.
        if let Some(minimum) = &self.min_app_version {
            let parts = minimum
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "Invalid minimum reader version.")?;
            if parts.is_empty() || parts.len() > 3 || parts.as_slice() > &[1, 8, 0] {
                return Err("A newer Romgi catalog reader is required.".into());
            }
        }
        if self.version.is_empty()
            || self.version.len() > 64
            || self.version.chars().any(char::is_control)
            || self.size == 0
            || self.size > MAX_BYTES
            || self.uncompressed_size == 0
            || self.uncompressed_size > MAX_BYTES
        {
            return Err("Invalid catalog version or size. Maximum size is 1 GiB.".into());
        }
        Ok(())
    }
}

fn open(source: &str) -> Result<(Box<dyn Read>, Option<u64>), String> {
    if let Some(url) = https(source) {
        let response = http()
            .get(url.as_str())
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| "Couldn't fetch catalog. Check the URL and connection.")?;
        if response.status().as_u16() != 200 {
            return Err("The catalog response was incomplete.".into());
        }
        let size = response
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok());
        Ok((Box::new(response.into_body().into_reader()), size))
    } else if Path::new(source).is_file() {
        let file = File::open(source).map_err(|_| "Couldn't open that file.")?;
        let size = file.metadata().ok().map(|m| m.len());
        Ok((Box::new(file), size))
    } else {
        Err("Enter an HTTPS address or readable catalog file path.".into())
    }
}

fn sibling(source: &str) -> Option<String> {
    if let Some(mut url) = https(source) {
        if !url.path().ends_with("/version.json") {
            return None;
        }
        url.path_segments_mut().ok()?.pop().push("romdb.db.gz");
        Some(url.into())
    } else {
        let path = Path::new(source);
        if path.file_name()? != "version.json" {
            return None;
        }
        Some(path.with_file_name("romdb.db.gz").display().to_string())
    }
}

struct Meter<'a> {
    input: Box<dyn Read>,
    received: u64,
    total: Option<u64>,
    last: Instant,
    tx: &'a Sender<Notice>,
}

impl Read for Meter<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.received += n as u64;
        if self.received > self.total.unwrap_or(MAX_BYTES) {
            return Err(io::Error::other("Catalog exceeds the expected size"));
        }
        if self.last.elapsed() >= Duration::from_millis(300) {
            let mib = |n: u64| (n as f64) / (1024. * 1024.);
            let mut message = format!("Received {:.1} MiB", mib(self.received));
            if let Some(total) = self.total {
                message.push_str(&format!(" / {:.1} MiB", mib(total)));
            }
            self.tx
                .send(Notice::ImportProgress(message))
                .map_err(|_| io::Error::other("Import interrupted"))?;
            self.last = Instant::now();
        }
        Ok(n)
    }
}

/// Read and validate metadata only. Call on the catalog worker or a UI task.
pub fn preview(source: &str) -> Result<Manifest, String> {
    if sibling(source).is_none() {
        return Err("Use a version.json address to check for updates.".into());
    }
    let mut bytes = Vec::new();
    open(source)?
        .0
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| "Can't read catalog version.")?;
    if bytes.len() > 65536 {
        return Err("Catalog manifest is too large.".into());
    }
    let info: Manifest =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid catalog version.json.")?;
    info.validate()?;
    Ok(info)
}

pub(super) fn stage(
    source: &str,
    reviewed: Option<&Manifest>,
    tmp: &Path,
    tx: &Sender<Notice>,
) -> Result<Option<Manifest>, String> {
    if let Some(i) = SWITCH_CATALOGS.iter().position(|entry| entry.0 == source) {
        let _ = tx.send(Notice::ImportProgress("Reading Switch metadata…".into()));
        let (reader, length) = open(source)?;
        switch::convert(i, reader, length, tmp, tx)?;
        return Ok(None);
    }
    let sibling = sibling(source);
    let manifest = if sibling.is_some() {
        let _ = tx.send(Notice::ImportProgress("Checking catalog version…".into()));
        let info = preview(source)?;
        Some(info)
    } else {
        None
    };
    // A publisher may replace version.json while the review is on screen.
    // Compare every validated field before opening even the first archive byte.
    if manifest.as_ref() != reviewed {
        return Err("Catalog details changed. Review the catalog again.".into());
    }
    let (reader, length) = open(sibling.as_deref().unwrap_or(source))?;
    let expected = manifest.as_ref().map(|m| m.size).or(length);
    if expected.is_some_and(|size| size > MAX_BYTES || length.is_some_and(|n| n != size)) {
        return Err("Catalog download size doesn't match the manifest or exceeds 1 GiB.".into());
    }
    let mut meter = Meter {
        input: reader,
        received: 0,
        total: expected,
        last: Instant::now(),
        tx,
    };
    let mut first = [0; 2];
    meter.read_exact(&mut first).map_err(|_| INVALID)?;
    let reader = BufReader::with_capacity(128 * 1024, io::Cursor::new(first).chain(&mut meter));
    let input: Box<dyn Read + '_> = if first == [0x1f, 0x8b] {
        Box::new(MultiGzDecoder::new(reader))
    } else {
        Box::new(reader)
    };
    let mut file = File::create_new(tmp).map_err(|_| "Can't write the catalog folder.")?;
    let limit = manifest
        .as_ref()
        .map(|m| m.uncompressed_size)
        .unwrap_or(MAX_BYTES);
    let size = io::copy(&mut input.take(limit + 1), &mut file)
        .map_err(|_| "Catalog import failed. Check free space and the source.")?;
    if size > limit
        || manifest.is_some() && size != limit
        || expected.is_some_and(|total| total != meter.received)
    {
        return Err("Catalog size mismatch or 1 GiB limit exceeded.".into());
    }
    file.sync_all().map_err(|_| "Can't save catalog.")?;
    Ok(manifest)
}
