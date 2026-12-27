//! The menu bar icon and its panel. This part stays on all day, so it is drawn
//! by AppKit alone, holds no web page, and reads nothing until it is clicked.
//! The big window is a second process that gives everything back when closed.

#[cfg(debug_assertions)]
use crate::demo;
use crate::sense::{self, About, Heat, Memory, Speed};
use crate::{home, mac, procs, settings};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const W: f64 = 396.;
const PAD: f64 = 16.;
const GAP: f64 = 12.;
const INNER: f64 = W - 2. * PAD;
const HALF: f64 = (INNER - GAP) / 2.;
/// How many readings the moving charts show.
const PAST: usize = 40;

thread_local! {
    static ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    /// The main panel and the one with details beside it.
    static PANELS: RefCell<Vec<Retained<Panel>>> = const { RefCell::new(Vec::new()) };
    static OUTSIDE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// What can be clicked in each panel, filled while drawing.
    static SPOTS: RefCell<[Vec<(NSRect, Click)>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
    static MOUSE: Cell<(usize, NSPoint)> = const { Cell::new((9, NSPoint::ZERO)) };
}

/// Counts openings, so the reader of a closed panel stops.
static OPENING: AtomicU64 = AtomicU64::new(0);
/// The process that shows the big window, or 0.
static WINDOW: AtomicI32 = AtomicI32::new(0);
static TALK: Mutex<Option<ChildStdin>> = Mutex::new(None);

#[derive(Clone, PartialEq)]
enum Page {
    Disk(String),
    Memory,
    Processor,
    Network,
}

#[derive(Clone, PartialEq)]
enum Click {
    Show(Page),
    Back,
    Open(&'static str),
    Eject(String),
    QuitApp(String),
    FreeMemory,
    SpeedTest,
    Login,
    Dark,
    Exit,
}

/// One set of live readings.
#[derive(Clone, Default)]
struct Now {
    drives: Vec<(String, String, u64, u64)>,
    memory: Memory,
    /// How much macOS can still hand out, in percent.
    memory_left: u32,
    swap: u64,
    cpu: f64,
    cores: Vec<f64>,
    chip_heat: Option<f64>,
    disk_heat: Option<f64>,
    apps: Vec<Value>,
    net: Option<(String, String)>,
    down: f64,
    up: f64,
    awake: u64,
}

#[derive(Default)]
struct State {
    now: Option<Now>,
    about: Option<About>,
    page: Option<Page>,
    cpu_past: VecDeque<f64>,
    down_past: VecDeque<f64>,
    up_past: VecDeque<f64>,
    /// The biggest folders of the disk being shown.
    top: Option<(String, Vec<(String, u64)>)>,
    testing: Option<Instant>,
    speed: Option<Option<Speed>>,
    freeing: bool,
    freed: Option<Option<u64>>,
    /// A click that has to be repeated to count.
    sure: Option<(Click, Instant)>,
    said: Option<(String, Instant)>,
    login: bool,
}

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoBarPanel"]
    struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_be_key(&self) -> bool {
            true
        }
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _s: Option<&AnyObject>) {
            close();
        }
    }
);

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoBarView"]
    #[ivars = usize]
    struct View;

    impl View {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _r: NSRect) {
            let which = *self.ivars();
            let spots = STATE.with_borrow(|s| paint(self.bounds(), s, which));
            SPOTS.with_borrow_mut(|all| all[which] = spots);
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let which = *self.ivars();
            let (old, at) = MOUSE.replace((which, p));
            let on = |w: usize, p| SPOTS.with_borrow(|s| s.get(w).and_then(|s| hit(s, p)));
            if on(old, at) != on(which, p) {
                redraw();
            }
        }
        #[unsafe(method(mouseExited:))]
        fn left(&self, _e: &NSEvent) {
            MOUSE.set((9, NSPoint::ZERO));
            redraw();
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            if let Some(c) = SPOTS.with_borrow(|s| hit(&s[*self.ivars()], p)) {
                clicked(c, self.mtm());
            }
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoBar"]
    struct Bar;

    unsafe impl NSObjectProtocol for Bar {}

    unsafe impl NSApplicationDelegate for Bar {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _n: &NSNotification) {
            add_icon(self);
            if !opened_by_login() {
                show_window(self.mtm(), "smart");
            }
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _v: bool) -> bool {
            show_window(self.mtm(), "smart");
            false
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn ending(&self, _n: &NSNotification) {
            let pid = WINDOW.load(Relaxed);
            if pid > 0 {
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
        }
    }

    impl Bar {
        #[unsafe(method(toggle:))]
        fn toggle(&self, _sender: Option<&AnyObject>) {
            // The same click may already have closed it as a click outside.
            let just = CLOSED
                .get()
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
            if PANELS.with_borrow(|p| !p.is_empty()) {
                close();
            } else if !just {
                open_panel(self.mtm());
            }
        }
    }
);

pub fn run() {
    let mtm = MainThreadMarker::new().expect("starts on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let bar: Retained<Bar> = unsafe { msg_send![Bar::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*bar)));
    app.run();
}

/// After a login only the icon appears, not the window.
fn opened_by_login() -> bool {
    let code = |s: &[u8; 4]| u32::from_be_bytes(*s);
    NSAppleEventManager::sharedAppleEventManager()
        .currentAppleEvent()
        .is_some_and(|e| {
            let d: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![&e, paramDescriptorForKeyword: code(b"prdt")] };
            d.is_some_and(|d| d.enumCodeValue() == code(b"lgit"))
        })
}

fn at_login() -> bool {
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

fn set_login(on: bool) {
    let service = unsafe { SMAppService::mainAppService() };
    let done = unsafe {
        if on {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    if done.is_err() {
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

fn tell_window(line: &str) {
    if let Some(pipe) = TALK.lock().unwrap().as_mut() {
        let _ = writeln!(pipe, "{line}");
    }
}

/// Starts the window's process on a page, or brings it to the front.
fn show_window(mtm: MainThreadMarker, page: &'static str) {
    let pid = WINDOW.load(Relaxed);
    if pid > 0 {
        if page != "smart" {
            tell_window(&format!("open {page}"));
        }
        if let Some(a) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            if objc2::available!(macos = 14.0) {
                NSApplication::sharedApplication(mtm).yieldActivationToApplication(&a);
            }
            a.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        }
        return;
    }
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let started = Command::new(me)
        .args(["window", page])
        .stdin(Stdio::piped())
        .spawn();
    if let Ok(mut child) = started {
        WINDOW.store(child.id() as i32, Relaxed);
        *TALK.lock().unwrap() = child.stdin.take();
        std::thread::spawn(move || {
            let _ = child.wait();
            WINDOW.store(0, Relaxed);
            *TALK.lock().unwrap() = None;
        });
    }
}

fn add_icon(bar: &Bar) {
    let mtm = bar.mtm();
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(b) = item.button(mtm) {
        b.setImage(Some(&icon()));
        b.setToolTip(Some(ns_string!("MojoClean")));
        b.setAccessibilityLabel(Some(ns_string!("MojoClean")));
        b.sendActionOn(NSEventMask::LeftMouseDown);
        unsafe {
            b.setTarget(Some(bar));
            b.setAction(Some(sel!(toggle:)));
        }
    }
    ITEM.with_borrow_mut(|i| *i = Some(item));
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn round(r: NSRect, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius)
}

/// Mojo's head in one colour; macOS makes it dark or light to fit the bar.
fn icon() -> Retained<NSImage> {
    let draw = RcBlock::new(|_r: NSRect| {
        NSColor::blackColor().setFill();
        round(rect(8.3, 13.5, 1.4, 3.), 0.7).fill();
        NSBezierPath::bezierPathWithOvalInRect(rect(7.4, 15.4, 3.2, 3.2)).fill();
        round(rect(0.2, 5.6, 2.2, 4.8), 1.1).fill();
        round(rect(15.6, 5.6, 2.2, 4.8), 1.1).fill();
        // The face is cut out, with the eyes put back in.
        let head = round(rect(2., 1.6, 14., 12.4), 5.6);
        head.appendBezierPath(&round(rect(4., 4.2, 10., 6.8), 3.4));
        head.setWindingRule(NSWindingRule::EvenOdd);
        head.fill();
        NSBezierPath::bezierPathWithOvalInRect(rect(5.9, 6., 2., 3.2)).fill();
        NSBezierPath::bezierPathWithOvalInRect(rect(10.1, 6., 2., 3.2)).fill();
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(18., 19.), false, &draw);
    image.setTemplate(true);
    image
}

// ---- Opening, closing and clicks

fn close() {
    OPENING.fetch_add(1, Relaxed);
    CLOSED.set(Some(Instant::now()));
    for p in PANELS.take() {
        p.orderOut(None);
        p.close();
    }
    if let Some(m) = OUTSIDE.take() {
        unsafe { NSEvent::removeMonitor(&m) };
    }
    // The speed result and the machine's facts are worth keeping.
    STATE.with_borrow_mut(|s| {
        let old = std::mem::take(s);
        (s.about, s.speed, s.testing, s.freeing) = (old.about, old.speed, old.testing, old.freeing);
    });
}

fn redraw() {
    PANELS.with_borrow(|p| {
        for v in p.iter().filter_map(|p| p.contentView()) {
            v.setNeedsDisplay(true);
        }
    });
}

fn view(mtm: MainThreadMarker, which: usize, h: f64) -> Retained<View> {
    let this = View::alloc(mtm).set_ivars(which);
    let v: Retained<View> = unsafe { msg_send![super(this), initWithFrame: rect(0., 0., W, h)] };
    let track = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            v.bounds(),
            NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveAlways,
            Some(&v),
            None,
        )
    };
    v.addTrackingArea(&track);
    v
}

fn panel(mtm: MainThreadMarker, which: usize, h: f64) -> Retained<Panel> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let p: Retained<Panel> = unsafe {
        msg_send![Panel::alloc(mtm), initWithContentRect: rect(0., 0., W, h),
            styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { p.setReleasedWhenClosed(false) };
    p.setOpaque(false);
    p.setBackgroundColor(Some(&NSColor::clearColor()));
    p.setHasShadow(true);
    p.setLevel(NSPopUpMenuWindowLevel);
    p.setHidesOnDeactivate(false);
    p.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    p.setContentView(Some(&view(mtm, which, h)));
    p
}

fn open_panel(mtm: MainThreadMarker) {
    let drives = procs::drives().len();
    let h = height(drives);
    let on = ITEM.with_borrow(|i| {
        i.as_ref()
            .and_then(|i| i.button(mtm)?.window()?.screen())
            .or_else(|| NSScreen::mainScreen(mtm))
    });
    let Some(screen) = on else { return };
    let free = screen.visibleFrame();
    let main = panel(mtm, 0, h);
    main.setFrameTopLeftPoint(NSPoint::new(free.max().x - W - 8., free.max().y - 6.));
    main.makeKeyAndOrderFront(None);
    PANELS.with_borrow_mut(|p| p.push(main));
    let gone = RcBlock::new(|_e: std::ptr::NonNull<NSEvent>| close());
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown,
        &gone,
    );
    OUTSIDE.set(monitor);
    STATE.with_borrow_mut(|s| s.login = at_login());
    let opening = OPENING.fetch_add(1, Relaxed) + 1;
    std::thread::spawn(move || read_until_closed(opening));
}

/// Opens, changes or closes the panel with details.
fn show_page(page: Option<Page>, mtm: MainThreadMarker) {
    STATE.with_borrow_mut(|s| {
        s.page = page.clone();
        s.freed = None;
        s.top = None;
    });
    PANELS.with_borrow_mut(|p| {
        if p.len() > 1 {
            p.pop().unwrap().close();
        }
        if let (Some(page), Some(main)) = (&page, p.first()) {
            let f = main.frame();
            let side = panel(mtm, 1, page_height(page));
            side.setFrameTopLeftPoint(NSPoint::new(f.min().x - W - 8., f.max().y));
            side.orderFront(None);
            p.push(side);
        }
    });
    if let Some(Page::Disk(mount)) = page {
        std::thread::spawn(move || {
            let top = biggest(&mount);
            DispatchQueue::main().exec_async(move || {
                STATE.with_borrow_mut(|s| {
                    if s.page == Some(Page::Disk(mount.clone())) {
                        s.top = Some((mount, top));
                    }
                });
                redraw();
            });
        });
    }
}

/// The biggest folders, from what Space Map saved last time.
fn biggest(mount: &str) -> Vec<(String, u64)> {
    let root = if mount == "/" {
        home()
    } else {
        PathBuf::from(mount)
    };
    let Ok(me) = std::env::current_exe() else {
        return Vec::new();
    };
    let out = Command::new(me).arg("top").arg(root).output();
    let text = out.map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    text.lines()
        .filter_map(|l| {
            let (n, name) = l.split_once('\t')?;
            Some((name.to_string(), n.parse().ok()?))
        })
        .collect()
}

fn hit(spots: &[(NSRect, Click)], p: NSPoint) -> Option<Click> {
    let inside =
        |r: &NSRect| p.x >= r.min().x && p.x <= r.max().x && p.y >= r.min().y && p.y <= r.max().y;
    // Buttons are drawn after the card they sit on.
    spots
        .iter()
        .rev()
        .find(|(r, _)| inside(r))
        .map(|s| s.1.clone())
}

fn say(text: String) {
    STATE.with_borrow_mut(|s| s.said = Some((text, Instant::now())));
}

fn clicked(c: Click, mtm: MainThreadMarker) {
    // Closing an app or a disk takes a second click on the same button.
    if matches!(c, Click::QuitApp(_) | Click::Eject(_)) {
        let sure = STATE.with_borrow_mut(|s| {
            let sure = is_sure(s, &c);
            s.sure = (!sure).then(|| (c.clone(), Instant::now()));
            sure
        });
        if !sure {
            return redraw();
        }
    }
    match c {
        Click::Show(page) => {
            let same = STATE.with_borrow(|s| s.page.as_ref() == Some(&page));
            show_page((!same).then_some(page), mtm);
        }
        Click::Back => show_page(None, mtm),
        Click::Open(page) => {
            close();
            show_window(mtm, page);
            return;
        }
        Click::QuitApp(path) => {
            if !mac::quit(Path::new(&path)) {
                say("It could not be asked to quit".into());
            }
        }
        Click::Eject(mount) => {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&mount));
            let space = NSWorkspace::sharedWorkspace();
            say(match space.unmountAndEjectDeviceAtURL_error(&url) {
                Ok(()) => "Ejected, safe to unplug".into(),
                Err(_) => "In use, so it was not ejected".into(),
            });
            show_page(None, mtm);
        }
        Click::FreeMemory => {
            let start = STATE.with_borrow_mut(|s| !std::mem::replace(&mut s.freeing, true));
            if start {
                std::thread::spawn(|| {
                    let got = sense::free_memory(procs::health().memory_total);
                    DispatchQueue::main().exec_async(move || {
                        STATE.with_borrow_mut(|s| (s.freeing, s.freed) = (false, Some(got)));
                        redraw();
                    });
                });
            }
        }
        Click::SpeedTest => {
            let start = STATE.with_borrow_mut(|s| {
                let start = s.testing.is_none();
                s.testing = s.testing.or(Some(Instant::now()));
                if start {
                    s.speed = None;
                }
                start
            });
            if start {
                std::thread::spawn(|| {
                    let got = sense::speed_test(|now| {
                        DispatchQueue::main().exec_async(move || {
                            // The last figure can arrive after the result.
                            let on = STATE.with_borrow_mut(|s| {
                                if s.testing.is_some() {
                                    s.speed = Some(Some(now));
                                }
                                s.testing.is_some()
                            });
                            if on {
                                redraw();
                            }
                        });
                    });
                    DispatchQueue::main().exec_async(move || {
                        STATE.with_borrow_mut(|s| (s.testing, s.speed) = (None, Some(got)));
                        redraw();
                    });
                });
            }
            if STATE.with_borrow(|s| s.page != Some(Page::Network)) {
                show_page(Some(Page::Network), mtm);
            }
        }
        Click::Login => {
            set_login(!at_login());
            STATE.with_borrow_mut(|s| s.login = at_login());
        }
        Click::Dark => {
            let on = !settings::dark();
            settings::set_dark(on);
            tell_window(&format!("dark {on}"));
        }
        Click::Exit => return NSApplication::sharedApplication(mtm).terminate(None),
    }
    redraw();
}

fn is_sure(s: &State, c: &Click) -> bool {
    s.sure
        .as_ref()
        .is_some_and(|(was, at)| was == c && at.elapsed() < Duration::from_secs(4))
}

// ---- Reading

struct Reader {
    heat: Heat,
    cores: Vec<[u32; 4]>,
    net: Option<(sense::Net, Instant)>,
}

impl Reader {
    fn new() -> Self {
        Reader {
            heat: Heat::new(),
            cores: sense::cores(),
            net: sense::net().map(|n| (n, Instant::now())),
        }
    }

    /// Watches for a while, then returns what happened in that time.
    fn read(&mut self, watch: Duration) -> Now {
        let apps = procs::heavy(watch);
        let cores = sense::cores();
        let busy = sense::busy(&self.cores, &cores);
        self.cores = cores;
        let net = sense::net().map(|n| (n, Instant::now()));
        let (mut down, mut up) = (0., 0.);
        if let (Some((a, then)), Some((b, now))) = (&self.net, &net) {
            let time = now.duration_since(*then).as_secs_f64();
            if a.port == b.port && time > 0. {
                down = f64::from(b.down.wrapping_sub(a.down)) / time;
                up = f64::from(b.up.wrapping_sub(a.up)) / time;
            }
        }
        let h = procs::health();
        let (chip_heat, disk_heat) = self.heat.read();
        let now = Now {
            drives: procs::drives()
                .into_iter()
                .map(|d| (d.name, d.mount, d.total, d.free))
                .collect(),
            memory: sense::memory(h.memory_total),
            memory_left: h.memory_free_percent,
            swap: h.swap_used,
            cpu: busy.iter().sum::<f64>() / busy.len().max(1) as f64,
            cores: busy,
            chip_heat,
            disk_heat,
            apps,
            net: net
                .as_ref()
                .map(|(n, _)| (n.port.clone(), n.address.clone())),
            down,
            up,
            awake: sense::awake(),
        };
        self.net = net;
        now
    }
}

fn take_in(s: &mut State, now: Now) {
    for (past, v) in [
        (&mut s.cpu_past, now.cpu),
        (&mut s.down_past, now.down),
        (&mut s.up_past, now.up),
    ] {
        past.push_back(v);
        if past.len() > PAST {
            past.pop_front();
        }
    }
    s.now = Some(now);
}

fn read_until_closed(opening: u64) {
    std::thread::spawn(move || {
        let about = sense::about();
        DispatchQueue::main().exec_async(move || {
            STATE.with_borrow_mut(|s| s.about = Some(about));
            redraw();
        });
    });
    let mut reader = Reader::new();
    let mut watch = Duration::from_millis(250);
    while OPENING.load(Relaxed) == opening {
        let now = reader.read(watch);
        watch = Duration::from_secs(1);
        DispatchQueue::main().exec_async(move || {
            if OPENING.load(Relaxed) == opening {
                STATE.with_borrow_mut(|s| take_in(s, now));
                redraw();
            }
        });
    }
}

// ---- Drawing

type Two = (u32, u32);
const MANGO: Two = (0xff7a14, 0xc95a08);
const RED: Two = (0xee4530, 0xb52f1f);
const GREEN: Two = (0x1fb271, 0x158354);
const BLUE: Two = (0x2b8fe6, 0x1a69b0);
const SUN: Two = (0xf5a90f, 0xc07d02);
const PINK: Two = (0xe0679a, 0xb04a77);

struct Look {
    paper: u32,
    card: u32,
    over: u32,
    text: u32,
    dim: u32,
    link: u32,
    good: u32,
    bad: u32,
    empty: Two,
}
const LIGHT: Look = Look {
    paper: 0xfff1df,
    card: 0xffffff,
    over: 0xfff8ef,
    text: 0x24170f,
    dim: 0x74645a,
    link: 0xc94600,
    good: 0x0a7d4f,
    bad: 0xc22d1b,
    empty: (0xf1e6da, 0xdfcfbf),
};
const DARK: Look = Look {
    paper: 0x21150c,
    card: 0x34251a,
    over: 0x3f2e21,
    text: 0xfff4e8,
    dim: 0xc2ae9e,
    link: 0xffa04d,
    good: 0x4fd694,
    bad: 0xff7a66,
    empty: (0x503d2f, 0x433225),
};

fn colour(hex: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from((hex >> shift) & 255) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.)
}

fn fill(r: NSRect, radius: f64, hex: u32) {
    colour(hex).setFill();
    round(r, radius).fill();
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Middle,
}
use Side::{Left, Middle, Right};

/// Size and weight of text: 0 normal, 1 half bold, 2 bold.
fn write(text: &str, font: (f64, u8), ink: u32, r: NSRect, side: Side) {
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(if r.size.height > font.0 * 2. {
        NSLineBreakMode::ByWordWrapping
    } else {
        NSLineBreakMode::ByTruncatingTail
    });
    style.setAlignment(match side {
        Left => NSTextAlignment::Left,
        Right => NSTextAlignment::Right,
        Middle => NSTextAlignment::Center,
    });
    let weight = unsafe {
        match font.1 {
            0 => NSFontWeightRegular,
            1 => NSFontWeightSemibold,
            _ => NSFontWeightBold,
        }
    };
    let face = NSFont::monospacedDigitSystemFontOfSize_weight(font.0, weight);
    let ink = colour(ink);
    let values: [&AnyObject; 3] = [&face, &ink, &style];
    let look = unsafe {
        NSDictionary::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &values,
        )
    };
    unsafe { NSString::from_str(text).drawInRect_withAttributes(r, Some(&look)) };
}

