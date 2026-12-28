//! MojoClean: finds what fills and slows a Mac.

mod apps;
mod bar;
mod bulk;
mod changes;
mod clean;
mod clutter;
#[cfg(debug_assertions)]
mod demo;
mod dev;
mod guard;
mod inside;
mod junk;
mod mac;
mod map;
mod now;
mod picked;
mod pop;
mod preview;
mod procs;
mod protect;
mod sense;
mod settings;
mod size;
mod sound;
#[cfg(test)]
mod testdir;
mod whatsapp;
mod window;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn main() {
    // `MojoClean bench <folder>...` times the measuring alone.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "bench") {
        let roots: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
        let start = std::time::Instant::now();
        let r = size::measure(&roots, &AtomicBool::new(false), &AtomicU64::new(0));
        let (files, bytes) = r.iter().fold((0, 0), |t, s| (t.0 + s.files, t.1 + s.bytes));
        println!("{files} files, {bytes} bytes, {:.2?}", start.elapsed());
        return;
    }
    // `MojoClean map <folder>` times Space Map.
    if args.first().is_some_and(|a| a == "map") {
        return map::bench(&args.get(1).map_or_else(home, PathBuf::from));
    }
    if args.len() == 2 && args[0] == "top" {
        return map::top(&PathBuf::from(&args[1]));
    }
    if args.first().is_some_and(|a| a == "squeeze") {
        std::process::exit(i32::from(!sense::squeeze()));
    }
    // `MojoClean audit` lists everything a scan offers, one line each. Removes nothing.
    if args.first().is_some_and(|a| a == "audit") {
        let running = procs::running();
        let scan = |k| junk::scan(k, &AtomicBool::new(false), &AtomicU64::new(0), &[], None);
        for g in scan(junk::Kind::Daily)
            .into_iter()
            .chain(scan(junk::Kind::Developer))
        {
            for i in &g.items {
                println!(
                    "{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
                    g.id,
                    if i.safe {
                        "ticked"
                    } else if i.care {
                        "care"
                    } else {
                        "-"
                    },
                    i.size.bytes,
                    if running.blocks(i) { "in-use" } else { "-" },
                    i.action,
                    clean::verdict(i),
                    i.name,
                    i.path.display()
                );
            }
        }
        return;
    }
    #[cfg(debug_assertions)]
    if let Some(what) = args.first().and_then(|a| a.to_str()) {
        let start = std::time::Instant::now();
        let v = match what {
            "apps" => apps::scan(),
            "daily" => {
                let (stop, seen) = (AtomicBool::new(false), AtomicU64::new(0));
                junk::to_json(&junk::scan(junk::Kind::Daily, &stop, &seen, &[], None))
            }
            "speed" => {
                let t = std::time::Instant::now();
                let s = sense::speed_test(|s| eprintln!("{:.0} {:.0}", s.down, s.up));
                serde_json::json!({"speed": format!("{s:?}"), "seconds": t.elapsed().as_secs_f64()})
            }
            "protect" => protect::scan(),
            "clutter" => clutter::scan(args.get(1).is_some_and(|a| a == "quick")),
            "dev" => dev::scan(),
            "osv" => return dev::try_osv(),
            "pop" => return pop::picture(&args[1].to_string_lossy(), &args[2].to_string_lossy()),
            _ => serde_json::Value::Null,
        };
        if !v.is_null() {
            println!("{v}");
            return eprintln!("{:.1?}", start.elapsed());
        }
    }
    #[cfg(debug_assertions)]
    if args.first().is_some_and(|a| a == "gain") {
        println!(
            "freed {:?}, delay {:?}",
            sense::free_memory(procs::health().memory_total),
            sense::delay()
        );
        return;
    }
    #[cfg(debug_assertions)]
    if args.first().is_some_and(|a| a == "panel") {
        return bar::picture(&args[1].to_string_lossy());
    }
    // A fresh copy of the program sees what macOS allows right now.
    if args.first().is_some_and(|a| a == "access") {
        return println!("{}", junk::full_disk_access());
    }
    // The menu bar icon starts a second copy of the program for the window.
    if args.first().is_some_and(|a| a == "window") || std::env::var_os("MOJO_SHOTS").is_some() {
        return window::run();
    }
    match args.first().and_then(|a| a.to_str()) {
        Some("report") => {}
        // macOS and Xcode add arguments of their own, all starting with a dash.
        Some(word) if !word.starts_with('-') => {
            eprintln!("Unknown command. Try report, audit, bench or map.");
            std::process::exit(2);
        }
        _ => return bar::run(),
    }
    // Read-only report for the terminal.
    let start = std::time::Instant::now();
    static STOP: AtomicBool = AtomicBool::new(false);
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        eprintln!("stopped after 60 s, sizes are incomplete");
        STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let scan = |k| junk::scan(k, &STOP, &AtomicU64::new(0), &[], None);
    let mut groups = scan(junk::Kind::Daily);
    groups.extend(scan(junk::Kind::Developer));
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
