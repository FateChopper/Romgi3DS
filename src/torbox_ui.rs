//! Cloud operations are opt-in. Browsing a catalog never submits its hashes.
use super::{bytes, Action, ApiProvider, Game, Model, Route, Row, PAGE};
use crate::backend::{Link, Target};

#[derive(Default)]
pub(super) struct TorBoxUi {
    pub(super) pending: Option<(Game, Link)>,
    offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TorBoxAction {
    Check,
    Files,
    Page(usize),
    Select(usize),
    Download,
    Fetch,
    Disconnect,
}

impl Model {
    // Never hand the key to the renderer or the font cache.
    pub fn masked_key(&self) -> String {
        if self.edit.is_empty() {
            if self.route == Route::GridKey {
                "Paste your SteamGridDB API key".into()
            } else {
                "Paste your TorBox API key".into()
            }
        } else {
            "•".repeat(self.edit.chars().count())
        }
    }

    pub(super) fn torbox_shortcut(&self) -> Row {
        let account = &self.backend.account;
        Row::new(
            "TorBox",
            if account.busy {
                account.status
            } else if account.connected {
                "My files and account settings"
            } else if account.cleanup_needed {
                "Check or remove the saved key"
            } else {
                "Connect with an API key"
            },
            26,
            Action::Go(Route::TorBox),
        )
    }

    pub(super) fn torbox_rows(&self) -> Vec<Row> {
        use Action::{Back, Cloud, Go};
        use Route::*;
        use TorBoxAction::*;
        let a = &self.backend.account;
        let get_keys = || {
            Row::new(
                "Get API keys",
                "Open TorBox in your browser",
                17,
                Action::GetKeys(ApiProvider::TorBox),
            )
        };
        match self.route {
            TorBox | TorBoxFiles if a.busy => {
                vec![Row::new("Please wait", "You can keep browsing", 26, Back)]
            }
            TorBox if a.connected => vec![
                Row::new(
                    "My files",
                    "Browse recent completed torrents",
                    26,
                    Cloud(Files),
                ),
                Row::new(
                    "Test connection",
                    "Check your saved API key",
                    17,
                    Cloud(Check),
                ),
                Row::new(
                    "Disconnect",
                    "Remove this device’s saved key",
                    22,
                    Go(TorBoxDisconnect),
                ),
                get_keys(),
            ],
            TorBox => {
                let mut rows = vec![Row::new(
                    "Enter API key",
                    "Copy it from Settings on torbox.app",
                    26,
                    Go(TorBoxKey),
                )];
                if a.cleanup_needed {
                    rows.push(Row::new(
                        "Remove saved key",
                        "Retry removing the key from this device",
                        22,
                        Go(TorBoxDisconnect),
                    ));
                }
                rows.push(Row::new("Back", "Keep using direct downloads", 21, Back));
                rows.push(get_keys());
                rows
            }
            TorBoxDisconnect => vec![
                Row::new(
                    if a.connected {
                        "Stay connected"
                    } else {
                        "Cancel"
                    },
                    "Return to TorBox",
                    21,
                    Back,
                ),
                Row::new(
                    if a.connected {
                        "Disconnect"
                    } else {
                        "Remove saved key"
                    },
                    "Pause TorBox downloads and forget the key",
                    22,
                    Cloud(Disconnect),
                ),
            ],
            TorBoxFiles => {
                let mut rows = vec![Row::new(
                    "Refresh",
                    "Check recent torrents for ready files",
                    26,
                    Cloud(Files),
                )];
                let start = self.cloud.offset;
                if start > 0 {
                    rows.push(Row::new(
                        "Previous page",
                        "",
                        21,
                        Cloud(Page(start.saturating_sub(PAGE))),
                    ));
                }
                for (i, link) in a.files.iter().enumerate().skip(start).take(PAGE) {
                    if let Some(Target::Cloud { torrent, file, .. }) = &link.target {
                        rows.push(Row::new(
                            &link.name,
                            format!(
                                "{}   •   Torrent #{torrent}   •   File #{file}",
                                bytes(link.size)
                            ),
                            20,
                            Cloud(Select(i)),
                        ));
                    }
                }
                if a.files.len() > start + PAGE {
                    rows.push(Row::new("Next page", "", 26, Cloud(Page(start + PAGE))));
                }
                rows
            }
            TorBoxReview => {
                let Some((_, link)) = &self.cloud.pending else {
                    return vec![Row::new("Back", "Select a file first", 21, Back)];
                };
                if matches!(link.target, Some(Target::Catalog { .. })) {
                    return vec![
                        Row::new(
                            format!("Cached only   •   {}", bytes(link.size)),
                            "Add only if already cached on TorBox",
                            26,
                            Cloud(Download),
                        ),
                        Row::new(
                            format!("Fetch and download   •   {}", bytes(link.size)),
                            "TorBox may fetch the whole pack and use a slot",
                            26,
                            Cloud(Fetch),
                        ),
                        Row::new("Cancel", "Leave the queue unchanged", 21, Back),
                    ];
                }
                let description = match &link.target {
                    Some(Target::Cloud {
                        torrent,
                        file,
                        remote_name,
                    }) => {
                        let identity = format!("Torrent #{torrent}   •   File #{file}");
                        if remote_name
                            .as_deref()
                            .is_some_and(|name| name != link.filename)
                        {
                            format!("{identity}   •   Save as {}", link.filename)
                        } else {
                            identity
                        }
                    }
                    _ => "Save this file from your TorBox account".into(),
                };
                vec![
                    Row::new(
                        format!("Download   •   {}", bytes(link.size)),
                        description,
                        26,
                        Cloud(Download),
                    ),
                    Row::new("Cancel", "Leave the queue unchanged", 21, Back),
                ]
            }
            _ => Vec::new(),
        }
    }

