//! The menu bar icon and its small panel. This part stays on all day, so it is
//! drawn by AppKit alone, holds no web page, and sleeps until it is clicked.
//! The big window is a second process that gives everything back when closed.

use crate::procs;
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::time::Duration;

const WIDTH: f64 = 330.;
const SIDE: f64 = 18.;

thread_local! {
    static ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    static POPOVER: RefCell<Option<Retained<NSPopover>>> = const { RefCell::new(None) };
    static DATA: RefCell<Option<(Value, Vec<Value>)>> = const { RefCell::new(None) };
    /// What can be clicked, filled while drawing.
    static SPOTS: RefCell<Vec<(NSRect, Click)>> = const { RefCell::new(Vec::new()) };
    /// Counts openings, so an old refresh stops when the panel was closed.
    static OPENING: Cell<u64> = const { Cell::new(0) };
}

/// The process that shows the big window, or 0.
static WINDOW: AtomicI32 = AtomicI32::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Click {
    Open,
    Login,
    Quit,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoPanel"]
    struct Panel;

    impl Panel {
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
            DATA.with_borrow(|d| paint(self.bounds(), d.as_ref()));
        }
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, e: &NSEvent) {
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let hit = SPOTS.with_borrow(|s| {
                s.iter()
                    .find(|(r, _)| {
                        p.x >= r.min().x && p.x <= r.max().x && p.y >= r.min().y && p.y <= r.max().y
                    })
                    .map(|s| s.1)
            });
            match hit {
                Some(Click::Open) => {
                    close();
                    show_window(self.mtm());
                }
                Some(Click::Login) => {
                    set_login(!at_login());
                    self.setNeedsDisplay(true);
                }
                Some(Click::Quit) => NSApplication::sharedApplication(self.mtm()).terminate(None),
                None => {}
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
                show_window(self.mtm());
            }
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _v: bool) -> bool {
            show_window(self.mtm());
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
            let open = POPOVER.with_borrow(|p| p.as_ref().is_some_and(|p| p.isShown()));
            if open {
                close();
            } else {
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

/// Starts the window's process, or brings it to the front.
fn show_window(mtm: MainThreadMarker) {
    let pid = WINDOW.load(Relaxed);
    if pid > 0 {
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
    if let Ok(mut child) = Command::new(me).arg("window").spawn() {
        WINDOW.store(child.id() as i32, Relaxed);
        std::thread::spawn(move || {
            let _ = child.wait();
            WINDOW.store(0, Relaxed);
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

fn close() {
    OPENING.set(OPENING.get() + 1);
    if let Some(p) = POPOVER.take() {
        p.close();
    }
    DATA.take();
}

fn panel(mtm: MainThreadMarker) -> Retained<Panel> {
    let frame = rect(0., 0., WIDTH, height());
    unsafe { msg_send![Panel::alloc(mtm), initWithFrame: frame] }
}

fn height() -> f64 {
    let drives = procs::drives().len().clamp(1, 3) as f64;
    // Title, disks, memory and processor, three apps, buttons.
    52. + (drives + 2.) * 47. + 26. + 3. * 30. + 104.
}

fn open_panel(mtm: MainThreadMarker) {
    close();
    let view = panel(mtm);
    let holder = NSViewController::new(mtm);
    holder.setView(&view);
    let pop = NSPopover::new(mtm);
    pop.setContentViewController(Some(&holder));
    pop.setContentSize(view.frame().size);
    pop.setBehavior(NSPopoverBehavior::Transient);
    pop.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }).as_deref());
    let button = ITEM.with_borrow(|i| i.as_ref().and_then(|i| i.button(mtm)));
    if let Some(b) = button {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        pop.showRelativeToRect_ofView_preferredEdge(b.bounds(), &b, NSRectEdge::MinY);
    }
    POPOVER.set(Some(pop));
    refresh(OPENING.get());
}

fn read() -> (Value, Vec<Value>) {
    let apps = procs::heavy(Duration::from_millis(400));
    (procs::health().json(), apps.into_iter().take(3).collect())
}

/// Reads again every few seconds, only while the panel is open.
fn refresh(opening: u64) {
    std::thread::spawn(move || {
        let data = read();
        DispatchQueue::main().exec_async(move || {
            let shown = POPOVER.with_borrow(|p| p.as_ref().is_some_and(|p| p.isShown()));
            if OPENING.get() != opening || !shown {
                return;
            }
            DATA.set(Some(data));
            POPOVER.with_borrow(|p| {
                let view = p.as_ref().and_then(|p| p.contentViewController());
                if let Some(v) = view {
                    v.view().setNeedsDisplay(true);
                }
            });
            let when = DispatchTime::try_from(Duration::from_millis(2500));
            if let Ok(when) = when {
                let _ = DispatchQueue::main().after(when, move || {
                    if OPENING.get() == opening {
                        refresh(opening);
                    }
                });
            }
        });
    });
}

fn colour(hex: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from((hex >> shift) & 255) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.)
}

const TEXT: u32 = 0x24170f;
const DIM: u32 = 0x7a6a5e;
const MANGO: (u32, u32) = (0xff7a14, 0xc95a08);
const RED: (u32, u32) = (0xee4530, 0xb52f1f);
const GREEN: (u32, u32) = (0x1fb271, 0x158354);
const EMPTY: (u32, u32) = (0xf0e4d6, 0xddcbb8);

enum Side {
    Left,
    Right,
    Middle,
}

fn write(text: &str, size: f64, bold: bool, ink: u32, r: NSRect, side: Side) {
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    style.setAlignment(match side {
        Side::Left => NSTextAlignment::Left,
        Side::Right => NSTextAlignment::Right,
        Side::Middle => NSTextAlignment::Center,
    });
    let weight = unsafe {
        if bold {
            NSFontWeightSemibold
        } else {
            NSFontWeightRegular
        }
    };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, weight);
    let ink = colour(ink);
    let values: [&AnyObject; 3] = [&font, &ink, &style];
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

fn bytes(b: u64) -> String {
    let gb = b as f64 / 1e9;
    match gb {
        g if g >= 999.5 => format!("{} TB", (g / 100.).round() / 10.),
        g if g >= 100. => format!("{g:.0} GB"),
        g if g >= 1. => format!("{g:.1} GB"),
        g => format!("{:.0} MB", g * 1000.),
    }
}

/// A title, a value, and a row of solid blocks.
fn meter(y: f64, name: &str, value: &str, part: f64, ink: (u32, u32)) {
    let w = WIDTH - 2. * SIDE;
    write(
        name,
        13.,
        true,
        TEXT,
        rect(SIDE, y, w * 0.55, 18.),
        Side::Left,
    );
    write(
        value,
        12.5,
        false,
        DIM,
        rect(SIDE + w * 0.4, y, w * 0.6, 18.),
        Side::Right,
    );
    const N: usize = 24;
    let on = if part > 0. {
        ((part * N as f64).round() as usize).clamp(1, N)
    } else {
        0
    };
    let step = (w + 2.5) / N as f64;
    for i in 0..N {
        let (top, edge) = if i < on { ink } else { EMPTY };
        let r = rect(SIDE + i as f64 * step, y + 21., step - 2.5, 15.);
        colour(edge).setFill();
        round(r, 3.5).fill();
        colour(top).setFill();
        round(rect(r.origin.x, r.origin.y, r.size.width, 12.), 3.5).fill();
    }
}

fn paint(all: NSRect, data: Option<&(Value, Vec<Value>)>) {
    colour(0xfff8ef).setFill();
    NSBezierPath::fillRect(all);
    let w = WIDTH - 2. * SIDE;
    write(
        "MojoClean",
        16.,
        true,
        TEXT,
        rect(SIDE, 15., w, 22.),
        Side::Left,
    );
    let mut y = 52.;
    let mut spots = Vec::new();
    if let Some((h, apps)) = data {
        let num = |v: &Value| v.as_u64().unwrap_or(0);
        let level = |part: f64, warn: f64, bad: f64| match part {
            p if p >= bad => RED,
            p if p >= warn => MANGO,
            _ => GREEN,
        };
        let drives = h["drives"].as_array().map_or(&[][..], |d| &d[..]);
        let mut low = false;
        for d in drives.iter().take(3) {
            let (total, free) = (num(&d["total"]).max(1), num(&d["free"]));
            let used = 1. - free as f64 / total as f64;
            low |= used > 0.95;
            let left = format!("{} free of {}", bytes(free), bytes(total));
            let name = d["name"].as_str().unwrap_or("Disk");
            meter(y, name, &left, used, level(used, 0.8, 0.95));
            y += 47.;
        }
        let memory = 1. - num(&h["memoryFree"]) as f64 / 100.;
        let swap = num(&h["swapUsed"]);
        let text = if swap > 1_000_000_000 {
            format!("{:.0}% used, {} on disk", memory * 100., bytes(swap))
        } else {
            format!("{:.0}% used", memory * 100.)
        };
        meter(y, "Memory", &text, memory, level(memory, 0.7, 0.88));
        y += 47.;
        let cpu = h["cpu"].as_f64().unwrap_or(0.) / 100.;
        meter(
            y,
            "Processor",
            &format!("{:.0}% busy", cpu * 100.),
            cpu,
            level(cpu, 0.5, 0.8),
        );
        y += 47.;
        let (say, ink) = if low {
            ("Disk almost full", RED.1)
        } else if memory > 0.88 {
            ("Memory is full", RED.1)
        } else {
            ("All good", GREEN.1)
        };
        write(say, 13., true, ink, rect(SIDE, 17., w, 18.), Side::Right);
        write(
            "Using the most memory",
            12.,
            false,
            DIM,
            rect(SIDE, y + 2., w, 16.),
            Side::Left,
        );
        y += 26.;
        for a in apps {
            let path = a["path"].as_str().unwrap_or_default();
            let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
            unsafe {
                icon.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    rect(SIDE, y, 22., 22.),
                    NSRect::ZERO,
                    NSCompositingOperation::SourceOver,
                    1.,
                    true,
                    None,
                )
            };
            let name = a["name"].as_str().unwrap_or_default();
            write(
                name,
                13.,
                false,
                TEXT,
                rect(SIDE + 32., y + 3., w - 120., 18.),
                Side::Left,
            );
            let much = bytes(num(&a["memory"]));
            write(
                &much,
                13.,
                true,
                TEXT,
                rect(SIDE + w - 90., y + 3., 90., 18.),
                Side::Right,
            );
            y += 30.;
        }
    } else {
        write(
            "Looking…",
            13.,
            false,
            DIM,
            rect(SIDE, y, w, 18.),
            Side::Left,
        );
    }
    let y = all.size.height - 92.;
    let open = rect(SIDE, y, w, 40.);
    colour(0xc24000).setFill();
    round(open, 20.).fill();
    colour(0xf25a0a).setFill();
    round(rect(SIDE, y, w, 36.5), 18.25).fill();
    write(
        "Open MojoClean",
        14.,
        true,
        0xffffff,
        rect(SIDE, y + 9., w, 20.),
        Side::Middle,
    );
    spots.push((open, Click::Open));

    let y = y + 54.;
    let tick = rect(SIDE, y, 17., 17.);
    let on = at_login();
    colour(if on { 0xf25a0a } else { 0xb9a89b }).setFill();
    round(tick, 5.5).fill();
    if on {
        let p = NSBezierPath::bezierPath();
        p.moveToPoint(NSPoint::new(SIDE + 4.3, y + 9.));
        p.lineToPoint(NSPoint::new(SIDE + 7.4, y + 12.));
        p.lineToPoint(NSPoint::new(SIDE + 12.8, y + 5.4));
        p.setLineWidth(2.2);
        p.setLineCapStyle(NSLineCapStyle::Round);
        colour(0xffffff).setStroke();
        p.stroke();
    } else {
        colour(0xffffff).setFill();
        round(rect(SIDE + 1.5, y + 1.5, 14., 14.), 4.2).fill();
    }
    write(
        "Start with my Mac",
        13.,
        false,
        TEXT,
        rect(SIDE + 25., y, 160., 18.),
        Side::Left,
    );
    spots.push((rect(SIDE - 6., y - 7., 180., 31.), Click::Login));
    write(
        "Quit",
        13.,
        true,
        DIM,
        rect(SIDE + w - 60., y, 60., 18.),
        Side::Right,
    );
    spots.push((rect(SIDE + w - 60., y - 7., 66., 31.), Click::Quit));
    SPOTS.set(spots);
}

/// Development only: saves the panel and the icon as pictures.
#[cfg(debug_assertions)]
pub fn picture(dir: &str) {
    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    DATA.set(Some(read()));
    let save = |rep: &NSBitmapImageRep, name: &str| {
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        };
        let _ = std::fs::write(format!("{dir}/{name}.png"), png.unwrap().to_vec());
    };
    let view = panel(mtm);
    if let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(view.bounds()) {
        view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &rep);
        save(&rep, "panel");
    }
    let data = icon().TIFFRepresentation().unwrap();
    save(&NSBitmapImageRep::imageRepWithData(&data).unwrap(), "icon");
}
