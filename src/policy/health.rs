//! What your games cost the laptop (12.2.0), for the Health page, from the session reports:
//! - what comfort costs: the frames and the CPU power at each frequency cap a game ran at, and
//!   the lowest cap that kept the frames;
//! - the last session's strain: why the GPU held its clocks, its video memory and hot spot;
//! - cooling over months: how many degrees each watt adds, in sessions that can be compared;
//! - the battery while playing;
//! - alerts after a session (12.3.0): what is worth a look, told once until it clears.
//!
//! Reading only: nothing here changes a setting. A suggestion is shown, never applied.

use std::cmp::Reverse;

use crate::policy::session_report::{cap_rank, cap_text, duration, stamp, CapStat, Comfort, Report};

/// Readings at a cap before it is compared: one minute.
pub const LEVEL_MIN: usize = 12;
/// FPS readings at a cap before its frames are compared.
pub const FPS_MIN: usize = 6;
/// The frames "held" at a lower cap: within 3 %.
pub const HOLD: f64 = 0.97;
/// The GPU "set the pace": at full load in 80 % of readings.
pub const BOUND: f64 = 0.8;
/// Cooling is compared over sessions of 10 minutes or more that started cool.
pub const COMPARABLE_SECONDS: i64 = 600;
pub const COOL_START: f64 = 60.0;
/// ... and drew 40 W or more, CPU and GPU together.
pub const RISE_MIN_W: f64 = 40.0;
/// The first three such sessions against the last three, at least two weeks apart.
pub const TREND_EACH: usize = 3;
pub const TREND_DAYS: i64 = 14;
/// The battery card sums up the last sessions of every game.
pub const BATTERY_SESSIONS: usize = 10;
/// Caps in the table.
pub const TABLE_ROWS: usize = 4;

/// How a card reads at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Mark {
    #[default]
    Neutral,
    Good,
    Watch,
    Look,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Card {
    pub head: String,
    pub mark: Mark,
    pub rows: Vec<(String, String)>,
    pub note: String,
}

/// Everything the Health page shows for one game (the battery: for every game).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Health {
    pub game: String,
    /// "7 sessions since 08/12".
    pub scope: String,
    pub last: Card,
    pub cost: Card,
    /// Cap, FPS, CPU power, CPU temperature, GPU-bound share: one row per cap.
    pub cost_table: Vec<[String; 5]>,
    pub cooling: Card,
    /// Degrees per watt against the first sessions, -0.3 to 0.3, oldest first: CPU and GPU.
    pub cooling_points: [Vec<f64>; 2],
    pub battery: Card,
}

// ------------------------------------------------------------------ what comfort costs

/// The readings at each cap over all the sessions given, highest cap first.
pub fn merged_caps(reports: &[&Report]) -> Vec<CapStat> {
    let mut out: Vec<CapStat> = Vec::new();
    for c in reports.iter().flat_map(|r| r.by_cap.iter()) {
        match out.iter_mut().find(|x| x.cap == c.cap) {
            Some(x) => x.merge(c),
            None => out.push(*c),
        }
    }
    out.sort_by_key(|c| Reverse(cap_rank(c.cap)));
    out
}

// ------------------------------------------------------------------ what a cut buys (12.3.0)

/// Readings at a cap before it counts in what a cut buys, readings in all, caps and their span.
pub const BUY_LEVEL_MIN: usize = 30;
pub const BUY_MIN: usize = 600;
pub const BUY_CAPS: usize = 4;
pub const BUY_SPAN: u32 = 300;
/// "Little": under a quarter of a degree per 100 MHz, two standard errors included, with the GPU
/// making two thirds of the heat or more.
pub const BUY_LITTLE: f64 = 0.25;
pub const BUY_GPU_SHARE: f64 = 2.0 / 3.0;

/// What 100 MHz of cap bought in a game, compared at the same GPU power.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutsBuy {
    /// °C of CPU temperature per 100 MHz less, and its standard error.
    pub degrees: f64,
    pub se: f64,
    /// W of CPU package power per 100 MHz less.
    pub watts: f64,
    /// The GPU's share of the power of both.
    pub gpu_share: f64,
    /// Readings, caps, and the span of the caps in MHz.
    pub n: usize,
    pub caps: usize,
    pub span: u32,
}

impl CutsBuy {
    /// Each 100 MHz bought little, surely, and the GPU made most of the heat.
    pub fn little(&self) -> bool {
        self.degrees + 2.0 * self.se < BUY_LITTLE && self.gpu_share >= BUY_GPU_SHARE
    }
}

/// What a cut bought in a game, over all its sessions.
pub fn game_cuts_buy(reports: &[Report], game: &str) -> Option<CutsBuy> {
    cuts_buy(&merged_caps(&reports.iter().filter(|r| r.game == game).collect::<Vec<_>>()))
}

/// Whether cuts buy little, given what they bought over a game's sessions (oldest first): the
/// measure, whether cuts buy little, and whether that was kept from an earlier measure (12.5.0).
/// Once an earlier measure said so, it takes the estimate itself reaching a quarter of a degree
/// to undo it: a session run by the engine puts its lower caps in hotter moments, which widens
/// the uncertainty more than it moves the estimate. After the first Red Dead Redemption 2
/// session with 12.4.0 the measure went from 0.10 °C within 0.14 to 0.10 within 0.17, no longer
/// "surely" under a quarter of a degree, and the next session would have cut as usual again.
pub fn little_of(of: &[&Report]) -> Option<(CutsBuy, bool, bool)> {
    let now = cuts_buy(&merged_caps(of))?;
    if now.little() {
        return Some((now, true, false));
    }
    let before = (1..of.len()).any(|k| cuts_buy(&merged_caps(&of[..k])).is_some_and(|b| b.little()));
    let kept = before && now.degrees < BUY_LITTLE && now.gpu_share >= BUY_GPU_SHARE;
    Some((now, kept, kept))
}

/// `little_of` for one game.
pub fn game_cuts_little(reports: &[Report], game: &str) -> Option<(CutsBuy, bool, bool)> {
    little_of(&reports.iter().filter(|r| r.game == game).collect::<Vec<_>>())
}

/// Weighted least squares over the caps a game ran at: the CPU's temperature (and power) as a
/// constant, plus so much per W of GPU power, plus so much per 100 MHz of cap. The engine cuts
/// when it is hot, so heavier scenes sit at lower caps; the GPU's power stands for the scenes,
/// and what is left is what the cap bought. In closed-loop simulations of this laptop the
/// measure came out 0.2 to 0.4 °C under the truth, both where cuts cool a degree or more per
/// 100 MHz and where they cool a tenth of that, so a quarter of a degree keeps them apart.
pub fn cuts_buy(levels: &[CapStat]) -> Option<CutsBuy> {
    let rows: Vec<[f64; 5]> = levels
        .iter()
        .filter(|c| c.cap > 0 && c.cpu_t_n.min(c.gpu_w_n).min(c.cpu_w_n) >= BUY_LEVEL_MIN)
        .filter_map(|c| Some([c.cpu_t_n.min(c.gpu_w_n) as f64, c.cpu_t()?, c.gpu_w()?, c.cap as f64 / 100.0, c.cpu_w()?]))
        .collect();
    let n = rows.iter().map(|r| r[0]).sum::<f64>();
    let caps: Vec<u32> = levels.iter().filter(|c| c.cap > 0 && c.cpu_t_n.min(c.gpu_w_n).min(c.cpu_w_n) >= BUY_LEVEL_MIN).map(|c| c.cap).collect();
    let span = caps.iter().max()? - caps.iter().min()?;
    if rows.len() < BUY_CAPS || (n as usize) < BUY_MIN || span < BUY_SPAN {
        return None;
    }
    // The GPU's power only where it moved between the caps; otherwise the cap alone.
    let mean = |k: usize| rows.iter().map(|r| r[0] * r[k]).sum::<f64>() / n;
    let gpu_var = rows.iter().map(|r| r[0] * (r[2] - mean(2)).powi(2)).sum::<f64>() / n;
    let cols: Vec<usize> = if gpu_var >= 1.0 { vec![2, 3] } else { vec![3] };
    let (t, t_se) = wls(&rows, &cols, 1)?;
    let (w, _) = wls(&rows, &cols, 4)?;
    let k = cols.len(); // the cap is the last column
    let (cpu, gpu) = (mean(4), mean(2));
    Some(CutsBuy { degrees: t[k], se: t_se, watts: w[k], gpu_share: gpu / (cpu + gpu), n: n as usize, caps: rows.len(), span })
}

