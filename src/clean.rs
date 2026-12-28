//! Removes items a scan found. Every path passes `allowed` first, whatever the
//! caller says.

use crate::home;
use crate::junk::{Action, Item};
use crate::size;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Folders that must survive even if some bug asks to remove them.
const KEEP: [&str; 20] = [
    "",
    "Library",
    "Library/Application Support",
    "Library/Caches",
    "Library/Containers",
    "Library/Group Containers",
    "Library/Preferences",
    "Library/Keychains",
    "Library/Mail",
    "Library/Messages",
    "Library/Mobile Documents",
    "Library/Developer",
    "Library/Logs",
    "Desktop",
    "Documents",
    "Downloads",
    "Movies",
    "Music",
    "Pictures",
    "Applications",
];

/// Is this one of the places in the home folder that must stay? Only looks at names.
pub fn protected(path: &Path, home: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(home) else {
        return false;
    };
    let rest = rest.to_string_lossy();
    let secret = [
        "Library/Keychains",
        "Library/Mobile Documents",
        ".ssh",
        ".gnupg",
        ".aws",
        ".kube",
        ".docker",
        ".config",
        ".claude",
        ".codex",
        "Library/Mail",
        "Library/Messages",
        "Library/Safari",
        "Library/Preferences",
        "Library/Accounts",
        "Library/Calendars",
        "Library/Application Support/MobileSync",
        "Library/Application Support/AddressBook",
    ]
    .iter()
    .any(|s| Path::new(&*rest).starts_with(s));
    KEEP.contains(&&*rest) || secret
}

pub fn allowed(path: &Path, home: &Path) -> Result<(), String> {
    let plain = path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)));
    if !plain {
        return Err("not a plain path".into());
    }
    // A symlinked parent could lead somewhere else entirely.
    let parent = path.parent().ok_or("no parent folder")?;
    if parent.canonicalize().map_err(|e| e.to_string())? != parent {
        return Err("reached through a link".into());
    }
    if path.starts_with(home) {
        return if protected(path, home) {
            Err("a protected folder".into())
        } else {
            Ok(())
        };
    }
    let depth = path.components().count();
    let outside = (path.starts_with("/Volumes") && depth > 3)
        || (path.starts_with("/Applications") && depth > 2)
        || ((path.starts_with("/Library/Caches") || path.starts_with("/Library/Logs"))
            && depth > 3);
    if outside {
        Ok(())
    } else {
        Err("outside the places MojoClean cleans".into())
    }
}

/// What the guard says about an item, for the audit list.
pub fn verdict(item: &Item) -> String {
    match item.action {
        Action::SimRuntime(_) | Action::SimDevice(_) => "simctl".into(),
        Action::Trash => allowed(&item.path, &home()).map_or_else(|why| why, |()| "ok".into()),
        _ if !rebuildable(&item.path, &home()) => "NOT REBUILDABLE".into(),
        _ => allowed(&item.path, &home()).map_or_else(|why| why, |()| "ok".into()),
    }
}

/// Removing for good is only allowed in places made of things that can be made
/// again. Anything else can at most go to the Trash.
fn rebuildable(path: &Path, home: &Path) -> bool {
    if crate::guard::is_build_folder(path) {
        return !crate::guard::committed(path);
    }
    const TOOLS: [&str; 13] = [
        ".npm",
        ".bun/install/cache",
        ".gradle/caches",
        ".gradle/daemon",
        ".gradle/wrapper/dists",
        ".m2/repository",
        ".pub-cache/hosted",
        ".cocoapods/repos",
        ".cache",
        ".cargo/registry",
        ".ollama/models",
        "Library/pnpm/store",
        ".Trash",
    ];
    const XCODE: [&str; 3] = [
        "Library/Developer/Xcode/DerivedData",
        "Library/Developer/Xcode/iOS DeviceSupport",
        "Library/Developer/CoreSimulator/Caches",
    ];
    let listed = TOOLS.iter().chain(&XCODE).any(|t| {
        let t = home.join(t);
        // The same folder may live on another disk behind a link.
        path.starts_with(&t) || t.canonicalize().is_ok_and(|real| path.starts_with(real))
    });
    let inside = |dir: PathBuf| path != dir && path.starts_with(dir);
    let app_data = inside(home.join("Library/Application Support"))
        && path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().contains("Cache"));
    let sandboxed =
        inside(home.join("Library/Containers")) && path.ends_with("Data/Library/Caches");
    listed
        || app_data
        || sandboxed
        || inside(home.join("Library/Caches"))
        || inside(home.join("Library/Logs"))
        || inside("/Library/Caches".into())
        || inside("/Library/Logs".into())
        || (path.starts_with("/Volumes") && path.components().any(|c| c.as_os_str() == ".Trashes"))
}

