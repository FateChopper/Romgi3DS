//! Keep TorBox and SteamGridDB credentials isolated from each other and the catalog.
//! Android stores only authenticated ciphertext in internal app storage.
use std::path::Path;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_KEY: usize = 4096;
const UNAVAILABLE: &str = "Can't access secure storage. Try again.";

#[cfg(target_os = "android")]
pub(crate) use platform::init;
#[cfg(all(target_os = "android", feature = "device-smoke"))]
pub(crate) use platform::smoke_test;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Credential {
    TorBox,
    SteamGridDb,
}

// Keep the original TorBox names stable across upgrades. Emulator smoke checks
// use their own files, temporary files and Keystore entries for each service.
#[cfg(any(target_os = "android", test))]
impl Credential {
    fn file(self, smoke: bool) -> &'static str {
        match (self, smoke) {
            (Self::TorBox, false) => "torbox-v1.enc",
            (Self::TorBox, true) => "torbox-smoke.enc",
            (Self::SteamGridDb, false) => "steamgriddb-v1.enc",
            (Self::SteamGridDb, true) => "steamgriddb-smoke.enc",
        }
    }

    fn alias(self, smoke: bool) -> &'static str {
        match (self, smoke) {
            (Self::TorBox, false) => "dev.fatechopper.romgi.torbox.v1",
            (Self::TorBox, true) => "dev.fatechopper.romgi.torbox.smoke",
            (Self::SteamGridDb, false) => "dev.fatechopper.romgi.steamgriddb.v1",
            (Self::SteamGridDb, true) => "dev.fatechopper.romgi.steamgriddb.smoke",
        }
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|b| b.is_ascii_graphic())
}

pub(crate) fn save(root: &Path, key: &str) -> Result<()> {
    if !valid_key(key) {
        return Err("Invalid TorBox key.");
    }
    platform::store(root, Credential::TorBox, key)
}

pub(crate) fn load(root: &Path) -> Result<Option<String>> {
    platform::read(root, Credential::TorBox)
}

pub(crate) fn clear(root: &Path) -> Result<()> {
    platform::remove(root, Credential::TorBox)
}

pub(crate) fn save_grid(root: &Path, key: &str) -> Result<()> {
    if !valid_key(key) {
        return Err("Invalid SteamGridDB key.");
    }
    platform::store(root, Credential::SteamGridDb, key)
}

pub(crate) fn load_grid(root: &Path) -> Result<Option<String>> {
    platform::read(root, Credential::SteamGridDb)
}

pub(crate) fn clear_grid(root: &Path) -> Result<()> {
    platform::remove(root, Credential::SteamGridDb)
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::*;
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{LazyLock, Mutex},
    };

    // Desktop captures and tests have no Keystore. Never write plaintext to disk.
    type Session = HashMap<(PathBuf, Credential), String>;
    static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(Mutex::default);

    pub(super) fn read(root: &Path, service: Credential) -> Result<Option<String>> {
        Ok(SESSION
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .get(&(root.into(), service))
            .cloned())
    }

    pub(super) fn store(root: &Path, service: Credential, key: &str) -> Result<()> {
        SESSION
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .insert((root.into(), service), key.into());
        Ok(())
    }

    pub(super) fn remove(root: &Path, service: Credential) -> Result<()> {
        SESSION
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .remove(&(root.into(), service));
        Ok(())
    }
}

#[cfg(any(target_os = "android", test))]
mod record {
    use super::*;
    // On disk, a 96-bit random IV followed by the ciphertext and 128-bit GCM tag.
    pub(super) const IV: usize = 12;
    pub(super) const TAG: usize = 16;
    pub(super) const LIMIT: usize = IV + MAX_KEY + TAG;

