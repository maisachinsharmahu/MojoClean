//! WhatsApp: the photos, videos, voice messages and documents it keeps on this
//! Mac, chat by chat. Its list of chats is opened for reading only, and the
//! text of a message is never asked for.

use crate::junk::now;
use crate::{home, procs};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_double, c_int, CStr, CString};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// WhatsApp and WhatsApp Business: the app, and its folder.
const APPS: [(&str, &str); 2] = [
    (
        "net.whatsapp.WhatsApp",
        "group.net.whatsapp.WhatsApp.shared",
    ),
    (
        "net.whatsapp.WhatsAppSMB",
        "group.net.whatsapp.WhatsAppSMB.shared",
    ),
];
/// What it makes again by itself.
const CACHES: [&str; 2] = ["Library/Caches", "Logs"];
/// Core Data counts from 2001.
const EPOCH: i64 = 978_307_200;

fn folder(group: &str) -> PathBuf {
    home().join("Library/Group Containers").join(group)
}

/// Everything the last scan showed. Previews are made of nothing else.
static SEEN: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

pub fn seen(path: &Path) -> bool {
    let seen = SEEN.lock().unwrap();
    seen.as_ref().is_some_and(|s| s.contains(path))
}

/// Why something in WhatsApp's folder has to stay. The whole folder may go
/// with the app; single parts of it only when they are media or caches.
pub fn problem(path: &Path) -> Option<String> {
    let (id, rest) = APPS.iter().find_map(|(id, group)| {
        let rest = path.strip_prefix(folder(group)).ok()?;
        Some((id, rest))
    })?;
    let rule = part(rest)?;
    if rule == Part::Chats {
        return Some("WhatsApp keeps your chats here".into());
    }
    (rule == Part::Cache && procs::running().has(id)).then(|| "close WhatsApp first".into())
}

#[derive(PartialEq, Debug)]
enum Part {
    Media,
    Cache,
    Chats,
}

/// What a path inside WhatsApp's folder is. None for the folder itself.
fn part(rest: &Path) -> Option<Part> {
    if rest.as_os_str().is_empty() {
        return None;
    }
    let below = |top: &str| rest.starts_with(top) && rest != Path::new(top);
    Some(if below("Message/Media") {
        Part::Media
    } else if CACHES.iter().any(|c| below(c)) {
        Part::Cache
    } else {
        Part::Chats
    })
}

pub fn scan() -> Value {
    let (mut chats, mut files, mut caches) = (vec![], vec![], vec![]);
    let (mut there, mut locked, mut error) = (false, false, None);
    let running = procs::running();
    for (id, group) in APPS {
        let root = folder(group);
        let db = root.join("ChatStorage.sqlite");
        match File::open(&db) {
            Ok(_) => there = true,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                locked = true;
                continue;
            }
            Err(_) => continue,
        }
        match read(&root, &db, chats.len()) {
            Ok((c, f)) => {
                chats.extend(c);
                files.extend(f);
            }
            Err(e) => error = Some(e),
        }
        for (top, name) in CACHES.iter().zip(["Cache", "Logs"]) {
            for e in std::fs::read_dir(root.join(top))
                .into_iter()
                .flatten()
                .flatten()
            {
                let bytes = weigh(&e.path());
                if bytes > 0 {
                    caches.push(json!({"path": e.path(), "bytes": bytes, "folder": e.path().is_dir(),
                        "name": e.file_name().to_string_lossy(), "what": name, "lock": running.has(id)}));
                }
            }
        }
    }
    caches.sort_by_key(|c| std::cmp::Reverse(c["bytes"].as_u64()));
    let mut seen: HashSet<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
    seen.extend(chats.iter().filter_map(|c| c.face.clone()));
    *SEEN.lock().unwrap() = Some(seen);
    mark_copies(&mut files);
    let today = now();
    json!({
        "there": there, "locked": locked && !there, "error": error, "caches": caches,
        "chats": chats.iter().map(|c| json!({"name": c.name, "kind": c.kind, "face": c.face})).collect::<Vec<_>>(),
        "files": files.iter().map(|f| json!({
            "path": f.path, "chat": f.chat, "kind": f.kind, "title": f.title, "bytes": f.bytes,
            "time": f.time, "days": ((today - f.time) / 86400).max(0), "mine": f.mine,
            "star": f.star, "copy": f.copy, "also": f.also, "seconds": f.seconds,
        })).collect::<Vec<_>>(),
    })
}

