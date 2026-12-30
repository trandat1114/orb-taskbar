//! Monitors, other applications' windows, hotkeys, event hooks, menus and shell actions.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};

use orb_core::geometry::{Point, Rect};
use orb_core::input::Hotkey;
use orb_core::search::SystemCommand;
use orb_core::system::{ForegroundFacts, Monitor, WindowId, WindowSnapshot};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent, WINEVENTPROC,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use crate::events::{self, Event};
use crate::shell::take_string;
use crate::window::Window;

fn handle(id: WindowId) -> HWND {
    HWND(id.0 as *mut c_void)
}

fn id(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as u64)
}

fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn wide_to_string(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// Call before any window is created.
pub fn enable_dpi_awareness() {
    // SAFETY: a predefined context value.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn describe_monitor(monitor: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `cbSize` announces the extended structure; all out pointers are locals.
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            return None;
        }
        let device = wide_to_string(&info.szDevice);
        // The interface id survives reboots and re-ordering better than \\.\DISPLAYn.
        let mut display = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let found =
            EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut display, 1).as_bool();
        let interface = wide_to_string(&display.DeviceID);
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        Some(Monitor {
            id: if found && !interface.is_empty() {
                interface
            } else {
                device
            },
            bounds: rect(info.monitorInfo.rcMonitor),
            work: rect(info.monitorInfo.rcWork),
            primary: info.monitorInfo.dwFlags & 1 != 0,
            scale: dpi as f32 / 96.0,
        })
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector passed to the enumeration below, which is synchronous.
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        list.extend(describe_monitor(monitor));
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: see `visit`.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(visit), LPARAM((&raw mut list) as isize));
    }
    list
}

fn monitor_of(hwnd: HWND) -> Option<Monitor> {
    // SAFETY: any handle value is accepted.
    describe_monitor(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

pub fn window_monitor_id(window: &Window) -> String {
    monitor_of(window.hwnd).map(|m| m.id).unwrap_or_default()
}

pub fn cursor() -> Point {
    let mut p = POINT::default();
    // SAFETY: valid out pointer.
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    Point::new(p.x, p.y)
}

pub fn drag_threshold(scale: f32) -> i32 {
    // SAFETY: no pointers.
    unsafe { GetSystemMetricsForDpi(SM_CXDRAG, (96.0 * scale) as u32) }
}

/// The Windows "Animation effects" accessibility setting.
pub fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    // SAFETY: this query writes one BOOL.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        );
    }
    enabled.as_bool()
}

// ---- other applications' windows ----

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: length travels with the buffer.
    unsafe {
        GetClassNameW(hwnd, &mut buffer);
    }
    wide_to_string(&buffer)
}

fn is_shell_window(hwnd: HWND) -> bool {
    matches!(
        class_name(hwnd).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: valid out pointer.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

pub(crate) fn process_path(pid: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: the handle is closed; `size` is the buffer capacity.
    unsafe {
        let process: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..size as usize]))
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `FileDescription` from the version resource, cached per executable.
pub(crate) fn description(exe: &str) -> String {
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<String, String>> = Default::default();
    }
    if let Some(name) = CACHE.with_borrow(|c| c.get(exe).cloned()) {
        return name;
    }
    let name = read_description(exe)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| file_stem(exe));
    CACHE.with_borrow_mut(|c| c.insert(exe.into(), name.clone()));
    name
}

fn read_description(exe: &str) -> Option<String> {
    let path = HSTRING::from(exe);
    // SAFETY: `data` has the size the system asked for and outlives the pointers returned
    // into it by VerQueryValueW, which are bounds given in `length`.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut value, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
        if !VerQueryValueW(
            data.as_ptr().cast(),
            w!(r"\VarFileInfo\Translation"),
            &mut value,
            &mut length,
        )
        .as_bool()
            || length < 4
        {
            return None;
        }
        let pair = std::slice::from_raw_parts(value.cast::<u16>(), 2);
        let key = HSTRING::from(format!(
            r"\StringFileInfo\{:04x}{:04x}\FileDescription",
            pair[0], pair[1]
        ));
        if !VerQueryValueW(data.as_ptr().cast(), &key, &mut value, &mut length).as_bool()
            || length == 0
        {
            return None;
        }
        let text = std::slice::from_raw_parts(value.cast::<u16>(), length as usize);
        Some(wide_to_string(text))
    }
}

fn window_app_id(hwnd: HWND) -> Option<String> {
    // SAFETY: the property store is released by its Drop; the string is freed by take_string.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        take_string(PropVariantToStringAlloc(&value)).filter(|s| !s.is_empty())
    }
}