    pub fn torbox_heading(&self) -> &str {
        match self.route {
            Route::TorBoxReview => {
                self.cloud
                    .pending
                    .as_ref()
                    .map_or("File unavailable", |(_, l)| match &l.target {
                        Some(Target::Cloud {
                            remote_name: Some(name),
                            ..
                        }) => name.as_str(),
                        _ => &l.filename,
                    })
            }
            Route::TorBoxDisconnect => "Your downloaded files will stay on this device",
            _ => self.backend.account.status,
        }
    }

    pub(crate) fn review_torbox(&mut self, game: Game, link: Link) {
        if !self.backend.account.connected {
            self.go(Route::TorBox);
            return;
        }
        if self.backend.account.busy {
            self.hint = self.backend.account.status.into();
            return;
        }
        if self
            .backend
            .jobs
            .iter()
            .any(|j| j.same_download(&link) && !j.can_retry_miss(&link))
        {
            self.go(Route::Downloads);
            self.hint = "Already in Downloads or Library.".into();
            return;
        }
        self.cloud.pending = Some((game, link));
        self.go(Route::TorBoxReview);
    }

    pub(super) fn torbox_action(&mut self, action: TorBoxAction) {
        use TorBoxAction::*;
        let account = &self.backend.account;
        if account.busy || !(account.connected || action == Disconnect && account.cleanup_needed) {
            return;
        }
        let had_files = !account.files.is_empty();
        match action {
            Check => self.backend.account.check(),
            Disconnect if self.route == Route::TorBoxDisconnect => {
                self.backend.account.disconnect();
                self.back();
                self.cursor = 0;
            }
            Files => {
                self.cloud.offset = 0;
                self.backend.account.refresh();
                self.go(Route::TorBoxFiles);
                self.cursor = 0;
            }
            Page(offset) if offset < self.backend.account.files.len() => {
                self.cloud.offset = offset;
                self.cursor = 0;
                self.serial += 1;
            }
            Select(i) if self.route == Route::TorBoxFiles => {
                if let Some(link) = self.backend.account.files.get(i).cloned() {
                    if let Some(Target::Cloud { torrent, file, .. }) = link.target {
                        let game = Game {
                            slug: format!("torbox/{torrent}/{file}"),
                            title: link.name.clone(),
                            platform: "TorBox".into(),
                            ..Game::default()
                        };
                        self.review_torbox(game, link);
                    }
                }
            }
            Download | Fetch if self.route == Route::TorBoxReview => {
                if let Some((game, mut link)) = self.cloud.pending.take() {
                    link.allow_uncached =
                        action == Fetch && matches!(link.target, Some(Target::Catalog { .. }));
                    self.backend.enqueue(game, link);
                    self.back();
                    self.go(Route::Downloads);
                }
            }
            _ => {}
        }
        // Account requests clear the last listing immediately. Retire its
        // matches even if the user returns to Browse before the reply.
        if had_files && self.backend.account.files.is_empty() && self.backend.matched_switch_only()
        {
            self.apply_switch_filter();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::Game,
        model::{Key, Role},
        vault,
        view::View,
    };
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    fn session(connected: bool) -> (Model, PathBuf) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "romgi-cloud-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if connected {
            vault::save(&root, "synthetic-token").unwrap();
        }
        let mut m = Model::new(root.clone());
        wait(&mut m);
        assert_eq!(m.backend.account.connected, connected);
        (m, root)
    }

