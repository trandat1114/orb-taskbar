use orb_core::input::Key;
use orb_core::search::{Action, Item, ItemKind};
use orb_core::system::SystemStatus;

use crate::calendar::{self, Calendar};
use crate::nav::{self, Control, Tab};
use crate::status::{self, StatusTarget};
use crate::view;

#[derive(Clone, Debug)]
pub struct Row {
    pub section: &'static str,
    pub item: Item,
    pub control: Control,
    /// The key that opens this app from anywhere, together with the modifiers.
    pub number: Option<u8>,
}

impl Row {
    pub fn new(section: &'static str, item: Item) -> Self {
        Self {
            section,
            item,
            control: Control::None,
            number: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Browse,
    /// Listing the windows of one application.
    Windows(String),
    /// The controls behind one of the header's chips.
    Status(StatusTarget),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    QueryChanged,
    Invoke(usize),
    Menu(usize),
    Drill(String),
    Dismiss,
    /// Switch the rail to another view.
    Show(Tab),
    Adjust(usize, i32),
    /// Show an earlier or later month.
    Month(i32),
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
    /// Bytes before the caret that an input method may still replace.
    composing: usize,
    pub(crate) all_selected: bool,
    pub(crate) confirming: Option<usize>,
    pub mode: Mode,
    pub(crate) tab: Tab,
    pub status: SystemStatus,
    pub calendar: Calendar,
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

    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Leaves any search or window list for the view behind `tab`.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.mode = Mode::Browse;
        self.clear_query();
    }

    /// Opens the controls of a header chip; Escape or the same chip closes them.
    pub fn show_status(&mut self, target: StatusTarget) {
        self.mode = Mode::Status(target);
        self.clear_query();
    }

    fn in_calendar(&self) -> bool {
        self.mode == Mode::Status(StatusTarget::Clock)
    }

    /// Left and Right change the selected row's control instead of moving the caret.
    fn adjusts(&self) -> bool {
        let control = self.rows.get(self.selected).map(|r| r.control);
        self.in_settings() || (self.query.is_empty() && control.is_some_and(|c| c != Control::None))
    }

    /// Whether the rows on screen are the editable options.
    pub fn in_settings(&self) -> bool {
        self.tab == Tab::Settings && self.mode == Mode::Browse && self.query.trim().is_empty()
    }

    pub fn reset(&mut self) {
        let status = std::mem::take(&mut self.status);
        *self = Self {
            status,
            ..Self::default()
        };
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.caret = 0;
        self.composing = 0;
        self.all_selected = false;
    }

    /// `keep` marks a live refresh: selection, armed command and scroll position survive it.
    pub fn set_rows(&mut self, rows: Vec<Row>, keep: bool) {
        let key = |index: usize| self.rows.get(index).map(|r| r.item.key.clone());
        let selected = keep.then(|| key(self.selected)).flatten();
        let armed = keep.then(|| self.confirming.and_then(key)).flatten();
        self.rows = rows;
        let find =
            |key: Option<String>| key.and_then(|k| self.rows.iter().position(|r| r.item.key == k));
        self.selected = find(selected).unwrap_or(0);
        self.confirming = find(armed);
        // A refresh must not move what the user has scrolled to.
        self.scroll = if keep {
            self.scroll.min(self.max_scroll())
        } else {
            0.0
        };
    }

    fn max_scroll(&self) -> f32 {
        (view::content_height(&self.rows) - view::list().h).max(0.0)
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
        self.selected = if wrap {
            next.rem_euclid(count)
        } else {
            next.clamp(0, count - 1)
        } as usize;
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
        let header = self.selected == 0
            || self.rows[self.selected - 1].section != self.rows[self.selected].section;
        let start = if header { top - view::HEADER } else { top };
        if start < self.scroll {
            self.scroll = start;
        } else if top + view::ROW > self.scroll + view::list().h {
            self.scroll = top + view::ROW - view::list().h;
        }
    }

    pub fn wheel(&mut self, notches: f32) {
        self.scroll = (self.scroll - notches * view::ROW).clamp(0.0, self.max_scroll());
    }

    /// Panel coordinates of a point inside row `index`, for anchoring its menu.
    pub fn anchor(&self, index: usize) -> (f32, f32) {
        let list = view::list();
        let top = view::row_tops(&self.rows)
            .get(index)
            .copied()
            .unwrap_or(0.0);
        (
            list.x + 48.0,
            (list.y + top - self.scroll + view::ROW).clamp(list.y, list.y + list.h),
        )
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
        view::row_tops(&self.rows)
            .iter()
            .position(|&top| y >= top && y < top + view::ROW)
    }

    /// Selecting a dangerous command once only arms it.
    pub fn invoke(&mut self, index: usize) -> Command {
        let Some(row) = self.rows.get(index) else {
            return Command::Redraw;
        };
        self.selected = index;
        if row.item.confirm && self.confirming != Some(index) {
            self.confirming = Some(index);
            return Command::Redraw;
        }
        match row.item.action {
            Action::Setting(_) | Action::Volume => Command::Adjust(index, 1),
            _ => Command::Invoke(index),
        }
    }

    /// A click on the rail, a row or a control inside a row.
    pub fn click(&mut self, x: f32, y: f32) -> Option<Command> {
        if let Some(tab) = nav::hit(x, y) {
            return Some(Command::Show(tab));
        }
        if self.in_calendar() {
            return calendar::hit(x, y).map(Command::Month);
        }
        let index = self.row_at(x, y)?;
        if self.rows[index].control != Control::Stepper {
            return Some(self.invoke(index));
        }
        // Only the buttons change a number; the rest of the row just selects it.
        let list = view::list();
        let (minus, plus) = nav::stepper(list.y + view::row_tops(&self.rows)[index] - self.scroll);
        self.selected = index;
        Some(if minus.contains(x, y) {
            Command::Adjust(index, -1)
        } else if plus.contains(x, y) {
            Command::Adjust(index, 1)
        } else {
            Command::Redraw
        })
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

    /// Replaces the unfinished word of an input method; `finished` makes it ordinary text.
    pub fn compose(&mut self, text: &str, finished: bool) -> Option<Command> {
        if self.all_selected && !text.is_empty() {
            self.clear_query();
        }
        let start = self.caret - self.composing;
        let changed = self.query[start..self.caret] != *text;
        self.query.replace_range(start..self.caret, text);
        self.caret = start + text.len();
        self.composing = if finished { 0 } else { text.len() };
        changed.then_some(Command::QueryChanged)
    }

    pub fn insert(&mut self, text: &str) -> Option<Command> {
        let mut changed = None;
        for c in text.chars().take(200) {
            changed = self.character(c).or(changed);
        }
        changed
    }

    fn previous(&self) -> usize {
        self.query[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.query[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |c| self.caret + c.len_utf8())
    }

    pub fn key(&mut self, key: Key) -> Option<Command> {
        // An input method hands over its word before it lets a key through.
        self.composing = 0;
        let count = self.rows.len();
        Some(match key {
            Key::Escape if self.mode != Mode::Browse || self.tab != Tab::Apps => {
                Command::Show(Tab::Apps)
            }
            Key::Escape => Command::Dismiss,
            Key::Tab => Command::Show(self.tab.step(1)),
            Key::BackTab => Command::Show(self.tab.step(-1)),
            Key::Up => {
                self.select(-1, true);
                Command::Redraw
            }
            Key::Down => {
                self.select(1, true);
                Command::Redraw
            }
            Key::PageUp => {
                self.select(-5, false);
                Command::Redraw
            }
            Key::PageDown => {
                self.select(5, false);
                Command::Redraw
            }
            Key::Enter if count > 0 => self.invoke(self.selected),
            Key::Menu if count > 0 => Command::Menu(self.selected),
            Key::Left if self.in_calendar() => Command::Month(-1),
            Key::Right if self.in_calendar() => Command::Month(1),
            Key::Left if self.adjusts() => Command::Adjust(self.selected, -1),
            Key::Right if self.adjusts() => Command::Adjust(self.selected, 1),
            Key::Left if self.query.is_empty() => Command::Show(Tab::Apps),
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

    use super::*;

    fn row(key: &str, section: &'static str) -> Row {
        Row::new(section, Item::new(key, key, ItemKind::System, Action::Exit))
    }

    fn panel(n: usize) -> Panel {
        let mut p = Panel::default();
        p.set_rows(
            (0..n).map(|i| row(&format!("app:{i}"), "S")).collect(),
            false,
        );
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
    fn an_unfinished_word_is_searched_and_replaced_in_place() {
        let mut p = panel(0);
        p.insert("mở ");
        assert_eq!(p.compose("ca", false), Some(Command::QueryChanged));
        p.compose("cài", false);
        assert_eq!(p.query(), "mở cài");
        // Finishing the same word changes nothing on screen, and nor does the end message.
        assert_eq!(p.compose("cài", true), None);
        assert_eq!(p.compose("", false), None);
        p.character(' ');
        p.compose("dda", false);
        p.compose("đặt", true);
        assert_eq!(p.query(), "mở cài đặt");
        // A dropped word disappears; selected text is replaced.
        p.compose("x", false);
        p.compose("", false);
        assert_eq!(p.query(), "mở cài đặt");
        p.key(Key::SelectAll);
        p.compose("", false);
        assert_eq!(p.query(), "mở cài đặt");
        p.compose("a", false);
        assert_eq!(p.query(), "a");
        p.clear_query();
        assert_eq!(
            (p.compose("b", true), p.query()),
            (Some(Command::QueryChanged), "b")
        );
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
    fn a_live_refresh_keeps_the_scroll_position() {
        let mut p = panel(30);
        p.wheel(-5.0);
        let scrolled = p.scroll;
        assert!(scrolled > 0.0);
        p.set_rows(p.rows.clone(), true);
        assert_eq!((p.selected(), p.scroll), (0, scrolled));
        p.set_rows(p.rows[..2].to_vec(), true);
        assert_eq!(p.scroll, 0.0);
    }

    #[test]
    fn a_click_lands_on_the_row_that_is_drawn_there() {
        let p = panel(3);
        let list = view::list();
        assert_eq!(
            p.row_at(100.0, list.y + view::HEADER + view::ROW * 1.5),
            Some(1)
        );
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
        p.show(Tab::Settings);
        assert_eq!(p.key(Key::Escape), Some(Command::Show(Tab::Apps)));
        assert_eq!(p.key(Key::Left), Some(Command::Adjust(0, -1)));
        p.show(Tab::Apps);
        assert_eq!(p.key(Key::Escape), Some(Command::Dismiss));
    }

    #[test]
    fn the_rail_and_tab_key_switch_views() {
        let mut p = panel(1);
        assert_eq!(p.tab(), Tab::Apps);
        assert_eq!(p.key(Key::BackTab), Some(Command::Show(Tab::Settings)));
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            let button = nav::button(i);
            assert_eq!(
                p.click(button.x + 5.0, button.y + 5.0),
                Some(Command::Show(tab))
            );
            assert!(
                button.x > view::list().x + view::list().w - 1.0,
                "the rail must not cover rows"
            );
        }
    }

    #[test]
    fn a_number_changes_only_through_its_buttons() {
        let mut p = panel(1);
        p.rows[0].control = Control::Stepper;
        let y = view::list().y + view::HEADER;
        let (minus, plus) = nav::stepper(y);
        assert_eq!(
            p.click(minus.x + 3.0, minus.y + 3.0),
            Some(Command::Adjust(0, -1))
        );
        assert_eq!(
            p.click(plus.x + 3.0, plus.y + 3.0),
            Some(Command::Adjust(0, 1))
        );
        assert_eq!(p.click(60.0, y + 10.0), Some(Command::Redraw));
    }
}
