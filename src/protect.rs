//! Protection: what starts by itself, who made the apps, and whether macOS's
//! own guards are on. It is not an antivirus and never says that it is.

use crate::junk::name_of;
use crate::{apps, dev, home};
use objc2::rc::autoreleasepool;
use objc2_foundation::{ns_string, NSArray, NSDictionary, NSString};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn output(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output();
    out.map_or(String::new(), |o| {
        let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
        t += &String::from_utf8_lossy(&o.stderr);
        t
    })
}

/// The settings page behind each guard.
pub fn pane(which: &str) -> Option<&'static str> {
    Some(match which {
        "vault" => "x-apple.systempreferences:com.apple.preference.security?FileVault",
        "wall" => "x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall",
        "gate" => "x-apple.systempreferences:com.apple.preference.security?General",
        "updates" => "x-apple.systempreferences:com.apple.Software-Update-Settings.extension",
        "login" => "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        _ => return None,
    })
}

fn guards() -> Vec<Value> {
    let tool = "/usr/libexec/ApplicationFirewall/socketfilterfw";
    let setting = |key: &str| {
        let t = output(
            "/usr/bin/defaults",
            &["read", "/Library/Preferences/com.apple.SoftwareUpdate", key],
        );
        t.trim() == "1"
    };
    let row = |id: &str, name: &str, on: bool, yes: &str, no: &str| json!({"pane": id, "name": name, "on": on, "note": if on { yes } else { no }});
    vec![
        row(
            "vault",
            "Disk lock (FileVault)",
            output("/usr/bin/fdesetup", &["status"]).contains("FileVault is On"),
            "Nobody can read your disk without your password.",
            "Anyone who takes this Mac could read your files.",
        ),
        row(
            "wall",
            "Firewall",
            !output(tool, &["--getglobalstate"]).contains("State = 0"),
            "Unknown connections from outside are blocked.",
            "Other devices on a network can reach this Mac.",
        ),
        row(
            "gate",
            "App check (Gatekeeper)",
            output("/usr/sbin/spctl", &["--status"]).contains("assessments enabled"),
            "New apps are checked before they first open.",
            "Apps open without being checked.",
        ),
        row(
            "",
            "System lock (SIP)",
            output("/usr/bin/csrutil", &["status"]).contains("status: enabled"),
            "Nothing can change macOS itself.",
            "Programs could change macOS itself.",
        ),
        row(
            "updates",
            "Security updates",
            setting("CriticalUpdateInstall") && setting("ConfigDataInstall"),
            "Urgent fixes install by themselves.",
            "Urgent fixes wait until you install them.",
        ),
        row(
            "updates",
            "macOS updates",
            setting("AutomaticallyInstallMacOSUpdates"),
            "New versions install by themselves.",
            "You install new versions yourself.",
        ),
    ]
}

#[derive(Debug, PartialEq)]
enum Maker {
    Apple,
    /// Checked by Apple, with the name of the company or person.
    Known(String),
    /// A name that anyone can make up, because Apple does not know it.
    Homemade(String),
    /// No proof of who made it.
    Unknown,
}

/// Reads what `codesign -dvv` prints.
fn maker_from(text: &str) -> Maker {
    let first = text.lines().find_map(|l| l.strip_prefix("Authority="));
    match first {
        Some(a) if a.starts_with("Software Signing") => Maker::Apple,
        Some(a) if a.starts_with("Apple Mac OS Application Signing") => {
            Maker::Known("App Store".into())
        }
        Some(a) => {
            let name = a.split_once(": ").map_or(a, |x| x.1);
            let name = name.rsplit_once(" (").map_or(name, |x| x.0);
            // Only Apple hands out team numbers.
            if text.lines().any(|l| l == "TeamIdentifier=not set") {
                Maker::Homemade(name.into())
            } else {
                Maker::Known(name.into())
            }
        }
        None => Maker::Unknown,
    }
}

fn maker(path: &Path) -> Maker {
    crate::now::on(path);
    maker_from(&output(
        "/usr/bin/codesign",
        &["-dvv", &path.to_string_lossy()],
    ))
}

