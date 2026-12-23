//! Read-only audit: cargo run --locked --example check_history -- <data folder> [game.exe]
use std::{fs, path::PathBuf};
use victus::{
    policy::{
        session_report::Report,
        tuning::{review, suspected_limit},
    },
    settings::{Settings, FC5},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let dir = PathBuf::from(args.next().ok_or("pass a data directory")?);
    let game = args
        .next()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or(FC5.into());
    let reports: Vec<Report> = serde_json::from_slice(&fs::read(dir.join("session-reports.json"))?)?;
    let saved: Settings = serde_json::from_slice(&fs::read(dir.join("settings.json"))?)?;
    let mut s = saved.clone();
    if game == FC5 && s.fc5_backup.is_none() {
        s.toggle_fc5()?;
        let p = s.prefs(FC5);
        let cpu = s.game_profiles[FC5];
        println!(
            "Preset simulation: {} -> {} FPS, {:?}, {}..{} MHz, OMEN switching = {}",
            saved.prefs(FC5).fps,
            p.fps,
            p.mode(),
            cpu.floor,
            cpu.cap,
            s.use_omen_for(FC5)
        );
        s = Settings::load(Some(&s.to_json()));
        s.toggle_fc5()?;
        assert_eq!(s, saved, "preset did not restore settings");
        println!("Undo restored all settings in memory");
    }
    println!(
        "Read {} reports. {} for {game}. Possible lower limit: {:?}",
        reports.len(),
        reports.iter().filter(|r| r.game == game).count(),
        suspected_limit(&reports, &game)
    );
    println!("{}", review(&reports, &game, 0).text(&game));
    Ok(())
}
