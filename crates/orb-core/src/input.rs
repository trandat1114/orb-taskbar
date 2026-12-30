use crate::geometry::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressResult {
    None,
    Click,
    DragEnd,
}

/// Separates a click from a drag by a movement threshold in physical pixels.
#[derive(Debug, Default)]
pub struct ClickDrag {
    origin: Point,
    threshold: i32,
    pressed: bool,
    dragging: bool,
}

impl ClickDrag {
    pub fn down(&mut self, point: Point, threshold: i32) {
        *self = Self {
            origin: point,
            threshold: threshold.max(1),
            pressed: true,
            dragging: false,
        };
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn origin(&self) -> Point {
        self.origin
    }

    /// True exactly once: when this movement turns the press into a drag.
    pub fn moved(&mut self, point: Point) -> bool {
        if !self.pressed
            || self.dragging
            || ((point.x - self.origin.x).abs() <= self.threshold
                && (point.y - self.origin.y).abs() <= self.threshold)
        {
            return false;
        }
        self.dragging = true;
        true
    }

    pub fn up(&mut self) -> PressResult {
        let result = match (self.pressed, self.dragging) {
            (false, _) => PressResult::None,
            (true, true) => PressResult::DragEnd,
            (true, false) => PressResult::Click,
        };
        self.pressed = false;
        self.dragging = false;
        result
    }
}

/// Keys the panel reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Backspace,
    Delete,
    Menu,
    Tab,
    BackTab,
    SelectAll,
    Paste,
}

/// A global shortcut. The Windows key is unrepresentable, so the app can never
/// register over Win+Number, Win+T, Win+D, Win+E, Win+Tab and friends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows virtual-key code.
    pub vk: u32,
}

impl Hotkey {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let name = parts.pop()?.to_ascii_lowercase();
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                _ => return None,
            }
        }
        if !ctrl && !alt {
            return None;
        }
        let vk = match name.as_str() {
            "space" => 0x20,
            "tab" => 0x09,
            "enter" => 0x0D,
            "esc" => 0x1B,
            "insert" => 0x2D,
            "delete" => 0x2E,
            "home" => 0x24,
            "end" => 0x23,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "`" => 0xC0,
            n if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => {
                n.as_bytes()[0].to_ascii_uppercase() as u32
            }
            n => {
                let f: u32 = n.strip_prefix('f')?.parse().ok()?;
                if !(1..=24).contains(&f) {
                    return None;
                }
                0x70 + f - 1
            }
        };
        // Alt+Tab, Alt+Esc, Alt+F4, Ctrl+Esc, Ctrl+Shift+Esc and Ctrl+Alt+Del stay with Windows.
        let reserved = (alt && matches!(vk, 0x09 | 0x1B | 0x73))
            || (ctrl && vk == 0x1B)
            || (ctrl && alt && vk == 0x2E);
        (!reserved).then_some(Self {
            ctrl,
            alt,
            shift,
            vk,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_is_a_click() {
        let mut d = ClickDrag::default();
        d.down(Point::new(10, 10), 4);
        assert!(!d.moved(Point::new(14, 6)));
        assert_eq!(d.up(), PressResult::Click);
    }

    #[test]
    fn movement_past_threshold_is_a_drag_even_if_it_returns() {
        let mut d = ClickDrag::default();
        d.down(Point::new(10, 10), 4);
        assert!(d.moved(Point::new(15, 10)));
        assert!(!d.moved(Point::new(10, 10)));
        assert_eq!(d.up(), PressResult::DragEnd);
    }

    #[test]
    fn accepts_ordinary_shortcuts() {
        for text in ["Ctrl+Alt+Space", "alt+shift+f5", "Ctrl+Alt+1"] {
            assert!(Hotkey::parse(text).is_some(), "{text}");
        }
    }

    #[test]
    fn rejects_windows_and_system_shortcuts() {
        for text in [
            "Win+1",
            "Win+Shift+1",
            "Ctrl+Win+2",
            "Alt+Tab",
            "Ctrl+Esc",
            "Shift+A",
            "A",
            "",
        ] {
            assert!(Hotkey::parse(text).is_none(), "{text}");
        }
    }
}
