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

/// The folder of the app, when the program runs from one.
pub fn bundle() -> Option<std::path::PathBuf> {
    let me = std::env::current_exe().ok()?;
    let app = me.parent()?.parent()?.parent()?;
    app.extension()
        .is_some_and(|e| e == "app")
        .then(|| app.to_path_buf())
}

/// macOS remembers its "yes" for one exact build. After an update the old
/// switch still looks on but does nothing, so our own old entry is taken out
/// and the switch in the settings is a real one again. Only for this app.
pub fn forget_old_access() {
    if bundle().is_some() {
        let _ = std::process::Command::new("/usr/bin/tccutil")
            .args(["reset", "SystemPolicyAllFiles", "com.mojoclean.app"])
            .output();
        // Asking once puts the app into the list, switched off.
        access_after_restart();
    }
}

/// Whether a program started now would have full access.
pub fn access_after_restart() -> bool {
    std::env::current_exe()
        .and_then(|me| std::process::Command::new(me).arg("access").output())
        .is_ok_and(|o| o.stdout.starts_with(b"true"))
}

fn program_of(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut b = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) };
    (n > 0).then(|| std::ffi::OsStr::from_bytes(&b[..n as usize]).into())
}

/// Closes this copy and the one in the menu bar, then opens the app fresh.
pub fn open_again() {
    let (Some(app), Ok(me)) = (bundle(), std::env::current_exe()) else {
        return;
    };
    let parent = unsafe { libc::getppid() };
    let ours = parent > 1 && program_of(parent) == me.canonicalize().ok();
    let wait = "for i in $(seq 50); do kill -0 $1 2>/dev/null || kill -0 $2 2>/dev/null || break; sleep 0.1; done; /usr/bin/open \"$3\"";
    let mine = std::process::id().to_string();
    let other = if ours {
        parent.to_string()
    } else {
        mine.clone()
    };
    let started = std::process::Command::new("/bin/sh")
        .args(["-c", wait, "sh", &mine, &other])
        .arg(app)
        .spawn();
    if started.is_ok() {
        if ours {
            unsafe { libc::kill(parent, libc::SIGTERM) };
        }
        std::process::exit(0);
    }
}
