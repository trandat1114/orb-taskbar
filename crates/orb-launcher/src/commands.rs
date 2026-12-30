use orb_core::search::{Action, Item, ItemKind, SystemCommand};

pub fn windows_settings() -> Vec<Item> {
    const PAGES: [(&str, &str, char, &str); 21] = [
        ("Wi-Fi", "network-wifi", '\u{E701}', "wifi network internet"),
        ("Bluetooth", "bluetooth", '\u{E702}', "devices"),
        (
            "Sound",
            "sound",
            '\u{E767}',
            "audio speaker microphone volume",
        ),
        ("Display", "display", '\u{E7F4}', "screen resolution scale"),
        ("Night light", "nightlight", '\u{E708}', "blue light"),
        (
            "Notifications",
            "notifications",
            '\u{EA8F}',
            "do not disturb focus",
        ),
        ("Power & battery", "powersleep", '\u{E83F}', "sleep energy"),
        (
            "Personalization",
            "personalization",
            '\u{E771}',
            "theme wallpaper",
        ),
        ("Taskbar settings", "taskbar", '\u{E90E}', ""),
        (
            "Installed apps",
            "appsfeatures",
            '\u{E71D}',
            "uninstall programs",
        ),
        ("Default apps", "defaultapps", '\u{E7AC}', ""),
        ("Windows Update", "windowsupdate", '\u{E895}', ""),
        ("Storage", "storagesense", '\u{EDA2}', "disk space"),
        ("Typing", "typing", '\u{E765}', "keyboard"),
        ("Mouse", "mousetouchpad", '\u{E962}', "pointer"),
        ("Date & time", "dateandtime", '\u{E787}', "clock timezone"),
        ("Language & region", "regionlanguage", '\u{E774}', ""),
        ("VPN", "network-vpn", '\u{E705}', ""),
        ("Privacy & security", "privacy", '\u{EA18}', ""),
        ("About this PC", "about", '\u{E946}', "system info"),
        ("Accessibility", "easeofaccess", '\u{E776}', ""),
    ];
    PAGES
        .iter()
        .map(|&(name, page, glyph, words)| {
            let action = Action::Open {
                target: format!("ms-settings:{page}"),
                args: String::new(),
            };
            Item::new(
                format!("settings:{page}"),
                name,
                ItemKind::QuickSetting,
                action,
            )
            .subtitle("Windows Settings")
            .glyph(glyph)
            .keywords(words)
        })
        .collect()
}

/// System controls (keys start with `sys:`) followed by the orb's own commands.
pub fn system_commands() -> Vec<Item> {
    use SystemCommand::*;
    let system = |key: &str, title: &str, glyph, command, words: &str| {
        let mut item = Item::new(
            format!("sys:{key}"),
            title,
            ItemKind::System,
            Action::System(command),
        )
        .glyph(glyph)
        .keywords(words);
        item.confirm = matches!(command, Restart | ShutDown | SignOut);
        item
    };
    let orb = |key: &str, title: &str, glyph, action, words: &str| {
        Item::new(format!("orb:{key}"), title, ItemKind::System, action)
            .glyph(glyph)
            .keywords(words)
    };
    vec![
        system("lock", "Lock", '\u{E72E}', Lock, ""),
        system("sleep", "Sleep", '\u{E708}', Sleep, "suspend"),
        system("restart", "Restart", '\u{E72C}', Restart, "reboot"),
        system("shutdown", "Shut down", '\u{E7E8}', ShutDown, "power off"),
        system("signout", "Sign out", '\u{F3B1}', SignOut, "log off"),
        system("mute", "Mute / unmute", '\u{E74F}', Mute, "volume sound"),
        system("volup", "Volume up", '\u{E995}', VolumeUp, "louder"),
        system("voldown", "Volume down", '\u{E993}', VolumeDown, "quieter"),
        system("play", "Play / pause", '\u{E768}', PlayPause, "media music"),
        system("next", "Next track", '\u{E893}', NextTrack, "media music"),
        system("taskmgr", "Task Manager", '\u{E9D9}', TaskManager, ""),
        system(
            "explorer",
            "File Explorer",
            '\u{EC50}',
            Explorer,
            "files folder",
        ),
        system("desktop", "Show desktop", '\u{E8FC}', ShowDesktop, ""),
        orb(
            "settings",
            "Orb settings",
            '\u{E713}',
            Action::OpenSettings,
            "preferences options cai dat",
        ),
        orb(
            "toggle",
            "Show / hide orb",
            '\u{E7B3}',
            Action::ToggleOrb,
            "",
        ),
        orb(
            "exit",
            "Exit Orb Taskbar",
            '\u{E8BB}',
            Action::Exit,
            "quit close",
        ),
    ]
}
