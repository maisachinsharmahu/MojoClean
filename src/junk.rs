//! Finds junk. Every item says what it is, whether it is safe to pick
//! automatically, and how it would be removed. Nothing is removed here.

use crate::size::{self, Size};
use crate::{guard, home, procs};
use serde_json::{json, Value};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Remove what is inside, keep the folder: apps expect it to exist.
    Empty,
    /// Remove the file or folder itself.
    Delete,
    /// Personal files: recoverable from the Trash.
    Trash,
    SimRuntime(String),
    SimDevice(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub action: Action,
    /// Picked by default. Only for things that are rebuilt by themselves.
    pub safe: bool,
    /// Look first: never picked together with others, only on its own.
    pub care: bool,
    pub note: String,
    /// Which logo to show, for example "node".
    pub logo: String,
    /// The project it belongs to: its name and folder.
    pub project: Option<(String, PathBuf)>,
    /// The app that must be closed before this may be removed.
    pub app: String,
    pub size: Size,
    /// Newest sign of use, in seconds since 1970. Zero when nobody knows.
    pub used: i64,
}

impl Item {
    /// Something the user picked, not a scan.
    pub fn by_hand(name: String, path: PathBuf, action: Action) -> Self {
        Self {
            name,
            path,
            action,
            safe: false,
            care: false,
            note: String::new(),
            logo: String::new(),
            project: None,
            app: String::new(),
            size: Size::default(),
            used: 0,
        }
    }
}

pub struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub items: Vec<Item>,
}

impl Group {
    fn new(id: &'static str, title: &'static str, about: &'static str) -> Self {
        Self {
            id,
            title,
            about,
            items: Vec::new(),
        }
    }
    fn add(
        &mut self,
        name: impl Into<String>,
        path: PathBuf,
        action: Action,
        safe: bool,
        note: &str,
    ) {
        self.items.push(Item {
            safe,
            note: note.into(),
            ..Item::by_hand(name.into(), path, action)
        });
    }
    /// Adds a folder only if it is there.
    /// Some people keep it on another disk behind a link: then the real place counts.
    fn known(&mut self, name: &str, path: PathBuf, safe: bool, note: &str) {
        let path = path.canonicalize().unwrap_or(path);
        if path.is_dir() {
            self.add(name, path, Action::Empty, safe, note);
        }
    }
    fn owned_by(&mut self, app: &str) {
        if let Some(i) = self.items.last_mut() {
            i.app = app.into();
        }
    }
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.size.bytes).sum()
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn children(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

pub fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into()
}

/// Without this permission, looking into other apps' folders makes macOS ask
/// the user again and again, so those places are skipped instead.
pub fn full_disk_access() -> bool {
    std::fs::File::open(home().join("Library/Application Support/com.apple.TCC/TCC.db")).is_ok()
}

/// One kind of junk while a scan runs: id, bytes on each disk so far, finished.
pub type Row = (&'static str, Vec<u64>, bool);
pub type Live<'a> = &'a (dyn Fn(&[Row]) + Sync);

/// What can go without making tomorrow's work slower, and what a developer may
/// want back but has to build or download again. They are never mixed.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Daily,
    Developer,
}

