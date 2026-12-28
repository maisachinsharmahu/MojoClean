//! The window: a web view showing `ui/index.html`, and the commands the page
//! may ask for. Runs in its own process, so closing it frees everything.

use crate::junk::{self, Item};
use crate::{
    apps, clean, clutter, dev, home, inside, mac, map, now, picked, pop, preview, procs, protect,
    settings, whatsapp,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_web_kit::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

const PAGE: &str = include_str!("../ui/index.html");
const ART: [(&str, &[u8]); 11] = [
    ("mojo", include_bytes!("../ui/art/mojo.png")),
    ("mojo-search", include_bytes!("../ui/art/mojo-search.png")),
    ("mojo-party", include_bytes!("../ui/art/mojo-party.png")),
    ("logo", include_bytes!("../ui/art/logo.png")),
    ("t-cleanup", include_bytes!("../ui/art/t-cleanup.webp")),
    ("t-trash", include_bytes!("../ui/art/t-trash.webp")),
    ("t-protect", include_bytes!("../ui/art/t-protect.webp")),
    (
        "t-performance",
        include_bytes!("../ui/art/t-performance.webp"),
    ),
    ("t-apps", include_bytes!("../ui/art/t-apps.webp")),
    ("t-clutter", include_bytes!("../ui/art/t-clutter.webp")),
    ("t-dev", include_bytes!("../ui/art/t-dev.webp")),
];
/// Figtree, SIL Open Font License, see ui/fonts.
const FONT: &[u8] = include_bytes!("../ui/fonts/figtree.woff2");

/// The page with its pictures inside, so nothing is loaded from anywhere.
fn page() -> Retained<NSString> {
    let text = |data: &[u8]| {
        NSData::with_bytes(data)
            .base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0))
            .to_string()
    };
    let art: String = ART
        .iter()
        .map(|(name, png)| format!("'{name}':'data:image;base64,{}',", text(png)))
        .collect();
    NSString::from_str(
        &PAGE
            .replace("/*FONT*/", &text(FONT))
            .replace("/*ART*/", &art)
            .replace("/*LOUD*/0", if settings::sounds() { "1" } else { "0" })
            .replace("/*DARK*/0", if settings::dark() { "1" } else { "0" })
            .replace("/*VIEW*/'smart'", &format!("'{}'", start_view())),
    )
}

/// The page to open on, when the menu bar panel asked for one.
fn start_view() -> &'static str {
    let asked = std::env::args().nth(2).unwrap_or_default();
    [
        "cleanup",
        "performance",
        "protect",
        "apps",
        "clutter",
        "whatsapp",
        "dev",
        "space",
    ]
    .into_iter()
    .find(|v| *v == asked)
    .unwrap_or("smart")
}

/// The menu bar panel talks to an open window in lines like `open space`.
fn listen() {
    std::thread::spawn(|| {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            match line.split_once(' ') {
                Some(("open", view)) => send("open", &json!(view)),
                Some(("dark", on)) => send("dark", &json!(on == "true")),
                _ => {}
            }
        }
        // The menu bar icon is gone. A window without it would keep the app
        // from starting properly again.
        dispatch2::DispatchQueue::main().exec_async(|| {
            let mtm = MainThreadMarker::new().unwrap();
            NSApplication::sharedApplication(mtm).terminate(None);
        });
    });
}