fn width(text: &str, font: (f64, u8)) -> f64 {
    let weight = unsafe {
        match font.1 {
            0 => NSFontWeightRegular,
            1 => NSFontWeightSemibold,
            _ => NSFontWeightBold,
        }
    };
    let face = NSFont::monospacedDigitSystemFontOfSize_weight(font.0, weight);
    let values: [&AnyObject; 1] = [&face];
    let look = unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &values) };
    unsafe { NSString::from_str(text).sizeWithAttributes(Some(&look)) }.width
}

fn picture_in(image: &NSImage, r: NSRect) {
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            r,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.,
            true,
            None,
        )
    };
}

/// One of macOS's own symbols in one colour, centred on a point.
fn symbol(name: &str, size: f64, ink: u32, x: f64, y: f64) {
    let found = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    );
    let shape = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, unsafe {
        NSFontWeightSemibold
    });
    let paint = NSImageSymbolConfiguration::configurationWithPaletteColors(
        &NSArray::from_retained_slice(&[colour(ink)]),
    );
    let both = shape.configurationByApplyingConfiguration(&paint);
    if let Some(i) = found.and_then(|i| i.imageWithSymbolConfiguration(&both)) {
        let s = i.size();
        picture_in(
            &i,
            rect(x - s.width / 2., y - s.height / 2., s.width, s.height),
        );
    }
}

