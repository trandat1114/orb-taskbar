//! What the header's chips can change: keyboard layouts, saved Wi-Fi networks and power
//! plans, plus the local date for the calendar. All through documented APIs.

use std::ffi::c_void;

use orb_core::system::WindowId;
use windows::Win32::Foundation::{HANDLE, HLOCAL, HWND, LPARAM, LocalFree, SYSTEMTIME, WPARAM};
use windows::Win32::Globalization::{
    DATE_YEARMONTH, GetDateFormatEx, GetLocaleInfoW, LOCALE_SLOCALIZEDDISPLAYNAME,
};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Power::{
    ACCESS_SCHEME, GetSystemPowerStatus, PowerEnumerate, PowerGetActiveScheme,
    PowerReadFriendlyName, PowerSetActiveScheme, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayoutList, HKL,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_INPUTLANGCHANGEREQUEST};
use windows_core::{GUID, PCWSTR};

// ---- keyboard ----

pub struct InputLanguage {
    /// The layout handle, as `set_input_language` takes it.
    pub layout: usize,
    pub name: String,
}

fn locale_name(layout: HKL) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: the buffer length is passed with the buffer.
    let length = unsafe {
        GetLocaleInfoW(
            (layout.0 as usize & 0xFFFF) as u32,
            LOCALE_SLOCALIZEDDISPLAYNAME,
            Some(&mut buffer),
        )
    };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

pub fn input_languages() -> Vec<InputLanguage> {
    let mut layouts = [HKL::default(); 32];
    // SAFETY: the slice carries its own length.
    let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.max(0) as usize;
    layouts[..count]
        .iter()
        .map(|&layout| InputLanguage {
            layout: layout.0 as usize,
            name: locale_name(layout),
        })
        .collect()
}

/// Switches this thread and asks `target`, the application being returned to, to follow.
pub fn set_input_language(layout: usize, target: Option<WindowId>) {
    // SAFETY: a stale layout or window only makes the calls fail.
    unsafe {
        let _ = ActivateKeyboardLayout(HKL(layout as *mut c_void), Default::default());
        if let Some(window) = target {
            let hwnd = HWND(window.0 as *mut c_void);
            let _ = PostMessageW(
                Some(hwnd),
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(layout as isize),
            );
        }
    }
}

// ---- Wi-Fi ----

pub struct WifiNetwork {
    /// The saved profile to connect with.
    pub profile: String,
    /// Percent.
    pub signal: u8,
    pub connected: bool,
}

/// Runs `work` with a WLAN handle and every wireless interface.
fn with_wlan<T: Default>(work: impl FnOnce(HANDLE, &[WLAN_INTERFACE_INFO]) -> T) -> T {
    let (mut handle, mut version) = (HANDLE::default(), 0);
    // SAFETY: the list returned by the system holds `dwNumberOfItems` entries and is freed
    // once, after the last use; the handle is closed on every path that opened it.
    unsafe {
        if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
            return T::default();
        }
        let mut list = std::ptr::null_mut();
        let mut result = T::default();
        if WlanEnumInterfaces(handle, None, &mut list) == 0 {
            let count = (*list).dwNumberOfItems as usize;
            result = work(
                handle,
                std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), count),
            );
            WlanFreeMemory(list.cast());
        }
        WlanCloseHandle(handle, None);
        result
    }
}