/// Would the guard let this item go? If not, it is never shown.
pub fn offered(item: &Item) -> bool {
    match item.action {
        Action::SimRuntime(_) | Action::SimDevice(_) => true,
        Action::Trash => allowed(&item.path, &home()).is_ok(),
        _ => allowed(&item.path, &home()).is_ok() && rebuildable(&item.path, &home()),
    }
}

/// Everything ever removed is written down, one line each.
pub fn history() -> PathBuf {
    home().join("Library/Application Support/MojoClean/history.log")
}

pub fn write_down(item: &Item, bytes: u64, errors: &[String]) {
    use std::io::Write;
    let file = history();
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
    let mut when: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&crate::junk::now(), &mut when) };
    let how = match item.action {
        _ if bytes == 0 && !errors.is_empty() => "kept",
        Action::Trash => "to Trash",
        Action::Empty => "emptied",
        _ => "deleted",
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}\t{how}\t{bytes} bytes\t{}\t{}\t{}",
            when.tm_year + 1900,
            when.tm_mon + 1,
            when.tm_mday,
            when.tm_hour,
            when.tm_min,
            when.tm_sec,
            item.name,
            item.path.display(),
            if errors.is_empty() {
                "ok".into()
            } else {
                format!("{} problems, first: {}", errors.len(), errors[0])
            }
        );
    }
}

/// Returns the bytes really freed, and what could not be removed.
pub fn remove(item: &Item) -> (u64, Vec<String>) {
    let result = remove_now(item);
    write_down(item, result.0, &result.1);
    result
}

fn remove_now(item: &Item) -> (u64, Vec<String>) {
    // Much can have changed since the scan, so everything is checked again.
    if crate::procs::running().blocks(item) {
        return (0, vec![format!("{}: in use, close it first", item.name)]);
    }
    if !offered(item) {
        return (
            0,
            vec![format!(
                "{}: not something that can be made again",
                item.name
            )],
        );
    }
    match &item.action {
        Action::SimRuntime(id) => simctl(&["runtime", "delete", id], item),
        Action::SimDevice(id) => simctl(&["delete", id], item),
        _ => remove_path(&item.path, &item.action, &home()),
    }
}

