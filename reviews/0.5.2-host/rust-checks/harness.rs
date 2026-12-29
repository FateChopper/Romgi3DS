// Compile the actual worker from struct Worker onward, plus the real role,
// key and gesture code. Fake Java and EGL only. All steps are channel-gated.
#![allow(non_camel_case_types)]
extern crate self as log;
#[macro_export]
macro_rules! info { ($($t:tt)*) => { eprintln!($($t)*) } }
#[macro_export]
macro_rules! warn { ($($t:tt)*) => { eprintln!($($t)*) } }
#[path = "../romgi/src/display.rs"]
mod display;
use display::{Panel, Route};
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, sync_channel, Receiver, Sender, SyncSender},
        Arc, Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Default)]
struct Prefs {
    dual: bool,
    swap: bool,
}
#[derive(Default)]
struct Model {
    prefs: Prefs,
    exit: bool,
    linked: bool,
    display_status: String,
}
struct Session {
    model: Model,
    panels: HashMap<usize, Panel>,
    start: Instant,
}
static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();
type jlong = i64;
type jint = i32;
type jfloat = f32;
#[repr(transparent)]
pub struct JNIEnv(u8);
impl JNIEnv {
    fn get_native_interface(&self) -> u8 {
        self.0
    }
}
type JClass = u8;
#[repr(transparent)]
pub struct JObject(u8);
impl JObject {
    fn as_raw(&self) -> u8 {
        self.0
    }
}
include!("real.rs");
use Java_dev_fatechopper_romgi_PanelPresentation_attach as attach;
use Java_dev_fatechopper_romgi_PanelPresentation_detach as detach;
use Java_dev_fatechopper_romgi_PanelPresentation_gesture as touch;

