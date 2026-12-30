//! Groups windows by application and decides what a click should do.

use std::collections::{HashMap, HashSet};

use orb_core::system::{InstalledApp, WindowId, WindowSnapshot};

#[derive(Clone, Debug)]
pub struct AppGroup {
    pub key: String,
    pub name: String,
    pub launch_target: String,
    /// Most recently used first (Z-order).
    pub windows: Vec<WindowSnapshot>,
}

/// Programs that host many unrelated shortcuts; their path says nothing about the app.
const HOSTS: [&str; 7] = [
    "explorer.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "mmc.exe",
    "rundll32.exe",
    "msiexec.exe",
];

/// Explorer folder windows often carry no AppUserModelID of their own.
const EXPLORER_ID: &str = "microsoft.windows.explorer";

#[derive(Default)]
pub struct Identifier {
    ambiguous: HashSet<String>,
    by_id: HashMap<String, (String, String)>,
    by_target: HashMap<String, (String, String)>,
}

impl Identifier {
    pub fn new(installed: &[InstalledApp]) -> Self {
        let mut this = Self::default();
        for app in installed {
            let entry = (app.id.clone(), app.name.clone());
            this.by_id
                .entry(app.id.to_lowercase())
                .or_insert_with(|| entry.clone());
            if let Some(target) = app.target.as_deref().filter(|t| !t.is_empty()) {
                let target = target.to_lowercase();
                let file = target.rsplit(['\\', '/']).next().unwrap_or_default();
                if HOSTS.contains(&file) || this.by_target.insert(target.clone(), entry).is_some() {
                    this.ambiguous.insert(target);
                }
            }
        }
        this
    }

    /// Returns `(key, name, launch target)`, preferring the installed app identity.
    pub fn identify(&self, window: &WindowSnapshot) -> (String, String, String) {
        let exe = window.exe.as_ref().map(|e| e.to_lowercase());
        let by_path = |e: &String| {
            let explorer = e
                .ends_with("\\explorer.exe")
                .then(|| self.by_id.get(EXPLORER_ID))
                .flatten();
            let target = (!self.ambiguous.contains(e))
                .then(|| self.by_target.get(e))
                .flatten();
            explorer.or(target).or_else(|| self.by_id.get(e))
        };
        let found = window
            .app_id
            .as_ref()
            .and_then(|id| self.by_id.get(&id.to_lowercase()))
            .or_else(|| exe.as_ref().and_then(by_path));
        match found {
            Some((id, name)) => (id.clone(), name.clone(), id.clone()),
            None => {
                let target = window
                    .app_id
                    .clone()
                    .or_else(|| window.exe.clone())
                    .unwrap_or_default();
                let key = if target.is_empty() {
                    format!("window:{}", window.id.0)
                } else {
                    target.clone()
                };
                (key, window.name.clone(), target)
            }
        }
    }

    pub fn group(&self, windows: Vec<WindowSnapshot>) -> Vec<AppGroup> {
        let mut groups: Vec<AppGroup> = Vec::new();
        for window in windows {
            let (key, name, launch_target) = self.identify(&window);
            match groups.iter_mut().find(|g| g.key.eq_ignore_ascii_case(&key)) {
                Some(group) => group.windows.push(window),
                None => groups.push(AppGroup {
                    key,
                    name,
                    launch_target,
                    windows: vec![window],
                }),
            }
        }
        groups
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveBehavior {
    Minimize,
    DoNothing,
    Cycle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Launch,
    Activate(WindowId),
    Minimize(WindowId),
}

/// No outcome closes or terminates anything.
pub fn decide(
    windows: &[WindowSnapshot],
    active: Option<WindowId>,
    behavior: ActiveBehavior,
) -> Command {
    let Some(first) = windows.first() else {
        return Command::Launch;
    };
    let Some(current) = windows
        .iter()
        .find(|w| Some(w.id) == active && !w.minimized)
    else {
        return Command::Activate(first.id);
    };
    match behavior {
        ActiveBehavior::Minimize => Command::Minimize(current.id),
        ActiveBehavior::Cycle => Command::Activate(windows.last().unwrap_or(current).id),
        ActiveBehavior::DoNothing => Command::Activate(current.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64, exe: &str, minimized: bool) -> WindowSnapshot {
        WindowSnapshot {
            id: WindowId(id),
            title: format!("w{id}"),
            app_id: None,
            exe: Some(exe.into()),
            name: "Fallback".into(),
            minimized,
        }
    }

    #[test]
    fn windows_group_under_the_installed_app() {
        let installed = [InstalledApp {
            id: "Vendor.Editor".into(),
            name: "Editor".into(),
            target: Some(r"C:\e.exe".into()),
        }];
        let groups = Identifier::new(&installed).group(vec![
            window(1, r"C:\E.EXE", false),
            window(2, r"C:\other.exe", false),
            window(3, r"C:\e.exe", false),
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(
            (groups[0].name.as_str(), groups[0].windows.len()),
            ("Editor", 2)
        );
        assert_eq!(groups[1].name, "Fallback");
    }

    #[test]
    fn shortcuts_to_a_host_program_do_not_claim_its_windows() {
        let app = |id: &str, name: &str, target: &str| InstalledApp {
            id: id.into(),
            name: name.into(),
            target: Some(target.into()),
        };
        let explorer = r"C:\Windows\explorer.exe";
        let installed = [
            app("Kit.Folder", "Development Kit", explorer),
            app("Microsoft.Windows.Explorer", "File Explorer", ""),
            app("One", "One", r"C:\shared.exe"),
            app("Two", "Two", r"C:\shared.exe"),
        ];
        let identifier = Identifier::new(&installed);
        assert_eq!(
            identifier.identify(&window(1, explorer, false)).1,
            "File Explorer"
        );
        assert_eq!(
            identifier.identify(&window(2, r"C:\shared.exe", false)).1,
            "Fallback"
        );
    }

    #[test]
    fn click_behaviour() {
        let two = [window(1, "a", false), window(2, "a", false)];
        let minimized = [window(1, "a", true)];
        let one = WindowId(1);
        use ActiveBehavior::*;
        assert_eq!(decide(&[], None, Minimize), Command::Launch);
        assert_eq!(
            decide(&minimized, Some(one), Minimize),
            Command::Activate(one)
        );
        assert_eq!(
            decide(&two, Some(WindowId(9)), Minimize),
            Command::Activate(one)
        );
        assert_eq!(decide(&two, Some(one), Minimize), Command::Minimize(one));
        assert_eq!(decide(&two, Some(one), DoNothing), Command::Activate(one));
        assert_eq!(
            decide(&two, Some(one), Cycle),
            Command::Activate(WindowId(2))
        );
    }
}
