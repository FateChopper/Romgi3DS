//! Only this worker and the queue have access to the key. Neither the UI nor
//! the persistent queue receives API response bodies or signed download URLs.
use super::{queue, torbox, Action, Keys, Link, Target};
use crate::vault;
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, Weak,
    },
    thread,
};

enum Command {
    Connect(String),
    Check,
    Files,
    Disconnect,
}

struct Update {
    connected: bool,
    cleanup_needed: bool,
    status: &'static str,
    files: Vec<Link>,
}

pub(crate) struct Account {
    _lifetime: Arc<()>,
    pub connected: bool,
    // Storage may still contain a key even when none is usable for requests.
    pub cleanup_needed: bool,
    pub busy: bool,
    pub status: &'static str,
    pub files: Vec<Link>,
    commands: Sender<Command>,
    updates: Receiver<Update>,
}

// Verification can outlive the account screen and even its entire session.
// Serialize storage only, checking ownership after the network wait so an old
// worker cannot restore or erase a newer session's credentials.
fn with_vault<T>(
    owner: &Weak<()>,
    operation: impl FnOnce() -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    static STORAGE: Mutex<()> = Mutex::new(());
    let _guard = STORAGE.lock().map_err(|_| "Can't access secure storage.")?;
    if owner.strong_count() == 0 {
        return Err("Session ended.");
    }
    operation()
}

impl Account {
    pub(super) fn start(root: PathBuf, queue: Sender<Action>) -> (Self, Receiver<Keys>) {
        Self::start_with_storage(root, queue, vault::load, vault::clear)
    }

    fn start_with_storage(
        root: PathBuf,
        queue: Sender<Action>,
        load: fn(&Path) -> Result<Option<String>, &'static str>,
        mut clear: impl FnMut(&Path) -> Result<(), &'static str> + Send + 'static,
    ) -> (Self, Receiver<Keys>) {
        let (commands, requests) = mpsc::channel();
        let (notices, updates) = mpsc::channel();
        let (ready, init) = mpsc::channel();
        let lifetime = Arc::new(());
        let owner = Arc::downgrade(&lifetime);
        thread::spawn(move || {
            let keys = Keys::default();
            let saved = with_vault(&owner, || load(&root));
            let mut cleanup_needed = saved.is_err();
            let status = match saved {
                Ok(Some(key)) => {
                    *keys.write().unwrap() = Some(key);
                    "API key saved on this device"
                }
                Ok(None) => "Not connected",
                Err(e) => e,
            };
            let notify = |status, files, cleanup_needed| {
                let _ = notices.send(Update {
                    connected: keys.read().unwrap().is_some(),
                    cleanup_needed,
                    status,
                    files,
                });
            };
            notify(status, Vec::new(), cleanup_needed);
            let _ = ready.send(keys.clone());
            for command in requests {
                let mut files = Vec::new();
                let result = match command {
                    Command::Connect(key) => torbox::verify(&key)
                        .and_then(|_| with_vault(&owner, || vault::save(&root, &key)))
                        .map(|()| {
                            cleanup_needed = false;
                            *keys.write().unwrap() = Some(key);
                            "Connected to TorBox"
                        }),
                    Command::Check | Command::Files => {
                        let current = keys.read().unwrap().clone();
                        match current {
                            Some(key) if matches!(command, Command::Files) => torbox::files(&key)
                                .map(|items| {
                                    files = items.into_iter().filter_map(cloud_link).collect();
                                    if files.is_empty() {
                                        "No compatible files are ready"
                                    } else {
                                        "Recent files ready to download"
                                    }
                                }),
                            Some(key) => torbox::verify(&key).map(|()| "Connection verified"),
                            None => Err("Connect to TorBox first"),
                        }
                    }
                    Command::Disconnect => {
                        *keys.write().unwrap() = None;
                        let _ = queue.send(Action::Disconnect);
                        let removed = with_vault(&owner, || clear(&root));
                        cleanup_needed = removed.is_err();
                        removed.map(|()| "Disconnected")
                    }
                };
                notify(result.unwrap_or_else(|e| e), files, cleanup_needed);
            }
        });
        (
            Self {
                _lifetime: lifetime,
                commands,
                updates,
                connected: false,
                cleanup_needed: false,
                busy: true,
                status: "Checking saved key…",
                files: Vec::new(),
            },
            init,
        )
    }

    pub(super) fn poll(&mut self) {
        while let Ok(update) = self.updates.try_recv() {
            self.busy = false;
            self.connected = update.connected;
            self.cleanup_needed = update.cleanup_needed;
            self.status = update.status;
            self.files = update.files;
        }
    }

    fn send(&mut self, command: Command, message: &'static str) {
        if self.busy {
            return;
        }
        self.files.clear();
        if self.commands.send(command).is_ok() {
            self.status = message;
            self.busy = true;
        } else {
            self.status = "Restart Romgi3Ds to reconnect.";
        }
    }

    pub fn connect(&mut self, key: String) {
        if self.connected || self.busy {
            return;
        }
        if !(8..=512).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic()) {
            self.status = "Check your API key and try again.";
            return;
        }
        self.send(Command::Connect(key), "Verifying API key…");
    }

    pub fn check(&mut self) {
        self.send(Command::Check, "Checking connection…");
    }

    pub fn refresh(&mut self) {
        self.send(Command::Files, "Looking for ready files…");
    }

    pub fn disconnect(&mut self) {
        self.send(Command::Disconnect, "Removing saved key…");
    }
}

