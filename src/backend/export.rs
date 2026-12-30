//! Snapshot the same completed file and optional catalog checksum for both
//! workers. A catalog refresh must not change what an old job will accept.
use super::Job;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExportSource {
    pub path: PathBuf,
    pub expected: u64,
    pub sha256: Option<String>,
}

impl Job {
    pub(crate) fn export_source(&self) -> ExportSource {
        ExportSource {
            path: self.path.clone(),
            expected: self.total,
            sha256: self.link.sha256.clone(),
        }
    }
}

pub(super) fn checksum_matches(digest: ring::digest::Context, expected: &str) -> bool {
    let actual: String = digest
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    actual.eq_ignore_ascii_case(expected)
}

#[cfg(any(target_os = "android", test))]
impl ExportSource {
    pub(crate) fn open(&self) -> Option<std::fs::File> {
        let file = std::fs::File::open(&self.path).ok()?;
        let meta = file.metadata().ok()?;
        (self.expected > 0 && meta.is_file() && meta.len() == self.expected).then_some(file)
    }

    // Hash the actual stream written to the pending row, never a separate
    // preflight read. Keep kernel-assisted copies available to legacy jobs.
    pub(crate) fn copy_pending(
        &self,
        source: &mut std::fs::File,
        dest: &mut impl std::io::Write,
    ) -> std::io::Result<()> {
        use std::io::{self, Read};

        if let Some(expected) = &self.sha256 {
            let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
            let mut buffer = vec![0; 128 * 1024];
            let mut remaining = self.expected;
            loop {
                let n = source.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                remaining = remaining
                    .checked_sub(n as u64)
                    .ok_or(io::ErrorKind::InvalidData)?;
                dest.write_all(&buffer[..n])?;
                digest.update(&buffer[..n]);
            }
            if remaining != 0 || !checksum_matches(digest, expected) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        } else if io::copy(source, dest)? != self.expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
