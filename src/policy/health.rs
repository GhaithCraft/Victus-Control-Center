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

use crate::policy::adaptive::CTL_BURST_SPAN;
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
    /// Sessions compared within themselves (12.6.0).
    pub sessions: usize,
}

impl CutsBuy {
    /// Each 100 MHz bought little, surely, and the GPU made most of the heat.
    pub fn little(&self) -> bool {
        self.degrees + 2.0 * self.se < BUY_LITTLE && self.gpu_share >= BUY_GPU_SHARE
    }
}

/// A session's readings at each cap while the game played (12.7.0): an hour in a menu or a
/// paused game is no evidence about a cap. Reports before 12.7.0 kept no such split; there a
/// cap counts where the GPU was at full load in at least half of its readings, or its load is
/// unknown.
pub fn play_caps(r: &Report) -> Vec<CapStat> {
    match &r.by_cap_play {
        Some(v) => v.clone(),
        None => r.by_cap.iter().filter(|c| c.load_n == 0 || c.bound * 2 >= c.load_n).copied().collect(),
    }
}

/// What a cut bought over a game's sessions, each compared within itself, while it played.
fn play_buy(of: &[&Report]) -> Option<CutsBuy> {
    let caps: Vec<Vec<CapStat>> = of.iter().map(|r| play_caps(r)).collect();
    cuts_buy(&caps.iter().map(|v| v.as_slice()).collect::<Vec<_>>())
}

/// What a cut bought in a game, over all its sessions.
pub fn game_cuts_buy(reports: &[Report], game: &str) -> Option<CutsBuy> {
    play_buy(&reports.iter().filter(|r| r.game == game).collect::<Vec<_>>())
}

/// Whether cuts buy little, given what they bought over a game's sessions (oldest first): the
/// measure, whether cuts buy little, and whether that was kept from an earlier measure (12.5.0).
/// Once an earlier measure said so, it takes the estimate itself reaching a quarter of a degree
/// to undo it: a session run by the engine puts its lower caps in hotter moments, which widens
/// the uncertainty more than it moves the estimate. After the first Red Dead Redemption 2
/// session with 12.4.0 the measure went from 0.10 °C within 0.14 to 0.10 within 0.17, no longer
/// "surely" under a quarter of a degree, and the next session would have cut as usual again.
pub fn little_of(of: &[&Report]) -> Option<(CutsBuy, bool, bool)> {
    let now = play_buy(of)?;
    if now.little() {
        return Some((now, true, false));
    }
    let before = (1..of.len()).any(|k| play_buy(&of[..k]).is_some_and(|b| b.little()));
    let kept = before && now.degrees < BUY_LITTLE && now.gpu_share >= BUY_GPU_SHARE;
    Some((now, kept, kept))
}

/// `little_of` for one game.
pub fn game_cuts_little(reports: &[Report], game: &str) -> Option<(CutsBuy, bool, bool)> {
    little_of(&reports.iter().filter(|r| r.game == game).collect::<Vec<_>>())
}

/// Weighted least squares over the caps a game ran at, each session compared within itself
/// (12.6.0): the CPU's temperature (and power) as so much per W of GPU power plus so much per
/// 100 MHz of cap, once each session's own mean is taken away. The engine cuts when it is hot,
/// so heavier scenes sit at lower caps; the GPU's power stands for the scenes, and what is left
/// is what the cap bought. Before 12.6.0 the sessions were pooled, and a warmer evening, which
/// moves a whole session, read as the doing of the caps it happened to run at: with the fifth
/// Red Dead Redemption 2 session that measure went from 0.24 to 0.29 °C per 100 MHz, while
/// within the sessions it stayed near 0.08. For one session the two are the same. In closed-loop
/// simulations of this laptop the measure came out 0.2 to 0.4 °C under the truth, both where
/// cuts cool a degree or more per 100 MHz and where they cool a tenth of that, so a quarter of a
/// degree keeps them apart.
pub fn cuts_buy(sessions: &[&[CapStat]]) -> Option<CutsBuy> {
    // Each cap's readings, the CPU's temperature, the GPU's power, the cap in 100 MHz and the
    // CPU's power; a session with one cap has nothing to compare within.
    let mut rows: Vec<[f64; 5]> = Vec::new();
    let mut raw: Vec<[f64; 5]> = Vec::new();
    let mut caps: Vec<u32> = Vec::new();
    let mut groups = 0;
    for levels in sessions {
        let cells: Vec<(u32, [f64; 5])> = levels
            .iter()
            .filter(|c| c.cap > 0 && c.cpu_t_n.min(c.gpu_w_n).min(c.cpu_w_n) >= BUY_LEVEL_MIN)
            .filter_map(|c| Some((c.cap, [c.cpu_t_n.min(c.gpu_w_n) as f64, c.cpu_t()?, c.gpu_w()?, c.cap as f64 / 100.0, c.cpu_w()?])))
            .collect();
        if cells.len() < 2 {
            continue;
        }
        groups += 1;
        let w = cells.iter().map(|(_, r)| r[0]).sum::<f64>();
        let mean = |k: usize| cells.iter().map(|(_, r)| r[0] * r[k]).sum::<f64>() / w;
        let m = [0.0, mean(1), mean(2), mean(3), mean(4)];
        for (cap, r) in &cells {
            rows.push([r[0], r[1] - m[1], r[2] - m[2], r[3] - m[3], r[4] - m[4]]);
            raw.push(*r);
            caps.push(*cap);
        }
    }
    caps.sort_unstable();
    caps.dedup();
    let n = rows.iter().map(|r| r[0]).sum::<f64>();
    let span = caps.last()? - caps.first()?;
    if caps.len() < BUY_CAPS || (n as usize) < BUY_MIN || span < BUY_SPAN {
        return None;
    }
    // The GPU's power only where it moved within the sessions; otherwise the cap alone.
    let gpu_var = rows.iter().map(|r| r[0] * r[2] * r[2]).sum::<f64>() / n;
    let cols: Vec<usize> = if gpu_var >= 1.0 { vec![2, 3] } else { vec![3] };
    let (t, t_se) = wls(&rows, &cols, 1, groups)?;
    let (w, _) = wls(&rows, &cols, 4, groups)?;
    let k = cols.len() - 1; // the cap is the last column
    let mean = |k: usize| raw.iter().map(|r| r[0] * r[k]).sum::<f64>() / n;
    let (cpu, gpu) = (mean(4), mean(2));
    Some(CutsBuy {
        degrees: t[k],
        se: t_se,
        watts: w[k],
        gpu_share: gpu / (cpu + gpu),
        n: n as usize,
        caps: caps.len(),
        span,
        sessions: groups,
    })
}

/// Fits rows[y] = Σ b_i × rows[cols_i], weighted by rows[0], on rows that `groups` session
/// means were taken from; returns the coefficients and the last one's standard error (from the
/// weighted residuals, each mean one degree of freedom).
fn wls(rows: &[[f64; 5]], cols: &[usize], y: usize, groups: usize) -> Option<(Vec<f64>, f64)> {
    let k = cols.len();
    let mut a = vec![vec![0.0; k]; k];
    let mut b = vec![0.0; k];
    for r in rows {
        for (i, &ci) in cols.iter().enumerate() {
            for (j, &cj) in cols.iter().enumerate() {
                a[i][j] += r[0] * r[ci] * r[cj];
            }
            b[i] += r[0] * r[ci] * r[y];
        }
    }
    let inv = invert(a)?;
    let coef: Vec<f64> = (0..k).map(|i| (0..k).map(|j| inv[i][j] * b[j]).sum()).collect();
    let dof = rows.len().checked_sub(k + groups).filter(|d| *d > 0)? as f64;
    // Weighted by reading counts, the residuals give the variance of one reading.
    let rss = rows
        .iter()
        .map(|r| r[0] * (r[y] - cols.iter().zip(&coef).map(|(&c, b)| b * r[c]).sum::<f64>()).powi(2))
        .sum::<f64>();
    Some((coef, (rss / dof * inv[k - 1][k - 1]).sqrt()))
}

