use orb_core::input::Key;
use orb_core::search::{Item, ItemKind};
use orb_core::system::SystemStatus;

use crate::status::{self, StatusTarget};
use crate::view;

#[derive(Clone, Debug)]
pub struct Row {
    pub section: &'static str,
    pub item: Item,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Browse,
    /// Listing the windows of one application.
    Windows(String),
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    QueryChanged,
    Invoke(usize),
    Menu(usize),
    Drill(String),
    Back,
    Dismiss,
    Adjust(usize, i32),
    Paste,
    Redraw,
}

#[derive(Default)]
pub struct Panel {
    pub(crate) rows: Vec<Row>,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    pub(crate) query: String,
    /// Byte offset into `query`, always on a character boundary.
    pub(crate) caret: usize,
    pub(crate) all_selected: bool,
    pub(crate) confirming: Option<usize>,
    pub mode: Mode,
    pub status: SystemStatus,
}

impl Panel {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn reset(&mut self) {
        let status = std::mem::take(&mut self.status);
        *self = Self { status, ..Self::default() };
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.caret = 0;
        self.all_selected = false;
    }

    /// `keep` preserves the selected item across a live refresh.
    pub fn set_rows(&mut self, rows: Vec<Row>, keep: bool) {
        let previous = keep.then(|| self.rows.get(self.selected).map(|r| r.item.key.clone())).flatten();
        self.rows = rows;
        self.confirming = None;
        self.selected = previous.and_then(|k| self.rows.iter().position(|r| r.item.key == k)).unwrap_or(0);
        if !keep {
            self.scroll = 0.0;
        }
        self.reveal();
    }

    pub fn select_all(&mut self) {
        self.all_selected = !self.query.is_empty();
    }

    fn select(&mut self, delta: isize, wrap: bool) {
        let count = self.rows.len() as isize;
        if count == 0 {
            return;
        }
        let next = self.selected as isize + delta;
        self.selected = if wrap { next.rem_euclid(count) } else { next.clamp(0, count - 1) } as usize;
        self.confirming = None;
        self.reveal();
    }

    /// Scrolls just far enough for the selected row (and its section header) to show.
    fn reveal(&mut self) {
        let tops = view::row_tops(&self.rows);
        let Some(&top) = tops.get(self.selected) else {
            self.scroll = 0.0;
            return;
        };
        let header = self.selected == 0 || self.rows[self.selected - 1].section != self.rows[self.selected].section;
        let start = if header { top - view::HEADER } else { top };
        if start < self.scroll {
            self.scroll = start;
        } else if top + view::ROW > self.scroll + view::list().h {
            self.scroll = top + view::ROW - view::list().h;
        }
    }

    pub fn wheel(&mut self, notches: f32) {
        let max = (view::content_height(&self.rows) - view::list().h).max(0.0);
        self.scroll = (self.scroll - notches * view::ROW).clamp(0.0, max);
    }

    /// Panel coordinates of a point inside row `index`, for anchoring its menu.
    pub fn anchor(&self, index: usize) -> (f32, f32) {
        let list = view::list();
        let top = view::row_tops(&self.rows).get(index).copied().unwrap_or(0.0);
        (list.x + 48.0, (list.y + top - self.scroll + view::ROW).clamp(list.y, list.y + list.h))
    }

