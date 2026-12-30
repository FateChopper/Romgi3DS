//! One folder grant for both panels. The host owns the picker and a single
//! background copier. Android keeps the grant URI out of the Rust job store.
use super::*;
use crate::backend::Filing;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

const SERVICE: &str = "dev.fatechopper.romgi.RomFolders";
const FAILED: &str = "error|Could not copy. Retry from Library.";

fn copy(app: &AndroidApp, job: Filing) -> String {
    let Some(path) = job.path.to_str() else {
        return FAILED.into();
    };
    with_activity(app, |env, host| {
        let class = app_class(env, host, SERVICE)?;
        let path = env.new_string(path)?;
        let platform = env.new_string(job.folder)?;
        let result = env
            .call_static_method(
                class,
                "copy",
                "(Landroid/content/Context;Ljava/lang/String;JLjava/lang/String;J)Ljava/lang/String;",
                &[
                    host.into(),
                    (&path).into(),
                    (job.expected as i64).into(),
                    (&platform).into(),
                    (job.selection_id as i64).into(),
                ],
            )?
            .l()?;
        let text = JString::from(result);
        let status = String::from(env.get_string(&text)?);
        Ok(status)
    })
    .unwrap_or_else(|| FAILED.into())
}

pub(super) struct CopyTask {
    id: u64,
    result: Receiver<String>,
}

impl CopyTask {
    pub(super) fn start(app: &AndroidApp, job: Filing) -> Self {
        let (tx, result) = channel();
        let host = app.clone();
        let id = job.id;
        // A spawn failure disconnects the channel and follows the normal
        // failure path, including releasing the in-flight queue slot.
        let _ = std::thread::Builder::new()
            .name("romgi-roms".into())
            .spawn(move || {
                let _ = tx.send(copy(&host, job));
            });
        Self { id, result }
    }

    pub(super) fn finish(&self, model: &mut Model) -> bool {
        let result = match self.result.try_recv() {
            Ok(msg) => msg,
            Err(TryRecvError::Disconnected) => FAILED.into(),
            Err(TryRecvError::Empty) => return false,
        };
        let (status, message) = result.split_once('|').unwrap_or(("error", "Copy failed"));
        model.backend.filing_finished(self.id, status == "saved");
        model.hint = message.into();
        true
    }
}

pub(super) fn service(app: &AndroidApp, op: i32) -> String {
    service_action(app, SERVICE, op).unwrap_or_else(|| "error|Folder service unavailable".into())
}

// A loading state must not clear pending work on cold start. Only a settled
// response or a deliberate disconnect changes the queue's selection.
pub(super) fn apply(model: &mut Model, op: i32, status: &str) -> bool {
    let (state, text) = status
        .split_once('|')
        .unwrap_or(("error", "Folder unavailable"));
    let busy = state == "busy";
    let selection = text.split_once('|').and_then(|(id, name)| {
        let token = id.parse::<i64>().ok()?;
        (state == "ready" && token > 0 && !name.is_empty()).then_some((token as u64, name))
    });
    if !busy || op == 2 {
        model.backend.set_filing_enabled(selection.map(|v| v.0));
    }
    let ready = selection.is_some();
    let message = selection.map_or(text, |(_, name)| name);
    if model.folder_ready != ready || model.folder_status != message || model.folder_busy != busy {
        model.folder_busy = busy;
        model.folder_status = message.into();
        model.folder_ready = ready;
        // A bridge poll on startup or resume must not replay an unrelated
        // transition or discard a keyboard paste on the opposite display.
        if matches!(
            model.route,
            crate::model::Route::Settings | crate::model::Route::Transfer
        ) {
            model.serial += 1;
        }
    }
    if state == "error" {
        model.hint = message.into();
    }
    busy
}