struct Chat {
    name: String,
    kind: &'static str,
    face: Option<PathBuf>,
}

struct Media {
    path: PathBuf,
    chat: usize,
    kind: &'static str,
    title: String,
    bytes: u64,
    time: i64,
    seconds: i64,
    mine: bool,
    star: bool,
    /// The same file came earlier in this or another chat.
    copy: bool,
    /// How many more messages use this very file.
    also: u32,
}

fn weigh(path: &Path) -> u64 {
    let Ok(m) = path.symlink_metadata() else {
        return 0;
    };
    if !m.is_dir() {
        return m.blocks() * 512;
    }
    let list = std::fs::read_dir(path).into_iter().flatten().flatten();
    list.map(|e| weigh(&e.path())).sum()
}

const ASK: &CStr = c"SELECT i.ZMEDIALOCALPATH, i.ZTITLE, i.ZMOVIEDURATION, m.ZMESSAGETYPE, m.ZMESSAGEDATE, \
    m.ZISFROMME, m.ZSTARRED, s.Z_PK, s.ZPARTNERNAME, s.ZCONTACTJID \
    FROM ZWAMEDIAITEM i JOIN ZWAMESSAGE m ON m.Z_PK = i.ZMESSAGE JOIN ZWACHATSESSION s ON s.Z_PK = m.ZCHATSESSION \
    WHERE i.ZMEDIALOCALPATH IS NOT NULL ORDER BY m.ZMESSAGEDATE";

fn read(root: &Path, db: &Path, first: usize) -> Result<(Vec<Chat>, Vec<Media>), String> {
    let faces = faces(root);
    let (mut chats, mut files) = (Vec::<Chat>::new(), Vec::<Media>::new());
    let (mut by_chat, mut by_path) = (HashMap::new(), HashMap::<PathBuf, usize>::new());
    let mut add = |r: &Row| {
        let Some(path) = place(root, &r.text(0)) else {
            return;
        };
        if let Some(n) = by_path.get(&path) {
            let f: &mut Media = &mut files[*n];
            f.also += 1;
            f.star |= r.int(6) == 1;
            return;
        }
        let Ok(meta) = path.symlink_metadata() else {
            return;
        };
        if !meta.is_file() {
            return;
        }
        let chat = *by_chat.entry(r.int(7)).or_insert_with(|| {
            let jid = r.text(9);
            let (name, kind) = who(&r.text(8), &jid);
            let user = jid.split('@').next().unwrap_or_default();
            chats.push(Chat {
                name,
                kind,
                face: faces.get(user).cloned(),
            });
            first + chats.len() - 1
        });
        by_path.insert(path.clone(), files.len());
        files.push(Media {
            kind: kind(&path, r.int(3)),
            path,
            chat,
            title: r.text(1),
            bytes: meta.blocks() * 512,
            time: r.float(4) as i64 + EPOCH,
            seconds: r.int(2),
            mine: r.int(5) == 1,
            star: r.int(6) == 1,
            copy: false,
            also: 0,
        });
    };
    query(db, &mut add)?;
    Ok((chats, files))
}

/// Where a media file lies. The path comes out of a database, so it may lead
/// nowhere but into the media folder.
fn place(root: &Path, said: &str) -> Option<PathBuf> {
    let said = Path::new(said.trim_start_matches('/'));
    let plain = said.components().all(|c| matches!(c, Component::Normal(_)));
    (plain && said.starts_with("Media")).then(|| root.join("Message").join(said))
}

