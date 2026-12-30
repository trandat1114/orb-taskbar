//! Cached search sources: installed apps, Windows settings, commands, files and recents.

mod commands;
mod files;

pub use commands::{system_commands, windows_settings};
pub use files::scan_files;

use std::path::Path;

use orb_core::search::{Action, Item, ItemKind};
use orb_core::system::InstalledApp;
use serde::{Deserialize, Serialize};

const RECENT_CAPACITY: usize = 8;

/// Shell parsing name for an app id, or the path itself.
pub fn shell_source(id: &str) -> String {
    if Path::new(id).is_absolute() {
        id.to_string()
    } else {
        format!(r"shell:AppsFolder\{id}")
    }
}

pub fn app_item(key: &str, name: &str, target: &str, kind: ItemKind) -> Item {
    let action = Action::App {
        key: key.into(),
        name: name.into(),
        target: target.into(),
    };
    let item = Item::new(format!("app:{key}"), name, kind, action);
    if target.is_empty() {
        item
    } else {
        item.icon(shell_source(target))
    }
}

pub fn installed_items(apps: &[InstalledApp]) -> Vec<Item> {
    apps.iter()
        .map(|a| app_item(&a.id, &a.name, &a.id, ItemKind::Installed))
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Recent {
    pub key: String,
    pub name: String,
    pub target: String,
}

/// Most recently used first, bounded.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecentList(pub Vec<Recent>);

impl RecentList {
    pub fn touch(&mut self, recent: Recent) {
        self.0.retain(|r| !r.key.eq_ignore_ascii_case(&recent.key));
        self.0.insert(0, recent);
        self.0.truncate(RECENT_CAPACITY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_is_most_recent_first_and_bounded() {
        let mut list = RecentList::default();
        let recent = |k: &str| Recent {
            key: k.into(),
            name: "n".into(),
            target: "t".into(),
        };
        for i in 0..20 {
            list.touch(recent(&format!("k{i}")));
        }
        list.touch(recent("K15"));
        assert_eq!(list.0.len(), RECENT_CAPACITY);
        assert_eq!(list.0[0].key, "K15");
        assert_eq!(
            list.0
                .iter()
                .filter(|r| r.key.eq_ignore_ascii_case("k15"))
                .count(),
            1
        );
    }

    #[test]
    fn ids_and_paths_resolve_to_shell_sources() {
        assert_eq!(shell_source("Vendor.App"), r"shell:AppsFolder\Vendor.App");
        assert_eq!(shell_source(r"C:\a.exe"), r"C:\a.exe");
    }
}
