//! Space Map: remembers the size of every folder on a disk.
//!
//! The first look at a disk has to read all of it, but the result can be used
//! while it grows. Afterwards it is kept in a file, and macOS tells which
//! folders have changed since, so only those are read again.

use crate::{bulk, changes, home, picked};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

const NONE: u32 = u32::MAX;
const MAGIC: &[u8; 8] = b"MOJOMAP1";
/// More changes than this and reading everything again is just as fast.
const MANY: usize = 60_000;

#[derive(Clone, Copy)]
struct Node {
    /// The folder's own number on the disk, so a replaced one is noticed.
    id: u64,
    /// Files directly inside.
    own: u64,
    own_files: u32,
    /// Everything inside, at any depth.
    files: u32,
    bytes: u64,
    parent: u32,
    /// Subfolders sit next to each other.
    kids: u32,
    kid_count: u32,
    /// Folders inside (and this one) still to be read.
    open: u32,
    name: u32,
    name_len: u16,
}

#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
    names: Vec<u8>,
    jobs: Vec<(u32, PathBuf)>,
}

pub struct Map {
    root: PathBuf,
    tree: Mutex<Tree>,
    more: Condvar,
    stop: AtomicBool,
    busy: AtomicBool,
    /// Where in macOS's list of changes this map stands.
    event: AtomicU64,
}

/// What one look into a folder found.
#[derive(Default)]
struct Look {
    bytes: u64,
    files: u32,
    folders: Vec<(Vec<u8>, u64)>,
}

fn look(dir: &Path, buf: &mut Vec<u64>) -> Option<Look> {
    let mut l = Look::default();
    let ok = bulk::read(dir, buf, |e| {
        if !e.is_dir {
            // A file with several names is shared fairly between them.
            l.bytes += e.bytes / u64::from(e.links.max(1));
            l.files += 1;
        } else if !e.is_mount {
            l.folders.push((e.name.as_bytes().to_vec(), e.id));
        }
    });
    (ok || l.files > 0 || !l.folders.is_empty()).then_some(l)
}

impl Tree {
    fn name(&self, i: u32) -> &[u8] {
        let n = &self.nodes[i as usize];
        &self.names[n.name as usize..][..n.name_len as usize]
    }

    fn kids(&self, i: u32) -> std::ops::Range<u32> {
        let n = &self.nodes[i as usize];
        n.kids..n.kids + n.kid_count
    }

    fn push(&mut self, name: &[u8], id: u64, parent: u32) -> u32 {
        let at = self.names.len() as u32;
        self.names.extend_from_slice(name);
        self.nodes.push(Node {
            id,
            own: 0,
            own_files: 0,
            files: 0,
            bytes: 0,
            parent,
            kids: 0,
            kid_count: 0,
            open: 1,
            name: at,
            name_len: name.len() as u16,
        });
        self.nodes.len() as u32 - 1
    }

    /// Adds to a folder and to everything it is in.
    fn climb(&mut self, mut i: u32, bytes: i64, files: i64, open: i64) {
        while i != NONE {
            let n = &mut self.nodes[i as usize];
            n.bytes = n.bytes.saturating_add_signed(bytes);
            n.files = (i64::from(n.files) + files).clamp(0, i64::from(u32::MAX)) as u32;
            n.open = (i64::from(n.open) + open).max(0) as u32;
            i = n.parent;
        }
    }

    /// Takes in what a look found. Folders seen before keep what is known.
    fn take(&mut self, i: u32, path: &Path, l: Look) {
        let old: HashMap<Vec<u8>, u32> = self.kids(i).map(|k| (self.name(k).to_vec(), k)).collect();
        let first = self.nodes.len() as u32;
        let (mut gone_bytes, mut gone_files): (i64, i64) = self
            .kids(i)
            .map(|k| &self.nodes[k as usize])
            .fold((0, 0), |t, n| {
                (t.0 + n.bytes as i64, t.1 + i64::from(n.files))
            });
        let mut new = 0;
        for (name, id) in &l.folders {
            match old.get(name).filter(|&&k| self.nodes[k as usize].id == *id) {
                Some(&k) => {
                    let n = self.nodes[k as usize];
                    let to = self.nodes.len() as u32;
                    self.nodes.push(n);
                    for g in self.kids(to) {
                        self.nodes[g as usize].parent = to;
                    }
                    gone_bytes -= n.bytes as i64;
                    gone_files -= i64::from(n.files);
                }
                None => {
                    let k = self.push(name, *id, i);
                    self.jobs.push((k, path.join(OsStr::from_bytes(name))));
                    new += 1;
                }
            }
        }
        let n = &mut self.nodes[i as usize];
        n.kids = first;
        n.kid_count = l.folders.len() as u32;
        let bytes = l.bytes as i64 - n.own as i64 - gone_bytes;
        let files = i64::from(l.files) - i64::from(n.own_files) - gone_files;
        n.own = l.bytes;
        n.own_files = l.files;
        self.climb(i, bytes, files, new - 1);
    }