/// Fits rows[y] = b0 + Σ b_i × rows[cols_i], weighted by rows[0]; returns the coefficients and
/// the last one's standard error (from the weighted residuals).
fn wls(rows: &[[f64; 5]], cols: &[usize], y: usize) -> Option<(Vec<f64>, f64)> {
    let k = cols.len() + 1;
    let x = |r: &[f64; 5], i: usize| if i == 0 { 1.0 } else { r[cols[i - 1]] };
    let mut a = vec![vec![0.0; k]; k];
    let mut b = vec![0.0; k];
    for r in rows {
        let f: Vec<f64> = (0..k).map(|i| x(r, i)).collect();
        for (i, fi) in f.iter().enumerate() {
            for (j, fj) in f.iter().enumerate() {
                a[i][j] += r[0] * fi * fj;
            }
            b[i] += r[0] * fi * r[y];
        }
    }
    let inv = invert(a)?;
    let coef: Vec<f64> = (0..k).map(|i| (0..k).map(|j| inv[i][j] * b[j]).sum()).collect();
    let dof = rows.len().checked_sub(k).filter(|d| *d > 0)? as f64;
    // Weighted by reading counts, the residuals give the variance of one reading.
    let rss = rows.iter().map(|r| r[0] * (r[y] - (0..k).map(|i| coef[i] * x(r, i)).sum::<f64>()).powi(2)).sum::<f64>();
    Some((coef, (rss / dof * inv[k - 1][k - 1]).sqrt()))
}

/// Gauss-Jordan inverse of a small matrix; None when it is singular.
fn invert(mut a: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let k = a.len();
    let mut inv: Vec<Vec<f64>> = (0..k).map(|i| (0..k).map(|j| if i == j { 1.0 } else { 0.0 }).collect()).collect();
    for c in 0..k {
        let p = (c..k).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-9 {
            return None;
        }
        a.swap(c, p);
        inv.swap(c, p);
        let d = a[c][c];
        for j in 0..k {
            a[c][j] /= d;
            inv[c][j] /= d;
        }
        for i in 0..k {
            if i != c {
                let f = a[i][c];
                for j in 0..k {
                    a[i][j] -= f * a[c][j];
                    inv[i][j] -= f * inv[c][j];
                }
            }
        }
    }
    Some(inv)
}

/// What a lower cap costs in a game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cost {
    /// No cap has a minute of readings yet.
    NotYet,
    /// One cap so far.
    OneCap(CapStat),
    /// Down to `to`, the frames held.
    Free { from: CapStat, to: CapStat },
    /// The first cap below `from` already cost frames.
    Costs { from: CapStat, below: CapStat },
}