// ------------------------------------------------------------------ the safe cap (12.6.0)

/// A cap "throttled" where more than 1 in 500 of its readings did. The cap a session starts at
/// needs ten minutes of readings (120 at one every 5 s), and its fewer throttled readings must be
/// unlikely to be chance: 1 % or less.
pub const SAFE_THR: f64 = 1.0 / 500.0;
pub const SAFE_MIN: usize = 120;
pub const SAFE_CHANCE: f64 = 0.01;

/// The highest cap that clearly throttled less than the caps above it, in a game's sessions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafeCap {
    /// MHz, and the readings and throttled readings there and below (12.7.0; before, there).
    pub cap: u32,
    pub n: usize,
    pub thr: usize,
    /// The next cap above it with readings, and the readings and throttled readings there and
    /// above.
    pub hot: u32,
    pub hot_n: usize,
    pub hot_thr: usize,
    /// The chance of so few throttled readings at the cap and below if they throttled as often
    /// as those above, and the sessions with throttling counted per cap.
    pub chance: f64,
    pub sessions: usize,
}

impl SafeCap {
    /// Where a session under a profile starts: never more than 500 MHz below the profile's cap
    /// (300 before 12.7.0), as with a burst, nor under its floor; none where that is the
    /// profile's cap itself.
    pub fn start(&self, upper: u32, floor: u32) -> Option<u32> {
        let cap = self.cap.max(upper.saturating_sub(CTL_BURST_SPAN)).max(floor);
        (cap < upper).then_some(cap)
    }
}

/// A session's readings and throttled readings at each cap while the game played. Before
/// 12.7.0 the readings with the GPU at full load stand for them (all, where its load is
/// unknown), with every throttled reading, where throttling was counted per cap (12.5.0 and
/// later; reports before it read 0).
fn play_throttling(r: &Report) -> Vec<(u32, usize, usize)> {
    match &r.by_cap_play {
        Some(v) => v.iter().filter(|c| c.cap > 0).map(|c| (c.cap, c.n, c.thr)).collect(),
        None => r
            .by_cap
            .iter()
            .filter(|c| c.cap > 0 && c.cpu_t_max > 0.0)
            .map(|c| (c.cap, if c.load_n == 0 { c.n } else { c.bound.max(c.thr) }, c.thr))
            .collect(),
    }
}

/// Short bursts of CPU work peak higher at a higher cap (adaptive.rs, 12.5.0). So the safe cap
/// is the highest one with ten minutes of readings of play where no more than 1 in 500
/// throttle, the caps above throttling more, and the caps there and below throttling less than
/// those above by more than chance (Fisher's exact test).
///
/// Since 12.7.0 only play counts, and the rate is monotone. A higher cap that throttled less
/// than a lower one is pooled with it (isotonic regression), since bursts never peak lower at a
/// higher cap.
///
/// In the Red Dead Redemption 2 sessions up to 2026-12-10, 3.2 GHz had none of its readings
/// throttled and 9 of 577 at 3.3 GHz and above did. The next morning a probe at 3.3 GHz ran
/// through half an hour of a paused game. Its 307 readings, none throttled, would have made
/// 3.3 GHz the safe cap. Counting play only:
/// - 3.2 and 3.3 GHz throttled alike, 4 of 924 readings;
/// - 3.1 GHz and below never did, in 781;
///
/// so the safe cap is 3.1 GHz (0.15 % likely by chance). After the first of those sessions
/// alone, with one throttled reading above, there was none: one is no evidence. Readings just
/// after a cut count at the lower cap, so a burst that goes on weighs against that cap: it errs
/// low. In simulations where throttling does not depend on the cap, a clean cap with too few
/// readings would otherwise have cost 240 MHz for nothing.
pub fn safe_cap(of: &[&Report]) -> Option<SafeCap> {
    let mut levels: Vec<(u32, usize, usize)> = Vec::new();
    let mut sessions = 0;
    for r in of {
        let cells = play_throttling(r);
        sessions += !cells.is_empty() as usize;
        for (cap, n, thr) in cells {
            match levels.iter_mut().find(|l| l.0 == cap) {
                Some(l) => (l.1, l.2) = (l.1 + n, l.2 + thr),
                None => levels.push((cap, n, thr)),
            }
        }
    }
    levels.retain(|l| l.1 > 0);
    levels.sort_unstable();
    let rate = monotone_rates(&levels);
    let rare = |n: usize, thr: usize| thr as f64 <= SAFE_THR * n as f64;
    let sum = |l: &[(u32, usize, usize)]| l.iter().fold((0, 0), |(n, t), l| (n + l.1, t + l.2));
    for i in (0..levels.len().saturating_sub(1)).rev() {
        let ((n, thr), (hot_n, hot_thr)) = (sum(&levels[..=i]), sum(&levels[i + 1..]));
        if levels[i].1 < SAFE_MIN || rate[i] > SAFE_THR || rare(hot_n, hot_thr) {
            continue;
        }
        let chance = fewer_by_chance(n, thr, hot_n, hot_thr);
        if chance <= SAFE_CHANCE {
            return Some(SafeCap {
                cap: levels[i].0,
                n,
                thr,
                hot: levels[i + 1].0,
                hot_n,
                hot_thr,
                chance,
                sessions,
            });
        }
    }
    None
}

/// Each cap's throttled share, made non-decreasing with the cap by pooling neighbours that
/// break it (pool adjacent violators, weighted by readings). Caps in ascending order.
fn monotone_rates(levels: &[(u32, usize, usize)]) -> Vec<f64> {
    // Blocks of (readings, throttled, caps in the block).
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    for &(_, n, thr) in levels {
        blocks.push((n, thr, 1));
        while blocks.len() >= 2 {
            let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
            if (a.1 as f64) * (b.0 as f64) <= (b.1 as f64) * (a.0 as f64) {
                break;
            }
            blocks.pop();
            *blocks.last_mut().unwrap() = (a.0 + b.0, a.1 + b.1, a.2 + b.2);
        }
    }
    blocks.iter().flat_map(|&(n, thr, k)| std::iter::repeat_n(thr as f64 / n as f64, k)).collect()
}

/// The chance that `n` readings hold `thr` throttled ones or fewer if they throttled as often as
/// the `hot_n` readings they are compared with (`hot_thr` throttled): one-sided Fisher's exact
/// test, the hypergeometric tail.
fn fewer_by_chance(n: usize, thr: usize, hot_n: usize, hot_thr: usize) -> f64 {
    let (all, k, n) = ((n + hot_n) as f64, (thr + hot_thr) as f64, n as f64);
    // None throttled among the n: every throttled reading among the others.
    let mut p = (0..thr + hot_thr).map(|i| (all - n - i as f64) / (all - i as f64)).product::<f64>();
    let mut sum = p;
    for x in 0..thr {
        let x = x as f64;
        p *= (k - x) * (n - x) / ((x + 1.0) * (all - k - n + x + 1.0));
        sum += p;
    }
    sum.min(1.0)
}

/// `safe_cap` for one game.
pub fn game_safe_cap(reports: &[Report], game: &str) -> Option<SafeCap> {
    safe_cap(&reports.iter().filter(|r| r.game == game).collect::<Vec<_>>())
}

