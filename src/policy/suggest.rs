//! A better FPS goal for a game, from its last sessions, with the reason.
//! Nothing is applied here: the user presses the button.
use super::{
    nvidia::Nvidia,
    session_report::Report,
    tuning::{Preferences, GOALS},
};

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Verdict {
    /// Too little play with the present settings.
    #[default]
    Unknown,
    /// The goal suits the game: the share of play that met it, in percent.
    Fits(u32),
    Set { fps: u32, why: String },
}

/// Enough play to judge: five minutes of readings.
const PLAY: u32 = 60;

fn quantile(v: &[(f64, u32)], q: f64) -> f64 {
    let all: u32 = v.iter().map(|x| x.1).sum();
    let mut n = 0;
    v.iter()
        .find(|x| {
            n += x.1;
            f64::from(n) >= q * f64::from(all)
        })
        .map_or(0., |x| x.0)
}

/// The sessions' advice, unless NVIDIA App stops the game even earlier.
pub fn suggest(reports: &[Report], game: &str, p: Preferences, nvidia: Option<Nvidia>) -> Verdict {
    let found = from_play(reports, game, p);
    let Some(limit) = nvidia.and_then(|n| n.fps).filter(|f| p.multiple() == 1 && f64::from(*f) < f64::from(p.fps) * 0.97) else {
        return found;
    };
    match (GOALS.into_iter().rev().find(|g| *g <= limit), &found) {
        (_, Verdict::Set { fps, .. }) if *fps < limit => found,
        (Some(fps), _) => Verdict::Set {
            fps,
            why: format!("NVIDIA App limits this game to {limit} FPS, so {} is out of reach. A goal of {fps} matches it. To go higher, raise Max Frame Rate in NVIDIA App first.", p.fps),
        },
        _ => found,
    }
}

fn from_play(reports: &[Report], game: &str, p: Preferences) -> Verdict {
    // The readings are base FPS or final FPS depending on the generator, so a factor cannot be judged.
    if p.multiple() > 1 {
        return Verdict::Unknown;
    }
    let same = |q: Preferences| (q.generation, q.resolution, q.quality, q.scaling) == (p.generation, p.resolution, p.quality, p.scaling);
    let usable: Vec<_> = reports
        .iter()
        .rev()
        .filter(|r| r.game == game)
        .filter_map(|r| r.insights.as_ref())
        .filter(|a| a.play >= 24 && !a.context.mixed && !a.disagreement() && !a.excess() && same(a.context.prefs))
        .take(3)
        .collect();
    let groups = || usable.iter().flat_map(|a| &a.groups).filter(|b| b.n > 0);
    let sorted = |busy: bool| {
        let mut v: Vec<(f64, u32)> = groups().filter(|b| !busy || b.load >= 90).map(|b| (b.fps / f64::from(b.n), b.n)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    let (all, full) = (sorted(false), sorted(true));
    let count = |v: &[(f64, u32)]| v.iter().map(|x| x.1).sum::<u32>();
    let n = count(&all);
    if n < PLAY {
        return Verdict::Unknown;
    }
    let goal = f64::from(p.fps);
    let met = all.iter().filter(|x| x.0 >= goal * 0.97).map(|x| x.1).sum::<u32>();
    if met * 2 >= n {
        return Verdict::Fits(met * 100 / n);
    }
    let (low, top) = (quantile(&all, 0.25), quantile(&all, 0.75));
    let (fps, why) = if top - low <= top * 0.03 && (n - count(&full)) * 3 >= n {
        let fps = GOALS.into_iter().min_by_key(|g| (f64::from(*g) - top).abs() as u32).unwrap_or(p.fps);
        (fps, format!("Play stays near {top:.0} FPS with GPU load to spare, so a limit in the game probably holds it. A goal of {fps} matches it. To go higher, lift the limit in the game first."))
    } else if count(&full) * 2 >= n {
        let held = quantile(&full, 0.25);
        let Some(fps) = GOALS.into_iter().rev().find(|g| f64::from(*g) <= held * 1.03) else { return Verdict::Unknown };
        (fps, format!("With the graphics card full, the game holds about {held:.0} FPS. A goal of {fps} gives steadier frames. To aim for {}, lower shadows, volumetrics or water in the game.", p.fps))
    } else {
        return Verdict::Unknown;
    };
    if fps < p.fps {
        Verdict::Set { fps, why }
    } else {
        Verdict::Fits(met * 100 / n)
    }
}
