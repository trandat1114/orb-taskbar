//! Where files are kept: settings roam with the user, everything else belongs to this machine.

use std::path::{Path, PathBuf};
use std::{fs, io};

use anyhow::Context;

const FOLDER: &str = "OrbTaskbar";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folders {
    /// `settings.json`.
    pub settings: PathBuf,
    /// Positions, recent apps, the app cache, logs and recovery state.
    pub local: PathBuf,
}

impl Folders {
    /// Both in one place: portable copies and `--data-dir`.
    pub fn single(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        Ok(Self {
            settings: path.clone(),
            local: path,
        })
    }

    pub fn of_user() -> anyhow::Result<Self> {
        let folder = |name: &str| -> anyhow::Result<PathBuf> {
            let base = std::env::var_os(name).with_context(|| format!("{name} is not set"))?;
            Ok(std::path::absolute(base)?.join(FOLDER))
        };
        Ok(Self {
            settings: folder("APPDATA")?,
            local: folder("LOCALAPPDATA")?,
        })
    }

    pub fn create(&self) -> io::Result<()> {
        fs::create_dir_all(&self.settings)?;
        fs::create_dir_all(&self.local)
    }

    /// Moves the machine's files that versions up to 0.2.1 kept beside the settings.
    /// A file already in the new place wins and the old one is left alone.
    /// Returns what could not be moved; it is tried again on the next start.
    pub fn migrate(&self) -> Vec<(PathBuf, io::Error)> {
        if self.settings == self.local {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(&self.settings) else {
            return Vec::new();
        };
        let mut failed = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let target = self.local.join(&name);
            if !name.to_str().is_some_and(is_local) || target.exists() {
                continue;
            }
            if let Err(error) = move_file(&entry.path(), &target) {
                failed.push((entry.path(), error));
            }
        }
        failed
    }
}

fn is_local(name: &str) -> bool {
    let base = name
        .strip_suffix(".bad")
        .or_else(|| name.strip_suffix(".bak"))
        .unwrap_or(name);
    matches!(
        base,
        "position.json" | "recent.json" | "apps.json" | "session.lock" | "taskbar.state"
    ) || (name.starts_with("orb.") && name.ends_with(".log"))
}

fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // A redirected roaming folder can be on another volume, where renaming fails.
    if let Err(error) = fs::copy(from, to) {
        let _ = fs::remove_file(to); // a partial copy would win on the next start
        return Err(error);
    }
    fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_moves_only_local_files_and_never_overwrites() {
        let root = std::env::temp_dir().join(format!("orb-storage-{}", std::process::id()));
        let folders = Folders {
            settings: root.join("roaming"),
            local: root.join("local"),
        };
        folders.create().unwrap();
        let moved = [
            "position.json",
            "position.json.bak",
            "apps.json",
            "apps.json.bad",
            "session.lock",
            "taskbar.state",
            "orb.2026-12-30.log",
        ];
        let kept = [
            "settings.json",
            "settings.json.bak",
            "settings.json.bad",
            "mine.txt",
        ];
        for name in moved.iter().chain(&kept).chain(&["recent.json"]) {
            fs::write(folders.settings.join(name), name).unwrap();
        }
        fs::write(folders.local.join("recent.json"), "newer").unwrap();

        assert!(folders.migrate().is_empty());
        for name in moved {
            assert!(!folders.settings.join(name).exists(), "{name}");
            assert_eq!(fs::read_to_string(folders.local.join(name)).unwrap(), name);
        }
        for name in kept {
            assert!(folders.settings.join(name).exists(), "{name}");
            assert!(!folders.local.join(name).exists(), "{name}");
        }
        assert!(folders.settings.join("recent.json").exists());
        let recent = fs::read_to_string(folders.local.join("recent.json")).unwrap();
        assert_eq!(recent, "newer");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_single_folder_is_left_as_it_is() {
        let root = std::env::temp_dir().join(format!("orb-single-{}", std::process::id()));
        let folders = Folders::single(&root).unwrap();
        folders.create().unwrap();
        fs::write(root.join("position.json"), "{}").unwrap();
        assert!(folders.migrate().is_empty());
        assert!(root.join("position.json").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
