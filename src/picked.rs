//! Things picked by hand in Space Map. Nobody knows what they are, so they can
//! only ever go to the Trash, and can be put back.

use crate::junk::{Action, Item};
use crate::{clean, clutter, guard, home, mac, map, procs, size};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Mutex;

/// Places other programs reach through a link: where the link is, and where it leads.
pub struct Links(Vec<(PathBuf, PathBuf)>);

pub fn links() -> Links {
    let h = home();
    let places = [
        h.clone(),
        h.join("Library"),
        h.join("Library/Application Support"),
        h.join("Library/Caches"),
        h.join("Library/Developer"),
        h.join("Library/Containers"),
        h.join(".cache"),
        h.join("Applications"),
        "/Applications".into(),
    ];
    let mut all = links_in(&places);
    // A disk image that is open right now holds a whole disk in use.
    let out = std::process::Command::new("/usr/bin/hdiutil")
        .arg("info")
        .output();
    let text = out.map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    all.0.extend(
        images(&text).filter_map(|p| Some(("/An open disk".into(), p.canonicalize().ok()?))),
    );
    all
}

/// The files behind open disk images, from `hdiutil info`.
fn images(text: &str) -> impl Iterator<Item = &Path> {
    text.lines()
        .filter(|l| l.starts_with("image-path"))
        .filter_map(|l| Some(Path::new(l.split_once(':')?.1.trim())))
}

fn links_in(places: &[PathBuf]) -> Links {
    let all = places
        .iter()
        .filter_map(|p| std::fs::read_dir(p).ok())
        .flat_map(|d| d.flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
        .filter_map(|e| Some((e.path(), e.path().canonicalize().ok()?)));
    Links(all.collect())
}

/// Where apps on this Mac keep their data through a link, outside the home Library.
pub fn linked_data() -> Vec<PathBuf> {
    let h = home();
    let apps_place = |l: &Path| {
        l.strip_prefix(&h).is_ok_and(|r| {
            r.starts_with("Library") || r.as_os_str().as_encoded_bytes().first() == Some(&b'.')
        })
    };
    let all = links().0.into_iter().filter(|(l, _)| apps_place(l));
    all.map(|(_, to)| to).collect()
}

/// Why this may never be removed by hand, if there is a reason.
pub fn locked(path: &Path, links: &Links) -> Option<String> {
    locked_at(path, links, &home())
}

fn locked_at(path: &Path, links: &Links, home: &Path) -> Option<String> {
    if path
        .components()
        .any(|c| c.as_os_str() == ".Trash" || c.as_os_str() == ".Trashes")
    {
        return Some("already in the Trash".into());
    }
    if let Err(why) = clean::allowed(path, home) {
        return Some(why);
    }
    if let Some(why) = crate::whatsapp::problem(path) {
        return Some(why);
    }
    // macOS keeps its own hidden folders at the top of every disk.
    let at_top = path.parent().and_then(Path::parent) == Some(Path::new("/Volumes"));
    if at_top
        && path
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes()[0] == b'.')
    {
        return Some("macOS needs it on this disk".into());
    }
    if std::env::current_exe().is_ok_and(|me| me.starts_with(path)) {
        return Some("MojoClean itself is in here".into());
    }
    for (link, to) in &links.0 {
        // An app kept on another disk may go; the link to it is offered with it.
        let own = to == path && path.extension().is_some_and(|e| e == "app");
        if to.starts_with(path) && !own {
            let name = link.file_name().unwrap_or_default().to_string_lossy();
            return Some(format!("{name} on this Mac leads in here"));
        }
        // Inside a linked folder the rules of the link's own place count.
        if let Ok(rest) = path.strip_prefix(to) {
            let as_seen = link.join(rest);
            if clean::protected(&as_seen, home) {
                return Some("a protected folder".into());
            }
        }
    }
    None
}

/// Everything known about one pick, for the last look before it goes.
pub struct Check {
    pub path: PathBuf,
    pub bytes: u64,
    pub refuse: Option<String>,
    pub note: Option<String>,
}

