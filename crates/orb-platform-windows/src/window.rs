use std::cell::Cell;

use orb_core::geometry::{Point, Rect};
use orb_core::input::Key;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateEllipticRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ABN_FULLSCREENAPP, NIN_SELECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};

use crate::events::{self, Event, Target};
use crate::ime;

const CLASS: PCWSTR = w!("OrbTaskbar.Window");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    /// Hidden window that owns hotkeys, timers and notifications.
    Controller,
    Orb,
    Panel,
}

thread_local! {
    static SURROGATE: Cell<u16> = const { Cell::new(0) };
    static END_SESSION: Cell<Option<fn()>> = const { Cell::new(None) };
    // SAFETY: the name is a static string.
    static TASKBAR_CREATED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
}

pub struct Window {
    pub(crate) hwnd: HWND,
}

impl Window {
    pub fn create(kind: WindowKind, title: &str) -> anyhow::Result<Self> {
        let (ex, id) = match kind {
            WindowKind::Controller => (WS_EX_TOOLWINDOW, 0),
            // Content comes from DirectComposition, so no redirection bitmap is needed.
            WindowKind::Orb => (
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                1,
            ),
            WindowKind::Panel => (
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                2,
            ),
        };
        // SAFETY: the class name is a static string, `wndproc` has the required ABI and
        // lives for the whole program, and registering twice fails harmlessly.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
                &HSTRING::from(title),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, id);
            if kind == WindowKind::Controller {
                events::set_controller(hwnd);
            }
            Ok(Self { hwnd })
        }
    }

    pub fn rect(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: `hwnd` is owned by this struct.
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    pub fn scale(&self) -> f32 {
        // SAFETY: as above.
        unsafe { GetDpiForWindow(self.hwnd) as f32 / 96.0 }
    }

    pub fn set_rect(&self, r: Rect) {
        // SAFETY: as above.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOACTIVATE,
            );
        }
    }

    pub fn move_to(&self, p: Point) {
        // SAFETY: as above.
        unsafe {
            let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
            let _ = SetWindowPos(self.hwnd, None, p.x, p.y, 0, 0, flags);
        }
    }

    /// Clips a square window to a circle so its corners do not take clicks.
    pub fn set_circular(&self, size: i32) {
        // SAFETY: the system takes ownership of the region on success.
        unsafe {
            let region = CreateEllipticRgn(0, 0, size + 1, size + 1);
            SetWindowRgn(self.hwnd, Some(region), false);
        }
    }

    pub fn show(&self) {
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    /// Shows, activates and takes keyboard focus. Windows allows this after a hotkey or click.
    pub fn show_focused(&self) {
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub fn hide(&self) {
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: as above.
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    pub fn is_foreground(&self) -> bool {
        // SAFETY: no arguments.
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    pub fn has_focus(&self) -> bool {
        // SAFETY: no arguments.
        unsafe { GetFocus() == self.hwnd }
    }

    pub fn is_non_activating(&self) -> bool {
        // SAFETY: as above.
        let ex = unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) } as u32;
        ex & WS_EX_NOACTIVATE.0 != 0 && ex & WS_EX_TOOLWINDOW.0 != 0
    }

    /// Where text is typed, in physical pixels of the window.
    pub fn set_text_field(&self, field: Rect) {
        ime::set_field(field);
    }

    pub fn capture_mouse(&self) {
        // SAFETY: as above.
        unsafe {
            SetCapture(self.hwnd);
        }
    }

    pub fn release_mouse() {
        // SAFETY: no arguments.
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    /// Runs `hook` synchronously when Windows ends the session.
    pub fn on_end_session(hook: fn()) {
        END_SESSION.set(Some(hook));
    }
}

/// Returns `false` when another instance already owns `name`. The handle lives until exit.
pub fn single_instance(name: &str) -> bool {
    // SAFETY: the HSTRING outlives the call. The handle is intentionally never closed.
    unsafe {
        match CreateMutexW(None, true, &HSTRING::from(name)) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => false,
        }
    }
}

/// Asks the running instance (identified by its controller title) to show the orb.
pub fn signal_existing_instance(title: &str) {
    // SAFETY: both strings outlive the calls.
    unsafe {
        if let Ok(hwnd) = FindWindowW(CLASS, &HSTRING::from(title)) {
            let _ = PostMessageW(Some(hwnd), events::WM_SHOW_REQUEST, WPARAM(0), LPARAM(0));
        }
    }
}

fn point(lparam: LPARAM) -> Point {
    Point::new(
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no pointers.
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

fn translate_key(vk: u16) -> Option<Key> {
    let ctrl = down(VK_CONTROL) && !down(VK_MENU); // AltGr is Ctrl+Alt
    Some(match VIRTUAL_KEY(vk) {
        VK_ESCAPE => Key::Escape,
        VK_RETURN => Key::Enter,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_TAB if down(VK_SHIFT) => Key::BackTab,
        VK_TAB => Key::Tab,
        VK_APPS => Key::Menu,
        VK_F10 if down(VK_SHIFT) => Key::Menu,
        VK_A if ctrl => Key::SelectAll,
        VK_V if ctrl => Key::Paste,
        _ => return None,
    })
}

extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: `hwnd` is the window currently receiving the message.
    let kind = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let target = if kind == 1 {
        Target::Orb
    } else {
        Target::Panel
    };
    let interactive = kind != 0;
    let screen = || {
        let local = point(lparam);
        let mut p = POINT {
            x: local.x,
            y: local.y,
        };
        // SAFETY: `p` is a valid local.
        unsafe {
            let _ = ClientToScreen(hwnd, &mut p);
        }
        Point::new(p.x, p.y)
    };

    match message {
        WM_MOUSEACTIVATE if kind == 1 => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN if interactive => {
            if kind == 2 {
                ime::finish(hwnd);
            }
            events::push(Event::PointerDown {
                target,
                local: point(lparam),
                screen: screen(),
            });
        }
        // Only movement during a press matters: there are no hover effects.
        WM_MOUSEMOVE if kind == 1 && wparam.0 & 0x0001 != 0 => {
            events::push(Event::PointerMove {
                target,
                screen: screen(),
            });
        }
        WM_LBUTTONUP if interactive => events::push(Event::PointerUp {
            target,
            local: point(lparam),
        }),
        WM_CAPTURECHANGED if kind == 1 => events::push(Event::CaptureLost),
        WM_RBUTTONUP if interactive => events::push(Event::RightUp {
            target,
            local: point(lparam),
        }),
        WM_MOUSEWHEEL if kind == 2 => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            events::push(Event::Wheel(f32::from(delta) / 120.0));
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if kind == 2 => {
            if let Some(key) = translate_key(wparam.0 as u16) {
                events::push(Event::Key(key));
                return LRESULT(0);
            }
        }
        WM_CHAR if kind == 2 => {
            let unit = wparam.0 as u16;
            if (0xD800..0xDC00).contains(&unit) {
                SURROGATE.set(unit);
            } else {
                let units = [SURROGATE.replace(0), unit];
                let units = if units[0] == 0 {
                    &units[1..]
                } else {
                    &units[..]
                };
                for c in char::decode_utf16(units.iter().copied()).flatten() {
                    events::push(Event::Char(c));
                }
            }
            return LRESULT(0);
        }
        WM_IME_SETCONTEXT if kind == 2 => {
            let lparam = ime::without_composition_window(lparam);
            // SAFETY: only the display flags were changed.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        // Not forwarded: the default handling would open a window and repeat the text as WM_CHAR.
        WM_IME_STARTCOMPOSITION if kind == 2 => {
            ime::started(hwnd);
            return LRESULT(0);
        }
        WM_IME_COMPOSITION if kind == 2 => {
            ime::changed(hwnd, lparam);
            return LRESULT(0);
        }
        WM_IME_ENDCOMPOSITION if kind == 2 => {
            events::push(Event::Composing(String::new()));
            return LRESULT(0);
        }
        WM_ACTIVATE if kind == 2 && wparam.0 & 0xFFFF == 0 => events::push(Event::PanelDeactivated),
        WM_INPUTLANGCHANGE if kind == 2 => events::push(Event::InputLanguageChanged),
        WM_DISPLAYCHANGE if kind == 1 => events::push(Event::DisplaysChanged),
        WM_DPICHANGED if kind == 1 => events::push(Event::DpiChanged),
        WM_SETTINGCHANGE if kind == 1 && wparam.0 == SPI_SETWORKAREA.0 as usize => {
            events::push(Event::WorkAreaChanged);
        }
        WM_SETTINGCHANGE | WM_TIMECHANGE | WM_POWERBROADCAST if kind == 0 => {
            events::push(Event::StatusChanged);
        }
        events::WM_APPBAR if kind == 0 && wparam.0 == ABN_FULLSCREENAPP as usize => {
            events::push(Event::FullscreenChanged);
        }
        // With version 4 the notification is in the low word and the anchor in `wparam`.
        events::WM_TRAY if kind == 0 => match (lparam.0 & 0xFFFF) as u32 {
            code if code == NIN_SELECT || code == NIN_SELECT + 1 => {
                events::push(Event::TrayActivate)
            }
            WM_CONTEXTMENU => events::push(Event::TrayMenu(point(LPARAM(wparam.0 as isize)))),
            _ => {}
        },
        _ if kind == 0 && message == TASKBAR_CREATED.with(|m| *m) => {
            events::push(Event::ShellRestarted)
        }
        WM_TIMER if kind == 0 => events::push(Event::Timer(wparam.0)),
        WM_HOTKEY if kind == 0 => events::push(Event::Hotkey(wparam.0 as i32)),
        events::WM_WORKER if kind == 0 => events::push(Event::Worker),
        events::WM_STATUS if kind == 0 => events::push(Event::StatusChanged),
        events::WM_SHOW_REQUEST if kind == 0 => events::push(Event::ShowRequested),
        WM_CLOSE => {
            // Alt+F4 on the panel only closes the panel.
            events::push(if kind == 2 {
                Event::Key(Key::Escape)
            } else {
                Event::Quit
            });
            return LRESULT(0);
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            if let Some(hook) = END_SESSION.get() {
                hook();
            }
            events::push(Event::Quit);
        }
        _ => {}
    }
    // SAFETY: forwarding the unmodified arguments.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