    fn find(&self, root: &Path, path: &Path) -> Option<u32> {
        let mut at = 0;
        for part in path.strip_prefix(root).ok()?.iter() {
            at = self.kids(at).find(|&k| self.name(k) == part.as_bytes())?;
        }
        Some(at)
    }

    /// The same tree without folders that are gone.
    fn packed(&self) -> Tree {
        let mut t = Tree::default();
        if self.nodes.is_empty() {
            return t;
        }
        t.names.reserve(self.names.len());
        let copy = |t: &mut Tree, from: u32, parent: u32| {
            let at = t.names.len() as u32;
            t.names.extend_from_slice(self.name(from));
            t.nodes.push(Node {
                parent,
                name: at,
                ..self.nodes[from as usize]
            });
        };
        copy(&mut t, 0, NONE);
        let mut i = 0;
        while i < t.nodes.len() {
            let kids = self.nodes_range(&t.nodes[i]);
            t.nodes[i].kids = t.nodes.len() as u32;
            for k in kids {
                copy(&mut t, k, i as u32);
            }
            i += 1;
        }
        t
    }

    fn nodes_range(&self, n: &Node) -> std::ops::Range<u32> {
        n.kids..n.kids + n.kid_count
    }
}

impl Map {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            tree: Mutex::default(),
            more: Condvar::new(),
            stop: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            event: AtomicU64::new(0),
        }
    }

    fn threads() -> usize {
        let set = std::env::var("MOJO_THREADS").ok();
        set.and_then(|n| n.parse().ok()).unwrap_or(THREADS)
    }

    /// Reads all folders that are waiting.
    fn walk(&self) {
        std::thread::scope(|s| {
            for _ in 0..Self::threads() {
                s.spawn(|| {
                    let mut buf = Vec::new();
                    let mut tree = self.tree.lock().unwrap();
                    loop {
                        if self.stop.load(Relaxed) {
                            self.more.notify_all();
                            return;
                        }
                        if let Some((i, path)) = tree.jobs.pop() {
                            drop(tree);
                            let l = look(&path, &mut buf).unwrap_or_default();
                            tree = self.tree.lock().unwrap();
                            tree.take(i, &path, l);
                            if tree.nodes[0].open == 0 || tree.jobs.len() > 1 {
                                self.more.notify_all();
                            }
                        } else if tree.nodes[0].open == 0 {
                            return;
                        } else {
                            tree = self.more.wait(tree).unwrap();
                        }
                    }
                });
            }
        });
    }

    fn walk_all(&self) {
        self.event.store(changes::now(), Relaxed);
        {
            let mut t = self.tree.lock().unwrap();
            *t = Tree::default();
            let id = self.root.metadata().map_or(0, |m| m.ino());
            t.push(b"", id, NONE);
            t.jobs.push((0, self.root.clone()));
        }
        self.walk();
    }

    /// Looks into one known folder again. New folders in it are left for `walk`.
    fn reread(&self, path: &Path, deep: bool, buf: &mut Vec<u64>) {
        let t = self.tree.lock().unwrap();
        // Folders that are new are read as part of their parent.
        let Some(i) = t.find(&self.root, path) else {
            return;
        };
        if t.nodes[i as usize].open > 0 && t.jobs.iter().any(|j| j.0 == i) {
            return;
        }
        drop(t);
        let Some(l) = look(path, buf) else {
            return;
        };
        let mut t = self.tree.lock().unwrap();
        t.climb(i, 0, 0, 1);
        if deep {
            // macOS lost count in here: forget it and read all of it.
            for k in t.kids(i) {
                t.nodes[k as usize].id = 0;
            }
        }
        t.take(i, path, l);
    }

    /// Reads only what changed. False if that is not possible.
    fn catch_up(&self) -> bool {
        let next = changes::now();
        let Some(changed) = changes::since(&self.root, self.event.load(Relaxed), MANY) else {
            return false;
        };
        let mut buf = Vec::new();
        for (path, deep) in changed {
            self.reread(&path, deep, &mut buf);
        }
        self.walk();
        self.event.store(next, Relaxed);
        true
    }

    fn file(root: &Path) -> PathBuf {
        let name: String = root.to_string_lossy().replace('/', "%");
        home()
            .join("Library/Caches/MojoClean")
            .join(format!("map{name}"))
    }

    fn save(&self) -> std::io::Result<()> {
        let file = Self::file(&self.root);
        std::fs::create_dir_all(file.parent().unwrap())?;
        let part = file.with_extension("part");
        let mut t = self.tree.lock().unwrap();
        let packed = t.packed();
        *t = packed;
        let disk = changes::disk(&self.root);
        let mut out = std::io::BufWriter::with_capacity(
            1 << 20,
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&part)?,
        );
        out.write_all(MAGIC)?;
        out.write_all(&self.event.load(Relaxed).to_le_bytes())?;
        out.write_all(&(disk.len() as u32).to_le_bytes())?;
        out.write_all(disk.as_bytes())?;
        out.write_all(&(t.nodes.len() as u32).to_le_bytes())?;
        for (i, n) in t.nodes.iter().enumerate() {
            out.write_all(&n.id.to_le_bytes())?;
            out.write_all(&n.own.to_le_bytes())?;
            out.write_all(&n.own_files.to_le_bytes())?;
            out.write_all(&n.kid_count.to_le_bytes())?;
            out.write_all(&n.name_len.to_le_bytes())?;
            out.write_all(t.name(i as u32))?;
        }
        out.into_inner()?.sync_all()?;
        std::fs::rename(part, file)
    }

    /// Any doubt about the file means there is none.
    fn load(root: &Path) -> Option<Self> {
        let mut data = Vec::new();
        std::fs::File::open(Self::file(root))
            .ok()?
            .read_to_end(&mut data)
            .ok()?;
        let mut rest = &data[..];
        let mut take = |n: usize| {
            let (a, b) = rest.split_at_checked(n)?;
            rest = b;
            Some(a)
        };
        let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let u64_of = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        if take(8)? != MAGIC {
            return None;
        }
        let event = u64_of(take(8)?);
        let len = u32_of(take(4)?) as usize;
        if take(len)? != changes::disk(root).as_bytes() {
            return None;
        }
        let count = u32_of(take(4)?) as usize;
        let mut t = Tree::default();
        t.nodes.reserve_exact(count.min(data.len() / 26));
        let mut next = 1u32;
        for _ in 0..count {
            let b = take(26)?;
            let name_len = u16::from_le_bytes(b[24..].try_into().unwrap());
            let (own, own_files, kid_count) =
                (u64_of(&b[8..16]), u32_of(&b[16..20]), u32_of(&b[20..24]));
            let name = t.names.len() as u32;
            t.names.extend_from_slice(take(name_len as usize)?);
            t.nodes.push(Node {
                id: u64_of(&b[..8]),
                own,
                own_files,
                files: own_files,
                bytes: own,
                parent: NONE,
                kids: next,
                kid_count,
                open: 0,
                name,
                name_len,
            });
            next = next.checked_add(kid_count)?;
        }
        if next as usize != count || count == 0 {
            return None;
        }
        // Subfolders always come later, so their totals are ready first.
        for i in (0..count).rev() {
            let (mut bytes, mut files) = (0, 0);
            for k in t.kids(i as u32) {
                if k as usize <= i {
                    return None;
                }
                let n = &mut t.nodes[k as usize];
                n.parent = i as u32;
                bytes += n.bytes;
                files += n.files;
            }
            t.nodes[i].bytes += bytes;
            t.nodes[i].files += files;
        }
        let map = Self::new(root.to_path_buf());
        map.event.store(event, Relaxed);
        *map.tree.lock().unwrap() = t;
        Some(map)
    }

    /// One folder as the page shows it, biggest first.
    fn show(&self, path: &Path) -> Value {
        let mut rows: Vec<(Vec<u8>, u64, u32, bool, bool)> = Vec::new();
        let _ = bulk::read(path, &mut Vec::new(), |e| {
            if !e.is_dir && e.bytes > 0 {
                let bytes = e.bytes / u64::from(e.links.max(1));
                rows.push((e.name.as_bytes().to_vec(), bytes, 1, false, false));
            }
        });
        let t = self.tree.lock().unwrap();
        let known = (!t.nodes.is_empty())
            .then(|| t.find(&self.root, path))
            .flatten();
        let all = t.nodes.first();
        let (seen, files, reading) = all.map_or((0, 0, true), |n| (n.bytes, n.files, n.open > 0));
        if let Some(i) = known {
            for k in t.kids(i) {
                let n = &t.nodes[k as usize];
                if n.bytes > 0 || n.open > 0 {
                    rows.push((t.name(k).to_vec(), n.bytes, n.files, true, n.open > 0));
                }
            }
        }
        let done = !self.busy.load(Relaxed);
        drop(t);
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        let total: u64 = rows.iter().map(|r| r.1).sum();
        let more = rows.len().saturating_sub(200);
        let links = picked::links();
        let items: Vec<Value> = rows
            .iter()
            .take(200)
            .map(|(name, bytes, files, folder, open)| {
                let p = path.join(OsStr::from_bytes(name));
                json!({"name": String::from_utf8_lossy(name), "path": p, "bytes": bytes,
                       "files": files, "folder": folder, "open": open,
                       "lock": picked::locked(&p, &links)})
            })
            .collect();
        json!({"path": path, "home": home(), "root": self.root, "bytes": total, "items": items,
               "more": more, "done": done, "seen": seen, "files": files,
               "reading": reading})
    }
}

