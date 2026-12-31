//! Every Win32, DWM, Direct2D, DirectWrite and DirectComposition call lives in this crate.
//!
//! All functions that touch windows must be called on the UI thread. `unsafe` blocks are
//! FFI calls; each carries the invariant that makes it sound when it is not simply
//! "all pointers refer to live locals for the duration of the call".

mod compositor;
mod events;
mod ime;
mod quick;
mod shell;
mod startup;
mod status;
mod system;
mod taskbar;
mod tray;
mod window;

pub use compositor::{Compositor, Surface, render_png};
pub use events::{Event, Target, pump, run};
pub use quick::{
    InputLanguage, PowerPlan, WifiNetwork, battery_minutes, input_languages, month_title,
    power_plans, set_input_language, set_power_plan, today, wifi_connect, wifi_networks,
};
pub use shell::{IconImage, decode_image, init_com, installed_apps, load_icon};
pub use startup::{Startup, set_startup, startup};
pub use status::{StatusWatch, VolumeWatch, change_volume, input_layout, read_status, toggle_mute};
pub use system::*;
pub use taskbar::{
    hide_taskbar, restore_taskbar, taskbar_autohides, taskbar_visible, wait_for_exit,
};
pub use tray::{TrayApp, TrayIcon, tray_apps};
pub use window::{Window, WindowKind, signal_existing_instance, single_instance};
