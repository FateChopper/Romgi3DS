//! A SurfaceView owned by the host activity's Presentation. Only the Java UI
//! thread creates and destroys workers. Each worker owns its EGL context.
use super::{gesture, with_activity, AndroidApp, Key, Panel, Route, Surface, SESSION};
use jni::{
    errors::Result as JavaResult,
    objects::{JClass, JObject, JValue},
    sys::{jfloat, jint, jlong},
    JNIEnv,
};
use ndk::native_window::NativeWindow;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Instant,
};

fn bridge<'a>(env: &mut JNIEnv<'a>, owner: &JObject) -> JavaResult<JClass<'a>> {
    // NativeActivity itself is a framework class. Resolve our app class
    // through the APK loader even on an attached thread.
    let loader = env
        .call_method(owner, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string("dev.fatechopper.romgi.PanelPresentation")?;
    env.call_method(
        loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[(&name).into()],
    )?
    .l()
    .map(JClass::from)
}

pub(super) fn open(
    env: &mut JNIEnv,
    owner: &JObject,
    display: i32,
    token: usize,
) -> JavaResult<bool> {
    let class = bridge(env, owner)?;
    env.call_static_method(
        class,
        "open",
        "(Landroid/app/Activity;IJ)Z",
        &[owner.into(), display.into(), JValue::Long(token as jlong)],
    )?
    .z()
}

pub(super) fn close(app: &AndroidApp) {
    with_activity(app, |env, owner| {
        let class = bridge(env, owner)?;
        env.call_static_method(class, "close", "(Landroid/app/Activity;)V", &[owner.into()])?
            .v()
    });
}

struct Worker {
    token: usize,
    tx: SyncSender<Key>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

// SurfaceHolder requires rendering to stop before surfaceDestroyed returns.
// Never wait for the UI thread from this worker, or join under the model lock.
fn stop_worker(token: usize) {
    let old = WORKER.lock().unwrap().take_if(|w| w.token == token);
    if let Some(worker) = old {
        worker.stop.store(true, Ordering::Release);
        let _ = worker.thread.join();
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_fatechopper_romgi_PanelPresentation_attach(
    env: JNIEnv,
    _: JClass,
    token: jlong,
    display: jint,
    surface: JObject,
) {
    // SAFETY: Called synchronously by the Java holder with a live Surface.
    // The acquired native reference stays with the worker until EGL drops.
    let Some(window) =
        (unsafe { NativeWindow::from_surface(env.get_native_interface(), surface.as_raw()) })
    else {
        log::warn!("No native surface for display {display}");
        return;
    };
    let token = token as usize;
    stop_worker(token);
    let mut slot = WORKER.lock().unwrap();
    if slot.is_some() {
        return;
    }
    let (tx, rx) = sync_channel(16);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    match thread::Builder::new()
        .name("romgi-panel".into())
        .spawn(move || {
            run(token, display, window, rx, &stopped);
        }) {
        Ok(thread) => {
            *slot = Some(Worker {
                token,
                tx,
                stop,
                thread,
            })
        }
        Err(e) => log::warn!("Could not start display {display}: {e}"),
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_fatechopper_romgi_PanelPresentation_detach(
    _: JNIEnv,
    _: JClass,
    token: jlong,
) {
    stop_worker(token as usize);
}

#[no_mangle]
pub extern "system" fn Java_dev_fatechopper_romgi_PanelPresentation_gesture(
    _: JNIEnv,
    _: JClass,
    token: jlong,
    x: jfloat,
    y: jfloat,
    end_x: jfloat,
    end_y: jfloat,
    down_ms: jlong,
) {
    let slot = WORKER.lock().unwrap();
    if let Some(w) = slot.as_ref().filter(|w| w.token == token as usize) {
        // MotionEvent.getDownTime() is in uptime milliseconds, unlike NDK events.
        let key = gesture(x, y, end_x, end_y).pressed_at(down_ms.saturating_mul(1_000_000));
        let _ = w.tx.try_send(key);
    }
}

fn run(id: usize, display: i32, window: NativeWindow, rx: Receiver<Key>, stop: &AtomicBool) {
    let Some(mutex) = SESSION.get() else { return };
    {
        let mut lock = mutex.lock().unwrap();
        let Some(data) = lock.as_mut() else { return };
        if !data.model.prefs.dual
            || !data
                .panels
                .values()
                .any(|p| p.accepts(id) && p.display != display)
        {
            return;
        }
        let mut panel = Panel::attach(&mut data.panels, display, true, true, false);
        if panel.retired {
            return;
        }
        panel.route = Route::Presentation;
        data.panels.insert(id, panel);
    }
    if let Err(e) = draw(id, display, &window, rx, stop) {
        log::warn!("Presentation EGL on display {display}: {e}");
    }
    let mut lock = mutex.lock().unwrap();
    if let Some(data) = lock.as_mut() {
        data.panels.remove(&id);
        if data.panels.is_empty() {
            *lock = None;
        }
    }
}

fn draw(
    id: usize,
    display: i32,
    window: &NativeWindow,
    rx: Receiver<Key>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let size = || [window.width().max(1) as u32, window.height().max(1) as u32];
    // SAFETY: This thread owns the native window reference through EGL teardown.
    let mut surface = unsafe { Surface::new(window.ptr().as_ptr().cast(), size()) }?;
    let mutex = SESSION.get().unwrap();
    let mut keys = Vec::new();
    while !stop.load(Ordering::Acquire) {
        surface.size = size();
        let frame = {
            let mut lock = mutex.lock().unwrap();
            let Some(data) = lock.as_mut() else { break };
            if data.model.exit
                || !data.model.prefs.dual
                || data.panels[&id].retired
                || !data
                    .panels
                    .values()
                    .any(|p| p.accepts(id) && p.display != display)
            {
                break;
            }
            let role = data.role(id);
            let panel = data.panels.get_mut(&id).unwrap();
            keys.extend(rx.try_iter());
            if std::mem::take(&mut panel.clear_input) || !panel.frames.visible(Instant::now()) {
                keys.clear();
            }
            let t = data.start.elapsed().as_secs_f64();
            #[cfg(feature = "device-smoke")]
            data.model.check_input_clock(&keys, t, "Presentation");
            let frame = surface.layout(&mut data.model, role, t, &keys);
            keys.clear();
            frame
        };
        let focus = frame.cloud_focus;
        surface.render(frame);
        surface.swap()?;
        let mut lock = mutex.lock().unwrap();
        let Some(data) = lock.as_mut() else { break };
        if stop.load(Ordering::Acquire)
            || !data
                .panels
                .values()
                .any(|p| p.accepts(id) && p.display != display)
        {
            break;
        }
        let panel = data.panels.get_mut(&id).unwrap();
        if !panel.retired {
            if panel.frames.presented(Instant::now()) {
                log::info!("Presentation on display {display} presented first frame");
            }
            data.model
                .present_cloud_focus(focus, data.start.elapsed().as_secs_f64());
        }
    }
    Ok(())
}
