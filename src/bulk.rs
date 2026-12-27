//! Reads a whole folder, with sizes, in a few system calls. Asking about each
//! file separately is what makes most disk scanners slow.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub struct Entry<'a> {
    pub name: &'a OsStr,
    pub is_dir: bool,
    /// Another disk is mounted here.
    pub is_mount: bool,
    pub dev: i32,
    pub id: u64,
    pub links: u32,
    pub bytes: u64,
    pub modified: i64,
}

const NAME: u32 = 0x1;
const DEVICE: u32 = 0x2;
const KIND: u32 = 0x8;
const MODIFIED: u32 = 0x400;
const FILE_ID: u32 = 0x0200_0000;
const ERROR: u32 = 0x2000_0000;
const RETURNED: u32 = 0x8000_0000;
const DIR_MOUNT_STATUS: u32 = 0x4;
const FILE_LINKS: u32 = 0x1;
const FILE_ALLOCATED: u32 = 0x4;
const VDIR: u32 = 2;

struct Fd(i32);
impl Drop for Fd {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}

/// Calls `each` for every entry. `buf` is reused between folders.
/// Returns false if the folder could not be read completely.
pub fn read(dir: &Path, buf: &mut Vec<u64>, mut each: impl FnMut(Entry)) -> bool {
    let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = Fd(unsafe { libc::open(path.as_ptr(), flags) });
    if fd.0 < 0 {
        return false;
    }
    buf.resize(4 * 1024, 0);
    let mut want: libc::attrlist = unsafe { std::mem::zeroed() };
    want.bitmapcount = 5;
    want.commonattr = RETURNED | ERROR | NAME | DEVICE | KIND | MODIFIED | FILE_ID;
    want.dirattr = DIR_MOUNT_STATUS;
    want.fileattr = FILE_LINKS | FILE_ALLOCATED;
    let (mut seen, mut last) = (0, Vec::new());
    loop {
        let n = unsafe {
            libc::getattrlistbulk(
                fd.0,
                (&raw mut want).cast(),
                buf.as_mut_ptr().cast(),
                buf.len() * 8,
                0,
            )
        };
        if n <= 0 {
            crate::now::at(seen, || dir.join(OsStr::from_bytes(&last)));
            return n == 0;
        }
        let all = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), buf.len() * 8) };
        let mut at = 0;
        seen += n as u64;
        for left in (0..n).rev() {
            let len = u32_at(all, at) as usize;
            if let Some(e) = all.get(at..at + len).and_then(parse) {
                if left == 0 {
                    last = e.name.as_bytes().to_vec();
                }
                each(e);
            }
            at += len;
        }
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |b| u32::from_ne_bytes(b.try_into().unwrap()))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .map_or(0, |b| u64::from_ne_bytes(b.try_into().unwrap()))
}

/// Fields come in a fixed order, and only those the disk could answer.
fn parse(b: &[u8]) -> Option<Entry<'_>> {
    let (common, dir, file) = (u32_at(b, 4), u32_at(b, 12), u32_at(b, 16));
    let mut at = 24;
    let mut take = |present: bool, size: usize| {
        let here = at;
        at += if present { size } else { 0 };
        present.then_some(here)
    };
    if take(common & ERROR != 0, 4).is_some_and(|p| u32_at(b, p) != 0) {
        return None;
    }
    let p = take(common & NAME != 0, 8)?;
    let start = p + u32_at(b, p) as usize;
    let name = b.get(start..start + (u32_at(b, p + 4) as usize).checked_sub(1)?)?;
    let dev = take(common & DEVICE != 0, 4).map_or(0, |p| u32_at(b, p) as i32);
    let is_dir = take(common & KIND != 0, 4).is_some_and(|p| u32_at(b, p) == VDIR);
    let modified = take(common & MODIFIED != 0, 16).map_or(0, |p| u64_at(b, p) as i64);
    let id = take(common & FILE_ID != 0, 8).map_or(0, |p| u64_at(b, p));
    let mount = take(dir & DIR_MOUNT_STATUS != 0, 4).map_or(0, |p| u32_at(b, p));
    let links = take(file & FILE_LINKS != 0, 4).map_or(1, |p| u32_at(b, p));
    let bytes = take(file & FILE_ALLOCATED != 0, 8).map_or(0, |p| u64_at(b, p));
    Some(Entry {
        name: OsStr::from_bytes(name),
        is_dir,
        is_mount: mount != 0,
        dev,
        id,
        links,
        bytes,
        modified,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn agrees_with_the_slow_way() {
        let t = TestDir::new("bulk");
        for i in 0..3000 {
            t.file(&format!("file number {i} नमस्ते.txt"), i * 7);
        }
        t.file("folder/x", 1);
        std::os::unix::fs::symlink("/", t.path("link")).unwrap();
        let mut seen = 0;
        let ok = read(&t.path(""), &mut Vec::new(), |e| {
            let m = t.path("").join(e.name).symlink_metadata().unwrap();
            assert_eq!(e.is_dir, m.is_dir());
            assert_eq!((e.id, e.dev as u64), (m.ino(), m.dev()));
            assert_eq!(e.modified, m.mtime());
            if m.is_file() {
                assert_eq!((e.bytes, e.links as u64), (m.blocks() * 512, m.nlink()));
            }
            seen += 1;
        });
        assert!(ok);
        assert_eq!(seen, 3002);
        assert!(!read(&t.path("missing"), &mut Vec::new(), |_| {}));
    }
}