/// `Some` for windows the native taskbar would show a button for (current desktop).
pub fn describe_window(window: WindowId) -> Option<WindowSnapshot> {
    let hwnd = handle(window);
    // SAFETY: all calls tolerate stale handles; out pointers are locals.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || is_shell_window(hwnd) {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if ex & WS_EX_APPWINDOW.0 == 0 && (ex & WS_EX_TOOLWINDOW.0 != 0 || owned) {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        let pid = process_id(hwnd);
        if pid == std::process::id() {
            return None;
        }
        let mut buffer = [0u16; 512];
        GetWindowTextW(hwnd, &mut buffer);
        let title = wide_to_string(&buffer);
        if title.is_empty() {
            return None;
        }
        let exe = process_path(pid);
        // The UWP frame host is not the app; its window title is the better name.
        let name = match &exe {
            Some(path) if !path.to_lowercase().ends_with("applicationframehost.exe") => {
                description(path)
            }
            _ => title.clone(),
        };
        Some(WindowSnapshot {
            id: window,
            title,
            app_id: window_app_id(hwnd),
            exe,
            name,
            minimized: IsIconic(hwnd).as_bool(),
        })
    }
}

/// In Z-order, so the first window of each app is its most recently used one.
pub fn enumerate_windows() -> Vec<WindowSnapshot> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector passed to the synchronous enumeration below.
        let list = unsafe { &mut *(data.0 as *mut Vec<WindowSnapshot>) };
        list.extend(describe_window(id(hwnd)));
        true.into()
    }
    let mut list: Vec<WindowSnapshot> = Vec::new();
    // SAFETY: see `visit`.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut list) as isize));
    }
    list
}

pub fn foreground() -> Option<WindowId> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then(|| id(hwnd))
}

pub fn is_desktop_or_taskbar(window: WindowId) -> bool {
    is_shell_window(handle(window))
}

fn covers_monitor(hwnd: HWND) -> Option<bool> {
    let mut r = RECT::default();
    // SAFETY: valid out pointer.
    unsafe {
        GetWindowRect(hwnd, &mut r).ok()?;
    }
    Some(rect(r).covers(monitor_of(hwnd)?.bounds))
}

/// Facts about the foreground window and the monitor it is on.
pub fn foreground_facts(window: WindowId) -> (ForegroundFacts, String) {
    let hwnd = handle(window);
    let pid = process_id(hwnd);
    let mut facts = ForegroundFacts {
        own: pid == std::process::id(),
        ..Default::default()
    };
    let monitor = monitor_of(hwnd).map(|m| m.id).unwrap_or_default();
    if !facts.own {
        facts.shell = is_shell_window(hwnd);
        facts.process = process_path(pid).map(|p| file_stem(&p)).unwrap_or_default();
        facts.covers_monitor = covers_monitor(hwnd).unwrap_or(false);
        // SAFETY: queries only.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            // With the taskbar auto-hidden a maximized window covers the monitor,
            // frameless ones too; a fullscreen window drops both the caption and the frame.
            let framed = style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0;
            facts.maximized_frame = IsZoomed(hwnd).as_bool() && framed;
            facts.exclusive_fullscreen =
                SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN);
        }
    }
    (facts, monitor)
}

/// The monitor of a window that is still visibly fullscreen, if it is.
pub fn still_fullscreen(window: WindowId) -> Option<String> {
    let hwnd = handle(window);
    // SAFETY: queries tolerate stale handles.
    let visible = unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
    };
    (visible && covers_monitor(hwnd)?).then(|| monitor_of(hwnd).map(|m| m.id))?
}

/// Restores if needed and brings forward. Elevated targets may refuse (UIPI).
pub fn activate(window: WindowId) {
    let hwnd = handle(window);
    // SAFETY: calls tolerate stale handles.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        // A modal dialog must keep the focus.
        let popup = GetLastActivePopup(hwnd);
        let _ = SetForegroundWindow(if IsWindowVisible(popup).as_bool() {
            popup
        } else {
            hwnd
        });
    }
}

/// Never closes or terminates anything.
pub fn minimize(window: WindowId) {
    // SAFETY: as above.
    unsafe {
        let _ = ShowWindowAsync(handle(window), SW_MINIMIZE);
    }
}

// ---- shell actions ----

pub fn open(target: &str, arguments: &str) -> bool {
    let (target, arguments) = (HSTRING::from(target), HSTRING::from(arguments));
    // SAFETY: strings outlive the call.
    let result =
        unsafe { ShellExecuteW(None, w!("open"), &target, &arguments, None, SW_SHOWNORMAL) };
    result.0 as isize > 32
}

