//! The few choices MojoClean remembers.

use std::path::PathBuf;

fn file(name: &str) -> Option<PathBuf> {
    Some(crate::clean::history().parent()?.join(name))
}

fn is_set(name: &str) -> bool {
    file(name).is_some_and(|f| f.exists())
}

fn set(name: &str, on: bool) {
    let Some(file) = file(name) else { return };
    if on {
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        let _ = std::fs::write(file, "");
    } else {
        let _ = std::fs::remove_file(file);
    }
}

/// The dark look is the standard one; `light` is there when light was chosen.
pub fn dark() -> bool {
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var_os("MOJO_DARK") {
        return v == "1";
    }
    !is_set("light")
}

pub fn set_dark(on: bool) {
    set("light", !on);
}

/// Sounds are on; `quiet` is there when they were switched off.
pub fn sounds() -> bool {
    !is_set("quiet")
}

pub fn set_sounds(on: bool) {
    set("quiet", !on);
}

/// May the Developer page ask package servers? Never without a yes.
pub fn online() -> bool {
    is_set("online")
}

pub fn set_online(on: bool) {
    set("online", on);
}
