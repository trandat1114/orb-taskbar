//! The month grid behind the clock. Weeks start on Monday.

use orb_renderer::{Align, Font, Primitive, RectF, Scene, Theme};

use crate::view;

/// The month on screen; `title` is its localised name, supplied by the caller.
#[derive(Clone, Debug, Default)]
pub struct Calendar {
    pub year: i32,
    pub month: u32,
    /// Year, month and day.
    pub today: (i32, u32, u32),
    pub title: String,
}

impl Calendar {
    /// Moves by whole months, carrying into the year.
    pub fn shift(&mut self, months: i32) {
        let index = self.year * 12 + self.month as i32 - 1 + months;
        self.year = index.div_euclid(12);
        self.month = index.rem_euclid(12) as u32 + 1;
    }

    fn days(&self) -> u32 {
        let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
        match self.month {
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u32::from(leap),
            _ => 31,
        }
    }

    /// Column of the first day, Monday being 0 (Sakamoto's method).
    fn first_column(&self) -> u32 {
        const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let month = self.month.clamp(1, 12) as usize - 1;
        let y = self.year - i32::from(self.month < 3);
        let sunday_based = (y + y / 4 - y / 100 + y / 400 + OFFSETS[month] + 1).rem_euclid(7);
        ((sunday_based + 6) % 7) as u32
    }
}

const HEAD: f32 = 34.0;
const WEEKDAYS: f32 = 22.0;
const WEEK: f32 = 35.0;

fn arrows() -> (RectF, RectF) {
    let list = view::list();
    let previous = RectF::new(list.x + 4.0, list.y + 3.0, 28.0, 28.0);
    let next = RectF::new(list.x + list.w - 32.0, list.y + 3.0, 28.0, 28.0);
    (previous, next)
}

/// `-1` or `1` when an arrow was clicked.
pub(crate) fn hit(x: f32, y: f32) -> Option<i32> {
    let (previous, next) = arrows();
    if previous.contains(x, y) {
        Some(-1)
    } else {
        next.contains(x, y).then_some(1)
    }
}

pub(crate) fn draw(calendar: &Calendar, theme: &Theme, scene: &mut Scene) {
    let list = view::list();
    let mut text = |rect, text: String, font, color| {
        scene.push(Primitive::Text {
            rect,
            text,
            font,
            color,
            align: Align::Center,
        });
    };
    let (previous, next) = arrows();
    text(previous, "‹".into(), Font::Input, theme.text);
    text(next, "›".into(), Font::Input, theme.text);
    let title = RectF::new(list.x + 32.0, list.y + 3.0, list.w - 64.0, 28.0);
    text(title, calendar.title.clone(), Font::Strong, theme.text);

    let column = list.w / 7.0;
    for (i, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .into_iter()
        .enumerate()
    {
        let rect = RectF::new(list.x + i as f32 * column, list.y + HEAD, column, WEEKDAYS);
        text(rect, name.into(), Font::Small, theme.muted);
    }
    let first = calendar.first_column();
    let mut today = None;
    for day in 1..=calendar.days() {
        let cell = first + day - 1;
        let x = list.x + (cell % 7) as f32 * column;
        let y = list.y + HEAD + WEEKDAYS + (cell / 7) as f32 * WEEK;
        if calendar.today == (calendar.year, calendar.month, day) {
            today = Some((x + column / 2.0, y + WEEK / 2.0));
        }
        text(
            RectF::new(x, y, column, WEEK),
            day.to_string(),
            Font::Body,
            theme.text,
        );
    }
    if let Some((cx, cy)) = today {
        let stroke = Some((theme.accent, 2.0));
        scene.push(Primitive::Ellipse {
            cx,
            cy,
            radius: 15.0,
            fill: None,
            stroke,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_start_on_the_right_weekday() {
        let mut c = Calendar {
            year: 2026,
            month: 12,
            ..Calendar::default()
        };
        assert_eq!((c.first_column(), c.days()), (1, 31)); // Tuesday 1 December 2026
        c.shift(1);
        assert_eq!((c.year, c.month, c.first_column()), (2027, 1, 4)); // Friday
        c.shift(13);
        assert_eq!((c.year, c.month, c.days()), (2028, 2, 29));
        c.shift(-14);
        assert_eq!((c.year, c.month), (2026, 12));
    }
}
