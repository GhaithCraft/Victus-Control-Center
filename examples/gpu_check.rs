//! Prints what the stuck-graphics-card check reads. Changes nothing.
#[cfg(windows)]
fn main() {
    for _ in 0..3 {
        let s = victus::win::builtin::Nvml::open().clock_state();
        println!("{s:?} stuck={:?}", s.map(|s| s.stuck()));
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
#[cfg(not(windows))]
fn main() {}
