//! Clutter: large files, copies of the same file, old downloads and old
//! screenshots, in the person's own folders and on other disks.

use crate::junk::{name_of, now};
use crate::{bulk, guard, home, picked, procs, size};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

const LARGE: u64 = 100 << 20;
/// Smaller copies are not worth anyone's time.
const COPY: u64 = 5 << 20;

pub static STOP: AtomicBool = AtomicBool::new(false);

/// Each copy that was offered, and the one that stays.
static STAYS: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

struct Seen {
    path: PathBuf,
    bytes: u64,
    modified: i64,
    id: (i32, u64),
    project: bool,
}

/// Copies are only looked for among things people make and collect. Programs
/// and their kits are full of equal files that all have to stay.
fn is_personal(path: &Path) -> bool {
    const KINDS: &str = " jpg jpeg png heic tif tiff gif webp psd ai raw cr2 cr3 nef arw dng \
        mov mp4 m4v mkv avi webm mp3 wav m4a flac aiff aac \
        pdf doc docx ppt pptx xls xlsx key pages numbers epub zip rar 7z dmg iso ";
    path.extension().is_some_and(|e| {
        let e = e.to_string_lossy().to_lowercase();
        !e.contains(' ') && KINDS.contains(&format!(" {e} "))
    })
}

/// Folders full of a tool's own files.
fn is_tool_folder(name: &str) -> bool {
    let known = [
        "node_modules",
        "site-packages",
        "__pycache__",
        "DerivedData",
        "DerivedDataCache",
        "AndroidSDK",
        "UnrealEngineData",
        "SteamLibrary",
        "steamapps",
        "venv",
        "Pods",
        "Intermediate",
        "System Volume Information",
    ];
    known.contains(&name)
}

/// Folders that are one thing to the person, though macOS shows files inside.
fn is_package(name: &str) -> bool {
    let kinds = [
        "app",
        "photoslibrary",
        "framework",
        "bundle",
        "xcodeproj",
        "xcarchive",
        "fcpbundle",
        "logicx",
        "band",
        "imovielibrary",
        "tvlibrary",
        "musiclibrary",
        "sparsebundle",
        "lproj",
        "simruntime",
        "aplibrary",
        "backupbundle",
        "lrdata",
        "pkg",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, e)| kinds.contains(&e.to_lowercase().as_str()))
}

fn roots() -> Vec<PathBuf> {
    let h = home();
    let mut all: Vec<PathBuf> = [
        "Downloads",
        "Desktop",
        "Documents",
        "Movies",
        "Music",
        "Pictures",
    ]
    .iter()
    .map(|p| h.join(p))
    .filter(|p| !p.is_symlink())
    .collect();
    let other = procs::drives().into_iter().filter(|d| d.mount != "/");
    all.extend(other.map(|d| PathBuf::from(d.mount)));
    all
}

/// Every file of some size below the roots. Also returns the Git projects met.
fn walk(roots: Vec<PathBuf>, least: u64) -> (Vec<Seen>, Vec<PathBuf>) {
    let skip = picked::linked_data();
    let jobs = Mutex::new(roots.into_iter().map(|r| (r, false)).collect::<Vec<_>>());
    let open = AtomicUsize::new(jobs.lock().unwrap().len());
    let (found, repos) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let mut buf = Vec::new();
                while open.load(Relaxed) > 0 && !STOP.load(Relaxed) {
                    let Some((dir, mut project)) = jobs.lock().unwrap().pop() else {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        continue;
                    };
                    let (mut dirs, mut files, mut n) = (Vec::new(), Vec::new(), 0);
                    let mut git = false;
                    bulk::read(&dir, &mut buf, |e| {
                        let name = e.name.to_string_lossy();
                        if name == ".git" {
                            git = true;
                        }
                        if name.starts_with('.') {
                            return;
                        }
                        if e.is_dir {
                            if !e.is_mount && !is_package(&name) && !is_tool_folder(&name) {
                                dirs.push(dir.join(e.name));
                            }
                        } else {
                            n += 1;
                            if e.bytes >= least {
                                files.push((dir.join(e.name), e.bytes, e.modified, (e.dev, e.id)));
                            }
                        }
                    });
                    if git {
                        project = true;
                        repos.lock().unwrap().push(dir.clone());
                    }
                    dirs.retain(|d| {
                        !guard::is_build_folder(d) && !skip.iter().any(|s| d.starts_with(s))
                    });
                    if !files.is_empty() {
                        found.lock().unwrap().extend(files.into_iter().map(
                            |(path, bytes, modified, id)| Seen {
                                path,
                                bytes,
                                modified,
                                id,
                                project,
                            },
                        ));
                    }
                    open.fetch_add(dirs.len(), Relaxed);
                    jobs.lock()
                        .unwrap()
                        .extend(dirs.into_iter().map(|d| (d, project)));
                    open.fetch_sub(1, Relaxed);
                }
            });
        }
    });
    (found.into_inner().unwrap(), repos.into_inner().unwrap())
}

