//! What a scan is reading at this moment, for the line under it. The readers
//! only leave a name when someone asked for the next one, so it costs nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

static WANTED: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `n` more things were looked at, the last one at `path`.
pub fn at(n: u64, path: impl FnOnce() -> PathBuf) {
    COUNT.fetch_add(n, Relaxed);
    if WANTED.load(Relaxed) && WANTED.swap(false, Relaxed) {
        *LAST.lock().unwrap() = Some(path());
    }
}

pub fn on(path: &Path) {
    at(1, || path.to_path_buf());
}

/// How many so far, and the newest name if there is one.
pub fn take() -> (u64, Option<PathBuf>) {
    let last = LAST.lock().unwrap().take();
    WANTED.store(true, Relaxed);
    (COUNT.load(Relaxed), last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_a_name_only_when_asked() {
        let (before, _) = take();
        on(Path::new("/a"));
        on(Path::new("/b"));
        let (after, last) = take();
        // Other tests read folders at the same time.
        assert!(after >= before + 2 && last.is_some());
    }
}
