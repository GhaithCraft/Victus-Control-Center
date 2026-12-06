#![cfg_attr(windows, windows_subsystem = "windows")]
//! Victus Pointer Guard Setup (12.x): installs the program for all users in Program Files,
//! replacing 11.x in place. It carries the program and the uninstaller (built first by
//! tools/release.sh); the work is done by src/win/install.rs and the window by src/win/wizard.rs.

#[cfg(windows)]
fn main() {
    use victus::win::install::Payload;
    victus::win::wizard::run_setup(Payload {
        app: include_bytes!("../../payload/VictusPointerGuardV11.exe"),
        uninstaller: include_bytes!("../../payload/Uninstall.exe"),
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Victus Pointer Guard Setup runs on Windows");
}