fn mojo(r: NSRect) {
    static ART: &[u8] = include_bytes!("../ui/art/mojo.png");
    thread_local!(static IMAGE: Option<Retained<NSImage>> =
        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(ART)));
    IMAGE.with(|i| {
        if let Some(i) = i {
            let s = i.size();
            let k = (r.size.width / s.width).min(r.size.height / s.height);
            let (w, h) = (s.width * k, s.height * k);
            let x = r.origin.x + (r.size.width - w) / 2.;
            picture_in(i, rect(x, r.origin.y + (r.size.height - h) / 2., w, h));
        }
    });
}

fn bytes(b: u64) -> String {
    let gb = b as f64 / 1e9;
    match gb {
        g if g >= 999.5 => format!("{} TB", (g / 100.).round() / 10.),
        g if g >= 100. => format!("{g:.0} GB"),
        g if g >= 1. => format!("{g:.1} GB"),
        g => format!("{:.0} MB", g * 1000.),
    }
}

/// Memory is counted in 1024s, as Apple sells it.
fn ram(b: u64) -> String {
    let gb = b as f64 / f64::from(1 << 30);
    match gb {
        g if (g - g.round()).abs() < 0.01 => format!("{g:.0} GB"),
        g if g >= 1. => format!("{g:.1} GB"),
        g => format!("{:.0} MB", g * 1024.),
    }
}