fn media_key(key: VIRTUAL_KEY) {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // Synthesises a media key for volume and playback; nothing is hooked.
    // SAFETY: the structures match `size_of::<INPUT>()`.
    unsafe {
        SendInput(
            &[
                input(KEYEVENTF_EXTENDEDKEY),
                input(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
            ],
            size_of::<INPUT>() as i32,
        );
    }
}

pub fn run_system(command: SystemCommand) {
    use SystemCommand::*;
    match command {
        // SAFETY: no pointers.
        Lock => unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        },
        // SAFETY: no pointers.
        Sleep => unsafe {
            let _ = SetSuspendState(0, 0, 0);
        },
        Restart => _ = open("shutdown.exe", "/r /t 0"),
        ShutDown => _ = open("shutdown.exe", "/s /t 0"),
        SignOut => _ = open("shutdown.exe", "/l"),
        Mute => media_key(VK_VOLUME_MUTE),
        VolumeUp => media_key(VK_VOLUME_UP),
        VolumeDown => media_key(VK_VOLUME_DOWN),
        PlayPause => media_key(VK_MEDIA_PLAY_PAUSE),
        NextTrack => media_key(VK_MEDIA_NEXT_TRACK),
        TaskManager => _ = open("taskmgr.exe", ""),
        Explorer => _ = open("explorer.exe", ""),
        // SAFETY: COM is initialised on the UI thread.
        ShowDesktop => unsafe {
            if let Ok(shell) = CoCreateInstance::<_, IShellDispatch4>(&Shell, None, CLSCTX_ALL) {
                let _ = shell.ToggleDesktop();
            }
        },
    }
}

/// Desktop, Documents and Downloads, honouring folder redirection.
pub fn user_folders() -> Vec<PathBuf> {
    [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads]
        .iter()
        // SAFETY: the returned string is freed by take_string.
        .filter_map(|folder| {
            take_string(unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) })
        })
        .map(PathBuf::from)
        .collect()
}

pub fn clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is closed again, and reading stops at the block size.
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|data| {
            let global = windows::Win32::Foundation::HGLOBAL(data.0);
            let pointer = GlobalLock(global).cast::<u16>();
            if pointer.is_null() {
                return None;
            }
            let text = wide_to_string(std::slice::from_raw_parts(pointer, GlobalSize(global) / 2));
            let _ = GlobalUnlock(global);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn is_own_window(window: WindowId) -> bool {
    process_id(handle(window)) == std::process::id()
}

/// Moves this thread to the next or previous input language; `false` if there is only one.
pub fn cycle_input_language(forward: bool) -> bool {
    // SAFETY: no buffer is passed; the layout handles 1 and 0 mean next and previous.
    unsafe {
        let step = HKL(usize::from(forward) as *mut c_void);
        GetKeyboardLayoutList(None) > 1 && ActivateKeyboardLayout(step, Default::default()).is_ok()
    }
}

// ---- hotkeys, timers, menus, hooks ----

/// `RegisterHotKey` only: no keyboard hook, so no input is ever intercepted.
pub fn register_hotkey(id: i32, hotkey: Hotkey) -> bool {
    let mut modifiers = MOD_NOREPEAT;
    for (on, flag) in [
        (hotkey.ctrl, MOD_CONTROL),
        (hotkey.alt, MOD_ALT),
        (hotkey.shift, MOD_SHIFT),
    ] {
        if on {
            modifiers |= flag;
        }
    }
    // SAFETY: the controller window belongs to this thread.
    unsafe { RegisterHotKey(Some(events::controller()), id, modifiers, hotkey.vk).is_ok() }
}

pub fn unregister_hotkey(id: i32) {
    // SAFETY: as above.
    unsafe {
        let _ = UnregisterHotKey(Some(events::controller()), id);
    }
}

/// Fires once per period until stopped. Setting an active id restarts it.
pub fn set_timer(id: usize, milliseconds: u32) {
    // SAFETY: the controller window belongs to this thread.
    unsafe {
        SetTimer(Some(events::controller()), id, milliseconds, None);
    }
}

pub fn stop_timer(id: usize) {
    // SAFETY: as above.
    unsafe {
        let _ = KillTimer(Some(events::controller()), id);
    }
}

/// A cross-thread handle that wakes the UI loop with `Event::Worker`.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn current() -> Self {
        Self(events::controller().0 as isize)
    }

    pub fn wake(self) {
        // SAFETY: posting is thread safe, even to a destroyed window.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.0 as *mut c_void)),
                events::WM_WORKER,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

#[derive(Default)]
pub struct MenuEntry {
    /// 0 draws a separator.
    pub id: u32,
    pub label: String,
    pub checked: bool,
}

thread_local! {
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Blocks in the native menu loop; returns the chosen id. Keyboard accessible.
pub fn show_menu(owner: &Window, entries: &[MenuEntry], at: Point) -> Option<u32> {
    // SAFETY: the menu is destroyed before returning; labels outlive AppendMenuW, which copies.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for entry in entries {
            let mut flags = if entry.id == 0 {
                MF_SEPARATOR
            } else {
                MF_STRING
            };
            if entry.checked {
                flags |= MF_CHECKED;
            }
            let _ = AppendMenuW(
                menu,
                flags,
                entry.id as usize,
                &HSTRING::from(entry.label.as_str()),
            );
        }
        // Without this, Escape and outside clicks would not close the menu.
        let _ = SetForegroundWindow(owner.hwnd);
        MENU_OPEN.set(true);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, owner.hwnd, None).0;
        MENU_OPEN.set(false);
        let _ = DestroyMenu(menu);
        (chosen > 0).then_some(chosen as u32)
    }
}

