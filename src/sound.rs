//! The sounds of the app, made by `sound/make.py`. Short and quiet, and only
//! when the user did something or a job has ended.

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::NSSound;
use objc2_foundation::NSData;
use std::cell::RefCell;
use std::collections::HashMap;

const SOUNDS: [(&str, &[u8]); 7] = [
    ("tap", include_bytes!("../ui/sound/tap.m4a")),
    ("start", include_bytes!("../ui/sound/start.m4a")),
    ("sweep", include_bytes!("../ui/sound/sweep.m4a")),
    ("freed", include_bytes!("../ui/sound/freed.m4a")),
    ("done", include_bytes!("../ui/sound/done.m4a")),
    ("star", include_bytes!("../ui/sound/star.m4a")),
    ("wrong", include_bytes!("../ui/sound/wrong.m4a")),
];

thread_local! {
    /// Read once, then ready at once.
    static READY: RefCell<HashMap<String, Retained<NSSound>>> = RefCell::default();
}

/// Plays one from its beginning. Only on the main thread; it does not wait.
pub fn play(name: &str) {
    let Some((_, data)) = SOUNDS.iter().find(|s| s.0 == name) else {
        return;
    };
    READY.with_borrow_mut(|ready| {
        if !ready.contains_key(name) {
            let new = NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(data));
            let Some(new) = new else { return };
            ready.insert(name.to_string(), new);
        }
        let s = &ready[name];
        s.stop();
        s.play();
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_sound_can_be_read() {
        use super::*;
        for (name, data) in SOUNDS {
            let s = NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(data));
            let long = s
                .unwrap_or_else(|| panic!("{name} cannot be read"))
                .duration();
            assert!((0.05..3.).contains(&long), "{name} takes {long} s");
        }
    }
}
