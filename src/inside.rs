//! A look into an archive or a folder without unpacking anything. Zip files
//! keep a list of their contents at the end, so even a huge one opens at once.
//! For other kinds macOS' own `bsdtar` reads the list.

use crate::junk::name_of;
use crate::size;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One file or folder inside an archive. Folders end with a slash.
#[derive(Debug, PartialEq)]
struct Entry {
    path: String,
    bytes: u64,
}

struct List {
    entries: Vec<Entry>,
    secret: bool,
}

/// Rows sent to the page for one level.
const SHOWN: usize = 400;
/// A list longer than this is no honest archive.
const LONGEST: u64 = 1 << 30;

type Stamp = (PathBuf, u64, i64);
/// The archive that is open in the tree, so its next folder needs no reading.
static LAST: Mutex<Option<(Stamp, Arc<List>)>> = Mutex::new(None);

/// What lies directly in `within`, a folder of the archive or folder `path`.
pub fn look(path: &Path, within: &str) -> Value {
    if path.is_dir() {
        return folder(&path.join(within));
    }
    match list(path) {
        Ok(l) => level(&l, within),
        Err(e) => json!({"error": e}),
    }
}

fn list(path: &Path) -> Result<Arc<List>, String> {
    let file = File::open(path).map_err(|_| "macOS does not allow a look inside.")?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let stamp = (path.to_path_buf(), meta.len(), meta.mtime());
    if let Some((s, l)) = LAST.lock().unwrap().as_ref() {
        if *s == stamp {
            return Ok(l.clone());
        }
    }
    let l = match zip(&file, meta.len()) {
        Some(l) => l,
        None => other(path, Duration::from_secs(40))?,
    };
    let l = Arc::new(l);
    *LAST.lock().unwrap() = Some((stamp, l.clone()));
    Ok(l)
}

fn folder(path: &Path) -> Value {
    let Ok(read) = std::fs::read_dir(path) else {
        return json!({"error": "macOS does not allow a look inside."});
    };
    let paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    let sizes = size::measure(&paths, &AtomicBool::new(false), &AtomicU64::new(0));
    let rows = paths.iter().zip(sizes).map(|(p, s)| {
        let real = p.is_dir() && !p.is_symlink();
        (name_of(p), real, s.bytes, s.files)
    });
    answer(rows.collect(), false)
}

fn level(l: &List, within: &str) -> Value {
    let mut rows: HashMap<&str, (bool, u64, u64)> = HashMap::new();
    for e in &l.entries {
        let Some(rest) = e.path.strip_prefix(within) else {
            continue;
        };
        let (name, below) = match rest.split_once('/') {
            Some((name, _)) => (name, true),
            None => (rest, false),
        };
        if name.is_empty() {
            continue;
        }
        let r = rows.entry(name).or_default();
        r.0 |= below;
        r.1 += e.bytes;
        r.2 += u64::from(!e.path.ends_with('/'));
    }
    let rows = rows
        .into_iter()
        .map(|(n, (folder, bytes, files))| (n.to_string(), folder, bytes, files));
    answer(rows.collect(), l.secret)
}

fn answer(mut rows: Vec<(String, bool, u64, u64)>, secret: bool) -> Value {
    rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let more = rows.len().saturating_sub(SHOWN);
    let bytes: u64 = rows.iter().map(|r| r.2).sum();
    let files: u64 = rows.iter().map(|r| r.3).sum();
    rows.truncate(SHOWN);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(name, folder, bytes, files)| {
            json!({"name": name, "folder": folder, "bytes": bytes, "files": files})
        })
        .collect();
    json!({"items": items, "more": more, "bytes": bytes, "files": files, "secret": secret})
}

fn number(b: &[u8], at: usize, size: usize) -> Option<u64> {
    let b = b.get(at..at + size)?;
    Some(b.iter().rev().fold(0, |n, x| n << 8 | u64::from(*x)))
}

