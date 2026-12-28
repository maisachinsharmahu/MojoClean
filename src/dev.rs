//! The Developer page: servers left running, old tool versions, Git projects
//! with work at risk, and, only with consent, updates and known problems.

use crate::junk::name_of;
use crate::{home, procs, settings, size};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---- Servers

#[derive(Debug, PartialEq)]
struct Port {
    pid: i32,
    name: String,
    ports: BTreeSet<u16>,
    open: bool,
}

/// Reads `lsof -F pcn`: a letter, then the value, one per line.
fn ports_from(text: &str) -> Vec<Port> {
    let mut out: Vec<Port> = Vec::new();
    for line in text
        .lines()
        .filter(|l| l.is_char_boundary(1) && l.len() > 1)
    {
        let (kind, v) = line.split_at(1);
        match (kind, out.last_mut()) {
            ("p", _) => out.push(Port {
                pid: v.parse().unwrap_or(0),
                name: String::new(),
                ports: BTreeSet::new(),
                open: false,
            }),
            ("c", Some(p)) => p.name = v.into(),
            ("n", Some(p)) => {
                if let Some((host, port)) = v.rsplit_once(':') {
                    p.ports.extend(port.parse::<u16>());
                    // Reachable from other devices on the network.
                    p.open |= host == "*";
                }
            }
            _ => {}
        }
    }
    out
}

