use super::*;
use crate::backend::{
    raw_slug, switch_base_id, switch_cloud_id as cloud_id, switch_file_id as file_id,
    SWITCH_CATALOGS,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct SwitchFiles(BTreeMap<String, Vec<String>>);

impl From<Vec<String>> for SwitchFiles {
    fn from(names: Vec<String>) -> Self {
        let mut files = Self::default();
        for name in names {
            if let Some(id) = file_id(&name) {
                files
                    .0
                    .entry(id.to_ascii_uppercase())
                    .or_default()
                    .push(name);
            }
        }
        files
    }
}

impl Model {
    pub(super) fn retail_switch(&self) -> bool {
        self.backend.available
            && SWITCH_CATALOGS[..2]
                .iter()
                .any(|feed| feed.0 == self.backend.source)
    }

    pub(super) fn switch_title_id(&self) -> Option<&str> {
        if !self.retail_switch() || self.game.platform != "Nintendo Switch" {
            return None;
        }
        raw_slug(&self.game.slug, self.backend.slot).filter(|s| switch_base_id(s))
    }

    pub(crate) fn switch_file_screen(&self) -> bool {
        match self.route {
            Route::CatalogSources => self.retail_switch(),
            Route::Game => self.switch_title_id().is_some(),
            _ => false,
        }
    }

    pub(crate) fn set_switch_files(&mut self, files: Option<Result<SwitchFiles, String>>) {
        self.switch_files = files;
        if self.backend.matched_switch_only() {
            self.apply_switch_filter();
        }
    }

    fn local_switch(&self) -> Option<&SwitchFiles> {
        self.switch_files.as_ref()?.as_ref().ok()
    }

    pub(super) fn apply_switch_filter(&mut self) {
        let local = self
            .switch_files
            .as_ref()
            .and_then(|result| result.as_ref().ok());
        self.offset = 0;
        self.backend.filter_switch_files(
            local
                .into_iter()
                .flat_map(|f| f.0.keys().map(String::as_str)),
        );
    }

    pub(super) fn switch_window(
        &self,
        id: &str,
        first: usize,
        cursor: usize,
        count: usize,
    ) -> RowWindow {
        use Action::*;
        let b = &self.backend;
        let normalized;
        let id = if id.bytes().any(|c| c.is_ascii_lowercase()) {
            normalized = id.to_ascii_uppercase();
            normalized.as_str()
        } else {
            id
        };
        let library = b
            .switch_library
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let local = self
            .local_switch()
            .and_then(|f| f.0.get(id))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let matched = b.switch_cloud_matches(id);
        let cloud = matched.unwrap_or_default();
        // Keep the existing order and absolute indices across all three groups.
        let title = 1 + b.links.len();
        let saved = title + 1;
        let names = saved + library.len();
        let scan = names + local.len().min(9);
        let remote = scan + 1;
        let refresh = remote + cloud.len();
        let total = refresh + 2;
        let start = RowWindow::start(first, cursor, count, total);
        let items = (start..start.saturating_add(count).min(total))
            .map(|i| {
                if i == 0 {
                    self.game_save_row()
                } else if i < title {
                    self.game_link_row(i - 1)
                } else if i == title {
                    Row::new(
                        format!("Title ID   •   {id}"),
                        "Match this ID in a filename",
                        11,
                        Nothing,
                    )
                } else if i < names {
                    let job = &b.jobs[library[i - saved]];
                    Row::new(
                        &job.link.filename,
                        format!("Library   •   {}", bytes(job.total)),
                        3,
                        Job(job.id),
                    )
                } else if i < scan {
                    if i - names < 8 {
                        Row::new(&local[i - names], "On device   •   ROMs folder", 3, Nothing)
                    } else {
                        Row::new(
                            format!("{} more on device", local.len() - 8),
                            "See your ROMs folder",
                            3,
                            Nothing,
                        )
                    }
                } else if i == scan {
                    self.switch_folder_row(Some(id))
                } else if i < refresh {
                    let index = cloud[i - remote];
                    let link = &b.account.files[index];
                    Row::new(
                        &link.name,
                        format!("TorBox   •   {}   •   Review", bytes(link.size)),
                        26,
                        SwitchCloud(index),
                    )
                } else if i == refresh {
                    self.switch_account_row(matched.is_none())
                } else {
                    self.metadata_row()
                }
            })
            .collect();
        RowWindow {
            start,
            total,
            items,
        }
    }

    pub(super) fn switch_folder_row(&self, id: Option<&str>) -> Row {
        use Action::*;
        if !self.folder_ready || self.folder_busy {
            self.folder_row(None)
        } else if self.scanning_switch {
            Row::new(
                "Scanning ROMs folder…",
                "Checking filenames only",
                3,
                Nothing,
            )
        } else {
            let status = match &self.switch_files {
                None => "Check filenames for Switch title IDs".into(),
                Some(Err(message)) => message.clone(),
                Some(Ok(files)) if id.is_some_and(|id| !files.0.contains_key(id)) => {
                    "No local match for this ID".into()
                }
                Some(Ok(files)) => format!("{} unique title IDs found", files.0.len()),
            };
            Row::new("Scan ROMs folder", status, 3, ScanSwitch)
        }
    }

    pub(super) fn switch_account_row(&self, unmatched: bool) -> Row {
        let a = &self.backend.account;
        if !a.connected || a.busy {
            return self.torbox_shortcut();
        }
        let status = if unmatched && !a.files.is_empty() {
            "No match in recent ready files"
        } else {
            a.status
        };
        Row::new(
            "Check my TorBox files",
            status,
            26,
            Action::CheckSwitchFiles,
        )
    }

    pub(super) fn switch_action(&mut self, action: Action) {
        if !self.switch_file_screen() {
            return;
        }
        let a = &self.backend.account;
        match action {
            Action::ScanSwitch
                if self.folder_ready
                    && !self.folder_busy
                    && self.pending_folder.is_none()
                    && !self.scanning_switch =>
            {
                self.scan_switch_folder = true;
                self.scanning_switch = true;
                self.set_switch_files(None);
            }
            Action::CheckSwitchFiles if a.connected && !a.busy => {
                self.backend.account.refresh();
                if self.backend.matched_switch_only() {
                    self.apply_switch_filter();
                }
            }
            Action::MatchedSwitch if self.route == Route::CatalogSources => {
                self.apply_switch_filter();
                self.go(Route::Browse);
                self.cursor = 0;
            }
            Action::SwitchCloud(i) if self.route == Route::Game && a.connected && !a.busy => {
                if let (Some(id), Some(link)) = (self.switch_title_id(), a.files.get(i)) {
                    if cloud_id(link).is_some_and(|value| value.eq_ignore_ascii_case(id)) {
                        self.review_torbox(self.game.clone(), link.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Link, Target};
    const ID: &str = "0100ABCDEF123000";
    const LOCAL: &str = "Sample [0100abcdef123000].XCI";
    fn retail() -> Model {
        let mut m = super::super::tests::fixture();
        m.backend.available = true;
        m.backend.source = SWITCH_CATALOGS[0].0.into();
        m.game = Game {
            title: "Sample".into(),
            platform: "Nintendo Switch".into(),
            slug: format!("rg::{}::{ID}", m.backend.slot),
            ..Default::default()
        };
        m.go(Route::Game);
        m
    }
    #[test]
    fn switch_details_limit_formatting_to_the_visible_window() {
        let mut m = retail();
        m.backend.account.connected = true;
        m.backend.account.busy = false;
        let cloud = |file| Link {
            name: LOCAL.into(),
            filename: LOCAL.into(),
            size: 12,
            target: Some(Target::Cloud {
                torrent: 1,
                file,
                remote_name: Some(LOCAL.into()),
            }),
            ..Link::default()
        };
        m.backend.account.files = (0..250).map(cloud).collect();
        for id in 250..500 {
            m.backend.jobs.push(crate::backend::Job {
                id,
                state: State::Complete,
                game: m.game.clone(),
                done: 12,
                total: 12,
                error: String::new(),
                filing: None,
                path: Default::default(),
                link: cloud(id),
            });
        }
        m.backend.index_library();
        let hero = m.window(0, 251, 1);
        assert_eq!(hero.total, 505);
        assert_eq!(hero.items.len(), 1);
        assert_eq!(hero.get(251).unwrap().action, Action::Job(250));
        let controls = m.window(251, 254, 4);
        assert_eq!(controls.items.len(), 4);
        assert_eq!(controls.get(253).unwrap().action, Action::SwitchCloud(0));
        assert_eq!(controls.get(254).unwrap().action, Action::SwitchCloud(1));
        // A new completion hides only the matching cloud row.
        m.backend.jobs[0].link = cloud(0);
        m.backend.index_library();
        let refreshed = m.window(253, 253, 1);
        assert_eq!(refreshed.total, 504);
        assert_eq!(refreshed.get(253).unwrap().action, Action::SwitchCloud(1));
        assert_eq!(m.rows().len(), refreshed.total);
        m.game.slug.make_ascii_lowercase();
        assert_eq!(
            m.window(253, 253, 1).get(253).unwrap().action,
            Action::SwitchCloud(1)
        );
    }

    #[test]
    fn only_a_single_exact_base_token_in_a_game_filename_matches() {
        for ext in ["NSP", "nsz", "xCi", "xcz"] {
            assert_eq!(file_id(&format!("遊び [{ID}] [v0].{ext}")), Some(ID));
        }
        for name in [
            "Sample.nsp",
            "Sample [0100abcdef123800].nsp",
            "0100abcdef123001.xci",
            "x0100abcdef123000.nsp",
            "0100abcdef1230000.nsp",
            "0100abcdef123000.nsp.zip",
            "[0100abcdef123000] [0100abcdef122000].nsz",
            "dir/0100abcdef123000.xci",
        ] {
            assert_eq!(file_id(name), None, "{name}");
        }
    }

    #[test]
    fn browse_source_can_enable_and_clear_matches_on_both_retail_feeds() {
        for &(source, _, _) in &SWITCH_CATALOGS[..2] {
            let mut m = retail();
            m.backend.source = source.into();
            m.backend.sources.push(Default::default());
            m.set_switch_files(Some(Ok(vec![LOCAL.into()].into())));
            m.go(Route::Browse);
            for matched in [true, false] {
                for _ in 0..3 {
                    m.input(Key::Down);
                }
                assert_eq!(m.rows()[m.cursor].action, Action::Go(Route::CatalogSources));
                m.input(Key::Ok);
                assert_eq!(m.route, Route::CatalogSources);
                if matched {
                    m.input(Key::Down);
                    assert_eq!(m.rows()[m.cursor].action, Action::MatchedSwitch);
                }
                m.input(Key::Submit);
                assert_eq!((m.route, m.cursor), (Route::Browse, 0));
                assert_eq!(m.backend.matched_switch_only(), matched);
            }
        }
    }

    #[test]
    fn same_title_cloud_replacement_needs_redraw_then_explicit_review() {
        let mut m = retail();
        m.backend.account.connected = true;
        m.backend.account.busy = false;
        let cloud = |file| Link {
            name: LOCAL.into(),
            filename: LOCAL.into(),
            size: 12,
            target: Some(Target::Cloud {
                torrent: 1,
                file,
                remote_name: Some(LOCAL.into()),
            }),
            ..Default::default()
        };
        m.backend.account.files = vec![cloud(1)];
        m.cursor = 3;
        assert_eq!(m.rows()[3].action, Action::SwitchCloud(0));
        let ctx = egui::Context::default();
        let mut view = crate::view::View::new(&ctx);
        let draw = |view: &mut crate::view::View, m: &mut Model| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
                view.draw(ctx, m, Role::Solo, rect, 1.);
            });
        };
        draw(&mut view, &mut m);
        m.backend.account.files = vec![cloud(2)];
        let tap = Key::Tap(450., 425.);
        view.input(
            &mut m,
            &[tap, Key::Tap(815., 569.), Key::Ok, Key::Submit],
            1.,
            1.,
        );
        assert_eq!(m.route, Route::Game);
        assert!(m.cloud.pending.is_none());
        draw(&mut view, &mut m);
        view.input(&mut m, &[tap, Key::Ok, Key::Submit], 1., 1.1);
        assert_eq!(m.route, Route::TorBoxReview);
        assert_eq!(m.cloud.pending.as_ref(), Some(&(m.game.clone(), cloud(2))));
        draw(&mut view, &mut m);
        view.input(
            &mut m,
            &[Key::Tap(450., 235.), Key::Ok, Key::Submit],
            1.,
            1.2,
        );
        assert_eq!(m.route, Route::TorBoxReview);
        m.input(Key::Back);
        assert_eq!((m.route, m.cursor), (Route::Game, 3));
        assert!(m.cloud.pending.is_none() && m.backend.jobs.is_empty());
    }

    #[test]
    fn local_scan_is_explicit_and_disconnect_removes_matches() {
        let mut m = retail();
        m.act(Action::ScanSwitch);
        assert!(!m.scan_switch_folder);
        m.folder_ready = true;
        m.act(Action::ScanSwitch);
        assert!(m.scan_switch_folder && m.scanning_switch);
        m.scanning_switch = false;
        m.set_switch_files(Some(Ok(vec![LOCAL.to_owned(), "Sample.nsp".into()].into())));
        assert!(m
            .rows()
            .iter()
            .any(|r| r.label == LOCAL && r.action == Action::Nothing));
        m.go(Route::CatalogSources);
        m.act(Action::MatchedSwitch);
        assert_eq!(m.route, Route::Browse);
        assert!(m.backend.matched_switch_only());
        m.set_switch_files(None);
        m.go(Route::Game);
        assert!(!m.rows().iter().any(|r| r.label == LOCAL));
        m.act(Action::Clear);
        assert!(!m.backend.matched_switch_only());
    }

    #[test]
    fn completed_games_stay_matched_in_library_without_an_account() {
        let mut m = retail();
        for (id, state) in [(7, State::Paused), (8, State::Complete)] {
            m.backend.jobs.push(crate::backend::Job {
                id,
                state,
                game: m.game.clone(),
                done: 12,
                total: 12,
                error: String::new(),
                filing: None,
                path: Default::default(),
                link: Link {
                    filename: LOCAL.into(),
                    name: LOCAL.into(),
                    size: 12,
                    target: Some(Target::Cloud {
                        torrent: 1,
                        file: id,
                        remote_name: Some(LOCAL.into()),
                    }),
                    ..Default::default()
                },
            });
        }
        let mut legacy = m.backend.jobs[1].clone();
        legacy.id = 9;
        legacy.link.target = Some(Target::Cloud {
            torrent: 1,
            file: 9,
            remote_name: None,
        });
        assert!(cloud_id(&legacy.link).is_none());
        m.backend.jobs.push(legacy);
        m.backend.index_library();
        assert!(!m.backend.account.connected);
        let rows = m.rows();
        assert!(rows.iter().any(|r| r.action == Action::Job(8)));
        assert!(rows.iter().any(|r| r.action == Action::Job(9)));
        assert!(!rows.iter().any(|r| r.action == Action::Job(7)));
    }

    #[test]
    fn settings_refresh_retires_cloud_only_switch_results_before_reply() {
        for action in [
            TorBoxAction::Files,
            TorBoxAction::Check,
            TorBoxAction::Disconnect,
        ] {
            let mut m = retail();
            // The account worker has no key. Model one visible ready cloud
            // result, then withhold polling to simulate a delayed reply.
            m.backend.account.connected = true;
            m.backend.account.busy = false;
            m.backend.account.files.push(Link {
                name: LOCAL.into(),
                filename: LOCAL.into(),
                size: 12,
                target: Some(Target::Cloud {
                    torrent: 1,
                    file: 2,
                    remote_name: Some(LOCAL.into()),
                }),
                ..Default::default()
            });
            m.go(Route::CatalogSources);
            m.act(Action::MatchedSwitch);
            m.backend.games.push(m.game.clone());
            assert!(m.rows().iter().any(|r| r.action == Action::Open(0)));

            m.act(Action::Home);
            m.go(Route::Settings);
            m.go(Route::TorBox);
            if action == TorBoxAction::Disconnect {
                m.go(Route::TorBoxDisconnect);
                m.mark_visible_actions(std::iter::once((Action::Cloud(action), None)));
                m.ticks += 1.;
            }
            m.act(Action::Cloud(action));
            assert!(m.backend.account.busy && m.backend.account.files.is_empty());
            m.act(Action::Home);
            m.go(Route::Browse);
            assert!(m.backend.matched_switch_only());
            assert!(
                !m.rows().iter().any(|r| r.action == Action::Open(0)),
                "stale cloud-only match while {action:?} is pending"
            );
        }
    }

    #[test]
    fn only_a_current_exact_cloud_match_opens_transfer_review() {
        let mut m = retail();
        m.backend.account.connected = true;
        m.backend.account.busy = false;
        for name in ["Sample.nsp", LOCAL] {
            m.backend.account.files.push(Link {
                name: name.into(),
                filename: name.into(),
                size: 123,
                target: Some(Target::Cloud {
                    torrent: 1,
                    file: 2,
                    remote_name: Some(name.into()),
                }),
                ..Default::default()
            });
        }
        assert!(m.rows().iter().any(|r| r.action == Action::SwitchCloud(1)));
        m.act(Action::SwitchCloud(0));
        assert_eq!(m.route, Route::Game);
        let slug = std::mem::replace(
            &mut m.game.slug,
            format!("rg::{}::{ID}", m.backend.slot + 1),
        );
        m.act(Action::SwitchCloud(1));
        assert_eq!(m.route, Route::Game);
        m.game.slug = slug;
        m.backend.source = SWITCH_CATALOGS[2].0.into();
        m.act(Action::SwitchCloud(1));
        assert_eq!(m.route, Route::Game);
        m.backend.source = SWITCH_CATALOGS[1].0.into();
        m.act(Action::SwitchCloud(1));
        assert_eq!(m.route, Route::TorBoxReview);
        assert!(m.backend.jobs.is_empty());
    }
}
