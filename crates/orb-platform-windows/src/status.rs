//! Clock, battery, network, speaker and keyboard language, plus their change events.

use std::ffi::c_void;

use orb_core::system::{SystemStatus, WindowId};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, NotifyNetworkConnectivityHintChange,
};
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, HPOWERNOTIFY, RegisterPowerSettingNotification, SYSTEM_POWER_STATUS,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::SystemServices::GUID_BATTERY_PERCENTAGE_REMAINING;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, GetWindowThreadProcessId, PostMessageW,
};
use windows_core::{PCWSTR, implement};

use crate::events::{self, WM_STATUS};

fn endpoint() -> windows_core::Result<IAudioEndpointVolume> {
    // SAFETY: COM is initialised on the UI thread.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices
            .GetDefaultAudioEndpoint(eRender, eConsole)?
            .Activate(CLSCTX_ALL, None)
    }
}

fn volume() -> Option<(u8, bool)> {
    let endpoint = endpoint().ok()?;
    // SAFETY: live interface.
    unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round() as u8, muted))
    }
}

pub fn toggle_mute() {
    if let Ok(endpoint) = endpoint() {
        // SAFETY: live interface; a null event context is allowed.
        unsafe {
            if let Ok(muted) = endpoint.GetMute() {
                let _ = endpoint.SetMute(!muted.as_bool(), std::ptr::null());
            }
        }
    }
}

/// Raises or lowers the level by `percent`; raising also unmutes.
pub fn change_volume(percent: i32) {
    if let Ok(endpoint) = endpoint() {
        // SAFETY: live interface; a null event context is allowed.
        unsafe {
            if let Ok(level) = endpoint.GetMasterVolumeLevelScalar() {
                let level = (level + percent as f32 / 100.0).clamp(0.0, 1.0);
                let _ = endpoint.SetMasterVolumeLevelScalar(level, std::ptr::null());
                if percent > 0 {
                    let _ = endpoint.SetMute(false, std::ptr::null());
                }
            }
        }
    }
}

fn network() -> Option<String> {
    // SAFETY: COM calls on live interfaces; `batch` is a valid out array.
    unsafe {
        let manager: INetworkListManager =
            CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let networks = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
        let mut batch = [None];
        let mut fetched = 0;
        networks.Next(&mut batch, Some(&mut fetched)).ok()?;
        batch[0]
            .as_ref()?
            .GetName()
            .ok()
            .map(|name| String::from_utf16_lossy(&name))
    }
}

fn battery() -> Option<(u8, bool)> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: valid out pointer.
    unsafe {
        GetSystemPowerStatus(&mut status).ok()?;
    }
    // Flag 128: no system battery. 255: unknown.
    (status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100)
        .then_some((status.BatteryLifePercent, status.ACLineStatus == 1))
}

/// The keyboard layout handle of `window`'s thread, or of this one.
pub fn input_layout(window: Option<WindowId>) -> usize {
    // SAFETY: a stale handle yields thread 0, which means the current thread.
    unsafe {
        let thread = window.map_or(0, |w| {
            GetWindowThreadProcessId(HWND(w.0 as *mut c_void), None)
        });
        GetKeyboardLayout(thread).0 as usize
    }
}

/// ISO 639 code of the Windows input language of `window`'s thread (e.g. "VIE", "ENG").
/// An input method's own internal mode (such as Unikey's V/E switch) is not visible here.
fn language(window: Option<WindowId>) -> String {
    let id = (input_layout(window) & 0xFFFF) as u32;
    let mut buffer = [0u16; 9];
    // SAFETY: the buffer length is passed with the buffer.
    let length = unsafe { GetLocaleInfoW(id, LOCALE_SISO639LANGNAME2, Some(&mut buffer)) };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize]).to_uppercase()
}

fn formatted(write: impl Fn(&mut [u16]) -> i32) -> String {
    let mut buffer = [0u16; 80];
    let length = write(&mut buffer);
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

pub fn read_status(input_window: Option<WindowId>) -> SystemStatus {
    // SAFETY: a null locale name means the user default; buffers carry their lengths.
    let time = formatted(|b| unsafe {
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            None,
            PCWSTR::null(),
            Some(b),
        )
    });
    // SAFETY: as above.
    let date = formatted(|b| unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            DATE_LONGDATE,
            None,
            PCWSTR::null(),
            Some(b),
            PCWSTR::null(),
        )
    });
    SystemStatus {
        time,
        date,
        battery: battery(),
        network: network(),
        volume: volume(),
        language: language(input_window),
    }
}

fn notify() {
    // Called on system threads: only post to the UI thread.
    notify_window(CONTROLLER.load(std::sync::atomic::Ordering::Relaxed));
}

static CONTROLLER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

fn notify_window(hwnd: isize) {
    // SAFETY: posting to a window handle is thread safe, even if it is gone.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd as *mut c_void)),
            WM_STATUS,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

unsafe extern "system" fn connectivity_changed(_: *const c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
    notify();
}

/// Battery and network notifications. Event driven, so it costs nothing while idle.
pub struct StatusWatch {
    power: Option<HPOWERNOTIFY>,
    network: HANDLE,
}

impl StatusWatch {
    pub fn new() -> Self {
        let controller = events::controller();
        CONTROLLER.store(controller.0 as isize, std::sync::atomic::Ordering::Relaxed);
        let mut network = HANDLE::default();
        // SAFETY: the callback is a static function and is cancelled in Drop.
        let power = unsafe {
            let _ = NotifyNetworkConnectivityHintChange(
                Some(connectivity_changed),
                None,
                0,
                &mut network,
            );
            RegisterPowerSettingNotification(
                HANDLE(controller.0),
                &GUID_BATTERY_PERCENTAGE_REMAINING,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
            .ok()
        };
        Self { power, network }
    }
}

impl Default for StatusWatch {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for StatusWatch {
    fn drop(&mut self) {
        // SAFETY: handles came from the matching registration calls.
        unsafe {
            if let Some(power) = self.power.take() {
                let _ = UnregisterPowerSettingNotification(power);
            }
            if !self.network.is_invalid() {
                let _ = CancelMibChangeNotify2(self.network);
            }
        }
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeChanged;

impl IAudioEndpointVolumeCallback_Impl for VolumeChanged_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        notify();
        Ok(())
    }
}

/// Speaker volume notifications, registered only while the panel is visible.
pub struct VolumeWatch {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl VolumeWatch {
    pub fn new() -> Option<Self> {
        let endpoint = endpoint().ok()?;
        let callback: IAudioEndpointVolumeCallback = VolumeChanged.into();
        // SAFETY: the callback is kept alive until it is unregistered in Drop.
        unsafe {
            endpoint.RegisterControlChangeNotify(&callback).ok()?;
        }
        Some(Self { endpoint, callback })
    }
}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        // SAFETY: registered in `new`.
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
        }
    }
}
