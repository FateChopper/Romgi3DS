//! Offscreen captures use the same ES3 shader, renderer and layout as Android.
use crate::{
    graphics::Surface,
    model::{Key, Model, Role},
};
use std::{fs, path::Path};
pub fn render(folder: &Path) -> Result<(), String> {
    std::env::set_var("EGL_PLATFORM", "surfaceless");
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut model = Model::new(folder.join("fixture"));
    model.set_update_status("current|Up to date");
    for (role, size) in [
        (Role::Controls, [1240, 1080]),
        (Role::Hero, [1920, 1080]),
        (Role::Solo, [1280, 720]),
        (Role::Hero, [3840, 2160]),
    ] {
        let mut s = unsafe { Surface::new(std::ptr::null_mut(), size) }?;
        let mut t = 1.;
        model.input(Key::Home);
        model.cursor = 0;
        for (name, keys) in [
            ("home", vec![]),
            ("options", vec![Key::Left]),
            ("settings", vec![Key::Ok]),
            ("updates", vec![Key::Next, Key::Next, Key::Down, Key::Ok]),
            ("music", vec![Key::Home, Key::Left, Key::Ok]),
            ("catalog", vec![Key::Home, Key::Left, Key::Ok]),
            ("search", vec![Key::Search]),
        ] {
            let f = s.layout(&mut model, role, t, &keys);
            s.render(f);
            let f = s.layout(&mut model, role, t + 0.4, &[]);
            s.render(f);
            s.pixels()
                .save(folder.join(format!("{role:?}-{}-{name}.png", size[0])))
                .map_err(|e| e.to_string())?;
            t += 1.;
            if size[0] == 3840 {
                break;
            }
        }
        s.swap()?;
    }
    Result::Ok(())
}

/// Deterministic two-pass playback for reviewing the real shaders, transitions,
/// typography and shared navigation without requiring a connected handheld.
pub fn reel(upper: bool) -> Result<(), String> {
    use std::io::Write;
    use Key::*;
    std::env::set_var("EGL_PLATFORM", "surfaceless");
    let role = if upper { Role::Hero } else { Role::Controls };
    let size = if upper { [960, 540] } else { [620, 540] };
    let mut surface = unsafe { Surface::new(std::ptr::null_mut(), size) }?;
    let root = std::env::temp_dir().join(format!("romgi-capture-{}", std::process::id()));
    let mut m = Model::new(root.clone());
    m.linked = true;
    // Open with the actual Settings / Other art on both displays.
    m.cursor = 7;
    let warmup = surface.layout(&mut m, role, 0.2, &[]);
    surface.render(warmup);
    let mut output = std::io::BufWriter::with_capacity(2_500_000, std::io::stdout().lock());
    for id in 0..900 {
        let keys: &[Key] = match id {
            140 | 220 => &[Right],
            282 | 635 => &[Ok],
            345 => &[Char('S')],
            367 => &[Char('k')],
            391 => &[Char('y')],
            452 | 818 => &[Back],
            506 | 562 => &[Left],
            709 | 751 => &[Down],
            _ => &[],
        };
        let frame = surface.layout(&mut m, role, 1. + id as f64 / 60., keys);
        surface.render(frame);
        for row in surface.raw().chunks_exact(size[0] as usize * 4).rev() {
            output.write_all(row).map_err(|e| e.to_string())?;
        }
    }
    drop(m);
    let _ = fs::remove_dir(root);
    Result::Ok(())
}

