//! The header: clock and date, then network, speaker, battery and keyboard language.

use orb_core::system::SystemStatus;
use orb_renderer::{Align, Font, Primitive, RectF, Scene, Theme};

use crate::view::WIDTH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTarget {
    Clock,
    Network,
    Volume,
    Battery,
    Language,
}

const CHIPS: [(StatusTarget, f32, f32); 4] = [
    (StatusTarget::Network, 10.0, 192.0),
    (StatusTarget::Volume, 208.0, 72.0),
    (StatusTarget::Battery, 286.0, 76.0),
    (StatusTarget::Language, 368.0, 50.0),
];

fn chip(x: f32, w: f32) -> RectF {
    RectF::new(x, 44.0, w, 26.0)
}

pub(crate) fn hit(x: f32, y: f32) -> Option<StatusTarget> {
    if RectF::new(10.0, 8.0, WIDTH - 20.0, 32.0).contains(x, y) {
        return Some(StatusTarget::Clock);
    }
    CHIPS
        .iter()
        .find(|(_, left, w)| chip(*left, *w).contains(x, y))
        .map(|c| c.0)
}

fn battery_glyph(percent: u8, charging: bool) -> char {
    let step = u32::from(percent.min(100) / 10);
    let code = match (charging, step) {
        (false, 10) => 0xE83F,
        (false, s) => 0xE850 + s,
        (true, s) if s >= 9 => 0xE83E,
        (true, s) => 0xE85A + s,
    };
    char::from_u32(code).unwrap_or('\u{E83F}')
}

fn content(status: &SystemStatus, target: StatusTarget) -> (char, String) {
    match target {
        StatusTarget::Network => match &status.network {
            Some(name) => ('\u{E774}', name.clone()),
            None => ('\u{EB55}', "Offline".into()),
        },
        StatusTarget::Volume => match status.volume {
            Some((level, false)) => ('\u{E767}', format!("{level}%")),
            Some((_, true)) => ('\u{E74F}', "Muted".into()),
            None => ('\u{E74F}', "—".into()),
        },
        StatusTarget::Battery => match status.battery {
            Some((percent, charging)) => (battery_glyph(percent, charging), format!("{percent}%")),
            None => ('\u{E83F}', "AC".into()),
        },
        StatusTarget::Language => ('\u{E765}', status.language.clone()),
        StatusTarget::Clock => (' ', String::new()),
    }
}

/// `open` is the chip whose controls are on screen.
pub(crate) fn draw(
    status: &SystemStatus,
    open: Option<StatusTarget>,
    theme: &Theme,
    scene: &mut Scene,
) {
    let accent = Some((theme.accent, 1.0));
    if open == Some(StatusTarget::Clock) {
        let rect = RectF::new(10.0, 8.0, 128.0, 32.0);
        scene.push(Primitive::Rect {
            rect,
            radius: 10.0,
            fill: None,
            stroke: accent,
        });
    }
    let mut text = |rect, text: String, font, color, align| {
        scene.push(Primitive::Text {
            rect,
            text,
            font,
            color,
            align,
        });
    };
    text(
        RectF::new(18.0, 8.0, 120.0, 32.0),
        status.time.clone(),
        Font::Clock,
        theme.text,
        Align::Start,
    );
    let date = RectF::new(140.0, 8.0, WIDTH - 158.0, 32.0);
    text(
        date,
        status.date.clone(),
        Font::Small,
        theme.muted,
        Align::End,
    );

    for (target, x, w) in CHIPS {
        let area = chip(x, w);
        let (glyph, label) = content(status, target);
        let stroke = accent.filter(|_| open == Some(target));
        scene.push(Primitive::Rect {
            rect: area,
            radius: 13.0,
            fill: Some(theme.fill),
            stroke,
        });
        // The language chip is too narrow for an icon.
        let icon = if target == StatusTarget::Language {
            0.0
        } else {
            20.0
        };
        if icon > 0.0 {
            scene.push(Primitive::Text {
                rect: RectF::new(area.x + 6.0, area.y, 18.0, area.h),
                text: glyph.to_string(),
                font: Font::Symbol,
                color: theme.text,
                align: Align::Center,
            });
        }
        scene.push(Primitive::Text {
            rect: RectF::new(
                area.x + 6.0 + icon + 2.0,
                area.y,
                area.w - icon - 12.0,
                area.h,
            ),
            text: label,
            font: Font::Small,
            color: theme.text,
            align: if icon > 0.0 {
                Align::Start
            } else {
                Align::Center
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chip_is_clickable_where_it_is_drawn() {
        for (target, x, w) in CHIPS {
            assert_eq!(hit(x + w / 2.0, 57.0), Some(target));
        }
        assert_eq!(hit(40.0, 20.0), Some(StatusTarget::Clock));
        assert_eq!(hit(40.0, 100.0), None);
    }

    #[test]
    fn header_shows_every_value() {
        let status = SystemStatus {
            time: "11:42".into(),
            date: "Wednesday".into(),
            battery: Some((80, false)),
            network: Some("Home".into()),
            volume: Some((35, false)),
            language: "VIE".into(),
        };
        let mut scene = Vec::new();
        draw(&status, None, &Theme::new("", "", 0.8), &mut scene);
        let shown: Vec<&str> = scene
            .iter()
            .filter_map(|p| match p {
                Primitive::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        for expected in ["11:42", "Wednesday", "80%", "Home", "35%", "VIE"] {
            assert!(shown.contains(&expected), "{expected}");
        }
    }
}
