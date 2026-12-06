#![cfg_attr(windows, windows_subsystem = "windows")]
//! Victus Pointer Guard's uninstaller, installed next to the program and listed in Installed apps.

#[cfg(windows)]
fn main() {
    victus::win::wizard::run_uninstall();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Victus Pointer Guard uninstaller runs on Windows");
}