pub fn scan(
    kind: Kind,
    stop: &AtomicBool,
    seen: &AtomicU64,
    extra_roots: &[PathBuf],
    live: Option<Live>,
) -> Vec<Group> {
    let start = std::time::Instant::now();
    let timing = |what: &str| {
        if std::env::var_os("MOJO_TIMING").is_some() {
            eprintln!("{what}: {:.1?}", start.elapsed());
        }
    };
    let running = procs::running();
    let fda = full_disk_access();
    let (links, rows) = (size::Links::default(), Mutex::default());
    let measure = |groups| measure_groups(groups, stop, seen, &links, live, &rows);
    let mut groups = if kind == Kind::Daily {
        measure(vec![
            user_caches(&running, fda),
            app_caches(&running),
            logs(),
            system_caches(),
            installers(),
            trash(),
        ])
    } else {
        // Finding projects takes seconds, so everything else is measured meanwhile.
        std::thread::scope(|s| {
            let slow = s.spawn(|| {
                let g = projects(extra_roots, stop);
                timing("projects found");
                let homes: Vec<PathBuf> = g
                    .items
                    .iter()
                    .map(|i| i.path.parent().unwrap_or(&i.path).to_path_buf())
                    .collect();
                let ages = s.spawn(move || {
                    let ages = last_worked_on(&homes, stop);
                    timing("project ages");
                    ages
                });
                let mut done = measure(vec![g]);
                for (i, used) in done[0].items.iter_mut().zip(ages.join().unwrap()) {
                    i.used = used.max(i.size.newest);
                }
                done
            });
            let sims = s.spawn(|| measure(vec![xcode()]));
            let mut all = measure(vec![developer(&running)]);
            timing("the rest measured");
            all.extend(sims.join().unwrap_or_default());
            all.extend(slow.join().unwrap_or_default());
            all
        })
    };
    timing("measured");
    // Packages inside a listed download folder would be counted twice.
    let tools: Vec<PathBuf> = groups
        .iter()
        .filter(|g| g.id != "projects")
        .flat_map(|g| g.items.iter().map(|i| i.path.clone()))
        .filter(|p| p.is_absolute())
        .collect();
    for g in &mut groups {
        let projects = g.id == "projects";
        g.items.retain(|i| {
            i.size.bytes >= 100_000
                // What the guard would refuse is not offered in the first place.
                && crate::clean::offered(i)
                && !(projects && tools.iter().any(|t| i.path.starts_with(t)))
        });
        for i in &mut g.items {
            if running.blocks(i) {
                i.safe = false;
                i.care = true;
                if projects {
                    i.note = "This project is running right now.".into();
                }
            }
        }
        for i in &mut g.items {
            i.used = i.used.max(i.size.newest);
            // An app in use this week would only be slower tomorrow.
            let cache = g.id == "caches" || g.id == "appdata";
            if cache && i.safe && now() - i.used < 7 * 86_400 {
                i.safe = false;
                if i.note.is_empty() {
                    i.note = "Used this week. It helps the app open faster.".into();
                }
            }
        }
        g.items.sort_by_key(|i| std::cmp::Reverse(i.size.bytes));
    }
    groups.retain(|g| !g.items.is_empty());
    groups.sort_by_key(|g| std::cmp::Reverse(g.bytes()));
    groups
}

type Rows = Vec<Row>;

fn measure_groups(
    mut groups: Vec<Group>,
    stop: &AtomicBool,
    seen: &AtomicU64,
    links: &size::Links,
    live: Option<Live>,
    rows: &Mutex<Rows>,
) -> Vec<Group> {
    let need: Vec<(usize, usize)> = groups
        .iter()
        .enumerate()
        .flat_map(|(g, group)| (0..group.items.len()).map(move |i| (g, i)))
        .filter(|&(g, i)| {
            !matches!(
                groups[g].items[i].action,
                Action::SimRuntime(_) | Action::SimDevice(_)
            )
        })
        .collect();
    let paths: Vec<PathBuf> = need
        .iter()
        .map(|&(g, i)| groups[g].items[i].path.clone())
        .collect();
    let drives = procs::drives();
    let on: Vec<usize> = paths
        .iter()
        .map(|p| {
            let disk = procs::drive_of(&drives, p);
            drives.iter().position(|d| d.mount == disk).unwrap_or(0)
        })
        .collect();
    // Simulators come with their size, everything else starts at zero.
    let start: Rows = groups
        .iter()
        .map(|g| {
            let mut bytes = vec![0; drives.len().max(1)];
            bytes[0] = g.bytes();
            (g.id, bytes, true)
        })
        .collect();
    let watch = |now: &[(u64, bool)]| {
        let mut mine = start.clone();
        for ((&(g, _), &disk), &(bytes, done)) in need.iter().zip(&on).zip(now) {
            mine[g].1[disk] += bytes;
            mine[g].2 &= done;
        }
        let mut rows = rows.lock().unwrap();
        rows.retain(|r| !mine.iter().any(|m| m.0 == r.0));
        rows.extend(mine);
        if let Some(live) = live {
            live(&rows);
        }
    };
    let sizes = size::measure_live(&paths, stop, seen, links, live.is_some().then_some(&watch));
    for ((g, i), size) in need.into_iter().zip(sizes) {
        groups[g].items[i].size = size;
    }
    groups
}

