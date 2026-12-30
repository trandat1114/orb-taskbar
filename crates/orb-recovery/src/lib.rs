//! Crash detection, safe mode and explicit restore. The app changes no system state
//! (no shell replacement, no taskbar hiding), so only its own files need recovering.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Consecutive unclean exits after which the next start uses safe defaults.
const SAFE_MODE_AFTER: u32 = 3;

#[derive(Debug, thiserror::Error)]
#[error("could not update {path}: {source}")]
pub struct RecoveryError {
    path: PathBuf,
    #[source]
    source: io::Error,
}

#[derive(Debug)]
pub struct Session {
    marker: PathBuf,
    pub crashes: u32,
}

impl Session {
    /// The marker survives a crash and counts how many happened in a row.
    pub fn begin(directory: &Path) -> Result<Self, RecoveryError> {
        let marker = directory.join("session.lock");
        let crashes = fs::read_to_string(&marker).ok().and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or(0);
        fs::write(&marker, (crashes + 1).to_string())
            .map_err(|source| RecoveryError { path: marker.clone(), source })?;
        Ok(Self { marker, crashes })
    }

    pub fn safe_mode(&self) -> bool {
        self.crashes >= SAFE_MODE_AFTER
    }

    pub fn marker(&self) -> &Path {
        &self.marker
    }

    /// Call on every orderly exit.
    pub fn end(&self) {
        let _ = fs::remove_file(&self.marker);
    }
}

/// Moves settings and positions aside (as `.bak`) so the next load uses defaults.
pub fn restore_defaults(directory: &Path) -> Result<(), RecoveryError> {
    for name in ["settings.json", "position.json"] {
        let path = directory.join(name);
        if path.exists() {
            fs::rename(&path, path.with_extension("json.bak"))
                .map_err(|source| RecoveryError { path, source })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_unclean_exits_enter_safe_mode_and_a_clean_one_resets() {
        let dir = std::env::temp_dir().join(format!("orb-recovery-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for _ in 0..3 {
            assert!(!Session::begin(&dir).unwrap().safe_mode());
        }
        let session = Session::begin(&dir).unwrap();
        assert!(session.safe_mode());
        session.end();
        assert!(!Session::begin(&dir).unwrap().safe_mode());

        fs::write(dir.join("settings.json"), "{}").unwrap();
        restore_defaults(&dir).unwrap();
        assert!(!dir.join("settings.json").exists() && dir.join("settings.json.bak").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
