//! Extra proof that a project folder is only build output: nothing in it was
//! committed, and nothing in it is a finished app somebody may still need.

use std::path::{Path, PathBuf};

/// Folders that hold build output, and the file next to them that proves it:
/// (folder, proof, what it is, how to get it back)
pub const BUILD_DIRS: [(&str, &str, &str, &str); 8] = [
    (
        "node_modules",
        "package.json",
        "Node packages",
        "Run your install command to get it back.",
    ),
    (
        ".next",
        "package.json",
        "Next.js build",
        "Rebuilt by the next build.",
    ),
    (
        ".turbo",
        "package.json",
        "Turborepo cache",
        "Rebuilt by the next build.",
    ),
    (
        "target",
        "Cargo.toml",
        "Rust build",
        "Rebuilt by the next build.",
    ),
    (
        "build",
        "pubspec.yaml",
        "Flutter build",
        "Rebuilt by the next build.",
    ),
    (
        ".dart_tool",
        "pubspec.yaml",
        "Dart build cache",
        "Rebuilt by the next build.",
    ),
    (
        "Pods",
        "Podfile",
        "iOS packages",
        "Run 'pod install' to get it back.",
    ),
    (
        ".gradle",
        "settings.gradle",
        "Android build cache",
        "Rebuilt by the next build.",
    ),
];

/// Is this still a folder that a tool made and can make again?
pub fn is_build_folder(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    path.join("pyvenv.cfg").is_file()
        || BUILD_DIRS.iter().any(|(dir, proof, ..)| {
            path.file_name().is_some_and(|n| n == *dir) && parent.join(proof).is_file()
        })
}

/// The top folder of the Git project a path belongs to, and its `.git`.
pub fn repo_of(path: &Path) -> Option<(PathBuf, PathBuf)> {
    path.ancestors().skip(1).find_map(|dir| {
        let git = dir.join(".git");
        if git.is_dir() {
            return Some((dir.to_path_buf(), git));
        }
        // Worktrees and submodules keep a file that says where the rest is.
        let text = std::fs::read_to_string(&git).ok()?;
        let to = dir.join(text.strip_prefix("gitdir:")?.trim());
        Some((dir.to_path_buf(), to))
    })
}

/// Does this Git index hold any file inside `folder` (relative to the project)?
/// When the index cannot be understood, the answer is yes.
pub fn index_has(index: &[u8], folder: &str) -> bool {
    if index.len() < 12 {
        return false;
    }
    let version = u32::from_be_bytes([index[4], index[5], index[6], index[7]]);
    if &index[..4] != b"DIRC" || !(2..=4).contains(&version) {
        return true;
    }
    if version == 4 {
        // Names are shortened, so look for the last folder name alone.
        let last = folder.rsplit('/').next().unwrap_or(folder);
        return find(index, last.as_bytes(), 0).is_some();
    }
    let needle = format!("{folder}/");
    let mut from = 12;
    while let Some(at) = find(index, needle.as_bytes(), from) {
        // A name starts right after two bytes that hold its length.
        let length = index[at..]
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(0)
            .min(0xfff);
        let said = |i: usize| (u16::from_be_bytes([index[i], index[i + 1]]) & 0xfff) as usize;
        if said(at - 2) == length || said(at - 4) == length {
            return true;
        }
        from = at + 1;
    }
    false
}

fn find(all: &[u8], part: &[u8], from: usize) -> Option<usize> {
    let rest = all.get(from..)?;
    let at = unsafe {
        libc::memmem(
            rest.as_ptr().cast(),
            rest.len(),
            part.as_ptr().cast(),
            part.len(),
        )
    };
    (!at.is_null()).then(|| from + (at as usize - rest.as_ptr() as usize))
}

/// Were files in this folder committed? Then it is your work, not leftovers.
pub fn committed(path: &Path) -> bool {
    let Some((top, git)) = repo_of(path) else {
        return false;
    };
    let Ok(rest) = path.strip_prefix(&top) else {
        return true;
    };
    match std::fs::read(git.join("index")) {
        Ok(index) => index_has(&index, &rest.to_string_lossy()),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// A finished app inside a build folder, for example the APK you shipped.
pub fn finished_app(build: &Path) -> Option<String> {
    let mut todo = vec![(build.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let low = name.to_lowercase();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                let skip = low.ends_with(".app")
                    || ["intermediates", "deps", "incremental", "node_modules"].contains(&&*low);
                if depth < 6 && !skip {
                    todo.push((e.path(), depth + 1));
                }
            } else if [".ipa", ".aab", ".jks", ".keystore", ".dmg", ".pkg"]
                .iter()
                .any(|x| low.ends_with(x))
                || (low.ends_with(".apk") && low.contains("release"))
            {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;
    use std::process::Command;

    #[test]
    fn committed_folders_are_recognised() {
        let t = TestDir::new("committed");
        t.file("app/package.json", 5);
        t.file("app/node_modules/x/i.js", 5);
        t.file("other/package.json", 5);
        t.file("other/node_modules/x/i.js", 5);
        t.file("deep/app/node_modules/y.js", 5);
        let git = |args: &[&str]| {
            assert!(Command::new("git")
                .arg("-C")
                .arg(t.path(""))
                .args(args)
                .output()
                .unwrap()
                .status
                .success());
        };
        git(&["init", "-q"]);
        assert!(!committed(&t.path("app/node_modules")), "no index yet");
        git(&["add", "-f", "app", "deep"]);
        assert!(committed(&t.path("app/node_modules")));
        assert!(committed(&t.path("deep/app/node_modules")));
        assert!(!committed(&t.path("other/node_modules")));
        git(&["update-index", "--index-version", "4"]);
        assert!(committed(&t.path("app/node_modules")));
    }

    #[test]
    fn a_path_that_only_ends_the_same_is_not_a_match() {
        let t = TestDir::new("suffix");
        t.file("web/node_modules/x.js", 5);
        t.file("node_modules/x.js", 5);
        for args in [vec!["init", "-q"], vec!["add", "-f", "web"]] {
            Command::new("git")
                .arg("-C")
                .arg(t.path(""))
                .args(args)
                .output()
                .unwrap();
        }
        assert!(committed(&t.path("web/node_modules")));
        assert!(!committed(&t.path("node_modules")));
    }

    #[test]
    fn finds_a_shipped_app() {
        let t = TestDir::new("shipped");
        t.file("build/app/outputs/apk/release/app-release.apk", 5);
        t.file("debug/app/outputs/apk/debug/app-debug.apk", 5);
        assert_eq!(
            finished_app(&t.path("build")).as_deref(),
            Some("app-release.apk")
        );
        assert_eq!(finished_app(&t.path("debug")), None);
    }
}