/// Git projects on this Mac, for the Developer page.
pub fn projects() -> Vec<PathBuf> {
    STOP.store(false, Relaxed);
    let mut all = roots();
    // Many people keep code in a folder of their own in the home folder.
    let h = home();
    let own = std::fs::read_dir(&h).into_iter().flatten().flatten();
    all.extend(
        own.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                !n.starts_with('.') && !["Library", "Applications", "Public"].contains(&&*n)
            }),
    );
    all.sort();
    all.dedup();
    let mut repos = walk(all, u64::MAX).1;
    repos.sort();
    repos
}

/// A quick mark from pieces spread over the file. Equal files always match.
fn mark(path: &Path, bytes: u64) -> Option<u64> {
    let f = File::open(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut buf = vec![0u8; 64 << 10];
    for i in 0..5 {
        let at = (bytes.saturating_sub(buf.len() as u64)) / 4 * i;
        let n = f.read_at(&mut buf, at).ok()?;
        buf[..n].hash(&mut h);
    }
    Some(h.finish())
}

/// Compares two files byte for byte.
fn same(a: &Path, b: &Path) -> bool {
    let (Ok(x), Ok(y)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let len = |f: &File| f.metadata().map_or(0, |m| m.len());
    if len(&x) != len(&y) {
        return false;
    }
    let (mut p, mut q) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    let mut at = 0;
    while at < len(&x) {
        let n = p.len().min((len(&x) - at) as usize);
        if x.read_exact_at(&mut p[..n], at).is_err()
            || y.read_exact_at(&mut q[..n], at).is_err()
            || p[..n] != q[..n]
        {
            return false;
        }
        at += n as u64;
    }
    true
}

/// Why a copy may not go after all. Reads both files completely.
pub fn copy_problem(path: &Path, all: &[PathBuf]) -> Option<String> {
    let stays = STAYS.lock().unwrap();
    let keep = stays.iter().find(|(c, _)| c == path).map(|c| c.1.clone())?;
    drop(stays);
    if all.iter().any(|p| keep.starts_with(p)) {
        return Some("the copy that stays is picked too".into());
    }
    (!same(path, &keep)).then(|| "it is no longer the same as the other copy".into())
}

/// Groups of equal files, the one that stays first.
fn copies(files: &[Seen]) -> Vec<Vec<&Seen>> {
    let mut by_size: HashMap<u64, Vec<&Seen>> = HashMap::new();
    for f in files
        .iter()
        .filter(|f| !f.project && f.bytes >= COPY && is_personal(&f.path))
    {
        let same = by_size.entry(f.bytes).or_default();
        // Two names of one file take the space only once.
        if same.iter().all(|s| s.id != f.id) {
            same.push(f);
        }
    }
    let maybe: Vec<&Seen> = by_size
        .into_values()
        .filter(|g| g.len() > 1)
        .flatten()
        .collect();
    let next = AtomicUsize::new(0);
    let marks = Mutex::new(HashMap::<(u64, u64), Vec<&Seen>>::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(f) = maybe.get(next.fetch_add(1, Relaxed)) {
                    if STOP.load(Relaxed) {
                        break;
                    }
                    if let Some(m) = mark(&f.path, f.bytes) {
                        marks
                            .lock()
                            .unwrap()
                            .entry((f.bytes, m))
                            .or_default()
                            .push(f);
                    }
                }
            });
        }
    });
    let mut out: Vec<Vec<&Seen>> = marks
        .into_inner()
        .unwrap()
        .into_values()
        .filter(|g| g.len() > 1)
        .collect();
    for g in &mut out {
        // The oldest is most likely the original.
        g.sort_by_key(|f| (f.modified, f.path.as_os_str().len()));
    }
    out.sort_by_key(|g| std::cmp::Reverse(g[0].bytes * (g.len() as u64 - 1)));
    out
}

fn is_shot(name: &str) -> bool {
    let image = ["png", "jpg", "jpeg", "heic", "mov", "mp4"]
        .iter()
        .any(|e| name.to_lowercase().ends_with(&format!(".{e}")));
    let start = [
        "Screenshot",
        "Screen Shot",
        "Screen Recording",
        "ClipShot",
        "CleanShot",
    ];
    image && start.iter().any(|s| name.starts_with(s))
}