fn rate(b: f64) -> String {
    match b {
        b if b >= 1e6 => format!("{:.1} MB/s", b / 1e6),
        b => format!("{:.0} KB/s", b / 1e3),
    }
}

fn time(seconds: u64) -> String {
    let (d, h, m) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, h) => format!("{h} h {m} min"),
        (1, h) => format!("1 day {h} h"),
        (d, _) => format!("{d} days"),
    }
}

fn level(part: f64, warn: f64, bad: f64) -> Two {
    match part {
        p if p >= bad => RED,
        p if p >= warn => MANGO,
        _ => GREEN,
    }
}

struct Pen<'a> {
    look: &'static Look,
    mouse: Option<NSPoint>,
    state: &'a State,
    spots: Vec<(NSRect, Click)>,
}

impl Pen<'_> {
    fn over(&self, r: NSRect) -> bool {
        self.mouse
            .is_some_and(|p| hit(&[(r, Click::Back)], p).is_some())
    }

    /// A solid block with a darker lower edge, as everywhere in MojoClean.
    fn block(&self, r: NSRect, ink: Two) {
        let radius = (r.size.width.min(r.size.height) * 0.28).min(4.);
        fill(r, radius, ink.1);
        let h = r.size.height;
        let top = rect(r.origin.x, r.origin.y, r.size.width, h - (h * 0.2).min(3.));
        fill(top, radius, ink.0);
    }

    /// Rows of blocks, filled part by part.
    fn blocks(&self, r: NSRect, rows: usize, n: usize, parts: &[(f64, Two)]) {
        let gap = 2.5;
        let (w, h) = (
            (r.size.width + gap) / n as f64,
            (r.size.height + gap) / rows as f64,
        );
        let all = (rows * n) as f64;
        let (mut ends, mut sum) = (Vec::new(), 0.);
        for (part, ink) in parts {
            // Something is never shown as nothing.
            let least = if *part > 0. { 1. } else { 0. };
            sum += (part * all).round().max(least);
            ends.push((sum, *ink));
        }
        for i in 0..rows * n {
            let ink = ends
                .iter()
                .find(|(end, _)| (i as f64) < *end)
                .map_or(self.look.empty, |e| e.1);
            let (x, y) = ((i % n) as f64 * w, (i / n) as f64 * h);
            self.block(rect(r.origin.x + x, r.origin.y + y, w - gap, h - gap), ink);
        }
    }

    /// The last readings as towers of blocks, the newest on the right.
    fn towers(&self, r: NSRect, past: &VecDeque<f64>, most: f64, n: usize, ink: Two) {
        let tall = if n == 1 { 4 } else { 7 };
        let gap = 2.;
        let (w, h) = (
            (r.size.width + gap) / n as f64,
            (r.size.height + gap) / tall as f64,
        );
        for i in 0..n {
            let v = (i + past.len())
                .checked_sub(n)
                .and_then(|k| past.get(k))
                .copied()
                .unwrap_or(0.);
            let on = (v / most.max(1e-9) * tall as f64).ceil().min(tall as f64) as usize;
            for k in 0..tall {
                let lit = k < on;
                if !lit && k > 0 {
                    continue;
                }
                let y = r.max().y - (k + 1) as f64 * h + gap;
                let at = rect(r.origin.x + i as f64 * w, y, w - gap, h - gap);
                fill(at, 1.8, if lit { ink.0 } else { self.look.empty.0 });
            }
        }
    }

    /// An icon on a solid tile.
    fn tile(&self, name: &str, ink: Two, x: f64, y: f64, size: f64) {
        fill(rect(x, y, size, size), size * 0.3, ink.1);
        fill(rect(x, y, size, size - 2.5), size * 0.3, ink.0);
        symbol(
            name,
            size * 0.44,
            0xffffff,
            x + size / 2.,
            y + size / 2. - 1.,
        );
    }

    fn card(&mut self, r: NSRect, go: Option<Click>) {
        let over = go.is_some() && self.over(r);
        let chosen = matches!(&go, Some(Click::Show(p)) if self.state.page.as_ref() == Some(p));
        if chosen {
            fill(r, 16., MANGO.0);
            let inside = rect(
                r.origin.x + 2.,
                r.origin.y + 2.,
                r.size.width - 4.,
                r.size.height - 4.,
            );
            fill(inside, 14., self.look.card);
        } else {
            fill(r, 16., if over { self.look.over } else { self.look.card });
        }
        if let Some(c) = go {
            self.spots.push((r, c));
        }
    }

    /// A small text button that ends at `right`.
    fn link(&mut self, text: &str, right: f64, y: f64, c: Click) {
        let w = width(text, (12.5, 1)) + 22.;
        let r = rect(right - w, y, w, 24.);
        if self.over(r) {
            fill(r, 12., MANGO.0);
            write(
                text,
                (12.5, 1),
                0xffffff,
                rect(r.origin.x, y + 4., w, 17.),
                Middle,
            );
        } else {
            fill(r, 12., self.look.empty.0);
            let at = rect(r.origin.x, y + 4., w, 17.);
            write(text, (12.5, 1), self.look.link, at, Middle);
        }
        self.spots.push((r, c));
    }

    fn button(&mut self, text: &str, r: NSRect, main: bool, c: Option<Click>) {
        let radius = r.size.height / 2.;
        let over = c.is_some() && self.over(r);
        let (ink, words) = match (main, c.is_some()) {
            (true, true) => ((if over { 0xff6a1a } else { 0xf25a0a }, 0xc24000), 0xffffff),
            _ => (
                (
                    if over { self.look.over } else { self.look.card },
                    self.look.empty.1,
                ),
                if c.is_some() {
                    self.look.text
                } else {
                    self.look.dim
                },
            ),
        };
        fill(r, radius, ink.1);
        let top = rect(r.origin.x, r.origin.y, r.size.width, r.size.height - 3.);
        fill(top, radius - 1.5, ink.0);
        let y = r.origin.y + (r.size.height - 21.) / 2.;
        write(
            text,
            (13.5, 1),
            words,
            rect(r.origin.x, y, r.size.width, 19.),
            Middle,
        );
        if let Some(c) = c {
            self.spots.push((r, c));
        }
    }

    /// Icon, title and one line below it.
    fn head(&self, r: NSRect, icon: &str, ink: Two, title: &str, line: &str, line_ink: u32) {
        let (x, y) = (r.origin.x + 12., r.origin.y + 12.);
        self.tile(icon, ink, x, y, 32.);
        let w = r.max().x - x - 50.;
        write(
            title,
            (13.5, 1),
            self.look.text,
            rect(x + 41., y - 1., w, 18.),
            Left,
        );
        write(
            line,
            (12., 0),
            line_ink,
            rect(x + 41., y + 16., w, 17.),
            Left,
        );
    }
}

const TOP: f64 = 92.;
const CARD: f64 = 112.;
const TALLER: f64 = 128.;
const TIP: f64 = 74.;
const FOOT: f64 = 100.;

fn height(drives: usize) -> f64 {
    let rows = (drives.clamp(1, 4) + 2).div_ceil(2) as f64;
    TOP + rows * (CARD + GAP) + TALLER + GAP + TIP + FOOT
}

/// Every page of details is as tall as what it shows.
fn page_height(page: &Page) -> f64 {
    const BUTTON: f64 = 14. + 62.;
    match page {
        Page::Disk(m) if m == "/" => 490. + BUTTON,
        Page::Disk(_) => 460. + BUTTON,
        Page::Memory => 531. + BUTTON,
        Page::Processor => 610. + PAD,
        Page::Network => 513. + BUTTON,
    }
}