thread_local! {
    static WEB: RefCell<Option<Retained<WKWebView>>> = const { RefCell::new(None) };
}
static STOP: AtomicBool = AtomicBool::new(false);
static SCANNING: AtomicBool = AtomicBool::new(false);
/// What the last scan of each kind found, with its number. The page refers to
/// items by position.
static FOUND: Mutex<[(u64, Vec<Item>); 2]> = Mutex::new([(0, Vec::new()), (0, Vec::new())]);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoBridge"]
    struct Bridge;

    unsafe impl NSObjectProtocol for Bridge {}

    unsafe impl WKScriptMessageHandler for Bridge {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn message(&self, _c: &WKUserContentController, m: &WKScriptMessage) {
            let body = unsafe { m.body() };
            let Ok(text) = body.downcast::<NSString>() else {
                return;
            };
            let Ok(v) = serde_json::from_str::<Value>(&text.to_string()) else {
                return;
            };
            // The page covers the title bar, so it says when it was grabbed.
            if v["cmd"] == "sound" {
                return crate::sound::play(v["name"].as_str().unwrap_or_default());
            }
            if v["cmd"] == "grab" {
                grab(self.mtm(), v["twice"] == true);
                return;
            }
            if v["cmd"] == "pop" {
                let shown = WEB.with_borrow(|w| w.as_ref().and_then(|w| w.window()));
                match (v["word"].as_str(), shown) {
                    (Some(word), Some(window)) if window.isVisible() => {
                        let x = v["x"].as_f64().unwrap_or(0.);
                        let pressed = Box::new(|| send("pressed", &Value::Null));
                        pop::show(&window, word, x, pressed);
                    }
                    _ => pop::hide(),
                }
                return;
            }
            std::thread::spawn(move || {
                let result = command(&v);
                send("reply", &json!({"id": v["id"], "result": result}));
            });
        }
    }

    unsafe impl NSApplicationDelegate for Bridge {
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn last_window(&self, _app: &NSApplication) -> bool {
            true
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn ending(&self, _n: &NSNotification) {
            preview::hush();
        }
    }
);

/// Moves the window with the mouse, or zooms it after a double click.
fn grab(mtm: MainThreadMarker, twice: bool) {
    let window = WEB.with_borrow(|w| w.as_ref().and_then(|w| w.window()));
    let Some(window) = window else { return };
    if twice {
        window.performZoom(None);
        return;
    }
    // Too late if the button is already up again.
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        return;
    }
    let mouse = |e: &Retained<NSEvent>| {
        [NSEventType::LeftMouseDown, NSEventType::LeftMouseDragged].contains(&e.r#type())
    };
    let event = NSApplication::sharedApplication(mtm)
        .currentEvent()
        .filter(mouse)
        .or_else(|| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDown,
                window.mouseLocationOutsideOfEventStream(),
                NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(),
                None,
                0,
                1,
                1.,
            )
        });
    if let Some(event) = event {
        window.performWindowDragWithEvent(&event);
    }
}

/// Calls `mojo.<function>(value)` in the page, from any thread.
fn send(function: &'static str, value: &Value) {
    // JSON is valid JavaScript, so names of files cannot become code.
    let js = format!("mojo.{function}({value})");
    dispatch2::DispatchQueue::main().exec_async(move || {
        WEB.with_borrow(|w| {
            if let Some(w) = w {
                unsafe { w.evaluateJavaScript_completionHandler(&NSString::from_str(&js), None) };
            }
        });
    });
}

