//! One folder grant for both panels. The host owns the picker, background
//! copier and read-only scans. Android keeps the grant URI out of Rust.
use super::*;
use crate::backend::Filing;
use crate::model::SwitchFiles;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

const SERVICE: &str = "dev.fatechopper.romgi.RomFolders";
const FAILED: &str = "error|Could not copy. Retry from Library.";

fn copy(app: &AndroidApp, job: Filing) -> String {
    let Some(path) = job.source.path.to_str() else {
        return FAILED.into();
    };
    with_activity(app, |env, host| {
        let class = app_class(env, host, SERVICE)?;
        let path = env.new_string(path)?;
        let platform = env.new_string(job.folder)?;
        let sha256 = match job.source.sha256 {
            Some(hash) => env.new_string(hash)?,
            None => JString::default(),
        };
        let result = env
            .call_static_method(
                class,
                "copy",
                "(Landroid/content/Context;Ljava/lang/String;JLjava/lang/String;JLjava/lang/String;)Ljava/lang/String;",
                &[
                    host.into(),
                    (&path).into(),
                    (job.source.expected as i64).into(),
                    (&platform).into(),
                    (job.selection_id as i64).into(),
                    (&sha256).into(),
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

const SCAN_FAILED: &str = "Could not scan the ROMs folder.";

fn switch_names(app: &AndroidApp, selection: u64) -> Result<Vec<String>, String> {
    let response = with_activity(app, |env, host| {
        let class = app_class(env, host, SERVICE)?;
        let result = env
            .call_static_method(
                class,
                "scanSwitch",
                "(Landroid/content/Context;J)Ljava/lang/String;",
                &[host.into(), (selection as i64).into()],
            )?
            .l()?;
        let text = JString::from(result);
        let status = String::from(env.get_string(&text)?);
        Ok(status)
    })
    .ok_or(SCAN_FAILED)?;
    match response.split_once('|') {
        Some(("ok", names)) => Ok(names.lines().map(String::from).collect()),
        Some(("error", message)) => Err(message.into()),
        _ => Err(SCAN_FAILED.into()),
    }
}

#[derive(Default)]
pub(super) struct SwitchScan {
    selection: Option<u64>,
    task: Option<Receiver<Result<SwitchFiles, String>>>,
}

impl SwitchScan {
    fn select(&mut self, model: &mut Model, selection: Option<u64>) {
        if self.selection != selection {
            self.selection = selection;
            // Drop the receiver before a previous selection's worker can
            // publish stale names, even if Android is still closing a cursor.
            self.task = None;
            model.scan_switch_folder = false;
            model.scanning_switch = false;
            model.set_switch_files(None);
        }
    }

    pub(super) fn poll(&mut self, app: &AndroidApp, model: &mut Model) {
        if std::mem::take(&mut model.scan_switch_folder) && self.task.is_none() {
            let Some(id) = self.selection else {
                model.scanning_switch = false;
                model.set_switch_files(Some(Err("Choose your ROMs folder first.".into())));
                return;
            };
            let (tx, rx) = channel();
            self.task = Some(rx);
            let host = app.clone();
            let _ = std::thread::Builder::new()
                .name("romgi-switch".into())
                .spawn(move || {
                    let _ = tx.send(switch_names(&host, id).map(SwitchFiles::from));
                });
        }
        let Some(rx) = &self.task else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(SCAN_FAILED.into()),
            Err(TryRecvError::Empty) => return,
        };
        self.task = None;
        model.scanning_switch = false;
        model.set_switch_files(Some(result));
    }
}

pub(super) fn service(app: &AndroidApp, op: i32) -> String {
    service_action(app, SERVICE, op).unwrap_or_else(|| "error|Folder service unavailable".into())
}

// A loading state must not clear pending work on cold start. Only a settled
// response or a deliberate disconnect changes the queue's selection.
pub(super) fn apply(model: &mut Model, scan: &mut SwitchScan, op: i32, status: &str) -> bool {
    let (state, text) = status
        .split_once('|')
        .unwrap_or(("error", "Folder unavailable"));
    let busy = state == "busy";
    let selection = text.split_once('|').and_then(|(id, name)| {
        let token = id.parse::<i64>().ok()?;
        (state == "ready" && token > 0 && !name.is_empty()).then_some((token as u64, name))
    });
    if !busy || op == 2 {
        let id = selection.map(|v| v.0);
        scan.select(model, id);
        model.backend.set_filing_enabled(id);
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