fn xcode() -> Group {
    let mut g = Group::new(
        "xcode",
        "Xcode",
        "Build products, simulators and debugging files that Xcode leaves behind.",
    );
    let dev = home().join("Library/Developer");
    g.known(
        "Build files (Derived Data)",
        dev.join("Xcode/DerivedData"),
        true,
        "Rebuilt the next time you build.",
    );
    g.known(
        "Device debugging files",
        dev.join("Xcode/iOS DeviceSupport"),
        true,
        "Copied again when you connect the device.",
    );
    g.known(
        "Simulator caches",
        dev.join("CoreSimulator/Caches"),
        true,
        "Rebuilt by the simulator.",
    );
    for a in children(&dev.join("Xcode/Archives")) {
        g.add(
            name_of(&a),
            a,
            Action::Trash,
            false,
            "App archives you may need for crash reports.",
        );
    }
    let simctl = |args: &[&str]| -> Value {
        Command::new("/usr/bin/xcrun")
            .arg("simctl")
            .args(args)
            .output()
            .ok()
            .and_then(|o| serde_json::from_slice(&o.stdout).ok())
            .unwrap_or(Value::Null)
    };
    // Asking for simulators without Xcode would pop up an install window.
    if !dev.join("CoreSimulator").is_dir() {
        return g;
    }
    let runtimes = simctl(&["runtime", "list", "-j"]);
    for (id, r) in runtimes.as_object().into_iter().flatten() {
        let platform = r["platformIdentifier"].as_str().unwrap_or_default();
        let platform = platform
            .rsplit('.')
            .next()
            .unwrap_or("")
            .replace("simulator", "");
        let version = r["version"].as_str().unwrap_or("?");
        push_sized(
            &mut g,
            format!("Simulator system {platform} {version}"),
            Action::SimRuntime(id.clone()),
            r["path"].as_str(),
            r["sizeBytes"].as_u64(),
            "Needed to run simulators of this version. Xcode can download it again.",
        );
    }
    let devices = simctl(&["list", "devices", "-j"]);
    for list in devices["devices"]
        .as_object()
        .into_iter()
        .flat_map(|d| d.values())
    {
        for d in list.as_array().into_iter().flatten() {
            let Some(id) = d["udid"].as_str() else {
                continue;
            };
            push_sized(
                &mut g,
                format!("Simulator {}", d["name"].as_str().unwrap_or("?")),
                Action::SimDevice(id.into()),
                d["dataPath"].as_str(),
                d["dataPathSize"].as_u64(),
                "Removes this simulator with its apps and data.",
            );
        }
    }
    g
}

fn push_sized(
    g: &mut Group,
    name: String,
    action: Action,
    path: Option<&str>,
    bytes: Option<u64>,
    note: &str,
) {
    g.items.push(Item {
        name,
        path: path.unwrap_or_default().into(),
        action,
        safe: false,
        care: true,
        note: note.into(),
        logo: "xcode".into(),
        project: None,
        app: String::new(),
        size: Size {
            bytes: bytes.unwrap_or(0),
            files: 0,
            newest: 0,
        },
        used: 0,
    });
}

fn user_caches(running: &procs::Running, fda: bool) -> Group {
    let mut g = Group::new(
        "caches",
        "App caches",
        "Temporary files apps keep to load faster. They are made again when needed.",
    );
    // Listed under Developer tools, with better explanations.
    let elsewhere = [
        "Homebrew",
        "pip",
        "Yarn",
        "go-build",
        "CocoaPods",
        "ms-playwright",
        "pnpm",
        "typescript",
        "node-gyp",
        "electron",
        "electron-builder",
        "Cypress",
        "deno",
        "composer",
        "org.swift.swiftpm",
        "com.apple.dt.Xcode",
        // Keeps the undo history of your files in here.
        "JetBrains",
    ];
    for p in children(&home().join("Library/Caches")) {
        let name = name_of(&p);
        if elsewhere.contains(&name.as_str()) || !p.is_dir() {
            continue;
        }
        cache_item(&mut g, &name, p, running);
    }
    if fda {
        for c in children(&home().join("Library/Containers")) {
            let cache = c.join("Data/Library/Caches");
            if cache.is_dir() {
                cache_item(&mut g, &name_of(&c), cache, running);
            }
        }
    }
    g
}

