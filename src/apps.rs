//! Applications: every app with the files it left in the Library, and what
//! deleted apps forgot to take with them.

use crate::{clean, home, procs, size};
use objc2::rc::autoreleasepool;
use objc2_foundation::{ns_string, NSBundle, NSString};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64};

struct App {
    path: PathBuf,
    name: String,
    id: String,
    version: String,
    /// The link in Applications, when the app itself is somewhere else.
    link: Option<PathBuf>,
}

/// Where apps keep things in the home Library. Settings files are left alone:
/// they are tiny, and removing them never frees anything.
const PLACES: [&str; 9] = [
    "Application Support",
    "Caches",
    "Containers",
    "Group Containers",
    "Application Scripts",
    "HTTPStorages",
    "WebKit",
    "Saved Application State",
    "Logs",
];

/// Every app on this Mac that is not part of macOS.
pub fn places() -> Vec<PathBuf> {
    installed().into_iter().map(|a| a.path).collect()
}

fn installed() -> Vec<App> {
    let mut places = vec![PathBuf::from("/Applications"), home().join("Applications")];
    for d in procs::drives().iter().filter(|d| d.mount != "/") {
        places.push(Path::new(&d.mount).join("Applications"));
    }
    let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
    let mut found = Vec::new();
    for place in places {
        for p in list(&place) {
            if is_app(&p) {
                found.push(p);
            } else if p.is_dir() && !p.is_symlink() {
                found.extend(list(&p).into_iter().filter(|p| is_app(p)));
            }
        }
    }
    found
        .into_iter()
        // Apps kept on another disk have a link here. Apple's own live on the
        // sealed system disk.
        .filter_map(|p| {
            let link = p.is_symlink().then(|| p.clone());
            Some((
                if link.is_some() {
                    p.canonicalize().ok()?
                } else {
                    p
                },
                link,
            ))
        })
        .filter(|(p, _)| !p.starts_with("/System"))
        .filter_map(|(path, link)| {
            let (id, version) = about(&path)?;
            Some(App {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                path,
                id,
                version,
                link,
            })
        })
        .collect()
}

fn list(dir: &Path) -> Vec<PathBuf> {
    let read = std::fs::read_dir(dir).into_iter().flatten().flatten();
    read.map(|e| e.path()).collect()
}

fn about(app: &Path) -> Option<(String, String)> {
    autoreleasepool(|_| {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()))?;
        let id = bundle.bundleIdentifier()?.to_string();
        let version = bundle
            .objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))
            .and_then(|v| v.downcast::<NSString>().ok())
            .map_or(String::new(), |v| v.to_string());
        Some((id, version))
    })
}

/// The app id a Library entry carries in its name, if it has one.
fn id_in(name: &str) -> Option<&str> {
    let name = [".savedState", ".binarycookies", ".plist"]
        .iter()
        .find_map(|e| name.strip_suffix(e))
        .unwrap_or(name);
    let parts: Vec<&str> = name.split('.').collect();
    let plain = |s: &&str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    // group.com.x.y and 6N38VWS5BX.com.x.y name the app after the first dot.
    let team = |s: &str| {
        s.len() == 10
            && s.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    };
    if parts[0] == "group" || team(parts[0]) {
        return id_in(name.split_once('.')?.1);
    }
    let start =
        (2..=4).contains(&parts[0].len()) && parts[0].chars().all(|c| c.is_ascii_lowercase());
    (parts.len() >= 3 && start && parts.iter().all(plain)).then_some(name)
}

/// Does an entry called `name` belong to the app `id`, and to no other known app?
fn belongs(name: &str, id: &str, ids: &HashSet<String>) -> bool {
    let Some(it) = id_in(name) else { return false };
    let under = |id: &str| {
        let (it, id) = (it.to_lowercase(), id.to_lowercase());
        it == id || it.strip_prefix(&id).is_some_and(|r| r.starts_with('.'))
    };
    under(id) && !ids.iter().any(|o| o.len() > id.len() && under(o))
}

/// Ids of every app macOS knows on any disk, wherever it is kept.
fn known_ids(apps: &[App]) -> HashSet<String> {
    let mut ids: HashSet<String> = apps.iter().map(|a| a.id.clone()).collect();
    let query = "kMDItemContentType == 'com.apple.application-bundle'";
    let out = Command::new("/usr/bin/mdfind")
        .args(["-attr", "kMDItemCFBundleIdentifier", query])
        .output();
    let text = out.map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    ids.extend(
        text.lines()
            .filter_map(|l| l.split_once("kMDItemCFBundleIdentifier = "))
            .map(|(_, id)| id.trim().to_string())
            .filter(|id| id != "(null)"),
    );
    ids.extend(crate::mac::running_ids());
    ids
}

