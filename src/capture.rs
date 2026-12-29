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
            ("settings", vec![Key::Left, Key::Ok]),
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
    let mut output = std::io::BufWriter::with_capacity(2_500_000, std::io::stdout().lock());
    for id in 0..900 {
        let keys: &[Key] = match id {
            75 | 210 | 248 | 285 | 323 | 360 | 548 | 752 => &[Right],
            112 | 400 | 586 => &[Ok],
            180 | 504 | 715 => &[Back],
            625 | 663 => &[Down],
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
