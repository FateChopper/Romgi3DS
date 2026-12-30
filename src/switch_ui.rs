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

    pub(super) fn switch_file_screen(&self) -> bool {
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

    pub(super) fn switch_file_rows(&self, rows: &mut Vec<Row>, id: Option<&str>) {
        use Action::*;
        if let Some(id) = id {
            rows.push(Row::new(
                format!("Title ID   •   {id}"),
                "Match this ID in a filename",
                11,
                Nothing,
            ));
            if let Some(entries) = self.backend.switch_library.get(id) {
                for &index in entries {
                    let job = &self.backend.jobs[index];
                    rows.push(Row::new(
                        &job.link.filename,
                        format!("Library   •   {}", bytes(job.total)),
                        3,
                        Job(job.id),
                    ));
                }
            }
            if let Some(names) = self.local_switch().and_then(|f| f.0.get(id)) {
                for name in names.iter().take(8) {
                    rows.push(Row::new(name, "On device   •   ROMs folder", 3, Nothing));
                }
                if names.len() > 8 {
                    rows.push(Row::new(
                        format!("{} more on device", names.len() - 8),
                        "See your ROMs folder",
                        3,
                        Nothing,
                    ));
                }
            }
        }
        if !self.folder_ready || self.folder_busy {
            rows.push(self.folder_row(None));
        } else if self.scanning_switch {
            rows.push(Row::new(
                "Scanning ROMs folder…",
                "Checking filenames only",
                3,
                Nothing,
            ));
        } else {
            let status = match &self.switch_files {
                None => "Check filenames for Switch title IDs".into(),
                Some(Err(message)) => message.clone(),
                Some(Ok(files)) if id.is_some_and(|id| !files.0.contains_key(id)) => {
                    "No local match for this ID".into()
                }
                Some(Ok(files)) => format!("{} unique title IDs found", files.0.len()),
            };
            rows.push(Row::new("Scan ROMs folder", status, 3, ScanSwitch));
        }
        let a = &self.backend.account;
        if !a.connected || a.busy {
            rows.push(self.torbox_shortcut());
            return;
        }
        let mut matched = false;
        if let Some(id) = id {
            for (i, link) in a.files.iter().enumerate() {
                if cloud_id(link).is_some_and(|value| value.eq_ignore_ascii_case(id)) {
                    matched = true;
                    if self.backend.switch_library.get(id).is_some_and(|entries| {
                        entries
                            .iter()
                            .any(|&i| self.backend.jobs[i].same_download(link))
                    }) {
                        continue;
                    }
                    rows.push(Row::new(
                        &link.name,
                        format!("TorBox   •   {}   •   Review", bytes(link.size)),
                        26,
                        SwitchCloud(i),
                    ));
                }
            }
        }
        let status = if id.is_some() && !matched && !a.files.is_empty() {
            "No match in recent ready files"
        } else {
            a.status
        };
        rows.push(Row::new(
            "Check my TorBox files",
            status,
            26,
            CheckSwitchFiles,
        ));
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
