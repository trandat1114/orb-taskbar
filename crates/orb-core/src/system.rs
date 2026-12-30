//! Plain data that the platform layer reports.

use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// Stable device interface id where Windows provides one.
    pub id: String,
    pub bounds: Rect,
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
}

impl Monitor {
    pub fn nearest(monitors: &[Monitor], point: Point) -> Option<&Monitor> {
        monitors
            .iter()
            .min_by_key(|m| m.work.distance_squared(point))
    }
}

#[derive(Clone, Debug)]
pub struct WindowSnapshot {
    pub id: WindowId,
    pub title: String,
    pub app_id: Option<String>,
    pub exe: Option<String>,
    /// Friendly program name, used when no installed app matches.
    pub name: String,
    pub minimized: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct InstalledApp {
    /// AppsFolder parsing name (AUMID or path).
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ForegroundFacts {
    pub covers_monitor: bool,
    pub maximized_frame: bool,
    pub shell: bool,
    pub own: bool,
    pub process: String,
    pub exclusive_fullscreen: bool,
}

/// What the panel header shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemStatus {
    pub time: String,
    pub date: String,
    /// Percent and whether on external power; `None` without a battery.
    pub battery: Option<(u8, bool)>,
    /// Name of the connected network; `None` when offline.
    pub network: Option<String>,
    /// Speaker level percent and mute; `None` without an output device.
    pub volume: Option<(u8, bool)>,
    /// Windows input language, e.g. "VIE" or "ENG".
    pub language: String,
}
