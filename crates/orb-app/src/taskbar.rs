//! Puts the Windows taskbar back, also when this process is killed.

use std::path::Path;

use orb_platform_windows as platform;

/// Does nothing unless this data directory recorded that the taskbar was hidden.
pub fn restore(data: &Path) {
    if let Some(autohide) = orb_recovery::hidden_taskbar(data) {
        platform::restore_taskbar(autohide);
        orb_recovery::forget_taskbar(data);
    }
}

/// Body of the `--taskbar-guard` process.
pub fn guard(owner: u32, data: &Path) {
    platform::wait_for_exit(owner);
    restore(data);
}

pub fn start_guard(data: &Path) -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?)
        .arg("--taskbar-guard")
        .arg(std::process::id().to_string())
        .arg("--data-dir")
        .arg(data)
        .spawn()
        .map(drop)
}