fn simctl(args: &[&str], item: &Item) -> (u64, Vec<String>) {
    let booted = Command::new("/usr/bin/xcrun")
        .args(["simctl", "list", "devices", "booted"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("(Booted)"));
    if booted {
        return (0, vec![format!("{}: close the Simulator first", item.name)]);
    }
    match Command::new("/usr/bin/xcrun")
        .arg("simctl")
        .args(args)
        .output()
    {
        Ok(o) if o.status.success() => (item.size.bytes, vec![]),
        Ok(o) => (
            0,
            vec![format!(
                "{}: {}",
                item.name,
                String::from_utf8_lossy(&o.stderr).trim()
            )],
        ),
        Err(e) => (0, vec![format!("{}: {e}", item.name)]),
    }
}

fn remove_path(path: &Path, action: &Action, home: &Path) -> (u64, Vec<String>) {
    if let Err(why) = allowed(path, home) {
        return (0, vec![format!("{}: {why}", path.display())]);
    }
    let measure = || {
        let one = [path.to_path_buf()];
        size::measure(&one, &AtomicBool::new(false), &AtomicU64::new(0))[0].bytes
    };
    let before = measure();
    let mut errors = Vec::new();
    let is_dir = path.symlink_metadata().is_ok_and(|m| m.is_dir());
    match action {
        Action::Empty if !path.is_symlink() => {
            wipe(path, &mut errors);
        }
        Action::Trash => {
            if let Err(e) = trash(path) {
                errors.push(e);
            }
        }
        _ => {
            if is_dir {
                wipe(path, &mut errors);
            }
            delete(path, &mut errors);
        }
    }
    // Reading everything again is only needed when something stayed.
    let left = if errors.is_empty() && action != &Action::Trash {
        0
    } else {
        measure()
    };
    (before.saturating_sub(left), errors)
}

/// Empties a folder with many hands: its folders, and the folders in those,
/// are shared out. `delete` never follows links, and neither does this.
fn wipe(path: &Path, errors: &mut Vec<String>) {
    let read = |p: &Path| -> Vec<(PathBuf, bool)> {
        let list = std::fs::read_dir(p).into_iter().flatten().flatten();
        list.map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir())))
            .collect()
    };
    let mut small = Vec::new();
    let top = read(path);
    for (p, is_dir) in &top {
        if *is_dir {
            small.extend(read(p).into_iter().map(|c| c.0));
        }
    }
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let share = |list: &[PathBuf]| {
        next.store(0, Relaxed);
        std::thread::scope(|s| {
            for _ in 0..HANDS.min(list.len()) {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some(p) = list.get(next.fetch_add(1, Relaxed)) {
                        delete(p, &mut mine);
                    }
                    failed.lock().unwrap().append(&mut mine);
                });
            }
        });
    };
    share(&small);
    // What refused is tried once more here and reported once.
    failed.lock().unwrap().clear();
    share(&top.into_iter().map(|t| t.0).collect::<Vec<_>>());
    errors.append(&mut failed.lock().unwrap());
}

/// More than this only makes them wait for the disk.
const HANDS: usize = 8;

/// `remove_dir_all` does not follow links. If one file refuses, the rest of
/// the folder is still removed.
fn delete(path: &Path, errors: &mut Vec<String>) {
    let is_dir = path.symlink_metadata().is_ok_and(|m| m.is_dir());
    let result = if is_dir {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    let Err(e) = result else { return };
    if e.kind() == std::io::ErrorKind::NotFound {
        return;
    }
    if is_dir {
        let children: Vec<PathBuf> = std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|c| c.path())
            .collect();
        if !children.is_empty() {
            for c in children {
                delete(&c, errors);
            }
            let _ = std::fs::remove_dir(path);
            return;
        }
    }
    errors.push(format!("{}: {e}", path.display()));
}