    pub(super) fn split(bytes: &[u8]) -> Result<(&[u8], &[u8])> {
        if !(IV + TAG + 1..=LIMIT).contains(&bytes.len()) {
            return Err("Invalid saved key. Reconnect.");
        }
        Ok(bytes.split_at(IV))
    }
}

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    use android_activity::AndroidApp;
    use jni::{
        errors::Result as JavaResult,
        objects::{JByteArray, JObject, JValue},
        JNIEnv, JavaVM,
    };
    use std::{
        fs::{self, File},
        io::{self, Read, Write},
        path::PathBuf,
        sync::{Mutex, MutexGuard, OnceLock},
    };

    const PROVIDER: &str = "AndroidKeyStore";
    const SMOKE: bool = cfg!(feature = "device-smoke");

    struct Vault {
        vm: JavaVM,
        folder: PathBuf,
    }
    static VAULT: OnceLock<Mutex<Vault>> = OnceLock::new();

    pub(crate) fn init(app: &AndroidApp) {
        // SAFETY: Android owns the process-wide VM. Never retain either activity.
        if let (Ok(vm), Some(folder)) = (
            unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) },
            app.internal_data_path(),
        ) {
            let _ = VAULT.set(Mutex::new(Vault { vm, folder }));
        }
    }

    fn vault() -> Result<MutexGuard<'static, Vault>> {
        VAULT
            .get()
            .ok_or(UNAVAILABLE)?
            .lock()
            .map_err(|_| UNAVAILABLE)
    }

    impl Vault {
        fn run<T>(&self, action: impl FnOnce(&mut JNIEnv) -> JavaResult<T>) -> Result<T> {
            let mut env = self.vm.attach_current_thread().map_err(|_| UNAVAILABLE)?;
            let result = env.with_local_frame(64, action);
            // Never print or forward provider exceptions into UI or worker logs.
            if env.exception_check().unwrap_or(true) {
                let _ = env.exception_clear();
                return Err(UNAVAILABLE);
            }
            result.map_err(|_| UNAVAILABLE)
        }
    }

    fn keystore<'a>(env: &mut JNIEnv<'a>) -> JavaResult<JObject<'a>> {
        let provider = env.new_string(PROVIDER)?;
        let store = env
            .call_static_method(
                "java/security/KeyStore",
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/KeyStore;",
                &[(&provider).into()],
            )?
            .l()?;
        env.call_method(
            &store,
            "load",
            "(Ljava/security/KeyStore$LoadStoreParameter;)V",
            &[(&JObject::null()).into()],
        )?;
        Ok(store)
    }

    fn wrapping_key<'a>(
        env: &mut JNIEnv<'a>,
        service: Credential,
        create: bool,
    ) -> JavaResult<JObject<'a>> {
        let store = keystore(env)?;
        let alias = env.new_string(service.alias(SMOKE))?;
        let key = env
            .call_method(
                store,
                "getKey",
                "(Ljava/lang/String;[C)Ljava/security/Key;",
                &[(&alias).into(), (&JObject::null()).into()],
            )?
            .l()?;
        if !key.is_null() || !create {
            return Ok(key);
        }

        // KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT
        let builder = env.new_object(
            "android/security/keystore/KeyGenParameterSpec$Builder",
            "(Ljava/lang/String;I)V",
            &[(&alias).into(), JValue::Int(1 | 2)],
        )?;
        for (method, value) in [
            ("setBlockModes", "GCM"),
            ("setEncryptionPaddings", "NoPadding"),
        ] {
            let item = env.new_string(value)?;
            let values = env.new_object_array(1, "java/lang/String", item)?;
            env.call_method(
                &builder,
                method,
                "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
                &[(&values).into()],
            )?;
        }
        env.call_method(
            &builder,
            "setKeySize",
            "(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Int(256)],
        )?;
        let spec = env
            .call_method(
                builder,
                "build",
                "()Landroid/security/keystore/KeyGenParameterSpec;",
                &[],
            )?
            .l()?;
        let algo = env.new_string("AES")?;
        let provider = env.new_string(PROVIDER)?;
        let generator = env
            .call_static_method(
                "javax/crypto/KeyGenerator",
                "getInstance",
                "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
                &[(&algo).into(), (&provider).into()],
            )?
            .l()?;
        env.call_method(
            &generator,
            "init",
            "(Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[(&spec).into()],
        )?;
        env.call_method(generator, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
            .l()
    }

    fn cipher<'a>(
        env: &mut JNIEnv<'a>,
        service: Credential,
        iv: Option<&[u8]>,
    ) -> JavaResult<JObject<'a>> {
        let key = wrapping_key(env, service, iv.is_none())?;
        let algo = env.new_string("AES/GCM/NoPadding")?;
        let cipher = env
            .call_static_method(
                "javax/crypto/Cipher",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                &[(&algo).into()],
            )?
            .l()?;
        if let Some(iv) = iv {
            let nonce = env.byte_array_from_slice(iv)?;
            let spec = env.new_object(
                "javax/crypto/spec/GCMParameterSpec",
                "(I[B)V",
                &[JValue::Int(128), (&nonce).into()],
            )?;
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                &[JValue::Int(2), (&key).into(), (&spec).into()],
            )?;
        } else {
            // Let the Android Keystore provider generate a fresh nonce on every save.
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;)V",
                &[JValue::Int(1), (&key).into()],
            )?;
        }
        Ok(cipher)
    }

    fn finish(env: &mut JNIEnv, cipher: &JObject, input: &[u8]) -> JavaResult<Vec<u8>> {
        let data = env.byte_array_from_slice(input)?;
        let result = env
            .call_method(cipher, "doFinal", "([B)[B", &[(&data).into()])?
            .l()?;
        env.convert_byte_array(JByteArray::from(result))
    }

    pub(super) fn read(_root: &Path, service: Credential) -> Result<Option<String>> {
        let read_error = match service {
            Credential::TorBox => "Can't read TorBox key. Reconnect.",
            Credential::SteamGridDb => "Can't read SteamGridDB key. Reconnect.",
        };
        let vault = vault()?;
        let file = match File::open(vault.folder.join(service.file(SMOKE))) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(read_error),
        };
        let mut data = Vec::new();
        file.take(record::LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| read_error)?;
        let (iv, encrypted) = record::split(&data)?;
        let token = vault
            .run(|env| {
                let cipher = cipher(env, service, Some(iv))?;
                finish(env, &cipher, encrypted)
            })
            .map_err(|_| read_error)?;
        let token = String::from_utf8(token).map_err(|_| read_error)?;
        if !valid_key(&token) {
            return Err(read_error);
        }
        Ok(Some(token))
    }

    pub(super) fn store(_root: &Path, service: Credential, key: &str) -> Result<()> {
        let save_error = match service {
            Credential::TorBox => "Can't save TorBox key. Check storage.",
            Credential::SteamGridDb => "Can't save SteamGridDB key. Check storage.",
        };
        let vault = vault()?;
        let (iv, encrypted) = vault.run(|env| {
            let cipher = cipher(env, service, None)?;
            let raw = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
            let iv = env.convert_byte_array(JByteArray::from(raw))?;
            Ok((iv, finish(env, &cipher, key.as_bytes())?))
        })?;
        if iv.len() != record::IV || encrypted.len() != key.len() + record::TAG {
            return Err(save_error);
        }
        let destination = vault.folder.join(service.file(SMOKE));
        let tmp = destination.with_extension("tmp");
        let write = || -> io::Result<()> {
            let mut file = File::create(&tmp)?;
            file.write_all(&iv)?;
            file.write_all(&encrypted)?;
            file.sync_all()?;
            fs::rename(&tmp, &destination)
        };
        write().map_err(|_| {
            let _ = fs::remove_file(tmp);
            save_error
        })
    }

    pub(super) fn remove(_root: &Path, service: Credential) -> Result<()> {
        let vault = vault()?;
        let mut removed = true;
        let destination = vault.folder.join(service.file(SMOKE));
        for file in [&destination, &destination.with_extension("tmp")] {
            if let Err(e) = fs::remove_file(file) {
                removed &= e.kind() == io::ErrorKind::NotFound;
            }
        }
        vault.run(|env| {
            let store = keystore(env)?;
            let alias = env.new_string(service.alias(SMOKE))?;
            if env
                .call_method(
                    &store,
                    "containsAlias",
                    "(Ljava/lang/String;)Z",
                    &[(&alias).into()],
                )?
                .z()?
            {
                env.call_method(
                    store,
                    "deleteEntry",
                    "(Ljava/lang/String;)V",
                    &[(&alias).into()],
                )?;
            }
            Ok(())
        })?;
        if removed {
            Ok(())
        } else {
            Err(match service {
                Credential::TorBox => "Can't remove saved TorBox key.",
                Credential::SteamGridDb => "Can't remove saved SteamGridDB key.",
            })
        }
    }

    #[cfg(feature = "device-smoke")]
    pub(crate) fn smoke_test() -> bool {
        static PASSED: OnceLock<bool> = OnceLock::new();
        *PASSED.get_or_init(|| {
            let Ok(folder) = vault().map(|v| v.folder.clone()) else {
                return false;
            };
            for service in [Credential::TorBox, Credential::SteamGridDb] {
                for smoke in [false, true] {
                    let path = folder.join(service.file(smoke));
                    if path.try_exists().unwrap_or(true)
                        || path.with_extension("tmp").try_exists().unwrap_or(true)
                    {
                        return false;
                    }
                }
            }
            let sample = "local-emulator-test-only";
            let grid = "local-emulator-grid-only";
            let root = Path::new(".");
            let encrypted = |service: Credential| {
                fs::read(folder.join(service.file(SMOKE))).is_ok_and(|bytes| {
                    [sample, grid]
                        .iter()
                        .all(|secret| !bytes.windows(secret.len()).any(|s| s == secret.as_bytes()))
                })
            };
            let round_trip = save(root, sample).is_ok()
                && save_grid(root, grid).is_ok()
                && matches!(load(root), Ok(Some(value)) if value == sample)
                && matches!(load_grid(root), Ok(Some(value)) if value == grid)
                && encrypted(Credential::TorBox)
                && encrypted(Credential::SteamGridDb);
            // Attempt both cleanups even when an earlier assertion failed.
            let grid_cleared = clear_grid(root).is_ok()
                && matches!(load_grid(root), Ok(None))
                && matches!(load(root), Ok(Some(value)) if value == sample);
            let torbox_cleared = clear(root).is_ok() && matches!(load(root), Ok(None));
            round_trip && grid_cleared && torbox_cleared
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_and_smoke_credentials_have_distinct_aliases_files_and_temp_files() {
        use std::collections::HashSet;
        assert_eq!(Credential::TorBox.file(false), "torbox-v1.enc");
        assert_eq!(
            Credential::TorBox.alias(false),
            "dev.fatechopper.romgi.torbox.v1"
        );
        let mut aliases = HashSet::new();
        let mut files = HashSet::new();
        for service in [Credential::TorBox, Credential::SteamGridDb] {
            for smoke in [false, true] {
                let file = Path::new(service.file(smoke));
                assert!(aliases.insert(service.alias(smoke)));
                assert!(files.insert(file.to_owned()));
                assert!(files.insert(file.with_extension("tmp")));
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn grid_and_torbox_disconnect_independently_without_disk_storage() {
        let root = std::env::temp_dir().join(format!("romgi-grid-vault-{}", std::process::id()));
        save(&root, "test-torbox").unwrap();
        assert_eq!(load_grid(&root).unwrap(), None);
        save_grid(&root, "test-grid").unwrap();
        assert_eq!(load_grid(&root.join("other")).unwrap(), None);
        for bad in ["", "key\r\nheader", &"x".repeat(MAX_KEY + 1)] {
            assert!(save_grid(&root, bad).is_err());
        }
        assert_eq!(load_grid(&root).unwrap().as_deref(), Some("test-grid"));
        clear_grid(&root).unwrap();
        clear_grid(&root).unwrap();
        assert_eq!(load_grid(&root).unwrap(), None);
        assert_eq!(load(&root).unwrap().as_deref(), Some("test-torbox"));
        save_grid(&root, "new-grid").unwrap();
        clear(&root).unwrap();
        assert_eq!(load_grid(&root).unwrap().as_deref(), Some("new-grid"));
        assert_eq!(load(&root).unwrap(), None);
        clear_grid(&root).unwrap();
        assert!(!root.exists());
    }

    #[test]
    fn rejects_missing_iv_tag_payload_and_oversize_records() {
        for size in [0, record::IV, record::IV + record::TAG, record::LIMIT + 1] {
            assert!(record::split(&vec![0; size]).is_err());
        }
        for size in [record::IV + record::TAG + 1, record::LIMIT] {
            let data = vec![0; size];
            let (iv, encrypted) = record::split(&data).unwrap();
            assert_eq!(iv.len(), record::IV);
            assert_eq!(encrypted.len(), size - record::IV);
        }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn host_is_session_only_and_invalid_replacements_leave_the_key_alone() {
        let root = std::env::temp_dir().join(format!("romgi-vault-{}", std::process::id()));
        assert!(load(&root).unwrap().is_none());
        save(&root, "test-credential").unwrap();
        for bad in ["", "key\r\nheader", &"a".repeat(MAX_KEY + 1)] {
            assert!(save(&root, bad).is_err());
        }
        assert_eq!(load(&root).unwrap().as_deref(), Some("test-credential"));
        assert!(load(&root.join("other")).unwrap().is_none());
        save(&root, "replacement").unwrap();
        assert_eq!(load(&root).unwrap().as_deref(), Some("replacement"));
        clear(&root).unwrap();
        clear(&root).unwrap();
        assert!(load(&root).unwrap().is_none());
        assert!(!root.exists());
    }
}