/// The name of a chat, and what kind of chat it is.
fn who(name: &str, jid: &str) -> (String, &'static str) {
    let kind = match jid.split_once('@').map(|j| j.1) {
        _ if jid.starts_with("status@") => "status",
        Some("g.us") => "group",
        Some("newsletter") => "channel",
        Some("broadcast") => "list",
        _ => "person",
    };
    let name = name.trim_matches(|c: char| {
        c.is_whitespace() || "\u{200e}\u{200f}\u{202a}\u{202c}".contains(c)
    });
    let number = jid.strip_suffix("@s.whatsapp.net");
    let name = match (kind, number) {
        ("status", _) => "Status updates".into(),
        _ if !name.is_empty() => name.to_string(),
        (_, Some(n)) => format!("+{n}"),
        _ => "Unknown contact".into(),
    };
    (name, kind)
}

fn kind(path: &Path, said: i64) -> &'static str {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    match (&*ext, said) {
        ("webp", 15) => "sticker",
        (_, 8) => "document",
        ("jpg" | "jpeg" | "png" | "heic" | "webp" | "gif", _) => "photo",
        ("mp4" | "mov" | "m4v" | "3gp", _) => "video",
        ("opus" | "m4a" | "mp3" | "ogg" | "aac" | "wav" | "amr", _) => "voice",
        _ => "document",
    }
}

/// Profile pictures, by the number they belong to.
fn faces(root: &Path) -> HashMap<String, PathBuf> {
    let list = std::fs::read_dir(root.join("Media/Profile"))
        .into_iter()
        .flatten()
        .flatten();
    let mut all = HashMap::new();
    for e in list {
        let name = e.file_name().to_string_lossy().into_owned();
        // 919800000000-1700000000.jpg, and the same small as .thumb
        let Some((user, _)) = name.rsplit_once('-') else {
            continue;
        };
        if name.ends_with(".jpg") || !all.contains_key(user) {
            all.insert(user.to_string(), e.path());
        }
    }
    all
}

/// Finds files that came more than once. The earliest one is not a copy.
fn mark_copies(files: &mut [Media]) {
    let mut sizes = HashMap::<u64, Vec<usize>>::new();
    for (n, f) in files.iter().enumerate() {
        let long = f.path.metadata().map_or(0, |m| m.len());
        if long > 0 && f.kind != "sticker" {
            sizes.entry(long).or_default().push(n);
        }
    }
    for same in sizes.values().filter(|s| s.len() > 1) {
        let mut known = HashMap::new();
        let mut same = same.clone();
        same.sort_by_key(|n| files[*n].time);
        for n in same {
            let Some(print) = print(&files[n].path) else {
                continue;
            };
            files[n].copy = known.insert(print, n).is_some();
        }
    }
}

/// Two hashes over the whole file.
fn print(path: &Path) -> Option<(u64, u64)> {
    let mut f = File::open(path).ok()?;
    let mut a = std::collections::hash_map::DefaultHasher::new();
    let mut b = std::collections::hash_map::DefaultHasher::new();
    1u8.hash(&mut b);
    let mut buf = vec![0; 1 << 20];
    loop {
        match f.read(&mut buf).ok()? {
            0 => return Some((a.finish(), b.finish())),
            n => {
                a.write(&buf[..n]);
                b.write(&buf[..n]);
            }
        }
    }
}

