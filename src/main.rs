// Victus Control Center (Victus Pointer Guard): USB mouse sleep guard and CPU thermal control
// for the HP Victus 16. See README.md.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    victus::win::entry::main();
    #[cfg(not(windows))]
    eprintln!("Victus Control Center runs on Windows. Elsewhere, render a preview: cargo run --example preview");
}