/// When each app was last opened, in days, from Spotlight.
fn last_used(apps: &[App]) -> Vec<Option<i64>> {
    if apps.is_empty() {
        return Vec::new();
    }
    let out = Command::new("/usr/bin/mdls")
        .args(["-name", "kMDItemLastUsedDate", "-raw"])
        .args(apps.iter().map(|a| &a.path))
        .output();
    let text = out.map_or(String::new(), |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    let now = crate::junk::now();
    let mut days: Vec<_> = text
        .split('\0')
        .map(|t| Some(((now - seconds(t)?) / 86400).max(0)))
        .collect();
    days.resize(apps.len(), None);
    days
}

/// Reads "2026-12-27 17:57:11 +0000".
fn seconds(t: &str) -> Option<i64> {
    let n: Vec<i64> = t
        .get(..19)?
        .split(['-', ' ', ':'])
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [y, m, d, h, min, s] = n[..] else {
        return None;
    };
    // Days since 1970, counting years from March so that leap days come last.
    let y = if m <= 2 { y - 1 } else { y };
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + day - 719_468;
    Some(days * 86400 + h * 3600 + min * 60 + s)
}

pub fn scan() -> Value {
    let apps = installed();
    let used = last_used(&apps);
    let ids = known_ids(&apps);
    let h = home();
    let entries: Vec<PathBuf> = PLACES
        .iter()
        .flat_map(|p| list(&h.join("Library").join(p)))
        .filter(|p| !p.is_symlink() && clean::allowed(p, &h).is_ok())
        .collect();
    let mut names: HashMap<&str, u32> = HashMap::new();
    for a in &apps {
        *names.entry(&a.name).or_default() += 1;
    }
    let mut taken = HashSet::new();
    // Every app first, then what belongs to it.
    let mut owned: Vec<Vec<usize>> = vec![Vec::new(); apps.len()];
    for (e, path) in entries.iter().enumerate() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let by_name = path.components().any(|c| {
            ["Application Support", "Caches", "Logs"]
                .iter()
                .any(|p| c.as_os_str() == *p)
        });
        let owner = apps.iter().position(|a| {
            belongs(&name, &a.id, &ids) || (by_name && *name == a.name && names[&*a.name] == 1)
        });
        if let Some(a) = owner {
            owned[a].push(e);
            taken.insert(e);
        }
    }
    let vendor = |id: &str| {
        id.to_lowercase()
            .split('.')
            .take(2)
            .collect::<Vec<_>>()
            .join(".")
    };
    let vendors: HashSet<String> = ids.iter().map(|i| vendor(i)).collect();
    let lost: Vec<usize> = (0..entries.len())
        .filter(|e| !taken.contains(e))
        .filter(|&e| {
            let name = entries[e].file_name().unwrap_or_default().to_string_lossy();
            // A maker with any app left here may still need it.
            id_in(&name).is_some_and(|id| {
                !id.to_lowercase().starts_with("com.apple") && !vendors.contains(&vendor(id))
            })
        })
        .collect();

    let roots: Vec<PathBuf> = apps
        .iter()
        .map(|a| a.path.clone())
        .chain(entries.iter().cloned())
        .collect();
    let sizes = size::measure(&roots, &AtomicBool::new(false), &AtomicU64::new(0));
    let entry = |e: usize| {
        let p = &entries[e];
        let place = p.parent().and_then(Path::file_name).unwrap_or_default();
        json!({"path": p, "name": crate::junk::name_of(p), "bytes": sizes[apps.len() + e].bytes,
               "folder": p.is_dir(), "note": place.to_string_lossy()})
    };
    let all: Vec<Value> = apps
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let mut with: Vec<Value> = owned[i].iter().map(|&e| entry(e)).collect();
            if let Some(l) = &a.link {
                with.push(
                    json!({"path": l, "name": crate::junk::name_of(l), "bytes": 0,
                                 "folder": false, "note": "Link in Applications"}),
                );
            }
            let extra: u64 = owned[i].iter().map(|&e| sizes[apps.len() + e].bytes).sum();
            json!({"path": a.path, "name": crate::junk::name_of(&a.path), "title": a.name,
                   "bytes": sizes[i].bytes, "extra": extra, "with": with, "days": used[i],
                   "folder": true, "version": a.version, "id": a.id})
        })
        .collect();
    let mut lost: Vec<Value> = lost
        .into_iter()
        .map(entry)
        .filter(|v| v["bytes"].as_u64() > Some(0))
        .collect();
    lost.sort_by_key(|v| std::cmp::Reverse(v["bytes"].as_u64()));
    json!({"apps": all, "lost": lost})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whose_files_they_are() {
        let ids: HashSet<String> = [
            "com.google.Chrome",
            "com.google.Chrome.canary",
            "net.whatsapp.WhatsApp",
        ]
        .map(String::from)
        .into();
        let of = |n: &str, id: &str| belongs(n, id, &ids);
        assert!(of("com.google.Chrome.savedState", "com.google.Chrome"));
        assert!(of("com.google.Chrome.helper", "com.google.Chrome"));
        assert!(!of("com.google.Chrome.canary", "com.google.Chrome"));
        assert!(!of("com.google.ChromeRemote", "com.google.Chrome"));
        assert!(of(
            "group.net.whatsapp.WhatsApp.shared",
            "net.whatsapp.WhatsApp"
        ));
        assert!(of(
            "57T9237FN3.net.whatsapp.WhatsApp",
            "net.whatsapp.WhatsApp"
        ));
        for no in [
            "Google",
            "node-gyp",
            "pip",
            "My.Notes.Folder",
            "v1.2.3",
            "a.b",
        ] {
            assert_eq!(id_in(no), None, "{no}");
        }
    }

    #[test]
    fn reads_spotlight_dates() {
        assert_eq!(seconds("1970-01-02 00:00:01 +0000"), Some(86401));
        assert_eq!(seconds("2024-02-29 12:00:00 +0000"), Some(1_709_208_000));
        assert_eq!(seconds("(null)"), None);
    }
}
