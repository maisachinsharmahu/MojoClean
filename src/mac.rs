//! The few things that need Apple's frameworks.

use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSFileManager, NSString, NSURL};
use std::path::Path;

pub fn trash(path: &Path) -> Result<(), String> {
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| e.localizedDescription().to_string())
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
