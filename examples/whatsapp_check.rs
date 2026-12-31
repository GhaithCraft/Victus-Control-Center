//! Raises WhatsApp's processes for N seconds as the program does, then puts them back:
//! `cargo run --locked --example whatsapp_check -- 20`.
#[cfg(windows)]
fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let mut keeper = victus::win::whatsapp::Keeper::default();
    let start = std::time::Instant::now();
    println!("{} processes in {:?}", keeper.tick(&Default::default()), start.elapsed());
    for _ in 0..seconds / 5 {
        std::thread::sleep(std::time::Duration::from_secs(5));
        keeper.tick(&Default::default());
    }
    keeper.release();
    println!("put back");
}
#[cfg(not(windows))]
fn main() {}