fn paint(all: NSRect, s: &State, which: usize) -> Vec<(NSRect, Click)> {
    let look = if settings::dark() { &DARK } else { &LIGHT };
    let (on, at) = MOUSE.get();
    let mut pen = Pen {
        look,
        mouse: (on == which).then_some(at),
        state: s,
        spots: Vec::new(),
    };
    fill(all, 20., look.paper);
    if which == 0 {
        overview(&mut pen, all);
    } else if let (Some(page), Some(now)) = (&s.page, &s.now) {
        let title = match page {
            Page::Disk(m) => now
                .drives
                .iter()
                .find(|d| d.1 == *m)
                .map_or("Disk", |d| &d.0),
            Page::Memory => "Memory",
            Page::Processor => "Processor",
            Page::Network => "Network",
        };
        write(
            title,
            (19., 2),
            look.text,
            rect(PAD + 2., 18., 280., 26.),
            Left,
        );
        let x = rect(W - PAD - 28., 17., 28., 28.);
        let ink = if pen.over(x) {
            look.empty.1
        } else {
            look.empty.0
        };
        fill(x, 14., ink);
        symbol("xmark", 10.5, look.text, x.origin.x + 14., x.origin.y + 14.);
        pen.spots.push((x, Click::Back));
        match page {
            Page::Disk(m) => disk_page(&mut pen, all, now, m),
            Page::Memory => memory_page(&mut pen, all, now),
            Page::Processor => processor_page(&mut pen, now),
            Page::Network => network_page(&mut pen, all, now),
        }
    }
    pen.spots
}

fn port_name(s: &State, port: &str) -> String {
    let known = s.about.as_ref().and_then(|a| {
        let p = a.ports.iter().find(|p| p.0 == port)?;
        Some(p.1.clone())
    });
    known.unwrap_or_else(|| {
        if port.starts_with("utun") {
            "VPN"
        } else {
            "Network"
        }
        .into()
    })
}

fn heat_text(t: Option<f64>) -> Option<String> {
    t.map(|t| format!("{t:.0}°C"))
}

/// The one thing most worth doing, from real readings only.
fn advice(
    now: &Now,
) -> (
    &'static str,
    Two,
    String,
    String,
    Option<(&'static str, Click)>,
) {
    let full = now
        .drives
        .iter()
        .min_by(|a, b| (a.3 as f64 / a.2 as f64).total_cmp(&(b.3 as f64 / b.2 as f64)));
    if let Some((name, _, total, free)) = full {
        if (*free as f64) < *total as f64 * 0.1 {
            return (
                "externaldrive.fill.badge.exclamationmark",
                RED,
                format!("{name} is almost full"),
                format!("Only {} left. Look for leftovers.", bytes(*free)),
                Some(("Scan", Click::Open("cleanup"))),
            );
        }
    }
    let total = now.memory.total;
    let top = now.apps.first();
    if now.memory_left < 15 || now.swap > total / 2 {
        let name = top.and_then(|a| a["name"].as_str()).unwrap_or("An app");
        let much = top.and_then(|a| a["memory"].as_u64()).unwrap_or(0);
        return (
            "memorychip",
            PINK,
            "Memory is stretched".into(),
            format!("{name} holds {}, the most of all.", ram(much)),
            Some(("See apps", Click::Show(Page::Memory))),
        );
    }
    if now.awake > 14 * 86400 {
        return (
            "arrow.clockwise",
            SUN,
            "Time for a restart".into(),
            format!("Your Mac has been on for {}.", time(now.awake)),
            None,
        );
    }
    (
        "checkmark",
        GREEN,
        "Nothing to do".into(),
        "Your Mac is in good shape.".into(),
        None,
    )
}

fn overview(pen: &mut Pen, all: NSRect) {
    let look = pen.look;
    let s = pen.state;
    mojo(rect(W - PAD - 78., 8., 80., 80.));
    let about = s.about.as_ref();
    let model = about.map_or(String::new(), |a| format!("{} · {}", a.model, a.chip));
    write(
        &model,
        (12.5, 0),
        look.dim,
        rect(PAD + 2., 50., 270., 18.),
        Left,
    );
    if let Some(now) = &s.now {
        let least = now
            .drives
            .iter()
            .map(|d| d.3 as f64 / d.2.max(1) as f64)
            .fold(1., f64::min);
        let (word, ink) = if least < 0.05 || now.memory_left < 12 {
            ("needs care", look.bad)
        } else if least < 0.15 || now.memory_left < 30 || now.swap > now.memory.total / 2 {
            ("is fair", look.link)
        } else {
            ("is great", look.good)
        };
        write(
            "Your Mac",
            (21., 2),
            look.text,
            rect(PAD + 2., 22., 100., 28.),
            Left,
        );
        write(word, (21., 2), ink, rect(PAD + 103., 22., 180., 28.), Left);

        let mut cell = 0;
        let mut place = |h: f64| {
            let r = rect(
                PAD + (cell % 2) as f64 * (HALF + GAP),
                TOP + (cell / 2) as f64 * (CARD + GAP),
                HALF,
                h,
            );
            cell += 1;
            r
        };
        for (i, (name, mount, total, free)) in now.drives.iter().take(4).enumerate() {
            let r = place(CARD);
            let used = 1. - *free as f64 / (*total).max(1) as f64;
            pen.card(r, Some(Click::Show(Page::Disk(mount.clone()))));
            let icon = if i == 0 {
                "internaldrive"
            } else {
                "externaldrive"
            };
            let ink = if used > 0.95 { look.bad } else { look.dim };
            pen.head(r, icon, MANGO, name, &format!("{} free", bytes(*free)), ink);
            let bar = rect(r.origin.x + 12., r.origin.y + 55., HALF - 24., 15.);
            pen.blocks(bar, 1, 14, &[(used, level(used, 0.8, 0.95))]);
            pen.link(
                "Free up",
                r.max().x - 11.,
                r.max().y - 34.,
                Click::Open("cleanup"),
            );
        }
        {
            let r = place(CARD);
            let used = 1. - f64::from(now.memory_left) / 100.;
            pen.card(r, Some(Click::Show(Page::Memory)));
            let text = format!("{} free", ram(now.memory.free()));
            pen.head(r, "memorychip", PINK, "Memory", &text, look.dim);
            let bar = rect(r.origin.x + 12., r.origin.y + 55., HALF - 24., 15.);
            pen.blocks(bar, 1, 14, &[(used, level(used, 0.7, 0.88))]);
            if s.freeing {
                let at = rect(r.origin.x + 12., r.max().y - 29., HALF - 24., 17.);
                write("Freeing up…", (12.5, 1), look.dim, at, Right);
            } else {
                pen.link(
                    "Free up",
                    r.max().x - 11.,
                    r.max().y - 34.,
                    Click::FreeMemory,
                );
            }
        }
        {
            let r = place(CARD);
            pen.card(r, Some(Click::Show(Page::Processor)));
            let text = format!("{:.0}% busy", now.cpu * 100.);
            pen.head(r, "cpu", GREEN, "Processor", &text, look.dim);
            let bar = rect(r.origin.x + 12., r.origin.y + 55., HALF - 24., 15.);
            pen.blocks(bar, 1, 14, &[(now.cpu, level(now.cpu, 0.5, 0.8))]);
            if let Some(t) = heat_text(now.chip_heat) {
                let ink = if now.chip_heat > Some(95.) {
                    look.bad
                } else {
                    look.dim
                };
                let at = rect(r.origin.x + 12., r.max().y - 29., HALF - 24., 17.);
                write(&format!("Chip at {t}"), (12.5, 0), ink, at, Left);
            }
        }
        // Network and devices always share the last row.
        let y = TOP + (now.drives.len().clamp(1, 4) + 2).div_ceil(2) as f64 * (CARD + GAP);
        let r = rect(PAD, y, HALF, TALLER);
        pen.card(r, Some(Click::Show(Page::Network)));
        let (name, line) = match &now.net {
            Some((port, _)) => (port_name(s, port), "Connected"),
            None => ("Network".into(), "Not connected"),
        };
        let icon = if name == "Wi-Fi" { "wifi" } else { "network" };
        pen.head(r, icon, BLUE, &name, line, look.dim);
        for (i, (icon, v)) in [("arrow.down", now.down), ("arrow.up", now.up)]
            .into_iter()
            .enumerate()
        {
            let x = r.origin.x + 12. + i as f64 * 80.;
            symbol(icon, 10., BLUE.0, x + 6., r.origin.y + 66.);
            let at = rect(x + 16., r.origin.y + 58., 68., 17.);
            write(&rate(v), (12., 1), look.text, at, Left);
        }
        let label = if s.testing.is_some() {
            "Testing…"
        } else {
            "Test speed"
        };
        pen.link(label, r.max().x - 11., r.max().y - 35., Click::SpeedTest);

        let r = rect(PAD + HALF + GAP, y, HALF, TALLER);
        devices(pen, r, now);

        let r = rect(PAD, y + TALLER + GAP, INNER, TIP - GAP);
        let (icon, ink, title, line, act) = advice(now);
        pen.card(r, None);
        pen.tile(icon, ink, r.origin.x + 12., r.origin.y + 13., 36.);
        let said = s
            .said
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(6));
        let room = if act.is_some() {
            INNER - 150.
        } else {
            INNER - 74.
        };
        let x = r.origin.x + 60.;
        match said {
            Some((text, _)) => {
                let at = rect(x, r.origin.y + 21., INNER - 74., 19.);
                write(text, (13.5, 1), look.text, at, Left)
            }
            None => {
                let y = r.origin.y;
                write(
                    &title,
                    (13.5, 1),
                    look.text,
                    rect(x, y + 12., room, 18.),
                    Left,
                );
                write(
                    &line,
                    (12., 0),
                    look.dim,
                    rect(x, y + 31., room + 14., 17.),
                    Left,
                );
                if let Some((text, c)) = act {
                    pen.link(text, r.max().x - 12., y + 9., c);
                }
            }
        }
    } else {
        write(
            "Looking at your Mac…",
            (17., 2),
            look.text,
            rect(PAD + 2., 24., 260., 24.),
            Left,
        );
    }

    let y = all.size.height - 92.;
    // The same little sun and moon as in the window.
    let night = settings::dark();
    let r = rect(PAD, y + 6., 56., 31.);
    let (sky, edge) = if night {
        (0x4b5f93, 0x35466f)
    } else {
        (0xffc46b, 0xe79a35)
    };
    fill(r, 15.5, edge);
    fill(rect(PAD, y + 9., 56., 28.), 14., sky);
    let x = PAD + if night { 28.5 } else { 3.5 };
    let (face, low, eye) = if night {
        (0xffefc9, 0xdcc48c, 0x5a4520)
    } else {
        (0xff7a14, 0xd65a00, 0x3a1400)
    };
    fill(rect(x, y + 10.5, 24., 24.), 12., low);
    fill(rect(x, y + 10.5, 24., 21.5), 10.7, face);
    if night {
        fill(rect(x + 5.5, y + 20., 4.5, 1.7), 0.8, eye);
        fill(rect(x + 14., y + 20., 4.5, 1.7), 0.8, eye);
        fill(rect(x + 10.5, y + 24., 3., 3.), 1.5, eye);
    } else {
        fill(rect(x + 6., y + 18.5, 3.2, 3.6), 1.6, eye);
        fill(rect(x + 14.8, y + 18.5, 3.2, 3.6), 1.6, eye);
        fill(rect(x + 9.5, y + 24.5, 5., 2.6), 1.3, eye);
    }
    pen.spots.push((r, Click::Dark));
    let open = rect(PAD + 68., y, INNER - 136., 43.);
    pen.button("Open MojoClean", open, true, Some(Click::Open("smart")));
    let r = rect(W - PAD - 40., y + 1., 40., 40.);
    fill(r, 20., if pen.over(r) { look.over } else { look.card });
    symbol("power", 14., look.dim, r.origin.x + 20., r.origin.y + 20.);
    pen.spots.push((r, Click::Exit));

    let y = y + 57.;
    let on = s.login;
    let x = W / 2. - 78.;
    fill(
        rect(x, y, 17., 17.),
        5.5,
        if on { 0xf25a0a } else { look.dim },
    );
    if on {
        symbol("checkmark", 9., 0xffffff, x + 8.5, y + 8.5);
    } else {
        fill(rect(x + 1.5, y + 1.5, 14., 14.), 4.2, look.card);
    }
    write(
        "Start with my Mac",
        (12.5, 0),
        look.text,
        rect(x + 25., y, 150., 18.),
        Left,
    );
    pen.spots
        .push((rect(x - 6., y - 6., 170., 29.), Click::Login));
}

