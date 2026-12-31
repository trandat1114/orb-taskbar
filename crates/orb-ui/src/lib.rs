//! The expanded panel as a testable model: rows, selection, text entry, hit testing
//! and the scene to draw.

mod calendar;
mod nav;
mod panel;
mod status;
mod view;

pub use calendar::Calendar;
pub use nav::{Control, Tab};
pub use panel::{Command, Mode, Panel, Row};
pub use status::StatusTarget;
pub use view::{HEIGHT, SEARCH, WIDTH};
