//! Decides when the orb must be completely hidden.

use orb_core::system::{ForegroundFacts, WindowId};
use orb_settings::{Detection, Gaming, Settings};

/// Shell surfaces that briefly cover the whole screen.
const SYSTEM_SURFACES: [&str; 8] = [
    "explorer",
    "searchhost",
    "searchapp",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "lockapp",
    "screenclippinghost",
    "textinputhost",
];

fn listed<S: AsRef<str>>(list: &[S], process: &str) -> bool {
    list.iter().any(|entry| {
        let entry = entry.as_ref().trim().to_lowercase();
        entry.strip_suffix(".exe").unwrap_or(&entry) == process.to_lowercase()
    })
}

pub fn is_protected(facts: &ForegroundFacts, settings: &Settings) -> bool {
    if facts.own
        || facts.shell
        || listed(&SYSTEM_SURFACES, &facts.process)
        || listed(&settings.ignored_processes, &facts.process)
    {
        return false;
    }
    if facts.exclusive_fullscreen {
        return true;
    }
    if !facts.covers_monitor {
        return false;
    }
    if listed(&settings.game_processes, &facts.process) {
        return true;
    }
    // A maximized window with a title bar is not fullscreen, even if the taskbar auto-hides.
    settings.detection == Detection::AnyFullscreen && !facts.maximized_frame
}

#[derive(Debug, Default)]
pub struct Guard {
    game: Option<WindowId>,
    hidden: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Update {
    /// `Some(hide)` only when visibility must change.
    pub changed: Option<bool>,
    /// Keep checking: a protected window is being watched and may exit silently.
    pub watch: bool,
}

impl Guard {
    /// `still_fullscreen` returns the monitor of a window that is still visibly fullscreen.
    pub fn update(
        &mut self,
        settings: &Settings,
        foreground: Option<(WindowId, &ForegroundFacts, &str)>,
        orb_monitor: &str,
        still_fullscreen: impl Fn(WindowId) -> Option<String>,
    ) -> Update {
        let enabled = settings.gaming == Gaming::HideCompletely;
        let protected =
            enabled && foreground.is_some_and(|(_, facts, _)| is_protected(facts, settings));
        if protected {
            self.game = foreground.map(|(id, _, _)| id);
        }
        let mut hide = protected;
        if !protected {
            match self.game.filter(|_| enabled).and_then(&still_fullscreen) {
                // Focus moved to another monitor while the game stays visible under the orb.
                Some(game_monitor) => {
                    let elsewhere = foreground.is_none_or(|(_, _, m)| m != game_monitor);
                    hide = game_monitor == orb_monitor && elsewhere;
                }
                None => self.game = None,
            }
        }
        let changed = (hide != self.hidden).then_some(hide);
        self.hidden = hide;
        Update {
            changed,
            watch: self.game.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(process: &str) -> ForegroundFacts {
        ForegroundFacts {
            covers_monitor: true,
            process: process.into(),
            ..Default::default()
        }
    }

    #[test]
    fn detection_rules() {
        let mut s = Settings::default();
        assert!(is_protected(&facts("game"), &s));
        let exclusive = ForegroundFacts {
            exclusive_fullscreen: true,
            process: "game".into(),
            ..Default::default()
        };
        assert!(is_protected(&exclusive, &s));
        assert!(!is_protected(
            &ForegroundFacts {
                covers_monitor: false,
                ..facts("game")
            },
            &s
        ));
        assert!(!is_protected(
            &ForegroundFacts {
                maximized_frame: true,
                ..facts("game")
            },
            &s
        ));
        assert!(!is_protected(
            &ForegroundFacts {
                shell: true,
                ..facts("game")
            },
            &s
        ));
        assert!(!is_protected(&facts("Explorer"), &s));
        s.ignored_processes = vec!["vlc.exe".into()];
        assert!(!is_protected(&facts("vlc"), &s));
        s.detection = Detection::GamesOnly;
        assert!(!is_protected(&facts("game"), &s));
        s.game_processes = vec!["Game.exe".into()];
        assert!(is_protected(&facts("game"), &s));
    }

    #[test]
    fn stays_hidden_while_the_game_is_under_the_orb_then_restores() {
        let s = Settings::default();
        let game = WindowId(1);
        let (g, desktop) = (facts("game"), ForegroundFacts::default());
        let mut guard = Guard::default();
        let same = |_| Some("A".to_string());

        let u = guard.update(&s, Some((game, &g, "A")), "A", same);
        assert_eq!(
            u,
            Update {
                changed: Some(true),
                watch: true
            }
        );
        // Focus to monitor B: the game is still under the orb on A.
        assert_eq!(
            guard
                .update(&s, Some((WindowId(2), &desktop, "B")), "A", same)
                .changed,
            None
        );
        // The game leaves fullscreen.
        let u = guard.update(&s, Some((WindowId(2), &desktop, "B")), "A", |_| None);
        assert_eq!(
            u,
            Update {
                changed: Some(false),
                watch: false
            }
        );
    }

    #[test]
    fn orb_on_another_monitor_returns_when_focus_leaves_the_game() {
        let s = Settings::default();
        let (g, desktop) = (facts("game"), ForegroundFacts::default());
        let mut guard = Guard::default();
        let on_a = |_| Some("A".to_string());
        guard.update(&s, Some((WindowId(1), &g, "A")), "B", on_a);
        let u = guard.update(&s, Some((WindowId(2), &desktop, "B")), "B", on_a);
        assert_eq!(
            u,
            Update {
                changed: Some(false),
                watch: true
            }
        );
    }
}
