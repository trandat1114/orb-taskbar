//! Win32 callbacks only queue plain events; the handler runs from the message loop,
//! so it is never re-entered while a Win32 call inside it pumps messages.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use orb_core::geometry::Point;
use orb_core::input::Key;
use orb_core::system::WindowId;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, TranslateMessage,
    WM_APP,
};

pub(crate) const WM_WAKE: u32 = WM_APP + 1;
pub(crate) const WM_WORKER: u32 = WM_APP + 2;
pub(crate) const WM_SHOW_REQUEST: u32 = WM_APP + 3;
pub(crate) const WM_STATUS: u32 = WM_APP + 4;
/// The shell's app bar notifications.
pub(crate) const WM_APPBAR: u32 = WM_APP + 5;
pub(crate) const WM_TRAY: u32 = WM_APP + 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Orb,
    Panel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `local` is in physical pixels of the window; `screen` in virtual-desktop pixels.
    PointerDown {
        target: Target,
        local: Point,
        screen: Point,
    },
    PointerMove {
        target: Target,
        screen: Point,
    },
    PointerUp {
        target: Target,
        local: Point,
    },
    CaptureLost,
    RightUp {
        target: Target,
        local: Point,
    },
    Wheel(f32),
    Key(Key),
    Char(char),
    /// The word an input method is still working on; empty when it was dropped.
    Composing(String),
    /// The finished word that replaces it.
    Composed(String),
    PanelDeactivated,
    Hotkey(i32),
    Foreground(WindowId),
    /// The shell saw a fullscreen application open or close.
    FullscreenChanged,
    MinimizeChanged,
    WindowsChanged,
    Timer(usize),
    DisplaysChanged,
    WorkAreaChanged,
    /// Explorer restarted: app bars, tray icons and taskbar windows are new.
    ShellRestarted,
    /// Explorer showed a taskbar window.
    TaskbarShown,
    TrayActivate,
    /// Screen coordinates at which to open the tray icon's menu.
    TrayMenu(Point),
    /// The orb moved to a monitor with another scale.
    DpiChanged,
    StatusChanged,
    /// The focused panel was switched to another input language.
    InputLanguageChanged,
    Worker,
    ShowRequested,
    Quit,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static CONTROLLER: Cell<isize> = const { Cell::new(0) };
}

pub(crate) fn set_controller(hwnd: HWND) {
    CONTROLLER.set(hwnd.0 as isize);
}

pub(crate) fn controller() -> HWND {
    HWND(CONTROLLER.get() as *mut _)
}

pub(crate) fn push(event: Event) {
    let wake = QUEUE.with_borrow_mut(|queue| {
        // Bursts of the same notification collapse into one.
        if matches!(
            event,
            Event::WindowsChanged
                | Event::FullscreenChanged
                | Event::StatusChanged
                | Event::TaskbarShown
        ) && queue.contains(&event)
        {
            return false;
        }
        let was_empty = queue.is_empty();
        queue.push_back(event);
        was_empty
    });
    if wake {
        // Sent messages are dispatched inside GetMessageW without returning, so post one.
        // SAFETY: posting to our own window; failure only delays the drain.
        unsafe {
            let _ = PostMessageW(Some(controller()), WM_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Blocks in `GetMessageW` while idle. Returns when the handler returns `false`.
pub fn run(mut handler: impl FnMut(Event) -> bool) {
    let mut message = MSG::default();
    loop {
        while let Some(event) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
            if !handler(event) {
                return;
            }
        }
        // SAFETY: `message` is a valid, exclusively borrowed MSG.
        unsafe {
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                return;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Processes messages for a fixed time, then returns (used by the self-test).
pub fn pump(duration: std::time::Duration, mut handler: impl FnMut(Event) -> bool) {
    let end = std::time::Instant::now() + duration;
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a valid, exclusively borrowed MSG.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        while let Some(event) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
            handler(event);
        }
        if std::time::Instant::now() >= end {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