/// The probes of `cap` MHz that brought a short burst in the game's latest sessions, back to
/// one that held its hour or one of another cap (12.7.1): each doubles the play before the next.
pub fn probe_failures(reports: &[Report], game: &str, cap: u32) -> u32 {
    let mut of: Vec<&Report> = reports.iter().filter(|r| r.game == game).collect();
    of.sort_by_key(|r| std::cmp::Reverse(r.start));
    let mut failed = 0;
    for p in of.iter().filter_map(|r| r.probe) {
        if p.cap != cap || p.held {
            break;
        }
        failed += p.failed;
    }
    failed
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

fn cost_card(levels: &[CapStat], buy: Option<(CutsBuy, bool)>, safe: Option<SafeCap>, followed: &str) -> (Card, Vec<[String; 5]>) {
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
    let missing = if followed.is_empty() {
        String::new()
    } else {
        format!(" FPS not measured (HWiNFO followed {followed}).")
    };
    let with_tail = |note: String| {
        let frames = frames_text(levels);
        format!("{note}{}{frames}{missing}", if frames.is_empty() { "" } else { " " })
    };
    // Measured at the same GPU power (12.3.0), within each session (12.6.0), in play (12.7.0):
    // what each 100 MHz bought; where little, the cap sessions start at (12.6.0).
    if let Some((b, little)) = buy {
        let measured = format!(
            "Within each session's play at the same GPU power, 100 MHz less bought {:.1} °C and {:.1} W ({} readings, {} session{}).",
            b.degrees.max(0.0),
            b.watts.max(0.0),
            b.n,
            b.sessions,
            if b.sessions == 1 { "" } else { "s" }
        );
        let card = if little {
            let start = match safe {
                Some(sc) => format!(
                    " {} and above throttled in {} of {} readings, {} and below in {} of {}: sessions start there.",
                    cap_text(sc.hot),
                    sc.hot_thr,
                    sc.hot_n,
                    cap_text(sc.cap),
                    if sc.thr == 0 { "none".to_string() } else { sc.thr.to_string() },
                    sc.n
                ),
                None => " After a short burst it holds 100 MHz lower.".to_string(),
            };
            Card {
                head: "Cuts buy little here".into(),
                mark: Mark::Good,
                note: with_tail(format!(
                    "{measured} The GPU drew {} of the power, so the engine cuts for throttling, not for the GPU's heat.{start}",
                    pct(b.gpu_share)
                )),
                ..Default::default()
            }
        } else {
            Card {
                head: format!("Each 100 MHz cools {:.1} °C here", b.degrees),
                note: with_tail(format!("{measured} Cuts cool this game, so the engine uses them as usual.")),
                ..Default::default()
            }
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
                note: format!(
                    "The GPU was at full load in {} of readings, so the CPU cap did not hold the frames back. Sessions at other caps show what a cut buys here.{missing}",
                    pct(b)
                ),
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
            None => Card {
                head: format!("One cap so far: {}", cap_text(c.cap)),
                note: "A comparison needs readings at a second cap.".into(),
                ..Default::default()
            },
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
                said.push(format!(
                    "A cap of {} for this game would likely keep the frames with less heat. Set it in Game profile if you want it; nothing is changed for you.",
                    cap_text(to.cap)
                ));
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
            let head = if measured {
                format!("Down to {}, no frames lost", cap_text(to.cap))
            } else {
                format!("Down to {}, the GPU set the pace", cap_text(to.cap))
            };
            Card {
                head,
                mark: Mark::Good,
                note: said.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "),
                ..Default::default()
            }
        }
        Cost::Costs { from, below } => {
            let lost = match (from.fps(), below.fps()) {
                (Some(a), Some(b)) if a > 0.0 && from.fps_n >= FPS_MIN && below.fps_n >= FPS_MIN => {
                    format!("At {} the frames fell {:.0} % ({b:.0} FPS against {a:.0}).", cap_text(below.cap), (1.0 - b / a) * 100.0)
                }
                _ => format!(
                    "At {} the GPU set the pace in only {} of readings.",
                    cap_text(below.cap),
                    below.gpu_bound().map(pct).unwrap_or_default()
                ),
            };
            Card {
                head: format!("Below {}, frames drop", cap_text(from.cap)),
                note: format!("{lost} In this game the CPU cap costs frames, so {} is its healthy point.{missing}", cap_text(from.cap)),
                ..Default::default()
            }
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
    if let Some(stats) = &r.performance {
        if let Some(row) = stats.gpu_row() {
            rows.push(row);
        }
        if let Some(point) = stats.high_load.as_ref().and_then(|h| h.common_point) {
            rows.push((format!("At {} mV", point.mv), format!("{:.0} MHz avg · {} high-load readings", point.mean_mhz, point.n)));
        }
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
            notes.push(format!(
                "The GPU slowed down from heat or a hardware signal in {} of busy readings: its cooling was at its limit.",
                pct(strain)
            ));
            mark = mark.max(if strain >= 0.2 { Mark::Look } else { Mark::Watch });
        }
    }
    if let Some(v) = r.vram {
        rows.push(("Video memory".to_string(), format!("peak {:.1} of {:.1} GB", v.peak, v.total)));
        if let Some(a) = &r.insights {
            if a.vram.warn() {
                mark = mark.max(Mark::Watch);
                notes.push(a.vram.text());
            }
        } else if v.total > 0.0 && v.peak >= v.total * 0.95 {
            notes.push("Video memory was nearly full: textures may load late or stutter.".into());
            mark = mark.max(Mark::Watch);
        }
    }
    if let (Some(h), Some(g)) = (r.hotspot, r.gpu) {
        if h.p95 - g.p95 >= 20.0 {
            notes.push(format!(
                "The hot spot ran {:.0} °C above the GPU temperature: a gap that large can mean the thermal paste is drying.",
                h.p95 - g.p95
            ));
            mark = mark.max(Mark::Watch);
        }
    }
    let mut perf = Vec::new();
    if let Some(f) = r.fps {
        if let Some(p) = &r.performance {
            perf.push(format!("{:.0} FPS · {}", f.mean, p.frame_source()));
        } else {
            perf.push(format!("{:.0} FPS (lowest {:.0})", f.mean, f.lowest));
        }
    } else if !r.fps_followed.is_empty() {
        perf.push(format!("FPS not measured: HWiNFO followed {}", r.fps_followed));
    } else if let Some(p) = &r.performance {
        let n = p.present_mon_n + p.rtss_n;
        perf.push(if n == 0 {
            "No game FPS · check RTSS or PresentMon".into()
        } else {
            format!("Only {n} game FPS readings")
        });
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
        k => minor.push(format!(
            "The CPU throttled {} in {} readings: rare, nothing to do.",
            if k == 1 { "once".to_string() } else { format!("{k} times") },
            r.samples
        )),
    }
    if notes.is_empty() && r.gpu_limits.is_some() {
        notes.push("No sign of strain: no heat slowdown, and the power limit is normal under full load.".into());
    }
    notes.extend(minor);
    Card {
        head: format!("{when} · {}{comfort}", duration(r.seconds)),
        mark,
        rows,
        note: notes.join(" "),
    }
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
    (early > 0.0).then(|| Trend {
        early,
        recent,
        change: recent / early - 1.0,
    })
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
        Mark::Look | Mark::Watch => format!(
            "{compared} Each watt now warms it more than before: the cooling works harder, as with dust in the fans or drying thermal paste. Cleaning the fans usually brings it back."
        ),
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
        if temps.is_empty() {
            "not reported by the battery".into()
        } else {
            format!("{:.0} °C on average (P95 up to {warm:.0})", temps.iter().map(|t| t.mean).sum::<f64>() / temps.len() as f64)
        },
    ));
    // Capacity over every session that read it, oldest against newest.
    let caps: Vec<(i64, f64)> = all.iter().filter_map(|r| r.battery.and_then(|b| b.full_wh).map(|w| (r.start, w))).collect();
    if let (Some(first), Some(last)) = (caps.first(), caps.last()) {
        let day = |t: i64| stamp(t, offset_min).split(' ').next().unwrap_or_default().to_string();
        let v = if caps.len() >= 2 && last.0 > first.0 {
            format!("{:.1} Wh, {:.1} Wh on {} ({:+.1})", last.1, first.1, day(first.0), last.1 - first.1)
        } else {
            format!("{:.1} Wh", last.1)
        };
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
            if recent.len() == 1 {
                "The last session.".to_string()
            } else {
                format!("The last {} sessions of every game.", recent.len())
            }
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

fn matching<'a>(reports: &'a [Report], game: &str) -> Vec<&'a Report> {
    let Some(last) = reports.iter().rev().find(|r| r.game == game) else { return Vec::new() };
    reports
        .iter()
        .filter(|r| {
            r.game == game
                && (std::ptr::eq(*r, last)
                    || match (&last.insights, &r.insights) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a.context.matches(&b.context),
                        _ => false,
                    })
        })
        .collect()
}

