//! Historical decisions are keyed by the complete game context. The forecast
//! is evaluated on future measurements BEFORE updating its coefficients.
use super::{Impact, Load, Mode, Options, Priority, Tracker};
use crate::policy::{activity::Hitch, session_report::Report, tuning::Context};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ThermalFit {
    pub weights: [f64; 6],
    pub seen: u32,
    pub mae: f64,
    pub trend_mae: f64,
    pub false_alarm: f64,
    pub trend_false: f64,
}
impl ThermalFit {
    pub fn trusted(&self) -> bool {
        self.seen >= 60
            && self.mae < self.trend_mae * 0.9
            && self.mae <= 3.5
            && self.false_alarm <= self.trend_false
    }
}
#[derive(Clone, Debug)]
struct Future {
    at: i64,
    features: [f64; 6],
    forecast: f64,
    trend: f64,
}
#[derive(Clone, Debug, Default)]
pub struct Predictor {
    pub fit: ThermalFit,
    last: Option<Sample>,
    pending: VecDeque<Future>,
    pub current: Option<f64>,
}
impl Predictor {
    pub fn interrupt(&mut self) {
        self.last = None;
        self.current = None;
        self.pending.clear();
    }
    pub fn observe(&mut self, x: Sample, limit: f64) {
        if self
            .last
            .is_some_and(|a| a.cap != x.cap || !(2..=8).contains(&(x.at - a.at)))
        {
            self.interrupt();
        }
        let Some(old) = self.last.replace(x) else { return };
        let f = &mut self.fit;
        while self.pending.front().is_some_and(|p| p.at <= x.at + 2) {
            let p = self.pending.pop_front().unwrap();
            if x.at - p.at > 3 {
                continue;
            }
            let err = x.temp - p.forecast;
            f.seen = f.seen.saturating_add(1);
            let rate = 1. / (f.seen.min(120) as f64);
            f.mae += rate * (err.abs() - f.mae);
            f.trend_mae += rate * ((x.temp - p.trend).abs() - f.trend_mae);
            f.false_alarm += rate * (f64::from(p.forecast >= limit && x.temp < limit) - f.false_alarm);
            f.trend_false += rate * (f64::from(p.trend >= limit && x.temp < limit) - f.trend_false);
            let norm = 1. + p.features.iter().map(|v| v * v).sum::<f64>();
            for (w, z) in f.weights.iter_mut().zip(p.features) {
                *w = (*w + 0.12 * err.clamp(-12., 12.) * z / norm).clamp(-10., 10.);
            }
        }
        let rise = ((x.temp - old.temp) * 20. / (x.at - old.at) as f64).clamp(-6., 6.);
        let trend = x.temp + rise;
        let features = [
            1.,
            (x.temp - 75.) / 15.,
            x.watts / 40.,
            x.gpu_w / 100.,
            rise / 6.,
            x.load / 100.,
        ];
        let correction = features
            .iter()
            .zip(f.weights)
            .map(|(a, b)| a * b)
            .sum::<f64>()
            .clamp(-10., 10.);
        let forecast = (trend + correction).clamp(0., 125.);
        self.current = Some(forecast);
        self.pending.push_back(Future {
            at: x.at + 20,
            features,
            forecast,
            trend,
        });
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub at: i64,
    pub cap: u32,
    pub fps: f64,
    pub low: f64,
    pub load: f64,
    pub gpu_w: f64,
    pub watts: f64,
    pub temp: f64,
    pub slow_ms: f64,
    pub duration: u64,
    pub raw: bool,
    pub rtss: bool,
    pub cpu_busy: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Arm {
    pub n: u32,
    pub fps: f64,
    pub low: f64,
    pub gpu_w: f64,
    pub load: f64,
    pub temp: f64,
    pub watts: f64,
    pub reached: f64,
    pub slow_per_min: f64,
}
impl Arm {
    fn from(samples: &VecDeque<Sample>, goal: f64) -> Self {
        let mut out = Self::default();
        let mut duration = 0.;
        for p in samples {
            out.n += 1;
            out.fps += p.fps;
            out.low += p.low;
            out.load += p.load;
            out.gpu_w += p.gpu_w;
            out.watts += p.watts;
            out.temp += p.temp;
            out.reached += f64::from(p.fps >= goal * 0.97);
            out.slow_per_min += p.slow_ms;
            duration += p.duration as f64;
        }
        let n = out.n.max(1) as f64;
        for val in [
            &mut out.fps,
            &mut out.low,
            &mut out.gpu_w,
            &mut out.load,
            &mut out.temp,
            &mut out.watts,
            &mut out.reached,
        ] {
            *val /= n;
        }
        out.slow_per_min *= 60000. / duration.max(1.);
        out
    }
    fn similar(self, b: Self) -> bool {
        self.n >= 6 && b.n >= 6 && (self.load - b.load).abs() <= 8. && (self.gpu_w - b.gpu_w).abs() <= 8.
    }
    fn preserves(self, b: Self, goal: f64) -> bool {
        self.low >= b.low * 0.97
            && self.fps >= b.fps.min(goal) * 0.97
            && self.reached + 0.020001 >= b.reached
            && self.slow_per_min <= b.slow_per_min + 0.001
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Comparison {
    pub cap: u32,
    pub before: Arm,
    pub lower: Arm,
    pub after: Arm,
}
impl Comparison {
    pub fn qualifies(&self, goal: f64) -> bool {
        let (a, b, c) = (self.before, self.lower, self.after);
        a.similar(b)
            && b.similar(c)
            && a.similar(c)
            && b.preserves(a, goal)
            && b.preserves(c, goal)
            && b.fps >= goal * 0.97
            && (b.temp + 1. <= (a.temp + c.temp) / 2. || b.watts + 0.75 <= (a.watts + c.watts) / 2.)
            && b.temp <= (a.temp + c.temp) / 2. + 0.5
            && b.watts <= (a.watts + c.watts) / 2. + 0.5
    }
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Study {
    pub version: u8,
    pub mode: Mode,
    pub priority: Priority,
    pub impact: Impact,
    pub fit: ThermalFit,
    pub prediction: Option<f64>,
    pub trials: Vec<Comparison>,
    pub incomplete: u32,
    pub failed: Vec<u32>,
    pub decisions: u32,
    pub applied: u32,
    pub budget_cpu: Option<f64>,
    pub private_mb: Option<f64>,
    pub proposed_start: Option<u32>,
}
pub fn prior(reports: &[Report], game: &str, ctx: &Context, priority: Priority) -> (ThermalFit, Option<u32>) {
    let mut last = None;
    let mut map = BTreeMap::<u32, (u32, u32, bool)>::new();
    if ctx.mixed || ctx.driver.is_empty() || ctx.driver == "Driver unknown" || ctx.omen == "Unconfirmed" {
        return (Default::default(), None);
    }
    for r in reports.iter().rev().filter(|r| r.game == game).take(16) {
        let Some(a) = r
            .insights
            .as_ref()
            .filter(|a| a.context.matches(ctx) && !a.disagreement() && !a.excess() && a.possible_limit.is_none())
        else {
            continue;
        };
        let Some(v) = a.center.as_ref().filter(|v| v.version == 1 && v.priority == priority) else {
            continue;
        };
        if v.fit.seen > 0 {
            last.get_or_insert_with(|| v.fit.clone());
        }
        if v.mode != Mode::Managed || ctx.prefs.monitor_only || ctx.prefs.generation > 1 || ctx.cpu.epp_assist != 0 {
            continue;
        }
        let mut seen = std::collections::BTreeSet::new();
        for t in &v.trials {
            let e = map.entry(t.cap).or_default();
            if t.qualifies(ctx.prefs.target() as f64) {
                e.0 += 1;
                e.1 += u32::from(seen.insert(t.cap));
            } else {
                e.2 = true;
            }
        }
        for cap in v.failed.iter().copied().chain(
            a.trials
                .iter()
                .filter(|t| t.throttled > 0 || t.bursts > 0)
                .map(|t| t.cap),
        ) {
            map.entry(cap).or_default().2 = true;
        }
    }
    let mut best = ctx.cpu.cap;
    while best >= ctx.cpu.floor.saturating_add(100) {
        if !map
            .get(&(best - 100))
            .is_some_and(|&(k, n, bad)| k >= 3 && n >= 2 && !bad)
        {
            break;
        }
        best -= 100;
    }
    (last.unwrap_or_default(), (best < ctx.cpu.cap).then_some(best))
}
#[derive(Clone, Debug)]
struct Trial {
    from: u32,
    at: i64,
    before: Arm,
    lower: Option<Arm>,
    raw: bool,
    rtss: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Lab {
    pub options: Options,
    pub tracker: Tracker,
    pub predictor: Predictor,
    pub summary: Study,
    pub load: Load,
    pub eligible: bool,
    pub proposed: u32,
    pub why: &'static str,
    points: VecDeque<Sample>,
    trial: Option<Trial>,
    since: i64,
    next_at: i64,
    undo: Option<u32>,
}
impl Lab {
    pub fn new(options: Options, fit: ThermalFit, start: Option<u32>) -> Self {
        Self {
            options,
            predictor: Predictor {
                fit,
                ..Default::default()
            },
            summary: Study {
                version: 1,
                mode: options.mode,
                priority: options.priority,
                proposed_start: start,
                ..Default::default()
            },
            why: "Collecting evidence",
            ..Default::default()
        }
    }
    pub fn reset(&mut self) {
        self.eligible = false;
        self.points.clear();
        self.predictor.interrupt();
        self.since = 0;
        if let Some(t) = self.trial.take() {
            self.summary.incomplete += 1;
            self.next_at = t.at + 300;
            if t.lower.is_none() {
                self.undo = Some(t.from);
            }
        }
        self.why = "Insufficient data";
    }
    pub fn sample(&mut self, x: Sample, target: f64, goal: f64) {
        if ![x.temp, x.watts, x.gpu_w, x.load, x.low, x.fps, x.slow_ms]
            .into_iter()
            .all(f64::is_finite)
            || x.low <= 0.
            || x.fps <= 0.
            || x.slow_ms < 0.
            || (x.raw && !(2000..=8000).contains(&x.duration))
        {
            self.reset();
            return;
        }
        if self.points.back().is_some_and(|p| {
            p.raw != x.raw || p.rtss != x.rtss || !(2..=if p.cap == x.cap { 8 } else { 16 }).contains(&(x.at - p.at))
        }) {
            self.reset();
        }
        if self.points.back().is_none_or(|p| p.cap != x.cap) {
            self.points.clear();
            self.since = x.at;
        }
        self.eligible = true;
        self.predictor.observe(x, (target + 5.).min(87.));
        self.points.push_back(x);
        if self.points.len() > 12 {
            self.points.pop_front();
        }
        self.why = if self.risk(target) {
            "Forecast heat risk"
        } else if x.at - self.since < 60 {
            "Waiting for stable play"
        } else if x.fps >= goal * 0.97 {
            "Goal met"
        } else if x.load >= 90. {
            "GPU busy"
        } else {
            "Checking CPU demand"
        };
        self.proposed = if self.risk(target) {
            x.cap.saturating_sub(100)
        } else {
            x.cap
        };
    }
    pub fn risk(&self, target: f64) -> bool {
        self.predictor.fit.trusted() && self.predictor.current.is_some_and(|v| v >= (target + 5.).min(87.))
    }
    /// The legacy thermal governor is always evaluated first. A trial never
    /// overrides a cut or restores above a permitted upward step.
    pub fn choose(&mut self, current: u32, thermal: u32, original: u32, ctx: &Context) -> u32 {
        let managed = self.options.managed();
        let output = |requested| if managed { requested } else { original };
        let goal = ctx.prefs.target() as f64;
        let target = ctx.cpu.target_temp as f64;
        self.proposed = current;
        if thermal < current || original < current {
            self.reset();
            self.undo = None;
            self.why = "Thermal or trial rollback";
            self.proposed = original;
            return original;
        }
        if !self.eligible || self.points.is_empty() {
            self.why = if self.load.external() {
                "External workload"
            } else {
                "Insufficient data"
            };
            return output(current);
        }
        let x = *self.points.back().unwrap();
        let risk = self.risk(target);
        let cool = x.temp < target;
        if let Some(n) = self.undo {
            if n != current + 100 || n > ctx.cpu.cap {
                self.undo = None;
            } else if thermal >= n && cool {
                self.undo = None;
                self.proposed = n;
                self.why = "Restore trial baseline";
                return output(n);
            } else {
                self.why = "Waiting for thermal clearance";
                return output(current);
            }
        }
        if let Some(t) = self.trial.clone() {
            let expected = if t.lower.is_some() { t.from } else { t.from - 100 };
            if current != expected || x.at - t.at > 105 || x.raw != t.raw || x.rtss != t.rtss {
                self.reset();
                self.why = "Trial interrupted";
                return output(current);
            }
            self.why = if t.lower.is_some() {
                "Checking baseline again"
            } else {
                "Testing lower cap"
            };
            let window = Arm::from(&self.points, goal);
            if window.n >= 6 && x.at - self.since >= 25 {
                if let Some(b) = t.lower {
                    let result = Comparison {
                        cap: t.from - 100,
                        before: t.before,
                        lower: b,
                        after: window,
                    };
                    if window.similar(b) && window.similar(t.before) && b.similar(t.before) {
                        if !result.qualifies(goal) {
                            self.summary.failed.push(result.cap);
                        }
                        self.summary.trials.push(result);
                        self.why = "Comparison recorded";
                    } else {
                        self.summary.incomplete += 1;
                        self.why = "Workload changed";
                    }
                    self.trial = None;
                    self.next_at = x.at + 300;
                } else if thermal >= t.from && cool {
                    if t.before.similar(window) && !window.preserves(t.before, goal) {
                        self.summary.failed.push(current);
                    }
                    self.trial = Some(Trial {
                        lower: Some(window),
                        ..t
                    });
                    self.proposed = t.from;
                    self.why = "Restore trial baseline";
                    return output(t.from);
                }
            }
            if self.trial.as_ref().is_some_and(|v| v.lower.is_none())
                && self.points.len() >= 2
                && (x.fps < goal * 0.90 || x.low < t.before.low * 0.80 || x.slow_ms >= 100.)
            {
                if t.before.similar(window) {
                    self.summary.failed.push(current);
                }
                self.reset();
                self.why = "Trial interrupted";
                if thermal >= t.from && cool {
                    self.undo = None;
                    self.proposed = t.from;
                    return output(t.from);
                }
            }
            return output(current);
        }
        let settled = x.at - self.since >= 60 && self.points.len() >= 10;
        let stable = settled
            && self
                .points
                .iter()
                .all(|v| v.fps >= goal * 0.97 && v.slow_ms == 0. && v.temp < target && v.low >= goal * 0.55);
        if stable
            && x.raw
            && !ctx.prefs.monitor_only
            && ctx.prefs.generation <= 1
            && ctx.cpu.epp_assist == 0
            && !ctx.prefs.polls_only
            && x.at >= self.next_at
            && !risk
            && current >= ctx.cpu.floor + 100
            && self.options.priority != Priority::Game
            && self.summary.trials.len() < 6
            && !self.summary.failed.contains(&(current - 100))
            && matches!(
                ctx.prefs.mode(),
                crate::policy::governor::Mode::Balanced | crate::policy::governor::Mode::Efficiency
            )
        {
            self.proposed = current - 100;
            self.why = "Test a 100 MHz saving";
            if managed {
                self.trial = Some(Trial {
                    from: current,
                    at: x.at,
                    before: Arm::from(&self.points, goal),
                    lower: None,
                    raw: x.raw,
                    rtss: x.rtss,
                });
            }
            return output(current - 100);
        }
        // The forecast is advisory until its impact on smoothness can be
        // demonstrated separately. It can defer optional experiments only.
        if risk {
            self.why = "Forecast heat risk";
            return original;
        }
        self.proposed = original;
        if original > current {
            self.why = "Measured CPU demand";
        }
        original
    }
    pub fn in_trial(&self) -> bool {
        self.trial.is_some() || self.undo.is_some()
    }
    pub fn finish(&self, events: &[Hitch], omitted: u64) -> Study {
        let mut v = self.summary.clone();
        v.fit = self.predictor.fit.clone();
        v.prediction = self.predictor.current;
        v.impact = self.tracker.finish(events, omitted);
        v.incomplete += u32::from(self.trial.is_some());
        v
    }
}