    pub fn status_at(&self, x: f32, y: f32) -> Option<StatusTarget> {
        status::hit(x, y)
    }

    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let list = view::list();
        if !list.contains(x, y) {
            return None;
        }
        let y = y - list.y + self.scroll;
        view::row_tops(&self.rows).iter().position(|&top| y >= top && y < top + view::ROW)
    }

    /// Selecting a dangerous command once only arms it.
    pub fn invoke(&mut self, index: usize) -> Command {
        let Some(row) = self.rows.get(index) else { return Command::Redraw };
        self.selected = index;
        if row.item.confirm && self.confirming != Some(index) {
            self.confirming = Some(index);
            return Command::Redraw;
        }
        match self.mode {
            Mode::Settings if row.section == "Settings" => Command::Adjust(index, 1),
            _ => Command::Invoke(index),
        }
    }

    pub fn character(&mut self, c: char) -> Option<Command> {
        if c.is_control() {
            return None;
        }
        if self.all_selected {
            self.clear_query();
        }
        self.query.insert(self.caret, c);
        self.caret += c.len_utf8();
        Some(Command::QueryChanged)
    }

    pub fn insert(&mut self, text: &str) -> Option<Command> {
        let mut changed = None;
        for c in text.chars().take(200) {
            changed = self.character(c).or(changed);
        }
        changed
    }

    fn previous(&self) -> usize {
        self.query[..self.caret].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.query[self.caret..].chars().next().map_or(self.caret, |c| self.caret + c.len_utf8())
    }

    pub fn key(&mut self, key: Key) -> Option<Command> {
        let count = self.rows.len();
        Some(match key {
            Key::Escape if self.mode != Mode::Browse => Command::Back,
            Key::Escape => Command::Dismiss,
            Key::Up => {
                self.select(-1, true);
                Command::Redraw
            }
            Key::Down => {
                self.select(1, true);
                Command::Redraw
            }
            Key::PageUp => {
                self.select(-8, false);
                Command::Redraw
            }
            Key::PageDown => {
                self.select(8, false);
                Command::Redraw
            }
            Key::Enter if count > 0 => self.invoke(self.selected),
            Key::Menu if count > 0 => Command::Menu(self.selected),
            Key::Left if self.mode == Mode::Settings => Command::Adjust(self.selected, -1),
            Key::Right if self.mode == Mode::Settings => Command::Adjust(self.selected, 1),
            Key::Left if self.query.is_empty() => Command::Back,
            Key::Right if self.caret == self.query.len() => {
                let item = &self.rows.get(self.selected)?.item;
                if item.windows < 2 || item.kind == ItemKind::Window {
                    return None;
                }
                Command::Drill(item.key.strip_prefix("app:")?.to_string())
            }
            Key::Left => {
                self.caret = self.previous();
                self.all_selected = false;
                Command::Redraw
            }
            Key::Right => {
                self.caret = self.next();
                self.all_selected = false;
                Command::Redraw
            }
            Key::Home => {
                self.caret = 0;
                self.all_selected = false;
                Command::Redraw
            }
            Key::End => {
                self.caret = self.query.len();
                self.all_selected = false;
                Command::Redraw
            }
            Key::Backspace | Key::Delete if self.all_selected => {
                self.clear_query();
                Command::QueryChanged
            }
            Key::Backspace if self.caret > 0 => {
                let start = self.previous();
                self.query.replace_range(start..self.caret, "");
                self.caret = start;
                Command::QueryChanged
            }
            Key::Delete if self.caret < self.query.len() => {
                let end = self.next();
                self.query.replace_range(self.caret..end, "");
                Command::QueryChanged
            }
            Key::SelectAll => {
                self.select_all();
                Command::Redraw
            }
            Key::Paste => Command::Paste,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use orb_core::search::Action;

    use super::*;

    fn row(key: &str, section: &'static str) -> Row {
        Row { section, item: Item::new(key, key, ItemKind::System, Action::Exit) }
    }

    fn panel(n: usize) -> Panel {
        let mut p = Panel::default();
        p.set_rows((0..n).map(|i| row(&format!("app:{i}"), "S")).collect(), false);
        p
    }

    #[test]
    fn typing_and_editing_handles_multibyte_text() {
        let mut p = panel(0);
        p.insert("đạo");
        p.key(Key::Left);
        p.key(Key::Backspace);
        assert_eq!(p.query(), "đo");
        p.key(Key::SelectAll);
        p.character('x');
        assert_eq!(p.query(), "x");
    }

    #[test]
    fn selection_wraps_and_scrolls_into_view() {
        let mut p = panel(30);
        p.key(Key::Up);
        assert_eq!(p.selected(), 29);
        assert!(p.scroll > 0.0);
        p.key(Key::Down);
        assert_eq!((p.selected(), p.scroll), (0, 0.0));
    }

    #[test]
    fn a_click_lands_on_the_row_that_is_drawn_there() {
        let p = panel(3);
        let list = view::list();
        assert_eq!(p.row_at(100.0, list.y + view::HEADER + view::ROW * 1.5), Some(1));
        assert_eq!(p.row_at(100.0, list.y + 2.0), None);
    }

    #[test]
    fn dangerous_commands_need_a_second_enter() {
        let mut p = panel(1);
        p.rows[0].item.confirm = true;
        assert_eq!(p.key(Key::Enter), Some(Command::Redraw));
        assert_eq!(p.key(Key::Enter), Some(Command::Invoke(0)));
    }

    #[test]
    fn escape_backs_out_then_dismisses() {
        let mut p = panel(1);
        p.mode = Mode::Settings;
        assert_eq!(p.key(Key::Escape), Some(Command::Back));
        assert_eq!(p.key(Key::Left), Some(Command::Adjust(0, -1)));
        p.mode = Mode::Browse;
        assert_eq!(p.key(Key::Escape), Some(Command::Dismiss));
    }
}