/// Reading is mostly waiting for the disk, so more than one per core helps.
const THREADS: usize = 16;

static MAPS: Mutex<Vec<Arc<Map>>> = Mutex::new(Vec::new());

/// The folder to measure for a path: its disk, or the home folder.
fn root_of(path: &Path) -> PathBuf {
    let drives = crate::procs::drives();
    let disk = crate::procs::drive_of(&drives, path);
    if disk != "/" {
        disk.into()
    } else if path.starts_with(home()) {
        home()
    } else {
        path.into()
    }
}

/// Answers at once with what is known, and keeps measuring in the background
/// until the answer says "done". `start` looks for changes, `again` reads all.
pub fn open(path: &Path, start: bool, again: bool) -> Value {
    let root = root_of(path);
    let mut maps = MAPS.lock().unwrap();
    let known = maps.iter().find(|m| m.root == root).cloned();
    let old = known.is_some();
    let map = known.unwrap_or_else(|| {
        let map = Arc::new(Map::load(&root).unwrap_or_else(|| Map::new(root)));
        maps.push(map.clone());
        map
    });
    drop(maps);
    if (start || again || !old) && !map.busy.swap(true, Relaxed) {
        map.stop.store(false, Relaxed);
        let map = map.clone();
        std::thread::spawn(move || {
            let empty = map.tree.lock().unwrap().nodes.is_empty();
            if again || empty || !map.catch_up() {
                map.walk_all();
            }
            if !map.stop.load(Relaxed) {
                let _ = map.save();
            }
            map.busy.store(false, Relaxed);
        });
    }
    map.show(path)
}