pub fn trash(path: &Path) -> Result<(), String> {
    allowed(path, &home())?;
    crate::mac::trash(path).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    /// cargo test --release speed -- --ignored --nocapture
    #[test]
    #[ignore = "takes a while"]
    fn speed() {
        for many in [false, true] {
            let t = TestDir::new("speed");
            let root = t.path("node_modules");
            for a in 0..600 {
                for b in 0..6 {
                    let d = root.join(format!("p{a}/lib{b}"));
                    std::fs::create_dir_all(&d).unwrap();
                    for c in 0..12 {
                        std::fs::write(d.join(format!("{c}.js")), [1; 900]).unwrap();
                    }
                }
            }
            let start = std::time::Instant::now();
            let mut errors = Vec::new();
            if many {
                wipe(&root, &mut errors);
            }
            delete(&root, &mut errors);
            println!("many hands {many}: {:.2?} {errors:?}", start.elapsed());
            assert!(!root.exists());
        }
    }

    #[test]
    fn many_hands_never_follow_links() {
        let t = TestDir::new("wipe");
        t.file("keep/me", 5);
        t.file("junk/a/b/c/x", 5);
        t.file("junk/top", 5);
        let link = |at: &str| std::os::unix::fs::symlink(t.path("keep"), t.path(at)).unwrap();
        for at in ["junk/one", "junk/a/two", "junk/a/b/three"] {
            link(at);
        }
        let mut errors = Vec::new();
        wipe(&t.path("junk"), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(std::fs::read_dir(t.path("junk")).unwrap().count(), 0);
        assert!(t.path("keep/me").exists());
    }

    #[test]
    fn protects_what_matters() {
        let t = TestDir::new("guard");
        for d in [
            "Library/Caches/app",
            "Library/Keychains/x",
            ".ssh",
            "Documents/work",
            "real/inner",
        ] {
            std::fs::create_dir_all(t.path(d)).unwrap();
        }
        std::os::unix::fs::symlink(t.path("real"), t.path("link")).unwrap();
        let home = t.path("").components().collect::<PathBuf>();
        let ok = |p: &str| allowed(&home.join(p), &home).is_ok();
        assert!(ok("Library/Caches/app"));
        assert!(ok("Documents/work"));
        for bad in [
            "Library",
            "Library/Caches",
            "Documents",
            ".ssh",
            ".ssh/id",
            "Library/Keychains/x",
            "link/inner",
            "a/../Library",
        ] {
            assert!(!ok(bad), "{bad} must be refused");
        }
        assert!(allowed(&home, &home).is_err());
        for bad in [
            "/",
            "/System",
            "/usr/bin",
            "/Volumes/Disk",
            "/Applications",
            "/Library/Caches",
            "/etc/hosts",
            "relative",
        ] {
            assert!(
                allowed(Path::new(bad), &home).is_err(),
                "{bad} must be refused"
            );
        }
    }

    #[test]
    fn deletes_only_what_can_be_made_again() {
        let t = TestDir::new("again");
        let home = t.path("").components().collect::<PathBuf>();
        t.file("code/app/package.json", 5);
        t.file("code/app/node_modules/x.js", 5);
        t.file("code/plain/node_modules/x.js", 5);
        t.file("code/app/src/main.js", 5);
        let ok = |p: &str| rebuildable(&home.join(p), &home);
        for good in [
            "code/app/node_modules",
            "Library/Caches/some.app",
            "Library/Logs/x",
            ".npm/_cacache",
            "Library/Application Support/App/GPUCache",
            "Library/Containers/app/Data/Library/Caches",
        ] {
            assert!(ok(good), "{good} can go");
        }
        for bad in [
            "code/app",
            "code/app/src",
            "code/plain/node_modules",
            "Documents/work",
            "Library/Caches",
            "Library/Application Support/App",
            "Library/Application Support/App/Local Storage",
            "Library/Containers/app/Data/Documents",
            ".cargo/bin",
            ".gradle",
        ] {
            assert!(!ok(bad), "{bad} must stay");
        }
    }

    #[test]
    fn empties_a_cache_without_touching_link_targets() {
        let t = TestDir::new("empty");
        let home = t.path("").components().collect::<PathBuf>();
        t.file("Library/Caches/app/a.bin", 200_000);
        t.file("Library/Caches/app/sub/b.bin", 100_000);
        let precious = t.file("Documents/keep.txt", 10);
        std::os::unix::fs::symlink(t.path("Documents"), t.path("Library/Caches/app/docs")).unwrap();
        let cache = home.join("Library/Caches/app");
        let (freed, errors) = remove_path(&cache, &Action::Empty, &home);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(freed >= 300_000);
        assert!(cache.is_dir() && std::fs::read_dir(&cache).unwrap().next().is_none());
        assert!(precious.is_file());
        assert_eq!(
            remove_path(&home.join("Library"), &Action::Delete, &home).0,
            0
        );
        assert!(home.join("Library").is_dir());
    }
}
