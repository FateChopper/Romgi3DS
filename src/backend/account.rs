//! Only this worker and the queue have access to the key. Neither the UI nor
//! the persistent queue receives API response bodies or signed download URLs.
use super::{queue, torbox, Action, Keys, Link, Target};
use crate::vault;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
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
    status: &'static str,
    files: Vec<Link>,
}

pub(crate) struct Account {
    pub connected: bool,
    pub busy: bool,
    pub status: &'static str,
    pub files: Vec<Link>,
    commands: Sender<Command>,
    updates: Receiver<Update>,
}

impl Account {
    pub(super) fn start(root: PathBuf, queue: Sender<Action>) -> (Self, Receiver<Keys>) {
        let (commands, requests) = mpsc::channel();
        let (notices, updates) = mpsc::channel();
        let (ready, init) = mpsc::channel();
        thread::spawn(move || {
            let keys = Keys::default();
            let status = match vault::load(&root) {
                Ok(Some(key)) => {
                    *keys.write().unwrap() = Some(key);
                    "API key saved on this device"
                }
                Ok(None) => "Not connected",
                Err(e) => e,
            };
            let notify = |status, files| {
                let _ = notices.send(Update {
                    connected: keys.read().unwrap().is_some(),
                    status,
                    files,
                });
            };
            notify(status, Vec::new());
            let _ = ready.send(keys.clone());
            for command in requests {
                let mut files = Vec::new();
                let result = match command {
                    Command::Connect(key) => torbox::verify(&key)
                        .and_then(|_| vault::save(&root, &key))
                        .map(|()| {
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
                        vault::clear(&root).map(|()| "Disconnected")
                    }
                };
                notify(result.unwrap_or_else(|e| e), files);
            }
        });
        (
            Self {
                commands,
                updates,
                connected: false,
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
    queue::validated(Link {
        target: Some(Target::Cloud {
            torrent: file.torrent,
            file: file.file,
        }),
        name: file.name.clone(),
        filename: file.name,
        size: file.size,
        url: String::new(),
    })
}