/* SQLite, which every Mac has. Only what is needed to read. */
enum Db {}
enum Stmt {}
#[link(name = "sqlite3")]
extern "C" {
    fn sqlite3_open_v2(
        f: *const c_char,
        db: *mut *mut Db,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_busy_timeout(db: *mut Db, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut Db,
        sql: *const c_char,
        n: c_int,
        out: *mut *mut Stmt,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(s: *mut Stmt) -> c_int;
    fn sqlite3_column_text(s: *mut Stmt, n: c_int) -> *const c_char;
    fn sqlite3_column_int64(s: *mut Stmt, n: c_int) -> i64;
    fn sqlite3_column_double(s: *mut Stmt, n: c_int) -> c_double;
    fn sqlite3_finalize(s: *mut Stmt) -> c_int;
    fn sqlite3_close(db: *mut Db) -> c_int;
}

struct Row(*mut Stmt);
impl Row {
    fn text(&self, n: c_int) -> String {
        let p = unsafe { sqlite3_column_text(self.0, n) };
        if p.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
    fn int(&self, n: c_int) -> i64 {
        unsafe { sqlite3_column_int64(self.0, n) }
    }
    fn float(&self, n: c_int) -> f64 {
        unsafe { sqlite3_column_double(self.0, n) }
    }
}

fn query(db: &Path, each: &mut dyn FnMut(&Row)) -> Result<(), String> {
    let plain: String = db
        .to_string_lossy()
        .chars()
        .map(|c| match c {
            '%' => "%25".into(),
            '?' => "%3f".into(),
            '#' => "%23".into(),
            c => c.to_string(),
        })
        .collect();
    // While WhatsApp is closed its helper files may be missing, and SQLite
    // would have to make them. Then the file is read as it lies there.
    let mut done = Err(String::new());
    for how in ["mode=ro", "immutable=1"] {
        let uri = CString::new(format!("file:{plain}?{how}")).map_err(|e| e.to_string())?;
        done = unsafe { run(&uri, each) };
        if done.is_ok() {
            break;
        }
    }
    done
}

unsafe fn run(uri: &CStr, each: &mut dyn FnMut(&Row)) -> Result<(), String> {
    const READ_ONLY_URI: c_int = 0x1 | 0x40;
    const ROW: c_int = 100;
    const DONE: c_int = 101;
    let (mut db, mut s) = (std::ptr::null_mut(), std::ptr::null_mut());
    let mut code = sqlite3_open_v2(uri.as_ptr(), &mut db, READ_ONLY_URI, std::ptr::null());
    if code == 0 {
        sqlite3_busy_timeout(db, 3000);
        code = sqlite3_prepare_v2(db, ASK.as_ptr(), -1, &mut s, std::ptr::null_mut());
    }
    if code == 0 {
        code = sqlite3_step(s);
        while code == ROW {
            each(&Row(s));
            code = sqlite3_step(s);
        }
    }
    sqlite3_finalize(s);
    sqlite3_close(db);
    if code == DONE {
        Ok(())
    } else {
        Err("This version of WhatsApp keeps its list in a way MojoClean does not know yet.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;
    use std::process::Command;

    fn made(t: &TestDir) -> PathBuf {
        let sql = "CREATE TABLE ZWACHATSESSION(Z_PK INTEGER PRIMARY KEY, ZPARTNERNAME, ZCONTACTJID);
            CREATE TABLE ZWAMESSAGE(Z_PK INTEGER PRIMARY KEY, ZCHATSESSION, ZMESSAGETYPE, ZMESSAGEDATE, ZISFROMME, ZSTARRED, ZTEXT);
            CREATE TABLE ZWAMEDIAITEM(Z_PK INTEGER PRIMARY KEY, ZMESSAGE, ZMEDIALOCALPATH, ZTITLE, ZMOVIEDURATION);
            INSERT INTO ZWACHATSESSION VALUES(1,'Maya','1@s.whatsapp.net'),(2,'Lake trip','2@g.us'),(3,NULL,'4915@s.whatsapp.net');
            INSERT INTO ZWAMESSAGE VALUES(1,1,1,100.5,0,0,'x'),(2,2,1,200,1,1,'x'),(3,2,8,300,0,0,'x'),(4,3,3,400,0,0,'x'),(5,1,1,500,0,0,'x'),(6,1,1,600,0,0,'x'),(7,2,1,700,0,0,'x');
            INSERT INTO ZWAMEDIAITEM VALUES(1,1,'Media/a/1.jpg',NULL,0),(2,2,'Media/b/2.jpg',NULL,0),(3,3,'/Media/b/3.pdf','plan.pdf',0),(4,4,'Media/c/4.opus',NULL,12),
            (5,5,'Media/../../ChatStorage.sqlite',NULL,0),(6,6,'Media/a/gone.jpg',NULL,0),(7,7,'Media/a/1.jpg',NULL,0);";
        for (f, n) in [
            ("a/1.jpg", 9000),
            ("b/2.jpg", 9000),
            ("b/3.pdf", 50),
            ("c/4.opus", 70),
        ] {
            t.file(&format!("Message/Media/{f}"), n);
        }
        t.file("Media/Profile/4915-1700.jpg", 5);
        let db = t.path("ChatStorage.sqlite");
        assert!(Command::new("/usr/bin/sqlite3")
            .arg(&db)
            .arg(sql)
            .status()
            .unwrap()
            .success());
        db
    }

    #[test]
    fn files_are_listed_by_chat() {
        let t = TestDir::new("whatsapp");
        let db = made(&t);
        let (chats, mut files) = read(&t.path(""), &db, 0).unwrap();
        let names: Vec<_> = chats.iter().map(|c| (&*c.name, c.kind)).collect();
        assert_eq!(
            names,
            [
                ("Maya", "person"),
                ("Lake trip", "group"),
                ("+4915", "person")
            ]
        );
        assert!(chats[2].face.is_some() && chats[0].face.is_none());
        // Neither the missing file nor the path that leads out is there.
        let kinds: Vec<_> = files.iter().map(|f| (f.kind, f.chat, f.also)).collect();
        assert_eq!(
            kinds,
            [
                ("photo", 0, 1),
                ("photo", 1, 0),
                ("document", 1, 0),
                ("voice", 2, 0)
            ]
        );
        assert_eq!((files[0].time, &*files[2].title), (EPOCH + 100, "plan.pdf"));
        assert!(files[1].star && files[1].mine);
        mark_copies(&mut files);
        let copies: Vec<_> = files.iter().map(|f| f.copy).collect();
        assert_eq!(
            copies,
            [false, true, false, false],
            "the earliest one is not a copy"
        );
    }

    #[test]
    fn the_chats_themselves_never_go() {
        let of = |p: &str| part(Path::new(p));
        assert_eq!(of(""), None, "the whole folder may go with the app");
        for p in [
            "ChatStorage.sqlite",
            "Message",
            "Message/Media",
            "Library",
            "Library/Caches",
            "stickers",
            "Media/Profile",
        ] {
            assert_eq!(of(p), Some(Part::Chats), "{p}");
        }
        assert_eq!(of("Message/Media/1@g.us/a/b.jpg"), Some(Part::Media));
        assert_eq!(of("Library/Caches/x"), Some(Part::Cache));
        let real = folder(APPS[0].1).join("ChatStorage.sqlite");
        assert!(problem(&real).is_some() && problem(&home().join("Downloads/x")).is_none());
    }

    /// Counts only: `cargo test real_whatsapp -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_whatsapp() {
        let start = std::time::Instant::now();
        let v = scan();
        let files = v["files"].as_array().unwrap();
        let count = |k: &str| files.iter().filter(|f| f["kind"] == k).count();
        let bytes: u64 = files.iter().filter_map(|f| f["bytes"].as_u64()).sum();
        println!(
            "{} chats, {} with a picture, {} files, {bytes} bytes, {} copies, {} caches, {:?}, {:?}",
            v["chats"].as_array().unwrap().len(),
            v["chats"].as_array().unwrap().iter().filter(|c| !c["face"].is_null()).count(),
            files.len(),
            files.iter().filter(|f| f["copy"] == true).count(),
            v["caches"].as_array().unwrap().len(),
            ["photo", "video", "voice", "document", "sticker"].map(|k| (k, count(k))),
            start.elapsed()
        );
        // A few of each kind are drawn, and only counted.
        for k in ["photo", "video", "document", "sticker"] {
            let some = files.iter().filter(|f| f["kind"] == k).take(12);
            let (n, good) = some.fold((0, 0), |(n, g), f| {
                let p = Path::new(f["path"].as_str().unwrap());
                (
                    n + 1,
                    g + usize::from(seen(p) && crate::preview::of(p, 150.).is_some()),
                )
            });
            println!("{k}: {good} of {n} previews, {:?}", start.elapsed());
        }
        assert!(v["error"].is_null());
    }
}