    fn wait(m: &mut Model) {
        let start = Instant::now();
        while m.backend.account.busy || m.backend.loading {
            m.poll();
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn file_list() -> Model {
        // Simulate the account UI only. The queue has no key to start a transfer.
        let (mut m, _) = session(false);
        m.backend.account.connected = true;
        m.backend.account.files.push(Link {
            target: Some(Target::Cloud {
                torrent: 1,
                file: 2,
                remote_name: Some("sample.zip".into()),
            }),
            name: "sample.zip".into(),
            filename: "sample.zip".into(),
            size: 6,
            ..Link::default()
        });
        m.act(Action::Go(Route::TorBoxFiles));
        m.input(Key::Down);
        m
    }

    fn draw(view: &mut View, ctx: &egui::Context, m: &mut Model, role: Role) {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, m, role, rect, 1.);
        });
        // Simulate a successful swap on the fixture's input clock.
        m.present_cloud_focus(view.cloud_focus(m), m.ticks);
    }

    fn catalog_review() -> Model {
        let (mut m, _) = session(false);
        m.backend.account.connected = true;
        m.review_torbox(
            Game::default(),
            Link {
                target: Some(Target::Catalog {
                    hash: "a".repeat(40),
                    path: "Pack/one.zip".into(),
                }),
                filename: "one.zip".into(),
                size: 6,
                ..Link::default()
            },
        );
        m
    }

    #[test]
    fn obsolete_swaps_cannot_authorize_cloud_focus() {
        let mut m = catalog_review();
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[], 1., 0.1);
        m.ticks = 1.;
        m.input(Key::Down);
        let layout = |view: &mut View, m: &mut Model| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.draw(ctx, m, Role::Controls, rect, 1.);
            });
            view.cloud_focus(m)
        };
        let obsolete = layout(&mut view, &mut m);
        assert!(obsolete.is_some());
        // Moving away and back at the very same timestamp leaves both the
        // cursor and picked time unchanged. The in-flight frame is obsolete.
        m.input(Key::Up);
        m.input(Key::Down);
        m.present_cloud_focus(obsolete, 1.1);
        view.input(&mut m, &[Key::Ok], 1., 1.2);
        assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 1));

        let old_page = layout(&mut view, &mut m);
        assert!(old_page.is_some());
        m.reset_panel_review();
        m.present_cloud_focus(old_page, 1.3);
        assert!(m.cloud_focus_since.is_none());
        assert!(layout(&mut view, &mut m).is_some());
        view.move_targets(0., 0.);
        assert!(view.cloud_focus(&m).is_none());
        let current = layout(&mut view, &mut m);
        m.present_cloud_focus(current, 1.4);
        assert_eq!(m.cloud_focus_since, Some(1.4));
    }

    #[test]
    fn catalog_fetch_rejects_confirmation_started_under_another_choice() {
        const ORIGIN: i64 = 10_000_000_000;
        for role in [Role::Controls, Role::Solo] {
            for confirm in [Key::Tap(815., 569.), Key::Ok, Key::Submit] {
                let mut m = catalog_review();
                m.set_input_origin(Some(ORIGIN));
                let ctx = egui::Context::default();
                let mut view = View::new(&ctx);
                draw(&mut view, &ctx, &mut m, role);
                view.input(&mut m, &[], 1., 0.);
                // Begin a press on Cached only. Focus changes to Fetch before
                // release (touch) or delivery (A, Start or Enter).
                let held = confirm.pressed_at(ORIGIN + 500_000_000);
                view.input(&mut m, &[Key::Down], 1., 0.6);
                draw(&mut view, &ctx, &mut m, role);
                view.input(&mut m, &[], 1., 0.61);
                view.input(&mut m, &[held], 1., 1.);
                assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 1));
                assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
                let fresh = confirm.pressed_at(ORIGIN + 1_100_000_000);
                view.input(&mut m, &[fresh], 1., 1.2);
                assert_eq!(m.route, Route::Downloads);
                assert!(m.cloud.pending.is_none());
            }
        }
    }

    #[test]
    fn stale_select_cannot_fetch_after_the_other_panel_moves_focus() {
        const ORIGIN: i64 = 10_000_000_000;
        for (movement, cursor, route) in
            [(Key::Down, 2, Route::Home), (Key::Up, 0, Route::Downloads)]
        {
            let mut m = catalog_review();
            m.linked = true;
            m.set_input_origin(Some(ORIGIN));
            m.input(Key::Down);
            assert_eq!(
                m.rows()[m.cursor].action,
                Action::Cloud(TorBoxAction::Fetch)
            );
            let (upper, lower) = (egui::Context::default(), egui::Context::default());
            let (mut hero, mut controls) = (View::new(&upper), View::new(&lower));
            draw(&mut controls, &lower, &mut m, Role::Controls);
            draw(&mut hero, &upper, &mut m, Role::Hero);
            controls.input(&mut m, &[], 1., 0.1);
            hero.input(&mut m, &[movement], 1., 1.);
            draw(&mut hero, &upper, &mut m, Role::Hero);
            assert_eq!(m.cursor, cursor);

            // The press starts after navigation, but the lower panel still
            // has the Select target for Fetch from its previous frame.
            let select = Key::Tap(815., 569.);
            let stale = select.pressed_at(ORIGIN + 1_010_000_000);
            controls.input(&mut m, &[stale], 1., 1.05);
            assert_eq!((m.route, m.cursor), (Route::TorBoxReview, cursor));
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());

            draw(&mut controls, &lower, &mut m, Role::Controls);
            let fresh = select.pressed_at(ORIGIN + 1_100_000_000);
            controls.input(&mut m, &[fresh], 1., 1.2);
            assert_eq!(m.route, route);
            assert!(m.cloud.pending.is_none());
        }
    }

    #[test]
    fn cloud_tap_must_begin_and_end_on_the_same_confirmation_target() {
        use crate::touch::{track, Touch};

        const ORIGIN: i64 = 10_000_000_000;
        for (role, ppp) in [(Role::Controls, 1.), (Role::Solo, 2.)] {
            for (x, start, end) in [
                (450., 241., 259.), // Cached only to Fetch
                (450., 339., 321.), // Cancel to Fetch
                (450., 259., 241.), // Fetch to Cached only
                (815., 545., 551.), // outside the footer to Select
            ] {
                let mut m = catalog_review();
                m.set_input_origin(Some(ORIGIN));
                let ctx = egui::Context::default();
                let mut view = View::new(&ctx);
                draw(&mut view, &ctx, &mut m, role);
                view.input(&mut m, &[], ppp, 0.1);
                let tap = |from, ns| {
                    let mut down = None;
                    track(&mut down, Touch::Down(x * ppp, from * ppp), false);
                    track(&mut down, Touch::Up(x * ppp, end * ppp, ns), false).unwrap()
                };
                // Less than 42 physical pixels of travel still counts as a tap.
                view.input(&mut m, &[tap(start, ORIGIN + 500_000_000)], ppp, 0.6);
                assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 0));
                assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());

                view.input(&mut m, &[tap(end + 1., ORIGIN + 700_000_000)], ppp, 0.8);
                assert_eq!(m.route, Route::Downloads);
                assert!(m.cloud.pending.is_none());
            }
        }
    }

    #[test]
    fn resize_cannot_move_fetch_under_a_tap_before_the_new_frame_swaps() {
        const ORIGIN: i64 = 10_000_000_000;
        let old = [1200, 810];
        let new = [960, 540];
        for role in [Role::Controls, Role::Solo] {
            let mut m = catalog_review();
            m.linked = role == Role::Controls;
            m.set_input_origin(Some(ORIGIN));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let frame = |view: &mut View, m: &mut Model, size: [u32; 2], time| {
                let points =
                    egui::vec2(size[0] as f32, size[1] as f32) / crate::graphics::scale(size);
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, points);
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    view.draw(ctx, m, role, rect, time);
                });
                view.cloud_focus(m)
            };
            let initial = frame(&mut view, &mut m, old, 0.);
            m.present_cloud_focus(initial, 0.);
            view.input(&mut m, &[], crate::graphics::scale(old), 0.1);
            let ppp = crate::graphics::scale(new);
            view.clear_resized_hits(old, new, 1.);
            view.input(&mut m, &[], ppp, 1.);
            let pending = frame(&mut view, &mut m, new, 1.);
            // Same physical pixels. Cached only at 1.5x, Fetch at 1x.
            let tap = Key::Tap(480., 315.);
            let held = tap.pressed_at(ORIGIN + 1_010_000_000);
            m.present_cloud_focus(pending, 1.02);
            view.input(&mut m, &[], ppp, 1.03);
            view.input(&mut m, &[held], ppp, 1.4);
            assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 0));
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
            view.input(&mut m, &[tap.pressed_at(ORIGIN + 1_450_000_000)], ppp, 1.5);
            assert_eq!(m.route, Route::Downloads);
        }
    }

    #[test]
    fn reversing_focus_cannot_slide_fetch_under_a_stationary_tap() {
        const ORIGIN: i64 = 10_000_000_000;
        let mut m = catalog_review();
        m.set_input_origin(Some(ORIGIN));
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[], 1., 0.1);
        view.input(&mut m, &[Key::Down], 1., 1.);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        // Reverse the animation. Before the new frame swaps, begin a
        // stationary tap at the bottom of the previous Cached only row.
        view.input(&mut m, &[Key::Up], 1., 1.01);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            view.draw(ctx, &mut m, Role::Controls, rect, 1.01);
        });
        let held = Key::Tap(450., 250.).pressed_at(ORIGIN + 1_011_000_000);
        m.present_cloud_focus(view.cloud_focus(&m), 1.02);
        view.input(&mut m, &[held], 1., 1.03);
        assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 0));
        assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
    }

    #[test]
    fn catalog_choice_rejects_same_batch_submit_but_allows_direct_taps_and_cancel() {
        for (tap, route) in [
            (Key::Tap(450., 210.), Route::Downloads),
            (Key::Tap(450., 290.), Route::Downloads),
            (Key::Tap(450., 370.), Route::Home),
            (Key::Back, Route::Home),
        ] {
            let mut m = catalog_review();
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            draw(&mut view, &ctx, &mut m, Role::Solo);
            view.input(&mut m, &[], 1., 0.);
            view.input(&mut m, &[Key::Down, Key::Ok, Key::Submit], 1., 0.5);
            assert_eq!((m.route, m.cursor), (Route::TorBoxReview, 1));
            view.input(&mut m, &[Key::Up], 1., 0.6);
            draw(&mut view, &ctx, &mut m, Role::Solo);
            let time = if route == Route::Home { 0.6 } else { 1. };
            view.input(&mut m, &[tap], 1., time);
            assert_eq!(m.route, route);
            assert!(m.cloud.pending.is_none());
        }
    }

    #[test]
    fn uncached_review_requires_a_fresh_visible_press_for_each_choice() {
        for role in [Role::Controls, Role::Solo] {
            let mut m = catalog_review();
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let cached = Action::Cloud(TorBoxAction::Download);
            let fetch = Action::Cloud(TorBoxAction::Fetch);
            assert_eq!(m.rows()[0].action, cached);
            assert_eq!(m.rows()[1].action, fetch);
            view.input(&mut m, &[], 1., 0.);
            m.act(fetch);
            assert_eq!(m.route, Route::TorBoxReview);
            draw(&mut view, &ctx, &mut m, role);
            let time = m.ticks + 0.01;
            view.input(&mut m, &[], 1., time);
            for action in [cached, fetch] {
                assert!(!m.accepts_press(action, None));
            }
            m.ticks += 0.25;
            for action in [cached, fetch] {
                assert!(m.accepts_press(action, None));
            }
            m.reset_panel_review();
            assert!(!m.accepts_press(fetch, None));
            draw(&mut view, &ctx, &mut m, role);
            let time = m.ticks + 0.01;
            view.input(&mut m, &[], 1., time);
            m.ticks += 0.25;
            m.act(fetch);
            assert_eq!(m.route, Route::Downloads);
        }
        let mut m = file_list();
        m.input(Key::Ok);
        assert_eq!(m.route, Route::TorBoxReview);
        assert!(!m
            .rows()
            .iter()
            .any(|r| r.action == Action::Cloud(TorBoxAction::Fetch)));
    }

    #[test]
    fn rapid_confirmation_waits_for_the_controls_frame_on_either_display() {
        let mut m = file_list();
        let (upper, lower) = (egui::Context::default(), egui::Context::default());
        let (mut hero, mut controls) = (View::new(&upper), View::new(&lower));
        hero.input(&mut m, &[Key::Ok, Key::Ok, Key::Submit], 1., 0.);
        assert_eq!(m.route, Route::TorBoxReview);
        draw(&mut hero, &upper, &mut m, Role::Hero);
        hero.input(&mut m, &[Key::Ok], 1., 1.);
        draw(&mut controls, &lower, &mut m, Role::Controls);
        controls.move_targets(0., 0.);
        controls.input(&mut m, &[Key::Submit], 1., 1.);
        assert_eq!(m.route, Route::TorBoxReview);
        assert!(m.cloud.pending.is_some());
        draw(&mut controls, &lower, &mut m, Role::Controls);
        controls.input(&mut m, &[Key::Ok, Key::Submit], 1., 2.);
        hero.input(&mut m, &[Key::Submit], 1., 2.1);
        assert_eq!(m.route, Route::TorBoxReview);
        assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
        controls.input(&mut m, &[], 1., 2.15);
        hero.input(&mut m, &[Key::Submit], 1., 2.25);
        assert_eq!(m.route, Route::Downloads);
        assert!(m.cloud.pending.is_none());
    }

    #[test]
    fn cloud_review_checks_when_each_press_began_even_after_delayed_delivery() {
        const ORIGIN: i64 = 74_811_000_000_000;
        for role in [Role::Controls, Role::Solo] {
            let mut m = file_list();
            m.set_input_origin(Some(ORIGIN));
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            let mut hero = View::new(&egui::Context::default());
            draw(&mut view, &ctx, &mut m, role);
            let footer = Key::Tap(815., 569.);
            let row = Key::Tap(450., 235.);
            // Hold the original Select footer while Start opens the review.
            let held = footer.pressed_at(ORIGIN + 900_000_000);
            view.input(
                &mut m,
                &[Key::Submit.pressed_at(ORIGIN + 1_000_000_000)],
                1.,
                1.,
            );
            assert_eq!(m.route, Route::TorBoxReview);
            draw(&mut view, &ctx, &mut m, role);
            view.input(&mut m, &[], 1., 1.1);
            draw(&mut view, &ctx, &mut m, role);
            // Delivery is late enough to pass the frame-time guard alone.
            view.input(
                &mut m,
                &[held, row.pressed_at(ORIGIN + 1_299_000_000)],
                1.,
                1.51,
            );
            assert_eq!(m.route, Route::TorBoxReview);
            let queued = [
                Key::Ok.pressed_at(ORIGIN + 1_010_000_000),
                Key::Submit.pressed_at(ORIGIN + 1_200_000_000),
            ];
            hero.input(&mut m, &queued, 1., 1.52);
            assert_eq!(m.route, Route::TorBoxReview);
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
            let fresh = if role == Role::Controls { footer } else { row };
            view.input(&mut m, &[fresh.pressed_at(ORIGIN + 1_550_000_000)], 1., 1.6);
            assert_eq!(m.route, Route::Downloads);
            assert!(m.cloud.pending.is_none());
        }
    }

    #[test]
    fn cloud_press_guard_leaves_cancel_and_back_available() {
        for cancel in [Key::Tap(450., 315.), Key::Submit, Key::Back] {
            let mut m = file_list();
            m.set_input_origin(Some(1_000_000_000));
            m.input(Key::Ok);
            m.input(Key::Down);
            let ctx = egui::Context::default();
            let mut view = View::new(&ctx);
            draw(&mut view, &ctx, &mut m, Role::Solo);
            view.input(&mut m, &[cancel.pressed_at(1_000_000_000)], 1., 1.);
            assert_eq!((m.route, m.cursor), (Route::TorBoxFiles, 1));
            assert!(m.cloud.pending.is_none() && m.backend.jobs.is_empty());
        }
    }

    #[test]
    fn stick_recovery_preempts_an_armed_cloud_download_in_either_order() {
        let tap = Key::Tap(450., 235.);
        for batch in [
            [Key::OneScreen, Key::Submit, tap],
            [tap, Key::Reconnect, Key::Ok],
        ] {
            let mut m = file_list();
            m.linked = true;
            m.input(Key::Ok);
            let ctx = egui::Context::default();
            let mut controls = View::new(&ctx);
            draw(&mut controls, &ctx, &mut m, Role::Controls);
            controls.input(&mut m, &[], 1., 0.);
            let serial = m.serial;
            assert_eq!(m.visible[0].map(|r| r.serial), Some(serial));
            controls.input(&mut m, &batch, 1., 1.);
            assert_ne!(m.serial, serial);
            controls.input(&mut m, &[Key::Submit], 1., 2.);
            assert_eq!(m.route, Route::TorBoxReview);
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
        }
    }

    #[test]
    fn hidden_cloud_review_cannot_authorize_the_replacement_panel() {
        for action in [Action::OneScreen, Action::Swap, Action::Reconnect] {
            let mut m = file_list();
            m.linked = true;
            m.input(Key::Ok);
            let ctx = egui::Context::default();
            let mut old = View::new(&ctx);
            draw(&mut old, &ctx, &mut m, Role::Controls);
            old.input(&mut m, &[], 1., 0.);
            assert_eq!(m.visible[0].map(|r| r.serial), Some(m.serial));
            m.act(action);
            m.linked = m.prefs.dual;
            let role = if m.linked { Role::Controls } else { Role::Solo };
            let mut new = View::new(&ctx);
            new.input(&mut m, &[Key::Ok], 1., 1.);
            draw(&mut new, &ctx, &mut m, role);
            new.input(&mut m, &[Key::Submit], 1., 1.01);
            new.input(&mut m, &[Key::Ok], 1., 1.19);
            assert_eq!(m.route, Route::TorBoxReview);
            assert!(m.cloud.pending.is_some() && m.backend.jobs.is_empty());
            new.input(&mut m, &[Key::Ok], 1., 1.25);
            assert_eq!(m.route, Route::Downloads);
        }
    }

    #[test]
    fn back_and_reopen_require_a_fresh_review_even_for_the_same_file() {
        let mut m = file_list();
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let tap_download = Key::Tap(450., 235.);
        draw(&mut view, &ctx, &mut m, Role::Solo);
        let tap_file = Key::Tap(450., 315.);
        view.input(&mut m, &[tap_file, tap_file, Key::Submit], 1., 0.);
        assert_eq!(m.route, Route::TorBoxReview);
        draw(&mut view, &ctx, &mut m, Role::Solo);
        view.input(&mut m, &[Key::Back], 1., 1.);
        assert_eq!((m.route, m.cursor), (Route::TorBoxFiles, 1));
        view.input(&mut m, &[Key::Submit, Key::Ok, tap_download], 1., 2.);
        assert_eq!(m.route, Route::TorBoxReview);
        view.input(&mut m, &[Key::Submit, tap_download], 1., 3.);
        assert_eq!(m.route, Route::TorBoxReview);
        draw(&mut view, &ctx, &mut m, Role::Solo);
        view.input(&mut m, &[tap_download], 1., 4.);
        assert_eq!(m.route, Route::TorBoxReview);
        view.input(&mut m, &[tap_download], 1., 4.25);
        assert_eq!(m.route, Route::Downloads);
    }

    #[test]
    fn torbox_settings_offer_the_provider_link_without_moving_existing_actions() {
        let (mut m, _) = session(false);
        m.go(Route::TorBox);
        for (connected, cleanup) in [(false, false), (false, true), (true, false)] {
            m.backend.account.connected = connected;
            m.backend.account.cleanup_needed = cleanup;
            let rows = m.rows();
            if connected {
                assert_eq!(rows[0].action, Action::Cloud(TorBoxAction::Files));
                assert_eq!(rows[1].action, Action::Cloud(TorBoxAction::Check));
                assert_eq!(rows[2].action, Action::Go(Route::TorBoxDisconnect));
            } else {
                assert_eq!(rows[0].action, Action::Go(Route::TorBoxKey));
                if cleanup {
                    assert_eq!(rows[1].action, Action::Go(Route::TorBoxDisconnect));
                }
                assert_eq!(rows[1 + usize::from(cleanup)].action, Action::Back);
            }
            let link = rows.last().unwrap();
            assert_eq!(link.label, "Get API keys");
            assert_eq!(link.action, Action::GetKeys(ApiProvider::TorBox));
            m.act(link.action);
            assert_eq!(m.key_page.take(), Some(ApiProvider::TorBox));
            assert_eq!(m.route, Route::TorBox);
        }
        m.go(Route::TorBoxDisconnect);
        let rows = m.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].action, Action::Back);
        assert_eq!(rows[1].action, Action::Cloud(TorBoxAction::Disconnect));
    }

    #[test]
    fn key_editor_never_displays_or_reuses_a_secret() {
        let (mut m, root) = session(false);
        for key in [
            Key::Left,
            Key::Ok,
            Key::Down,
            Key::Down,
            Key::Down,
            Key::Ok,
            Key::Ok,
        ] {
            m.input(key);
        }
        assert_eq!(m.route, Route::TorBoxKey);
        for c in "hidden".chars() {
            m.input(Key::Char(c));
        }
        assert_eq!(m.masked_key(), "••••••");
        m.input(Key::Submit);
        assert_eq!(m.route, Route::TorBox);
        assert!(m.edit.is_empty() && m.query.is_empty());
        assert!(!m.backend.account.busy && !m.backend.account.connected);
        assert!(vault::load(&root).unwrap().is_none());
        assert!(!m.torbox_heading().contains("hidden"));
        m.input(Key::Ok);
        m.input(Key::Char('x'));
        m.act(Action::Key(45));
        assert!(m.clipboard);
        m.input(Key::Home);
        assert!(!m.clipboard && m.edit.is_empty());
        m.input(Key::Search);
        assert!(m.edit.is_empty());
    }

    #[test]
    fn inaccessible_key_can_be_removed_only_after_confirmation() {
        let (mut m, root) = session(false);
        // Simulate an unreadable saved key without making a network request.
        vault::save(&root, "synthetic-token").unwrap();
        m.backend.account.cleanup_needed = true;
        m.act(Action::Go(Route::TorBox));
        m.act(Action::Cloud(TorBoxAction::Files));
        assert_eq!(m.route, Route::TorBox);
        assert_eq!(m.rows()[1].action, Action::Go(Route::TorBoxDisconnect));
        for key in [Key::Down, Key::Ok, Key::Ok] {
            m.input(key);
        }
        assert_eq!(m.route, Route::TorBox);
        assert!(vault::load(&root).unwrap().is_some());
        // The same pixels serve both the settings and confirmation rows.
        // A held tap from Settings must not remove the key on release.
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        m.set_input_origin(Some(0));
        draw(&mut view, &ctx, &mut m, Role::Solo);
        let row = Key::Tap(450., 315.);
        view.input(&mut m, &[Key::Ok], 1., 0.2);
        draw(&mut view, &ctx, &mut m, Role::Solo);
        view.input(&mut m, &[], 1., 0.3);
        view.input(&mut m, &[row.pressed_at(100_000_000)], 1., 0.6);
        assert_eq!(m.route, Route::TorBoxDisconnect);
        let crossed = Key::TimedTap((450., 266.), (450., 284.), 700_000_000);
        view.input(&mut m, &[crossed], 1., 0.8);
        assert_eq!(m.route, Route::TorBoxDisconnect);
        assert!(vault::load(&root).unwrap().is_some());
        view.input(&mut m, &[row.pressed_at(900_000_000)], 1., 1.);
        wait(&mut m);
        assert!(!m.backend.account.cleanup_needed);
        assert!(vault::load(&root).unwrap().is_none());
        assert_eq!(m.rows()[1].action, Action::Back);
    }

    #[test]
    fn disconnect_requires_confirmation_and_forgets_the_saved_key() {
        let (mut m, root) = session(true);
        m.act(Action::Go(Route::TorBox));
        for key in [Key::Down, Key::Down, Key::Ok, Key::Ok] {
            m.input(key);
        }
        assert_eq!(m.route, Route::TorBox);
        assert!(m.backend.account.connected);
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        m.set_input_origin(Some(0));
        m.linked = true;
        draw(&mut view, &ctx, &mut m, Role::Controls);
        // Deliver A, Down and Enter before the confirmation has drawn.
        let batch = [Key::Ok, Key::Down, Key::Submit].map(|key| key.pressed_at(100_000_000));
        view.input(&mut m, &batch, 1., 0.2);
        wait(&mut m);
        assert!(vault::load(&root).unwrap().is_some());
        assert_eq!((m.route, m.cursor), (Route::TorBoxDisconnect, 1));
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[], 1., 0.3);
        view.input(&mut m, &[Key::Ok.pressed_at(400_000_000)], 1., 0.6);
        assert_eq!(m.route, Route::TorBoxDisconnect);
        view.input(&mut m, &[Key::Back], 1., 0.7);
        assert_eq!((m.route, m.cursor), (Route::TorBox, 2));
        view.input(&mut m, &[Key::Ok, Key::Down], 1., 0.8);
        draw(&mut view, &ctx, &mut m, Role::Controls);
        view.input(&mut m, &[], 1., 0.9);
        m.act(Action::Swap);
        view.input(&mut m, &[Key::Submit], 1., 1.2);
        let mut replacement = View::new(&ctx);
        replacement.input(&mut m, &[Key::Ok], 1., 1.3);
        assert_eq!(m.route, Route::TorBoxDisconnect);
        draw(&mut replacement, &ctx, &mut m, Role::Controls);
        replacement.input(&mut m, &[], 1., 1.4);
        replacement.input(&mut m, &[Key::Submit.pressed_at(1_700_000_000)], 1., 1.8);
        wait(&mut m);
        assert_eq!(m.route, Route::TorBox);
        assert!(!m.backend.account.connected);
        assert!(vault::load(&root).unwrap().is_none());
        assert_eq!(m.rows()[0].action, Action::Go(Route::TorBoxKey));
    }

    #[test]
    fn catalog_requires_connection_and_explicit_review_before_enqueuing() {
        let (mut m, _) = session(false);
        m.game = Game {
            slug: "synthetic".into(),
            ..Game::default()
        };
        m.backend.links.push(Link {
            target: Some(Target::Catalog {
                hash: "a".repeat(40),
                path: "Pack/one.zip".into(),
            }),
            filename: "one.zip".into(),
            size: 6,
            ..Link::default()
        });
        m.act(Action::Go(Route::Game));
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.route, Route::TorBox);
        m.input(Key::Back);
        assert_eq!((m.route, m.cursor), (Route::Game, 1));
        m.backend.account.connected = true;
        m.input(Key::Ok);
        assert_eq!(m.route, Route::TorBoxReview);
        assert_eq!(m.torbox_heading(), "one.zip");
        m.input(Key::Back);
        assert!(m.backend.jobs.is_empty() && m.cloud.pending.is_none());
        assert_eq!((m.route, m.cursor), (Route::Game, 1));
    }

    #[test]
    fn cloud_selection_uses_stable_ids_and_returns_to_the_correct_page() {
        let (mut m, root) = session(true);
        m.backend.account.files = (0..=PAGE)
            .map(|i| Link {
                target: Some(Target::Cloud {
                    torrent: 27,
                    file: i as u64,
                    remote_name: Some(format!("file{i}.zip")),
                }),
                name: format!("file{i}.zip"),
                filename: format!("file{i}.zip"),
                size: 6,
                ..Link::default()
            })
            .collect();
        m.act(Action::Go(Route::TorBoxFiles));
        m.act(m.rows().last().unwrap().action);
        assert_eq!(m.rows().len(), 3);
        m.input(Key::Down);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.torbox_heading(), "file16.zip");
        assert_eq!(m.cloud.pending.as_ref().unwrap().0.slug, "torbox/27/16");
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!((m.route, m.cursor), (Route::TorBoxFiles, 2));
        assert!(m.cloud.pending.is_none() && m.backend.jobs.is_empty());
        vault::clear(&root).unwrap();
    }

    #[test]
    fn legacy_cloud_job_allows_fresh_review_of_the_exact_remote_name() {
        use crate::backend::{Job, State};
        let (mut m, root) = session(false);
        // Only populate the UI snapshots. No usable worker key, provider
        // requests or queue operations are involved in this review test.
        m.backend.account.connected = true;
        let raw = "sample!.zip";
        let local = "sample.zip";
        let fresh = Link {
            target: Some(Target::Cloud {
                torrent: 7,
                file: 9,
                remote_name: Some(raw.into()),
            }),
            name: raw.into(),
            filename: local.into(),
            size: 6144,
            ..Link::default()
        };
        let legacy = Link {
            target: Some(Target::Cloud {
                torrent: 7,
                file: 9,
                remote_name: None,
            }),
            name: local.into(),
            ..fresh.clone()
        };
        let job = Job {
            id: 8,
            game: Game {
                slug: "torbox/7/9".into(),
                ..Game::default()
            },
            link: legacy.clone(),
            done: 3,
            total: 6144,
            state: State::Failed,
            error: String::new(),
            filing: None,
            path: root.join("sample.zip"),
        };
        m.backend.jobs = vec![job.clone()];
        m.backend.account.files = vec![fresh.clone()];
        m.go(Route::TorBoxFiles);
        m.input(Key::Down);
        m.input(Key::Ok);
        assert_eq!(m.route, Route::TorBoxReview);
        assert_eq!(m.torbox_heading(), raw);
        assert_eq!(m.cloud.pending.as_ref().map(|(_, link)| link), Some(&fresh));
        let review = m.rows();
        assert_eq!(review[0].label, "Download   •   6.0 KiB");
        assert_eq!(
            review[0].hint,
            "Torrent #7   •   File #9   •   Save as sample.zip"
        );
        // Require the actual narrow solo panel to show those short strings,
        // including both remote and local names, without clipping.
        let ctx = egui::Context::default();
        let mut view = View::new(&ctx);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(686., 540.));
        let frame = ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| view.draw(ctx, &mut m, Role::Solo, rect, 1.),
        );
        for expected in [raw, review[0].label.as_str(), review[0].hint.as_str()] {
            assert!(
                frame.shapes.iter().any(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        text.galley.text() == expected
                            && !text.galley.elided
                            && rect.contains_rect(text.visual_bounding_rect())
                            && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                    } else {
                        false
                    }
                }),
                "review text not visible: {expected}"
            );
        }
        m.input(Key::Back);
        assert_eq!((m.route, m.cursor), (Route::TorBoxFiles, 1));
        assert_eq!(m.backend.jobs.len(), 1);
        assert_eq!(
            (m.backend.jobs[0].done, &m.backend.jobs[0].link),
            (3, &legacy)
        );
        // A legacy job that already completed still owns the same local
        // file. The UI and worker share the completed-job duplicate policy.
        m.backend.jobs[0].state = State::Complete;
        m.backend.jobs[0].done = 6144;
        m.input(Key::Ok);
        assert_eq!(m.route, Route::Downloads);
        assert!(m.cloud.pending.is_none());
        assert_eq!(m.hint, "Already in Downloads or Library.");
        m.back();
        assert_eq!((m.route, m.cursor), (Route::TorBoxFiles, 1));
        m.backend.jobs[0] = job.clone();
        // The fresh target is allowed to coexist with the legacy one; a
        // second selection of that same fresh target is still deduplicated.
        m.backend.jobs.push(Job {
            id: 9,
            link: fresh,
            ..job
        });
        m.input(Key::Ok);
        assert_eq!(m.route, Route::Downloads);
        assert!(m.cloud.pending.is_none());
        assert_eq!(m.hint, "Already in Downloads or Library.");
    }
}