/// Compares the caps: frames, where both caps have FPS readings; otherwise whether the GPU set
/// the pace. Going down from the highest cap, it stops at the first cap that cost frames.
pub fn cost(levels: &[CapStat]) -> Cost {
    let lv: Vec<CapStat> = levels.iter().filter(|c| c.n >= LEVEL_MIN).copied().collect();
    let Some(&top) = lv.first() else { return Cost::NotYet };
    if lv.len() == 1 {
        return Cost::OneCap(top);
    }
    let fps = |c: &CapStat| c.fps().filter(|_| c.fps_n >= FPS_MIN);
    let holds = |c: &CapStat| match (fps(c), fps(&top)) {
        (Some(a), Some(b)) => a >= b * HOLD,
        _ => c.gpu_bound().is_some_and(|b| b >= BOUND),
    };
    let mut best = top;
    for c in &lv[1..] {
        if !holds(c) {
            break;
        }
        best = *c;
    }
    if best.cap == top.cap {
        Cost::Costs { from: top, below: lv[1] }
    } else {
        Cost::Free { from: top, to: best }
    }
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

/// The caps the table shows (at most TABLE_ROWS): the highest, those the conclusion names,
/// then those with the most readings; highest first.
fn table_levels(levels: &[CapStat], named: &[u32]) -> Vec<CapStat> {
    let lv: Vec<CapStat> = levels.iter().filter(|c| c.n >= LEVEL_MIN).copied().collect();
    let mut keep: Vec<CapStat> = Vec::new();
    for c in lv.iter().take(1).chain(lv.iter().filter(|c| named.contains(&c.cap))) {
        if keep.len() < TABLE_ROWS && !keep.iter().any(|k| k.cap == c.cap) {
            keep.push(*c);
        }
    }
    let mut rest: Vec<CapStat> = lv.iter().filter(|c| !keep.iter().any(|k| k.cap == c.cap)).copied().collect();
    rest.sort_by_key(|c| Reverse(c.n));
    keep.extend(rest.into_iter().take(TABLE_ROWS.saturating_sub(keep.len())));
    keep.sort_by_key(|c| Reverse(cap_rank(c.cap)));
    keep
}

/// What the caps did to the frames, where the game's FPS were measured; empty otherwise.
fn frames_text(levels: &[CapStat]) -> String {
    let fps = |c: &CapStat| c.fps().filter(|_| c.fps_n >= FPS_MIN);
    match cost(levels) {
        Cost::Free { from, to } => {
            if let (Some(a), Some(b)) = (fps(&from), fps(&to)) {
                return format!("Down to {} the frames held ({b:.0} FPS against {a:.0} at {}).", cap_text(to.cap), cap_text(from.cap));
            }
        }
        Cost::Costs { from, below } => {
            if let (Some(a), Some(b)) = (fps(&from), fps(&below)) {
                if a > 0.0 {
                    return format!("Below {} the frames fell {:.0} % ({b:.0} FPS against {a:.0}).", cap_text(from.cap), (1.0 - b / a) * 100.0);
                }
            }
        }
        _ => {}
    }
    String::new()
}

/// Without FPS: how often the GPU set the pace, over every cap.
fn pace_text(levels: &[CapStat]) -> String {
    let (bound, n) = levels.iter().fold((0, 0), |(b, n), c| (b + c.bound, n + c.load_n));
    match (n >= LEVEL_MIN).then(|| bound as f64 / n as f64) {
        Some(b) if b >= BOUND => format!("The GPU was at full load in {} of readings: the CPU's speed hardly held the frames back.", pct(b)),
        Some(b) if b >= 0.5 => format!("The GPU was at full load in {} of readings.", pct(b)),
        Some(b) => format!("The GPU was at full load in only {} of readings: the CPU's speed matters in this game.", pct(b)),
        None => String::new(),
    }
}

fn cost_card(levels: &[CapStat], buy: Option<(CutsBuy, bool)>, followed: &str) -> (Card, Vec<[String; 5]>) {
    let named: Vec<u32> = match cost(levels) {
        Cost::Free { to, .. } => vec![to.cap],
        Cost::Costs { below, .. } => vec![below.cap],
        _ => Vec::new(),
    };
    let table = table_levels(levels, &named)
        .iter()
        .map(|c| {
            [
                cap_text(c.cap),
                c.fps().filter(|_| c.fps_n >= FPS_MIN).map(|f| format!("{f:.0}")).unwrap_or_else(|| "–".into()),
                c.cpu_w().map(|w| format!("{w:.0} W")).unwrap_or_else(|| "–".into()),
                c.cpu_t().map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "–".into()),
                c.gpu_bound().map(pct).unwrap_or_else(|| "–".into()),
            ]
        })
        .collect();
    // Why FPS are missing, when that is known; and, after a measured conclusion, the frames.
    let missing = if followed.is_empty() { String::new() } else { format!(" FPS not measured (HWiNFO followed {followed}).") };
    let with_tail = |note: String| {
        let frames = frames_text(levels);
        format!("{note}{}{frames}{missing}", if frames.is_empty() { "" } else { " " })
    };
    // Measured at the same GPU power (12.3.0): what each 100 MHz bought.
    if let Some((b, little)) = buy {
        let measured = format!("At the same GPU power, 100 MHz less bought {:.1} °C and {:.1} W here ({} readings, {} caps).", b.degrees.max(0.0), b.watts.max(0.0), b.n, b.caps);
        let card = if little {
            Card {
                head: "Cuts buy little here".into(),
                mark: Mark::Good,
                note: with_tail(format!(
                    "{measured} The GPU drew {} of the power and the shared cooling brings its heat to the CPU, so the engine keeps the CPU's speed. It still cuts 5 °C above the target or with throttling, and holds 100 MHz lower after a short burst.",
                    pct(b.gpu_share)
                )),
                ..Default::default()
            }
        } else {
            Card { head: format!("Each 100 MHz cools {:.1} °C here", b.degrees), note: with_tail(format!("{measured} Cuts cool this game, so the engine uses them as usual.")), ..Default::default() }
        };
        return (card, table);
    }
    let card = match cost(levels) {
        Cost::NotYet => Card {
            head: "Not measured yet".into(),
            note: "Each cap needs a minute of readings. Play this game with Auto on and HWiNFO sharing its readings.".into(),
            ..Default::default()
        },
        Cost::OneCap(c) => match c.gpu_bound() {
            Some(b) if b >= BOUND => Card {
                head: format!("The GPU set the pace at {}", cap_text(c.cap)),
                mark: Mark::Good,
                note: format!("The GPU was at full load in {} of readings, so the CPU cap did not hold the frames back. Sessions at other caps show what a cut buys here.{missing}", pct(b)),
                ..Default::default()
            },
            Some(b) if b < 0.5 => Card {
                head: format!("The CPU set the pace at {}", cap_text(c.cap)),
                note: format!("The GPU was at full load in only {} of readings: a lower cap would likely cost frames in this game.", pct(b)),
                ..Default::default()
            },
            Some(b) => Card {
                head: format!("Mixed at {}", cap_text(c.cap)),
                note: format!("The GPU set the pace in {} of readings. A session at another cap shows what a step costs.", pct(b)),
                ..Default::default()
            },
            None => Card { head: format!("One cap so far: {}", cap_text(c.cap)), note: "A comparison needs readings at a second cap.".into(), ..Default::default() },
        },
        Cost::Free { from, to } => {
            let fps = |c: &CapStat| c.fps().filter(|_| c.fps_n >= FPS_MIN);
            let measured = fps(&from).is_some() && fps(&to).is_some();
            // Frames first when they were measured; otherwise the GPU's pace comes last.
            let mut said = if measured { vec![frames_text(levels)] } else { Vec::new() };
            let mut saved = Vec::new();
            if let (Some(a), Some(b)) = (from.cpu_w(), to.cpu_w()) {
                if a - b >= 0.5 {
                    saved.push(format!("{:.0} W less CPU power", a - b));
                }
            }
            if let (Some(a), Some(b)) = (from.cpu_t(), to.cpu_t()) {
                if a - b >= 0.5 {
                    saved.push(format!("{:.0} °C cooler", a - b));
                }
            }
            if !saved.is_empty() {
                said.push(format!("At {} it was {}.", cap_text(to.cap), saved.join(", ")));
                if let (Some(a), Some(b)) = (from.gpu_w(), to.gpu_w()) {
                    if b - a >= 3.0 {
                        said.push(format!("The GPU drew {:.0} W more there: the power the CPU left may have gone to it (Dynamic Boost).", b - a));
                    }
                }
                said.push(format!("A cap of {} for this game would likely keep the frames with less heat. Set it in Game profile if you want it; nothing is changed for you.", cap_text(to.cap)));
            } else {
                // The adaptive engine lowers the cap when the CPU runs hot, so a lower cap's
                // readings can come from the hottest moments.
                said.push(format!(
                    "Its readings at {} were not cooler: the adaptive engine lowers the cap when the CPU runs hot, so they come from hotter moments. More sessions at several caps measure what a cut buys at the same GPU power.",
                    cap_text(to.cap)
                ));
            }
            if !measured {
                said.push(pace_text(levels));
            }
            if !missing.is_empty() {
                said.push(missing.trim_start().to_string());
            }
            let head = if measured { format!("Down to {}, no frames lost", cap_text(to.cap)) } else { format!("Down to {}, the GPU set the pace", cap_text(to.cap)) };
            Card { head, mark: Mark::Good, note: said.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "), ..Default::default() }
        }
        Cost::Costs { from, below } => {
            let lost = match (from.fps(), below.fps()) {
                (Some(a), Some(b)) if a > 0.0 && from.fps_n >= FPS_MIN && below.fps_n >= FPS_MIN => format!("At {} the frames fell {:.0} % ({b:.0} FPS against {a:.0}).", cap_text(below.cap), (1.0 - b / a) * 100.0),
                _ => format!("At {} the GPU set the pace in only {} of readings.", cap_text(below.cap), below.gpu_bound().map(pct).unwrap_or_default()),
            };
            Card { head: format!("Below {}, frames drop", cap_text(from.cap)), note: format!("{lost} In this game the CPU cap costs frames, so {} is its healthy point.{missing}", cap_text(from.cap)), ..Default::default() }
        }
    };
    (card, table)
}

// ------------------------------------------------------------------ the last session

fn last_card(r: &Report, when: &str) -> Card {
    let mut mark = match r.comfort() {
        Some(Comfort::Comfortable) => Mark::Good,
        Some(Comfort::Watch) => Mark::Watch,
        Some(Comfort::Look) => Mark::Look,
        None => Mark::Neutral,
    };
    let comfort = r.comfort().map(|c| format!(" · {}", c.text())).unwrap_or_default();
    let mut rows = Vec::new();
    let w = |x: Option<f64>| x.map(|w| format!(" · {w:.0} W")).unwrap_or_default();
    if let Some(t) = r.cpu {
        rows.push(("CPU".to_string(), format!("{:.0} °C (P95 {:.0}, max {:.0}){}", t.mean, t.p95, t.max, w(r.cpu_watts))));
    }
    if let Some(t) = r.gpu {
        rows.push(("GPU".to_string(), format!("{:.0} °C (P95 {:.0}, max {:.0}){}", t.mean, t.p95, t.max, w(r.gpu_watts))));
    }
    if let Some(h) = r.hotspot {
        rows.push(("GPU hot spot".to_string(), format!("{:.0} °C (P95 {:.0}, max {:.0})", h.mean, h.p95, h.max)));
    }
    let mut notes = Vec::new();
    if let Some(l) = r.gpu_limits {
        let mut v = format!("its power limit {}, heat {}", pct(l.power), pct(l.heat));
        if l.hardware > 0.0 {
            v += &format!(", hardware {}", pct(l.hardware));
        }
        rows.push(("GPU held by".to_string(), v));
        let strain = l.heat + l.hardware;
        if strain >= 0.05 {
            notes.push(format!("The GPU slowed down from heat or a hardware signal in {} of busy readings: its cooling was at its limit.", pct(strain)));
            mark = mark.max(if strain >= 0.2 { Mark::Look } else { Mark::Watch });
        }
    }
    if let Some(v) = r.vram {
        rows.push(("Video memory".to_string(), format!("peak {:.1} of {:.1} GB", v.peak, v.total)));
        if v.total > 0.0 && v.peak >= v.total * 0.95 {
            notes.push("Video memory was nearly full: textures may load late or stutter.".into());
            mark = mark.max(Mark::Watch);
        }
    }
    if let (Some(h), Some(g)) = (r.hotspot, r.gpu) {
        if h.p95 - g.p95 >= 20.0 {
            notes.push(format!("The hot spot ran {:.0} °C above the GPU temperature: a gap that large can mean the thermal paste is drying.", h.p95 - g.p95));
            mark = mark.max(Mark::Watch);
        }
    }
    let mut perf = Vec::new();
    if let Some(f) = r.fps {
        perf.push(format!("{:.0} FPS (lowest {:.0})", f.mean, f.lowest));
    } else if !r.fps_followed.is_empty() {
        perf.push(format!("FPS not measured: HWiNFO followed {}", r.fps_followed));
    }
    if let Some(e) = r.fps_per_watt() {
        perf.push(format!("{e:.2} FPS/W"));
    }
    match r.limit.as_str() {
        "GPU" => perf.push("GPU-bound".into()),
        "Frame cap" => perf.push("frame cap".into()),
        _ => {}
    }
    if !perf.is_empty() {
        rows.push(("Frames".to_string(), perf.join(" · ")));
    }
    // Throttling: from 1 % of readings it is worth watching (from 10 % a look); below, a count.
    let mut minor = Vec::new();
    match r.throttled() {
        0 => {}
        _ if r.throttling >= 0.01 => {
            notes.push(format!("The CPU throttled in {} of readings.", pct(r.throttling)));
            mark = mark.max(if r.throttling >= 0.1 { Mark::Look } else { Mark::Watch });
        }
        k => minor.push(format!("The CPU throttled {} in {} readings: rare, nothing to do.", if k == 1 { "once".to_string() } else { format!("{k} times") }, r.samples)),
    }
    if notes.is_empty() && r.gpu_limits.is_some() {
        notes.push("No sign of strain: no heat slowdown, and the power limit is normal under full load.".into());
    }
    notes.extend(minor);
    Card { head: format!("{when} · {}{comfort}", duration(r.seconds)), mark, rows, note: notes.join(" ") }
}

// ------------------------------------------------------------------ cooling over time

/// Degrees each watt adds above the start temperature, in a session that can be compared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rise {
    pub start: i64,
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
}

