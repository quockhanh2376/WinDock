//! OS-specific code. Windows is implemented now; a Linux (Ubuntu) module can be
//! added later exposing the same functions:
//! `desktop::{attach, on_move_end, hidden_reason, lift_above_desktop}`, `Collector::{new, machine, nics}`, `set_adapter`,
//! `autostart::{is_enabled, set}`, `open_network_connections`,
//! `single_instance`, `is_elevated`, `promote_tray_icon`.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