/// Reads the list at the end of a zip file. `None` when it is not a whole zip.
fn zip(file: &File, len: u64) -> Option<List> {
    // The last record may be followed by a comment of up to 64 KB.
    let from = len.saturating_sub(65_557);
    let mut tail = vec![0; (len - from) as usize];
    file.read_exact_at(&mut tail, from).ok()?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (mut size, mut start) = (number(&tail, end + 12, 4)?, number(&tail, end + 16, 4)?);
    let mut close = from + end as u64;
    // Files over 4 GB keep their real numbers in a second, larger record.
    let locator = end
        .checked_sub(20)
        .filter(|&l| tail[l..].starts_with(b"PK\x06\x07"));
    if let Some(at) = locator.and_then(|l| number(&tail, l + 8, 8)) {
        let mut big = [0; 56];
        file.read_exact_at(&mut big, at).ok()?;
        if !big.starts_with(b"PK\x06\x06") {
            return None;
        }
        (size, start, close) = (number(&big, 40, 8)?, number(&big, 48, 8)?, at);
    }
    if size > LONGEST || size > close {
        return None;
    }
    // Something may be glued in front of the zip, which moves everything.
    let start = if start + size == close {
        start
    } else {
        close - size
    };
    let mut all = vec![0; size as usize];
    file.read_exact_at(&mut all, start).ok()?;
    let (mut entries, mut secret, mut at) = (Vec::new(), false, 0);
    while all.get(at..at + 4) == Some(b"PK\x01\x02") {
        let n = |o, s| number(&all, at + o, s);
        let (flags, mut bytes) = (n(8, 2)?, n(24, 4)?);
        let (name, extra, note) = (n(28, 2)? as usize, n(30, 2)? as usize, n(32, 2)? as usize);
        let raw = all.get(at + 46..at + 46 + name)?;
        if bytes == 0xffff_ffff {
            let mut x = at + 46 + name;
            let stop = x + extra;
            while x + 4 <= stop {
                let (kind, long) = (number(&all, x, 2)?, number(&all, x + 2, 2)? as usize);
                if kind == 1 && long >= 8 {
                    bytes = number(&all, x + 4, 8)?;
                }
                x += 4 + long;
            }
        }
        secret |= flags & 1 == 1;
        entries.push(Entry {
            path: tidy(&String::from_utf8_lossy(raw).replace('\\', "/")),
            bytes,
        });
        at += 46 + name + extra + note;
    }
    (at == all.len() || !entries.is_empty()).then_some(List { entries, secret })
}

/// "./a", "/a" and "a" are the same place.
fn tidy(path: &str) -> String {
    let mut p = path;
    while let Some(rest) = p.strip_prefix("./").or_else(|| p.strip_prefix('/')) {
        p = rest;
    }
    p.into()
}

/// rar, 7z, tar and disc images. Packed tar files must be read to their end,
/// so a very large one is given up after `patience`.
fn other(path: &Path, patience: Duration) -> Result<List, String> {
    let mut tar = Command::new("/usr/bin/bsdtar")
        .arg("-tvf")
        .arg(path)
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = tar.stdout.take().unwrap().take(LONGEST);
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.read_to_end(&mut text);
        text
    });
    let start = std::time::Instant::now();
    while !reader.is_finished() && start.elapsed() < patience {
        std::thread::sleep(Duration::from_millis(15));
    }
    let late = !reader.is_finished();
    let _ = tar.kill();
    let _ = tar.wait();
    let text = reader.join().unwrap_or_default();
    let entries: Vec<Entry> = String::from_utf8_lossy(&text)
        .lines()
        .filter_map(row)
        .collect();
    if late {
        Err("This one is too large to look into quickly.".into())
    } else if entries.is_empty() {
        Err("Its list could not be read. It may be damaged or locked.".into())
    } else {
        Ok(List {
            entries,
            secret: false,
        })
    }
}