fn holding(path: &Path) -> Option<Arc<Map>> {
    let maps = MAPS.lock().unwrap();
    maps.iter()
        .filter(|m| path != m.root && path.starts_with(&m.root))
        .max_by_key(|m| m.root.as_os_str().len())
        .cloned()
}

/// The size of a file or folder that is in an open map.
pub fn size_of(path: &Path) -> Option<u64> {
    let map = holding(path)?;
    let t = map.tree.lock().unwrap();
    if t.nodes.is_empty() {
        return None;
    }
    t.find(&map.root, path.parent()?)?;
    if let Some(i) = t.find(&map.root, path) {
        return Some(t.nodes[i as usize].bytes);
    }
    drop(t);
    let m = path.symlink_metadata().ok()?;
    (!m.is_dir()).then(|| m.blocks() * 512 / m.nlink().max(1))
}

/// Something was moved away from here or put back. While a map is still being
/// read, its next look at the changes takes care of it.
pub fn changed(path: &Path) {
    if let (Some(map), Some(parent)) = (holding(path), path.parent()) {
        if !map.busy.swap(true, Relaxed) {
            map.reread(parent, false, &mut Vec::new());
            map.walk();
            map.busy.store(false, Relaxed);
        }
    }
}

/// Leaving the page: finished maps are on disk, so their memory can go.
pub fn close() {
    MAPS.lock().unwrap().retain(|m| m.busy.load(Relaxed));
}