pub fn check(paths: &[PathBuf]) -> Vec<Check> {
    let (links, running) = (links(), procs::running());
    paths
        .iter()
        .map(|path| {
            // Space Map knows many sizes already; anything else is measured now.
            let there = path.symlink_metadata().is_ok();
            let bytes = map::size_of(path).or_else(|| {
                let all = [path.clone()];
                let s = size::measure(&all, &AtomicBool::new(false), &AtomicU64::new(0));
                there.then(|| s[0].bytes)
            });
            let refuse = if !there {
                Some("no longer there".into())
            } else if bytes.is_none() {
                Some("not in the map, read it again".into())
            } else {
                locked(path, &links)
                    .or_else(|| {
                        running
                            .inside(path)
                            .then(|| "a running program is using it".into())
                    })
                    .or_else(|| clutter::copy_problem(path, paths))
            };
            let project = path.join(".git").exists();
            let inside = !project && guard::repo_of(path).is_some();
            let note = if project {
                Some("A code project with its history.")
            } else if inside && !guard::is_build_folder(path) {
                Some("Part of a code project.")
            } else if path.extension().is_some_and(|e| e == "app") {
                Some("An app.")
            } else {
                None
            };
            Check {
                path: path.clone(),
                bytes: bytes.unwrap_or(0),
                refuse,
                note: note.map(Into::into),
            }
        })
        .collect()
}

/// Where the last things went, so they can be put back.
static LAST: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

pub struct Done {
    pub bytes: u64,
    pub gone: Vec<PathBuf>,
    pub errors: Vec<String>,
}

pub fn trash(paths: &[PathBuf], tell: impl Fn(usize, &str)) -> Done {
    let mut done = Done {
        bytes: 0,
        gone: Vec::new(),
        errors: Vec::new(),
    };
    let mut last = Vec::new();
    for (n, c) in check(paths).into_iter().enumerate() {
        let name = crate::junk::name_of(&c.path);
        tell(n, &name);
        // A folder picked together with something inside it is already gone.
        if done.gone.iter().any(|g| c.path.starts_with(g)) {
            continue;
        }
        let result = match c.refuse {
            Some(why) => Err(why),
            None => mac::trash(&c.path),
        };
        let errors: Vec<String> = result.as_ref().err().cloned().into_iter().collect();
        let item = Item::by_hand(name.clone(), c.path.clone(), Action::Trash);
        clean::write_down(&item, if errors.is_empty() { c.bytes } else { 0 }, &errors);
        match result {
            Ok(to) => {
                done.bytes += c.bytes;
                map::changed(&c.path);
                last.push((c.path.clone(), to));
                done.gone.push(c.path);
            }
            Err(why) => done.errors.push(format!("{name}: {why}")),
        }
    }
    *LAST.lock().unwrap() = last;
    done
}

/// Puts the last things back where they were. Never replaces anything.
pub fn put_back() -> (usize, Vec<String>) {
    let mut errors = Vec::new();
    let mut back = 0;
    for (from, to) in std::mem::take(&mut *LAST.lock().unwrap()) {
        let name = crate::junk::name_of(&from);
        if from.symlink_metadata().is_ok() {
            errors.push(format!("{name}: something else is there now"));
        } else if let Err(e) = std::fs::rename(&to, &from) {
            errors.push(format!("{name}: {e}. It is still in the Trash"));
        } else {
            back += 1;
            map::changed(&from);
        }
    }
    (back, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn locks_what_other_programs_need() {
        let t = TestDir::new("picked");
        let home = t.path("home");
        t.file("home/Library/Caches/x", 1);
        t.file("home/Documents/old/a", 1);
        t.file("home/.ssh/id", 1);
        t.file("home/store/npm/pack", 1);
        t.file("home/store/ssh/config", 1);
        t.file("home/.Trash/x", 1);
        std::os::unix::fs::symlink(t.path("home/store/npm"), t.path("home/.npm")).unwrap();
        std::os::unix::fs::symlink(t.path("home/store/ssh"), t.path("home/.aws")).unwrap();
        let links = links_in(std::slice::from_ref(&home));
        let lock = |p: &str| locked_at(&home.join(p), &links, &home);
        assert_eq!(lock("Documents/old"), None);
        assert_eq!(lock("store/npm/pack"), None);
        for bad in [
            "",
            "Library",
            "Documents",
            ".ssh",
            "store",
            "store/npm",
            "store/ssh/config",
            ".Trash/x",
        ] {
            assert!(lock(bad).is_some(), "{bad} must be locked");
        }
        let top = locked_at(Path::new("/Volumes/SSD/.fseventsd"), &links, &home);
        assert!(top.is_some());
    }

    #[test]
    fn finds_open_disk_images() {
        let t = "image-path      : /Volumes/A b/x.dmg\nimage-alias : /y\n";
        assert_eq!(
            images(t).collect::<Vec<_>>(),
            [Path::new("/Volumes/A b/x.dmg")]
        );
    }
}
