//! Victus Control Center 12 (Victus Pointer Guard): the USB mouse sleep guard and CPU thermal
//! control for the HP Victus 16, ported from the Go program 11.11.3 with every feature and
//! setting, in a dark interface.
//!
//! Everything except `win` is platform-neutral and tested on any system:
//! - `policy`: the Go program's decisions, module by module, with its tests
//! - `settings`, `store`: settings.json (same format as Go), atomic writes, the event log
//! - `forms`: the settings lists, the profile editor and status texts
//! - `ui`: the Control Center as drawing commands with its clickable areas
//! - `setup_scene`: the installer's screens
//! - `draw`: the drawing commands shared by all of them

pub mod arabic;
pub mod draw;
pub mod forms;
pub mod policy;
pub mod settings;
pub mod setup_scene;
pub mod store;
pub mod ui;

#[cfg(windows)]
pub mod win;
