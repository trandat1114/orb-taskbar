//! Every Win32, DWM, Direct2D, DirectWrite and DirectComposition call lives in this crate.
//!
//! All functions that touch windows must be called on the UI thread. `unsafe` blocks are
//! FFI calls; each carries the invariant that makes it sound when it is not simply
//! "all pointers refer to live locals for the duration of the call".

mod compositor;
mod events;
mod shell;
mod status;
mod system;
mod window;

pub use compositor::{Compositor, Surface, render_png};
pub use events::{Event, Target, pump, run};
pub use shell::{IconImage, init_com, installed_apps, load_icon};
pub use status::{StatusWatch, VolumeWatch, read_status, toggle_mute};
pub use system::*;
pub use window::{Window, WindowKind, signal_existing_instance, single_instance};