const BROWSERS: [&str; 6] = [
    "Google",
    "BraveSoftware",
    "Firefox",
    "Mozilla",
    "Microsoft Edge",
    "Arc",
];

fn cache_item(g: &mut Group, id: &str, path: PathBuf, running: &procs::Running) {
    let open = running.has(id);
    let apple = id.starts_with("com.apple.");
    // macOS and some tools use plain names. Only real app ids are sure to be apps.
    let sure = id.contains('.') || BROWSERS.contains(&id);
    let note = if open {
        "Quit the app first, then this can be cleaned."
    } else if apple || !sure {
        "Belongs to macOS or a background tool. Usually fine to leave."
    } else {
        ""
    };
    g.add(id, path, Action::Empty, !open && !apple && sure, note);
    if let Some(i) = g.items.last_mut() {
        i.care = apple || !sure;
    }
    g.owned_by(id);
}

/// Chrome-style apps (Slack, VS Code, Brave...) hide caches in their data.
fn app_caches(running: &procs::Running) -> Group {
    const CACHES: [&str; 10] = [
        "Cache",
        "Code Cache",
        "GPUCache",
        "CachedData",
        "CachedExtensionVSIXs",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "ShaderCache",
        "GrShaderCache",
    ];
    fn walk(app: &str, dir: &Path, depth: usize, open: bool, g: &mut Group) {
        for p in children(dir) {
            if p.is_symlink() || !p.is_dir() {
                continue;
            }
            let name = name_of(&p);
            if CACHES.contains(&name.as_str()) {
                let note = if open {
                    "Quit the app first, then this can be cleaned."
                } else {
                    ""
                };
                // Plain "Cache" can mean anything, unless browser files sit next to it.
                let browser = name != "Cache"
                    || ["GPUCache", "Code Cache", "Local Storage"]
                        .iter()
                        .any(|s| dir.join(s).exists());
                if browser {
                    g.add(format!("{app} · {name}"), p, Action::Empty, !open, note);
                    g.owned_by(app);
                }
            } else if depth > 0 {
                walk(app, &p, depth - 1, open, g);
            }
        }
    }
    let mut g = Group::new(
        "appdata",
        "App data caches",
        "Browser-style caches that apps keep next to their settings. Settings and logins stay.",
    );
    for p in children(&home().join("Library/Application Support")) {
        let app = name_of(&p);
        if p.is_symlink() || !p.is_dir() || app.starts_with("com.apple.") || app == "MobileSync" {
            continue;
        }
        let open = running.has(&app);
        walk(&app, &p, 3, open, &mut g);
    }
    g
}