/// Programs of this user waiting on a port, without macOS's own.
pub fn servers() -> Value {
    let text =
        run("/usr/sbin/lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]).unwrap_or_default();
    let procs = procs::list();
    let rows: Vec<Value> = ports_from(&text)
        .into_iter()
        .filter_map(|p| {
            let path = &procs.iter().find(|x| x.pid == p.pid)?.path;
            let system = ["/System", "/usr/libexec", "/usr/sbin"];
            if system.iter().any(|s| path.starts_with(s)) {
                return None;
            }
            // Ports that apps with a window use among themselves.
            if procs::owner(path).extension().is_some_and(|e| e == "app") {
                return None;
            }
            let folder = procs::working_folder(p.pid).filter(|f| f != Path::new("/"));
            Some(
                json!({"pid": p.pid, "path": path, "name": name_of(path), "ports": p.ports,
                        "open": p.open, "folder": folder, "app": procs::owner(path)}),
            )
        })
        .collect();
    json!(rows)
}

/// Asks one program to stop, if it is still the one that was shown.
pub fn stop(pid: i32, path: &Path) -> bool {
    pid > 1
        && procs::list().iter().any(|p| p.pid == pid && p.path == path)
        && unsafe { libc::kill(pid, libc::SIGTERM) } == 0
}

// ---- Tool versions

/// Where each tool keeps its versions: the tool, its logo, the folder.
const TOOLS: [(&str, &str, &str); 17] = [
    ("Node", "node", ".nvm/versions/node"),
    ("Node", "node", ".local/share/fnm/node-versions"),
    (
        "Node",
        "node",
        "Library/Application Support/fnm/node-versions",
    ),
    ("Node", "node", ".volta/tools/image/node"),
    ("Python", "python", ".pyenv/versions"),
    ("Python", "python", ".local/share/uv/python"),
    ("Ruby", "ruby", ".rbenv/versions"),
    ("Rust", "target", ".rustup/toolchains"),
    ("Flutter", "build", "fvm/versions"),
    ("Java", "java", ".sdkman/candidates/java"),
    ("Java", "java", "Library/Java/JavaVirtualMachines"),
    ("Go", "go", "sdk"),
    (
        "Android platform",
        "android",
        "Library/Android/sdk/platforms",
    ),
    (
        "Android build tools",
        "android",
        "Library/Android/sdk/build-tools",
    ),
    ("Android NDK", "android", "Library/Android/sdk/ndk"),
    (
        "Android emulator system",
        "android",
        "Library/Android/sdk/system-images",
    ),
    ("Deno and Bun", "node", ".bun/versions"),
];

/// The numbers in a name, so that 9 comes before 10.
fn version(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

pub fn versions() -> Value {
    let h = home();
    let mut rows = Vec::new();
    for (tool, logo, place) in TOOLS {
        let read = std::fs::read_dir(h.join(place))
            .into_iter()
            .flatten()
            .flatten();
        let mut all: Vec<PathBuf> = read
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|p| !name_of(p).starts_with('.'))
            .collect();
        // One version alone is simply the tool.
        if all.len() < 2 {
            continue;
        }
        all.sort_by_key(|p| std::cmp::Reverse(version(&name_of(p))));
        rows.extend(
            all.into_iter()
                .enumerate()
                .map(|(i, p)| (tool, logo, p, i == 0)),
        );
    }
    let used: String = [
        ".nvm/alias/default",
        ".pyenv/version",
        ".rbenv/version",
        ".rustup/settings.toml",
        "Library/Android/sdk/ndk/default",
    ]
    .iter()
    .filter_map(|f| std::fs::read_to_string(h.join(f)).ok())
    .collect();
    let paths: Vec<PathBuf> = rows.iter().map(|r| r.2.clone()).collect();
    let sizes = size::measure(&paths, &AtomicBool::new(false), &AtomicU64::new(0));
    rows.iter()
        .zip(sizes)
        .filter(|(_, s)| s.bytes > 0)
        .map(|((tool, logo, path, newest), s)| {
            let name = name_of(path);
            let stays = if used.contains(name.trim_start_matches('v')) {
                Some("the version in use")
            } else {
                newest.then_some("the newest")
            };
            json!({"path": path, "name": name, "title": format!("{tool} {name}"), "logo": logo,
                   "bytes": s.bytes, "folder": true, "lock": stays})
        })
        .collect()
}

// ---- Git projects

/// What is only on this Mac: changed files, commits not pushed, no server at all.
fn at_risk(repo: &Path) -> Option<Value> {
    // One very large project must not hold up all the others.
    let end = Instant::now() + Duration::from_secs(10);
    let git = |args: &[&str]| {
        let mut child = Command::new("/usr/bin/git")
            // Looking must not run a project's own hooks or write to it.
            .args(["-c", "core.fsmonitor=false", "--no-optional-locks", "-C"])
            .arg(repo)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut pipe = child.stdout.take()?;
        let text = std::thread::spawn(move || {
            let mut t = Vec::new();
            pipe.read_to_end(&mut t).map(|_| t)
        });
        let ok = loop {
            match child.try_wait().ok()? {
                Some(s) => break s.success(),
                None if Instant::now() > end => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
                None => std::thread::sleep(Duration::from_millis(3)),
            }
        };
        let text = text.join().ok()?.ok()?;
        ok.then(|| String::from_utf8_lossy(&text).into_owned())
    };
    let lines = |t: Option<String>| t.map_or(0, |t| t.lines().count());
    let changed = lines(git(&["status", "--porcelain"]));
    let remote = lines(git(&["remote"])) > 0;
    let ahead = if remote {
        lines(git(&[
            "log",
            "--branches",
            "--not",
            "--remotes",
            "--format=%h",
        ]))
    } else {
        0
    };
    let stashed = lines(git(&["stash", "list"]));
    let last = git(&["log", "-1", "--format=%ct"]).and_then(|t| t.trim().parse::<i64>().ok());
    if changed + ahead + stashed == 0 && remote {
        return None;
    }
    Some(
        json!({"path": repo, "name": name_of(repo), "changed": changed, "ahead": ahead,
                "stashed": stashed, "remote": remote,
                "days": last.map(|t| (crate::junk::now() - t).max(0) / 86400)}),
    )
}

/// Runs `work` for every item on a few threads and keeps the order.
pub fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(x) = all.get(i) else { break };
                let r = work(x);
                out.lock().unwrap().insert(i, r);
            });
        }
    });
    out.into_inner().unwrap().into_values().collect()
}

static REPOS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn scan() -> Value {
    let repos = crate::clutter::projects();
    let mut risk: Vec<Value> = each(&repos, |r| at_risk(r)).into_iter().flatten().collect();
    let weight = |v: &Value| {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        n("ahead") * 1000 + n("changed") + n("stashed")
    };
    risk.sort_by_key(|v| std::cmp::Reverse(weight(v)));
    let count = repos.len();
    *REPOS.lock().unwrap() = repos;
    json!({"servers": servers(), "versions": versions(), "projects": risk, "count": count,
           "online": settings::online()})
}