fn devices(pen: &mut Pen, r: NSRect, now: &Now) {
    let look = pen.look;
    pen.card(r, None);
    let (x, mut y) = (r.origin.x + 14., r.origin.y + 12.);
    let w = HALF - 28.;
    write("Connected", (13.5, 1), look.text, rect(x, y, w, 18.), Left);
    y += 26.;
    let mut left = 3;
    for (name, mount, ..) in now.drives.iter().skip(1).take(left) {
        symbol("externaldrive", 11.5, look.dim, x + 8., y + 9.);
        let c = Click::Eject(mount.clone());
        let sure = is_sure(pen.state, &c);
        let at = rect(r.max().x - 40., y - 3., 28., 24.);
        write(
            name,
            (12.5, 0),
            look.text,
            rect(x + 23., y, w - 60., 17.),
            Left,
        );
        if sure {
            pen.link("Eject?", r.max().x - 10., y - 3., c);
        } else {
            if pen.over(at) {
                fill(at, 8., look.empty.0);
            }
            symbol("eject.fill", 11.5, look.link, at.origin.x + 14., y + 9.);
            pen.spots.push((at, c));
        }
        y += 28.;
        left -= 1;
    }
    let near = pen.state.about.as_ref().map_or(&[][..], |a| &a.devices[..]);
    for d in near.iter().take(left) {
        let icon = match d.kind.as_str() {
            "Keyboard" => "keyboard",
            "Mouse" => "computermouse",
            "Headphones" | "Headset" => "headphones",
            _ => "dot.radiowaves.left.and.right",
        };
        symbol(icon, 11.5, look.dim, x + 8., y + 9.);
        let room = if d.battery.is_some() {
            w - 62.
        } else {
            w - 23.
        };
        write(
            &d.name,
            (12.5, 0),
            look.text,
            rect(x + 23., y, room, 17.),
            Left,
        );
        if let Some(b) = &d.battery {
            write(b, (12., 1), look.dim, rect(x, y, w, 17.), Right);
        }
        y += 28.;
    }
    if now.drives.len() < 2 && near.is_empty() {
        write(
            "Nothing connected",
            (12.5, 0),
            look.dim,
            rect(x, y, w, 17.),
            Left,
        );
    }
}

/// The large number at the top of a page.
fn number(pen: &Pen, big: &str, after: &str, ink: u32) {
    let w = width(big, (37., 2)) + 9.;
    write(big, (37., 2), ink, rect(PAD + 1., 52., INNER, 46.), Left);
    let at = rect(PAD + w, 74., INNER - w, 20.);
    write(after, (13.5, 0), pen.look.dim, at, Left);
}

fn legend(pen: &Pen, y: f64, items: &[(&str, String, Two)]) {
    let w = INNER / items.len() as f64;
    for (i, (name, value, ink)) in items.iter().enumerate() {
        let x = PAD + 2. + i as f64 * w;
        pen.block(rect(x, y + 3., 10., 12.), *ink);
        write(
            name,
            (12., 0),
            pen.look.dim,
            rect(x + 16., y, w - 16., 17.),
            Left,
        );
        write(
            value,
            (13.5, 1),
            pen.look.text,
            rect(x + 16., y + 16., w - 16., 19.),
            Left,
        );
    }
}

/// Two cards side by side with a value and a plain sentence.
fn facts(pen: &mut Pen, y: f64, two: [(&str, String, &str); 2]) {
    let look = pen.look;
    for (i, (name, value, line)) in two.into_iter().enumerate() {
        let r = rect(PAD + i as f64 * (HALF + GAP), y, HALF, 86.);
        pen.card(r, None);
        let (x, w) = (r.origin.x + 14., HALF - 28.);
        write(name, (13., 1), look.text, rect(x, y + 11., w, 18.), Left);
        write(&value, (13., 1), look.link, rect(x, y + 11., w, 18.), Right);
        write(line, (12., 0), look.dim, rect(x, y + 35., w, 46.), Left);
    }
}

