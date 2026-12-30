//! Hides the Windows taskbar on every monitor without patching or restarting Explorer:
//! auto-hide gives its space back to other windows, hiding the windows keeps it away.

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindowAsync,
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

pub fn taskbar_visible() -> bool {
    // SAFETY: queries tolerate stale handles.
    bars()
        .into_iter()
        .any(|bar| unsafe { IsWindowVisible(bar).as_bool() })
}

/// Safe to call again whenever Explorer brings a taskbar back.
pub fn hide_taskbar() {
    set_autohide(true);
    for bar in bars() {
        // SAFETY: asynchronous, so a hung Explorer cannot block us.
        unsafe {
            let _ = ShowWindowAsync(bar, SW_HIDE);
        }
    }
}

/// `autohide` is what the user had before the taskbar was hidden.
pub fn restore_taskbar(autohide: bool) {
    for bar in bars() {
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindowAsync(bar, SW_SHOWNA);
        }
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
