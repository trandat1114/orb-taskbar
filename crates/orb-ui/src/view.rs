use orb_renderer::{Align, Color, Font, Primitive, RectF, Scene, Theme};

use crate::panel::{Mode, Panel, Row};
use crate::status;

pub const WIDTH: f32 = 380.0;
pub const HEIGHT: f32 = 604.0;
/// Height of the status header above the search box.
const STATUS: f32 = 68.0;
pub(crate) const HEADER: f32 = 26.0;
pub(crate) const ROW: f32 = 44.0;

const SEARCH: RectF = RectF::new(10.0, STATUS + 10.0, WIDTH - 20.0, 40.0);

pub(crate) fn list() -> RectF {
    RectF::new(10.0, STATUS + 56.0, WIDTH - 20.0, HEIGHT - STATUS - 56.0 - 30.0)
}

fn starts_section(rows: &[Row], i: usize) -> bool {
    i == 0 || rows[i - 1].section != rows[i].section
}

/// Top of each row relative to the start of the scrollable content.
pub(crate) fn row_tops(rows: &[Row]) -> Vec<f32> {
    let mut y = 0.0;
    (0..rows.len())
        .map(|i| {
            if starts_section(rows, i) {
                y += HEADER;
            }
            let top = y;
            y += ROW;
            top
        })
        .collect()
}

pub(crate) fn content_height(rows: &[Row]) -> f32 {
    row_tops(rows).last().map_or(0.0, |top| top + ROW)
}

fn text(rect: RectF, text: impl Into<String>, font: Font, color: Color) -> Primitive {
    Primitive::Text { rect, text: text.into(), font, color, align: Align::Start }
}

impl Panel {
    /// Only rows inside the viewport are emitted, so only their icons get loaded.
    pub fn scene(&self, theme: &Theme) -> Scene {
        let mut scene = vec![
            Primitive::Rect {
                rect: RectF::new(0.5, 0.5, WIDTH - 1.0, HEIGHT - 1.0),
                radius: 24.0,
                fill: Some(theme.background),
                stroke: Some((theme.outline, 1.0)),
            },
            // The search box always owns keyboard focus, shown by the accent outline.
            Primitive::Rect { rect: SEARCH, radius: 20.0, fill: Some(theme.fill), stroke: Some((theme.accent, 1.5)) },
        ];
        status::draw(&self.status, theme, &mut scene);
        self.search_text(theme, &mut scene);

        let list = list();
        scene.push(Primitive::PushClip(list));
        for (i, (row, top)) in self.rows.iter().zip(row_tops(&self.rows)).enumerate() {
            let y = list.y + top - self.scroll;
            if y + ROW < list.y || y - HEADER > list.y + list.h {
                continue;
            }
            if starts_section(&self.rows, i) {
                let rect = RectF::new(list.x + 10.0, y - HEADER + 4.0, list.w - 20.0, HEADER - 6.0);
                scene.push(text(rect, row.section, Font::Small, theme.muted));
            }
            self.row(theme, &mut scene, i, row, y);
        }
        scene.push(Primitive::PopClip);
        self.scrollbar(theme, &mut scene);

        let hint = match self.mode {
            Mode::Settings => "↑↓ select · ←→ change · Esc back",
            Mode::Windows(_) => "↑↓ select · Enter switch · Esc back",
            Mode::Browse => "↑↓ select · Enter open · → windows · Menu key options · Esc close",
        };
        scene.push(text(RectF::new(18.0, HEIGHT - 26.0, WIDTH - 30.0, 18.0), hint, Font::Small, theme.muted));
        scene
    }

    fn search_text(&self, theme: &Theme, scene: &mut Scene) {
        let field = RectF::new(SEARCH.x + 14.0, SEARCH.y, SEARCH.w - 28.0, SEARCH.h);
        if self.query.is_empty() {
            let hint = match self.mode {
                Mode::Settings => "Orb settings",
                _ => "Search apps, windows, settings…",
            };
            scene.push(text(field, hint, Font::Input, theme.muted));
            return;
        }
        if self.all_selected {
            scene.push(Primitive::Rect {
                rect: RectF::new(field.x, field.y + 9.0, field.w, field.h - 18.0),
                radius: 3.0,
                fill: Some(Color { a: 0.35, ..theme.accent }),
                stroke: None,
            });
        }
        // A static caret: no blink timer, so nothing redraws while idle.
        let mut shown = self.query.clone();
        shown.insert(self.caret, '│');
        scene.push(text(field, shown, Font::Input, theme.text));
    }

    fn row(&self, theme: &Theme, scene: &mut Scene, index: usize, row: &Row, y: f32) {
        let list = list();
        let item = &row.item;
        if index == self.selected {
            scene.push(Primitive::Rect {
                rect: RectF::new(list.x + 0.5, y + 1.0, list.w - 9.0, ROW - 2.0),
                radius: 14.0,
                fill: Some(theme.selected),
                stroke: Some((theme.outline, 1.0)),
            });
        }
        let (cx, cy) = (list.x + 23.0, y + ROW / 2.0);
        scene.push(Primitive::Ellipse { cx, cy, radius: 16.0, fill: Some(theme.fill), stroke: None });
        match (&item.icon, item.glyph) {
            (Some(source), _) => scene.push(Primitive::Icon {
                rect: RectF::new(cx - 10.0, cy - 10.0, 20.0, 20.0),
                source: source.clone(),
                fallback: item.title.chars().take(1).collect(),
            }),
            (None, glyph) => {
                let letter = glyph.or_else(|| item.title.chars().next()).unwrap_or(' ');
                scene.push(Primitive::Text {
                    rect: RectF::new(cx - 16.0, cy - 16.0, 32.0, 32.0),
                    text: letter.to_string(),
                    font: if glyph.is_some() { Font::Symbol } else { Font::Body },
                    color: theme.text,
                    align: Align::Center,
                });
            }
        }

        let x = list.x + 48.0;
        let w = list.w - 48.0 - 30.0;
        let subtitle = if self.confirming == Some(index) { "Press Enter again to confirm" } else { &item.subtitle };
        if subtitle.is_empty() {
            scene.push(text(RectF::new(x, y, w, ROW), &item.title, Font::Body, theme.text));
        } else {
            scene.push(text(RectF::new(x, y + 5.0, w, 18.0), &item.title, Font::Body, theme.text));
            scene.push(text(RectF::new(x, y + 23.0, w, 16.0), subtitle, Font::Small, theme.muted));
        }
        // Running: dot. Active: wider pill.
        if item.running {
            let width = if item.active { 12.0 } else { 6.0 };
            scene.push(Primitive::Rect {
                rect: RectF::new(list.x + list.w - 20.0 - width / 2.0, cy - 3.0, width, 6.0),
                radius: 3.0,
                fill: Some(theme.accent),
                stroke: None,
            });
        }
    }

    fn scrollbar(&self, theme: &Theme, scene: &mut Scene) {
        let list = list();
        let content = content_height(&self.rows);
        if content <= list.h {
            return;
        }
        let height = (list.h * list.h / content).max(24.0);
        let y = list.y + (list.h - height) * (self.scroll / (content - list.h));
        scene.push(Primitive::Rect {
            rect: RectF::new(list.x + list.w - 4.0, y, 4.0, height),
            radius: 2.0,
            fill: Some(theme.outline),
            stroke: None,
        });
    }
}
