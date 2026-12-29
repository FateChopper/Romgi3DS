//! Open-with handoff. The provider owns its URI. We only stage a bounded
//! private copy for the confirmation screen, never a path from the intent.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const LIMIT: u64 = 1024 * 1024 * 1024;
const INVALID: &str = "Choose a Romgi catalog in .db or .db.gz format.";
const READ: &str = "Cannot read this file. Open a local copy from Files.";
const WRITE: &str = "Cannot copy this catalog. Check free space.";
const BUSY: &str = "This catalog is already open. Finish the current import.";
const CANCELLED: &str = "Opening the file timed out. Try a local copy.";
const SQLITE: &[u8; 16] = b"SQLite format 3\0";

fn extension(bytes: &[u8]) -> Result<&'static str, &'static str> {
    if bytes.starts_with(SQLITE) {
        return Ok("db");
    }
    // Sniff at most 64 KiB of input and 16 bytes of output. Full validation
    // and decompression belong to the catalog backend after confirmation.
    if bytes.starts_with(&[0x1f, 0x8b, 8]) {
        let mut magic = [0; 16];
        if flate2::read::GzDecoder::new(bytes)
            .read_exact(&mut magic)
            .is_ok()
            && &magic == SQLITE
        {
            return Ok("db.gz");
        }
    }
    Err(INVALID)
}

fn title(segment: &str) -> String {
    let name = segment.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let lower = name.to_ascii_lowercase();
    let stem = [".db.gz", ".sqlite3", ".sqlite", ".db", ".gz"]
        .iter()
        .find_map(|s| lower.strip_suffix(s).map(|part| &name[..part.len()]))
        .unwrap_or(name);
    let clean: String = stem
        .chars()
        .filter(|c| c.is_alphanumeric() || " _-()".contains(*c))
        .take(40)
        .collect();
    if clean.chars().any(char::is_alphabetic) {
        clean.trim().to_owned()
    } else {
        "Catalog".to_owned()
    }
}

// Until handed to Model, any interrupted copy, disconnected receiver or
// dropped session owns (and deletes) only its own freshly created file.
struct Staged(PathBuf);
impl Staged {
    fn handoff(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

// A process kill can skip both Staged::drop and the confirmation screen.
// Only clear our own scratch files, once before the first copy in this
// process. A recreated Activity can still have a live import on another panel.
fn clear_abandoned(root: &Path) {
    let dir = root.join("inbox");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(items) = fs::read_dir(dir) else {
        return;
    };
    for item in items.flatten() {
        let name = item.file_name();
        let Some((id, file)) = name.to_str().and_then(|s| s.split_once('-')) else {
            continue;
        };
        if id.len() == 24
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && (file.ends_with(".db") || file.ends_with(".db.gz"))
            && item.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(item.path());
        }
    }
}

fn stage(
    root: &Path,
    id: &[u8; 12],
    segment: &str,
    mut input: File,
    cancelled: &AtomicBool,
) -> Result<Staged, &'static str> {
    let meta = input.metadata().map_err(|_| READ)?;
    if !meta.is_file() || meta.len() < 16 {
        return Err(READ);
    }
    if meta.len() > LIMIT {
        return Err("The catalog must be 1 GiB or smaller.");
    }
    let mut buf = vec![0; 64 * 1024];
    let len = meta.len().min(buf.len() as u64) as usize;
    input.read_exact(&mut buf[..len]).map_err(|_| READ)?;
    let ext = extension(&buf[..len])?;
    if cancelled.load(Ordering::Acquire) {
        return Err(CANCELLED);
    }
    let dir = root.join("inbox");
    if let Err(e) = fs::create_dir(&dir) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(WRITE);
        }
    }
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(WRITE);
    }
    use std::fmt::Write as _;
    let mut prefix = String::with_capacity(24);
    for b in id {
        let _ = write!(prefix, "{b:02x}");
    }
    let path = dir.join(format!("{prefix}-{}.{ext}", title(segment)));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                BUSY
            } else {
                WRITE
            }
        })?;
    let pending = Staged(path);
    output.write_all(&buf[..len]).map_err(|_| WRITE)?;
    let mut left = meta.len() - len as u64;
    while left != 0 {
        if cancelled.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        let count = left.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..count]).map_err(|_| READ)?;
        output.write_all(&buf[..count]).map_err(|_| WRITE)?;
        left -= count as u64;
    }
    if input.read(&mut buf[..1]).map_err(|_| READ)? != 0 {
        return Err(READ);
    }
    output.sync_all().map_err(|_| WRITE)?;
    Ok(pending)
}

