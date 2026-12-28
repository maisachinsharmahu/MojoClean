//! Small pictures of files, made by macOS the way Finder makes them, and a
//! player for voice messages.

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::AllocAnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_foundation::*;
use objc2_quick_look_thumbnailing::*;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::Duration;

/// A picture for the page: "png;base64,…". None when macOS cannot draw it.
pub fn of(path: &Path, side: f64) -> Option<String> {
    let side = side.clamp(32., 1000.);
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let ask = unsafe {
            QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
                QLThumbnailGenerationRequest::alloc(),
                &url,
                NSSize::new(side, side),
                2.,
                QLThumbnailGenerationRequestRepresentationTypes::Thumbnail,
            )
        };
        let (tell, told) = std::sync::mpsc::channel();
        let done = RcBlock::new(
            move |got: *mut QLThumbnailRepresentation, _e: *mut NSError| {
                let text = unsafe { got.as_ref() }.and_then(|t| {
                    let image = unsafe { t.CGImage() };
                    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
                    let png = unsafe {
                        rep.representationUsingType_properties(
                            NSBitmapImageFileType::PNG,
                            &NSDictionary::new(),
                        )
                    }?;
                    let text = png.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0));
                    Some(format!("png;base64,{text}"))
                });
                let _ = tell.send(text);
            },
        );
        unsafe {
            QLThumbnailGenerator::sharedGenerator()
                .generateBestRepresentationForRequest_completionHandler(&ask, &done)
        };
        told.recv_timeout(Duration::from_secs(15)).ok().flatten()
    })
}

static PLAYER: Mutex<Option<Child>> = Mutex::new(None);

/// Plays a voice message and comes back when it has ended or was stopped.
pub fn play(path: &Path) -> bool {
    hush();
    let Ok(child) = Command::new("/usr/bin/afplay").arg(path).spawn() else {
        return false;
    };
    let id = child.id();
    *PLAYER.lock().unwrap() = Some(child);
    loop {
        std::thread::sleep(Duration::from_millis(120));
        let mut player = PLAYER.lock().unwrap();
        match player.as_mut() {
            Some(c) if c.id() == id => {
                if let Ok(Some(how)) = c.try_wait() {
                    *player = None;
                    return how.success();
                }
            }
            _ => return true,
        }
    }
}

pub fn hush() {
    if let Some(mut c) = PLAYER.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn draws_a_picture() {
        let icon = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/Resources/icon.png"));
        assert!(super::of(icon, 64.).unwrap().starts_with("png;base64,"));
        assert!(super::of(std::path::Path::new("/nowhere.jpg"), 64.).is_none());
    }
}