/// For timing: a full read, then a reload with the changes since.
/// The biggest folders of a saved map, as lines of size and name, for the menu
/// bar panel. Runs in its own process, so the panel never holds a whole map.
pub fn top(root: &Path) {
    let Some(map) = Map::load(root) else { return };
    let t = map.tree.lock().unwrap();
    if t.nodes.is_empty() {
        return;
    }
    let mut kids: Vec<u32> = t.kids(0).collect();
    kids.sort_by_key(|&k| std::cmp::Reverse(t.nodes[k as usize].bytes));
    for k in kids.into_iter().take(4) {
        let name = String::from_utf8_lossy(t.name(k)).replace('\n', " ");
        println!("{}\t{name}", t.nodes[k as usize].bytes);
    }
}

pub fn bench(root: &Path) {
    let map = Map::new(root.to_path_buf());
    let t = std::time::Instant::now();
    map.walk_all();
    let sum = |m: &Map| {
        let t = m.tree.lock().unwrap();
        (t.nodes.len(), t.nodes[0].files, t.nodes[0].bytes)
    };
    println!("full read   {:?} {:.2?}", sum(&map), t.elapsed());
    let t = std::time::Instant::now();
    println!("save        {:?} {:.2?}", map.save(), t.elapsed());
    let t = std::time::Instant::now();
    let Some(map) = Map::load(root) else {
        return println!("cannot load");
    };
    println!("load        {:?} {:.2?}", sum(&map), t.elapsed());
    let t = std::time::Instant::now();
    println!(
        "catch up {} {:?} {:.2?}",
        map.catch_up(),
        sum(&map),
        t.elapsed()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn total(m: &Map, root: &Path) -> (u64, u32, u32) {
        let t = m.tree.lock().unwrap();
        let _ = root;
        (t.nodes[0].bytes, t.nodes[0].files, t.nodes[0].open)
    }

    fn fresh(root: &Path) -> Map {
        let m = Map::new(root.to_path_buf());
        m.walk_all();
        m
    }

    #[test]
    fn a_second_look_gives_the_same_as_a_fresh_one() {
        let t = TestDir::new("map");
        for i in 0..40 {
            t.file(&format!("a/{}/deep/{i}.bin", i % 7), 10_000 + i);
        }
        t.file("b/x/y.bin", 70_000);
        t.file("c/keep/z.bin", 30_000);
        let root = t.path("");
        let m = fresh(&root);
        assert_eq!(total(&m, &root).2, 0);
        assert_eq!(total(&m, &root).1, 42);

        // Change, remove, add, and replace a folder by another of its name.
        t.file("a/3/deep/new.bin", 500_000);
        std::fs::remove_dir_all(t.path("b/x")).unwrap();
        std::fs::rename(t.path("c/keep"), t.path("c/other")).unwrap();
        t.file("c/keep/more/w.bin", 90_000);
        let mut buf = Vec::new();
        for p in ["", "a/3/deep", "b", "c", "c/keep"] {
            let path = if p.is_empty() {
                root.clone()
            } else {
                t.path(p)
            };
            let mut tree = m.tree.lock().unwrap();
            let Some(i) = tree.find(&root, &path) else {
                continue;
            };
            if tree.jobs.iter().any(|j| j.0 == i) {
                continue;
            }
            let l = look(&path, &mut buf).unwrap();
            tree.climb(i, 0, 0, 1);
            tree.take(i, &path, l);
        }
        m.walk();
        assert_eq!(total(&m, &root), total(&fresh(&root), &root));
        let tree = m.tree.lock().unwrap();
        let packed = tree.packed();
        assert_eq!(packed.nodes[0].bytes, tree.nodes[0].bytes);
        for (i, n) in packed.nodes.iter().enumerate() {
            let below: u64 = packed
                .kids(i as u32)
                .map(|k| packed.nodes[k as usize].bytes)
                .sum();
            assert_eq!(n.bytes, n.own + below);
            assert!(packed
                .kids(i as u32)
                .all(|k| packed.nodes[k as usize].parent == i as u32));
        }
    }
}
