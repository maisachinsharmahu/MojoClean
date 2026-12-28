//! Development only: with `MOJO_DEMO=1` every answer comes from an invented
//! Mac (`demo/data.json`). Nothing real is read, shown or removed, so pictures
//! made this way are safe to share.

use crate::{mac, now};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../demo/data.json")).expect("demo/data.json is valid")
});

pub fn on() -> bool {
    std::env::var_os("MOJO_DEMO").is_some()
}

pub fn data() -> &'static Value {
    &DATA
}

/// Lets a scan take a moment, naming only invented files.
fn pretend(tenths: u64) {
    const FILES: [&str; 5] = [
        "Library/Caches/com.example.studionorth/preview-0412.cache",
        "Library/Caches/com.example.fernweh/tiles/11-1204.png",
        "Pictures/IMG_2041.heic",
        "Movies/lake sunset.mov",
        "Downloads/sound pack.zip",
    ];
    for n in 0..tenths * 10 {
        now::at(731, || {
            PathBuf::from("/Users/maya").join(FILES[n as usize / 7 % FILES.len()])
        });
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What the real command would say on the invented Mac.
pub fn answer(v: &Value) -> Value {
    let part = |name: &str| DATA[name].clone();
    match v["cmd"].as_str().unwrap_or_default() {
        "scan" => {
            pretend(45);
            part(if v["developer"] == true {
                "developer"
            } else {
                "daily"
            })
        }
        "apps" => {
            let ids = v["ids"].as_array().into_iter().flatten();
            ids.filter_map(|id| {
                let id = id.as_str()?;
                let known = &DATA["icons"][id];
                let own = id.starts_with("/System/") || id == "/Applications/Safari.app";
                let icon = if known.is_array() {
                    known.clone()
                } else if own {
                    json!(mac::app(id)?)
                } else {
                    return None;
                };
                Some((id.to_string(), icon))
            })
            .collect::<serde_json::Map<_, _>>()
            .into()
        }
        "check" => {
            let list = v["paths"].as_array().into_iter().flatten();
            list.map(|p| json!({"path": p, "bytes": 0, "refuse": null, "note": null}))
                .collect()
        }
        "repair" => {
            pretend(15);
            json!({"before": 2, "late": false, "said": null,
                   "hits": [{"name": "demo-router", "version": "0.9.4", "from": "npm"}]})
        }
        "problems" => json!([
            {"name": "example-parser", "version": "2.1.0", "from": "npm", "fix": "2.1.4", "grade": 4, "list": [
                {"id": "DEMO-0001", "grade": 4, "what": "A crafted file can run its own commands"},
                {"id": "DEMO-0002", "grade": 2, "what": "Very long lines make it hang"}]},
            {"name": "demo-router", "version": "0.9.4", "from": "npm", "fix": null, "grade": 1, "list": [
                {"id": "DEMO-0003", "grade": 1, "what": "A link can lead to another website"}]}
        ]),
        "inside" => {
            let row = |name: &str, bytes: u64, files: u64| json!({"name": name, "folder": files > 1, "bytes": bytes, "files": files});
            let items = match v["within"].as_str().unwrap_or_default() {
                "" => vec![
                    row("Lake house", 7_610_000_000, 214),
                    row("Paper boats", 940_000_000, 96),
                    row("read me first.txt", 2_400, 1),
                ],
                _ => vec![
                    row("evening on the water.mov", 6_480_000_000, 1),
                    row("Photos", 610_000_000, 188),
                    row("guest list.pdf", 1_900_000, 1),
                ],
            };
            json!({"items": items, "more": 0, "bytes": 8_550_002_400u64, "files": 311, "secret": false})
        }
        "clean" => {
            let bytes = DATA["daily"]["safeBytes"].clone();
            json!({"freed": bytes, "trashed": 0, "errors": [], "failed": 0, "done": v["ids"]})
        }
        name @ ("protect" | "installed" | "clutter" | "dev") => {
            pretend(12);
            part(name)
        }
        "health" if std::env::var_os("MOJO_ACCESS").is_some() => {
            let mut v = part("health");
            v["health"]["fullDiskAccess"] = json!(false);
            v["health"]["access"] = json!(std::env::var("MOJO_ACCESS").unwrap());
            v
        }
        name @ ("health" | "space" | "servers" | "online") => part(name),
        _ => Value::Null,
    }
}
