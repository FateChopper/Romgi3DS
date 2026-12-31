//! Native activities and an optional touchable Presentation share the same session.
mod folders;
mod presentation;
use crate::{
    audio::Audio,
    display::{
        activity_session, launch_candidates, ActivityLaunch, Display, DisplayProbe, Panel, Retry,
        Route,
    },
    graphics::Surface,
    model::{ApiProvider, Key, Model, Role},
    touch::{gesture, track, Touch},
};
use android_activity::{
    input::{Axis, InputEvent, KeyAction, KeyMapChar, Keycode as K, MotionAction as M, Source},
    AndroidApp, InputStatus, MainEvent, PollEvent,
};
use jni::{
    errors::Result as JavaResult,
    objects::{JClass, JObject, JObjectArray, JString, JValue},
    JNIEnv, JavaVM,
};
use ndk::native_window::FrameRateCompatibility;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

fn next_id() -> usize {
    use std::{
        collections::hash_map::RandomState,
        hash::BuildHasher,
        sync::atomic::{AtomicUsize, Ordering},
    };
    // Android can replay an old companion Intent after process death. Start
    // each process at a fresh random offset, leaving room for the counter.
    static NEXT: std::sync::OnceLock<AtomicUsize> = std::sync::OnceLock::new();
    NEXT.get_or_init(|| AtomicUsize::new((RandomState::new().hash_one(()) as usize >> 1) | 1))
        .fetch_add(1, Ordering::Relaxed)
}

static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();
struct Session {
    model: Model,
    // Keep the startup route preference fixed across dual mode toggles.
    activity_first: bool,
    audio: Audio,
    start: Instant,
    panels: HashMap<usize, Panel>,
    export: Option<std::sync::mpsc::Receiver<String>>,
    opening: Option<crate::import::Task>,
    filing: Option<folders::CopyTask>,
    switch_scan: folders::SwitchScan,
}
impl Session {
    fn audio(&mut self) {
        let now = Instant::now();
        let enabled = Panel::any_audible(&self.panels, now);
        let pref = &self.model.prefs;
        self.audio
            .set(pref.volume as f32 / 100., enabled && !pref.muted);
    }
    fn role(&mut self, id: usize) -> Role {
        let panel = &self.panels[&id];
        let here = panel.display;
        let now = Instant::now();
        let other = self
            .panels
            .values()
            .find(|p| !p.retired && p.display != here && p.frames.visible(now));
        let linked = self.model.prefs.dual && panel.linked(&self.panels, now);
        if !linked && self.model.linked {
            self.model.display_status = "Second display lost • Retrying".into();
        }
        let was_linked = std::mem::replace(&mut self.model.linked, linked);
        if was_linked != linked {
            self.model.reset_panel_review();
        }
        let Some(other) = other.filter(|_| linked) else {
            return Role::Solo;
        };
        if !was_linked {
            let pair = [here.min(other.display), here.max(other.display)];
            let route = if panel.companion {
                panel.route
            } else {
                other.route
            };
            self.model.display_status =
                format!("{route:?} • Frames on {} and {}", pair[0], pair[1]);
        }
        if panel.hero(other) ^ self.model.prefs.swap {
            Role::Hero
        } else {
            Role::Controls
        }
    }
}
// SAFETY: AndroidApp's activity is a borrowed global reference. All transient
// JNI references live only for this call, including on an exception path.
fn with_activity<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut JNIEnv, &JObject) -> JavaResult<T>,
) -> Option<T> {
    unsafe {
        let vm = JavaVM::from_raw(app.vm_as_ptr().cast()).ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let activity = JObject::from_raw(app.activity_as_ptr().cast());
        let res = env.with_local_frame(48, |env| f(env, &activity));
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        res.map_err(|e| log::warn!("Android request failed: {e:?}"))
            .ok()
    }
}
// NativeActivity is a framework class. Use the application's class loader
// on this native thread, and never hold the shared panel lock across JNI.
fn app_class<'local>(
    env: &mut JNIEnv<'local>,
    host: &JObject,
    name: &str,
) -> JavaResult<JClass<'local>> {
    let loader = env
        .call_method(host, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(name)?;
    let class = env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[(&name).into()],
        )?
        .l()?;
    Ok(JClass::from(class))
}

fn service_action(app: &AndroidApp, service: &str, op: i32) -> Option<String> {
    with_activity(app, |env, host| {
        let class = app_class(env, host, service)?;
        let result = env
            .call_static_method(
                class,
                "action",
                "(Landroid/app/Activity;I)Ljava/lang/String;",
                &[host.into(), op.into()],
            )?
            .l()?;
        let text = JString::from(result);
        let result = String::from(env.get_string(&text)?);
        Ok(result)
    })
}

