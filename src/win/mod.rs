//! The Windows program: the Control Center window, the USB guard and its recovery worker,
//! CPU power settings, HWiNFO and Windows sensors. Everything else is platform-neutral.

pub mod app;
pub mod auto;
pub mod battery;
pub mod builtin;
pub(crate) mod center;
pub mod device;
pub mod display_off;
pub mod rest;
pub mod entry;
pub mod game_icons;
pub(crate) mod game_tools;
pub(crate) mod gdip;
pub mod gpu_lock;
pub mod guard_process;
pub mod hwinfo;
pub mod input_lock;
#[cfg(feature = "setup")]
pub mod install;
pub(crate) mod language;
pub mod limiter;
pub mod nvidia;
pub(crate) mod omen;
pub mod power;
pub(crate) mod rtss;
pub mod setup_check;
pub mod sign_in;
pub mod sys;
pub(crate) mod tray_start;
pub(crate) mod tuning;
pub mod whatsapp;
pub mod window;
#[cfg(feature = "setup")]
pub mod wizard;
