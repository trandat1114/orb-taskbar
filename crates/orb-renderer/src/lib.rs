//! Describes what to draw, in device-independent pixels. The platform crate executes it
//! with Direct2D and DirectWrite, so layout stays testable without a GPU.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub fn hex(text: &str, alpha: f32) -> Option<Self> {
        let digits = text
            .strip_prefix('#')
            .filter(|d| d.len() == 6 && d.is_ascii())?;
        let part = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        Some(Self::rgba(part(0)?, part(2)?, part(4)?, alpha))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub background: Color,
    pub accent: Color,
    pub text: Color,
    pub muted: Color,
    pub outline: Color,
    pub fill: Color,
    pub selected: Color,
}

impl Theme {
    pub fn new(background: &str, accent: &str, opacity: f32) -> Self {
        Self {
            background: Color::hex(background, opacity)
                .unwrap_or(Color::rgba(0x16, 0x18, 0x1D, opacity)),
            accent: Color::hex(accent, 1.0).unwrap_or(Color::rgba(0x7A, 0xA2, 0xF7, 1.0)),
            text: Color::rgba(0xF2, 0xF4, 0xF8, 1.0),
            muted: Color::rgba(0x9A, 0xA1, 0xAE, 1.0),
            outline: Color::rgba(255, 255, 255, 0.22),
            fill: Color::rgba(255, 255, 255, 0.12),
            selected: Color::rgba(255, 255, 255, 0.18),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Clock,
    Body,
    Strong,
    Small,
    Input,
    Symbol,
}

#[derive(Clone, Debug)]
pub enum Primitive {
    Rect {
        rect: RectF,
        radius: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        radius: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
    /// Single line, vertically centred, trimmed with an ellipsis.
    Text {
        rect: RectF,
        text: String,
        font: Font,
        color: Color,
        align: Align,
    },
    /// `fallback` is drawn while the image is loading or when there is none.
    Icon {
        rect: RectF,
        source: String,
        fallback: String,
    },
    PushClip(RectF),
    PopClip,
}

pub type Scene = Vec<Primitive>;

/// The collapsed orb: a static glass circle with an accent ring and dot.
pub fn orb_scene(diameter: f32, theme: &Theme) -> Scene {
    let c = diameter / 2.0;
    vec![
        Primitive::Ellipse {
            cx: c,
            cy: c,
            radius: c - 1.0,
            fill: Some(theme.background),
            stroke: Some((theme.outline, 1.0)),
        },
        Primitive::Ellipse {
            cx: c,
            cy: c,
            radius: diameter * 0.2,
            fill: None,
            stroke: Some((theme.accent, 2.0)),
        },
        Primitive::Ellipse {
            cx: c,
            cy: c,
            radius: diameter * 0.065,
            fill: Some(theme.accent),
            stroke: None,
        },
    ]
}

/// A one-shot compositor transition. There are no looping animations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub seconds: f64,
    pub from_opacity: f32,
    pub from_scale: f32,
}

/// `None` means appear instantly.
pub fn open_transition(animated: bool, reduced_motion: bool) -> Option<Transition> {
    animated.then_some(if reduced_motion {
        Transition {
            seconds: 0.08,
            from_opacity: 0.0,
            from_scale: 1.0,
        }
    } else {
        Transition {
            seconds: 0.14,
            from_opacity: 0.0,
            from_scale: 0.96,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_carries_the_opacity() {
        let theme = Theme::new("#16181D", "#7AA2F7", 0.8);
        let scene = orb_scene(48.0, &theme);
        assert!(
            matches!(scene[0], Primitive::Ellipse { fill: Some(c), radius, .. } if c.a == 0.8 && radius == 23.0)
        );
        assert_eq!(Color::hex("bad", 1.0), None);
    }

    #[test]
    fn static_has_no_transition_and_reduced_motion_does_not_scale() {
        assert_eq!(open_transition(false, false), None);
        assert_eq!(open_transition(true, true).unwrap().from_scale, 1.0);
    }
}