/// What is worth a look after a session of a game: the cooling a tenth warmer per watt than in
/// its first sessions; and in the last session the GPU slowed by heat or a hardware signal in
/// 5 % of busy readings, its video memory nearly full, its hot spot 20 °C above it, or the CPU
/// throttling in 1 % of readings. The same lines as on the Health page.
pub fn alerts(reports: &[Report], game: &str, offset_min: i32) -> Vec<Alert> {
    let of = matching(reports, game);
    let Some(last) = of.last() else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |what: &str, text: String| {
        out.push(Alert {
            key: format!("{game}|{what}"),
            text,
        })
    };
    let cooling = cooling_card(&of, offset_min).0;
    if cooling.mark >= Mark::Watch {
        add(
            "cooling",
            format!("{}: each watt warms it more than in its first sessions. Cleaning the fans usually brings it back.", cooling.head),
        );
    }
    if let Some(l) = last.gpu_limits {
        let strain = l.heat + l.hardware;
        if strain >= 0.05 {
            add(
                "gpu",
                format!(
                    "The GPU slowed down from heat or a hardware signal in {} of busy readings: its cooling was at its limit.",
                    pct(strain)
                ),
            );
        }
    }
    if let Some(a) = &last.insights {
        if a.vram.linked(a.frames.matched) {
            add("vram", super::tuning::LOWER_TEXTURES.into());
        }
        if let Some(s) = a.center.as_ref().and_then(|c| c.impact.culprit_text()) {
            add("program", s);
        }
        if a.disagreement() {
            add(
                "fps-counters",
                "PresentMon and RTSS disagree in active play. Check the two rates in Session review before changing the limiter.".into(),
            );
        } else if let Some(n) = super::tuning::suspected_limit(reports, game) {
            add(
                "lower-limit",
                format!("Possible {} FPS limit. Check the game, driver and RTSS before lowering graphics.", n),
            );
        } else if a.excess() {
            add(
                "fps",
                format!(
                    "Frame rate stayed above the {} FPS measurement target. Check RTSS and frame generation.",
                    a.context.prefs.target()
                ),
            );
        }
    } else if let Some(v) = last.vram {
        if v.total > 0.0 && v.peak >= v.total * 0.95 {
            add(
                "vram",
                format!("Video memory was nearly full ({:.1} of {:.1} GB): textures may load late or stutter.", v.peak, v.total),
            );
        }
    }
    if let (Some(h), Some(g)) = (last.hotspot, last.gpu) {
        if h.p95 - g.p95 >= 20.0 {
            add(
                "hotspot",
                format!(
                    "The GPU hot spot ran {:.0} °C above the GPU temperature: a gap that large can mean the thermal paste is drying.",
                    h.p95 - g.p95
                ),
            );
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
    let of = matching(reports, game);
    let battery = battery_card(reports, offset_min);
    let Some(last) = of.last() else {
        let head = if game.is_empty() { "No game sessions yet" } else { "No session of this game yet" };
        let none = |what: &str| Card {
            head: head.into(),
            note: format!("{what} appears after a game session of a minute or more with Auto on."),
            ..Default::default()
        };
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
    let followed = of
        .iter()
        .rev()
        .find(|r| r.fps.is_some() || !r.fps_followed.is_empty())
        .map(|r| r.fps_followed.clone())
        .unwrap_or_default();
    let levels = merged_caps(&of);
    let (mut cost, cost_table) = cost_card(&levels, little_of(&of).map(|(b, little, _)| (b, little)), safe_cap(&of), &followed);
    if let Some(a) = &last.insights {
        let best = super::tuning::efficient(reports, game, &a.context);
        cost.head = best
            .map(|cap| format!("Matched loads support {}", cap_text(cap)))
            .unwrap_or_else(|| "Observed averages by CPU cap".into());
        cost.note = if best.is_some() {
            "Similar GPU loads across sessions kept FPS and short-window lows.".into()
        } else {
            "Scene load varies. Learning needs matched samples from at least two sessions.".into()
        };
    }
    let (cooling, cooling_points) = cooling_card(&of, offset_min);
    Health {
        game: game.to_string(),
        scope,
        last: last_card(last, &stamp(last.start, offset_min)),
        cost,
        cost_table,
        cooling,
        cooling_points,
        battery,
    }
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
        .map(|&(cap, n, cpu_w, cpu_t, gpu_w)| CapStat {
            cap,
            n,
            cpu_w_sum: cpu_w,
            cpu_w_n: n,
            cpu_t_sum: cpu_t,
            cpu_t_n: n,
            gpu_w_sum: gpu_w,
            gpu_w_n: n,
            ..Default::default()
        })
        .collect()
    }

    #[test]
    fn alerts_after_a_session() {
        let t = |m: f64, p: f64| Some(Temps { mean: m, p95: p, max: p + 2.0 });
        // The user's last Red Dead Redemption 2 session: nothing worth an alert (video memory at
        // 94 %, one throttled reading, a hot spot 11 °C above the GPU).
        let mut r = session(0, 114, 40.0, 75.9, 19.3, 70.5, 82.4);
        (r.gpu, r.hotspot, r.samples, r.throttling) = (t(70.5, 73.8), t(80.6, 85.25), 1369, 1.0 / 1369.0);
        r.gpu_limits = Some(GpuLimits {
            n: 209,
            power: 0.9,
            heat: 0.0,
            hardware: 0.0,
        });
        r.vram = Some(Vram { peak: 7.52, mean: 6.59, total: 8.0 });
        assert!(alerts(std::slice::from_ref(&r), "rdr2.exe", 0).is_empty());
        // Each condition, with a stable key.
        let mut bad = r.clone();
        bad.gpu_limits = Some(GpuLimits {
            n: 209,
            power: 0.5,
            heat: 0.04,
            hardware: 0.02,
        });
        bad.vram = Some(Vram { peak: 7.7, mean: 7.0, total: 8.0 });
        bad.hotspot = t(96.0, 95.0);
        bad.throttling = 0.03;
        let a = alerts(&[bad.clone()], "rdr2.exe", 0);
        assert_eq!(
            a.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(),
            ["rdr2.exe|gpu", "rdr2.exe|vram", "rdr2.exe|hotspot", "rdr2.exe|throttling"]
        );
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
        assert!(
            a.len() == 1 && a[0].key == "rdr2.exe|cooling" && a[0].text.starts_with("Clearly warmer per watt: CPU +24 %:"),
            "{a:?}"
        );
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
        .map(|&(cap, n, cpu_w, cpu_t, gpu_w)| CapStat {
            cap,
            n,
            cpu_w_sum: cpu_w,
            cpu_w_n: n,
            cpu_t_sum: cpu_t,
            cpu_t_n: n,
            gpu_w_sum: gpu_w,
            gpu_w_n: n,
            ..Default::default()
        })
        .collect()
    }

    /// The two Red Dead Redemption 2 sessions with per-cap throttling, 2026-12-10: 12.5.0 at
    /// night, 12.5.2 in the afternoon. Each cap's sums, its highest reading and its throttled
    /// readings.
    pub fn rdr2_caps_1210() -> [Vec<CapStat>; 2] {
        let caps = |rows: &[(u32, usize, f64, f64, f64, f64, usize)]| -> Vec<CapStat> {
            rows.iter()
                .map(|&(cap, n, cpu_w, cpu_t, gpu_w, max, thr)| CapStat {
                    cap,
                    n,
                    cpu_w_sum: cpu_w,
                    cpu_w_n: n,
                    cpu_t_sum: cpu_t,
                    cpu_t_n: n,
                    gpu_w_sum: gpu_w,
                    gpu_w_n: n,
                    cpu_t_max: max,
                    thr,
                    ..Default::default()
                })
                .collect()
        };
        [
            caps(&[
                (3500, 75, 1251.34, 4979.0, 2439.37, 93.0, 1),
                (3300, 161, 3190.08, 12624.0, 13232.27, 92.0, 0),
                (3200, 629, 12335.39, 48368.0, 50780.17, 92.0, 0),
                (3100, 24, 500.31, 1857.0, 1971.52, 87.0, 0),
                (3000, 30, 586.25, 2308.0, 2208.76, 87.0, 0),
                (2900, 19, 379.52, 1456.0, 1473.49, 84.0, 0),
            ]),
            caps(&[
                (3500, 98, 1710.13, 6518.0, 3857.72, 95.0, 4),
                (3400, 123, 2458.54, 9771.0, 10941.19, 97.0, 3),
                (3300, 120, 2466.89, 9565.0, 10243.30, 97.0, 1),
                (3200, 49, 1010.04, 3880.0, 4159.10, 90.0, 0),
                (3100, 38, 774.12, 2989.0, 3380.23, 89.0, 0),
                (3000, 26, 556.58, 2057.0, 2293.41, 86.0, 0),
            ]),
        ]
    }

    /// The seven Red Dead Redemption 2 sessions up to 2026-12-11, with how often the GPU was at
    /// full load at each cap. The last four counted throttling per cap: 12.5.0 and 12.5.2 on
    /// 2026-12-10, then 12.6.0 that evening and the next morning (where a probe at 3.3 GHz ran
    /// through half an hour of a paused game).
    pub fn rdr2_caps_1211() -> Vec<Report> {
        // Cap, readings, the sums of CPU power, CPU temperature and GPU power, the highest
        // reading, throttled readings, GPU-bound readings, readings with the GPU's load.
        type Cell = (u32, usize, f64, f64, f64, f64, usize, usize, usize);
        let caps = |rows: &[Cell]| -> Report {
            let by_cap = rows
                .iter()
                .map(|&(cap, n, cpu_w, cpu_t, gpu_w, max, thr, bound, load_n)| CapStat {
                    cap,
                    n,
                    cpu_w_sum: cpu_w,
                    cpu_w_n: n,
                    cpu_t_sum: cpu_t,
                    cpu_t_n: n,
                    gpu_w_sum: gpu_w,
                    gpu_w_n: load_n,
                    cpu_t_max: max,
                    thr,
                    bound,
                    load_n,
                    ..Default::default()
                })
                .collect();
            Report {
                game: "rdr2.exe".into(),
                by_cap,
                ..Default::default()
            }
        };
        vec![
            caps(&[(3500, 54, 776.30, 2878.0, 567.87, 0.0, 0, 0, 54)]),
            caps(&[
                (3500, 169, 3203.44, 12031.0, 10866.54, 0.0, 0, 89, 169),
                (3400, 72, 1502.52, 5571.0, 6146.70, 0.0, 0, 60, 72),
                (3300, 186, 3673.41, 14356.0, 16165.51, 0.0, 0, 132, 186),
                (3200, 155, 2960.85, 11804.0, 12988.99, 0.0, 0, 108, 155),
                (3100, 174, 3334.34, 13261.0, 14376.70, 0.0, 0, 128, 174),
                (3000, 162, 3100.49, 12378.0, 13625.31, 0.0, 0, 128, 162),
                (2900, 195, 3756.12, 14933.0, 16402.05, 0.0, 0, 157, 195),
                (2800, 256, 4838.15, 19604.0, 22257.30, 0.0, 0, 215, 256),
            ]),
            caps(&[
                (3500, 613, 11176.65, 41463.0, 32704.82, 0.0, 0, 249, 613),
                (3400, 63, 1292.91, 4930.0, 5426.11, 0.0, 0, 53, 63),
                (3300, 58, 1165.25, 4444.0, 4988.70, 0.0, 0, 41, 57),
                (3200, 61, 1266.82, 4694.0, 5153.20, 0.0, 0, 46, 61),
                (3100, 22, 414.05, 1653.0, 1620.26, 0.0, 0, 12, 22),
                (3000, 11, 201.77, 843.0, 830.70, 0.0, 0, 8, 11),
            ]),
            caps(&[
                (3500, 75, 1251.34, 4979.0, 2439.37, 93.0, 1, 21, 75),
                (3300, 161, 3190.08, 12624.0, 13232.27, 92.0, 0, 123, 161),
                (3200, 629, 12335.39, 48368.0, 50780.17, 92.0, 0, 479, 629),
                (3100, 24, 500.31, 1857.0, 1971.52, 87.0, 0, 20, 24),
                (3000, 30, 586.25, 2308.0, 2208.76, 87.0, 0, 22, 30),
                (2900, 19, 379.52, 1456.0, 1473.49, 84.0, 0, 14, 19),
            ]),
            caps(&[
                (3500, 98, 1710.13, 6518.0, 3857.72, 95.0, 4, 25, 98),
                (3400, 123, 2458.54, 9771.0, 10941.19, 97.0, 3, 113, 123),
                (3300, 120, 2466.89, 9565.0, 10243.30, 97.0, 1, 93, 120),
                (3200, 49, 1010.04, 3880.0, 4159.10, 90.0, 0, 35, 49),
                (3100, 38, 774.12, 2989.0, 3380.23, 89.0, 0, 37, 38),
                (3000, 26, 556.58, 2057.0, 2293.41, 86.0, 0, 26, 26),
            ]),
            caps(&[
                (3500, 3, 39.94, 165.0, 7.84, 64.0, 0, 0, 3),
                (3200, 69, 1145.63, 4370.0, 2474.94, 93.0, 0, 21, 69),
                (3100, 8, 158.21, 610.0, 458.44, 86.0, 0, 3, 8),
                (3000, 22, 474.86, 1780.0, 1932.81, 90.0, 0, 18, 22),
                (2900, 28, 647.78, 2256.0, 2356.88, 90.0, 0, 24, 28),
                (2800, 24, 547.96, 1947.0, 2092.98, 87.0, 0, 23, 24),
            ]),
            caps(&[
                (3500, 3, 36.57, 169.0, 7.49, 59.0, 0, 0, 3),
                (3300, 307, 4878.61, 17835.0, 6199.58, 91.0, 0, 24, 307),
                (3200, 939, 15073.06, 57666.0, 27669.85, 92.0, 3, 149, 939),
                (3100, 108, 2149.86, 8472.0, 7803.02, 94.0, 0, 69, 108),
                (3000, 178, 3588.67, 14316.0, 14114.31, 93.0, 0, 110, 178),
                (2900, 255, 5115.45, 20567.0, 21948.54, 89.0, 0, 202, 255),
                (2800, 261, 5213.75, 21106.0, 22713.90, 87.0, 0, 213, 261),
            ]),
        ]
    }

    /// Learned from play only (12.7.0): the probe's readings in a paused game no longer make
    /// 3.3 GHz safe; 3.2 and 3.3 GHz throttled alike, 3.1 GHz and below never.
    /// Probes that brought bursts in the latest sessions, back to one that held or another cap
    /// (12.7.1).
    #[test]
    fn probes_that_failed() {
        use crate::policy::adaptive::Probe;
        let rep = |start: i64, probe: Option<(u32, u32, bool)>| Report {
            game: "rdr2.exe".into(),
            start,
            probe: probe.map(|(cap, failed, held)| Probe {
                cap,
                tries: failed.max(1),
                failed,
                held,
            }),
            ..Default::default()
        };
        let all = [
            rep(1, Some((3200, 1, false))),
            rep(2, Some((3200, 0, true))),
            rep(3, Some((3200, 1, false))),
            rep(4, None),
            rep(5, Some((3200, 0, false))),
            rep(6, Some((3200, 2, false))),
        ];
        assert_eq!(probe_failures(&all, "rdr2.exe", 3200), 3);
        assert_eq!(probe_failures(&all, "rdr2.exe", 3300), 0);
        assert_eq!(probe_failures(&all, "other.exe", 3200), 0);
        // Another cap tried last: it starts over.
        let mut more = all.to_vec();
        more.push(rep(7, Some((3300, 1, false))));
        assert_eq!(probe_failures(&more, "rdr2.exe", 3200), 0);
    }

    #[test]
    fn safe_cap_from_play() {
        let all = rdr2_caps_1211();
        let of: Vec<&Report> = all.iter().collect();
        let s = safe_cap(&of).unwrap();
        assert!(
            s.cap == 3100 && (s.n, s.thr) == (781, 0) && (s.hot, s.hot_n, s.hot_thr) == (3200, 1083, 12) && s.sessions == 4,
            "{s:?}"
        );
        assert!((s.chance - 0.0015).abs() < 0.0003, "{s:?}");
        assert_eq!(s.start(3500, 2800), Some(3100));
        // Counted with every reading, as 12.6.0 did, the paused half hour at 3.3 GHz made it the
        // safe cap.
        let every: Vec<Report> = all
            .iter()
            .map(|r| Report {
                by_cap: r.by_cap.iter().map(|c| CapStat { load_n: 0, ..*c }).collect(),
                ..r.clone()
            })
            .collect();
        assert_eq!(safe_cap(&every.iter().collect::<Vec<_>>()).map(|s| s.cap), Some(3300));
        // A report of 12.7.0 keeps play apart: the same session with its play counted as the
        // GPU-bound readings were changes nothing.
        let mut probe = all[6].clone();
        probe.by_cap_play = Some(all[6].by_cap.iter().map(|c| CapStat { n: c.bound, ..*c }).collect());
        let mut with = all.clone();
        with[6] = probe;
        assert_eq!(safe_cap(&with.iter().collect::<Vec<_>>()), Some(s));
        // The measure, in play: 0.07 °C per 100 MHz in five sessions (0.22 with the paused half
        // hour and the menus in).
        let (b, little, kept) = little_of(&of).unwrap();
        assert!((b.degrees - 0.07).abs() < 0.01 && b.sessions == 5 && little && kept, "{b:?}");
        let (b, ..) = little_of(&every.iter().collect::<Vec<_>>()).unwrap();
        assert!((b.degrees - 0.22).abs() < 0.01, "{b:?}");
        // Monotone: a higher cap that throttled less than a lower one is pooled with it.
        assert_eq!(monotone_rates(&[(3100, 100, 0), (3200, 100, 2), (3300, 100, 0), (3400, 100, 4)]), [0.0, 0.01, 0.01, 0.04]);
    }

    /// Compared within each session, the fifth session does not turn a warmer afternoon into the
    /// caps' doing (12.6.0).
    #[test]
    fn cuts_buy_within_sessions() {
        let report = |by_cap: Vec<CapStat>| Report {
            game: "rdr2.exe".into(),
            by_cap,
            ..Default::default()
        };
        let [night, afternoon] = rdr2_caps_1210();
        let all = [report(rdr2_caps()), report(rdr2_caps_1240()), report(night), report(afternoon)];
        let of: Vec<&Report> = all.iter().collect();
        // Pooled, as before 12.6.0: 0.29 °C per 100 MHz, past a quarter of a degree.
        let pooled = cuts_buy(&[&merged_caps(&of)]).unwrap();
        assert!((pooled.degrees - 0.29).abs() < 0.01 && pooled.sessions == 1, "{pooled:?}");
        // Within each session: 0.08, and cuts still buy little (kept).
        let b = play_buy(&of).unwrap();
        assert!((b.degrees - 0.08).abs() < 0.01 && b.sessions == 4 && b.caps == 8 && b.n == 3487, "{b:?}");
        let (b, little, kept) = little_of(&of).unwrap();
        assert!(little && kept && !b.little(), "{b:?}");
        // One session alone is the same either way.
        let one = cuts_buy(&[&rdr2_caps()]).unwrap();
        assert!((one.degrees - 0.09).abs() < 0.01 && one.sessions == 1);
        // A session at one cap has nothing to compare within.
        let flat = report(vec![CapStat {
            cap: 3500,
            n: 600,
            cpu_t_sum: 48000.0,
            cpu_t_n: 600,
            cpu_w_sum: 12000.0,
            cpu_w_n: 600,
            gpu_w_sum: 48000.0,
            gpu_w_n: 600,
            ..Default::default()
        }]);
        assert_eq!(play_buy(&[&flat]), None);
        assert_eq!(play_buy(&[&all[0], &flat]).map(|b| b.sessions), Some(1));
    }

    /// The safe cap: the highest one that clearly throttled less than the caps above it (12.6.0).
    #[test]
    fn safe_cap_learned() {
        let report = |by_cap: Vec<CapStat>| Report {
            game: "rdr2.exe".into(),
            by_cap,
            ..Default::default()
        };
        let [night, afternoon] = rdr2_caps_1210();
        // After the night session alone: one throttled reading at 3.5 GHz is no evidence.
        assert_eq!(safe_cap(&[&report(night.clone())]), None);
        // With the afternoon: none of 678 readings at 3.2 GHz (815 there and below), 9 of 577
        // at 3.3 GHz and above. These fixtures keep no GPU load, so every reading counts.
        let (a, b) = (report(night), report(afternoon));
        let s = safe_cap(&[&a, &b]).unwrap();
        assert!(
            s.cap == 3200 && (s.n, s.thr) == (815, 0) && (s.hot, s.hot_n, s.hot_thr) == (3300, 577, 9) && s.sessions == 2,
            "{s:?}"
        );
        assert!(s.chance < 0.001, "{s:?}");
        // Reports before 12.5.0 count no throttling per cap: they are left out.
        let old = report(rdr2_caps());
        assert_eq!(safe_cap(&[&old, &a, &b]), Some(s));
        assert_eq!(game_safe_cap(&[old.clone(), a.clone(), b.clone()], "rdr2.exe"), Some(s));
        // A throttled reading at a lower cap does not hide it.
        let low = report(vec![CapStat {
            cap: 3000,
            n: 200,
            cpu_t_max: 95.0,
            thr: 1,
            ..Default::default()
        }]);
        assert_eq!(safe_cap(&[&a, &b, &low]).map(|s| s.cap), Some(3200));
        // An hour at 3.3 GHz without throttling moves it there.
        let probe = report(vec![CapStat {
            cap: 3300,
            n: 720,
            cpu_t_max: 90.0,
            ..Default::default()
        }]);
        let s3 = safe_cap(&[&a, &b, &probe]).unwrap();
        assert!(s3.cap == 3300 && (s3.n, s3.thr) == (1816, 1) && (s3.hot, s3.hot_n, s3.hot_thr) == (3400, 296, 8), "{s3:?}");
        // Throttling at every cap the same: no safe cap.
        let even = report(
            (0..6)
                .map(|k| CapStat {
                    cap: 3500 - 100 * k,
                    n: 400,
                    cpu_t_max: 95.0,
                    thr: 4,
                    ..Default::default()
                })
                .collect(),
        );
        assert_eq!(safe_cap(&[&even]), None);
        // Where a session starts: within 500 MHz of the profile's cap (300 before 12.7.0), above
        // its floor, below it.
        assert_eq!(
            [(3500, 2800), (3300, 2800), (3200, 2800), (3800, 2800), (4000, 2800), (3500, 3300)].map(|(u, f)| s.start(u, f)),
            [Some(3200), Some(3200), None, Some(3300), Some(3500), Some(3300)]
        );
        // The chance itself: 1 of 75 against none of 161 is 75 in 236.
        assert!((fewer_by_chance(161, 0, 75, 1) - 75.0 / 236.0).abs() < 1e-12);
        assert!((fewer_by_chance(10, 10, 10, 0) - 1.0).abs() < 1e-12);
    }

    /// Once cuts were measured to buy little, a noisier session does not undo it; the estimate
    /// itself reaching a quarter of a degree does (12.5.0).
    #[test]
    fn cuts_buy_little_sticks() {
        let report = |by_cap: Vec<CapStat>| Report {
            game: "rdr2.exe".into(),
            by_cap,
            ..Default::default()
        };
        let (dec8, dec9) = (report(rdr2_caps()), report(rdr2_caps_1240()));
        let (b, little, kept) = little_of(&[&dec8]).unwrap();
        assert!(little && !kept && b.little(), "{b:?}");
        // Both sessions: the estimate stays under a quarter of a degree, its uncertainty grows
        // past "surely" (0.10 within 0.17 pooled, 0.13 within 0.15 compared within sessions).
        let (b, little, kept) = little_of(&[&dec8, &dec9]).unwrap();
        assert!(!b.little() && little && kept && (b.degrees - 0.13).abs() < 0.01 && b.degrees + 2.0 * b.se > BUY_LITTLE, "{b:?}");
        assert_eq!(game_cuts_little(&[dec8.clone(), dec9.clone()], "rdr2.exe").map(|x| (x.1, x.2)), Some((true, true)));
        // The newest session alone never said so: nothing to keep.
        assert!(little_of(&[&dec9]).is_none_or(|(_, little, _)| !little));
        // Where a later session shows cuts cooling a degree, it is undone.
        let strong: Vec<CapStat> = rdr2_caps()
            .iter()
            .map(|c| CapStat {
                cpu_t_sum: c.cpu_t_sum + (c.cap as f64 - 2800.0) / 100.0 * c.n as f64 * 3.0,
                ..*c
            })
            .collect();
        let (b, little, _) = little_of(&[&dec8, &report(strong.clone()), &report(strong)]).unwrap();
        assert!(!little && b.degrees >= BUY_LITTLE, "{b:?}");
    }

    #[test]
    fn what_a_cut_buys() {
        // Red Dead Redemption 2: at the same GPU power, each 100 MHz bought 0.09 °C and 0.19 W,
        // and the GPU made 81 % of the heat.
        let b = cuts_buy(&[&rdr2_caps()]).unwrap();
        assert!((b.degrees - 0.09).abs() < 0.01 && (b.se - 0.06).abs() < 0.01 && (b.watts - 0.19).abs() < 0.01, "{b:?}");
        assert!((b.gpu_share - 0.81).abs() < 0.01 && b.n == 1369 && b.caps == 8 && b.span == 700 && b.little(), "{b:?}");
        // Where each 100 MHz cools a degree (and the GPU's heat is accounted for), not little.
        let strong: Vec<CapStat> = (0..6)
            .map(|i| {
                let (cap, g) = (3500 - 100 * i, 80.0 + [0.0, 3.0, -2.0, 4.0, 1.0, -1.0][i as usize]);
                let t = 50.0 + 0.3 * g + (cap as f64 - 2800.0) / 100.0 + [0.2, -0.3, 0.1, -0.2, 0.3, -0.1][i as usize];
                CapStat {
                    cap,
                    n: 100,
                    cpu_t_sum: 100.0 * t,
                    cpu_t_n: 100,
                    gpu_w_sum: 100.0 * g,
                    gpu_w_n: 100,
                    cpu_w_sum: 2500.0,
                    cpu_w_n: 100,
                    ..Default::default()
                }
            })
            .collect();
        let b = cuts_buy(&[&strong]).unwrap();
        assert!((b.degrees - 1.0).abs() < 0.1 && !b.little(), "{b:?}");
        // The GPU at one power at every cap: the cap alone explains the rest.
        let flat: Vec<CapStat> = strong.iter().map(|c| CapStat { gpu_w_sum: 8000.0, ..*c }).collect();
        assert!(cuts_buy(&[&flat]).is_some_and(|b| b.degrees > 0.5));
        // Too few caps, readings or MHz: no measure.
        assert_eq!(cuts_buy(&[&strong[..3]]), None);
        let few: Vec<CapStat> = strong
            .iter()
            .map(|c| CapStat {
                n: 50,
                cpu_t_n: 50,
                gpu_w_n: 50,
                cpu_w_n: 50,
                ..*c
            })
            .collect();
        assert_eq!(cuts_buy(&[&few[..5]]), None);
        // The CPU making half of the heat: not the GPU's game.
        let cpu: Vec<CapStat> = rdr2_caps().iter().map(|c| CapStat { cpu_w_sum: c.gpu_w_sum, ..*c }).collect();
        assert!(!cuts_buy(&[&cpu]).unwrap().little());
    }

    #[test]
    fn what_comfort_costs() {
        // Two sessions of the same game add up per cap.
        let a = Report {
            game: "rdr2.exe".into(),
            by_cap: vec![level(3400, 30, 92.0, 0.96, 44.0, 78.0, 104.0), level(3200, 20, 92.0, 0.95, 39.0, 75.0, 106.0)],
            ..Default::default()
        };
        let b = Report {
            game: "rdr2.exe".into(),
            by_cap: vec![level(3100, 24, 91.0, 0.94, 36.0, 73.0, 108.0), level(3400, 10, 92.0, 0.96, 44.0, 78.0, 104.0)],
            ..Default::default()
        };
        let m = merged_caps(&[&a, &b]);
        assert_eq!(m.iter().map(|c| (c.cap, c.n)).collect::<Vec<_>>(), vec![(3400, 40), (3200, 20), (3100, 24)]);
        // Down to 3.1 GHz the frames held (91 >= 92 * 0.97).
        let Cost::Free { from, to } = cost(&m) else { panic!("{:?}", cost(&m)) };
        assert_eq!((from.cap, to.cap), (3400, 3100));
        let card_of = |m: &[CapStat]| cost_card(m, cuts_buy(&[m]).map(|b| (b, b.little())), None, "");
        let (card, table) = card_of(&m);
        assert_eq!(card.head, "Down to 3.1 GHz, no frames lost");
        assert!(
            card.note
                .starts_with("Down to 3.1 GHz the frames held (91 FPS against 92 at 3.4 GHz). At 3.1 GHz it was 8 W less CPU power, 5 °C cooler. The GPU drew 4 W more there"),
            "{}",
            card.note
        );
        assert_eq!(table[0], ["3.4 GHz", "92", "44 W", "78 °C", "98 %"].map(String::from));
        // The first step down that loses frames stops the search, even if a lower cap held.
        let m = vec![
            level(3400, 40, 92.0, 0.5, 44.0, 78.0, 90.0),
            level(3300, 30, 85.0, 0.3, 40.0, 76.0, 90.0),
            level(3000, 30, 91.0, 0.9, 30.0, 70.0, 90.0),
        ];
        assert!(matches!(cost(&m), Cost::Costs { from, below } if from.cap == 3400 && below.cap == 3300));
        assert!(card_of(&m)
            .0
            .note
            .starts_with("At 3.3 GHz the frames fell 8 % (85 FPS against 92). In this game the CPU cap costs frames, so 3.4 GHz is its healthy point."));
        // Without FPS, whether the GPU set the pace decides, and no frames are claimed.
        let m = vec![level(3400, 40, 0.0, 0.95, 44.0, 78.0, 90.0), level(3200, 30, 0.0, 0.85, 40.0, 76.0, 90.0)];
        assert!(matches!(cost(&m), Cost::Free { to, .. } if to.cap == 3200));
        let (card, _) = cost_card(&m, None, None, "dwm.exe");
        assert_eq!(card.head, "Down to 3.2 GHz, the GPU set the pace");
        assert!(
            card.note
                .ends_with("The GPU was at full load in 91 % of readings: the CPU's speed hardly held the frames back. FPS not measured (HWiNFO followed dwm.exe)."),
            "{}",
            card.note
        );
        // One cap: the GPU's share says whether a step down is worth a try; too few readings: not yet.
        assert_eq!(card_of(&[level(3400, 40, 92.0, 0.96, 44.0, 78.0, 90.0)]).0.head, "The GPU set the pace at 3.4 GHz");
        assert_eq!(card_of(&[level(3400, 40, 92.0, 0.2, 44.0, 78.0, 90.0)]).0.head, "The CPU set the pace at 3.4 GHz");
        assert_eq!(cost(&[level(3400, 11, 92.0, 0.96, 44.0, 78.0, 90.0)]), Cost::NotYet);
        // Frames held, but the lower cap's readings were warmer (the engine went there because
        // the CPU ran hot): no saving is claimed.
        let biased = vec![level(2900, 15, 90.0, 1.0, 36.0, 73.5, 100.0), level(2800, 56, 90.0, 1.0, 43.1, 82.2, 100.0)];
        let note = card_of(&biased).0.note;
        assert!(
            note.starts_with("Down to 2.8 GHz the frames held (90 FPS against 90 at 2.9 GHz). Its readings at 2.8 GHz were not cooler") && !note.contains("less heat"),
            "{note}"
        );
        // The table keeps the highest cap and the one named, with at most four rows.
        let many: Vec<CapStat> = (0..7).map(|k| level(3400 - 100 * k, 20 + k as usize, 92.0, 0.95, 44.0 - k as f64, 78.0, 90.0)).collect();
        let (card, table) = card_of(&many);
        assert_eq!(card.head, "Down to 2.8 GHz, no frames lost");
        assert_eq!(table.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), ["3.4 GHz", "3.0 GHz", "2.9 GHz", "2.8 GHz"]);
        // No cap counts as the highest.
        let m = merged_caps(&[&Report {
            by_cap: vec![level(3400, 20, 92.0, 0.9, 40.0, 75.0, 90.0), level(0, 20, 93.0, 0.9, 50.0, 82.0, 90.0)],
            ..Default::default()
        }]);
        assert_eq!(m[0].cap, 0);
        assert_eq!(card_of(&m).0.head, "Down to 3.4 GHz, no frames lost");
        // Red Dead Redemption 2 on this laptop: measured at the same GPU power, cuts buy little.
        let (card, table) = cost_card(&rdr2_caps(), cuts_buy(&[&rdr2_caps()]).map(|b| (b, b.little())), None, "dwm.exe");
        assert_eq!((card.head.as_str(), card.mark), ("Cuts buy little here", Mark::Good));
        assert!(
            card.note
                .starts_with("Within each session's play at the same GPU power, 100 MHz less bought 0.1 °C and 0.2 W (1369 readings, 1 session). The GPU drew 81 % of the power"),
            "{}",
            card.note
        );
        assert!(
            card.note
                .ends_with("so the engine cuts for throttling, not for the GPU's heat. After a short burst it holds 100 MHz lower. FPS not measured (HWiNFO followed dwm.exe)."),
            "{}",
            card.note
        );
        assert_eq!(table.len(), TABLE_ROWS);
        // With a safe cap learned (12.6.0, from play since 12.7.0), where sessions start; the
        // note still fits the card.
        let all = rdr2_caps_1211();
        let of: Vec<&Report> = all.iter().collect();
        let (card, _) = cost_card(&merged_caps(&of), little_of(&of).map(|(b, l, _)| (b, l)), safe_cap(&of), "dwm.exe");
        assert!(
            card.note
                .starts_with("Within each session's play at the same GPU power, 100 MHz less bought 0.1 °C and 0.1 W (3502 readings, 5 sessions)."),
            "{}",
            card.note
        );
        assert!(card.note.ends_with("not for the GPU's heat. 3.2 GHz and above throttled in 12 of 1083 readings, 3.1 GHz and below in none of 781: sessions start there. FPS not measured (HWiNFO followed dwm.exe)."), "{}", card.note);
        assert!(card.note.chars().count() < 380, "{}", card.note.chars().count());
        let h = health(&all, "rdr2.exe", 0);
        assert_eq!(h.cost.note, card.note.replace(" FPS not measured (HWiNFO followed dwm.exe).", ""));
    }

    fn session(start: i64, minutes: i64, start_temp: f64, cpu: f64, cpu_w: f64, gpu: f64, gpu_w: f64) -> Report {
        let t = |m: f64| {
            Some(Temps {
                mean: m,
                p95: m + 3.0,
                max: m + 5.0,
            })
        };
        Report {
            game: "rdr2.exe".into(),
            start,
            seconds: minutes * 60,
            cpu: t(cpu),
            gpu: t(gpu),
            cpu_watts: Some(cpu_w),
            gpu_watts: Some(gpu_w),
            start_temp: Some(start_temp),
            ..Default::default()
        }
    }

    #[test]
    fn cooling_over_months() {
        const DAY: i64 = 86_400;
        // CPU: (78 - 45) / (44 + 100) = 0.23 C per W of both at first; GPU (70 - 45) / 144.
        let early: Vec<Report> = (0..3).map(|d| session(d * DAY, 30, 45.0, 78.0, 44.0, 70.0, 100.0)).collect();
        let r = rise(&early[0]).unwrap();
        assert!((r.cpu.unwrap() - 33.0 / 144.0).abs() < 1e-9 && (r.gpu.unwrap() - 25.0 / 144.0).abs() < 1e-9);
        // Without the GPU's power, or under 40 W: not comparable.
        assert!(rise(&Report {
            gpu_watts: None,
            ..early[0].clone()
        })
        .is_none());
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
        r.gpu_limits = Some(GpuLimits {
            n: 800,
            power: 0.62,
            heat: 0.0,
            hardware: 0.0,
        });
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
        assert!(
            c.note
                .ends_with("No sign of strain: no heat slowdown, and the power limit is normal under full load. The CPU throttled once in 864 readings: rare, nothing to do."),
            "{}",
            c.note
        );
        assert!(c.rows.iter().any(|(k, v)| k == "Frames" && v == "FPS not measured: HWiNFO followed dwm.exe"), "{:?}", c.rows);
        once.throttling = 0.03;
        assert!(last_card(&once, "x").mark == Mark::Watch && last_card(&once, "x").note.contains("The CPU throttled in 3 % of readings."));
        // Heat slowdown, full video memory and a wide hot-spot gap are each said.
        r.gpu_limits = Some(GpuLimits {
            n: 800,
            power: 0.5,
            heat: 0.12,
            hardware: 0.0,
        });
        r.vram = Some(Vram { peak: 7.8, mean: 7.0, total: 8.0 });
        r.hotspot = t(88.0, 92.0);
        let c = last_card(&r, "x");
        assert_eq!(c.mark, Mark::Watch);
        assert!(
            c.note.contains("in 12 % of busy readings") && c.note.contains("nearly full") && c.note.contains("23 °C above"),
            "{}",
            c.note
        );
        // The battery, over the last sessions of every game.
        let b = |full: f64, wh: f64| {
            Some(BatteryUse {
                n: 100,
                mean_pct: 99.5,
                full,
                plugged: 1.0,
                charging: 0.05,
                temp: t(41.0, 44.0),
                full_wh: Some(wh),
            })
        };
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
        assert_eq!(
            (h.scope.as_str(), h.last.head.as_str(), h.battery.head.as_str()),
            ("No sessions yet", "No session of this game yet", "No battery readings yet")
        );
        assert_eq!(health(&[], "", 0).last.head, "No game sessions yet");
        let h = health(&[r.clone(), r], "rdr2.exe", 0);
        assert_eq!(h.scope, "2 sessions since 01/01");
    }
}