fn developer(running: &procs::Running) -> Group {
    let mut g = Group::new(
        "developer",
        "Developer tools",
        "Packages that npm, Gradle, Flutter and others have downloaded. They download again when a project needs them.",
    );
    let h = home();
    let again = "Downloaded again when needed.";
    for (name, path, safe, note) in [
        ("npm downloads", ".npm/_cacache", true, again),
        (
            "npx tools",
            ".npm/_npx",
            false,
            "Tools started with npx may be using this.",
        ),
        ("Bun downloads", ".bun/install/cache", true, again),
        ("Yarn downloads", "Library/Caches/Yarn", true, again),
        ("pnpm downloads", "Library/Caches/pnpm", true, again),
        (
            "pnpm store",
            "Library/pnpm/store",
            false,
            "Shared by your pnpm projects.",
        ),
        (
            "Gradle caches",
            ".gradle/caches",
            true,
            "The next Android or Java build takes longer.",
        ),
        ("Gradle versions", ".gradle/wrapper/dists", false, again),
        ("Gradle daemon logs", ".gradle/daemon", true, ""),
        ("Maven packages", ".m2/repository", false, again),
        (
            "Flutter packages",
            ".pub-cache/hosted",
            false,
            "Run 'flutter pub get' in your projects afterwards.",
        ),
        (
            "CocoaPods downloads",
            "Library/Caches/CocoaPods",
            true,
            again,
        ),
        ("CocoaPods specs", ".cocoapods/repos", false, again),
        ("Homebrew downloads", "Library/Caches/Homebrew", true, again),
        ("pip downloads", "Library/Caches/pip", true, again),
        (
            "uv packages",
            ".cache/uv",
            false,
            "Tools started with uvx may be using this.",
        ),
        ("Cargo packages", ".cargo/registry", false, again),
        (
            "Go build cache",
            "Library/Caches/go-build",
            true,
            "Rebuilt by the next build.",
        ),
        ("TypeScript types", "Library/Caches/typescript", true, again),
        ("node-gyp headers", "Library/Caches/node-gyp", true, again),
        ("Electron downloads", "Library/Caches/electron", true, again),
        (
            "Electron Builder tools",
            "Library/Caches/electron-builder",
            true,
            again,
        ),
        ("Cypress versions", "Library/Caches/Cypress", false, again),
        ("Deno packages", "Library/Caches/deno", true, again),
        ("Composer packages", "Library/Caches/composer", true, again),
        (
            "Swift packages",
            "Library/Caches/org.swift.swiftpm",
            true,
            again,
        ),
        (
            "Xcode cache",
            "Library/Caches/com.apple.dt.Xcode",
            true,
            again,
        ),
        (
            "Playwright browsers",
            "Library/Caches/ms-playwright",
            false,
            "Run 'playwright install' to get them back.",
        ),
        (
            "Hugging Face models",
            ".cache/huggingface",
            false,
            "AI models. Large to download again.",
        ),
        (
            "PyTorch models",
            ".cache/torch",
            false,
            "AI models. Large to download again.",
        ),
        (
            "Ollama models",
            ".ollama/models",
            false,
            "AI models. Large to download again.",
        ),
    ] {
        let path = h.join(path);
        let used = running.uses(&path);
        let note = if used { "In use right now." } else { note };
        g.known(name, path, safe && !used, note);
        if let Some(i) = g.items.last_mut().filter(|i| i.name == name) {
            i.logo = name.split(' ').next().unwrap_or("").to_lowercase();
            i.care = name.ends_with("models");
        }
    }
    for p in children(&h.join(".cache")) {
        let name = name_of(&p);
        if !["uv", "huggingface", "torch"].contains(&name.as_str()) && p.is_dir() {
            g.add(format!("{name} cache"), p, Action::Empty, false, "");
        }
    }
    g
}

/// Empties folders instead of removing them, because some apps never make them again.
fn clear(g: &mut Group, p: PathBuf) {
    let action = if p.is_dir() {
        Action::Empty
    } else {
        Action::Delete
    };
    g.add(name_of(&p), p, action, true, "");
}

fn logs() -> Group {
    let mut g = Group::new(
        "logs",
        "Logs and crash reports",
        "Diaries that apps write. Useful only when something breaks.",
    );
    for p in children(&home().join("Library/Logs")) {
        clear(&mut g, p);
    }
    for p in children(Path::new("/Library/Logs")) {
        if writable_parent(&p) {
            clear(&mut g, p);
        }
    }
    g
}

fn system_caches() -> Group {
    let mut g = Group::new(
        "system",
        "System caches",
        "Shared caches outside your home folder.",
    );
    for p in children(Path::new("/Library/Caches")) {
        if writable_parent(&p) && !name_of(&p).starts_with("com.apple.") {
            clear(&mut g, p);
        }
    }
    g
}

fn writable_parent(p: &Path) -> bool {
    p.parent().is_some_and(|d| {
        std::ffi::CString::new(d.as_os_str().as_encoded_bytes())
            .is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 })
    })
}

fn installers() -> Group {
    let mut g = Group::new(
        "installers",
        "Old installers",
        "Installer files in Downloads. The apps they installed stay.",
    );
    for p in children(&home().join("Downloads")) {
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if ["dmg", "pkg", "xip"].contains(&ext.as_str()) {
            g.add(name_of(&p), p, Action::Trash, false, "");
        }
    }
    g
}

