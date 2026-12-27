//! MojoClean: finds what fills and slows a Mac.

mod bulk;
mod clean;
mod junk;
mod mac;
mod procs;
mod size;
#[cfg(test)]
mod testdir;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn main() {
    // Read-only report for the terminal.
    let start = std::time::Instant::now();
    static STOP: AtomicBool = AtomicBool::new(false);
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        eprintln!("stopped after 60 s, sizes are incomplete");
        STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let groups = junk::scan(&STOP, &AtomicU64::new(0), &[]);
    let gb = |b: u64| b as f64 / 1e9;
    for g in &groups {
        println!("{:8.2} GB  {}", gb(g.bytes()), g.title);
        for i in g.items.iter().take(6) {
            println!(
                "      {} {:7.2}  {}  {}",
                if i.safe { "x" } else { " " },
                gb(i.size.bytes),
                i.name,
                i.note
            );
        }
    }
    let v = junk::to_json(&groups);
    println!(
        "total {:.1} GB, picked {:.1} GB, {:.1?}",
        gb(v["bytes"].as_u64().unwrap_or(0)),
        gb(v["safeBytes"].as_u64().unwrap_or(0)),
        start.elapsed()
    );
    for a in procs::heavy(std::time::Duration::from_millis(700))
        .iter()
        .take(6)
    {
        println!(
            "{:7.0} MB {:5}% {}",
            a["memory"].as_u64().unwrap_or(0) as f64 / 1e6,
            a["cpu"],
            a["name"]
        );
    }
    println!("{}", procs::health().json());
}