fn app_update(app: &AndroidApp, op: i32) -> String {
    service_action(app, "dev.fatechopper.romgi.AppUpdate", op)
        .unwrap_or_else(|| "error|Update service unavailable".into())
}

// Only the provider ID crosses over from the model. Never append a key,
// an editor value, or a catalog URL to the browser request.
fn key_page(app: &AndroidApp, provider: ApiProvider) -> bool {
    let url = match provider {
        ApiProvider::TorBox => "https://torbox.app/settings",
        ApiProvider::SteamGridDB => "https://www.steamgriddb.com/profile/preferences/api",
    };
    with_activity(app, |env, activity| {
        let text = env.new_string(url)?;
        let uri = env
            .call_static_method(
                "android/net/Uri",
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[(&text).into()],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[(&action).into(), (&uri).into()],
        )?;
        let category = env.new_string("android.intent.category.BROWSABLE")?;
        env.call_method(
            &intent,
            "addCategory",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[(&category).into()],
        )?;
        #[cfg(feature = "device-smoke")]
        {
            let _ = activity;
            let data = JString::from(
                env.call_method(&intent, "getDataString", "()Ljava/lang/String;", &[])?
                    .l()?,
            );
            if String::from(env.get_string(&data)?) != url {
                return Ok(false);
            }
            log::info!("API key page requested: {provider:?}");
        }
        #[cfg(not(feature = "device-smoke"))]
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[(&intent).into()],
        )?;
        Ok(true)
    })
    .unwrap_or(false)
}

// A transient Java lookup failure during a display transition is not evidence
// that Android moved the activity to display 0.
fn activity_display(app: &AndroidApp) -> Option<i32> {
    with_activity(app, |e, a| {
        let d = e
            .call_method(a, "getDisplay", "()Landroid/view/Display;", &[])?
            .l()?;
        e.call_method(&d, "getDisplayId", "()I", &[])?.i()
    })
    .filter(|id| *id >= 0)
}

fn display_info(app: &AndroidApp) -> (i32, Option<ActivityLaunch>) {
    let launch = with_activity(app, |e, a| {
        let intent = e
            .call_method(a, "getIntent", "()Landroid/content/Intent;", &[])?
            .l()?;
        let key = e.new_string("romgi.control")?;
        let other = e
            .call_method(
                &intent,
                "getBooleanExtra",
                "(Ljava/lang/String;Z)Z",
                &[(&key).into(), JValue::Bool(0)],
            )?
            .z()?;
        let launch = if other {
            let key = e.new_string("romgi.launch")?;
            let id = e
                .call_method(
                    &intent,
                    "getLongExtra",
                    "(Ljava/lang/String;J)J",
                    &[(&key).into(), JValue::Long(0)],
                )?
                .j()? as usize;
            let key = e.new_string("romgi.destination")?;
            let display = e
                .call_method(
                    &intent,
                    "getIntExtra",
                    "(Ljava/lang/String;I)I",
                    &[(&key).into(), JValue::Int(-1)],
                )?
                .i()?;
            Some(ActivityLaunch { id, display })
        } else {
            None
        };
        Ok(launch)
    })
    .flatten()
    .or_else(|| {
        // Companion is a private class, never an independent launcher task.
        // On failed/missing Intent data reject its stale identity, instead of
        // accidentally accepting it as an ordinary host on display 0.
        let private = with_activity(app, |e, a| {
            let class = e.get_object_class(a)?;
            let name = JString::from(
                e.call_method(class, "getName", "()Ljava/lang/String;", &[])?
                    .l()?,
            );
            let name = String::from(e.get_string(&name)?);
            Ok(name == "dev.fatechopper.romgi.Companion")
        })
        .unwrap_or(false);
        private.then_some(ActivityLaunch { id: 0, display: -1 })
    });
    let display = activity_display(app).unwrap_or(if launch.is_some() { -1 } else { 0 });
    (display, launch)
}
// Request a mode at the panel's native resolution. In particular, never
// request 120 from a 60 Hz companion just because the main panel supports it.
fn panel_hz(app: &AndroidApp, high: bool) -> f32 {
    with_activity(app, |e, a| {
        let display = e
            .call_method(a, "getDisplay", "()Landroid/view/Display;", &[])?
            .l()?;
        let current = e
            .call_method(&display, "getMode", "()Landroid/view/Display$Mode;", &[])?
            .l()?;
        let wh = |e: &mut JNIEnv, m: &JObject| -> JavaResult<(i32, i32)> {
            Ok((
                e.call_method(m, "getPhysicalWidth", "()I", &[])?.i()?,
                e.call_method(m, "getPhysicalHeight", "()I", &[])?.i()?,
            ))
        };
        let size = wh(e, &current)?;
        let modes = JObjectArray::from(
            e.call_method(
                &display,
                "getSupportedModes",
                "()[Landroid/view/Display$Mode;",
                &[],
            )?
            .l()?,
        );
        let mut rates = Vec::new();
        for i in 0..e.get_array_length(&modes)? {
            let object = e.get_object_array_element(&modes, i)?;
            let mode = e.auto_local(object);
            if wh(e, &mode)? == size {
                rates.push(e.call_method(&mode, "getRefreshRate", "()F", &[])?.f()?);
            }
        }
        Ok(crate::model::preferred_rate(&rates, high))
    })
    .unwrap_or(0.)
}
// Local JNI references and pending Java exceptions belong to a single
// probe/launch, not the whole display search. A disconnected or rejected panel
// must not poison the next route or display's JNI calls.
fn display_request<T>(
    env: &mut JNIEnv,
    f: impl FnOnce(&mut JNIEnv) -> JavaResult<T>,
) -> JavaResult<T> {
    let result = env.with_local_frame(32, f);
    if env.exception_check()? {
        env.exception_clear()?;
        return result.and(Err(jni::errors::Error::JavaException));
    }
    result
}