/// The CPU and the GPU share the cooling, so each one's degrees above the start are set against
/// the power of both (12.3.0; before, each against its own power, which made the CPU's figure
/// follow the GPU's heat).
pub fn rise(r: &Report) -> Option<Rise> {
    if r.seconds < COMPARABLE_SECONDS {
        return None;
    }
    let s = r.start_temp.filter(|t| *t <= COOL_START)?;
    let w = r.cpu_watts? + r.gpu_watts?;
    if w < RISE_MIN_W {
        return None;
    }
    let per_w = |t: Option<crate::policy::session_report::Temps>| t.filter(|t| t.mean > s).map(|t| (t.mean - s) / w);
    let (cpu, gpu) = (per_w(r.cpu), per_w(r.gpu));
    (cpu.is_some() || gpu.is_some()).then_some(Rise { start: r.start, cpu, gpu })
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// One series' trend: the first sessions, the last ones, and the change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trend {
    pub early: f64,
    pub recent: f64,
    pub change: f64,
}

/// The trend of (time, degrees per watt), oldest first; None until there are enough
/// sessions, far enough apart.
pub fn trend(points: &[(i64, f64)]) -> Option<Trend> {
    if points.len() < 2 * TREND_EACH {
        return None;
    }
    let (first, last) = (&points[..TREND_EACH], &points[points.len() - TREND_EACH..]);
    if last[TREND_EACH - 1].0 - first[0].0 < TREND_DAYS * 86_400 {
        return None;
    }
    let early = median(&first.iter().map(|p| p.1).collect::<Vec<_>>());
    let recent = median(&last.iter().map(|p| p.1).collect::<Vec<_>>());
    (early > 0.0).then(|| Trend { early, recent, change: recent / early - 1.0 })
}

fn change_mark(c: f64) -> Mark {
    if c >= 0.2 {
        Mark::Look
    } else if c >= 0.1 {
        Mark::Watch
    } else {
        Mark::Good
    }
}

fn cooling_card(reports: &[&Report], offset_min: i32) -> (Card, [Vec<f64>; 2]) {
    let mut rises: Vec<Rise> = reports.iter().filter_map(|r| rise(r)).collect();
    rises.sort_by_key(|r| r.start);
    let series = |f: fn(&Rise) -> Option<f64>| rises.iter().filter_map(|r| f(r).map(|v| (r.start, v))).collect::<Vec<_>>();
    let (cpu, gpu) = (series(|r| r.cpu), series(|r| r.gpu));
    let base = |s: &[(i64, f64)]| (!s.is_empty()).then(|| median(&s[..s.len().min(TREND_EACH)].iter().map(|p| p.1).collect::<Vec<_>>()));
    let rel = |s: &[(i64, f64)]| match base(s) {
        Some(b) if b > 0.0 => s.iter().map(|p| (p.1 / b - 1.0).clamp(-0.3, 0.3)).collect(),
        _ => Vec::new(),
    };
    let points = [rel(&cpu), rel(&gpu)];
    let compared = "Degrees above the start for each watt the CPU and GPU draw together (they share the cooling), in sessions of 10 min or more that started at 60 °C or less: the first three against the last three, two weeks or more apart.";
    let n = rises.len();
    if n < 2 * TREND_EACH {
        let mut rows = Vec::new();
        for (name, s) in [("CPU", &cpu), ("GPU", &gpu)] {
            if let Some(b) = base(s) {
                rows.push((name.to_string(), format!("{b:.2} °C per W of both so far")));
            }
        }
        return (
            Card {
                head: format!("Collecting: {n} of {} comparable sessions", 2 * TREND_EACH),
                rows,
                note: format!("{compared} The same game at the same power should not run warmer over the months."),
                ..Default::default()
            },
            points,
        );
    }
    let (tc, tg) = (trend(&cpu), trend(&gpu));
    let since = stamp(rises[0].start, offset_min);
    let since = since.split(' ').next().unwrap_or_default().to_string();
    if tc.is_none() && tg.is_none() {
        return (
            Card {
                head: format!("Too soon to compare: since {since}"),
                note: format!("{compared} A trend needs two weeks between the first sessions and the last."),
                ..Default::default()
            },
            points,
        );
    }
    let mut rows = Vec::new();
    let mut mark = Mark::Good;
    let mut worst: Option<(&str, f64)> = None;
    for (name, t) in [("CPU", tc), ("GPU", tg)] {
        if let Some(t) = t {
            rows.push((name.to_string(), format!("{:.2} → {:.2} °C per W ({:+.0} %)", t.early, t.recent, t.change * 100.0)));
            mark = mark.max(change_mark(t.change));
            if worst.is_none_or(|w| t.change > w.1) {
                worst = Some((name, t.change));
            }
        }
    }
    let (name, c) = worst.unwrap_or(("CPU", 0.0));
    let head = match change_mark(c) {
        Mark::Look => format!("Clearly warmer per watt: {name} {:+.0} %", c * 100.0),
        Mark::Watch => format!("A little warmer per watt: {name} {:+.0} %", c * 100.0),
        _ if c <= -0.1 => format!("Cooler per watt than at first, since {since}"),
        _ => format!("Steady since {since}"),
    };
    let note = match mark {
        Mark::Look | Mark::Watch => format!("{compared} Each watt now warms it more than before: the cooling works harder, as with dust in the fans or drying thermal paste. Cleaning the fans usually brings it back."),
        _ => format!("{compared} The cooling does as well as at first."),
    };
    (Card { head, mark, rows, note }, points)
}

// ------------------------------------------------------------------ the battery

