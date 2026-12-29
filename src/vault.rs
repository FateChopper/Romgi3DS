//! Keep the TorBox credential separate from the catalog, settings and download queue.
//! Android stores only authenticated ciphertext in internal app storage.
use std::path::Path;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_KEY: usize = 4096;
const UNAVAILABLE: &str = "Can't access secure storage. Try again.";

#[cfg(target_os = "android")]
pub(crate) use platform::init;
#[cfg(all(target_os = "android", feature = "device-smoke"))]
pub(crate) use platform::smoke_test;
pub(crate) use platform::{clear, load};

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|b| b.is_ascii_graphic())
}

pub(crate) fn save(root: &Path, key: &str) -> Result<()> {
    if !valid_key(key) {
        return Err("Invalid TorBox key.");
    }
    platform::store(root, key)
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
    static SESSION: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);

    pub(crate) fn load(root: &Path) -> Result<Option<String>> {
        Ok(SESSION.lock().map_err(|_| UNAVAILABLE)?.get(root).cloned())
    }

    pub(super) fn store(root: &Path, key: &str) -> Result<()> {
        SESSION
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .insert(root.into(), key.into());
        Ok(())
    }

    pub(crate) fn clear(root: &Path) -> Result<()> {
        SESSION.lock().map_err(|_| UNAVAILABLE)?.remove(root);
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
            return Err("Invalid saved TorBox key. Reconnect.");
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
    const FILE: &str = "torbox-v1.enc";
    #[cfg(not(feature = "device-smoke"))]
    const ALIAS: &str = "dev.fatechopper.romgi.torbox.v1";
    // Emulator checks must never read, overwrite or delete a real credential.
    #[cfg(feature = "device-smoke")]
    const ALIAS: &str = "dev.fatechopper.romgi.torbox.smoke";
    const SAVE_ERROR: &str = "Can't save TorBox key. Check storage.";
    const READ_ERROR: &str = "Can't read TorBox key. Reconnect.";

    struct Vault {
        vm: JavaVM,
        file: PathBuf,
    }
    static VAULT: OnceLock<Mutex<Vault>> = OnceLock::new();

    pub(crate) fn init(app: &AndroidApp) {
        // SAFETY: Android owns the process-wide VM. Never retain either activity.
        if let (Ok(vm), Some(folder)) = (
            unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) },
            app.internal_data_path(),
        ) {
            let file = folder.join(if cfg!(feature = "device-smoke") {
                "torbox-smoke.enc"
            } else {
                FILE
            });
            let _ = VAULT.set(Mutex::new(Vault { vm, file }));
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

    fn wrapping_key<'a>(env: &mut JNIEnv<'a>, create: bool) -> JavaResult<JObject<'a>> {
        let store = keystore(env)?;
        let alias = env.new_string(ALIAS)?;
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

    fn cipher<'a>(env: &mut JNIEnv<'a>, iv: Option<&[u8]>) -> JavaResult<JObject<'a>> {
        let key = wrapping_key(env, iv.is_none())?;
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

    pub(crate) fn load(_root: &Path) -> Result<Option<String>> {
        let vault = vault()?;
        let file = match File::open(&vault.file) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(READ_ERROR),
        };
        let mut data = Vec::new();
        file.take(record::LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| READ_ERROR)?;
        let (iv, encrypted) = record::split(&data)?;
        let token = vault
            .run(|env| {
                let cipher = cipher(env, Some(iv))?;
                finish(env, &cipher, encrypted)
            })
            .map_err(|_| READ_ERROR)?;
        let token = String::from_utf8(token).map_err(|_| READ_ERROR)?;
        if !valid_key(&token) {
            return Err(READ_ERROR);
        }
        Ok(Some(token))
    }

    pub(super) fn store(_root: &Path, key: &str) -> Result<()> {
        let vault = vault()?;
        let (iv, encrypted) = vault.run(|env| {
            let cipher = cipher(env, None)?;
            let raw = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
            let iv = env.convert_byte_array(JByteArray::from(raw))?;
            Ok((iv, finish(env, &cipher, key.as_bytes())?))
        })?;
        if iv.len() != record::IV || encrypted.len() != key.len() + record::TAG {
            return Err(SAVE_ERROR);
        }
        let tmp = vault.file.with_extension("tmp");
        let write = || -> io::Result<()> {
            let mut file = File::create(&tmp)?;
            file.write_all(&iv)?;
            file.write_all(&encrypted)?;
            file.sync_all()?;
            fs::rename(&tmp, &vault.file)
        };
        write().map_err(|_| {
            let _ = fs::remove_file(tmp);
            SAVE_ERROR
        })
    }

    pub(crate) fn clear(_root: &Path) -> Result<()> {
        let vault = vault()?;
        let mut removed = true;
        for file in [&vault.file, &vault.file.with_extension("tmp")] {
            if let Err(e) = fs::remove_file(file) {
                removed &= e.kind() == io::ErrorKind::NotFound;
            }
        }
        vault.run(|env| {
            let store = keystore(env)?;
            let alias = env.new_string(ALIAS)?;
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
            Err("Can't remove saved TorBox key.")
        }
    }

    #[cfg(feature = "device-smoke")]
    pub(crate) fn smoke_test() -> bool {
        static PASSED: OnceLock<bool> = OnceLock::new();
        *PASSED.get_or_init(|| {
            let Ok(file) = vault().map(|v| v.file.clone()) else {
                return false;
            };
            for path in [&file, &file.with_file_name(FILE)] {
                if path.try_exists().unwrap_or(true)
                    || path.with_extension("tmp").try_exists().unwrap_or(true)
                {
                    return false;
                }
            }
            let sample = "local-emulator-test-only";
            let root = Path::new(".");
            let round_trip = save(root, sample).is_ok()
                && matches!(load(root), Ok(Some(value)) if value == sample)
                && fs::read(file).is_ok_and(|bytes| {
                    !bytes.windows(sample.len()).any(|s| s == sample.as_bytes())
                });
            clear(root).is_ok() && matches!(load(root), Ok(None)) && round_trip
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