fn launch_activity(
    e: &mut JNIEnv,
    a: &JObject,
    dest: i32,
    launch_id: usize,
    replacing: bool,
) -> JavaResult<bool> {
    let class = e.get_object_class(a)?;
    let intent = e.new_object(
        "android/content/Intent",
        "(Landroid/content/Context;Ljava/lang/Class;)V",
        &[a.into(), (&class).into()],
    )?;
    let name = e.new_string("dev.fatechopper.romgi.Companion")?;
    e.call_method(
        &intent,
        "setClassName",
        "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
        &[a.into(), (&name).into()],
    )?;
    // Never reuse a task which is still processing finish().
    // LAUNCH_ADJACENT requests split-screen on a single display.
    let flags = if replacing { 0x18000000 } else { 0x10000000 };
    e.call_method(
        &intent,
        "addFlags",
        "(I)Landroid/content/Intent;",
        &[JValue::Int(flags)],
    )?;
    let key = e.new_string("romgi.control")?;
    e.call_method(
        &intent,
        "putExtra",
        "(Ljava/lang/String;Z)Landroid/content/Intent;",
        &[(&key).into(), JValue::Bool(1)],
    )?;
    let key = e.new_string("romgi.launch")?;
    e.call_method(
        &intent,
        "putExtra",
        "(Ljava/lang/String;J)Landroid/content/Intent;",
        &[(&key).into(), JValue::Long(launch_id as i64)],
    )?;
    let key = e.new_string("romgi.destination")?;
    e.call_method(
        &intent,
        "putExtra",
        "(Ljava/lang/String;I)Landroid/content/Intent;",
        &[(&key).into(), dest.into()],
    )?;
    let activity_service = e.new_string("activity")?;
    let activity_manager = e
        .call_method(
            a,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[(&activity_service).into()],
        )?
        .l()?;
    let allowed = e
        .call_method(
            &activity_manager,
            "isActivityStartAllowedOnDisplay",
            "(Landroid/content/Context;ILandroid/content/Intent;)Z",
            &[a.into(), dest.into(), (&intent).into()],
        )?
        .z()?;
    if !allowed {
        return Ok(false);
    }
    log::info!("Opening the companion window on display {dest}");
    let options = e
        .call_static_method(
            "android/app/ActivityOptions",
            "makeBasic",
            "()Landroid/app/ActivityOptions;",
            &[],
        )?
        .l()?;
    e.call_method(
        &options,
        "setLaunchDisplayId",
        "(I)Landroid/app/ActivityOptions;",
        &[dest.into()],
    )?;
    let bundle = e
        .call_method(&options, "toBundle", "()Landroid/os/Bundle;", &[])?
        .l()?;
    e.call_method(
        a,
        "startActivity",
        "(Landroid/content/Intent;Landroid/os/Bundle;)V",
        &[(&intent).into(), (&bundle).into()],
    )?;
    Ok(true)
}