fn cloud_link(file: torbox::CloudFile) -> Option<Link> {
    // Keep the exact remote filename for retry validation. Separately
    // derive the safe local filename from the same validated leaf.
    let filename = torbox::valid_cloud_name(&file.name)?;
    queue::validated(Link {
        allow_uncached: false,
        sha256: None,
        target: Some(Target::Cloud {
            torrent: file.torrent,
            file: file.file,
            remote_name: Some(file.name.clone()),
        }),
        name: file.name,
        filename,
        size: file.size,
        url: String::new(),
    })
}

#[cfg(test)]
#[test]
fn cloud_link_keeps_remote_name_but_sanitizes_local_destination() {
    let file = |name: &str| torbox::CloudFile {
        name: name.into(),
        size: 6,
        torrent: 13,
        file: 0,
    };
    let link = cloud_link(file("sample!.zip")).unwrap();
    assert_eq!(link.name, "sample!.zip");
    assert_eq!(link.filename, "sample.zip");
    assert_eq!(
        link.target,
        Some(Target::Cloud {
            torrent: 13,
            file: 0,
            remote_name: Some("sample!.zip".into()),
        })
    );
    let restored =
        queue::validated(serde_json::from_str(&serde_json::to_string(&link).unwrap()).unwrap())
            .unwrap();
    assert_eq!(restored, link);
    for bad in [
        "../sample.zip",
        "sample\n.zip",
        "sample\\.zip",
        "sample.exe",
        "sample\u{202e}.zip",
        &format!("sample{}.zip", "!".repeat(512)),
    ] {
        assert!(cloud_link(file(bad)).is_none());
    }
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn ended_session_cannot_replace_or_clear_a_newer_key() {
    let root = std::env::temp_dir().join(format!("romgi-account-{}", std::process::id()));
    let old = Arc::new(());
    let stale = Arc::downgrade(&old);
    drop(old);
    let current = Arc::new(());
    let active = Arc::downgrade(&current);
    with_vault(&active, || vault::save(&root, "test-current")).unwrap();
    assert!(with_vault(&stale, || vault::clear(&root)).is_err());
    assert_eq!(vault::load(&root).unwrap().as_deref(), Some("test-current"));
    with_vault(&active, || vault::clear(&root)).unwrap();
    assert!(with_vault(&stale, || vault::save(&root, "test-late")).is_err());
    assert!(vault::load(&root).unwrap().is_none());
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn unreadable_key_can_be_removed_after_a_failed_cleanup() {
    use std::time::{Duration, Instant};
    let (queue, events) = mpsc::channel();
    let mut first = true;
    let (mut account, init) = Account::start_with_storage(
        PathBuf::new(),
        queue,
        |_| Err("Read failed"),
        move |_| {
            if std::mem::take(&mut first) {
                Err("Removal failed")
            } else {
                Ok(())
            }
        },
    );
    let timeout = Duration::from_secs(3);
    let keys = init.recv_timeout(timeout).unwrap();
    account.poll();
    assert!(account.cleanup_needed && !account.connected && !account.busy);
    account.connect("short".to_owned());
    assert!(account.cleanup_needed);
    for retry in [true, false] {
        account.disconnect();
        assert!(matches!(
            events.recv_timeout(timeout),
            Ok(Action::Disconnect)
        ));
        let start = Instant::now();
        while account.busy {
            assert!(start.elapsed() < timeout);
            account.poll();
            thread::yield_now();
        }
        assert_eq!(account.cleanup_needed, retry);
        assert!(!account.connected && keys.read().unwrap().is_none());
    }
    assert_eq!(account.status, "Disconnected");
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn switch_cloud_index_expires_when_a_refresh_replaces_the_file_list() {
    use std::time::{Duration, Instant};
    let root = std::env::temp_dir().join(format!("switch-cloud-{}", std::process::id()));
    let mut b = super::Backend::new(root.clone());
    // Drain the initial library snapshot so it cannot hide stale account data.
    let deadline = Instant::now() + Duration::from_secs(8);
    while !b.queue_loaded || b.account.busy {
        assert!(Instant::now() < deadline);
        b.poll();
        thread::sleep(Duration::from_millis(5));
    }
    let (commands, requests) = mpsc::channel();
    let (updates, replies) = mpsc::channel();
    b.account.commands = commands;
    b.account.updates = replies;
    b.account.connected = true;
    let file = |id, title| {
        cloud_link(torbox::CloudFile {
            torrent: 1,
            file: id,
            size: 12,
            name: format!("Example [{title}].xci"),
        })
        .unwrap()
    };
    let old = "0100ABCDEF123000";
    let new = "0100ABCDEF124000";
    b.account.files = vec![file(1, old), file(2, old)];
    assert_eq!(b.switch_cloud_matches(old).unwrap(), &[0, 1]);
    b.account.refresh();
    assert!(matches!(requests.try_recv(), Ok(Command::Files)));
    assert!(b.account.busy && b.switch_cloud_matches(old).is_none());
    updates
        .send(Update {
            connected: true,
            cleanup_needed: false,
            status: "Ready",
            files: vec![file(3, new)],
        })
        .unwrap();
    b.poll();
    assert!(!b.account.busy && b.switch_cloud_matches(old).is_none());
    assert_eq!(b.switch_cloud_matches(new).unwrap(), &[0]);
    drop(b);
    let _ = std::fs::remove_dir_all(root);
}
