//! The few things that need Apple's frameworks.

use objc2::rc::autoreleasepool;
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{
    NSDataBase64EncodingOptions, NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString,
    NSURL,
};
use std::path::{Path, PathBuf};

/// Where an app is, from its bundle id, its path, or the name of its data folder.
fn find_app(id: &str) -> Option<PathBuf> {
    if id.starts_with('/') {
        return id.ends_with(".app").then(|| id.into());
    }
    if id.contains('.') {
        // "com.app.helper" belongs to "com.app".
        let mut id = id;
        while id.matches('.').count() >= 1 {
            let url = NSWorkspace::sharedWorkspace()
                .URLForApplicationWithBundleIdentifier(&NSString::from_str(id));
            if let Some(p) = url.and_then(|u| u.path()) {
                return Some(p.to_string().into());
            }
            id = id.rsplit_once('.').filter(|(a, _)| a.contains('.'))?.0;
        }
        return None;
    }
    let name = match id {
        "BraveSoftware" => "Brave Browser",
        "Google" => "Google Chrome",
        "Code" => "Visual Studio Code",
        "Docker Desktop" => "Docker",
        "LogiOptionsPlus" => "logioptionsplus",
        "UnityHub" => "Unity Hub",
        "GensparkSoftware" => "Genspark Browser",
        other => other,
    };
    [
        PathBuf::from("/Applications"),
        crate::home().join("Applications"),
    ]
    .iter()
    .map(|dir| dir.join(format!("{name}.app")))
    .find(|p| p.is_dir())
}

/// The app's name and its icon as a base64 PNG.
pub fn app(id: &str) -> Option<(String, String)> {
    autoreleasepool(|_| {
        let path = find_app(id)?;
        // Helpers without a picture of their own would show a blank page.
        let has_icon = std::fs::read_dir(path.join("Contents/Resources")).is_ok_and(|files| {
            files.flatten().any(|f| {
                let name = f.file_name().to_string_lossy().to_lowercase();
                name.ends_with(".icns") || name == "assets.car"
            })
        });
        if !has_icon {
            return None;
        }
        let icon = NSWorkspace::sharedWorkspace()
            .iconForFile(&NSString::from_str(&path.to_string_lossy()));
        let side = 72;
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                side,
                side,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let all = NSRect::new(NSPoint::ZERO, NSSize::new(side as f64, side as f64));
        icon.drawInRect_fromRect_operation_fraction(
            all,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.,
        );
        NSGraphicsContext::restoreGraphicsState_class();
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        let text = png.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0));
        Some((name, text.to_string()))
    })
}

/// Returns where it is now.
pub fn trash(path: &Path) -> Result<PathBuf, String> {
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let mut now = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut now))
            .map_err(|e| e.localizedDescription().to_string())?;
        let now = now.and_then(|u| u.path());
        Ok(now.map_or_else(PathBuf::new, |p| p.to_string().into()))
    })
}

/// Lower-case bundle ids of open apps.
pub fn running_ids() -> Vec<String> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter_map(|a| a.bundleIdentifier())
            .map(|id| id.to_string().to_lowercase())
            .collect()
    })
}

/// Asks an app to quit, the same as Cmd+Q: it can still offer to save.
pub fn quit(app: &Path) -> bool {
    autoreleasepool(|_| {
        let mut asked = false;
        for a in NSWorkspace::sharedWorkspace().runningApplications().iter() {
            let same = a
                .bundleURL()
                .and_then(|u| u.path())
                .is_some_and(|p| Path::new(&p.to_string()) == app);
            if same
                && a.processIdentifier()
                    != NSRunningApplication::currentApplication().processIdentifier()
            {
                asked |= a.terminate();
            }
        }
        asked
    })
}