fn open_other(
    app: &AndroidApp,
    probe: DisplayProbe,
    token: Option<usize>,
    launch_id: usize,
    automatic: bool,
    replacing: bool,
    status: std::sync::mpsc::Sender<(usize, String, Option<Route>)>,
) {
    let cloned = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let here = probe.here;
        // This work can sit in the Java queue across a reconnect. Never
        // dismiss a newer Presentation or launch a superseded Android task.
        let current = SESSION.get().is_some_and(|session| {
            let lock = session.lock().unwrap();
            lock.as_ref().is_some_and(|data| {
                data.model.prefs.dual
                    && data
                        .panels
                        .values()
                        .any(|owner| owner.can_launch(here, launch_id, token))
            })
        });
        if !current {
            return;
        }
        let mut attempted = None;
        presentation::close(&cloned);
        let result = with_activity(&cloned, |e, a| {
            let service = e.new_string("display")?;
            let manager = e
                .call_method(
                    a,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[(&service).into()],
                )?
                .l()?;
            let screens = JObjectArray::from(
                e.call_method(manager, "getDisplays", "()[Landroid/view/Display;", &[])?
                    .l()?,
            );
            let mut choices = Vec::new();
            let mut message = String::from("No second display detected");
            for i in 0..e.get_array_length(&screens)? {
                // The display can disappear while getDisplays() is being
                // traversed. Skip that entry instead of losing later ones.
                match display_request(e, |e| {
                    let display = e.get_object_array_element(&screens, i)?;
                    let dest = e.call_method(&display, "getDisplayId", "()I", &[])?.i()?;
                    if dest == here {
                        return Ok(None);
                    }
                    // Some panels initially report STATE_UNKNOWN. Let the launch
                    // policy decide, but leave sleeping and dozing displays alone.
                    let state = e.call_method(&display, "getState", "()I", &[])?.i()?;
                    if !matches!(state, 0 | 2) {
                        message = format!("Display {dest} is asleep");
                        return Ok(None);
                    }
                    let mode = e
                        .call_method(&display, "getMode", "()Landroid/view/Display$Mode;", &[])?
                        .l()?;
                    Ok(Some(Display {
                        id: dest,
                        width: e.call_method(&mode, "getPhysicalWidth", "()I", &[])?.i()?,
                        height: e.call_method(&mode, "getPhysicalHeight", "()I", &[])?.i()?,
                    }))
                }) {
                    Ok(Some(display)) => choices.push(display),
                    Ok(None) => (),
                    Err(error) => {
                        log::warn!("Could not inspect display entry {i}: {error:?}");
                        message = "Android launch failed".into();
                    }
                }
            }
            probe.destinations(&mut choices);
            let mut checking = None;
            attempted = launch_candidates(choices, token.is_some(), automatic, |screen, route| {
                let dest = screen.id;
                if checking != Some(dest) {
                    log::info!(
                        "Checking display {dest} ({} x {})",
                        screen.width,
                        screen.height
                    );
                    checking = Some(dest);
                }
                #[cfg(feature = "device-smoke")]
                log::info!("Trying {route:?} on display {dest}");
                // A public Presentation can work even if Android blocks
                // new tasks. Both routes run in independent JNI frames so an
                // exception in show() cannot poison the Activity fallback.
                let result = display_request(e, |e| match route {
                    Route::Presentation => presentation::open(e, a, dest, token.unwrap()),
                    Route::Activity => launch_activity(e, a, dest, launch_id, replacing),
                });
                match &result {
                    Ok(true) => message = format!("{route:?} • Waiting on display {dest}"),
                    Ok(false) if route == Route::Activity => {
                        message = format!("Android blocked display {dest}");
                        log::info!("Android declined activity launch on display {dest}");
                    }
                    Err(error) => {
                        log::warn!("{route:?} launch failed on display {dest}: {error:?}");
                        message = "Android launch failed".into();
                    }
                    _ => (),
                }
                result
            });
            Ok(message)
        });
        // A probe before the second display wakes must not consume the
        // dedicated launch attempt. Only alternate after a real attempt.
        let _ = status.send((
            launch_id,
            result.unwrap_or_else(|| "Android launch failed".into()),
            attempted,
        ));
    }));
}
fn paste(app: &AndroidApp) -> Option<String> {
    with_activity(app, |e, a| {
        let service = e.new_string("clipboard")?;
        let mgr = e
            .call_method(
                a,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&service).into()],
            )?
            .l()?;
        let clip = e
            .call_method(&mgr, "getPrimaryClip", "()Landroid/content/ClipData;", &[])?
            .l()?;
        if clip.is_null() {
            return Ok(String::new());
        }
        let item = e
            .call_method(
                clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[0.into()],
            )?
            .l()?;
        let chars = e
            .call_method(item, "getText", "()Ljava/lang/CharSequence;", &[])?
            .l()?;
        if chars.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(
            e.call_method(chars, "toString", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        let result = String::from(e.get_string(&text)?);
        Ok(result)
    })
}

