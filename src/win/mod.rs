//! The Windows program: the Control Center window, the USB guard and its recovery worker,
//! CPU power settings, HWiNFO and Windows sensors. Everything else is platform-neutral.

pub mod app;
pub mod auto;
pub mod battery;
pub mod builtin;
pub mod device;
pub mod display_off;
pub mod input_lock;
pub mod entry;
pub(crate) mod gdip;
pub mod hwinfo;
pub(crate) mod game_tools;
#[cfg(feature = "setup")]
pub mod install;
pub mod power;
pub(crate) mod rtss;
pub mod setup_check;
pub mod sys;
pub mod window;
#[cfg(feature = "setup")]
pub mod wizard;