fn app_rows(pen: &mut Pen, y: f64, n: usize, apps: &[&Value], value: impl Fn(&Value) -> String) {
    let look = pen.look;
    let r = rect(PAD, y, INNER, n as f64 * 34. + 12.);
    pen.card(r, None);
    for (i, a) in apps.iter().take(n).enumerate() {
        let y = y + 6. + i as f64 * 34.;
        let path = a["path"].as_str().unwrap_or_default();
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        picture_in(&icon, rect(PAD + 11., y + 5., 24., 24.));
        let name = a["name"].as_str().unwrap_or_default();
        write(
            name,
            (13., 0),
            look.text,
            rect(PAD + 44., y + 8., 160., 18.),
            Left,
        );
        let at = rect(PAD + 200., y + 8., 84., 18.);
        write(&value(a), (13., 1), look.text, at, Right);
        if a["canQuit"] == true {
            let c = Click::QuitApp(path.into());
            let text = if is_sure(pen.state, &c) {
                "Sure?"
            } else {
                "Quit"
            };
            pen.link(text, W - PAD - 9., y + 5., c);
        }
    }
}

fn section(pen: &Pen, text: &str, y: f64) {
    write(
        text,
        (13.5, 1),
        pen.look.text,
        rect(PAD + 2., y, INNER, 18.),
        Left,
    );
}

fn disk_page(pen: &mut Pen, all: NSRect, now: &Now, mount: &str) {
    let look = pen.look;
    let Some((_, _, total, free)) = now.drives.iter().find(|d| d.1 == mount) else {
        return;
    };
    let part = |b: u64| b as f64 / (*total).max(1) as f64;
    let ink = if part(*free) < 0.05 {
        look.bad
    } else {
        look.text
    };
    number(
        pen,
        &bytes(*free),
        &format!("free of {}", bytes(*total)),
        ink,
    );
    let inks = [MANGO, PINK, BLUE, GREEN];
    let used = total - free;
    let top = pen.state.top.as_ref().map(|t| &t.1[..]);
    let list = top.unwrap_or_default();
    let mut parts: Vec<(f64, Two)> = list
        .iter()
        .zip(inks)
        .map(|((_, b), ink)| (part((*b).min(used)), ink))
        .collect();
    let known: f64 = parts.iter().map(|p| p.0).sum();
    parts.push(((part(used) - known).max(0.), SUN));
    pen.blocks(rect(PAD, 108., INNER, 74.), 4, 24, &parts);

    section(
        pen,
        if mount == "/" {
            "Biggest in your home folder"
        } else {
            "Biggest folders"
        },
        200.,
    );
    pen.card(rect(PAD, 226., INNER, 5. * 30. + 14.), None);
    let mut rows: Vec<(String, u64, Two)> = list
        .iter()
        .zip(inks)
        .map(|((n, b), i)| (n.clone(), *b, i))
        .collect();
    if rows.is_empty() {
        let text = if top.is_some() {
            "Open Space Map once, and the biggest folders show up here."
        } else {
            "Looking…"
        };
        write(
            text,
            (13., 0),
            look.dim,
            rect(PAD + 16., 280., INNER - 32., 40.),
            Middle,
        );
    } else {
        let sum: u64 = rows.iter().map(|r| r.1).sum();
        rows.push(("Everything else".into(), used.saturating_sub(sum), SUN));
        for (i, (name, b, ink)) in rows.iter().enumerate() {
            let y = 234. + i as f64 * 30.;
            pen.block(rect(PAD + 14., y + 7., 12., 15.), *ink);
            write(
                name,
                (13., 0),
                look.text,
                rect(PAD + 36., y + 6., 220., 18.),
                Left,
            );
            write(
                &bytes(*b),
                (13., 1),
                look.text,
                rect(PAD, y + 6., INNER - 14., 18.),
                Right,
            );
        }
    }
    if mount == "/" {
        let (word, line) = match pen.state.about.as_ref().and_then(|a| a.disk_ok) {
            Some(true) => ("Good", "The disk's own check reports no problem."),
            Some(false) => ("Failing", "Back up now. The disk reports a fault."),
            None => ("–", "This disk does not report its health."),
        };
        let warm = now.disk_heat.is_some_and(|t| t > 70.);
        let line2 = match now.disk_heat {
            None => "This disk does not report its temperature.",
            Some(_) if warm => "Warmer than usual. Give your Mac some air.",
            Some(_) => "In its normal working range.",
        };
        let heat = heat_text(now.disk_heat).unwrap_or("–".into());
        facts(
            pen,
            404.,
            [("Health", word.into(), line), ("Temperature", heat, line2)],
        );
    } else {
        let c = Click::Eject(mount.into());
        let r = rect(PAD, 404., INNER, 56.);
        pen.card(r, None);
        pen.tile("eject.fill", MANGO, PAD + 12., 416., 32.);
        write(
            "Safe to unplug only after ejecting",
            (13., 0),
            look.text,
            rect(PAD + 56., 423., 230., 18.),
            Left,
        );
        let text = if is_sure(pen.state, &c) {
            "Sure?"
        } else {
            "Eject"
        };
        pen.link(text, W - PAD - 12., 420., c);
    }
    let y = all.size.height - 62.;
    pen.button(
        "Free up space",
        rect(PAD, y, HALF, 43.),
        true,
        Some(Click::Open("cleanup")),
    );
    let r = rect(PAD + HALF + GAP, y, HALF, 43.);
    pen.button("Open Space Map", r, false, Some(Click::Open("space")));
}

fn memory_page(pen: &mut Pen, all: NSRect, now: &Now) {
    let m = now.memory;
    let part = |b: u64| b as f64 / m.total.max(1) as f64;
    number(
        pen,
        &ram(m.free()),
        &format!("free of {}", ram(m.total)),
        pen.look.text,
    );
    pen.blocks(
        rect(PAD, 108., INNER, 56.),
        3,
        24,
        &[
            (part(m.apps), MANGO),
            (part(m.wired), BLUE),
            (part(m.squeezed), PINK),
        ],
    );
    legend(
        pen,
        174.,
        &[
            ("Apps", ram(m.apps), MANGO),
            ("macOS", ram(m.wired), BLUE),
            ("Compressed", ram(m.squeezed), PINK),
        ],
    );
    let used = 100 - now.memory_left;
    let line = match used {
        0..=69 => "Your Mac has room for more work.",
        70..=87 => "Getting tight. Close what you do not need.",
        _ => "Very tight. Quitting an app will help.",
    };
    let swap = if now.swap > m.total / 2 {
        "A lot has moved to the disk, which is slower."
    } else {
        "Memory that macOS moved to the disk."
    };
    facts(
        pen,
        222.,
        [
            ("Pressure", format!("{used}%"), line),
            ("Swap", ram(now.swap), swap),
        ],
    );
    section(pen, "Using the most memory", 324.);
    let apps: Vec<&Value> = now.apps.iter().collect();
    app_rows(pen, 349., 5, &apps, |a| {
        ram(a["memory"].as_u64().unwrap_or(0))
    });
    let y = all.size.height - 62.;
    let (text, c) = match (pen.state.freeing, pen.state.freed) {
        (true, _) => ("Freeing up…".into(), None),
        (_, Some(Some(b))) if b > 100 << 20 => (format!("{} freed", ram(b)), None),
        (_, Some(Some(_))) => ("Nothing more to free".into(), None),
        (_, Some(None)) => ("Too full. Quit an app instead".into(), None),
        _ => ("Free up memory".into(), Some(Click::FreeMemory)),
    };
    pen.button(&text, rect(PAD, y, INNER, 43.), true, c);
}

fn processor_page(pen: &mut Pen, now: &Now) {
    let after = format!("busy across {} cores", now.cores.len());
    number(
        pen,
        &format!("{:.0}%", now.cpu * 100.),
        &after,
        pen.look.text,
    );
    let ink = level(now.cpu, 0.5, 0.8);
    pen.card(rect(PAD, 106., INNER, 78.), None);
    pen.towers(
        rect(PAD + 12., 116., INNER - 24., 58.),
        &pen.state.cpu_past,
        1.,
        PAST,
        ink,
    );
    section(pen, "Each core", 200.);
    pen.card(rect(PAD, 225., INNER, 66.), None);
    let n = now.cores.len().max(1);
    let w = (INNER - 24. + 6.) / n as f64;
    for (i, c) in now.cores.iter().enumerate() {
        let at = rect(PAD + 12. + i as f64 * w, 235., w - 6., 46.);
        let one = VecDeque::from([*c]);
        pen.towers(at, &one, 1., 1, level(*c, 0.5, 0.85));
    }
    let line = match now.chip_heat {
        None => "This Mac does not report it.",
        Some(t) if t > 95. => "Very warm. Heavy work is running.",
        Some(t) if t > 75. => "Warm, as expected under load.",
        Some(_) => "Cool and in its normal range.",
    };
    let heat = heat_text(now.chip_heat).unwrap_or("–".into());
    let on = "Since the last restart.";
    facts(
        pen,
        303.,
        [("Chip", heat, line), ("Awake", time(now.awake), on)],
    );
    section(pen, "Working the hardest", 403.);
    let mut apps: Vec<&Value> = now.apps.iter().collect();
    let cpu = |a: &Value| a["cpu"].as_f64().unwrap_or(0.);
    apps.sort_by(|a, b| cpu(b).total_cmp(&cpu(a)));
    // Shares of the whole processor, so they add up to the number on top.
    let cores = now.cores.len().max(1) as f64;
    app_rows(pen, 428., 5, &apps, |a| format!("{:.1}%", cpu(a) / cores));
}

