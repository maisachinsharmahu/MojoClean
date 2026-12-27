//! Removes items a scan found. Every path passes `allowed` first, whatever the
//! caller says.

use crate::home;
use crate::junk::{Action, Item};
use crate::size;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64};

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

fn allowed(path: &Path, home: &Path) -> Result<(), String> {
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
    if let Ok(rest) = path.strip_prefix(home) {
        let rest = rest.to_string_lossy();
        let secret = [
            "Library/Keychains",
            "Library/Mobile Documents",
            ".ssh",
            ".gnupg",
            ".aws",
        ]
        .iter()
        .any(|s| Path::new(&*rest).starts_with(s));
        return if KEEP.contains(&&*rest) || secret {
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

/// Returns the bytes really freed, and what could not be removed.
pub fn remove(item: &Item) -> (u64, Vec<String>) {
    // An app may have been opened since the scan.
    let running = crate::procs::running();
    let open = !item.app.is_empty() && running.has(&item.app);
    if open || running.uses(&item.path) {
        return (0, vec![format!("{}: in use, close it first", item.name)]);
    }
    match &item.action {
        Action::SimRuntime(id) => simctl(&["runtime", "delete", id], item),
        Action::SimDevice(id) => simctl(&["delete", id], item),
        _ => remove_path(&item.path, &item.action, &home()),
    }
}

fn simctl(args: &[&str], item: &Item) -> (u64, Vec<String>) {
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
    match action {
        Action::Empty if !path.is_symlink() => {
            for child in std::fs::read_dir(path).into_iter().flatten().flatten() {
                delete(&child.path(), &mut errors);
            }
        }
        Action::Trash => {
            if let Err(e) = trash(path) {
                errors.push(e);
            }
        }
        _ => delete(path, &mut errors),
    }
    (before.saturating_sub(measure()), errors)
}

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
    crate::mac::trash(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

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