#[cfg(target_os = "android")]
pub use platform::{inspect, Task};

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    use jni::{
        errors::{Error, Result as JavaResult},
        objects::{GlobalRef, JByteArray, JObject, JString},
        JNIEnv, JavaVM,
    };
    use std::{
        os::fd::FromRawFd,
        sync::{
            mpsc::{channel, Receiver, TryRecvError},
            Arc,
        },
        thread,
        time::{Duration, Instant},
    };

    const READ_GRANT: i32 = 1;
    const FROM_HISTORY: i32 = 0x0010_0000;
    static ACTIVE: AtomicBool = AtomicBool::new(false);

    pub struct Request {
        vm: JavaVM,
        context: GlobalRef,
        uri: GlobalRef,
        signal: GlobalRef,
    }

    fn string(env: &mut JNIEnv, obj: &JObject, method: &str) -> JavaResult<String> {
        let s = env
            .call_method(obj, method, "()Ljava/lang/String;", &[])?
            .l()?;
        if s.is_null() {
            return Ok(String::new());
        }
        let s = JString::from(s);
        let text = env.get_string(&s)?.into();
        Ok(text)
    }

    pub fn inspect(env: &mut JNIEnv, activity: &JObject) -> JavaResult<Option<Request>> {
        let intent = env
            .call_method(activity, "getIntent", "()Landroid/content/Intent;", &[])?
            .l()?;
        if intent.is_null() || string(env, &intent, "getAction")? != "android.intent.action.VIEW" {
            return Ok(None);
        }
        let flags = env.call_method(&intent, "getFlags", "()I", &[])?.i()?;
        if flags & (READ_GRANT | FROM_HISTORY) != READ_GRANT {
            return Ok(None);
        }
        let uri = env
            .call_method(&intent, "getData", "()Landroid/net/Uri;", &[])?
            .l()?;
        if uri.is_null()
            || string(env, &uri, "getScheme")? != "content"
            || string(env, &uri, "getAuthority")?.is_empty()
        {
            return Ok(None);
        }
        let context = env
            .call_method(
                activity,
                "getApplicationContext",
                "()Landroid/content/Context;",
                &[],
            )?
            .l()?;
        let signal = env.new_object("android/os/CancellationSignal", "()V", &[])?;
        Ok(Some(Request {
            vm: env.get_java_vm()?,
            context: env.new_global_ref(context)?,
            uri: env.new_global_ref(uri)?,
            signal: env.new_global_ref(signal)?,
        }))
    }

    impl Request {
        fn open(&self, env: &mut JNIEnv) -> JavaResult<Option<(File, [u8; 12], String)>> {
            // Check Android's actual grant as well as the untrusted intent flags.
            let pid = env
                .call_static_method("android/os/Process", "myPid", "()I", &[])?
                .i()?;
            let uid = env
                .call_static_method("android/os/Process", "myUid", "()I", &[])?
                .i()?;
            let uri = self.uri.as_obj();
            let permission = env
                .call_method(
                    &self.context,
                    "checkUriPermission",
                    "(Landroid/net/Uri;III)I",
                    &[uri.into(), pid.into(), uid.into(), READ_GRANT.into()],
                )?
                .i()?;
            if permission != 0 {
                return Ok(None);
            }
            let text = string(env, uri, "toString")?;
            if text.len() > 8192 {
                return Ok(None);
            }
            // The URI stays out of logs, preferences and file paths.
            let sha = env.new_string("SHA-256")?;
            let md = env
                .call_static_method(
                    "java/security/MessageDigest",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/security/MessageDigest;",
                    &[(&sha).into()],
                )?
                .l()?;
            let raw = env.byte_array_from_slice(text.as_bytes())?;
            let hash = env
                .call_method(md, "digest", "([B)[B", &[(&raw).into()])?
                .l()?;
            let digest = env.convert_byte_array(JByteArray::from(hash))?;
            let mut id = [0; 12];
            let Some(prefix) = digest.get(..12) else {
                return Ok(None);
            };
            id.copy_from_slice(prefix);
            let name = string(env, uri, "getLastPathSegment")?;
            let resolver = env
                .call_method(
                    &self.context,
                    "getContentResolver",
                    "()Landroid/content/ContentResolver;",
                    &[],
                )?
                .l()?;
            let mode = env.new_string("r")?;
            const OPEN: &str = "(Landroid/net/Uri;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/os/ParcelFileDescriptor;";
            let pfd = env
                .call_method(
                    resolver,
                    "openFileDescriptor",
                    OPEN,
                    &[uri.into(), (&mode).into(), self.signal.as_obj().into()],
                )?
                .l()?;
            if pfd.is_null() {
                return Ok(None);
            }
            let fd = env.call_method(pfd, "detachFd", "()I", &[])?.i()?;
            if fd < 0 {
                return Ok(None);
            }
            // SAFETY: detachFd transferred ownership to this thread.
            Ok(Some((unsafe { File::from_raw_fd(fd) }, id, name)))
        }

        fn read(&self, root: &Path, cancelled: &AtomicBool) -> Result<Staged, &'static str> {
            let mut env = self.vm.attach_current_thread().map_err(|_| READ)?;
            let result = env.with_local_frame(48, |env| self.open(env));
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            let (file, id, name) = result.map_err(|_| READ)?.ok_or(READ)?;
            static CLEANUP: std::sync::Once = std::sync::Once::new();
            CLEANUP.call_once(|| clear_abandoned(root));
            stage(root, &id, &name, file, cancelled)
        }
    }

    struct Busy;
    impl Drop for Busy {
        fn drop(&mut self) {
            ACTIVE.store(false, Ordering::Release);
        }
    }

    pub struct Task {
        rx: Receiver<Result<Staged, &'static str>>,
        request: Option<Arc<Request>>,
        cancelled: Arc<AtomicBool>,
        start: Instant,
    }
    impl Task {
        pub fn start(request: Request, root: PathBuf) -> Self {
            let (tx, rx) = channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let mut task = Self {
                rx,
                request: None,
                cancelled: cancelled.clone(),
                start: Instant::now(),
            };
            // Never let a provider ignoring cancellation accumulate blocked threads.
            if ACTIVE
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                let _ = tx.send(Err(BUSY));
                return task;
            }
            let busy = Busy;
            let source = Arc::new(request);
            task.request = Some(source.clone());
            let _ = thread::Builder::new()
                .name("romgi-open".into())
                .spawn(move || {
                    let result = source.read(&root, &cancelled);
                    drop(busy);
                    let _ = tx.send(result);
                });
            task
        }
        pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
            let result = match self.rx.try_recv() {
                Ok(r) => r.map(Staged::handoff).map_err(String::from),
                Err(TryRecvError::Disconnected) => Err(READ.into()),
                Err(TryRecvError::Empty) if self.start.elapsed() >= Duration::from_secs(120) => {
                    return Some(Err(CANCELLED.into()))
                }
                Err(TryRecvError::Empty) => return None,
            };
            self.request = None;
            Some(result)
        }
    }
    impl Drop for Task {
        fn drop(&mut self) {
            if let Some(req) = self.request.take() {
                self.cancelled.store(true, Ordering::Release);
                let _ = thread::Builder::new()
                    .name("romgi-stop-open".into())
                    .spawn(move || {
                        if let Ok(mut env) = req.vm.attach_current_thread() {
                            let _: Result<(), Error> = env.with_local_frame(8, |e| {
                                e.call_method(&req.signal, "cancel", "()V", &[])?;
                                Ok(())
                            });
                            if env.exception_check().unwrap_or(false) {
                                let _ = env.exception_clear();
                            }
                        }
                    });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, sync::atomic::AtomicUsize};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "romgi-inbox-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn input(&self, bytes: &[u8]) -> File {
            let path = self.0.join("source");
            fs::write(&path, bytes).unwrap();
            File::open(path).unwrap()
        }
        fn copy(&self, file: File) -> Result<Staged, &'static str> {
            stage(
                &self.0,
                &[0xab; 12],
                "primary:Download/My Games.db.gz",
                file,
                &AtomicBool::new(false),
            )
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn header_not_extension_decides_the_format() {
        assert_eq!(extension(SQLITE), Ok("db"));
        assert_eq!(extension(b"not a catalog"), Err(INVALID));
        assert_eq!(extension(b"\x1f\x8b\x08nope"), Err(INVALID));
        let gzip = |bytes: &[u8]| {
            let mut reader =
                flate2::read::GzEncoder::new(Cursor::new(bytes), flate2::Compression::fast());
            let mut output = vec![];
            reader.read_to_end(&mut output).unwrap();
            output
        };
        assert_eq!(extension(&gzip(b"unrelated file")), Err(INVALID));
        let zipped = gzip(SQLITE);
        let fixture = Fixture::new();
        let file = fixture.copy(fixture.input(&zipped)).unwrap().handoff();
        assert_eq!(
            file.file_name().unwrap(),
            "abababababababababababab-My Games.db.gz"
        );
        assert_eq!(fs::read(file).unwrap(), zipped);
    }
    #[test]
    fn stable_identity_never_overwrites_a_pending_file() {
        let fixture = Fixture::new();
        let mut bytes = SQLITE.to_vec();
        bytes.resize(150_000, 9);
        let first = fixture.copy(fixture.input(&bytes)).unwrap();
        let path = first.0.clone();
        assert_eq!(path.parent().unwrap(), fixture.0.join("inbox"));
        assert_eq!(
            path.file_name().unwrap(),
            "abababababababababababab-My Games.db"
        );
        assert_eq!(fixture.copy(fixture.input(SQLITE)).err(), Some(BUSY));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        drop(first);
        assert!(!path.exists());
        let next = fixture.copy(fixture.input(SQLITE)).unwrap().handoff();
        assert_eq!(next, path);
        assert_eq!(fs::read(path).unwrap(), SQLITE);
    }
    #[test]
    fn stale_copy_cleanup_only_removes_staged_regular_files() {
        let fixture = Fixture::new();
        let file = fixture.copy(fixture.input(SQLITE)).unwrap().handoff();
        let folder = file.parent().unwrap();
        let other = folder.join("my-other.db");
        fs::write(&other, SQLITE).unwrap();
        let link = folder.join("abababababababababababab-link.db.gz");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        clear_abandoned(&fixture.0);
        assert!(!file.exists());
        assert!(link.is_symlink());
        assert_eq!(fs::read(other).unwrap(), SQLITE);
        assert!(fixture.copy(fixture.input(SQLITE)).is_ok());
    }

    #[test]
    fn rejects_oversize_cancelled_and_redirected_copies() {
        let fixture = Fixture::new();
        let path = fixture.0.join("sparse");
        File::create(&path).unwrap().set_len(LIMIT + 1).unwrap();
        assert!(fixture.copy(File::open(path).unwrap()).is_err());
        assert_eq!(
            stage(
                &fixture.0,
                &[0; 12],
                "catalog",
                fixture.input(SQLITE),
                &AtomicBool::new(true)
            )
            .err(),
            Some(CANCELLED)
        );
        assert!(!fixture.0.join("inbox").exists());
        std::os::unix::fs::symlink(&fixture.0, fixture.0.join("inbox")).unwrap();
        assert_eq!(fixture.copy(fixture.input(SQLITE)).err(), Some(WRITE));
    }
    #[test]
    fn path_components_and_control_characters_cannot_escape() {
        assert_eq!(title("../../Download/Greek Αθήνα.db.gz"), "Greek Αθήνα");
        assert_eq!(title("..\\..\\name\u{202e}.db"), "name");
        assert_eq!(title("documents:12345"), "Catalog");
        assert_eq!(title("///.."), "Catalog");
        assert_eq!(title(&"x".repeat(300)).len(), 40);
    }
}