fn network_page(pen: &mut Pen, all: NSRect, now: &Now) {
    let look = pen.look;
    let s = pen.state;
    for (i, (name, v, past, ink)) in [
        ("Download", now.down, &s.down_past, BLUE),
        ("Upload", now.up, &s.up_past, MANGO),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 60. + i as f64 * 122.;
        pen.card(rect(PAD, y, INNER, 110.), None);
        write(
            name,
            (13., 1),
            look.dim,
            rect(PAD + 14., y + 13., 120., 18.),
            Left,
        );
        write(
            &rate(v),
            (17., 2),
            look.text,
            rect(PAD, y + 9., INNER - 14., 24.),
            Right,
        );
        let most = past.iter().copied().fold(50e3, f64::max);
        pen.towers(
            rect(PAD + 12., y + 42., INNER - 24., 56.),
            past,
            most,
            PAST,
            ink,
        );
    }
    let r = rect(PAD, 304., INNER, 70.);
    pen.card(r, None);
    let (name, address) = match &now.net {
        Some((port, address)) => (port_name(s, port), address.clone()),
        None => ("Not connected".into(), "–".into()),
    };
    for (i, (k, v)) in [("Connection", name), ("Your address here", address)]
        .into_iter()
        .enumerate()
    {
        let y = 313. + i as f64 * 27.;
        write(k, (13., 0), look.dim, rect(PAD + 14., y, 150., 18.), Left);
        write(
            &v,
            (13., 1),
            look.text,
            rect(PAD, y, INNER - 14., 18.),
            Right,
        );
    }
    section(pen, "Internet speed", 390.);
    let r = rect(PAD, 415., INNER, 98.);
    pen.card(r, None);
    let line = rect(PAD + 14., 480., INNER - 28., 18.);
    match (s.testing, s.speed) {
        (_, Some(Some(v))) => {
            let mbps = |v: f64| match v {
                v if v <= 0. => "…".into(),
                v if v < 10. => format!("{v:.1} Mbps"),
                v => format!("{v:.0} Mbps"),
            };
            let delay = v.delay.map_or("–".into(), |d| format!("{d:.0} ms"));
            for (i, (name, value)) in [
                ("Download", mbps(v.down)),
                ("Upload", mbps(v.up)),
                ("Delay", delay),
            ]
            .into_iter()
            .enumerate()
            {
                let x = PAD + 14. + i as f64 * 118.;
                write(name, (12., 0), look.dim, rect(x, 426., 110., 17.), Left);
                write(&value, (17., 2), look.text, rect(x, 443., 116., 24.), Left);
            }
            let text = match v.down {
                _ if s.testing.is_some() => "Testing with Apple's servers…",
                d if d >= 100. => "Fast enough for a whole home.",
                d if d >= 25. => "Good for 4K video and calls.",
                d if d >= 5. => "Fine for HD video and calls.",
                _ => "Slow. Video may stop now and then.",
            };
            write(text, (12.5, 0), look.dim, line, Left);
        }
        (Some(_), None) => write(
            "Testing with Apple's servers…",
            (13., 0),
            look.dim,
            rect(PAD + 14., 440., INNER - 28., 18.),
            Left,
        ),
        (_, Some(None)) => {
            let at = rect(PAD + 14., 440., INNER - 28., 40.);
            let text = "The test did not finish. Check the connection and try again.";
            write(text, (13., 0), look.text, at, Left);
        }
        _ => {
            let at = rect(PAD + 14., 434., INNER - 28., 60.);
            let text = "Downloads and uploads test data with Apple's servers for a few seconds. It uses some of your internet data.";
            write(text, (13., 0), look.dim, at, Left);
        }
    }
    let y = all.size.height - 62.;
    let c = s.testing.is_none().then_some(Click::SpeedTest);
    let text = match (s.testing, s.speed) {
        (Some(_), _) => "Testing…",
        (_, Some(_)) => "Test again",
        _ => "Test speed",
    };
    pen.button(text, rect(PAD, y, INNER, 43.), true, c);
}

/// Readings of the invented Mac, for pictures that can be shared.
#[cfg(debug_assertions)]
fn invented(s: &mut State) {
    let d = &demo::data()["health"];
    let wave = |n: usize, k: f64| ((n as f64 * k).sin() + 1.) / 2.;
    for n in 0..PAST {
        take_in(
            s,
            Now {
                drives: vec![
                    (
                        "Macintosh HD".into(),
                        "/".into(),
                        494_000_000_000,
                        112_000_000_000,
                    ),
                    (
                        "Backup".into(),
                        "/Volumes/Backup".into(),
                        1_000_000_000_000,
                        418_000_000_000,
                    ),
                ],
                memory: Memory {
                    total: 17_179_869_184,
                    apps: 6_900_000_000,
                    wired: 2_100_000_000,
                    squeezed: 1_200_000_000,
                },
                memory_left: 41,
                swap: 1_100_000_000,
                cpu: 0.12 + 0.22 * wave(n, 0.31) * wave(n, 0.07),
                cores: (0..10).map(|c| 0.08 + 0.6 * wave(c * 3 + n, 0.9)).collect(),
                chip_heat: Some(46.),
                disk_heat: Some(34.),
                apps: d["apps"].as_array().cloned().unwrap_or_default(),
                net: Some(("en0".into(), "192.0.2.24".into())),
                down: 2_400_000. * wave(n, 0.23),
                up: 380_000. * wave(n, 0.41),
                awake: 93_600,
            },
        );
    }
    s.about = Some(About {
        model: "MacBook Air".into(),
        chip: "Apple M4".into(),
        devices: vec![],
        ports: vec![("en0".into(), "Wi-Fi".into())],
        disk_ok: Some(true),
    });
    let gb = |n: f64| (n * 1e9) as u64;
    s.top = Some((
        "/".into(),
        [
            ("Movies", 61.4),
            ("Pictures", 48.2),
            ("Library", 37.9),
            ("Code", 29.6),
            ("Music", 18.3),
        ]
        .map(|(name, n)| (name.to_string(), gb(n)))
        .to_vec(),
    ));
}

/// Development only: saves every panel as a picture, twice as large.
#[cfg(debug_assertions)]
pub fn picture(dir: &str) {
    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let mut r = Reader::new();
    let h = height(procs::drives().len());
    STATE.with_borrow_mut(|s| {
        if demo::on() {
            invented(s);
        } else {
            for _ in 0..12 {
                take_in(s, r.read(Duration::from_millis(300)));
            }
            s.about = Some(sense::about());
            s.top = Some(("/".into(), biggest("/")));
        }
        s.speed = Some(Some(Speed {
            down: 212.,
            up: 96.,
            delay: Some(11.),
        }));
    });
    for (name, page) in [
        ("main", None),
        ("disk", Some(Page::Disk("/".into()))),
        ("memory", Some(Page::Memory)),
        ("processor", Some(Page::Processor)),
        ("network", Some(Page::Network)),
    ] {
        let which = usize::from(page.is_some());
        let h = page.as_ref().map_or(h, page_height);
        STATE.with_borrow_mut(|s| s.page = page);
        let v = view(mtm, which, h);
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), W as isize * 2, h as isize * 2,
                8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
            )
        }
        .unwrap();
        rep.setSize(v.bounds().size);
        v.cacheDisplayInRect_toBitmapImageRep(v.bounds(), &rep);
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        };
        let _ = std::fs::write(format!("{dir}/p-{name}.png"), png.unwrap().to_vec());
    }
}
