//! The button that peeks over the bottom edge of the window: Mojo's head, with
//! the word to press lit up on the face. It is a small window of its own, since
//! nothing can be drawn outside a window.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, RefCell};

const SIDE: f64 = 216.;
/// The middle of the head, from the bottom of the picture.
const MIDDLE: f64 = SIDE * 0.455;
/// Empty space below the head in the picture.
const BELOW: f64 = SIDE * 0.2;

thread_local! {
    static SHOWN: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
}

struct Face {
    word: RefCell<String>,
    over: Cell<bool>,
    pressed: Box<dyn Fn()>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MojoPop"]
    #[ivars = Face]
    struct Pop;

    impl Pop {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _r: NSRect) {
            paint(&self.ivars().word.borrow(), self.ivars().over.get());
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _e: &NSEvent) {
            self.hover(true);
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _e: &NSEvent) {
            self.hover(false);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, _e: &NSEvent) {
            self.lift(-5.);
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, _e: &NSEvent) {
            self.lift(5.);
            (self.ivars().pressed)();
        }
    }
);

impl Pop {
    fn hover(&self, on: bool) {
        if self.ivars().over.replace(on) != on {
            self.lift(if on { 7. } else { -7. });
            self.setNeedsDisplay(true);
        }
    }
    fn lift(&self, by: f64) {
        if let Some(w) = self.window() {
            let mut f = w.frame();
            f.origin.y += by;
            w.setFrame_display_animate(f, true, true);
        }
    }
}

fn paint(word: &str, over: bool) {
    static ART: &[u8] = include_bytes!("../ui/art/mojo-button.png");
    thread_local!(static HEAD: Option<Retained<NSImage>> =
        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(ART)));
    let all = NSRect::new(NSPoint::ZERO, NSSize::new(SIDE, SIDE));
    HEAD.with(|h| {
        if let Some(h) = h {
            h.drawInRect(all);
        }
    });
    let style = NSMutableParagraphStyle::new();
    style.setAlignment(NSTextAlignment::Center);
    let size = if word.len() > 5 { 17. } else { 21. };
    let font = NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightBold });
    let round = font
        .fontDescriptor()
        .fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignRounded })
        .and_then(|d| NSFont::fontWithDescriptor_size(&d, size));
    let font = round.unwrap_or(font);
    let (r, g, b) = if over {
        (1., 0.86, 0.5)
    } else {
        (1., 0.71, 0.24)
    };
    let ink = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.);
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
    let y = SIDE * 0.462 - size * 0.62;
    let at = NSRect::new(NSPoint::new(0., y), NSSize::new(SIDE, size * 1.25));
    unsafe { NSString::from_str(word).drawInRect_withAttributes(at, Some(&look)) };
}

fn view(mtm: MainThreadMarker, word: &str, pressed: Box<dyn Fn()>) -> Retained<Pop> {
    let face = Face {
        word: RefCell::new(word.into()),
        over: Cell::new(false),
        pressed,
    };
    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(SIDE, SIDE));
    let v: Retained<Pop> =
        unsafe { msg_send![super(Pop::alloc(mtm).set_ivars(face)), initWithFrame: frame] };
    let head = NSRect::new(
        NSPoint::new(SIDE * 0.18, BELOW),
        NSSize::new(SIDE * 0.64, SIDE * 0.5),
    );
    let track = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            head,
            NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways,
            Some(&v),
            None,
        )
    };
    v.addTrackingArea(&track);
    v.setAccessibilityElement(true);
    v.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
    v.setAccessibilityLabel(Some(&NSString::from_str(word)));
    v
}

pub fn hide() {
    if let Some(w) = SHOWN.take() {
        if let Some(p) = w.parentWindow() {
            p.removeChildWindow(&w);
        }
        w.orderOut(None);
        w.close();
    }
}

/// Shows the button half outside `parent`, its middle `x` points from the left.
pub fn show(parent: &NSWindow, word: &str, x: f64, pressed: Box<dyn Fn()>) {
    // A hidden test copy must not put a working button on the user's screen.
    #[cfg(debug_assertions)]
    if std::env::var_os("MOJO_SHOTS").is_some() {
        return;
    }
    hide();
    let mtm = MainThreadMarker::from(parent);
    let p = parent.frame();
    // Low windows and full screen leave no room below, so it moves up.
    let floor = parent
        .screen()
        .map_or(f64::MIN, |s| s.visibleFrame().min().y + 6. - BELOW);
    let y = (p.min().y - MIDDLE).max(floor);
    let start = NSRect::new(
        NSPoint::new(p.min().x + x - SIDE / 2., y - 34.),
        NSSize::new(SIDE, SIDE),
    );
    let w = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            start,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { w.setReleasedWhenClosed(false) };
    w.setOpaque(false);
    w.setBackgroundColor(Some(&NSColor::clearColor()));
    w.setHasShadow(false);
    w.setContentView(Some(&view(mtm, word, pressed)));
    unsafe { parent.addChildWindow_ordered(&w, NSWindowOrderingMode::Above) };
    let mut end = start;
    end.origin.y = y;
    w.setFrame_display_animate(end, true, true);
    SHOWN.set(Some(w));
}

/// Development only: saves the button as a picture.
#[cfg(debug_assertions)]
pub fn picture(to: &str, word: &str) {
    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let v = view(mtm, word, Box::new(|| {}));
    let side = SIDE as isize * 2;
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side,
            8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    }
    .unwrap();
    rep.setSize(v.bounds().size);
    v.cacheDisplayInRect_toBitmapImageRep(v.bounds(), &rep);
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    let _ = std::fs::write(to, png.unwrap().to_vec());
}