// ---- Online, only after consent

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Package {
    from: &'static str,
    name: String,
    version: String,
}

/// Public packages in a `package-lock.json`. Private ones are left out, so
/// their names never leave the Mac.
fn from_npm(text: &str) -> Vec<Package> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let all = v["packages"].as_object();
    all.into_iter()
        .flatten()
        .filter(|(_, p)| {
            p["resolved"]
                .as_str()
                .is_some_and(|r| r.starts_with("https://registry.npmjs.org/"))
        })
        .filter_map(|(path, p)| {
            Some(Package {
                from: "npm",
                name: path.rsplit_once("node_modules/")?.1.into(),
                version: p["version"].as_str()?.into(),
            })
        })
        .collect()
}

/// Public packages in `Cargo.lock` and `uv.lock`.
fn from_toml(text: &str, from: &'static str, public: &str) -> Vec<Package> {
    text.split("[[package]]")
        .skip(1)
        .filter_map(|block| {
            let value = |key: &str| {
                let line = block.lines().find_map(|l| l.strip_prefix(key))?;
                Some(line.trim().trim_matches('"').to_string())
            };
            let source = value("source = ").unwrap_or_default();
            source.contains(public).then_some(Package {
                from,
                name: value("name = ")?,
                version: value("version = ")?,
            })
        })
        .collect()
}

fn packages(repo: &Path) -> Vec<Package> {
    let read = |f: &str| std::fs::read_to_string(repo.join(f)).unwrap_or_default();
    let mut all = from_npm(&read("package-lock.json"));
    all.extend(from_toml(
        &read("Cargo.lock"),
        "crates.io",
        "github.com/rust-lang/crates.io-index",
    ));
    all.extend(from_toml(
        &read("uv.lock"),
        "PyPI",
        "https://pypi.org/simple",
    ));
    all.sort();
    all.dedup();
    all
}