fn battery_card(all: &[Report], offset_min: i32) -> Card {
    let recent: Vec<&Report> = all.iter().rev().filter(|r| r.battery.is_some()).take(BATTERY_SESSIONS).collect();
    if recent.is_empty() {
        return Card {
            head: "No battery readings yet".into(),
            note: "Read while you play, from the next game session: the charge, whether it is plugged in, and the temperature where the battery reports it.".into(),
            ..Default::default()
        };
    }
    let total: usize = recent.iter().filter_map(|r| r.battery.map(|b| b.n)).sum();
    let wavg = |f: fn(&crate::policy::session_report::BatteryUse) -> f64| recent.iter().filter_map(|r| r.battery.map(|b| f(&b) * b.n as f64)).sum::<f64>() / total.max(1) as f64;
    let (mean_pct, full, plugged, charging) = (wavg(|b| b.mean_pct), wavg(|b| b.full), wavg(|b| b.plugged), wavg(|b| b.charging));
    let mut rows = vec![
        ("Charge".to_string(), format!("{mean_pct:.0} % on average, full in {} of readings", pct(full))),
        ("Plugged in".to_string(), format!("{} of readings, charging in {}", pct(plugged), pct(charging))),
    ];
    let temps: Vec<_> = recent.iter().filter_map(|r| r.battery.and_then(|b| b.temp)).collect();
    let warm = temps.iter().map(|t| t.p95).fold(f64::MIN, f64::max);
    rows.push((
        "Temperature".to_string(),
        if temps.is_empty() { "not reported by the battery".into() } else { format!("{:.0} °C on average (P95 up to {warm:.0})", temps.iter().map(|t| t.mean).sum::<f64>() / temps.len() as f64) },
    ));
    // Capacity over every session that read it, oldest against newest.
    let caps: Vec<(i64, f64)> = all.iter().filter_map(|r| r.battery.and_then(|b| b.full_wh).map(|w| (r.start, w))).collect();
    if let (Some(first), Some(last)) = (caps.first(), caps.last()) {
        let day = |t: i64| stamp(t, offset_min).split(' ').next().unwrap_or_default().to_string();
        let v = if caps.len() >= 2 && last.0 > first.0 { format!("{:.1} Wh, {:.1} Wh on {} ({:+.1})", last.1, first.1, day(first.0), last.1 - first.1) } else { format!("{:.1} Wh", last.1) };
        rows.push(("Full charge".to_string(), v));
    }
    let (head, mark) = if plugged >= 0.9 && full >= 0.8 {
        ("Full and plugged in while you play".to_string(), Mark::Watch)
    } else if plugged >= 0.9 && mean_pct <= 85.0 {
        ("Held below full while you play".to_string(), Mark::Good)
    } else if plugged < 0.5 {
        ("Played on battery".to_string(), Mark::Neutral)
    } else {
        ("Plugged in, mostly charged".to_string(), Mark::Neutral)
    };
    let mark = if warm >= 45.0 { mark.max(Mark::Watch) } else { mark };
    Card {
        head,
        mark,
        rows,
        note: format!(
            "{} Heat with a full charge wears a battery fastest. Victus BIOSes may offer Adaptive Battery Optimizer rather than a fixed charge limit. This program only reads.",
            if recent.len() == 1 { "The last session.".to_string() } else { format!("The last {} sessions of every game.", recent.len()) }
        ),
    }
}

// ------------------------------------------------------------------ the page

// ------------------------------------------------------------------ alerts after a session

/// Something worth a look after a session: a stable key ("rdr2.exe|vram") and one line.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub key: String,
    pub text: String,
}

/// What is worth a look after a session of a game: the cooling a tenth warmer per watt than in
/// its first sessions; and in the last session the GPU slowed by heat or a hardware signal in
/// 5 % of busy readings, its video memory nearly full, its hot spot 20 °C above it, or the CPU
/// throttling in 1 % of readings. The same lines as on the Health page.
pub fn alerts(reports: &[Report], game: &str, offset_min: i32) -> Vec<Alert> {
    let of: Vec<&Report> = reports.iter().filter(|r| r.game == game).collect();
    let Some(last) = of.last() else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |what: &str, text: String| out.push(Alert { key: format!("{game}|{what}"), text });
    let cooling = cooling_card(&of, offset_min).0;
    if cooling.mark >= Mark::Watch {
        add("cooling", format!("{}: each watt warms it more than in its first sessions. Cleaning the fans usually brings it back.", cooling.head));
    }
    if let Some(l) = last.gpu_limits {
        let strain = l.heat + l.hardware;
        if strain >= 0.05 {
            add("gpu", format!("The GPU slowed down from heat or a hardware signal in {} of busy readings: its cooling was at its limit.", pct(strain)));
        }
    }
    if let Some(v) = last.vram {
        if v.total > 0.0 && v.peak >= v.total * 0.95 {
            add("vram", format!("Video memory was nearly full ({:.1} of {:.1} GB): textures may load late or stutter.", v.peak, v.total));
        }
    }
    if let (Some(h), Some(g)) = (last.hotspot, last.gpu) {
        if h.p95 - g.p95 >= 20.0 {
            add("hotspot", format!("The GPU hot spot ran {:.0} °C above the GPU temperature: a gap that large can mean the thermal paste is drying.", h.p95 - g.p95));
        }
    }
    if last.throttling >= 0.01 {
        add("throttling", format!("The CPU throttled in {} of readings.", pct(last.throttling)));
    }
    out
}

/// What to tell after a session of `game`, and the keys to keep as told: an alert is told once
/// and again only after it cleared; the game's alerts that are gone are forgotten (returned
/// third, for the log).
pub fn to_tell(current: &[Alert], told: &[String], game: &str) -> (Vec<Alert>, Vec<String>, Vec<String>) {
    let new: Vec<Alert> = current.iter().filter(|a| !told.contains(&a.key)).cloned().collect();
    let prefix = format!("{game}|");
    let cleared: Vec<String> = told.iter().filter(|k| k.starts_with(&prefix) && !current.iter().any(|a| &a.key == *k)).cloned().collect();
    let mut keep: Vec<String> = told.iter().filter(|k| !cleared.contains(k)).cloned().collect();
    keep.extend(current.iter().map(|a| a.key.clone()));
    keep.sort();
    keep.dedup();
    (new, keep, cleared)
}

/// The notification for new alerts: a title and a body Windows can show (it cuts long ones).
pub fn alert_notice(game: &str, new: &[Alert]) -> Option<(String, String)> {
    let first = new.first()?;
    let body = match new.len() {
        1 => first.text.clone(),
        n => format!("{} And {} more on the Health page.", first.text, n - 1),
    };
    Some((format!("After {game}: worth a look"), body))
}

