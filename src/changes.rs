//! Asks macOS which folders changed since a moment in the past (FSEvents).

use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

type Ref = *const c_void;

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: Ref,
    release: Ref,
    describe: Ref,
}

type Callback =
    extern "C" fn(Ref, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn FSEventStreamCreate(
        a: Ref,
        f: Callback,
        c: *const Context,
        paths: Ref,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Ref;
    fn FSEventStreamSetDispatchQueue(s: Ref, q: Ref);
    fn FSEventStreamStart(s: Ref) -> u8;
    fn FSEventStreamStop(s: Ref);
    fn FSEventStreamInvalidate(s: Ref);
    fn FSEventStreamRelease(s: Ref);
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventsCopyUUIDForDevice(dev: i32) -> Ref;
    fn CFUUIDCreateString(a: Ref, uuid: Ref) -> Ref;
    fn CFStringCreateWithCString(a: Ref, s: *const c_char, e: u32) -> Ref;
    fn CFStringGetCString(s: Ref, buf: *mut c_char, len: isize, e: u32) -> u8;
    fn CFArrayCreate(a: Ref, values: *const Ref, n: isize, calls: Ref) -> Ref;
    fn CFRelease(r: Ref);
    fn dispatch_queue_create(label: *const c_char, attr: Ref) -> Ref;
    fn dispatch_sync_f(q: Ref, info: *mut c_void, f: extern "C" fn(*mut c_void));
    fn dispatch_release(q: Ref);
}

const UTF8: u32 = 0x0800_0100;
const DEEP: u32 = 0x1;
const LOST: u32 = 0x2 | 0x4;
const WRAPPED: u32 = 0x8;
const HISTORY_DONE: u32 = 0x10;
const ROOT_CHANGED: u32 = 0x20;

pub fn now() -> u64 {
    unsafe { FSEventsGetCurrentEventId() }
}

/// Names the disk's own list of changes. A new name means the old list is gone.
pub fn disk(path: &Path) -> String {
    let Ok(m) = path.metadata() else {
        return String::new();
    };
    unsafe {
        let uuid = FSEventsCopyUUIDForDevice(m.dev() as i32);
        if uuid.is_null() {
            return String::new();
        }
        let s = CFUUIDCreateString(std::ptr::null(), uuid);
        let mut buf = [0 as c_char; 64];
        CFStringGetCString(s, buf.as_mut_ptr(), 64, UTF8);
        CFRelease(s);
        CFRelease(uuid);
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

enum News {
    Folder(PathBuf, bool),
    Done,
    Lost,
}

extern "C" fn heard(
    _s: Ref,
    info: *mut c_void,
    n: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _ids: *const u64,
) {
    let tell = unsafe { &*(info as *const mpsc::Sender<News>) };
    for i in 0..n {
        let (path, flag) = unsafe { (CStr::from_ptr(*paths.add(i)), *flags.add(i)) };
        let news = if flag & HISTORY_DONE != 0 {
            News::Done
        } else if flag & (LOST | WRAPPED | ROOT_CHANGED) != 0 {
            News::Lost
        } else {
            let path = path.to_bytes();
            let path = path.strip_suffix(b"/").unwrap_or(path);
            News::Folder(OsStr::from_bytes(path).into(), flag & DEEP != 0)
        };
        let _ = tell.send(news);
    }
}

extern "C" fn nothing(_: *mut c_void) {}

/// Folders changed below `root`, parents first, and whether everything inside
/// must be read again. None if macOS cannot say, or if there are too many.
pub fn since(root: &Path, event: u64, most: usize) -> Option<Vec<(PathBuf, bool)>> {
    // macOS reports real paths.
    let real = root.canonicalize().ok()?;
    if event == 0 || disk(&real).is_empty() {
        return None;
    }
    let (tell, news) = mpsc::channel::<News>();
    let tell = Box::new(tell);
    let mut list = std::collections::BTreeMap::new();
    let done = unsafe {
        let c = CString::new(real.as_os_str().as_bytes()).ok()?;
        let s = CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8);
        let paths = CFArrayCreate(std::ptr::null(), &s, 1, std::ptr::null());
        let context = Context {
            version: 0,
            info: (&raw const *tell).cast_mut().cast(),
            retain: std::ptr::null(),
            release: std::ptr::null(),
            describe: std::ptr::null(),
        };
        let stream = FSEventStreamCreate(std::ptr::null(), heard, &context, paths, event, 0., 0);
        let queue = dispatch_queue_create(c"mojoclean.changes".as_ptr(), std::ptr::null());
        FSEventStreamSetDispatchQueue(stream, queue);
        let mut done = false;
        if FSEventStreamStart(stream) != 0 {
            while let Ok(n) = news.recv_timeout(Duration::from_secs(20)) {
                match n {
                    News::Folder(p, deep) => {
                        *list.entry(p).or_insert(false) |= deep;
                        if list.len() > most {
                            break;
                        }
                    }
                    News::Done => {
                        done = true;
                        break;
                    }
                    News::Lost => break,
                }
            }
            FSEventStreamStop(stream);
        }
        FSEventStreamInvalidate(stream);
        // Nothing may still be using `tell` when it goes away.
        dispatch_sync_f(queue, std::ptr::null_mut(), nothing);
        FSEventStreamRelease(stream);
        dispatch_release(queue);
        CFRelease(paths);
        CFRelease(s);
        done
    };
    // Sorted by name, so a folder always comes before what is inside it.
    done.then(|| {
        list.into_iter()
            .filter_map(|(p, deep)| Some((root.join(p.strip_prefix(&real).ok()?), deep)))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn hears_about_changes() {
        let t = TestDir::new("changes");
        t.file("a/b/one", 5);
        let then = now();
        t.file("a/b/two", 5);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            let list = since(&t.path(""), then, 1000).unwrap_or_default();
            if list.iter().any(|(p, _)| p.ends_with("a/b")) {
                return;
            }
        }
        panic!("macOS said nothing");
    }
}