/// Sends the same actions to a pair of simultaneously live GLES contexts.
/// A failed renderer drops its channel so its peer cannot hang on a barrier.
pub fn dual_test() {
    use crate::{graphics, model::Route};
    use std::{
        sync::{mpsc, Arc, Mutex},
        thread,
    };
    std::env::set_var("EGL_PLATFORM", "surfaceless");
    let folder = std::env::temp_dir().join(format!("romgi-test-dual-{}", std::process::id()));
    let shared = Arc::new(Mutex::new(Model::new(folder.clone())));
    let (a, ra) = mpsc::channel::<()>();
    let (b, rb) = mpsc::channel::<()>();
    let workers =
        [(0, [1920, 1080], a, rb), (1, [1240, 1080], b, ra)].map(|(i, size, send, receive)| {
            let shared = shared.clone();
            thread::spawn(move || {
                let mut s = unsafe { Surface::new(std::ptr::null_mut(), size) }.unwrap();
                let sync = || {
                    send.send(()).unwrap();
                    receive.recv().unwrap();
                };
                let mut frames = std::collections::BTreeSet::new();
                let scale = graphics::scale(size);
                let steps = [
                    (vec![], Route::Home),
                    (vec![Key::Tap(81. * scale, 42. * scale)], Route::Settings),
                    (vec![Key::Down, Key::Ok], Route::Settings),
                    (vec![Key::Back, Key::Left, Key::Left, Key::Ok], Route::Music),
                    (vec![Key::Ok], Route::Music),
                    (vec![Key::Search], Route::Search),
                    (vec![Key::Char('A'), Key::Char('B')], Route::Search),
                    (vec![Key::Back, Key::Home], Route::Home),
                ];
                for (step, (keys, route)) in steps.iter().enumerate() {
                    for (tick, t) in [0., 0.1, 0.34].into_iter().enumerate() {
                        sync();
                        let mut m = shared.lock().unwrap();
                        let role = if (i == 0) ^ m.prefs.swap {
                            Role::Hero
                        } else {
                            Role::Controls
                        };
                        let focus = if step <= 2 { 1 } else { 0 };
                        let f = s.layout(
                            &mut m,
                            role,
                            1. + step as f64 + t,
                            if i == focus && tick == 0 { keys } else { &[] },
                        );
                        drop(m);
                        s.render(f);
                        s.swap().unwrap();
                        sync();
                    }
                    let m = shared.lock().unwrap();
                    assert_eq!(m.route, *route);
                    if step >= 2 {
                        assert!(m.prefs.swap)
                    }
                    if step >= 4 {
                        assert!(m.prefs.muted)
                    }
                    if step == 6 {
                        assert_eq!(m.edit, "AB")
                    }
                    drop(m);
                    frames.insert(s.raw().iter().step_by(101).map(|p| *p as u64).sum::<u64>());
                }
                assert!(frames.len() >= 4);
                sync();
                if i == 0 {
                    for t in [10., 10.4] {
                        let f = s.layout(&mut shared.lock().unwrap(), Role::Solo, t, &[]);
                        s.render(f);
                        s.swap().unwrap();
                    }
                    assert_eq!(s.raw().dimensions(), (1920, 1080));
                    // Reverse a navigation after 100 ms. A dropped outgoing
                    // layer once left the wallpaper empty on the next frame.
                    for (tick, keys) in [
                        (0, vec![Key::Ok]),
                        (10, vec![]),
                        (12, vec![Key::Back]),
                        (13, vec![]),
                    ] {
                        let frame = s.layout(
                            &mut shared.lock().unwrap(),
                            Role::Solo,
                            11. + tick as f64 / 120.,
                            &keys,
                        );
                        s.render(frame);
                        s.swap().unwrap();
                        let count = s
                            .raw()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .step_by(7)
                            .filter(|px| {
                                u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]) < 500
                            })
                            .count();
                        assert!(count > 200, "Blank transition on tick {tick}");
                    }
                }
            })
        });
    for worker in workers {
        worker.join().unwrap()
    }
    drop(shared);
    let _ = fs::remove_dir_all(folder);
}

