//! Optional, bounded file index. No full-disk scan, never per keystroke.

use std::fs;
use std::path::{Path, PathBuf};

use orb_core::search::{Action, Item, ItemKind};

const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 4;
const HIDDEN_OR_SYSTEM_OR_LINK: u32 = 0x2 | 0x4 | 0x400;

pub fn scan_files(roots: &[PathBuf]) -> Vec<Item> {
    let mut items = Vec::new();
    for root in roots {
        walk(root, 0, &mut items);
    }
    items
}

fn walk(directory: &Path, depth: usize, items: &mut Vec<Item>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        if items.len() >= MAX_FILES {
            return;
        }
        let Ok(meta) = entry.metadata() else { continue };
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & HIDDEN_OR_SYSTEM_OR_LINK != 0
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            if depth < MAX_DEPTH
                && !matches!(
                    name.as_str(),
                    "node_modules" | "target" | "bin" | "obj" | ".git"
                )
            {
                walk(&entry.path(), depth + 1, items);
            }
            continue;
        }
        let path = entry.path().to_string_lossy().into_owned();
        let action = Action::Open {
            target: path.clone(),
            args: String::new(),
        };
        items.push(
            Item::new(format!("file:{path}"), name, ItemKind::File, action)
                .subtitle(directory.to_string_lossy())
                .icon(path),
        );
    }
}