/// Saved networks currently in range, the connected one first, then by signal. Empty without
/// a wireless adapter or when Windows withholds the list (location access turned off).
pub fn wifi_networks() -> Vec<WifiNetwork> {
    with_wlan(|handle, interfaces| {
        let mut networks: Vec<WifiNetwork> = Vec::new();
        for interface in interfaces {
            let mut list = std::ptr::null_mut();
            // SAFETY: as in `with_wlan`.
            unsafe {
                if WlanGetAvailableNetworkList(handle, &interface.InterfaceGuid, 0, None, &mut list)
                    != 0
                {
                    continue;
                }
                let count = (*list).dwNumberOfItems as usize;
                for network in std::slice::from_raw_parts((*list).Network.as_ptr(), count) {
                    let end = network
                        .strProfileName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(0);
                    if end == 0 {
                        continue;
                    }
                    let profile = String::from_utf16_lossy(&network.strProfileName[..end]);
                    let connected = network.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0;
                    let signal = network.wlanSignalQuality.min(100) as u8;
                    match networks.iter_mut().find(|n| n.profile == profile) {
                        Some(known) => known.connected |= connected,
                        None => networks.push(WifiNetwork {
                            profile,
                            signal,
                            connected,
                        }),
                    }
                }
                WlanFreeMemory(list.cast());
            }
        }
        networks.sort_by_key(|n| (!n.connected, 100 - n.signal));
        networks
    })
}

/// Starts connecting; the header follows through the network notification.
pub fn wifi_connect(profile: &str) -> bool {
    let name: Vec<u16> = profile.encode_utf16().chain([0]).collect();
    with_wlan(|handle, interfaces| {
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: dot11_BSS_type_any,
            ..Default::default()
        };
        // SAFETY: `name` outlives the calls.
        interfaces
            .iter()
            .any(|i| unsafe { WlanConnect(handle, &i.InterfaceGuid, &parameters, None) == 0 })
    })
}

// ---- power ----

pub struct PowerPlan {
    pub id: u128,
    pub name: String,
    pub active: bool,
}

fn active_plan() -> Option<GUID> {
    let mut active = std::ptr::null_mut();
    // SAFETY: on success the system returns a GUID we release with LocalFree.
    unsafe {
        PowerGetActiveScheme(None, &mut active).ok().ok()?;
        let id = *active;
        LocalFree(Some(HLOCAL(active.cast())));
        Some(id)
    }
}

pub fn power_plans() -> Vec<PowerPlan> {
    let active = active_plan();
    let mut plans = Vec::new();
    for index in 0.. {
        let mut id = GUID::default();
        let mut size = size_of::<GUID>() as u32;
        // SAFETY: each buffer is passed with its size in bytes.
        unsafe {
            let buffer = Some((&raw mut id).cast::<u8>());
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, index, buffer, &mut size).is_err() {
                break;
            }
            let mut name = [0u16; 128];
            let mut size = size_of_val(&name) as u32;
            let buffer = Some(name.as_mut_ptr().cast::<u8>());
            if PowerReadFriendlyName(None, Some(&id), None, None, buffer, &mut size).is_err() {
                continue;
            }
            let end = name.iter().position(|&c| c == 0).unwrap_or(0);
            plans.push(PowerPlan {
                id: id.to_u128(),
                name: String::from_utf16_lossy(&name[..end]),
                active: active == Some(id),
            });
        }
    }
    plans
}

pub fn set_power_plan(id: u128) -> bool {
    // SAFETY: the GUID is a live local.
    unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(id))).is_ok() }
}

/// Minutes of battery left, when running on battery and Windows has an estimate.
pub fn battery_minutes() -> Option<u32> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: valid out pointer.
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime / 60)
}

// ---- calendar ----

/// Local year, month and day.
pub fn today() -> (i32, u32, u32) {
    // SAFETY: no pointers.
    let now = unsafe { GetLocalTime() };
    (
        i32::from(now.wYear),
        u32::from(now.wMonth),
        u32::from(now.wDay),
    )
}

/// The month's name and year in the user's locale.
pub fn month_title(year: i32, month: u32) -> String {
    let date = SYSTEMTIME {
        wYear: year as u16,
        wMonth: month as u16,
        wDay: 1,
        ..Default::default()
    };
    let mut buffer = [0u16; 80];
    // SAFETY: a null locale name means the user default; the buffer carries its length.
    let length = unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            DATE_YEARMONTH,
            Some(&date),
            PCWSTR::null(),
            Some(&mut buffer),
            PCWSTR::null(),
        )
    };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}
