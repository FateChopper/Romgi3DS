//! User-requested copies to the system Downloads collection.
//! MediaStore owns name conflicts. Existing files are never opened for writing.
use crate::backend::ExportSource;
use android_activity::AndroidApp;
use jni::{
    errors::Error as JniError,
    objects::{JObject, JValue},
    JNIEnv, JavaVM,
};
use std::{
    fs::File,
    io,
    os::fd::FromRawFd,
    sync::mpsc::{channel, Receiver},
    thread,
};

pub fn save(app: &AndroidApp, job: ExportSource) -> Receiver<String> {
    let (tx, rx) = channel();
    let worker = tx.clone();
    let app = app.clone();
    if thread::Builder::new()
        .name("romgi-export".into())
        .spawn(move || {
            let status = match export(&app, &job) {
                Ok(()) => "Saved a copy to Downloads/Romgi",
                Err(Error::Source) => "File unavailable. Check your library.",
                Err(Error::Changed) => "File changed. Copy not saved.",
                Err(Error::Write) => "Could not save. Check free space.",
                Err(Error::Media) => "Downloads unavailable. Try again.",
            };
            let _ = worker.send(status.into());
        })
        .is_err()
    {
        let _ = tx.send("Could not start saving. Try again.".into());
    }
    rx
}

enum Error {
    Source,
    Changed,
    Write,
    Media,
}
impl From<JniError> for Error {
    fn from(_: JniError) -> Self {
        Self::Media
    }
}
type Result<T> = std::result::Result<T, Error>;

fn export(app: &AndroidApp, job: &ExportSource) -> Result<()> {
    let name = job
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Source)?;
    let mut source = job.open().ok_or(Error::Source)?;

    // SAFETY: the AndroidApp clone keeps its borrowed global Activity reference
    // valid for this worker. The JVM and Activity are owned by android-activity.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let result = env.with_local_frame(48, |env| {
        let resolver = env
            .call_method(
                &activity,
                "getContentResolver",
                "()Landroid/content/ContentResolver;",
                &[],
            )?
            .l()?;
        let collection = env
            .get_static_field(
                "android/provider/MediaStore$Downloads",
                "EXTERNAL_CONTENT_URI",
                "Landroid/net/Uri;",
            )?
            .l()?;
        let values = env.new_object("android/content/ContentValues", "()V", &[])?;
        for (k, v) in [
            ("_display_name", name),
            ("relative_path", "Download/Romgi/"),
        ] {
            let key = env.new_string(k)?;
            let value = env.new_string(v)?;
            env.call_method(
                &values,
                "put",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[(&key).into(), (&value).into()],
            )?;
        }
        pending(env, &values, 1)?;
        let item = env
            .call_method(
                &resolver,
                "insert",
                "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
                &[(&collection).into(), (&values).into()],
            )?
            .l()?;
        if item.is_null() {
            return Err(Error::Media);
        }

        // Make the row visible only after a complete, flushed copy.
        let result = write_and_publish(env, &resolver, &item, &mut source, job);
        if result.is_err() {
            let _ = env.exception_clear();
            let null = JObject::null();
            let _ = env.call_method(
                &resolver,
                "delete",
                "(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I",
                &[(&item).into(), (&null).into(), (&null).into()],
            );
        }
        result
    });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result
}

fn pending(env: &mut JNIEnv, values: &JObject, state: i32) -> Result<()> {
    let key = env.new_string("is_pending")?;
    let num = env.new_object("java/lang/Integer", "(I)V", &[JValue::Int(state)])?;
    env.call_method(
        values,
        "put",
        "(Ljava/lang/String;Ljava/lang/Integer;)V",
        &[(&key).into(), (&num).into()],
    )?;
    Ok(())
}

fn write_and_publish(
    env: &mut JNIEnv,
    resolver: &JObject,
    item: &JObject,
    source: &mut File,
    job: &ExportSource,
) -> Result<()> {
    let mode = env.new_string("w")?;
    let handle = env
        .call_method(
            resolver,
            "openFileDescriptor",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
            &[item.into(), (&mode).into()],
        )?
        .l()?;
    if handle.is_null() {
        return Err(Error::Write);
    }
    let fd = env.call_method(handle, "detachFd", "()I", &[])?.i()?;
    if fd < 0 {
        return Err(Error::Write);
    }
    // SAFETY: detachFd transfers the sole responsibility to close this fd to us.
    let mut dest = unsafe { File::from_raw_fd(fd) };
    job.copy_pending(source, &mut dest)
        .map_err(|error| match error.kind() {
            io::ErrorKind::InvalidData => Error::Changed,
            _ => Error::Write,
        })?;
    dest.sync_all().map_err(|_| Error::Write)?;
    drop(dest);

    let values = env.new_object("android/content/ContentValues", "()V", &[])?;
    pending(env, &values, 0)?;
    let null = JObject::null();
    let updated = env.call_method(
        resolver, "update",
        "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I",
        &[item.into(), (&values).into(), (&null).into(), (&null).into()],
    )?.i()?;
    if updated != 1 {
        return Err(Error::Media);
    }
    Ok(())
}