fn trash() -> Group {
    let mut g = Group::new(
        "trash",
        "Trash",
        "Files you already threw away. Emptying cannot be undone.",
    );
    g.known(
        "Trash",
        home().join(".Trash"),
        false,
        "Look inside first if you are not sure.",
    );
    for v in volumes() {
        let mine = v.join(format!(".Trashes/{}", unsafe { libc::getuid() }));
        g.known(
            &format!("Trash on {}", name_of(&v)),
            mine,
            false,
            "Look inside first if you are not sure.",
        );
    }
    g
}

/// External disks that can be cleaned: no network, read-only or hidden ones.
pub fn volumes() -> Vec<PathBuf> {
    procs::drives()
        .into_iter()
        .filter(|d| d.mount != "/")
        .map(|d| d.mount.into())
        .collect()
}

/// Build output inside your own projects: the biggest thing most cleaners miss.
fn projects(extra: &[PathBuf], stop: &AtomicBool) -> Group {
    let mut g = Group::new(
        "projects",
        "Project leftovers",
        "Dependencies and build output inside your code projects. Your own code is never touched.",
    );
    let mut roots = extra.to_vec();
    roots.extend(volumes());
    for p in children(&home()) {
        let name = name_of(&p);
        // These need a permission question or hold no code.
        let skip = [
            "Library",
            "Pictures",
            "Music",
            "Movies",
            "Applications",
            "Public",
            "Desktop",
            "Documents",
            "Downloads",
        ];
        let allowed = !skip.contains(&name.as_str())
            || (full_disk_access()
                && ["Desktop", "Documents", "Downloads"].contains(&name.as_str()));
        if allowed && !name.starts_with('.') && !p.is_symlink() && p.is_dir() {
            roots.push(p);
        }
    }
    let found: Mutex<Vec<PathBuf>> = Mutex::default();
    let queue = Mutex::new(roots.into_iter().map(|r| (r, 0)).collect::<Vec<_>>());
    let busy = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                use std::sync::atomic::Ordering::SeqCst;
                let job = {
                    let mut q = queue.lock().unwrap();
                    let job = q.pop();
                    if job.is_some() {
                        busy.fetch_add(1, SeqCst);
                    }
                    job
                };
                match job {
                    Some((dir, depth)) => {
                        if !stop.load(SeqCst) {
                            look(&dir, depth, &queue, &found);
                        }
                        busy.fetch_sub(1, SeqCst);
                    }
                    None if busy.load(SeqCst) == 0 => break,
                    None => std::thread::sleep(std::time::Duration::from_micros(300)),
                }
            });
        }
    });
    let mut repos: std::collections::HashMap<PathBuf, Option<Vec<u8>>> = Default::default();
    for path in found.into_inner().unwrap() {
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        let repo = guard::repo_of(&path);
        if let Some((top, git)) = &repo {
            let index = repos
                .entry(top.clone())
                .or_insert_with(|| std::fs::read(git.join("index")).ok());
            let inside = path.strip_prefix(top).unwrap_or(&path).to_string_lossy();
            if index.as_ref().is_some_and(|i| guard::index_has(i, &inside)) {
                continue;
            }
        }
        let dir = name_of(&path);
        let python = path.join("pyvenv.cfg").is_file();
        let (kind, note) = guard::BUILD_DIRS
            .iter()
            .find(|b| !python && b.0 == dir)
            .map_or(
                (
                    "Python packages",
                    "Recreate it from your requirements file.",
                ),
                |b| (b.2, b.3),
            );
        let top = repo.map_or_else(|| project_top(&folder), |r| r.0);
        g.add(kind, path.clone(), Action::Delete, false, note);
        let Some(i) = g.items.last_mut() else {
            continue;
        };
        i.logo = if python {
            "python".into()
        } else {
            dir.trim_start_matches('.').into()
        };
        i.project = Some((name_of(&top), top));
        const LISTS: [&str; 7] = [
            "requirements.txt",
            "pyproject.toml",
            "Pipfile",
            "environment.yml",
            "setup.py",
            "uv.lock",
            "poetry.lock",
        ];
        if python && !LISTS.iter().any(|f| folder.join(f).is_file()) {
            i.care = true;
            i.note =
                "No list of its packages was found, so you would have to remember them.".into();
        } else if dir == "build" || dir == "target" {
            if let Some(app) = guard::finished_app(&path) {
                i.care = true;
                i.note = format!("Holds a finished app: {app}. Keep a copy if you need it.");
            }
        }
    }
    g
}