/// `quick` looks only where new files land, for the scan of every day.
pub fn scan(quick: bool) -> Value {
    STOP.store(false, Relaxed);
    let links = picked::links();
    let days = |t: i64| (now() - t).max(0) / 86400;
    let (files, _) = walk(
        if quick {
            ["Downloads", "Desktop"].map(|d| home().join(d)).into()
        } else {
            roots()
        },
        50 << 10,
    );
    let free = |p: &Path| picked::locked(p, &links).is_none();
    let item = |f: &Seen| {
        json!({"path": f.path, "name": name_of(&f.path), "bytes": f.bytes, "folder": false,
               "days": days(f.modified), "project": f.project})
    };
    let mut large: Vec<&Seen> = files
        .iter()
        .filter(|f| f.bytes >= LARGE && free(&f.path))
        .collect();
    large.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    let mut shots: Vec<&Seen> = files
        .iter()
        .filter(|f| !f.project)
        .filter(|f| {
            f.path
                .file_name()
                .is_some_and(|n| is_shot(&n.to_string_lossy()))
                && free(&f.path)
        })
        .collect();
    shots.sort_by_key(|f| f.modified);
    let groups = copies(&files);
    let mut stays = Vec::new();
    let copies: Vec<Value> = groups
        .iter()
        .take(400)
        .flat_map(|g| {
            let keep = &g[0].path;
            g[1..]
                .iter()
                .filter(|f| free(&f.path))
                .map(move |f| (f, keep))
        })
        .map(|(f, keep)| {
            stays.push((f.path.clone(), keep.clone()));
            let mut v = item(f);
            v["keep"] = json!(keep);
            v
        })
        .collect();
    *STAYS.lock().unwrap() = stays;

    let folder = home().join("Downloads");
    let mut old: Vec<PathBuf> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().as_bytes().first() != Some(&b'.'))
        .map(|e| e.path())
        .filter(|p| !p.is_symlink() && free(p))
        .collect();
    let sizes = size::measure(&old, &STOP, &AtomicU64::new(0));
    let mut downloads: Vec<Value> = old
        .drain(..)
        .zip(&sizes)
        .filter(|(_, s)| s.bytes > 0 && days(s.newest) >= 90)
        .map(|(p, s)| {
            json!({"path": p, "name": name_of(&p), "bytes": s.bytes, "folder": p.is_dir(),
                   "days": days(s.newest)})
        })
        .collect();
    downloads.sort_by_key(|v| std::cmp::Reverse(v["bytes"].as_u64()));
    let list = |v: &[&Seen]| v.iter().take(1000).map(|f| item(f)).collect::<Vec<_>>();
    json!({"copies": copies, "large": list(&large), "downloads": downloads,
           "shots": list(&shots), "stopped": STOP.load(Relaxed), "quick": quick})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn only_real_copies_count() {
        let t = TestDir::new("copies");
        let a = t.path("a/film.mov");
        let b = t.path("b/film copy.mov");
        let c = t.path("c/other.mov");
        for (p, last) in [(&a, 1u8), (&b, 1), (&c, 2)] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut data = vec![7u8; 6 << 20];
            *data.last_mut().unwrap() = last;
            std::fs::write(p, data).unwrap();
        }
        std::fs::create_dir_all(t.path("code/.git")).unwrap();
        std::fs::copy(&a, t.path("code/film.mov")).unwrap();
        STOP.store(false, Relaxed);
        let (files, repos) = walk(vec![t.path("")], 1 << 20);
        assert_eq!((files.len(), repos.len()), (4, 1));
        let g = copies(&files);
        // The other film differs in its last byte, and code projects are left alone.
        assert_eq!((g.len(), g[0].len()), (1, 2));
        assert!(same(&a, &b) && !same(&a, &c));

        *STAYS.lock().unwrap() = vec![(b.clone(), a.clone())];
        assert_eq!(copy_problem(&b, std::slice::from_ref(&b)), None);
        assert!(copy_problem(&b, &[a.clone(), b.clone()]).is_some());
        std::fs::write(&a, "changed").unwrap();
        assert!(copy_problem(&b, std::slice::from_ref(&b)).is_some());
    }

    #[test]
    fn knows_screenshots() {
        assert!(is_shot("Screenshot 2026-12-28 at 12.15.png"));
        assert!(!is_shot("Screenshots of the plan.pdf"));
        assert!(!is_shot("holiday.png"));
    }
}