/// The Health page for a game, from every report kept (newest last).
pub fn health(reports: &[Report], game: &str, offset_min: i32) -> Health {
    let of: Vec<&Report> = reports.iter().filter(|r| r.game == game).collect();
    let battery = battery_card(reports, offset_min);
    let Some(last) = of.last() else {
        let head = if game.is_empty() { "No game sessions yet" } else { "No session of this game yet" };
        let none = |what: &str| Card { head: head.into(), note: format!("{what} appears after a game session of a minute or more with Auto on."), ..Default::default() };
        return Health {
            game: game.to_string(),
            scope: if game.is_empty() { "Choose a game".into() } else { "No sessions yet".into() },
            last: none("The last session"),
            cost: none("What each cap buys"),
            cooling: none("Cooling over time"),
            battery,
            ..Default::default()
        };
    };
    let day = stamp(of[0].start, offset_min);
    let scope = format!("{} session{} since {}", of.len(), if of.len() == 1 { "" } else { "s" }, day.split(' ').next().unwrap_or_default());
    let followed = of.iter().rev().find(|r| r.fps.is_some() || !r.fps_followed.is_empty()).map(|r| r.fps_followed.clone()).unwrap_or_default();
    let levels = merged_caps(&of);
    let (cost, cost_table) = cost_card(&levels, little_of(&of).map(|(b, little, _)| (b, little)), &followed);
    let (cooling, cooling_points) = cooling_card(&of, offset_min);
    Health { game: game.to_string(), scope, last: last_card(last, &stamp(last.start, offset_min)), cost, cost_table, cooling, cooling_points, battery }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::session_report::{BatteryUse, GpuLimits, Temps, Vram};

    fn level(cap: u32, n: usize, fps: f64, bound: f64, cpu_w: f64, cpu_t: f64, gpu_w: f64) -> CapStat {
        let k = n as f64;
        CapStat {
            cap,
            n,
            fps_sum: fps * k,
            fps_n: if fps > 0.0 { n } else { 0 },
            bound: (bound * k).round() as usize,
            load_n: n,
            cpu_w_sum: cpu_w * k,
            cpu_w_n: n,
            cpu_t_sum: cpu_t * k,
            cpu_t_n: n,
            gpu_w_sum: gpu_w * k,
            gpu_w_n: n,
            ..Default::default()
        }
    }

    /// The per-cap readings of the 2026-12-08 Red Dead Redemption 2 session on this laptop.
    pub fn rdr2_caps() -> Vec<CapStat> {
        [
            (3500, 169, 3203.44, 12031.0, 10866.54),
            (3400, 72, 1502.52, 5571.0, 6146.70),
            (3300, 186, 3673.41, 14356.0, 16165.51),
            (3200, 155, 2960.85, 11804.0, 12988.99),
            (3100, 174, 3334.34, 13261.0, 14376.70),
            (3000, 162, 3100.49, 12378.0, 13625.31),
            (2900, 195, 3756.12, 14933.0, 16402.05),
            (2800, 256, 4838.15, 19604.0, 22257.30),
        ]
        .iter()
        .map(|&(cap, n, cpu_w, cpu_t, gpu_w)| CapStat { cap, n, cpu_w_sum: cpu_w, cpu_w_n: n, cpu_t_sum: cpu_t, cpu_t_n: n, gpu_w_sum: gpu_w, gpu_w_n: n, ..Default::default() })
        .collect()
    }

    #[test]
    fn alerts_after_a_session() {
        let t = |m: f64, p: f64| Some(Temps { mean: m, p95: p, max: p + 2.0 });
        // The user's last Red Dead Redemption 2 session: nothing worth an alert (video memory at
        // 94 %, one throttled reading, a hot spot 11 °C above the GPU).
        let mut r = session(0, 114, 40.0, 75.9, 19.3, 70.5, 82.4);
        (r.gpu, r.hotspot, r.samples, r.throttling) = (t(70.5, 73.8), t(80.6, 85.25), 1369, 1.0 / 1369.0);
        r.gpu_limits = Some(GpuLimits { n: 209, power: 0.9, heat: 0.0, hardware: 0.0 });
        r.vram = Some(Vram { peak: 7.52, mean: 6.59, total: 8.0 });
        assert!(alerts(std::slice::from_ref(&r), "rdr2.exe", 0).is_empty());
        // Each condition, with a stable key.
        let mut bad = r.clone();
        bad.gpu_limits = Some(GpuLimits { n: 209, power: 0.5, heat: 0.04, hardware: 0.02 });
        bad.vram = Some(Vram { peak: 7.7, mean: 7.0, total: 8.0 });
        bad.hotspot = t(96.0, 95.0);
        bad.throttling = 0.03;
        let a = alerts(&[bad.clone()], "rdr2.exe", 0);
        assert_eq!(a.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["rdr2.exe|gpu", "rdr2.exe|vram", "rdr2.exe|hotspot", "rdr2.exe|throttling"]);
        assert_eq!(a[1].text, "Video memory was nearly full (7.7 of 8.0 GB): textures may load late or stutter.");
        // Told once; again only after it cleared. Other games' keys stay.
        let told = vec!["re8.exe|vram".to_string()];
        let (new, keep, cleared) = to_tell(&a[..2], &told, "rdr2.exe");
        assert!(new.len() == 2 && keep == ["rdr2.exe|gpu", "rdr2.exe|vram", "re8.exe|vram"] && cleared.is_empty(), "{keep:?}");
        let (new, keep, _) = to_tell(&a[..2], &keep, "rdr2.exe");
        assert!(new.is_empty() && keep.len() == 3);
        let (new, keep, cleared) = to_tell(&a[1..2], &keep, "rdr2.exe");
        assert!(new.is_empty() && keep == ["rdr2.exe|vram", "re8.exe|vram"] && cleared == ["rdr2.exe|gpu"]);
        let (new, _, _) = to_tell(&a[..2], &keep, "rdr2.exe");
        assert_eq!(new.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["rdr2.exe|gpu"]);
        // The notification: the first line, and how many more.
        let (title, body) = alert_notice("rdr2.exe", &a).unwrap();
        assert_eq!(title, "After rdr2.exe: worth a look");
        assert!(body.starts_with("The GPU slowed down") && body.ends_with("And 3 more on the Health page."), "{body}");
        assert_eq!(alert_notice("rdr2.exe", &[]), None);
        // Cooling clearly warmer per watt over two months: told too.
        const DAY: i64 = 86_400;
        let mut all: Vec<Report> = (0..3).map(|d| session(d * DAY, 30, 45.0, 78.0, 44.0, 70.0, 100.0)).collect();
        all.extend((60..63).map(|d| session(d * DAY, 30, 45.0, 86.0, 44.0, 70.0, 100.0)));
        let a = alerts(&all, "rdr2.exe", 0);
        assert!(a.len() == 1 && a[0].key == "rdr2.exe|cooling" && a[0].text.starts_with("Clearly warmer per watt: CPU +24 %:"), "{a:?}");
    }

    /// The first Red Dead Redemption 2 session with 12.4.0 (2026-12-09), each cap's sums.
    pub fn rdr2_caps_1240() -> Vec<CapStat> {
        [
            (3500, 613, 11176.65, 41463.0, 32704.82),
            (3400, 63, 1292.91, 4930.0, 5426.11),
            (3300, 58, 1165.25, 4444.0, 5076.22),
            (3200, 61, 1266.82, 4694.0, 5153.20),
            (3100, 22, 414.05, 1653.0, 1620.26),
            (3000, 11, 201.77, 843.0, 830.70),
        ]
        .iter()
        .map(|&(cap, n, cpu_w, cpu_t, gpu_w)| CapStat { cap, n, cpu_w_sum: cpu_w, cpu_w_n: n, cpu_t_sum: cpu_t, cpu_t_n: n, gpu_w_sum: gpu_w, gpu_w_n: n, ..Default::default() })
        .collect()
    }

    /// Once cuts were measured to buy little, a noisier session does not undo it; the estimate
    /// itself reaching a quarter of a degree does (12.5.0).
    #[test]
    fn cuts_buy_little_sticks() {
        let report = |by_cap: Vec<CapStat>| Report { game: "rdr2.exe".into(), by_cap, ..Default::default() };
        let (dec8, dec9) = (report(rdr2_caps()), report(rdr2_caps_1240()));
        let (b, little, kept) = little_of(&[&dec8]).unwrap();
        assert!(little && !kept && b.little(), "{b:?}");
        // Both sessions: the estimate barely moves, its uncertainty grows past "surely".
        let (b, little, kept) = little_of(&[&dec8, &dec9]).unwrap();
        assert!(!b.little() && little && kept && (b.degrees - 0.10).abs() < 0.02 && b.degrees + 2.0 * b.se > BUY_LITTLE, "{b:?}");
        assert_eq!(game_cuts_little(&[dec8.clone(), dec9.clone()], "rdr2.exe").map(|x| (x.1, x.2)), Some((true, true)));
        // The newest session alone never said so: nothing to keep.
        assert!(little_of(&[&dec9]).is_none_or(|(_, little, _)| !little));
        // Where a later session shows cuts cooling a degree, it is undone.
        let strong: Vec<CapStat> = rdr2_caps().iter().map(|c| CapStat { cpu_t_sum: c.cpu_t_sum + (c.cap as f64 - 2800.0) / 100.0 * c.n as f64 * 3.0, ..*c }).collect();
        let (b, little, _) = little_of(&[&dec8, &report(strong.clone()), &report(strong)]).unwrap();
        assert!(!little && b.degrees >= BUY_LITTLE, "{b:?}");
    }

    #[test]
    fn what_a_cut_buys() {
        // Red Dead Redemption 2: at the same GPU power, each 100 MHz bought 0.09 °C and 0.19 W,
        // and the GPU made 81 % of the heat.
        let b = cuts_buy(&rdr2_caps()).unwrap();
        assert!((b.degrees - 0.09).abs() < 0.01 && (b.se - 0.06).abs() < 0.01 && (b.watts - 0.19).abs() < 0.01, "{b:?}");
        assert!((b.gpu_share - 0.81).abs() < 0.01 && b.n == 1369 && b.caps == 8 && b.span == 700 && b.little(), "{b:?}");
        // Where each 100 MHz cools a degree (and the GPU's heat is accounted for), not little.
        let strong: Vec<CapStat> = (0..6)
            .map(|i| {
                let (cap, g) = (3500 - 100 * i, 80.0 + [0.0, 3.0, -2.0, 4.0, 1.0, -1.0][i as usize]);
                let t = 50.0 + 0.3 * g + (cap as f64 - 2800.0) / 100.0 + [0.2, -0.3, 0.1, -0.2, 0.3, -0.1][i as usize];
                CapStat { cap, n: 100, cpu_t_sum: 100.0 * t, cpu_t_n: 100, gpu_w_sum: 100.0 * g, gpu_w_n: 100, cpu_w_sum: 2500.0, cpu_w_n: 100, ..Default::default() }
            })
            .collect();
        let b = cuts_buy(&strong).unwrap();
        assert!((b.degrees - 1.0).abs() < 0.1 && !b.little(), "{b:?}");
        // The GPU at one power at every cap: the cap alone explains the rest.
        let flat: Vec<CapStat> = strong.iter().map(|c| CapStat { gpu_w_sum: 8000.0, ..*c }).collect();
        assert!(cuts_buy(&flat).is_some_and(|b| b.degrees > 0.5));
        // Too few caps, readings or MHz: no measure.
        assert_eq!(cuts_buy(&strong[..3]), None);
        let few: Vec<CapStat> = strong.iter().map(|c| CapStat { n: 50, cpu_t_n: 50, gpu_w_n: 50, cpu_w_n: 50, ..*c }).collect();
        assert_eq!(cuts_buy(&few[..5]), None);
        // The CPU making half of the heat: not the GPU's game.
        let cpu: Vec<CapStat> = rdr2_caps().iter().map(|c| CapStat { cpu_w_sum: c.gpu_w_sum, ..*c }).collect();
        assert!(!cuts_buy(&cpu).unwrap().little());
    }

    #[test]
    fn what_comfort_costs() {
        // Two sessions of the same game add up per cap.
        let a = Report { game: "rdr2.exe".into(), by_cap: vec![level(3400, 30, 92.0, 0.96, 44.0, 78.0, 104.0), level(3200, 20, 92.0, 0.95, 39.0, 75.0, 106.0)], ..Default::default() };
        let b = Report { game: "rdr2.exe".into(), by_cap: vec![level(3100, 24, 91.0, 0.94, 36.0, 73.0, 108.0), level(3400, 10, 92.0, 0.96, 44.0, 78.0, 104.0)], ..Default::default() };
        let m = merged_caps(&[&a, &b]);
        assert_eq!(m.iter().map(|c| (c.cap, c.n)).collect::<Vec<_>>(), vec![(3400, 40), (3200, 20), (3100, 24)]);
        // Down to 3.1 GHz the frames held (91 >= 92 * 0.97).
        let Cost::Free { from, to } = cost(&m) else { panic!("{:?}", cost(&m)) };
        assert_eq!((from.cap, to.cap), (3400, 3100));
        let card_of = |m: &[CapStat]| cost_card(m, cuts_buy(m).map(|b| (b, b.little())), "");
        let (card, table) = card_of(&m);
        assert_eq!(card.head, "Down to 3.1 GHz, no frames lost");
        assert!(card.note.starts_with("Down to 3.1 GHz the frames held (91 FPS against 92 at 3.4 GHz). At 3.1 GHz it was 8 W less CPU power, 5 °C cooler. The GPU drew 4 W more there"), "{}", card.note);
        assert_eq!(table[0], ["3.4 GHz", "92", "44 W", "78 °C", "98 %"].map(String::from));
        // The first step down that loses frames stops the search, even if a lower cap held.
        let m = vec![level(3400, 40, 92.0, 0.5, 44.0, 78.0, 90.0), level(3300, 30, 85.0, 0.3, 40.0, 76.0, 90.0), level(3000, 30, 91.0, 0.9, 30.0, 70.0, 90.0)];
        assert!(matches!(cost(&m), Cost::Costs { from, below } if from.cap == 3400 && below.cap == 3300));
        assert!(card_of(&m).0.note.starts_with("At 3.3 GHz the frames fell 8 % (85 FPS against 92). In this game the CPU cap costs frames, so 3.4 GHz is its healthy point."));
        // Without FPS, whether the GPU set the pace decides, and no frames are claimed.
        let m = vec![level(3400, 40, 0.0, 0.95, 44.0, 78.0, 90.0), level(3200, 30, 0.0, 0.85, 40.0, 76.0, 90.0)];
        assert!(matches!(cost(&m), Cost::Free { to, .. } if to.cap == 3200));
        let (card, _) = cost_card(&m, None, "dwm.exe");
        assert_eq!(card.head, "Down to 3.2 GHz, the GPU set the pace");
        assert!(card.note.ends_with("The GPU was at full load in 91 % of readings: the CPU's speed hardly held the frames back. FPS not measured (HWiNFO followed dwm.exe)."), "{}", card.note);
        // One cap: the GPU's share says whether a step down is worth a try; too few readings: not yet.
        assert_eq!(card_of(&[level(3400, 40, 92.0, 0.96, 44.0, 78.0, 90.0)]).0.head, "The GPU set the pace at 3.4 GHz");
        assert_eq!(card_of(&[level(3400, 40, 92.0, 0.2, 44.0, 78.0, 90.0)]).0.head, "The CPU set the pace at 3.4 GHz");
        assert_eq!(cost(&[level(3400, 11, 92.0, 0.96, 44.0, 78.0, 90.0)]), Cost::NotYet);
        // Frames held, but the lower cap's readings were warmer (the engine went there because
        // the CPU ran hot): no saving is claimed.
        let biased = vec![level(2900, 15, 90.0, 1.0, 36.0, 73.5, 100.0), level(2800, 56, 90.0, 1.0, 43.1, 82.2, 100.0)];
        let note = card_of(&biased).0.note;
        assert!(note.starts_with("Down to 2.8 GHz the frames held (90 FPS against 90 at 2.9 GHz). Its readings at 2.8 GHz were not cooler") && !note.contains("less heat"), "{note}");
        // The table keeps the highest cap and the one named, with at most four rows.
        let many: Vec<CapStat> = (0..7).map(|k| level(3400 - 100 * k, 20 + k as usize, 92.0, 0.95, 44.0 - k as f64, 78.0, 90.0)).collect();
        let (card, table) = card_of(&many);
        assert_eq!(card.head, "Down to 2.8 GHz, no frames lost");
        assert_eq!(table.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), ["3.4 GHz", "3.0 GHz", "2.9 GHz", "2.8 GHz"]);
        // No cap counts as the highest.
        let m = merged_caps(&[&Report { by_cap: vec![level(3400, 20, 92.0, 0.9, 40.0, 75.0, 90.0), level(0, 20, 93.0, 0.9, 50.0, 82.0, 90.0)], ..Default::default() }]);
        assert_eq!(m[0].cap, 0);
        assert_eq!(card_of(&m).0.head, "Down to 3.4 GHz, no frames lost");
        // Red Dead Redemption 2 on this laptop: measured at the same GPU power, cuts buy little.
        let (card, table) = cost_card(&rdr2_caps(), cuts_buy(&rdr2_caps()).map(|b| (b, b.little())), "dwm.exe");
        assert_eq!((card.head.as_str(), card.mark), ("Cuts buy little here", Mark::Good));
        assert!(card.note.starts_with("At the same GPU power, 100 MHz less bought 0.1 °C and 0.2 W here (1369 readings, 8 caps). The GPU drew 81 % of the power"), "{}", card.note);
        assert!(card.note.ends_with("It still cuts 5 °C above the target or with throttling, and holds 100 MHz lower after a short burst. FPS not measured (HWiNFO followed dwm.exe)."), "{}", card.note);
        assert!(card.note.len() < 380, "{}", card.note.len());
        assert_eq!(table.len(), TABLE_ROWS);
    }

    fn session(start: i64, minutes: i64, start_temp: f64, cpu: f64, cpu_w: f64, gpu: f64, gpu_w: f64) -> Report {
        let t = |m: f64| Some(Temps { mean: m, p95: m + 3.0, max: m + 5.0 });
        Report { game: "rdr2.exe".into(), start, seconds: minutes * 60, cpu: t(cpu), gpu: t(gpu), cpu_watts: Some(cpu_w), gpu_watts: Some(gpu_w), start_temp: Some(start_temp), ..Default::default() }
    }

    #[test]
    fn cooling_over_months() {
        const DAY: i64 = 86_400;
        // CPU: (78 - 45) / (44 + 100) = 0.23 C per W of both at first; GPU (70 - 45) / 144.
        let early: Vec<Report> = (0..3).map(|d| session(d * DAY, 30, 45.0, 78.0, 44.0, 70.0, 100.0)).collect();
        let r = rise(&early[0]).unwrap();
        assert!((r.cpu.unwrap() - 33.0 / 144.0).abs() < 1e-9 && (r.gpu.unwrap() - 25.0 / 144.0).abs() < 1e-9);
        // Without the GPU's power, or under 40 W: not comparable.
        assert!(rise(&Report { gpu_watts: None, ..early[0].clone() }).is_none());
        assert!(rise(&session(0, 30, 45.0, 60.0, 10.0, 50.0, 25.0)).is_none());
        // Not comparable: too short, or started warm.
        assert!(rise(&session(0, 5, 45.0, 78.0, 44.0, 70.0, 100.0)).is_none());
        assert!(rise(&session(0, 30, 65.0, 78.0, 44.0, 70.0, 100.0)).is_none());
        let refs: Vec<&Report> = early.iter().collect();
        assert_eq!(cooling_card(&refs, 0).0.head, "Collecting: 3 of 6 comparable sessions");
        // Two months later at the same power the CPU runs 6 C warmer: +18 %, worth watching.
        let mut all = early.clone();
        all.extend((60..63).map(|d| session(d * DAY, 30, 45.0, 84.0, 44.0, 70.0, 100.0)));
        let refs: Vec<&Report> = all.iter().collect();
        let (card, points) = cooling_card(&refs, 0);
        assert_eq!(card.head, "A little warmer per watt: CPU +18 %");
        assert_eq!(card.mark, Mark::Watch);
        assert_eq!(card.rows[0], ("CPU".to_string(), "0.23 → 0.27 °C per W (+18 %)".to_string()));
        assert_eq!(card.rows[1].1, "0.17 → 0.17 °C per W (+0 %)");
        assert_eq!(points[0].len(), 6);
        assert!((points[0][5] - 0.18).abs() < 0.01 && points[1][5] == 0.0);
        // The same, within a week: too soon to say.
        let mut soon = early.clone();
        soon.extend((3..6).map(|d| session(d * DAY, 30, 45.0, 84.0, 44.0, 70.0, 100.0)));
        let refs: Vec<&Report> = soon.iter().collect();
        assert_eq!(cooling_card(&refs, 0).0.head, "Too soon to compare: since 01/01");
        // Steady.
        let mut steady = early.clone();
        steady.extend((60..63).map(|d| session(d * DAY, 30, 46.0, 79.0, 44.0, 71.0, 100.0)));
        let refs: Vec<&Report> = steady.iter().collect();
        assert_eq!(cooling_card(&refs, 0).0.head, "Steady since 01/01");
    }

    #[test]
    fn the_last_session_and_the_battery() {
        let t = |m: f64, p: f64| Some(Temps { mean: m, p95: p, max: p + 2.0 });
        let mut r = session(0, 72, 46.0, 72.0, 41.0, 66.0, 108.0);
        r.cpu = t(72.0, 76.0);
        r.gpu = t(66.0, 69.0);
        r.hotspot = t(78.0, 82.0);
        r.gpu_limits = Some(GpuLimits { n: 800, power: 0.62, heat: 0.0, hardware: 0.0 });
        r.vram = Some(Vram { peak: 6.9, mean: 6.1, total: 8.0 });
        let c = last_card(&r, "08/12 21:40");
        assert_eq!(c.head, "08/12 21:40 · 1 h 12 min · comfortable");
        assert_eq!(c.mark, Mark::Good);
        assert_eq!(c.rows[0], ("CPU".to_string(), "72 °C (P95 76, max 78) · 41 W".to_string()));
        assert_eq!(c.rows[3], ("GPU held by".to_string(), "its power limit 62 %, heat 0 %".to_string()));
        assert_eq!(c.rows[4].1, "peak 6.9 of 8.0 GB");
        assert!(c.note.starts_with("No sign of strain"));
        // One throttled reading in 864 is said as a count, and does not change the mark.
        let mut once = r.clone();
        (once.samples, once.throttling, once.fps_followed) = (864, 1.0 / 864.0, "dwm.exe".into());
        let c = last_card(&once, "x");
        assert_eq!(c.mark, Mark::Good);
        assert!(c.note.ends_with("No sign of strain: no heat slowdown, and the power limit is normal under full load. The CPU throttled once in 864 readings: rare, nothing to do."), "{}", c.note);
        assert!(c.rows.iter().any(|(k, v)| k == "Frames" && v == "FPS not measured: HWiNFO followed dwm.exe"), "{:?}", c.rows);
        once.throttling = 0.03;
        assert!(last_card(&once, "x").mark == Mark::Watch && last_card(&once, "x").note.contains("The CPU throttled in 3 % of readings."));
        // Heat slowdown, full video memory and a wide hot-spot gap are each said.
        r.gpu_limits = Some(GpuLimits { n: 800, power: 0.5, heat: 0.12, hardware: 0.0 });
        r.vram = Some(Vram { peak: 7.8, mean: 7.0, total: 8.0 });
        r.hotspot = t(88.0, 92.0);
        let c = last_card(&r, "x");
        assert_eq!(c.mark, Mark::Watch);
        assert!(c.note.contains("in 12 % of busy readings") && c.note.contains("nearly full") && c.note.contains("23 °C above"), "{}", c.note);
        // The battery, over the last sessions of every game.
        let b = |full: f64, wh: f64| Some(BatteryUse { n: 100, mean_pct: 99.5, full, plugged: 1.0, charging: 0.05, temp: t(41.0, 44.0), full_wh: Some(wh) });
        let mut a = session(0, 60, 45.0, 70.0, 40.0, 65.0, 100.0);
        a.battery = b(0.9, 75.0);
        let mut z = session(90 * 86_400, 60, 45.0, 70.0, 40.0, 65.0, 100.0);
        z.battery = b(1.0, 74.4);
        let card = battery_card(&[a, z], 0);
        assert_eq!(card.head, "Full and plugged in while you play");
        assert_eq!(card.rows[0].1, "100 % on average, full in 95 % of readings");
        assert_eq!(card.rows[2].1, "41 °C on average (P95 up to 44)");
        assert_eq!(card.rows[3].1, "74.4 Wh, 75.0 Wh on 01/01 (-0.6)");
        assert_eq!(battery_card(&[], 0).head, "No battery readings yet");
        // The page for a game without sessions still shows the battery.
        let h = health(&[], "re8.exe", 0);
        assert_eq!((h.scope.as_str(), h.last.head.as_str(), h.battery.head.as_str()), ("No sessions yet", "No session of this game yet", "No battery readings yet"));
        assert_eq!(health(&[], "", 0).last.head, "No game sessions yet");
        let h = health(&[r.clone(), r], "rdr2.exe", 0);
        assert_eq!(h.scope, "2 sessions since 01/01");
    }
}