/// Exercise populated screens without connecting to a catalog or remote host.
/// Supplying a directory also records the settled frame for visual review.
pub fn check_routes(captures: Option<&Path>) {
    use crate::backend::{Game as Entry, Job, Link, State};
    use crate::model::{Action, Route::*};
    std::env::set_var("EGL_PLATFORM", "surfaceless");
    let root = std::env::temp_dir().join(format!("romgi-routes-{}", std::process::id()));
    let mut m = Model::new(root.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    // Host rendering never contacts a release feed.
    let _ = m.take_update_op();
    m.set_update_status("current|Up to date");
    // The catalog and download queue initialize independently. Wait for both
    // before replacing their snapshots with the deterministic fixture.
    while m.backend.loading || m.backend.busy || !m.backend.queue_loaded {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
        m.poll();
    }
    m.poll();
    m.backend.games = [
        "Autumn Lake",
        "Cloud Harbor",
        "Crystal Caves",
        "Moonbeam Garden",
        "Seaside Stories",
        "Starline Express",
    ]
    .into_iter()
    .map(|title| Entry {
        slug: title.into(),
        title: title.into(),
        platform: "gba".into(),
        region: "EU,US".into(),
        art: String::new(),
    })
    .collect();
    m.backend.available = true;
    m.backend.status = "Catalog ready".into();
    m.backend.total = m.backend.games.len();
    m.backend.platforms = vec!["gb".into(), "gba".into()];
    m.backend.regions = vec!["EU".into(), "US".into()];
    m.game = m.backend.games[0].clone();
    m.prefs.stars = vec![m.game.clone()];
    m.job = 1;
    for (index, state) in [(0, State::Paused), (2, State::Complete)] {
        let game = m.backend.games[index].clone();
        let link = Link {
            allow_uncached: false,
            sha256: None,
            target: None,
            name: game.title.clone(),
            filename: format!("{}.zip", game.slug),
            size: 32_000_000,
            url: "https://example.org/a.zip".into(),
        };
        m.backend.jobs.push(Job {
            id: index as u64 + 1,
            game,
            state,
            done: if state == State::Complete {
                link.size
            } else {
                17_777_777
            },
            total: link.size,
            error: String::new(),
            filing: None,
            path: link.filename.clone().into(),
            link: link.clone(),
        });
        if index == 0 {
            m.backend.links.push(link);
        }
    }
    m.backend.index_library();
    let mut time = 2.;
    for (role, size) in [
        (Role::Controls, [744, 648]),
        (Role::Hero, [960, 540]),
        (Role::Solo, [960, 480]),
    ] {
        let mut s = unsafe { Surface::new(std::ptr::null_mut(), size) }.unwrap();
        m.linked = role != Role::Solo;
        m.act(Action::Home);
        m.cursor = 0;
        for route in [
            Home,
            Browse,
            Platform,
            Region,
            Game,
            Favorite,
            Source,
            EditSource,
            Downloads,
            Transfer,
            Confirm,
            Library,
            Search,
            Settings,
            Updates,
            Music,
            Catalogs,
            CatalogOptions,
            CatalogSources,
            ReviewCatalog,
            RemoveCatalog,
            LocalGuide,
            TorBox,
            TorBoxKey,
            TorBoxFiles,
            TorBoxReview,
            TorBoxDisconnect,
            GridSettings,
            GridKey,
            GridDisconnect,
        ] {
            let old = m.serial;
            if route == TorBoxReview {
                let mut link = m.backend.links[0].clone();
                link.target = Some(crate::backend::Target::Catalog {
                    hash: "0".repeat(40),
                    path: link.filename.clone(),
                });
                link.url.clear();
                m.backend.account.connected = true;
                m.review_torbox(m.game.clone(), link);
                m.backend.account.connected = false;
            } else {
                m.act(Action::Go(route));
            }
            assert_eq!(m.route, route);
            if route != Home {
                assert_ne!(old, m.serial);
            }
            for (step, delay) in [0., 0.105, 0.31].into_iter().enumerate() {
                let frame = s.layout(&mut m, role, time + delay, &[]);
                let focus = frame.cloud_focus;
                s.render(frame);
                s.swap().unwrap();
                m.present_cloud_focus(focus, time + delay);
                if route == TorBoxReview && step == 2 {
                    assert_eq!(focus.is_some(), role != Role::Hero);
                }
                if step > 0 {
                    let img = s.pixels();
                    // A transition must contain foreground content at both
                    // the midpoint and end, even on the pale control surface.
                    assert!(
                        img.pixels()
                            .filter(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) < 540)
                            .nth(150)
                            .is_some(),
                        "empty {role:?} {route:?}"
                    );
                    if let (2, Some(dir)) = (step, captures) {
                        img.save(dir.join(format!("{role:?}-{route:?}.png")))
                            .unwrap();
                    }
                }
            }
            if route == Downloads && role != Role::Hero {
                // A queue update can replace the selected job between a frame
                // and a tap on its Select footer. No transfers run in this fixture.
                let scale = crate::graphics::scale(size);
                let x = size[0] as f32 * 0.5;
                let select = Key::Tap(
                    x + ((x / scale - 40.).min(446.) - 45.) * scale,
                    size[1] as f32 - 31. * scale,
                );
                let serial = m.serial;
                m.job = 0;
                assert_eq!(m.rows()[0].action, Action::Job(3));
                m.backend.jobs.swap(0, 1);
                m.backend.index_library();
                assert_eq!(m.rows()[0].action, Action::Job(1));
                let frame = s.layout(&mut m, role, time + 0.45, &[select]);
                s.render(frame);
                s.swap().unwrap();
                assert_eq!(
                    (m.route, m.serial, m.cursor, m.job),
                    (Downloads, serial, 0, 0)
                );

                // The same tap after the replacement frame opens the new job.
                let frame = s.layout(&mut m, role, time + 0.65, &[select]);
                s.render(frame);
                s.swap().unwrap();
                assert_eq!((m.route, m.job), (Transfer, 1));
                m.act(Action::Back);
                m.backend.jobs.swap(0, 1);
                m.backend.index_library();
            }
            if route == Settings && role == Role::Hero {
                // Reach the recovery button without any input from the lower panel.
                let scale = crate::graphics::scale(size);
                let tap = Key::Tap(80. * scale, size[1] as f32 - 26. * scale);
                let original = m.prefs.swap;
                let frame = s.layout(&mut m, role, time + 0.45, &[tap]);
                s.render(frame);
                assert_ne!(m.prefs.swap, original);
                m.act(Action::Swap);
                assert_eq!(m.prefs.swap, original);
            }
            if route == Settings && role != Role::Hero {
                let scale = crate::graphics::scale(size);
                let x = size[0] as f32 * 0.5;
                let high = m.prefs.high;
                let rail = x + ((x / scale - 40.).min(446.) + 18.) * scale;
                for (n, (xx, yy, cursor)) in
                    [(x, 285., 2), (x, 285., 2), (rail, 450., m.rows().len() - 1)]
                        .into_iter()
                        .enumerate()
                {
                    let frame = s.layout(
                        &mut m,
                        role,
                        time + 0.45 + n as f64 * 0.15,
                        &[Key::Tap(xx, yy * scale)],
                    );
                    s.render(frame);
                    assert_eq!((m.route, m.cursor), (Settings, cursor));
                    assert_eq!(m.prefs.high, if n == 0 { !high } else { high });
                }
            }
            time += 1.;
        }
        m.act(Action::Home);
        for (step, sz) in [size, [640, 320], [620, 540], size].into_iter().enumerate() {
            s.size = sz;
            let f = s.layout(&mut m, Role::Solo, time + step as f64 / 120., &[]);
            s.render(f);
            s.swap().unwrap();
        }
        time += 1.;
    }
    drop(m);
    let _ = fs::remove_dir_all(root);
}
