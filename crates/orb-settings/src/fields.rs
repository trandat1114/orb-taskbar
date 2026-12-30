//! The options editable from the panel. Lists and colours are edited in settings.json.

use crate::{ActiveClick, Animation, Detection, Gaming, Settings};

pub const FIELDS: [&str; 13] = [
    "Orb diameter",
    "Background opacity",
    "Animation",
    "Reduced motion",
    "Snap to edges",
    "Snap to corners",
    "Click on the active app",
    "In fullscreen apps",
    "Protected fullscreen",
    "Search shortcut",
    "App number shortcuts",
    "Search files",
    "Hide Windows taskbar",
];

const HOTKEYS: [&str; 4] = [
    "Ctrl+Alt+Space",
    "Ctrl+Shift+Space",
    "Alt+Shift+Space",
    "Ctrl+Alt+`",
];

/// How a field is edited, so the panel can draw the right control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Number,
    Toggle(bool),
    Choice,
}

pub fn kind(s: &Settings, field: usize) -> FieldKind {
    match field {
        0 | 1 => FieldKind::Number,
        3 => FieldKind::Toggle(s.reduced_motion),
        4 => FieldKind::Toggle(s.snap_edges),
        5 => FieldKind::Toggle(s.snap_corners),
        10 => FieldKind::Toggle(s.app_hotkeys),
        11 => FieldKind::Toggle(s.file_search),
        12 => FieldKind::Toggle(s.hide_taskbar),
        _ => FieldKind::Choice,
    }
}

pub fn value(s: &Settings, field: usize) -> String {
    let on = |b: bool| if b { "On" } else { "Off" }.to_string();
    match field {
        0 => format!("{} px", s.diameter),
        1 => format!("{}%", (s.opacity * 100.0).round()),
        2 => match s.animation {
            Animation::Subtle => "Subtle",
            Animation::Static => "Completely static",
        }
        .into(),
        3 => on(s.reduced_motion),
        4 => on(s.snap_edges),
        5 => on(s.snap_corners),
        6 => match s.active_click {
            ActiveClick::Minimize => "Minimize it",
            ActiveClick::DoNothing => "Do nothing",
            ActiveClick::CycleWindows => "Cycle its windows",
        }
        .into(),
        7 => match s.gaming {
            Gaming::HideCompletely => "Hide the orb",
            Gaming::StayVisible => "Stay visible",
        }
        .into(),
        8 => match s.detection {
            Detection::AnyFullscreen => "Any fullscreen app",
            Detection::GamesOnly => "Exclusive and listed games",
        }
        .into(),
        9 => s.search_hotkey.clone(),
        10 => {
            if s.app_hotkeys {
                format!("{}+1…9", s.app_modifiers)
            } else {
                "Off".into()
            }
        }
        11 => on(s.file_search),
        12 => on(s.hide_taskbar),
        _ => String::new(),
    }
}

/// `step` is +1 or -1. Numbers move by one notch; choices cycle.
pub fn adjust(s: &mut Settings, field: usize, step: i32) {
    fn cycle<T: Copy + PartialEq>(current: T, options: &[T], step: i32) -> T {
        let index = options.iter().position(|o| *o == current).unwrap_or(0) as i32;
        options[(index + step).rem_euclid(options.len() as i32) as usize]
    }
    match field {
        0 => s.diameter = (s.diameter + 4 * step).clamp(32, 80),
        1 => s.opacity = ((s.opacity * 20.0).round() + step as f32).clamp(4.0, 20.0) / 20.0,
        2 => s.animation = cycle(s.animation, &[Animation::Subtle, Animation::Static], step),
        3 => s.reduced_motion = !s.reduced_motion,
        4 => s.snap_edges = !s.snap_edges,
        5 => s.snap_corners = !s.snap_corners,
        6 => {
            use ActiveClick::*;
            s.active_click = cycle(s.active_click, &[Minimize, DoNothing, CycleWindows], step);
        }
        7 => {
            s.gaming = cycle(
                s.gaming,
                &[Gaming::HideCompletely, Gaming::StayVisible],
                step,
            )
        }
        8 => {
            s.detection = cycle(
                s.detection,
                &[Detection::AnyFullscreen, Detection::GamesOnly],
                step,
            )
        }
        9 => {
            let current = HOTKEYS
                .iter()
                .position(|h| *h == s.search_hotkey)
                .map_or(-1, |i| i as i32);
            s.search_hotkey =
                HOTKEYS[(current + step).rem_euclid(HOTKEYS.len() as i32) as usize].into();
        }
        10 => s.app_hotkeys = !s.app_hotkeys,
        11 => s.file_search = !s.file_search,
        12 => s.hide_taskbar = !s.hide_taskbar,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_changes_and_stays_valid() {
        for (field, name) in FIELDS.iter().enumerate() {
            let mut s = Settings::default();
            adjust(&mut s, field, 1);
            assert_ne!(s, Settings::default(), "{name}");
            assert_eq!(s.clone().normalized(), s);
            assert!(!value(&s, field).is_empty());
            if let FieldKind::Toggle(on) = kind(&Settings::default(), field) {
                assert_eq!(kind(&s, field), FieldKind::Toggle(!on), "{name}");
            }
        }
    }
}