/// The program a startup file runs.
fn program(plist: &Path) -> Option<PathBuf> {
    autoreleasepool(|_| {
        let file = NSString::from_str(&plist.to_string_lossy());
        // SAFETY: every key is read as text, and every value is checked before use.
        #[allow(deprecated)]
        let d = unsafe { NSDictionary::<NSString>::dictionaryWithContentsOfFile(&file) }?;
        let text = |o: objc2::rc::Retained<objc2::runtime::AnyObject>| {
            o.downcast::<NSString>().ok().map(|s| s.to_string())
        };
        let one = d.objectForKey(ns_string!("Program")).and_then(text);
        let many = d
            .objectForKey(ns_string!("ProgramArguments"))
            .and_then(|a| a.downcast::<NSArray>().ok())
            .and_then(|a| a.firstObject())
            .and_then(text);
        one.or(many).map(PathBuf::from)
    })
}

fn starters() -> Vec<Value> {
    let own = home().join("Library/LaunchAgents");
    let places = [
        own.clone(),
        "/Library/LaunchAgents".into(),
        "/Library/LaunchDaemons".into(),
    ];
    let files: Vec<PathBuf> = places
        .iter()
        .filter_map(|p| std::fs::read_dir(p).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "plist"))
        .collect();
    let mut rows = dev::each(&files, |f| {
        let program = program(f);
        let missing = program
            .as_ref()
            .is_some_and(|p| p.is_absolute() && !p.exists());
        // A shell or an interpreter says nothing about the script it runs.
        let shell = program.as_ref().is_some_and(|p| {
            ["/bin", "/usr/bin", "/sbin", "/usr/sbin"]
                .iter()
                .any(|d| p.parent() == Some(Path::new(d)))
        });
        let brewed = program
            .as_ref()
            .is_some_and(|p| p.starts_with("/opt/homebrew") || p.starts_with("/usr/local/opt"));
        let tool = program.as_ref().and_then(|p| p.file_name()?.to_str());
        let shell = shell
            || tool.is_some_and(|t| {
                let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
                ["node", "python", "ruby", "deno", "bun", "bash", "zsh"].contains(&t)
            });
        let who = match &program {
            Some(p) if !missing && !shell => maker(p),
            _ => Maker::Unknown,
        };
        let (state, note) = match who {
            _ if missing => (
                "broken",
                "Its program is gone, so it does nothing.".to_string(),
            ),
            _ if shell => ("script", "Runs a script on this Mac.".into()),
            Maker::Unknown if brewed => ("known", "Installed with Homebrew".into()),
            Maker::Apple => ("known", "From Apple".into()),
            Maker::Known(n) => ("known", format!("From {n}")),
            Maker::Homemade(n) => (
                "unknown",
                format!("Signed as “{n}”, a name Apple does not know."),
            ),
            Maker::Unknown => ("unknown", "Nobody signed this program.".into()),
        };
        let name = name_of(f);
        json!({"path": f, "name": name.trim_end_matches(".plist"), "state": state, "note": note,
               "program": program, "bytes": f.metadata().map_or(0, |m| m.len()), "folder": false,
               "lock": (!f.starts_with(&own)).then_some("only an administrator can remove it")})
    });
    let order = |v: &Value| match v["state"].as_str() {
        Some("broken") => 0,
        Some("unknown") => 1,
        Some("script") => 2,
        _ => 3,
    };
    rows.sort_by_key(order);
    rows
}

pub fn scan() -> Value {
    let (guards, starters, makers) = std::thread::scope(|s| {
        let g = s.spawn(guards);
        let l = s.spawn(starters);
        let list = apps::places();
        let m = dev::each(&list, |p| maker(p));
        let unknown: Vec<Value> = list
            .iter()
            .zip(m)
            .filter(|(_, m)| matches!(m, Maker::Unknown | Maker::Homemade(_)))
            .map(|(p, m)| json!({"path": p, "signed": if let Maker::Homemade(n) = m { Some(n) } else { None }, "name": name_of(p).trim_end_matches(".app")}))
            .collect();
        (
            g.join().unwrap_or_default(),
            l.join().unwrap_or_default(),
            unknown,
        )
    });
    json!({"guards": guards, "starters": starters, "unsigned": makers})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_who_signed() {
        let t = "Identifier=x\nAuthority=Developer ID Application: Spotify (2FNC3A47ZF)\nAuthority=Apple Root CA\n";
        assert_eq!(maker_from(t), Maker::Known("Spotify".into()));
        assert_eq!(maker_from("Authority=Software Signing\n"), Maker::Apple);
        let own = "Authority=Somebody\nTeamIdentifier=not set\n";
        assert_eq!(maker_from(own), Maker::Homemade("Somebody".into()));
        assert_eq!(
            maker_from("Signature=adhoc\nTeamIdentifier=not set\n"),
            Maker::Unknown
        );
        assert_eq!(
            maker_from("x: code object is not signed at all\n"),
            Maker::Unknown
        );
    }
}