/// Sends a list of names and versions to osv.dev, nothing else.
fn ask_osv(all: &[Package]) -> Option<BTreeMap<Package, Vec<String>>> {
    let mut found = BTreeMap::new();
    for part in all.chunks(1000) {
        let ask: Vec<Value> = part
            .iter()
            .map(
                |p| json!({"package": {"ecosystem": p.from, "name": p.name}, "version": p.version}),
            )
            .collect();
        let mut curl = Command::new("/usr/bin/curl")
            .args([
                "-sS",
                "--fail",
                "--max-time",
                "30",
                "--proto",
                "=https",
                "-A",
                "MojoClean",
            ])
            .args([
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ])
            .arg("https://api.osv.dev/v1/querybatch")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        curl.stdin
            .take()?
            .write_all(json!({ "queries": ask }).to_string().as_bytes())
            .ok()?;
        let out = curl.wait_with_output().ok()?;
        let v: Value = serde_json::from_slice(&out.stdout).ok()?;
        for (p, r) in part.iter().zip(v["results"].as_array()?) {
            let ids: Vec<String> = r["vulns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x["id"].as_str().map(Into::into))
                .collect();
            if !ids.is_empty() {
                found.insert(p.clone(), ids);
            }
        }
    }
    Some(found)
}

fn brew() -> Vec<Value> {
    let Some(brew) = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .find(|b| Path::new(b).exists())
    else {
        return Vec::new();
    };
    let text = run(brew, &["outdated", "--json=v2"]).unwrap_or_default();
    let v: Value = serde_json::from_str(&text[text.find('{').unwrap_or(0)..]).unwrap_or_default();
    ["formulae", "casks"]
        .iter()
        .flat_map(|k| v[*k].as_array().cloned().unwrap_or_default())
        .map(|p| {
            json!({"name": p["name"], "old": p["installed_versions"][0],
                   "new": p["current_version"]})
        })
        .collect()
}

fn npm_globals() -> Vec<Value> {
    let npm = ["/opt/homebrew/bin/npm", "/usr/local/bin/npm"]
        .into_iter()
        .find(|b| Path::new(b).exists());
    let Some(npm) = npm else { return Vec::new() };
    let path = format!(
        "{}:/usr/bin:/bin",
        Path::new(npm).parent().unwrap().display()
    );
    let out = Command::new(npm)
        .args(["outdated", "-g", "--json"])
        .env("PATH", path)
        .current_dir(home())
        .output();
    let v: Value = out.map_or(Value::Null, |o| {
        serde_json::from_slice(&o.stdout).unwrap_or_default()
    });
    v.as_object()
        .into_iter()
        .flatten()
        .map(|(n, p)| json!({"name": n, "old": p["current"], "new": p["latest"]}))
        .collect()
}

/// Updates and known problems. Does nothing until the person agreed.
pub fn online() -> Value {
    if !settings::online() {
        return json!({"error": "not allowed"});
    }
    let repos = REPOS.lock().unwrap().clone();
    let (brew, npm) = std::thread::scope(|s| {
        let b = s.spawn(brew);
        let n = s.spawn(npm_globals);
        (b.join().unwrap_or_default(), n.join().unwrap_or_default())
    });
    let mine = each(&repos, |r| packages(r));
    let mut all: Vec<Package> = mine.iter().flatten().cloned().collect();
    all.sort();
    all.dedup();
    let Some(bad) = ask_osv(&all) else {
        return json!({"brew": brew, "npm": npm, "problems": [], "asked": 0,
                      "error": "osv.dev could not be reached"});
    };
    let problems: Vec<Value> = repos
        .iter()
        .zip(&mine)
        .filter_map(|(repo, list)| {
            let hits: Vec<Value> = list
                .iter()
                .filter_map(|p| Some((p, bad.get(p)?)))
                .map(|(p, ids)| json!({"name": p.name, "version": p.version, "from": p.from, "ids": ids}))
                .collect();
            (!hits.is_empty()).then(|| json!({"path": repo, "name": name_of(repo), "hits": hits}))
        })
        .collect();
    json!({"brew": brew, "npm": npm, "problems": problems, "asked": all.len()})
}

/// What the osv.dev entries say, by id, so nothing is asked twice.
static KNOWN: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

/// Fetches the entries with these ids. Only the ids are sent.
fn learn(ids: Vec<String>) {
    let new: Vec<String> = {
        let known = KNOWN.lock().unwrap();
        let fine = |i: &String| i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        ids.into_iter()
            .filter(|i| fine(i) && !known.contains_key(i))
            .collect()
    };
    let parts: Vec<&[String]> = new.chunks(new.len().div_ceil(8).max(1)).collect();
    let texts = each(&parts, |part| {
        let mut curl = Command::new("/usr/bin/curl");
        curl.args(["-sS", "--fail", "--max-time", "25", "--proto", "=https"]);
        curl.args(["-A", "MojoClean"]);
        curl.args(
            part.iter()
                .map(|i| format!("https://api.osv.dev/v1/vulns/{i}")),
        );
        curl.stderr(Stdio::null()).output().map(|o| o.stdout)
    });
    let mut known = KNOWN.lock().unwrap();
    for text in texts.into_iter().flatten() {
        let all = serde_json::Deserializer::from_slice(&text).into_iter::<Value>();
        for v in all.map_while(Result::ok) {
            if let Some(id) = v["id"].as_str() {
                known.insert(id.into(), v.clone());
            }
        }
    }
}

/// The first repaired version after `have`, as one entry tells it.
fn repaired(entry: &Value, name: &str, have: &str) -> Option<String> {
    let have = version(have);
    let all = entry["affected"].as_array()?.iter();
    all.filter(|a| a["package"]["name"] == name)
        .flat_map(|a| a["ranges"].as_array().into_iter().flatten())
        .filter(|r| r["type"] != "GIT")
        .flat_map(|r| r["events"].as_array().into_iter().flatten())
        .filter_map(|e| e["fixed"].as_str())
        .filter(|f| version(f) > have)
        .min_by_key(|f| version(f))
        .map(Into::into)
}

fn grade(entry: &Value) -> u8 {
    match entry["database_specific"]["severity"].as_str() {
        Some("CRITICAL") => 4,
        Some("HIGH") => 3,
        Some("MODERATE" | "MEDIUM") => 2,
        Some("LOW") => 1,
        _ => 0,
    }
}

/// What is wrong with each package of one project, the worst first, and the
/// version that repairs it.
pub fn problems(hits: &Value) -> Value {
    if !settings::online() {
        return json!({"error": "not allowed"});
    }
    let ids = |h: &Value| -> Vec<String> {
        let all = h["ids"].as_array().into_iter().flatten();
        all.filter_map(|i| i.as_str().map(Into::into)).collect()
    };
    let hits = hits.as_array().cloned().unwrap_or_default();
    let mut all: Vec<String> = hits.iter().flat_map(ids).collect();
    all.sort();
    all.dedup();
    learn(all);
    let known = KNOWN.lock().unwrap();
    let mut rows: Vec<(u8, Value)> = hits
        .iter()
        .filter_map(|h| {
            let (name, have) = (h["name"].as_str()?, h["version"].as_str()?);
            let mut found: Vec<(u8, &Value)> = ids(h)
                .iter()
                .filter_map(|i| known.get(i))
                .filter(|v| v["withdrawn"].is_null())
                .map(|v| (grade(v), v))
                .collect();
            found.sort_by_key(|f| std::cmp::Reverse(f.0));
            let fixes: Option<Vec<String>> =
                found.iter().map(|f| repaired(f.1, name, have)).collect();
            let fix = fixes.and_then(|f| f.into_iter().max_by_key(|f| version(f)));
            let list: Vec<Value> = found
                .iter()
                .map(|(g, v)| {
                    let text = v["summary"].as_str().or(v["details"].as_str());
                    let text: String = text.unwrap_or_default().chars().take(180).collect();
                    json!({"id": v["id"], "grade": g, "what": text})
                })
                .collect();
            let worst = found.first()?.0;
            Some((
                worst,
                json!({"name": name, "version": have, "from": h["from"], "fix": fix,
                       "grade": worst, "list": list}),
            ))
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    if rows.is_empty() {
        return json!({"error": "osv.dev could not be reached"});
    }
    rows.into_iter().map(|r| r.1).collect()
}

/// Finds a developer's program the way their Terminal would.
fn tool(name: &str) -> Option<PathBuf> {
    let h = home();
    let mut places: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin"]
        .map(Into::into)
        .into();
    places.extend([".cargo/bin", ".local/bin", ".volta/bin", ".bun/bin"].map(|p| h.join(p)));
    let nvm = std::fs::read_dir(h.join(".nvm/versions/node"));
    let mut nvm: Vec<PathBuf> = nvm
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    nvm.sort_by_key(|p| std::cmp::Reverse(version(&name_of(p))));
    places.extend(nvm.into_iter().map(|p| p.join("bin")));
    places
        .into_iter()
        .map(|p| p.join(name))
        .find(|p| p.exists())
}

/// The lists that say which versions a project uses.
const LISTS: [&str; 5] = [
    "package.json",
    "package-lock.json",
    "Cargo.lock",
    "uv.lock",
    "pyproject.toml",
];

fn copy_lists(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for f in LISTS {
        if from.join(f).is_file() {
            std::fs::copy(from.join(f), to.join(f))?;
        }
    }
    Ok(())
}

/// Program and arguments that repair packages from one source. Without
/// installed packages only the list is changed, nothing is downloaded.
fn cure(from: &str, repo: &Path, hits: &[Package]) -> Option<(&'static str, Vec<String>)> {
    let mine = hits.iter().filter(|p| p.from == from);
    Some(match from {
        "npm" => {
            let mut a = vec!["audit".into(), "fix".into(), "--no-fund".into()];
            if !repo.join("node_modules").is_dir() {
                a.push("--package-lock-only".into());
            }
            ("npm", a)
        }
        "crates.io" => {
            let each = mine.map(|p| format!("{}@{}", p.name, p.version));
            (
                "cargo",
                std::iter::once("update".into()).chain(each).collect(),
            )
        }
        "PyPI" => {
            let each = mine.flat_map(|p| ["--upgrade-package".into(), p.name.clone()]);
            ("uv", std::iter::once("lock".into()).chain(each).collect())
        }
        _ => return None,
    })
}

/// Repairs what can be repaired without a big jump, inside the project's own
/// folder, and looks again. The old lists are kept in `backup`.
pub fn repair(path: &Path, from: &str) -> Value {
    let fail = |why: &str| json!({ "error": why });
    // Only projects this program found itself, never any path from the page.
    if !settings::online() || !REPOS.lock().unwrap().iter().any(|r| r == path) {
        return fail("This project is not in the list any more. Check again.");
    }
    let bad = |list: &[Package]| ask_osv(list).map(|b| b.into_iter().collect::<Vec<_>>());
    let Some(before) = bad(&packages(path)) else {
        return fail("osv.dev could not be reached.");
    };
    let hits: Vec<Package> = before.iter().map(|b| b.0.clone()).collect();
    let Some((name, args)) = cure(from, path, &hits) else {
        return fail("There is no repair for this kind.");
    };
    let Some(program) = tool(name) else {
        return fail(&format!("{name} was not found on this Mac."));
    };
    let backup = home()
        .join("Library/Application Support/MojoClean/before-repair")
        .join(format!("{}-{}", name_of(path), crate::junk::now()));
    if copy_lists(path, &backup).is_err() {
        return fail("The old list could not be saved first, so nothing was changed.");
    }
    let search = format!("{}:/usr/bin:/bin", program.parent().unwrap().display());
    let run = Command::new(&program)
        .args(&args)
        .env("PATH", search)
        .current_dir(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut run) = run else {
        return fail(&format!("{name} could not be started."));
    };
    let mut said = run.stderr.take().unwrap();
    let words = std::thread::spawn(move || {
        let mut t = Vec::new();
        let _ = said.read_to_end(&mut t);
        String::from_utf8_lossy(&t).into_owned()
    });
    let start = std::time::Instant::now();
    let mut late = false;
    while run.try_wait().is_ok_and(|r| r.is_none()) {
        if start.elapsed().as_secs() > 300 {
            late = true;
            let _ = run.kill();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let words = if late {
        String::new()
    } else {
        words.join().unwrap_or_default()
    };
    // npm also reports failure when only some problems could be repaired, so
    // the list itself tells what happened.
    let Some(after) = bad(&packages(path)) else {
        return fail("Repaired, but osv.dev could not be asked again.");
    };
    let rows: Vec<Value> = after
        .iter()
        .map(|(p, ids)| json!({"name": p.name, "version": p.version, "from": p.from, "ids": ids}))
        .collect();
    let line = words.lines().rev().find(|l| l.contains("rror"));
    json!({"hits": rows, "before": before.len(), "backup": backup, "late": late,
           "said": line.map(|l| l.chars().take(200).collect::<String>())})
}

/// Opens Terminal in a project.
pub fn terminal(path: &Path) {
    if REPOS.lock().unwrap().iter().any(|r| r == path) {
        let mut open = Command::new("/usr/bin/open");
        let _ = open.args(["-a", "Terminal"]).arg(path).status();
    }
}

/// Development only: asks osv.dev about one old public package.
#[cfg(debug_assertions)]
pub fn try_osv() {
    let p = |name: &str, version: &str| Package {
        from: "npm",
        name: name.into(),
        version: version.into(),
    };
    let found = ask_osv(&[p("lodash", "4.17.20"), p("minimist", "1.2.0")]).unwrap();
    let hits: Vec<Value> = found
        .iter()
        .map(|(p, ids)| json!({"name": p.name, "version": p.version, "from": "npm", "ids": ids}))
        .collect();
    println!("{:#}", problems(&json!(hits)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn reads_open_ports() {
        let p = ports_from(
            "p12\ncnode\nf1\nn*:3000\nf2\nn[::1]:3001\np13\ncpostgres\nf4\nn127.0.0.1:5432\n",
        );
        assert_eq!(
            (p.len(), p[0].pid, p[0].open, p[1].open),
            (2, 12, true, false)
        );
        assert_eq!(p[0].ports, BTreeSet::from([3000, 3001]));
    }

    #[test]
    fn private_packages_stay_private() {
        let npm = from_npm(
            r#"{"packages":{"":{"name":"mine"},
            "node_modules/a":{"version":"1.0.0","resolved":"https://registry.npmjs.org/a/-/a-1.0.0.tgz"},
            "node_modules/a/node_modules/@x/b":{"version":"2.0.0","resolved":"https://registry.npmjs.org/@x/b/-/b-2.0.0.tgz"},
            "node_modules/@firm/secret":{"version":"1.0.0","resolved":"https://npm.firm.example/secret.tgz"}}}"#,
        );
        let names: Vec<_> = npm.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a", "@x/b"]);
        let index = "registry+https://github.com/rust-lang/crates.io-index";
        let lock = format!("[[package]]\nname = \"mine\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"libc\"\nversion = \"0.2.1\"\nsource = \"{index}\"\n");
        let cargo = from_toml(&lock, "crates.io", "github.com/rust-lang/crates.io-index");
        assert_eq!((cargo.len(), cargo[0].name.as_str()), (1, "libc"));
    }

    #[test]
    fn repairs_only_the_packages_with_problems() {
        let t = TestDir::new("cure");
        let p = |from, name: &str| Package {
            from,
            name: name.into(),
            version: "1.0.0".into(),
        };
        let hits = [p("npm", "a"), p("crates.io", "b"), p("PyPI", "c")];
        let words = |from| {
            let (program, args) = cure(from, &t.path(""), &hits).unwrap();
            format!("{program} {}", args.join(" "))
        };
        assert_eq!(words("npm"), "npm audit fix --no-fund --package-lock-only");
        assert_eq!(words("crates.io"), "cargo update b@1.0.0");
        assert_eq!(words("PyPI"), "uv lock --upgrade-package c");
        t.file("node_modules/a/x", 1);
        assert_eq!(words("npm"), "npm audit fix --no-fund");
        assert!(cure("other", &t.path(""), &hits).is_none());
        // Not one of the found projects: refused.
        assert!(repair(&t.path(""), "npm")["error"].is_string());
    }

    /// Repairs a real little project made for this test. Needs npm and the network.
    #[test]
    #[ignore = "asks osv.dev and npm"]
    fn repairs_a_real_project() {
        let t = TestDir::new("real-repair");
        std::fs::write(
            t.path("package.json"),
            r#"{"name":"t","version":"1.0.0","dependencies":{"minimist":"^1.2.0"}}"#,
        )
        .unwrap();
        std::fs::write(t.path("package-lock.json"), r#"{"name":"t","version":"1.0.0","lockfileVersion":3,"packages":{"":{"name":"t","version":"1.0.0","dependencies":{"minimist":"^1.2.0"}},"node_modules/minimist":{"version":"1.2.0","resolved":"https://registry.npmjs.org/minimist/-/minimist-1.2.0.tgz"}}}"#).unwrap();
        let repo = t.path("").join(".").components().as_path().to_path_buf();
        REPOS.lock().unwrap().push(repo.clone());
        let r = repair(&repo, "npm");
        println!("{r:#}");
        assert_eq!(
            (r["before"].as_u64(), r["hits"].as_array().unwrap().len()),
            (Some(1), 0)
        );
        let backup = PathBuf::from(r["backup"].as_str().unwrap());
        let kept = std::fs::read_to_string(backup.join("package-lock.json")).unwrap();
        assert!(kept.contains("minimist-1.2.0"));
        std::fs::remove_dir_all(backup).unwrap();
    }

    #[test]
    fn finds_the_repaired_version() {
        let entry = json!({"affected": [
            {"package": {"name": "other"}, "ranges": [{"type": "SEMVER", "events": [{"fixed": "1.0.1"}]}]},
            {"package": {"name": "tool"}, "ranges": [
                {"type": "GIT", "events": [{"fixed": "9f2c"}]},
                {"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.4.0"}]},
                {"type": "SEMVER", "events": [{"introduced": "2.0.0"}, {"fixed": "2.10.1"}]},
                {"type": "SEMVER", "events": [{"introduced": "3.0.0"}, {"fixed": "3.0.2"}]}]}]});
        assert_eq!(repaired(&entry, "tool", "2.9.0").as_deref(), Some("2.10.1"));
        assert_eq!(repaired(&entry, "tool", "1.0.0").as_deref(), Some("1.4.0"));
        assert_eq!(repaired(&entry, "tool", "4.0.0"), None);
    }

    #[test]
    fn newer_versions_come_first() {
        assert!(version("v22.9.0") < version("v22.10.0"));
        assert!(version("android-9") < version("android-35"));
    }
}
