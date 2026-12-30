//! Both panels share one update operation. The Android host owns the
//! network, package validation, permissions and system installer.
use super::{Action, Model, Route, Row};

const AUTO_CHECK: i32 = 1;
const CHECK: i32 = 2;
const DOWNLOAD: i32 = 3;
const RETRY_INSTALL: i32 = 4;
const IDLE: &str = "Check for a newer version of Romgi3Ds";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Busy,
    Ready,
    Permission,
    Current,
    Error,
    Install,
}

pub(super) struct UpdateUi {
    pending: Option<i32>,
    phase: Phase,
    status: String,
    pub(super) revision: u64,
}

impl UpdateUi {
    pub(super) fn new(automatic: bool) -> Self {
        let mut ui = Self {
            pending: None,
            phase: Phase::Idle,
            status: IDLE.into(),
            revision: 0,
        };
        if automatic && !cfg!(feature = "device-smoke") && cfg!(any(target_os = "android", test)) {
            ui.request(AUTO_CHECK, "Checking for updates…");
        }
        ui
    }

    fn set(&mut self, phase: Phase, status: &str) {
        if self.phase != phase || self.status != status {
            self.phase = phase;
            status.clone_into(&mut self.status);
            self.revision += 1;
        }
    }

    fn request(&mut self, op: i32, status: &str) {
        self.pending = Some(op);
        self.set(Phase::Busy, status);
    }
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut values = [0; 3];
    for value in &mut values {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

impl Model {
    pub(crate) fn take_update_op(&mut self) -> Option<i32> {
        self.updates.pending.take()
    }

    pub(crate) fn set_update_status(&mut self, status: &str) {
        // A poll started by the host can finish while the lower panel has
        // just requested a new operation. Keep its controls disabled.
        if self.updates.pending.is_some() {
            return;
        }
        let (kind, message) = status.split_once('|').unwrap_or_default();
        let message = message.trim();
        let valid = !message.is_empty()
            && message.len() <= 256
            && !message.contains('|')
            && !message.chars().any(char::is_control);
        let phase = match kind {
            "idle" if valid => Phase::Idle,
            "busy" if valid => Phase::Busy,
            "current" if valid => Phase::Current,
            "permission" if valid => Phase::Permission,
            "error" if valid => Phase::Error,
            "install" if valid => Phase::Install,
            "ready"
                if valid
                    && version(message)
                        .zip(version(env!("CARGO_PKG_VERSION")))
                        .is_some_and(|(next, installed)| next > installed) =>
            {
                self.updates
                    .set(Phase::Ready, &format!("Version {message} available"));
                return;
            }
            _ => {
                self.updates
                    .set(Phase::Error, "Update status unavailable. Try again.");
                return;
            }
        };
        self.updates.set(phase, message);
    }

    pub fn update_status(&self) -> &str {
        &self.updates.status
    }

    pub fn update_notice(&self) -> Option<&str> {
        match self.updates.phase {
            Phase::Ready => Some(self.update_status()),
            Phase::Permission => Some("Continue app update"),
            _ => None,
        }
    }

    pub(super) fn update_rows(&self) -> Vec<Row> {
        let ui = &self.updates;
        let check = if ui.phase == Phase::Busy {
            Row::new(
                "Check now",
                "An operation is in progress",
                17,
                Action::Nothing,
            )
        } else {
            Row::new(
                "Check now",
                "Look for a new release on GitHub",
                17,
                Action::CheckUpdates,
            )
        };
        // Keep the download action in its own row, even when disabled.
        // Repeated presses on Check now must never turn into a download.
        let download = match ui.phase {
            Phase::Ready => Row::new(
                "Download update",
                "Android will ask before installing",
                2,
                Action::ApplyUpdate(ui.revision),
            ),
            Phase::Permission => Row::new(
                "Continue installation",
                "Retry after allowing installs in Android settings",
                2,
                Action::ApplyUpdate(ui.revision),
            ),
            phase => Row::new(
                "Download update",
                match phase {
                    Phase::Current => "You’re up to date",
                    Phase::Busy => "Please wait",
                    Phase::Install => "Waiting for Android",
                    _ => "Check for an update first",
                },
                2,
                Action::Nothing,
            ),
        };
        vec![
            check,
            download,
            Row::new(
                "Automatic checks",
                if self.prefs.auto_updates {
                    "On • Check at startup"
                } else {
                    "Off • Check manually"
                },
                9,
                Action::AutoUpdates,
            ),
            Row::new("Back", "Return to the previous screen", 21, Action::Back),
        ]
    }

    pub(super) fn update_action(&mut self, action: Action) {
        if self.route != Route::Updates {
            return;
        }
        let ui = &mut self.updates;
        match action {
            Action::CheckUpdates if ui.phase != Phase::Busy => {
                ui.request(CHECK, "Checking for updates…");
            }
            Action::ApplyUpdate(revision) if revision == ui.revision => match ui.phase {
                Phase::Ready => ui.request(DOWNLOAD, "Starting download…"),
                Phase::Permission => ui.request(RETRY_INSTALL, "Checking install permission…"),
                _ => {}
            },
            Action::AutoUpdates => {
                self.prefs.auto_updates = !self.prefs.auto_updates;
                if !self.prefs.auto_updates && ui.pending == Some(AUTO_CHECK) {
                    ui.pending = None;
                    ui.set(Phase::Idle, IDLE);
                }
                self.persist();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Key, Role},
        view::View,
    };

    fn session() -> Model {
        let mut m = super::super::tests::fixture();
        assert_eq!(
            m.take_update_op(),
            (!cfg!(feature = "device-smoke")).then_some(AUTO_CHECK)
        );
        assert_eq!(m.take_update_op(), None);
        m.set_update_status("idle|Check for updates");
        m
    }

    fn draw(view: &mut View, ctx: &egui::Context, m: &mut Model, role: Role) {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, m, role, rect, 1.);
        });
    }

