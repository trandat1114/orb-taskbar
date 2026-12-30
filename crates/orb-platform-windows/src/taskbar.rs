//! Hides the Windows taskbar on every monitor without patching or restarting Explorer:
//! auto-hide gives its space back to other windows, full transparency keeps it out of sight
//! and lets clicks through. The windows stay shown, because Explorer ignores `Win+number`
//! while its taskbar is hidden.

use windows::Win32::Foundation::{COLORREF, CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GWL_EXSTYLE, GetLayeredWindowAttributes, GetWindowLongPtrW,
    IsHungAppWindow, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SW_SHOWNA,
    SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindowAsync, WS_EX_LAYERED,
    WS_EX_TRANSPARENT,
};
use windows_core::w;

fn bars() -> Vec<HWND> {
    // SAFETY: the class names are static strings.
    unsafe {
        let mut bars: Vec<HWND> = FindWindowW(w!("Shell_TrayWnd"), None).into_iter().collect();
        let mut previous = None;
        while let Ok(bar) = FindWindowExW(None, previous, w!("Shell_SecondaryTrayWnd"), None) {
            bars.push(bar);
            previous = Some(bar);
        }
        bars
    }
}

pub(crate) fn primary_taskbar() -> Option<HWND> {
    bars().first().copied()
}

fn app_bar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    }
}

pub fn taskbar_autohides() -> bool {
    let mut data = app_bar_data();
    // SAFETY: `data` is a fully initialised local.
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE != 0 }
}

fn set_autohide(on: bool) {
    let Some(primary) = primary_taskbar() else {
        return;
    };
    if taskbar_autohides() == on {
        return;
    }
    let state = if on { ABS_AUTOHIDE } else { 0 };
    let mut data = APPBARDATA {
        hWnd: primary,
        lParam: LPARAM(state as isize),
        ..app_bar_data()
    };
    // SAFETY: as above.
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

fn is_transparent(bar: HWND) -> bool {
    let mut alpha = 0u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    // SAFETY: fails for windows that are not layered; the outputs are live locals.
    let read = unsafe { GetLayeredWindowAttributes(bar, None, Some(&mut alpha), Some(&mut flags)) };
    read.is_ok() && flags.0 & LWA_ALPHA.0 != 0 && alpha == 0
}

/// Changing another process's window style waits for it, so a hung Explorer is skipped.
fn set_transparent(bar: HWND, on: bool) {
    // SAFETY: the calls tolerate stale handles.
    unsafe {
        if IsHungAppWindow(bar).as_bool() || is_transparent(bar) == on {
            return;
        }
        let ours = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
        let style = GetWindowLongPtrW(bar, GWL_EXSTYLE);
        if on {
            SetWindowLongPtrW(bar, GWL_EXSTYLE, style | ours);
            let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 0, LWA_ALPHA);
        } else {
            let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(bar, GWL_EXSTYLE, style & !ours);
        }
    }
}

fn show(bar: HWND) {
    // SAFETY: asynchronous, so a hung Explorer cannot block us.
    unsafe {
        if !IsWindowVisible(bar).as_bool() {
            let _ = ShowWindowAsync(bar, SW_SHOWNA);
        }
    }
}

/// Whether the user can see a taskbar.
pub fn taskbar_visible() -> bool {
    // SAFETY: queries tolerate stale handles.
    bars()
        .into_iter()
        .any(|bar| unsafe { IsWindowVisible(bar).as_bool() } && !is_transparent(bar))
}

/// Safe to call again whenever Explorer brings a taskbar back.
pub fn hide_taskbar() {
    for bar in bars() {
        set_transparent(bar, true);
        show(bar);
    }
    set_autohide(true);
}

/// `autohide` is what the user had before the taskbar was hidden.
pub fn restore_taskbar(autohide: bool) {
    for bar in bars() {
        set_transparent(bar, false);
        show(bar);
    }
    set_autohide(autohide);
}

/// Blocks until the process has ended, however it ended.
pub fn wait_for_exit(process: u32) {
    // SAFETY: the handle is used and closed here only.
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) {
            WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
        }
    }
}
