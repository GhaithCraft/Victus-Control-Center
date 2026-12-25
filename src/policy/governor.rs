//! FPS decisions operate on accepted, adjacent foreground sensor windows.
//! They may veto an upward thermal offer or take a cheaper step. They cannot
//! grant their own thermal headroom, bypass a safety cut or write power policy.
use super::{
    sample::{finite, SensorSample},
    tuning::{Context, Preferences},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Efficiency,
    #[default]
    Balanced,
    Performance,
    HeatOnly,
}

impl Preferences {
    pub fn mode(self) -> Mode {
        if self.thermal_only {
            return Mode::HeatOnly;
        }
        match self.strategy {
            1 => Mode::Efficiency,
            2 => Mode::Performance,
            _ => Mode::Balanced,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Outcomes {
    pub up_tests: u32,
    pub down_tests: u32,
    pub kept: u32,
    pub inconclusive: u32,
    pub no_gain: BTreeMap<u32, u32>,
    pub regression: BTreeMap<u32, u32>,
    pub heat: BTreeMap<u32, u32>,
}

#[derive(Debug, Copy, Clone)]
struct Point {
    sec: i64,
    fps: f64,
    low: Option<f64>,
    load: f64,
    gpu_w: f64,
    temp: f64,
    cpu_busy: bool,
    stalls: u64,
    limited: bool,
    source: (bool, bool),
}
#[derive(Debug, Copy, Clone, Default)]
struct Mean {
    fps: f64,
    low: f64,
    lows: usize,
    load: f64,
    gpu_w: f64,
    stalls: u64,
}
impl Mean {
    fn new(points: &VecDeque<Point>, n: usize) -> Self {
        let mut m = Self::default();
        let n = n.min(points.len());
        for x in points.iter().rev().take(n) {
            m.fps += x.fps;
            m.load += x.load;
            m.gpu_w += x.gpu_w;
            m.stalls += x.stalls;
            if let Some(v) = x.low {
                m.low += v;
                m.lows += 1;
            }
        }
        let k = n.max(1) as f64;
        m.fps /= k;
        m.load /= k;
        m.gpu_w /= k;
        m.low /= m.lows.max(1) as f64;
        m
    }
    fn comparable(self, b: Self) -> bool {
        self.lows >= 4 && b.lows >= 4 && (self.load - b.load).abs() <= 10. && (self.gpu_w - b.gpu_w).abs() <= 10.
    }
}
#[derive(Debug, Copy, Clone)]
struct Test {
    from: u32,
    to: u32,
    start: i64,
    before: Mean,
    source: (bool, bool),
}

/// A minute of *elapsed*, fresh play. A 5 s timer typically gives 13 observations.
const SETTLE: i64 = 60;
const RETRY: i64 = 300;
/// Calm play before a heat cut is handed back: after a short spike, and after sustained heat
/// (RETRY). A cut that follows within RETRY doubles the wait, up to BACK_MAX.
const BACK_SPIKE: i64 = 120;
const BACK_MAX: i64 = 900;

#[derive(Debug, Default, Clone)]
pub struct Governor {
    pub separate_trials: bool,
    pub suppress_raise: bool,
    points: VecDeque<Point>,
    cap: u32,
    time: i64,
    test: Option<Test>,
    undo: Option<u32>,
    unverified_raise: Option<(u32, u32)>,
    forbid_up: BTreeMap<u32, i64>,
    forbid_down: BTreeMap<u32, i64>,
    attempted: bool,
    pub outcomes: Outcomes,
    pub reason: &'static str,
    pub plateau: Option<u32>,
    rate: VecDeque<(f64, bool)>,
    rate_source: Option<bool>,
    was_hot: bool,
    urgent: bool,
    last_fast: Option<i64>,
    /// The cap before the heat cuts, the last hot reading or gap, the wait and the last return.
    heat_from: Option<u32>,
    last_warm: i64,
    back_wait: i64,
    last_back: Option<i64>,
}
impl Governor {
    /// Even the thermal recovery loop needs a measurable window to offer
    /// additional frequency while an FPS strategy is in control.
    pub(super) fn timing_available(&self) -> bool {
        self.points
            .back()
            .is_some_and(|p| p.sec == self.time && p.low.is_some())
    }
    pub fn testing_raw(&self) -> bool {
        self.test.is_some_and(|t| t.source.1)
    }
    pub fn remember(&mut self, previous: &Outcomes) {
        // The first sample anchors these deadlines on the new sensor clock.
        for &cap in previous.no_gain.keys().chain(previous.heat.keys()) {
            self.forbid_up.insert(cap, i64::MAX);
        }
        for &cap in previous.regression.keys() {
            self.forbid_down.insert(cap, i64::MAX);
        }
    }
    fn cancel(&mut self) {
        if let Some(t) = self.test.take() {
            self.outcomes.inconclusive += 1;
            if t.to > t.from {
                self.unverified_raise = Some((t.from, t.to));
            }
        }
        self.undo = None;
    }
    pub fn reset_window(&mut self) {
        self.points.clear();
        self.rate.clear();
        self.plateau = None;
        self.cancel();
    }
    /// Called even during menus. A new hot reading cannot be missed just
    /// because no FPS counter is attached or recovery is holding the cap.
    pub fn sensor(&mut self, x: &SensorSample, continuous: bool, cap: u32) {
        if self.time == 0 {
            for until in self.forbid_up.values_mut().chain(self.forbid_down.values_mut()) {
                if *until == i64::MAX {
                    *until = x.poll.saturating_add(RETRY);
                }
            }
        }
        self.time = x.poll;
        self.urgent = x.throttle || x.temp >= 90. || (continuous && self.was_hot && x.temp >= 87.);
        self.was_hot = x.temp >= 87.;
        if self.urgent || !continuous {
            self.last_warm = x.poll;
        }
        if !continuous {
            self.reset_window();
        }
        if cap != self.cap {
            self.points.clear();
            if self.test.is_some_and(|p| p.to != cap) || self.undo.is_some_and(|v| cap >= v) {
                self.cancel();
            }
            self.cap = cap;
        }
    }
    pub fn play(&mut self, x: &SensorSample, low: Option<f64>, raw: bool, stalls: u64, goal: u32) {
        let source = (x.from_rtss(), raw);
        if self.rate_source != Some(source.0) {
            self.rate.clear();
            self.rate_source = Some(source.0);
        }
        self.rate.push_back((x.fps, x.gpu_usage < 90. && !x.throttle));
        if self.rate.len() > 60 {
            self.rate.pop_front();
        }
        self.plateau = plateau(&self.rate, goal);
        if self.points.back().is_some_and(|p| p.source != source) || self.test.is_some_and(|t| t.source != source) {
            self.points.clear();
            self.cancel();
        }
        let v = Point {
            sec: x.poll,
            fps: x.fps,
            low,
            load: x.gpu_usage,
            gpu_w: x.gpu_watts,
            temp: x.temp,
            // A proxy only: low GPU use alone does not prove CPU pressure.
            cpu_busy: finite(x.p_clock, self.cap as f64 * 0.93, 6000.) && finite(x.watts, 10., 300.),
            limited: x.throttle || x.gpu_limit_heat == Some(true) || x.vram_pct.is_some_and(|v| v >= 95.),
            stalls,
            source,
        };
        self.points.push_back(v);
        while self.points.len() > 1 && self.points[0].sec < x.poll - 180 {
            self.points.pop_front();
        }
    }
    fn reject_heat(&mut self, current: u32) {
        self.forbid_up.insert(current, self.time.saturating_add(RETRY));
        *self.outcomes.heat.entry(current).or_default() += 1;
        self.cancel();
        self.unverified_raise = None;
    }
    fn cut_for_heat(&mut self, current: u32, wait: i64) {
        self.heat_from = Some(self.heat_from.map_or(current, |v| v.max(current)));
        self.last_warm = self.time;
        self.back_wait = match self.last_back.take() {
            Some(t) if self.time - t <= RETRY => (self.back_wait * 2).clamp(wait, BACK_MAX),
            _ => self.back_wait.max(wait),
        };
    }
    /// Calm counts from here: focus changed, so the readings before it say little.
    pub(super) fn recount_calm(&mut self) {
        self.last_warm = self.time;
    }
    /// Hands back 100 MHz of a heat cut once play stayed calm. Only the way back to the cap
    /// before the cut, so it needs no FPS evidence: without this, a cut lasted for the whole
    /// session whenever OMEN was unconfirmed or another program was busy (15.5.0). The caller
    /// has the thermal controller's permission.
    pub(super) fn give_back(&mut self, current: u32) -> bool {
        let Some(from) = self.heat_from else { return false };
        if current >= from {
            self.heat_from = None;
            self.back_wait = 0;
            return false;
        }
        let since = self.last_warm.max(self.last_back.unwrap_or(0));
        if self.test.is_some() || self.urgent || self.time - since < self.back_wait {
            return false;
        }
        self.last_back = Some(self.time);
        self.reason = "heat-passed";
        true
    }
    fn begin(&mut self, to: u32, mean: Mean) -> u32 {
        self.test = Some(Test {
            from: self.cap,
            to,
            start: self.time,
            before: mean,
            source: self.points.back().unwrap().source,
        });
        if to > self.cap {
            self.outcomes.up_tests += 1;
            self.reason = "fps-test-up";
        } else {
            self.attempted = true;
            self.heat_from = None; // a lower cap chosen on purpose
            self.outcomes.down_tests += 1;
            self.reason = "fps-test-down";
        }
        to
    }
    /// An unhelpful raise can be undone immediately. Restoring a cheaper
    /// test which lost smoothness must wait for the thermal controller.
    fn evaluate(&mut self, goal: f64) -> Option<u32> {
        let t = self.test?;
        if self.time - t.start > 60 || self.cap != t.to {
            self.cancel();
            return Some(self.cap);
        }
        let up = t.to > t.from;
        let need = if up { 6 } else { 4 };
        if self.points.len() < need || self.time - t.start < if up { 30 } else { 20 } {
            return Some(self.cap);
        }
        let a = t.before;
        let b = Mean::new(&self.points, 6);
        if !b.comparable(a) {
            if self.time - t.start >= 45 {
                self.cancel();
                if up {
                    self.forbid_up.insert(t.to, self.time + RETRY);
                    self.reason = "fps-test-inconclusive";
                    return Some(t.from);
                }
            }
            return Some(self.cap);
        }
        let rough = b.low < a.low * 0.95 || b.stalls > a.stalls;
        let lost = b.fps < a.fps.min(goal) * 0.97 || rough;
        let gained = b.fps >= a.fps * 1.015 || b.low >= a.low * 1.04 || (b.fps >= goal * 0.97 && a.fps < goal * 0.97);
        if up && (lost || !gained) {
            self.test = None;
            self.forbid_up.insert(t.to, self.time + RETRY);
            *self.outcomes.no_gain.entry(t.to).or_default() += 1;
            self.reason = "fps-no-gain";
            return Some(t.from);
        }
        if !up && lost {
            self.test = None;
            self.undo = Some(t.from);
            *self.outcomes.regression.entry(t.to).or_default() += 1;
            self.forbid_down.insert(t.to, self.time + RETRY);
            return None;
        }
        if self.time - t.start >= 30 {
            self.outcomes.kept += 1;
            self.test = None;
        }
        Some(self.cap)
    }
    fn known_lower(&self, ctx: &Context, goal: f64) -> bool {
        if ctx
            .limit
            .strip_prefix("Existing limit ")
            .and_then(|s| s.strip_suffix(" FPS kept"))
            .and_then(|s| s.parse::<f64>().ok())
            .is_some_and(|v| v + 0.5 < goal)
        {
            return true;
        }
        // Be conservative about a narrow horizontal band even before
        // collecting enough windows to display an advisory.
        let mut near = 0;
        let mid = Mean::new(&self.points, 12).fps;
        for v in self.points.iter().rev().take(12) {
            near += usize::from((v.fps - mid).abs() <= (mid * 0.01).max(0.6));
        }
        near >= 10 && mid <= goal * 0.94
    }
    pub fn guide(&mut self, ctx: &Context, learned: Option<u32>, current: u32, thermal: u32, floor: u32) -> u32 {
        self.reason = "fps-hold";
        let mode = ctx.prefs.mode();
        if mode == Mode::HeatOnly || current < floor {
            return thermal;
        }
        // Thermal control is the only source of upward permission.
        if thermal < current {
            self.reject_heat(current);
            self.cut_for_heat(current, RETRY);
            self.last_fast = Some(self.time);
            return thermal;
        }
        if self.urgent && current > floor && self.last_fast.is_none_or(|t| self.time - t >= 10) {
            self.last_fast = Some(self.time);
            self.reject_heat(current);
            self.cut_for_heat(current, BACK_SPIKE);
            self.reason = "fast-heat";
            return current.saturating_sub(100).max(floor);
        }
        // Lost focus, an interrupted counter or a new source invalidates
        // the comparison. Only undo our own raise if it is still applied.
        if let Some((from, to)) = self.unverified_raise.take() {
            if current == to && from >= floor {
                self.reason = "fps-test-inconclusive";
                self.forbid_up.insert(to, self.time.saturating_add(RETRY));
                return from;
            }
        }
        if ctx.mixed || ctx.omen == "Unconfirmed" || self.cap != current || self.points.is_empty() || self.urgent {
            return current;
        }
        let goal = ctx.prefs.target() as f64;
        let up = (current + 100).min(thermal).min(ctx.cpu.cap);
        let permitted = up > current && self.forbid_up.get(&up).is_none_or(|v| self.time >= *v);
        if let Some(next) = self.evaluate(goal) {
            return next;
        }
        let target = ctx.cpu.target_temp as f64;
        let last = self.points.back().unwrap();
        if let Some(old) = self.undo {
            // Undo a measured regression, never a heat cut. The minute
            // preceding the initial down-test already established headroom.
            if permitted && up == old && last.temp < target && !last.limited {
                self.undo = None;
                self.reason = "fps-restore";
                return up;
            }
            if last.temp >= target + 4. {
                self.undo = None;
            }
            return current;
        }
        let settled = |seconds: i64| self.points[0].sec <= self.time - seconds;
        let recent = Mean::new(&self.points, 6);
        let near = goal * 0.97;
        let stable = self
            .points
            .iter()
            .rev()
            .take_while(|v| v.sec >= self.time - 60)
            .all(|v| v.fps >= near && v.stalls == 0 && !v.limited);
        let down = current.saturating_sub(100).max(floor);
        let proved = learned.is_some_and(|v| v < current);
        let trial = match mode {
            Mode::Efficiency => settled(if last.temp > target { 60 } else { 120 }),
            Mode::Balanced => !self.attempted && self.points.len() >= 36,
            _ => false,
        };
        if !self.separate_trials
            && mode != Mode::Performance
            && down < current
            && settled(60)
            && stable
            && (proved || trial)
            && recent.lows >= 4
            && recent.low >= goal * 0.45
            && self.forbid_down.get(&down).is_none_or(|v| self.time >= *v)
        {
            return self.begin(down, recent);
        }
        if self.suppress_raise || !permitted || !settled(SETTLE) || self.plateau.is_some() || self.known_lower(ctx, goal) {
            return current;
        }
        let mut coldest = 125.0_f64;
        let mut hottest = 0.0_f64;
        for v in self.points.iter().rev().take_while(|v| v.sec >= self.time - SETTLE) {
            if v.temp >= target || v.limited {
                return current;
            }
            coldest = coldest.min(v.temp);
            hottest = hottest.max(v.temp);
        }
        if hottest - coldest > 6. {
            return current;
        }
        // In Balanced a missing counter never starts a probe. The caller
        // restricts thermal offers to the current cap without fresh timing.
        if mode == Mode::Balanced && self.points.iter().all(|p| p.low.is_none()) {
            return up;
        }
        let margin = match mode {
            Mode::Performance => 0.99,
            Mode::Balanced => 0.97,
            _ => 0.96,
        };
        let pressure = self
            .points
            .iter()
            .rev()
            .take(6)
            .filter(|p| p.fps < goal * margin && p.cpu_busy && p.load < 90.)
            .count();
        if recent.lows < 4 || recent.fps >= goal * margin || recent.load >= 90. || last.load >= 95. || pressure < 4 {
            return current;
        }
        self.begin(up, recent)
    }
}

/// Evidence of clipping, never proof of a particular program or a new goal.
/// Exclude saturated windows as sole evidence. Avoid rounding one noisy peak.
pub fn plateau(window: &VecDeque<(f64, bool)>, goal: u32) -> Option<u32> {
    if window.len() < 24 {
        return None;
    }
    let mut rates: Vec<_> = window.iter().map(|p| p.0).collect();
    rates.sort_unstable_by(f64::total_cmp);
    let centre = rates[rates.len() / 2].round();
    if !finite(centre, 24., goal as f64 * 0.94) {
        return None;
    }
    let width = (centre * 0.015).clamp(0.9, 2.);
    let p95 = rates[(rates.len() * 95).div_ceil(100) - 1];
    let mut peaks = 0;
    let mut spare = 0;
    for &(v, free) in window {
        if (v - centre).abs() <= width {
            peaks += 1;
            spare += free as usize;
        }
    }
    (p95 <= centre + width && peaks * 5 >= window.len() * 3 && spare >= 6).then_some(centre as u32)
}