const OWNER: usize = 1;
const TOKEN: usize = 42;
const LOWER: i32 = 9;
const MAX_WAIT: Duration = Duration::from_secs(2);
#[derive(Debug, PartialEq)]
enum Event {
    New([u32; 2]),
    Drawn(Role, Vec<Key>, [u32; 2]),
    DroppedSurface,
    DroppedWindow,
}
struct Driver {
    events: Sender<Event>,
    permits: Mutex<Receiver<Result<(), String>>>,
    size: Mutex<[i32; 2]>,
    fail_init: bool,
}
static ACTIVE: Mutex<Option<Arc<Driver>>> = Mutex::new(None);
struct NativeWindow(Arc<Driver>);
impl NativeWindow {
    unsafe fn from_surface(_: u8, raw: u8) -> Option<Self> {
        (raw != 0).then(|| Self(ACTIVE.lock().unwrap().as_ref().unwrap().clone()))
    }
    fn width(&self) -> i32 {
        self.0.size.lock().unwrap()[0]
    }
    fn height(&self) -> i32 {
        self.0.size.lock().unwrap()[1]
    }
    fn ptr(&self) -> NonNull<Self> {
        NonNull::from(self)
    }
}
impl Drop for NativeWindow {
    fn drop(&mut self) {
        let _ = self.0.events.send(Event::DroppedWindow);
    }
}
struct Surface {
    driver: Arc<Driver>,
    size: [u32; 2],
}
impl Surface {
    unsafe fn new(w: *mut c_void, size: [u32; 2]) -> Result<Self, String> {
        let driver = (*w.cast::<NativeWindow>()).0.clone();
        driver.events.send(Event::New(size)).unwrap();
        if driver.fail_init {
            return Err("mock EGL creation error".into());
        }
        Ok(Self { driver, size })
    }
    fn layout(&mut self, _: &mut Model, role: Role, _: f64, keys: &[Key]) -> Event {
        Event::Drawn(role, keys.to_vec(), self.size)
    }
    fn render(&mut self, frame: Event) {
        self.driver.events.send(frame).unwrap();
    }
    fn swap(&self) -> Result<(), String> {
        self.driver
            .permits
            .lock()
            .unwrap()
            .recv_timeout(MAX_WAIT)
            .expect("test driver did not release swap")
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.driver.events.send(Event::DroppedSurface);
    }
}
struct Rig {
    events: Receiver<Event>,
    permits: Sender<Result<(), String>>,
    driver: Arc<Driver>,
}
static TEST_LOCK: Mutex<()> = Mutex::new(());
fn session<T>(f: impl FnOnce(&mut Session) -> T) -> T {
    let mut locked = SESSION.get().unwrap().lock().unwrap();
    f(locked.as_mut().unwrap())
}
impl Rig {
    fn setup(fail_init: bool) -> Self {
        assert!(WORKER.lock().unwrap().is_none());
        let mut panels = HashMap::new();
        let mut host = Panel::attach(&mut panels, 0, false, true, false);
        host.request = Some(TOKEN);
        host.resumed = true;
        host.frames.presented(Instant::now());
        panels.insert(OWNER, host);
        let mut model = Model::default();
        model.prefs.dual = true;
        *SESSION.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(Session {
            model,
            panels,
            start: Instant::now(),
        });
        let (send_evt, events) = channel();
        let (permits, recv_permit) = channel();
        let driver = Arc::new(Driver {
            events: send_evt,
            permits: Mutex::new(recv_permit),
            size: Mutex::new([1240, 1080]),
            fail_init,
        });
        *ACTIVE.lock().unwrap() = Some(driver.clone());
        Self {
            events,
            permits,
            driver,
        }
    }
    fn expect(&self, event: Event) {
        assert_eq!(self.events.recv_timeout(MAX_WAIT).unwrap(), event);
    }
    fn first_frame(&self) {
        attach(JNIEnv(0), 0, TOKEN as i64, LOWER, JObject(1));
        self.expect(Event::New([1240, 1080]));
        self.expect(Event::Drawn(Role::Solo, vec![], [1240, 1080]));
        session(|s| {
            assert_eq!(s.panels[&TOKEN].route, Route::Presentation);
            assert!(!s.panels[&TOKEN].frames.visible(Instant::now()));
            assert_eq!(s.role(OWNER), Role::Solo);
        })
    }
    fn step(&self) {
        self.permits.send(Ok(())).unwrap();
    }
    fn linked(&self) {
        self.first_frame();
        self.step();
        self.expect(Event::Drawn(Role::Controls, vec![], [1240, 1080]));
        session(|s| {
            assert_eq!(s.role(OWNER), Role::Hero);
            assert!(s.panels[&TOKEN].frames.visible(Instant::now()));
            assert!(s.model.display_status.contains("Presentation"));
        });
    }
    fn end(&self) {
        self.expect(Event::DroppedSurface);
        self.expect(Event::DroppedWindow);
        detach(JNIEnv(0), 0, TOKEN as i64);
        assert!(WORKER.lock().unwrap().is_none());
        session(|s| {
            assert!(!s.panels.contains_key(&TOKEN));
            assert_eq!(s.role(OWNER), Role::Solo);
        });
    }
}
#[test]
fn first_swap_gates_link_swap_roles_and_live_resize() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    r.linked();
    session(|s| s.model.prefs.swap = true);
    *r.driver.size.lock().unwrap() = [1080, 1240];
    r.step();
    r.expect(Event::Drawn(Role::Hero, vec![], [1080, 1240]));
    session(|s| {
        assert_eq!(s.role(OWNER), Role::Controls);
        s.model.exit = true;
    });
    r.step();
    r.end();
}
#[test]
fn manual_reconnect_retirement_then_stale_attach() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    r.linked();
    session(|s| {
        assert!(Panel::reconnect(&mut s.panels, OWNER, true, Instant::now()));
        s.panels.get_mut(&OWNER).unwrap().request = Some(TOKEN + 1);
    });
    r.step();
    r.end();
    attach(JNIEnv(0), 0, TOKEN as i64, LOWER, JObject(1));
    r.expect(Event::DroppedWindow);
    detach(JNIEnv(0), 0, TOKEN as i64);
    session(|s| assert_eq!(s.panels.len(), 1));
}
#[test]
fn revoked_request_and_disabled_dual_stop_drawing() {
    let _guard = TEST_LOCK.lock().unwrap();
    for disable in [false, true] {
        let r = Rig::setup(false);
        r.linked();
        session(|s| {
            if disable {
                s.model.prefs.dual = false
            } else {
                s.panels.get_mut(&OWNER).unwrap().request = None
            }
        });
        r.step();
        r.end();
    }
}
#[test]
fn failures_during_creation_and_swap_leave_host_usable() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(true);
    attach(JNIEnv(0), 0, TOKEN as i64, LOWER, JObject(1));
    r.expect(Event::New([1240, 1080]));
    r.expect(Event::DroppedWindow);
    detach(JNIEnv(0), 0, TOKEN as i64);
    session(|s| {
        assert_eq!(s.panels.len(), 1);
        assert_eq!(s.role(OWNER), Role::Solo);
    });
    for linked in [false, true] {
        let r = Rig::setup(false);
        if linked {
            r.linked()
        } else {
            r.first_frame()
        }
        r.permits.send(Err("mock EGL swap failure".into())).unwrap();
        r.end();
    }
}
#[test]
fn stale_touch_and_detach_ignored_accepted_gesture_and_clear_input() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    r.linked();
    detach(JNIEnv(0), 0, TOKEN as i64 - 1);
    touch(JNIEnv(0), 0, TOKEN as i64 - 1, 10., 15., 20., 30.);
    touch(JNIEnv(0), 0, TOKEN as i64, 10., 15., 20., 30.);
    touch(JNIEnv(0), 0, TOKEN as i64, 300., 25., 20., 30.);
    r.step();
    r.expect(Event::Drawn(
        Role::Controls,
        vec![Key::Tap(20., 30.), Key::Right],
        [1240, 1080],
    ));
    touch(JNIEnv(0), 0, TOKEN as i64, 10., 15., 20., 30.);
    session(|s| s.panels.get_mut(&TOKEN).unwrap().clear_input = true);
    r.step();
    r.expect(Event::Drawn(Role::Controls, vec![], [1240, 1080]));
    session(|s| s.model.exit = true);
    r.step();
    r.end();
}
#[test]
fn synchronous_detach_waits_for_swap_and_surface_cleanup() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    r.linked();
    let stopped = WORKER.lock().unwrap().as_ref().unwrap().stop.clone();
    let join = thread::spawn(|| detach(JNIEnv(0), 0, TOKEN as i64));
    let deadline = Instant::now() + MAX_WAIT;
    while !stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(!join.is_finished());
    r.step();
    join.join().unwrap();
    r.end();
}
#[test]
fn independent_activity_takes_over_without_losing_its_panel() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    r.linked();
    session(|s| {
        let incoming = Panel::attach(&mut s.panels, LOWER, false, true, false);
        assert!(incoming.companion && !incoming.retired && s.panels[&TOKEN].retired);
        s.panels.insert(TOKEN + 1, incoming);
    });
    r.step();
    r.end();
    session(|s| assert!(s.panels.contains_key(&(TOKEN + 1))));
}
#[test]
fn no_surface_same_display_or_unrequested_target_never_draw() {
    let _guard = TEST_LOCK.lock().unwrap();
    let r = Rig::setup(false);
    attach(JNIEnv(0), 0, TOKEN as i64, LOWER, JObject(0));
    assert!(WORKER.lock().unwrap().is_none());
    for (id, display) in [(TOKEN, 0), (TOKEN + 1, LOWER)] {
        attach(JNIEnv(0), 0, id as i64, display, JObject(1));
        r.expect(Event::DroppedWindow);
        detach(JNIEnv(0), 0, id as i64);
        session(|s| assert_eq!(s.panels.len(), 1));
    }
}
