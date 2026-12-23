//! Reproduce episode metrics without launching the app or touching settings.
use serde::Deserialize;
use victus::policy::{
    activity::{Hitch, Phase},
    center::Tracker,
};
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Timeline {
    hitches: Vec<Hitch>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("pass last-hitches.json")?;
    let x: Timeline = serde_json::from_slice(&std::fs::read(path)?)?;
    let a = Tracker::default().finish(&x.hitches, 0);
    println!(
        "{} events during play, {} episodes. {:.3} seconds in slow frames.",
        x.hitches.iter().filter(|h| h.phase == Phase::Play).count(),
        a.play,
        a.total_slow_us as f64 / 1e6
    );
    if let Some(e) = a.longest {
        println!(
            "Largest episode: {} events over {:.3} s, {:.3} s slow ({:.1}%).",
            e.bursts,
            (e.end_ms - e.start_ms) as f64 / 1000.,
            e.slow_us as f64 / 1e6,
            100. * e.slow_us as f64 / a.total_slow_us.max(1) as f64
        );
    }
    if let Some(e) = a.freeze {
        println!("Worst single frame: {:.1} ms.", e.worst_us as f64 / 1000.);
    }
    Ok(())
}
