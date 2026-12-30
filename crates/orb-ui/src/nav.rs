//! The navigation rail on the right of the list, and the controls drawn inside rows.

use orb_renderer::RectF;

use crate::view::{self, ROW, WIDTH};

/// What the list shows while nothing is typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// Pinned and running applications: the view every opening starts with.
    #[default]
    Apps,
    Recent,
    Quick,
    System,
    Tray,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Apps,
        Tab::Recent,
        Tab::Quick,
        Tab::System,
        Tab::Tray,
        Tab::Settings,
    ];

    pub fn step(self, delta: isize) -> Tab {
        let index = Self::ALL.iter().position(|t| *t == self).unwrap_or(0) as isize;
        Self::ALL[(index + delta).rem_euclid(Self::ALL.len() as isize) as usize]
    }

    /// Segoe Fluent Icons.
    pub(crate) fn glyph(self) -> char {
        match self {
            Tab::Apps => '\u{E71D}',
            Tab::Recent => '\u{E81C}',
            Tab::Quick => '\u{E9E9}',
            Tab::System => '\u{E7E8}',
            Tab::Tray => '\u{E70E}',
            Tab::Settings => '\u{E713}',
        }
    }
}

pub(crate) const RAIL: f32 = 48.0;
const BUTTON: f32 = 40.0;

pub(crate) fn button(index: usize) -> RectF {
    let list = view::list();
    RectF::new(
        WIDTH - 10.0 - BUTTON,
        list.y + index as f32 * (BUTTON + 6.0),
        BUTTON,
        BUTTON,
    )
}

pub(crate) fn hit(x: f32, y: f32) -> Option<Tab> {
    Tab::ALL
        .into_iter()
        .enumerate()
        .find(|(i, _)| button(*i).contains(x, y))
        .map(|(_, tab)| tab)
}

/// What a row offers on its right-hand side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Control {
    #[default]
    None,
    /// A number with − and + buttons.
    Stepper,
    Switch(bool),
}

const STEP: f32 = 26.0;
const VALUE: f32 = 52.0;

/// The − and + buttons of a row whose top is `y`.
pub(crate) fn stepper(y: f32) -> (RectF, RectF) {
    let list = view::list();
    let (right, top) = (list.x + list.w - 14.0, y + (ROW - STEP) / 2.0);
    let plus = RectF::new(right - STEP, top, STEP, STEP);
    let minus = RectF::new(plus.x - VALUE - STEP, top, STEP, STEP);
    (minus, plus)
}

pub(crate) fn switch(y: f32) -> RectF {
    let list = view::list();
    RectF::new(
        list.x + list.w - 14.0 - 38.0,
        y + (ROW - 20.0) / 2.0,
        38.0,
        20.0,
    )
}
