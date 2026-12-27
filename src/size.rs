//! Fast, honest folder sizes: many folders at once, counting the disk blocks
//! really used. Hard links count once, symlinks are never followed, and other
//! mounted volumes are never entered.

use crate::bulk;
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};

fn threads() -> usize {
    std::env::var("MOJO_THREADS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(8, |n| n.get()))
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Size {
    pub bytes: u64,
    pub files: u64,
    /// Newest change of any file inside, in seconds since 1970.
    pub newest: i64,
}

#[derive(Default)]
struct Total {
    bytes: AtomicU64,
    files: AtomicU64,
    newest: AtomicI64,
    /// Folders of this root still to read.
    open: AtomicUsize,
}

struct Work {
    jobs: Mutex<Vec<(usize, PathBuf)>>,
    more: Condvar,
    /// Folders queued or being read. Zero means finished.
    open: AtomicUsize,
}

/// Measures every root in parallel. The result has the same order as `roots`.
pub fn measure(roots: &[PathBuf], stop: &AtomicBool, seen_bytes: &AtomicU64) -> Vec<Size> {
    measure_live(roots, stop, seen_bytes, &Links::default(), None)
}

/// Files with more than one name, so each is counted once.
pub type Links = Mutex<HashSet<(i32, u64)>>;

/// Is told, several times a second, the bytes so far and whether each root is finished.
pub type Watch<'a> = &'a (dyn Fn(&[(u64, bool)]) + Sync);

pub fn measure_live(
    roots: &[PathBuf],
    stop: &AtomicBool,
    seen_bytes: &AtomicU64,
    links: &Links,
    watch: Option<Watch>,
) -> Vec<Size> {
    let totals: Vec<Total> = roots.iter().map(|_| Total::default()).collect();
    let add = |i: usize, bytes: u64, modified: i64| {
        totals[i].bytes.fetch_add(bytes, Relaxed);
        totals[i].files.fetch_add(1, Relaxed);
        totals[i].newest.fetch_max(modified, Relaxed);
        seen_bytes.fetch_add(bytes, Relaxed);
    };
    let mut jobs = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        if let Ok(m) = root.symlink_metadata() {
            if m.is_dir() {
                totals[i].open.store(1, Relaxed);
                jobs.push((i, root.clone()));
            } else {
                add(i, m.blocks() * 512, m.mtime());
            }
        }
    }
    let work = Work {
        open: AtomicUsize::new(jobs.len()),
        jobs: Mutex::new(jobs),
        more: Condvar::new(),
    };
    let tell = |watch: Watch| {
        let now: Vec<_> = totals
            .iter()
            .map(|t| (t.bytes.load(Relaxed), t.open.load(Relaxed) == 0))
            .collect();
        watch(&now);
    };
    std::thread::scope(|s| {
        if let Some(watch) = watch {
            s.spawn(|| {
                while work.open.load(Relaxed) > 0 {
                    tell(watch);
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            });
        }
        for _ in 0..threads() {
            s.spawn(|| {
                let mut found = Vec::new();
                let mut buf = Vec::new();
                while let Some((i, dir)) = next(&work) {
                    if !stop.load(Relaxed) {
                        bulk::read(&dir, &mut buf, |e| {
                            if e.is_dir {
                                if !e.is_mount {
                                    found.push((i, dir.join(e.name)));
                                }
                            } else if e.links < 2 || links.lock().unwrap().insert((e.dev, e.id)) {
                                add(i, e.bytes, e.modified);
                            }
                        });
                    }
                    let added = found.len();
                    totals[i].open.fetch_add(added, Relaxed);
                    totals[i].open.fetch_sub(1, Relaxed);
                    if added > 0 {
                        work.open.fetch_add(added, Relaxed);
                        work.jobs.lock().unwrap().append(&mut found);
                    }
                    let left = work.open.fetch_sub(1, Relaxed) - 1;
                    if left == 0 || added > 0 {
                        // Taking the lock first means no sleeper misses this.
                        drop(work.jobs.lock().unwrap());
                        work.more.notify_all();
                    }
                }
            });
        }
    });
    if let Some(watch) = watch {
        tell(watch);
    }
    totals
        .iter()
        .map(|t| Size {
            bytes: t.bytes.load(Relaxed),
            files: t.files.load(Relaxed),
            newest: t.newest.load(Relaxed),
        })
        .collect()
}

fn next(work: &Work) -> Option<(usize, PathBuf)> {
    let mut jobs = work.jobs.lock().unwrap();
    loop {
        if let Some(job) = jobs.pop() {
            return Some(job);
        }
        if work.open.load(Relaxed) == 0 {
            return None;
        }
        jobs = work.more.wait(jobs).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn counts_once_and_never_follows_links() {
        let t = TestDir::new("size");
        t.file("a/one.bin", 100_000);
        t.file("a/deep/er/two.bin", 50_000);
        t.file("outside/big.bin", 900_000);
        std::fs::hard_link(t.path("a/one.bin"), t.path("a/same.bin")).unwrap();
        std::os::unix::fs::symlink(t.path("outside"), t.path("a/link")).unwrap();
        let (stop, seen) = (AtomicBool::new(false), AtomicU64::new(0));
        let r = measure(
            &[t.path("a"), t.path("missing"), t.path("outside")],
            &stop,
            &seen,
        );
        assert!(r[0].bytes >= 150_000 && r[0].bytes < 200_000, "{:?}", r[0]);
        assert_eq!(r[1], Size::default());
        assert!(r[2].bytes >= 900_000);
        assert_eq!(seen.load(Relaxed), r[0].bytes + r[2].bytes);

        let last = Mutex::new(Vec::new());
        let watch = |now: &[(u64, bool)]| *last.lock().unwrap() = now.to_vec();
        measure_live(
            &[t.path("a"), t.path("missing")],
            &stop,
            &seen,
            &Links::default(),
            Some(&watch),
        );
        assert_eq!(*last.lock().unwrap(), [(r[0].bytes, true), (0, true)]);
    }
}
