//! The few choices MojoClean remembers.

use std::path::PathBuf;

/// The dark look is the standard one. This file is there when light was chosen.
fn light_file() -> Option<PathBuf> {
    Some(crate::clean::history().parent()?.join("light"))
}

pub fn dark() -> bool {
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var_os("MOJO_DARK") {
        return v == "1";
    }
    !light_file().is_some_and(|f| f.exists())
}

pub fn set_dark(on: bool) {
    let Some(file) = light_file() else { return };
    if on {
        let _ = std::fs::remove_file(file);
    } else {
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        let _ = std::fs::write(file, "");
    }
}