    #[test]
    fn settings_positions_manual_retry_and_persisted_opt_out() {
        let mut m = session();
        m.input(Key::Left);
        m.input(Key::Ok);
        let rows = m.rows();
        assert_eq!(rows[2].action, Action::Rate);
        assert_eq!(rows[3].action, Action::Go(Route::TorBox));
        assert_eq!(rows[4].action, Action::Reconnect);
        assert_eq!(rows[5].action, Action::Go(Route::GridSettings));
        assert_eq!(rows[9].action, Action::Go(Route::Updates));
        for key in [Key::Next, Key::Next, Key::Down, Key::Ok] {
            m.input(key);
        }
        assert_eq!((m.route, m.cursor), (Route::Updates, 0));
        m.input(Key::Ok);
        m.input(Key::Submit);
        m.set_update_status("ready|99.0.0");
        assert_eq!(m.take_update_op(), Some(CHECK));
        assert_eq!(m.take_update_op(), None);
        assert!(m.update_notice().is_none());
        m.set_update_status("busy|Checking GitHub…");
        m.input(Key::Ok);
        assert_eq!(m.take_update_op(), None);
        m.set_update_status("error|Offline");
        assert_eq!(m.update_status(), "Offline");
        m.input(Key::Ok);
        assert_eq!(m.take_update_op(), Some(CHECK));
        m.set_update_status("current|Up to date");
        assert_eq!(m.rows()[1].action, Action::Nothing);
        m.input(Key::Down);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert!(!m.prefs.auto_updates);
        m.input(Key::Back);
        assert_eq!((m.route, m.cursor), (Route::Settings, 9));
        let root = m.root.clone();
        drop(m);
        let mut m = Model::new(root);
        assert!(!m.prefs.auto_updates);
        assert_eq!(m.take_update_op(), None);
        m.go(Route::Updates);
        m.input(Key::Ok);
        assert_eq!(m.take_update_op(), Some(CHECK));
    }

    #[test]
    fn update_and_permission_retry_each_require_a_fresh_visible_action() {
        let mut m = session();
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        m.set_update_status("ready|99.0.0");
        assert_eq!(m.route, Route::Home);
        assert!(m.update_notice().unwrap().contains("99.0.0"));
        draw(&mut view, &ctx, &mut m, Role::Controls);
        let open = Key::Tap(450., 31.);
        let apply = Key::Tap(450., 265.);
        view.input(&mut m, &[open, open, Key::Down, Key::Ok, apply], 1., 0.);
        assert_eq!((m.route, m.cursor), (Route::Updates, 1));
        assert_eq!(m.take_update_op(), None);
        draw(&mut view, &ctx, &mut m, Role::Hero);
        view.input(&mut m, &[Key::Ok], 1., 1.);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.move_targets(0., 0.);
        view.input(&mut m, &[Key::Submit], 1., 2.);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[Key::Ok, apply], 1., 3.);
        assert_eq!(m.take_update_op(), None);

