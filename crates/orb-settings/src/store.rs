use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not access the file: {0}")]
    Io(#[from] io::Error),
    #[error("could not serialise: {0}")]
    Json(#[from] serde_json::Error),
}

/// A missing file gives the default; a corrupt one is kept as `.bad` and replaced by the default.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else {
        return T::default();
    };
    // Tolerate the BOM that some Windows editors add.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(bytes).unwrap_or_else(|_| {
        let _ = fs::copy(path, path.with_extension("json.bad"));
        T::default()
    })
}

/// Write-to-temporary, flush, then rename: a crash never leaves a truncated file.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PinnedApp, Settings};

    #[test]
    fn round_trips_and_survives_a_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("orb-store-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = Settings {
            diameter: 60,
            pinned: vec![PinnedApp {
                id: "id".into(),
                name: "Name".into(),
            }],
            ..Settings::default()
        };
        save(&path, &settings).unwrap();
        save(&path, &settings).unwrap(); // replacing an existing file
        assert_eq!(load::<Settings>(&path), settings);

        fs::write(&path, "{ not json").unwrap();
        assert_eq!(load::<Settings>(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
