//! The notification area: our icon that stands in for a hidden orb, and the other programs'.

use std::collections::HashSet;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::Shell::{
    KF_FLAG_DEFAULT, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, SHGetKnownFolderPath, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON};
use windows_core::{GUID, PCWSTR, PWSTR, w};

use crate::events;
use crate::shell::take_string;
use crate::system::{description, process_path};
use crate::window::Window;

const SIZE: usize = 32;

/// Dark disc with the accent ring and dot of the orb, straight-alpha BGRA.
fn orb_icon() -> Option<HICON> {
    const DISC: [f32; 3] = [29.0, 24.0, 22.0];
    const ACCENT: [f32; 3] = [247.0, 162.0, 122.0];
    let mut pixels = [0u8; SIZE * SIZE * 4];
    let centre = SIZE as f32 / 2.0;
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (
            (i % SIZE) as f32 + 0.5 - centre,
            (i / SIZE) as f32 + 0.5 - centre,
        );
        let d = x.hypot(y);
        let inside = |radius: f32| (radius - d + 0.5).clamp(0.0, 1.0);
        let accent = (inside(12.0) - inside(9.0)) + inside(4.0);
        for c in 0..3 {
            pixel[c] = (DISC[c] + (ACCENT[c] - DISC[c]) * accent) as u8;
        }
        pixel[3] = (inside(centre - 0.5) * 255.0) as u8;
    }
    let mask = [0u8; SIZE * SIZE / 8];
    // SAFETY: both buffers have exactly the size the dimensions and depths imply.
    unsafe {
        CreateIcon(
            None,
            SIZE as i32,
            SIZE as i32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
        .ok()
    }
}

pub struct TrayIcon {
    data: NOTIFYICONDATAW,
}

impl TrayIcon {
    /// Messages arrive at `window` as `Event::TrayActivate` and `Event::TrayMenu`.
    pub fn new(window: &Window, tooltip: &str) -> Option<Self> {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: events::WM_TRAY,
            hIcon: orb_icon()?,
            ..Default::default()
        };
        for (slot, unit) in data.szTip.iter_mut().zip(tooltip.encode_utf16().take(127)) {
            *slot = unit;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: `data` is fully initialised; the icon lives as long as this value.
        unsafe {
            let added = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
            let icon = Self { data };
            added.then(|| {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &icon.data);
                icon
            })
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        // SAFETY: deletes only our own icon, then the handle we created.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = DestroyIcon(self.data.hIcon);
        }
    }
}

/// A running application that has registered a notification area icon.
pub struct TrayApp {
    pub path: String,
    pub name: String,
    /// The tooltip it first showed; may be empty.
    pub tip: String,
    /// PNG of its tray icon as Windows recorded it; may be empty.
    pub snapshot: Vec<u8>,
}

const SETTINGS: PCWSTR = w!(r"Control Panel\NotifyIconSettings");

pub(crate) fn value(
    key: HKEY,
    subkey: PCWSTR,
    name: PCWSTR,
    kind: REG_ROUTINE_FLAGS,
) -> Option<Vec<u8>> {
    let mut size = 0;
    // SAFETY: the first call asks for the size, the second writes at most that many bytes.
    unsafe {
        RegGetValueW(key, subkey, name, kind, None, None, Some(&mut size))
            .ok()
            .ok()?;
        let mut data = vec![0u8; size as usize];
        RegGetValueW(
            key,
            subkey,
            name,
            kind,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

pub(crate) fn string(key: HKEY, subkey: PCWSTR, name: PCWSTR) -> Option<String> {
    let bytes = value(key, subkey, name, RRF_RT_REG_SZ)?;
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&wide))
}

/// Windows stores paths below known folders as `{folder id}\rest`.
fn expand(path: &str) -> Option<String> {
    let Some((id, rest)) = path.strip_prefix('{').and_then(|p| p.split_once('}')) else {
        return Some(path.into());
    };
    let id = GUID::try_from(id).ok()?;
    // SAFETY: the returned string is freed by take_string.
    let folder = unsafe { take_string(SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None))? };
    Some(folder + rest)
}

/// Full paths of running processes, and the file names of those that refuse to say.
fn running() -> (HashSet<String>, HashSet<String>) {
    let (mut paths, mut names) = (HashSet::new(), HashSet::new());
    // SAFETY: `entry` carries its size; the snapshot is closed once.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (paths, names);
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            match process_path(entry.th32ProcessID) {
                Some(path) => {
                    paths.insert(path.to_lowercase());
                }
                None => {
                    let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                    names.insert(String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase());
                }
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    (paths, names)
}

/// Read-only. Windows has no API to list other programs' tray icons, but it records every
/// program that has had one; those still running are reported.
pub fn tray_apps() -> Vec<TrayApp> {
    let (paths, names) = running();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    let mut key = HKEY::default();
    // SAFETY: valid out pointer; the key is closed below.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, SETTINGS, None, KEY_READ, &mut key) }.is_err() {
        return apps;
    }
    for index in 0.. {
        let mut name = [0u16; 64];
        let mut length = name.len() as u32;
        let subkey = PWSTR(name.as_mut_ptr());
        // SAFETY: `length` is the capacity of `name`.
        if unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(subkey),
                &mut length,
                None,
                None,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }
        let subkey = PCWSTR(subkey.0);
        let Some(path) = string(key, subkey, w!("ExecutablePath")).and_then(|p| expand(&p)) else {
            continue;
        };
        let lower = path.to_lowercase();
        let file = lower.rsplit('\\').next().unwrap_or_default();
        // Explorer's icons are network and volume, which the header already shows.
        let skip = matches!(file, "explorer.exe" | "orb-taskbar.exe");
        if skip || !(paths.contains(&lower) || names.contains(file)) || !seen.insert(lower) {
            continue;
        }
        let tip = string(key, subkey, w!("InitialTooltip")).unwrap_or_default();
        apps.push(TrayApp {
            name: description(&path),
            tip: tip.lines().next().unwrap_or_default().trim().into(),
            snapshot: value(key, subkey, w!("IconSnapshot"), RRF_RT_REG_BINARY).unwrap_or_default(),
            path,
        });
    }
    // SAFETY: opened above.
    unsafe {
        let _ = RegCloseKey(key);
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}