/// Without Git, the project is the first folder upwards with a telling name.
fn project_top(folder: &Path) -> PathBuf {
    const VAGUE: [&str; 24] = [
        "ios",
        "android",
        "macos",
        "app",
        "apps",
        "web",
        "website",
        "server",
        "client",
        "backend",
        "frontend",
        "api",
        "admin",
        "src",
        "old",
        "new",
        "test",
        "testing",
        "example",
        "examples",
        "packages",
        "functions",
        "project",
        "code",
    ];
    let mut top = folder;
    while let Some(up) = top.parent() {
        let name = name_of(top).to_lowercase();
        let vague = VAGUE.contains(&&*name)
            || name.starts_with("new folder")
            || name.starts_with("untitled");
        if !vague || up.components().count() < 4 {
            break;
        }
        top = up;
    }
    top.to_path_buf()
}

type Queue = Mutex<Vec<(PathBuf, usize)>>;
fn look(dir: &Path, depth: usize, queue: &Queue, found: &Mutex<Vec<PathBuf>>) {
    let mut names = Vec::new();
    let mut dirs = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            dirs.push((name, e.path()));
        } else {
            names.push(name);
        }
    }
    let mut deeper = Vec::new();
    for (name, path) in dirs {
        if guard::BUILD_DIRS
            .iter()
            .any(|(d, proof, ..)| *d == name && names.iter().any(|n| n == proof))
            || path.join("pyvenv.cfg").is_file()
        {
            found.lock().unwrap().push(path);
        } else if depth < 9
            && !name.starts_with('.')
            // Also renamed copies: what is inside belongs to the copy.
            && !name.contains("node_modules")
            // A Flutter or Dart installation, not a project.
            && !path.join("bin/internal/engine.version").is_file()
            && !name.ends_with(".app")
            && !name.ends_with(".photoslibrary")
        {
            deeper.push((path, depth + 1));
        }
    }
    if !deeper.is_empty() {
        queue.lock().unwrap().append(&mut deeper);
    }
}

/// Newest change among each project's own files, however deep. Installed
/// packages do not count. Stops early at projects that are clearly in use.
fn last_worked_on(projects: &[PathBuf], stop: &AtomicBool) -> Vec<i64> {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering::Relaxed};
    // Several leftovers often belong to one project.
    let mut unique: Vec<&PathBuf> = projects.iter().collect();
    unique.sort();
    unique.dedup();
    let ages: Vec<AtomicI64> = unique.iter().map(|_| AtomicI64::new(0)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let mut buf = Vec::new();
                while let Some(p) = unique.get(next.fetch_add(1, Relaxed)) {
                    let i = unique.binary_search(p).unwrap();
                    ages[i].store(newest_own_file(p, &mut buf, stop), Relaxed);
                }
            });
        }
    });
    projects
        .iter()
        .map(|p| ages[unique.binary_search(&p).unwrap()].load(Relaxed))
        .collect()
}

fn newest_own_file(project: &Path, buf: &mut Vec<u64>, stop: &AtomicBool) -> i64 {
    let today = now() - 86_400;
    // Commits, but not .git/index: editors touch that without any work done.
    let mut newest = project
        .join(".git/logs/HEAD")
        .metadata()
        .map_or(0, |m| m.mtime());
    let mut todo = vec![project.to_path_buf()];
    while let Some(dir) = todo.pop() {
        if newest > today || stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let (mut here, mut deeper, mut python) = (0, Vec::new(), false);
        crate::bulk::read(&dir, buf, |e| {
            let name = e.name.to_string_lossy();
            if !e.is_dir {
                python |= name == "pyvenv.cfg";
                if name != ".DS_Store" {
                    here = here.max(e.modified);
                }
            } else if !e.is_mount
                && !name.starts_with('.')
                && !["node_modules", "target", "Pods"].contains(&&*name)
            {
                deeper.push(dir.join(e.name));
            }
        });
        // A Python environment is installed, not written.
        if !python || dir == project {
            newest = newest.max(here);
            todo.append(&mut deeper);
        }
    }
    newest
}