/// While something is scanning, shows what is being read, ten times a second.
fn watch(on: bool) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(on, Relaxed) || !on {
        return;
    }
    std::thread::spawn(|| {
        while ON.load(Relaxed) {
            let (count, last) = now::take();
            send("at", &json!({"count": count, "path": last}));
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

fn paths(v: &Value) -> Vec<PathBuf> {
    let list = v["paths"].as_array().into_iter().flatten();
    list.filter_map(|p| Some(p.as_str()?.into())).collect()
}

/// The settings for full access were opened from here.
static ASKED: AtomicBool = AtomicBool::new(false);

fn command(v: &Value) -> Value {
    #[cfg(debug_assertions)]
    if crate::demo::on() {
        if v["cmd"] == "watch" {
            watch(v["on"] == true);
            return Value::Null;
        }
        let scan = v["cmd"] == "scan";
        SCANNING.fetch_or(scan, Relaxed);
        let answer = crate::demo::answer(v);
        SCANNING.fetch_and(!scan, Relaxed);
        return answer;
    }
    let path = || PathBuf::from(v["path"].as_str().unwrap_or_default());
    match v["cmd"].as_str().unwrap_or_default() {
        "health" => {
            let apps = procs::heavy(Duration::from_millis(500));
            let mut health = procs::health().json();
            let open = junk::full_disk_access();
            health["fullDiskAccess"] = json!(open);
            // "asked": the settings are open. "again": the person said yes, and
            // macOS wants the app opened again before it counts.
            if !open && ASKED.load(Relaxed) {
                health["access"] = json!(if mac::access_after_restart() {
                    "again"
                } else {
                    "asked"
                });
            }
            json!({"health": health, "apps": apps})
        }
        "scan" => scan(if v["developer"] == true {
            junk::Kind::Developer
        } else {
            junk::Kind::Daily
        }),
        "stop" => {
            STOP.store(true, Relaxed);
            Value::Null
        }
        "clean" => clean(v),
        "quit" => json!(mac::quit(&path())),
        "apps" => v["ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| Some((id.as_str()?.to_string(), mac::app(id.as_str()?)?)))
            .map(|(id, (name, png))| (id, json!([name, png])))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        "history" => {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg("-t")
                .arg(clean::history())
                .status();
            Value::Null
        }
        "reveal" => {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(path())
                .status();
            Value::Null
        }
        "access" => {
            if !junk::full_disk_access() && !ASKED.swap(true, Relaxed) {
                mac::forget_old_access();
            }
            let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(page)
                .status();
            Value::Null
        }
        "myself" => {
            if let Some(app) = mac::bundle() {
                let _ = std::process::Command::new("/usr/bin/open")
                    .arg("-R")
                    .arg(app)
                    .status();
            }
            Value::Null
        }
        "again" => {
            mac::open_again();
            Value::Null
        }
        "space" => {
            let path = if v["path"].is_string() {
                path()
            } else {
                home()
            };
            map::open(&path, v["start"] == true, v["again"] == true)
        }
        "repair" => dev::repair(&path(), v["from"].as_str().unwrap_or_default()),
        "terminal" => {
            dev::terminal(&path());
            Value::Null
        }
        "problems" => dev::problems(&v["hits"]),
        "inside" => inside::look(&path(), v["within"].as_str().unwrap_or_default()),
        "check" => picked::check(&paths(v))
            .iter()
            .map(|c| json!({"path": c.path, "bytes": c.bytes, "refuse": c.refuse, "note": c.note}))
            .collect(),
        "trash" => {
            let list = paths(v);
            let r = picked::trash(&list, |n, name| {
                send(
                    "cleaning",
                    &json!({"name": name, "at": n, "of": list.len(), "freed": 0}),
                );
            });
            json!({"bytes": r.bytes, "gone": r.gone, "errors": r.errors})
        }
        "putback" => {
            let (back, errors) = picked::put_back();
            json!({"back": back, "errors": errors})
        }
        "installed" => apps::scan(),
        "protect" => protect::scan(),
        "pane" => {
            if let Some(url) = protect::pane(v["which"].as_str().unwrap_or_default()) {
                let _ = std::process::Command::new("/usr/bin/open")
                    .arg(url)
                    .status();
            }
            Value::Null
        }
        "clutter" => clutter::scan(v["quick"] == true),
        "whatsapp" => whatsapp::scan(),
        // Only files that the WhatsApp page has listed.
        "preview" | "look" | "play" if !whatsapp::seen(&path()) => Value::Null,
        "preview" => json!(preview::of(&path(), v["side"].as_f64().unwrap_or(150.))),
        "look" => {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(path())
                .status();
            Value::Null
        }
        "play" => json!(preview::play(&path())),
        "hush" => {
            preview::hush();
            Value::Null
        }
        "dev" => dev::scan(),
        "watch" => {
            watch(v["on"] == true);
            Value::Null
        }
        "enough" => {
            clutter::STOP.store(true, Relaxed);
            Value::Null
        }
        "servers" => dev::servers(),
        "stopserver" => {
            let pid = v["pid"].as_i64().unwrap_or(0) as i32;
            json!(dev::stop(pid, &path()))
        }
        "online" => {
            // The page only sends this from the button that explains it.
            settings::set_online(true);
            dev::online()
        }
        "sounds" => {
            settings::set_sounds(v["on"] == true);
            Value::Null
        }
        "dark" => {
            settings::set_dark(v["on"] == true);
            Value::Null
        }
        "leave" => {
            map::close();
            Value::Null
        }
        _ => Value::Null,
    }
}

fn scan(kind: junk::Kind) -> Value {
    if SCANNING.swap(true, Relaxed) {
        return Value::Null;
    }
    STOP.store(false, Relaxed);
    let seen = AtomicU64::new(0);
    let start = std::time::Instant::now();
    let locked = std::fs::read_dir(home().join(".Trash")).is_err();
    let live = |rows: &[junk::Row]| send("progress", &json!({"rows": rows, "trashLocked": locked}));
    let groups = junk::scan(kind, &STOP, &seen, &[], Some(&live));
    let mut out = junk::to_json(&groups);
    let mut found = FOUND.lock().unwrap();
    let number = found.iter().map(|f| f.0).max().unwrap_or(0) + 1;
    let items = groups.into_iter().flat_map(|g| g.items).collect();
    found[kind as usize] = (number, items);
    out["scan"] = json!(number);
    out["seconds"] = json!(start.elapsed().as_secs_f64());
    out["stopped"] = json!(STOP.load(Relaxed));
    SCANNING.store(false, Relaxed);
    out
}

fn clean(v: &Value) -> Value {
    let items: Vec<(u64, Item)> = {
        let found = FOUND.lock().unwrap();
        let Some(found) = found.iter().find(|f| f.0 > 0 && v["scan"] == f.0) else {
            return json!({"freed": 0, "errors": ["The list is out of date. Scan again."], "done": []});
        };
        v["ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| Some((i.as_u64()?, found.1.get(i.as_u64()? as usize)?.clone())))
            .collect()
    };
    let (mut freed, mut trashed, mut errors, mut done) = (0, 0, Vec::new(), Vec::new());
    for (n, (id, item)) in items.iter().enumerate() {
        send(
            "cleaning",
            &json!({"id": id, "name": item.name, "at": n, "of": items.len(), "freed": freed}),
        );
        let (bytes, mut problems) = clean::remove(item);
        // Things in the Trash still take up space.
        if item.action == junk::Action::Trash {
            trashed += bytes;
        } else {
            freed += bytes;
        }
        if problems.is_empty() {
            done.push(id);
        }
        errors.append(&mut problems);
    }
    let failed = errors.len();
    errors.truncate(50);
    json!({"freed": freed, "trashed": trashed, "errors": errors, "failed": failed, "done": done})
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("starts on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let bridge: Retained<Bridge> = unsafe { msg_send![Bridge::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*bridge)));
    menus(&app, mtm);

    let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1240., 800.));
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable
                | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("MojoClean"));
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setMinSize(NSSize::new(1080., 700.));
    let (r, g, b) = if settings::dark() {
        (0.137, 0.082, 0.039)
    } else {
        (1., 0.957, 0.902)
    };
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        r, g, b, 1.,
    )));

    let config = unsafe { WKWebViewConfiguration::new(mtm) };
    unsafe {
        config.userContentController().addScriptMessageHandler_name(
            ProtocolObject::from_ref(&*bridge),
            &NSString::from_str("mojo"),
        );
        config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
    }
    let web =
        unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config) };
    unsafe { web.loadHTMLString_baseURL(&page(), None) };
    window.setContentView(Some(&web));
    // An empty native strip where the title bar is, so it always moves the window.
    let strip = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0., 0.), NSSize::new(frame.size.width, 14.)),
    );
    strip.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    web.addSubview(&strip);
    WEB.with_borrow_mut(|w| *w = Some(web));
    window.center();
    // A test run must never show on the screen.
    #[cfg(debug_assertions)]
    if std::env::var_os("MOJO_SHOTS").is_some() {
        window.setAlphaValue(0.);
        window.setIgnoresMouseEvents(true);
    }

    #[cfg(debug_assertions)]
    if test_shots(&window) {
        app.run();
        return;
    }
    listen();
    window.makeKeyAndOrderFront(None);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    app.run();
}