        // A replaced release must not inherit the previous button or its timer.
        m.set_update_status("ready|99.0.1");
        view.input(&mut m, &[apply, Key::Ok], 1., 4.);
        assert_eq!(m.take_update_op(), None);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[apply], 1., 5.);
        assert_eq!(m.take_update_op(), None);
        m.set_update_status("ready|99.0.1");
        view.input(&mut m, &[apply, apply, Key::Ok], 1., 5.25);
        assert_eq!(m.take_update_op(), Some(DOWNLOAD));
        assert_eq!(m.take_update_op(), None);
        m.set_update_status("permission|Allow app installs, then retry");
        view.input(&mut m, &[apply, Key::Ok], 1., 6.);
        draw(&mut view, &ctx, &mut m, Role::Solo);
        view.input(&mut m, &[Key::Ok], 1., 7.);
        assert_eq!(m.take_update_op(), None);
        view.input(&mut m, &[Key::Submit, Key::Ok], 1., 7.25);
        assert_eq!(m.take_update_op(), Some(RETRY_INSTALL));
        m.set_update_status("install|Confirm in Android");
        view.input(&mut m, &[apply, Key::Ok], 1., 8.);
        assert_eq!(m.take_update_op(), None);
        m.input(Key::Back);
        assert_eq!(m.route, Route::Home);
    }

    #[test]
    fn hidden_update_requires_a_fresh_confirmation_after_recovery() {
        let ready = "ready|99.0.0";
        let retry = "permission|Retry";
        let tap = Key::Tap(660., 574.);
        for (status, op, recovery) in [
            (ready, DOWNLOAD, tap),
            (retry, RETRY_INSTALL, tap),
            (ready, DOWNLOAD, Key::OneScreen),
            (retry, RETRY_INSTALL, Key::Reconnect),
        ] {
            let mut m = session();
            m.linked = true;
            m.set_update_status(status);
            m.go(Route::Updates);
            m.input(Key::Down);
            let ctx = egui::Context::default();
            let mut controls = View::new(&ctx);
            draw(&mut controls, &ctx, &mut m, Role::Controls);
            controls.input(&mut m, &[], 1., 0.);
            assert!(m.visible[0].is_some());
            let mut hero = View::new(&ctx);
            draw(&mut hero, &ctx, &mut m, Role::Hero);
            let batch = [recovery, Key::Ok, Key::Submit];
            hero.input(&mut m, &batch, 1., 1.);
            assert_eq!(m.prefs.dual, recovery == Key::Reconnect);
            assert_eq!(m.take_update_op(), None);
            assert_eq!((m.route, m.cursor), (Route::Updates, 1));
            m.linked = false;
            let mut solo = View::new(&ctx);
            draw(&mut solo, &ctx, &mut m, Role::Solo);
            solo.input(&mut m, &[Key::Ok, Key::Submit], 1., 1.01);
            assert_eq!(m.take_update_op(), None);
            solo.input(&mut m, &[Key::Ok], 1., 1.25);
            assert_eq!(m.take_update_op(), Some(op));
        }
    }

    #[test]
    fn invalid_or_non_newer_status_never_offers_a_download() {
        let mut m = session();
        m.go(Route::Updates);
        for invalid in [
            "ready|",
            "ready|0.0.0",
            "ready|9.3",
            "ready|9.3.2.1",
            "ready|99.0.0|payload",
            "ready|99.0.0/extra",
            "permission|",
            "other|value",
            "invalid",
            concat!("ready|", env!("CARGO_PKG_VERSION")),
        ] {
            m.set_update_status(invalid);
            assert!(m.update_notice().is_none());
            assert_eq!(m.rows()[1].action, Action::Nothing);
            assert_eq!(m.take_update_op(), None);
        }
    }

    #[test]
    fn disabled_update_and_permission_retry_ignore_held_presses() {
        let row = Key::Tap(450., 265.);
        let footer = Key::Tap(815., 569.);
        for (status, op, fresh) in [
            ("ready|99.0.0", DOWNLOAD, row),
            ("ready|99.0.0", DOWNLOAD, Key::Ok),
            ("permission|Retry", RETRY_INSTALL, footer),
            ("permission|Retry", RETRY_INSTALL, Key::Submit),
        ] {
            let mut m = session();
            m.set_input_origin(Some(20_000_000_000));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            m.go(Route::Updates);
            m.set_update_status("busy|Checking");
            m.input(Key::Down);
            draw(&mut view, &ctx, &mut m, Role::Controls);
            assert_eq!(m.rows()[1].action, Action::Nothing);
            let held =
                [row, footer, Key::Ok, Key::Submit].map(|key| key.pressed_at(20_900_000_000));
            m.set_update_status(status);
            view.input(&mut m, &[], 1., 1.);
            draw(&mut view, &ctx, &mut m, Role::Controls);
            view.input(&mut m, &[], 1., 1.1);
            draw(&mut view, &ctx, &mut m, Role::Controls);
            view.input(&mut m, &held, 1., 1.51);
            view.input(&mut m, &[fresh.pressed_at(21_299_000_000)], 1., 1.52);
            assert_eq!(m.take_update_op(), None, "A held press started an update");
            view.input(&mut m, &[fresh.pressed_at(21_550_000_000)], 1., 1.6);
            assert_eq!(m.take_update_op(), Some(op));
        }
    }
}