/// `-rw-r--r--  0 maya staff  120 Dec 28 14:02 photos/lake.jpg`
fn row(line: &str) -> Option<Entry> {
    let mut rest = line;
    let mut words = [""; 8];
    for w in &mut words {
        rest = rest.trim_start();
        let cut = rest.find(' ')?;
        (*w, rest) = rest.split_at(cut);
    }
    let name = rest.strip_prefix(' ')?;
    let folder = line.starts_with('d');
    let name = if line.starts_with('l') {
        name.split(" -> ").next()?
    } else {
        name
    };
    let mut path = tidy(name);
    if folder && !path.ends_with('/') {
        path.push('/');
    }
    Some(Entry {
        path,
        bytes: if folder { 0 } else { words[4].parse().ok()? },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn run(t: &TestDir, program: &str, args: &[&str]) {
        let done = Command::new(program)
            .args(args)
            .current_dir(t.path(""))
            .stdout(Stdio::null())
            .status();
        assert!(done.unwrap().success(), "{program}");
    }

    fn names(v: &Value) -> Vec<String> {
        let items = v["items"].as_array().into_iter().flatten();
        items
            .map(|i| {
                format!(
                    "{} {} {}",
                    i["name"].as_str().unwrap(),
                    i["bytes"],
                    i["files"]
                )
            })
            .collect()
    }

    fn sample(name: &str) -> TestDir {
        let t = TestDir::new(name);
        t.file("trip/photos/lake one.jpg", 9000);
        t.file("trip/photos/पहाड़.jpg", 4000);
        t.file("trip/notes.txt", 50);
        t.file("readme.md", 10);
        t
    }

    #[test]
    fn every_kind_opens_as_the_same_tree() {
        let t = sample("inside");
        let parts = ["trip", "readme.md"];
        run(&t, "/usr/bin/zip", &["-qr", "a.zip", parts[0], parts[1]]);
        for (kind, flags) in [("tar", "-cf"), ("tgz", "-czf"), ("7z", "-acf")] {
            let name = format!("a.{kind}");
            run(&t, "/usr/bin/bsdtar", &[flags, &name, parts[0], parts[1]]);
        }
        for kind in ["zip", "tar", "tgz", "7z"] {
            let file = t.path(&format!("a.{kind}"));
            assert_eq!(
                names(&look(&file, "")),
                ["trip 13050 3", "readme.md 10 1"],
                "{kind}"
            );
            assert_eq!(
                names(&look(&file, "trip/")),
                ["photos 13000 2", "notes.txt 50 1"]
            );
            let photos = names(&look(&file, "trip/photos/"));
            assert_eq!(photos[0], "lake one.jpg 9000 1", "{kind}");
            // macOS may keep the letters taken apart or put together.
            assert!(
                photos[1].ends_with(".jpg 4000 1") && photos[1].starts_with('प'),
                "{kind}"
            );
        }
    }

    #[test]
    fn folders_open_too_and_nothing_changes() {
        let t = sample("inside-folder");
        let v = look(&t.path(""), "trip/");
        assert_eq!(v["items"][0]["name"], "photos");
        assert_eq!(v["items"][0]["folder"], true);
        assert_eq!(v["files"], 3);
        assert_eq!(look(&t.path(""), "")["items"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn broken_and_glued_files() {
        let t = sample("inside-broken");
        run(&t, "/usr/bin/zip", &["-qr", "a.zip", "trip"]);
        let whole = std::fs::read(t.path("a.zip")).unwrap();
        // A program in front, as self-opening archives have.
        std::fs::write(t.path("b.exe"), [&vec![1; 777][..], &whole].concat()).unwrap();
        assert_eq!(names(&look(&t.path("b.exe"), "")), ["trip 13050 3"]);
        // Cut short or full of nonsense: a clear answer, never a crash.
        std::fs::write(t.path("c.zip"), &whole[whole.len() - 200..]).unwrap();
        std::fs::write(t.path("d.zip"), [7; 40]).unwrap();
        std::fs::write(t.path("e.zip"), []).unwrap();
        for f in ["c.zip", "d.zip", "e.zip"] {
            assert!(look(&t.path(f), "")["error"].is_string(), "{f}");
        }
        for cut in 0..whole.len() {
            let mut bad = whole.clone();
            bad[cut] ^= 0xff;
            std::fs::write(t.path("f.zip"), &bad).unwrap();
            let f = File::open(t.path("f.zip")).unwrap();
            zip(&f, bad.len() as u64);
        }
    }

    /// Sizes over 4 GB live in the second record.
    #[test]
    fn huge_files_have_their_real_size() {
        let t = TestDir::new("inside-huge");
        let name = b"film.mov";
        let mut b = b"PK\x01\x02".to_vec();
        b.extend([0; 20]);
        b.extend(u32::MAX.to_le_bytes());
        b.extend((name.len() as u16).to_le_bytes());
        b.extend(12u16.to_le_bytes());
        b.extend([0; 14]);
        b.extend(name);
        b.extend(1u16.to_le_bytes());
        b.extend(8u16.to_le_bytes());
        b.extend(7_000_000_000u64.to_le_bytes());
        let size = b.len() as u64;
        b.extend(b"PK\x06\x06");
        b.extend([0; 36]);
        b.extend(size.to_le_bytes());
        b.extend(0u64.to_le_bytes());
        b.extend(b"PK\x06\x07");
        b.extend([0; 4]);
        b.extend(size.to_le_bytes());
        b.extend([0; 4]);
        b.extend(b"PK\x05\x06");
        b.extend([0xff; 16]);
        b.extend([0; 2]);
        std::fs::write(t.path("h.zip"), &b).unwrap();
        assert_eq!(
            names(&look(&t.path("h.zip"), "")),
            ["film.mov 7000000000 1"]
        );
    }
}