/// Cmd+Q, Cmd+W, Cmd+C and friends come from the menu bar.
fn menus(app: &NSApplication, mtm: MainThreadMarker) {
    use objc2::sel;
    let bar = NSMenu::new(mtm);
    for (title, items) in [
        (
            "MojoClean",
            vec![
                ("Hide MojoClean", sel!(hide:), "h"),
                ("Quit MojoClean", sel!(terminate:), "q"),
            ],
        ),
        (
            "Edit",
            vec![
                ("Copy", sel!(copy:), "c"),
                ("Paste", sel!(paste:), "v"),
                ("Select All", sel!(selectAll:), "a"),
            ],
        ),
        (
            "Window",
            vec![
                ("Minimize", sel!(performMiniaturize:), "m"),
                ("Close", sel!(performClose:), "w"),
            ],
        ),
    ] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for (name, action, key) in items {
            unsafe {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(name),
                    Some(action),
                    &NSString::from_str(key),
                )
            };
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    app.setMainMenu(Some(&bar));
}

/// Development only: `MOJO_SHOTS="name=javascript;;..."` runs each step in a
/// window that never takes focus, waits until the page is idle and saves a
/// picture into `MOJO_SHOT_DIR`.
#[cfg(debug_assertions)]
fn test_shots(window: &NSWindow) -> bool {
    let (Ok(steps), Ok(dir)) = (std::env::var("MOJO_SHOTS"), std::env::var("MOJO_SHOT_DIR")) else {
        return false;
    };
    // Off the screen and deaf to the mouse, so it is never in the user's way.
    window.setIgnoresMouseEvents(true);
    window.setFrameOrigin(NSPoint::new(-20000., -20000.));
    window.orderBack(None);
    // Otherwise a covered window stops drawing and the pictures are stale.
    WEB.with_borrow(|w| unsafe {
        let _: () = msg_send![w.as_ref().unwrap(), _setWindowOcclusionDetectionEnabled: false];
    });
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        for step in steps.split(";;") {
            let (name, js) = step.split_once('=').unwrap_or((step, ""));
            let js = js.to_string();
            dispatch2::DispatchQueue::main().exec_async(move || {
                WEB.with_borrow(|w| unsafe {
                    w.as_ref()
                        .unwrap()
                        .evaluateJavaScript_completionHandler(&NSString::from_str(&js), None)
                });
            });
            std::thread::sleep(Duration::from_millis(1500));
            while SCANNING.load(Relaxed) && !name.starts_with("during") {
                std::thread::sleep(Duration::from_millis(200));
            }
            std::thread::sleep(Duration::from_millis(1800));
            let file = format!("{dir}/{name}.png");
            dispatch2::DispatchQueue::main().exec_async(move || {
                let save = block2::RcBlock::new(move |image: *mut NSImage, _e: *mut NSError| {
                    let Some(image) = (unsafe { image.as_ref() }) else {
                        return;
                    };
                    let Some(tiff) = image.TIFFRepresentation() else {
                        return;
                    };
                    let Some(rep) = NSBitmapImageRep::imageRepWithData(&tiff) else {
                        return;
                    };
                    let png = unsafe {
                        rep.representationUsingType_properties(
                            NSBitmapImageFileType::PNG,
                            &NSDictionary::new(),
                        )
                    };
                    let _ = std::fs::write(&file, png.unwrap().to_vec());
                });
                // Twice the window's width, so the pictures are sharp everywhere.
                let sharp = unsafe {
                    objc2_web_kit::WKSnapshotConfiguration::new(MainThreadMarker::new().unwrap())
                };
                unsafe { sharp.setSnapshotWidth(Some(&NSNumber::new_f64(2480.))) };
                WEB.with_borrow(|w| unsafe {
                    w.as_ref()
                        .unwrap()
                        .takeSnapshotWithConfiguration_completionHandler(Some(&sharp), &save)
                });
            });
            std::thread::sleep(Duration::from_millis(700));
        }
        std::process::exit(0);
    });
    true
}