pub fn close_menu() {
    if MENU_OPEN.get() {
        // SAFETY: no arguments.
        unsafe {
            let _ = EndMenu();
        }
    }
}

#[derive(Clone, Copy)]
pub enum HookKind {
    Foreground,
    Minimize,
    /// Only installed while the window list is on screen.
    WindowList,
    /// Scoped to Explorer; only installed while the taskbar is kept hidden.
    Taskbar,
}

unsafe extern "system" fn hook_callback(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if hwnd.is_invalid() || object != 0 || child != 0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => {
            close_menu_for_foreground(hwnd);
            events::push(Event::Foreground(id(hwnd)));
        }
        EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => {
            events::push(Event::MinimizeChanged);
            events::push(Event::WindowsChanged);
        }
        _ => events::push(Event::WindowsChanged),
    }
}

unsafe extern "system" fn taskbar_callback(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if !hwnd.is_invalid()
        && object == 0
        && child == 0
        && matches!(
            class_name(hwnd).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    {
        events::push(Event::TaskbarShown);
    }
}

/// A menu must not float over a game that just took the foreground.
fn close_menu_for_foreground(hwnd: HWND) {
    if MENU_OPEN.get() && covers_monitor(hwnd) == Some(true) && !is_shell_window(hwnd) {
        close_menu();
    }
}

/// An out-of-context WinEvent hook; no DLL is injected into any process.
pub struct Hook(Vec<HWINEVENTHOOK>);

impl Hook {
    pub fn new(kind: HookKind) -> Self {
        let ranges: &[(u32, u32)] = match kind {
            HookKind::Foreground => &[(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND)],
            HookKind::Minimize => &[(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)],
            HookKind::WindowList => &[
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ],
            HookKind::Taskbar => &[(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW)],
        };
        let (callback, process): (WINEVENTPROC, u32) = match kind {
            HookKind::Taskbar => match crate::taskbar::primary_taskbar() {
                Some(bar) => (Some(taskbar_callback), process_id(bar)),
                None => return Self(Vec::new()),
            },
            _ => (Some(hook_callback), 0),
        };
        let hooks = ranges
            .iter()
            // SAFETY: the callbacks are static functions; out-of-context events arrive on this thread.
            .map(|&(min, max)| unsafe {
                SetWinEventHook(
                    min,
                    max,
                    None,
                    callback,
                    process,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            })
            .filter(|h| !h.is_invalid())
            .collect();
        Self(hooks)
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        for hook in self.0.drain(..) {
            // SAFETY: created by SetWinEventHook on this thread.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }
}

/// Registers `hwnd` as an app bar that reserves no space, only to receive
/// `ABN_FULLSCREENAPP`: the signal the taskbar itself uses to get out of the way.
fn register_app_bar(hwnd: HWND) {
    let mut data = app_bar(hwnd);
    // SAFETY: `data` is a fully initialised local. Registering twice fails harmlessly.
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut data);
    }
}

fn app_bar(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: events::WM_APPBAR,
        ..Default::default()
    }
}

/// Reports fullscreen applications without watching every window that moves.
pub struct FullscreenWatch(HWND);

impl FullscreenWatch {
    pub fn new(window: &Window) -> Self {
        register_app_bar(window.hwnd);
        Self(window.hwnd)
    }
}

impl Drop for FullscreenWatch {
    fn drop(&mut self) {
        let mut data = app_bar(self.0);
        // SAFETY: as above.
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data);
        }
    }
}