/// For the window. Items are referred to by number, never by path, so the page
/// can only ask for things this scan found.
pub fn to_json(groups: &[Group]) -> Value {
    let mut id = 0;
    let drives = procs::drives();
    let days = |i: &Item| (i.used > 1_000_000_000).then(|| (now() - i.used).max(0) / 86_400);
    let list: Vec<Value> = groups
        .iter()
        .map(|g| {
            let items: Vec<Value> = g
                .items
                .iter()
                .map(|i| {
                    id += 1;
                    json!({
                        "id": id - 1, "name": i.name, "path": i.path, "bytes": i.size.bytes,
                        "files": i.size.files, "safe": i.safe, "care": i.care, "note": i.note,
                        "logo": i.logo, "app": i.app,
                        "project": i.project.as_ref().map(|p| &p.0), "top": i.project.as_ref().map(|p| &p.1),
                        "trash": i.action == Action::Trash, "days": days(i),
                        "drive": procs::drive_of(&drives, &i.path),
                    })
                })
                .collect();
            json!({"id": g.id, "title": g.title, "about": g.about, "bytes": g.bytes(), "items": items})
        })
        .collect();
    let all = || groups.iter().flat_map(|g| &g.items);
    json!({
        "groups": list,
        "bytes": all().map(|i| i.size.bytes).sum::<u64>(),
        "safeBytes": all().filter(|i| i.safe).map(|i| i.size.bytes).sum::<u64>(),
        "fullDiskAccess": full_disk_access(),
        "trashLocked": std::fs::read_dir(home().join(".Trash")).is_err(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn project_age_looks_deep_but_not_into_packages() {
        let t = TestDir::new("ages");
        let days_old = |file: &str, days: u64| {
            t.file(file, 10);
            let when = SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
            let f = std::fs::File::options().write(true).open(t.path(file));
            f.unwrap().set_modified(when).unwrap();
        };
        days_old("old/package.json", 900);
        days_old("old/src/deep/er/app.js", 800);
        days_old("old/node_modules/x/new.js", 0);
        days_old("old/env/pyvenv.cfg", 0);
        days_old("old/.DS_Store", 0);
        days_old("busy/package.json", 900);
        days_old("busy/src/deep/er/app.js", 3);
        let (old, busy) = (t.path("old"), t.path("busy"));
        let ages = last_worked_on(&[old.clone(), busy, old], &AtomicBool::new(false));
        let days: Vec<i64> = ages.iter().map(|a| (now() - a) / 86_400).collect();
        assert_eq!(days, [800, 3, 800]);
    }

    #[test]
    fn finds_only_proven_build_folders() {
        let t = TestDir::new("projects");
        t.file("web/package.json", 10);
        t.file("web/node_modules/x/node_modules/y/a.js", 10);
        t.file("rust/Cargo.toml", 10);
        t.file("rust/target/debug/x", 10);
        t.file("photos/target/beach.jpg", 10);
        t.file("py/env/pyvenv.cfg", 10);
        let g = projects_in(&t.path(""));
        let mut names: Vec<_> = g
            .iter()
            .map(|p| {
                p.strip_prefix(t.path(""))
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        assert_eq!(names, ["py/env", "rust/target", "web/node_modules"]);
    }

    fn projects_in(root: &Path) -> Vec<PathBuf> {
        let queue = Mutex::new(vec![(root.to_path_buf(), 0)]);
        let found = Mutex::default();
        loop {
            let job = queue.lock().unwrap().pop();
            let Some((d, n)) = job else { break };
            look(&d, n, &queue, &found);
        }
        found.into_inner().unwrap()
    }
}