#[derive(Default)]
struct Input {
    keys: Vec<Key>,
    touch: Option<(f32, f32)>,
    axis: Option<Key>,
}
impl Input {
    fn drain(&mut self, app: &AndroidApp) {
        if let Ok(mut events) = app.input_events_iter() {
            while events.next(|event| {
                let mut key = None;
                match event {
                    InputEvent::KeyEvent(k) => {
                        if k.action() != KeyAction::Down {
                            return InputStatus::Unhandled;
                        }
                        key = match k.key_code() {
                            K::DpadDown => Some(Key::Down),
                            K::DpadUp => Some(Key::Up),
                            K::DpadLeft => Some(Key::Left),
                            K::DpadRight => Some(Key::Right),
                            K::ButtonA | K::DpadCenter => Some(Key::Ok),
                            K::Back | K::Escape | K::ButtonB => Some(Key::Back),
                            K::ButtonL1 => Some(Key::Prev),
                            K::ButtonR1 => Some(Key::Next),
                            K::ButtonThumbl => Some(Key::OneScreen),
                            K::ButtonThumbr => Some(Key::Reconnect),
                            K::Enter | K::ButtonStart => Some(Key::Submit),
                            K::ButtonX => Some(Key::Search),
                            K::ButtonY => Some(Key::Star),
                            K::ButtonSelect => Some(Key::Home),
                            K::Del => Some(Key::Delete),
                            _ => match app
                                .device_key_character_map(k.device_id())
                                .and_then(|m| m.get(k.key_code(), k.meta_state()))
                            {
                                Ok(KeyMapChar::Unicode(c)) => Some(Key::Char(c)),
                                _ => None,
                            },
                        };
                        let Some(pressed) = key else {
                            return InputStatus::Unhandled;
                        };
                        if k.repeat_count() > 0
                            && matches!(
                                pressed,
                                Key::Back | Key::Ok | Key::Submit | Key::OneScreen | Key::Reconnect
                            )
                        {
                            return InputStatus::Handled;
                        }
                        key = Some(pressed.pressed_at(k.down_time()));
                    }
                    InputEvent::MotionEvent(m) if m.pointer_count() > 0 => {
                        let p = m.pointer_at_index(0);
                        if matches!(m.source(), Source::Joystick | Source::Gamepad) {
                            let x = p.axis_value(Axis::HatX) + p.x();
                            let y = p.axis_value(Axis::HatY) + p.y();
                            let next = if x.abs() > y.abs() && x.abs() > 0.55 {
                                Some(if x > 0. { Key::Right } else { Key::Left })
                            } else if y.abs() > 0.55 {
                                Some(if y > 0. { Key::Down } else { Key::Up })
                            } else {
                                None
                            };
                            if next != self.axis {
                                key = next;
                                self.axis = next;
                            }
                        } else {
                            let action = match m.action() {
                                _ if m.pointer_count() > 1 => Touch::Cancel,
                                M::Cancel => Touch::Cancel,
                                M::Down => Touch::Down(p.x(), p.y()),
                                M::Up => Touch::Up(p.x(), p.y(), m.down_time()),
                                _ => Touch::Other,
                            };
                            key = track(&mut self.touch, action, m.flags().window_is_obscured());
                        }
                    }
                    _ => return InputStatus::Unhandled,
                }
                if let Some(k) = key {
                    self.keys.push(k)
                }
                InputStatus::Handled
            }) {}
        }
    }
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    crate::vault::init(&app);
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("Romgi")
            .with_max_level(log::LevelFilter::Info),
    );
    #[cfg(feature = "device-smoke")]
    if crate::vault::smoke_test() {
        log::info!("Keystore round trip passed");
    } else {
        log::error!("Keystore round trip failed");
    }
    let mutex = SESSION.get_or_init(|| Mutex::new(None));
    let id = next_id();
    let (mut display, launch_id) = display_info(&app);
    let companion = launch_id.is_some();
    let mut document = with_activity(&app, crate::import::inspect).flatten();
    const OPENED: &[u8] = b"romgi.opened.1";
    let mut consumed = false;
    log::info!("Native window on display {display}, companion={companion}");
    if let Some(launch) = launch_id {
        if launch.display != display || launch.display < 0 {
            log::warn!(
                "Rejecting companion launch requested on display {} but assigned display {display}",
                launch.display
            );
        }
    }
    // NDK down_time() and System.nanoTime() share a monotonic time base.
    // Pair that clock with the session's Instant once, outside the panel lock.
    let mut start = Instant::now();
    let input_origin_ns = with_activity(&app, |env, _| {
        start = Instant::now();
        env.call_static_method("java/lang/System", "nanoTime", "()J", &[])?
            .j()
    });
    let companion = {
        let mut lock = mutex.lock().unwrap();
        let launch = launch_id.filter(|_| document.is_none());
        let Some(data) = activity_session(&mut lock, launch, || {
            let mut model = Model::new(
                app.external_data_path()
                    .or_else(|| app.internal_data_path())
                    .expect("App files directory"),
            );
            model.set_input_origin(input_origin_ns);
            Session {
                activity_first: model.prefs.activity_first,
                model,
                audio: Audio::new(),
                start,
                panels: HashMap::new(),
                export: None,
                opening: None,
                filing: None,
                switch_scan: folders::SwitchScan::default(),
            }
        }) else {
            // A stale companion has no host. Release the session lock before
            // calling Android and keep acknowledging lifecycle events until
            // the task is destroyed, even if a real host starts meanwhile.
            drop(lock);
            let finishing = with_activity(&app, |e, a| {
                e.call_method(a, "finish", "()V", &[]).map(|_| ())
            });
            if finishing.is_none() {
                // NativeActivity glue requests finish when android_main returns.
                return;
            }
            let mut destroyed = false;
            while !destroyed {
                app.poll_events(None, |event| {
                    if matches!(event, PollEvent::Main(MainEvent::Destroy)) {
                        destroyed = true;
                    }
                });
            }
            return;
        };
        // Files launches a standard Activity with a transient grant.
        // Leave the previous grant intact while a copy is already running.
        let busy = document.is_some() && data.opening.is_some();
        let panel = Panel::attach_activity(
            &mut data.panels,
            display,
            launch,
            data.model.prefs.dual,
            busy,
        );
        if busy {
            data.model.hint = "A catalog is already opening. Try again shortly.".into();
            document = None;
        }
        if !companion && panel.companion && !panel.retired {
            log::info!("Managing independently launched window on display {display} as companion");
        }
        let managed = panel.companion;
        data.panels.insert(id, panel);
        // Attaching a new owner can retire a previously audible window.
        data.audio();
        managed
    };
    #[cfg(feature = "device-smoke")]
    if !companion && app_update(&app, 5) == "tested|OK" {
        log::info!("Update self-test passed");
    }
    #[cfg(feature = "device-smoke")]
    if !companion && folders::service(&app, 5) == "tested|OK" {
        log::info!("ROMs folder self-test passed");
    }
    let mut folder_poll = Some(Instant::now());
    let mut running = true;
    let mut update_poll = Some(Instant::now());
    let mut finishing = false;
    let mut input = Input::default();
    let mut renderer: Option<Surface> = None;
    let mut rate: Option<bool> = None;
    let mut started = false;
    let mut active = false;
    let mut retry_surface = Instant::now();
    let mut retry = Retry::Detect;
    let (result_tx, result_rx) = std::sync::mpsc::channel::<(usize, String, Option<Route>)>();
    let mut verify_panel = Instant::now() + Duration::from_secs(1);
    while running {
        let timeout = if renderer.is_some() && active && !finishing {
            Duration::ZERO
        } else {
            Duration::from_millis(100)
        };
        let mut drain = false;
        let mut discard_input = !active;
        app.poll_events(Some(timeout), |event| {
            let PollEvent::Main(main) = event else { return };
            match main {
                MainEvent::InitWindow { .. } => {
                    // Drop buffered events with the old EGL context. They may
                    // target stale TorBox review hit areas after recreation.
                    input = Input::default();
                    renderer = None;
                    retry_surface = Instant::now();
                }
                MainEvent::TerminateWindow { .. } => {
                    input = Input::default();
                    renderer = None;
                }
                MainEvent::InputAvailable => drain = true,
                MainEvent::ConfigChanged { .. } | MainEvent::WindowResized { .. } => {
                    verify_panel = Instant::now();
                    rate = None;
                }
                MainEvent::Destroy => running = false,
                MainEvent::Start => started = true,
                MainEvent::Stop => started = false,
                _ => {}
            }
            let mut lock = mutex.lock().unwrap();
            let data = lock.as_mut().unwrap();
            if renderer.is_none() {
                data.panels.get_mut(&id).unwrap().frames.lost();
            }
            match main {
                MainEvent::Pause => Panel::pause_activity(&mut data.panels, id, Instant::now()),
                MainEvent::Resume { .. } => {
                    Panel::resume_activity(&mut data.panels, id, Instant::now())
                }
                _ => {}
            }
            let panel = data.panels.get_mut(&id).unwrap();
            match main {
                MainEvent::GainedFocus => panel.focused = true,
                MainEvent::LostFocus => {
                    input.touch = None;
                    input.axis = None;
                    panel.focused = false;
                }
                MainEvent::Resume { loader, .. } => {
                    folder_poll = Some(Instant::now());
                    if let Some(request) = document.take() {
                        consumed = true;
                        if loader.load().as_deref() != Some(OPENED)
                            && data.opening.is_none()
                            && !panel.retired
                        {
                            data.opening =
                                Some(crate::import::Task::start(request, data.model.root.clone()));
                            data.model.hint = "Opening local catalog…".into();
                        }
                    }
                }
                MainEvent::SaveState { saver, .. } if consumed => saver.store(OPENED),
                _ => {}
            }
            active = panel.update_visibility(started);
            discard_input |= !active;
            data.audio();
        });
        if !running {
            break;
        }
        if drain {
            input.drain(&app);
        }
        // Consume queued Android events, but never replay them across a pause.
        if discard_input {
            input = Input::default();
        }
        // Android can move a task to the default display instead of destroying
        // it on disconnect. Retire that companion so the original window keeps
        // accepting input and can discover a new panel later.
        if active && !finishing && renderer.is_none() && Instant::now() >= retry_surface {
            retry_surface = Instant::now() + Duration::from_millis(750);
            if let Some(w) = app.native_window() {
                rate = None;
                renderer = unsafe {
                    Surface::new(
                        w.ptr().as_ptr().cast(),
                        [w.width().max(1) as u32, w.height().max(1) as u32],
                    )
                }
                .map_err(|e| log::error!("EGL on display {display}: {e}"))
                .ok();
            }
        }
        let mut moved = false;
        if !finishing && Instant::now() >= verify_panel {
            verify_panel = Instant::now() + Duration::from_secs(1);
            if let Some(now) = activity_display(&app) {
                if now != display {
                    log::info!("Window moved from display {display} to {now}");
                    display = now;
                    rate = None;
                    moved = true;
                }
            }
        }
        let mut lock = mutex.lock().unwrap();
        let data = lock.as_mut().unwrap();
        if moved {
            data.panels.get_mut(&id).unwrap().display = display;
        }
        if !finishing
            && (data.panels[&id].retired
                || data.model.exit
                || companion
                    && (moved
                        || !data.model.prefs.dual
                        || !data.panels.values().any(|p| !p.companion && !p.retired)))
        {
            finishing = true;
            data.panels.get_mut(&id).unwrap().retired = true;
            data.audio();
            drop(lock);
            with_activity(&app, |e, a| {
                e.call_method(a, "finish", "()V", &[]).map(|_| ())
            });
            continue;
        }
        if !active || finishing {
            continue;
        }
        let Some(surface) = renderer.as_mut() else {
            continue;
        };
        let Some(w) = app.native_window() else {
            continue;
        };
        if let Some(result) = data.opening.as_mut().and_then(crate::import::Task::poll) {
            data.opening = None;
            // A button or touch already pending on either screen must not
            // confirm a new offer before the first review frame is visible.
            for panel in data.panels.values_mut() {
                panel.clear_input = true;
            }
            data.model.offer_catalog(result);
        }
        if std::mem::take(&mut data.panels.get_mut(&id).unwrap().clear_input) {
            input = Input::default();
        }
        let wh = [w.width().max(1) as u32, w.height().max(1) as u32];
        surface.size = wh;
        let high = data.model.prefs.high;
        if Some(high) != rate {
            let hz = panel_hz(&app, high);
            log::info!("Display {display} requesting {hz} Hz");
            let _ = w.set_frame_rate(hz, FrameRateCompatibility::Default);
            rate = Some(high);
        }
        // Only a live window about to draw may change the shared link status.
        let role = data.role(id);
        let t = data.start.elapsed().as_secs_f64();
        data.model.ticks = t;
        #[cfg(feature = "device-smoke")]
        data.model.check_input_clock(&input.keys, t, "Activity");
        let frame = surface.layout(&mut data.model, role, t, &input.keys);
        input.keys.clear();
        if let Some(path) = data.model.export.take() {
            if data.export.is_none() {
                data.export = Some(crate::export::save(&app, path));
                data.model.hint = "Saving a copy…".into();
            }
        }
        if let Some(result) = data.export.as_ref().and_then(|e| e.try_recv().ok()) {
            data.model.hint = result;
            data.export = None;
        }
        let ask_paste = std::mem::take(&mut data.model.clipboard);
        let paste_serial = data.model.serial;
        let mut launch = false;
        let mut probe = DisplayProbe::new(display);
        let mut next = None;
        let mut replacing = false;
        let mut close = false;
        if !companion {
            for (generation, message, attempted) in result_rx.try_iter() {
                if !data.panels[&id].owns_launch(generation) {
                    continue;
                }
                retry.record_attempt(attempted);
                if let Retry::Requested(route) = retry {
                    log::info!("Reconnect pending: no launch attempted, next route {route:?}");
                }
                if !data.model.linked {
                    data.model.display_status = message;
                }
            }
            let now = Instant::now();
            let manual = data.model.reconnect;
            let peer = data.panels[&id].drawn_peer(&data.panels, now);
            if manual {
                probe.prefer_live_peer(peer, now);
            }
            let peer = peer.map(|p| p.route);
            retry.observe(data.model.prefs.dual, peer);
            if !data.model.prefs.dual {
                close = Panel::disable_dual(&mut data.panels, id);
            } else {
                if let Some(route) = peer {
                    close = data
                        .panels
                        .get_mut(&id)
                        .unwrap()
                        .replace_presentation(route);
                }
                if data.panels[&id].probe_due(manual, now) {
                    replacing = data
                        .panels
                        .values()
                        .any(|p| p.companion && p.route == Route::Activity);
                    data.model.reconnect = false;
                    launch = Panel::reconnect(&mut data.panels, id, manual, now);
                    if launch {
                        next = retry.begin_probe(manual, data.activity_first);
                        // The callback may be discarded after a pause or find
                        // no awake display. Only its current-generation result
                        // can consume a transport attempt.
                        let owner = data.panels.get_mut(&id).unwrap();
                        let generation = next_id();
                        owner.activity_launch = Some(generation);
                        owner.request = (next != Some(Route::Activity)).then_some(generation);
                    }
                    if manual {
                        data.model.display_status = "Reconnecting the second display…".into();
                    }
                }
            }
        }
        // The lower screen can request either action. Have only the host
        // launch external UI and poll only while the updater is active.
        let mut op = None;
        let mut provider = None;
        let mut folder_op = None;
        if !companion {
            if let Some(copy) = &data.filing {
                if copy.finish(&mut data.model) {
                    data.filing = None;
                }
            }
            folder_op = data
                .model
                .pending_folder
                .take()
                .or_else(|| folder_poll.filter(|t| Instant::now() >= *t).map(|_| 0));
            if folder_op.is_none() {
                data.switch_scan.poll(&app, &mut data.model);
            }
            if folder_op.is_none() && data.model.folder_ready && data.filing.is_none() {
                if let Some(job) = data.model.backend.next_filing() {
                    data.filing = Some(folders::CopyTask::start(&app, job));
                }
            }
            op = data
                .model
                .take_update_op()
                .or_else(|| update_poll.filter(|t| Instant::now() >= *t).map(|_| 0));
            provider = data.model.key_page.take();
        }
        let token = data.panels[&id].request;
        let launch_id = data.panels[&id].activity_launch;
        drop(lock);
        if let Some(command) = folder_op {
            let result = folders::service(&app, command);
            let mut session = mutex.lock().unwrap();
            let data = session.as_mut().unwrap();
            folder_poll = folders::apply(&mut data.model, &mut data.switch_scan, command, &result)
                .then(|| Instant::now() + Duration::from_millis(300));
        }
        if let Some(op) = op {
            let status = app_update(&app, op);
            #[cfg(feature = "device-smoke")]
            if op == 2 && status == "error|ARM64 updates only" {
                log::info!("Manual update check passed");
            }
            update_poll = (status.starts_with("busy|") || status.starts_with("install|"))
                .then(|| Instant::now() + Duration::from_millis(500));
            mutex
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .model
                .set_update_status(&status);
        }
        if let Some(provider) = provider {
            if !key_page(&app, provider) {
                mutex.lock().unwrap().as_mut().unwrap().model.hint =
                    "No browser available. Open the provider's settings on another device.".into();
            }
        }
        if launch {
            open_other(
                &app,
                probe,
                token,
                launch_id.unwrap(),
                next.is_none(),
                replacing,
                result_tx.clone(),
            );
        } else if close {
            let host = app.clone();
            app.run_on_java_main_thread(Box::new(move || {
                let current = mutex
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|data| data.panels.get(&id).is_some_and(Panel::can_close));
                if current {
                    presentation::close(&host);
                }
            }));
        }
        if ask_paste {
            let text = paste(&app).unwrap_or_default();
            let mut lock = mutex.lock().unwrap();
            let model = &mut lock.as_mut().unwrap().model;
            if model.editing() && model.serial == paste_serial {
                for c in text.trim().chars().take(2048) {
                    model.input(Key::Char(c))
                }
            }
        }
        let focus = frame.cloud_focus;
        surface.render(frame);
        let swapped = surface.swap();
        if let Err(e) = &swapped {
            log::warn!("Swap failed on display {display}: {e}");
            input = Input::default();
            renderer = None;
            retry_surface = Instant::now() + Duration::from_millis(750);
        }
        let mut lock = mutex.lock().unwrap();
        let data = lock.as_mut().unwrap();
        let panel = data.panels.get_mut(&id).unwrap();
        if swapped.is_err() {
            panel.frames.lost();
        } else if !panel.retired {
            if panel.frames.presented(Instant::now()) {
                log::info!("Display {display} presented first frame");
            }
            data.model
                .present_cloud_focus(focus, data.start.elapsed().as_secs_f64());
        }
        // A failed swap can be the last frame before a long EGL rebuild.
        // Recompute the shared stream while every panel's status is current.
        data.audio();
    }
    let mut lock = mutex.lock().unwrap();
    let data = lock.as_mut().unwrap();
    data.panels.remove(&id);
    data.audio();
    if data.panels.is_empty() {
        *lock = None;
    }
}
