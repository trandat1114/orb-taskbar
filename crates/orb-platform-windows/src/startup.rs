//! Starting with Windows, through the user's `Run` key. The registry is the only record:
//! the choice belongs to this machine and must not roam with settings.json.

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RegDeleteKeyValueW, RegSetKeyValueW,
};
use windows_core::{HSTRING, PCWSTR, w};

use crate::tray::{string, value};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Windows ignores longer commands in the `Run` key.
const MAX_COMMAND: usize = 260;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// Not registered, or another copy of the program is.
    Off,
    On,
    /// Registered, but the user turned it off in Task Manager or Windows Settings.
    Blocked,
}

/// `command` identifies this copy of the program.
pub fn startup(command: &str) -> Startup {
    read(RUN, APPROVED, command)
}

/// Turning it on replaces the entry of another copy.
pub fn set_startup(command: &str, on: bool) -> bool {
    write(RUN, command, on)
}

fn read(run: &str, approved: &str, command: &str) -> Startup {
    let name = w!("OrbTaskbar");
    let run = HSTRING::from(run);
    let registered = string(HKEY_CURRENT_USER, PCWSTR(run.as_ptr()), name);
    if !registered.is_some_and(|c| c.eq_ignore_ascii_case(command)) {
        return Startup::Off;
    }
    let approved = HSTRING::from(approved);
    let approved = PCWSTR(approved.as_ptr());
    // An odd first byte means disabled; without a record the entry runs.
    match value(HKEY_CURRENT_USER, approved, name, RRF_RT_REG_BINARY) {
        Some(state) if state.first().is_some_and(|b| b & 1 == 1) => Startup::Blocked,
        _ => Startup::On,
    }
}

fn write(run: &str, command: &str, on: bool) -> bool {
    let name = w!("OrbTaskbar");
    let run = HSTRING::from(run);
    if !on {
        // SAFETY: both names are null-terminated and outlive the call.
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &run, name) }.is_ok();
    }
    let wide: Vec<u16> = command.encode_utf16().chain([0]).collect();
    if wide.len() > MAX_COMMAND {
        return false;
    }
    // SAFETY: the size is that of `wide` in bytes, terminator included.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &run,
            name,
            REG_SZ.0,
            Some(wide.as_ptr().cast()),
            (wide.len() * 2) as u32,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    #[test]
    fn registers_only_this_copy_and_respects_task_manager() {
        // A key of its own: the real `Run` key is never touched.
        let root = format!(r"Software\OrbTaskbarTest-{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\Approved"));
        let command = r#""C:\Orb é\orb-taskbar.exe""#;

        assert_eq!(read(&run, &approved, command), Startup::Off);
        assert!(write(&run, command, true));
        assert_eq!(read(&run, &approved, command), Startup::On);
        assert_eq!(read(&run, &approved, r"D:\other.exe"), Startup::Off);

        for (state, expected) in [(3u8, Startup::Blocked), (2, Startup::On)] {
            let bytes = [state, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: the size is that of `bytes`.
            let written = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(&approved),
                    w!("OrbTaskbar"),
                    REG_BINARY.0,
                    Some(bytes.as_ptr().cast()),
                    bytes.len() as u32,
                )
            };
            assert!(written.is_ok());
            assert_eq!(read(&run, &approved, command), expected);
        }

        assert!(write(&run, command, false));
        assert_eq!(read(&run, &approved, command), Startup::Off);
        assert!(!write(&run, &"x".repeat(MAX_COMMAND), true));
        // SAFETY: deletes only the key made above.
        assert!(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) }.is_ok());
    }
}
