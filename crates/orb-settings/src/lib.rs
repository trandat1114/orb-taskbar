//! Configuration model, validation, crash-safe storage and the editable fields.

mod fields;
mod store;

pub use fields::{FIELDS, FieldKind, adjust, kind, value};
pub use store::{StoreError, load, save};

use orb_core::input::Hotkey;
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+Space";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animation {
    #[default]
    Subtle,
    Static,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActiveClick {
    #[default]
    Minimize,
    DoNothing,
    CycleWindows,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gaming {
    #[default]
    HideCompletely,
    StayVisible,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Detection {
    #[default]
    AnyFullscreen,
    GamesOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinnedApp {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomCommand {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub arguments: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub diameter: i32,
    pub opacity: f32,
    pub animation: Animation,
    pub reduced_motion: bool,
    pub background: String,
    pub accent: String,
    pub snap_edges: bool,
    pub snap_corners: bool,
    pub snap_distance: i32,
    pub active_click: ActiveClick,
    pub gaming: Gaming,
    pub detection: Detection,
    pub game_processes: Vec<String>,
    pub ignored_processes: Vec<String>,
    pub search_hotkey: String,
    /// Numbers the apps in the panel and opens them with `app_modifiers`+number.
    pub app_hotkeys: bool,
    pub app_modifiers: String,
    pub file_search: bool,
    /// While on, the orb cannot be hidden: it is the only way in.
    pub hide_taskbar: bool,
    pub pinned: Vec<PinnedApp>,
    pub commands: Vec<CustomCommand>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            diameter: 48,
            opacity: 0.80,
            animation: Animation::Subtle,
            reduced_motion: false,
            background: "#16181D".into(),
            accent: "#7AA2F7".into(),
            snap_edges: false,
            snap_corners: false,
            snap_distance: 24,
            active_click: ActiveClick::Minimize,
            gaming: Gaming::HideCompletely,
            detection: Detection::AnyFullscreen,
            game_processes: Vec::new(),
            ignored_processes: Vec::new(),
            search_hotkey: DEFAULT_HOTKEY.into(),
            app_hotkeys: true,
            app_modifiers: "Ctrl+Alt".into(),
            file_search: false,
            hide_taskbar: false,
            pinned: Vec::new(),
            commands: Vec::new(),
        }
    }
}

impl Settings {
    /// Repairs out-of-range values from hand edits or older files.
    pub fn normalized(mut self) -> Self {
        let defaults = Self::default();
        self.diameter = self.diameter.clamp(32, 80);
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.2, 1.0)
        } else {
            defaults.opacity
        };
        self.snap_distance = self.snap_distance.clamp(4, 100);
        if Hotkey::parse(&self.search_hotkey).is_none() {
            self.search_hotkey = defaults.search_hotkey;
        }
        if Hotkey::parse(&format!("{}+1", self.app_modifiers)).is_none() {
            self.app_modifiers = defaults.app_modifiers;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_locked_baseline() {
        let s = Settings::default();
        assert_eq!((s.diameter, s.opacity), (48, 0.80));
        assert_eq!(s.animation, Animation::Subtle);
        assert_eq!(s.search_hotkey, "Ctrl+Alt+Space");
        assert_eq!(s.gaming, Gaming::HideCompletely);
        assert!(!s.snap_edges && !s.snap_corners && !s.file_search);
        assert!(s.app_hotkeys);
        assert!(!s.hide_taskbar);
    }

    #[test]
    fn invalid_values_are_repaired() {
        let s = Settings {
            diameter: 500,
            opacity: f32::NAN,
            search_hotkey: "Win+1".into(),
            ..Settings::default()
        }
        .normalized();
        assert_eq!((s.diameter, s.opacity), (80, 0.80));
        assert_eq!(s.search_hotkey, DEFAULT_HOTKEY);
    }
}
