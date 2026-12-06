//! The adaptive thermal engine (adaptive_policy.go, 11.6.0 – 11.10.0).
//!
//! Calibrated on this laptop's HWiNFO logs: package temperature reacts to a power change
//! within about 10 s, but single readings scatter about ±5 °C around the trend, and thermal
//! throttling appears from about 81 °C and becomes likely above 90 °C. So the controller
//! regulates a 20-second average instead of single readings, and counts how often throttling
//! is reported instead of reacting to every flag. Cuts are fast and sized to the error;
//! recovery is slow.

use super::sample::{finite, SensorSample};
use super::{Ms, SECOND};
use std::collections::BTreeMap;

pub const CTL_FILTER_TAU: f64 = 20.0; // s, temperature average
pub const CTL_DUTY_TAU: f64 = 60.0; // s, throttling-frequency average
pub const CTL_DUTY_ALLOW: f64 = 0.10; // throttling tolerated in 10% of readings
pub const CTL_DUTY_WEIGHT: f64 = 20.0; // °C of extra error per 1.0 of throttling above the allowance
pub const CTL_DEAD_DOWN: f64 = 1.5; // °C above target before cutting
pub const CTL_DEAD_UP: f64 = 2.5; // °C below target before raising
pub const CTL_STEP_GAIN: f64 = 2.0; // °C of error per 100 MHz cut (cuts of 100 to 300 MHz)
pub const CTL_MAX_STEPS: i64 = 3;
pub const CTL_SPIKE_TEMP: f64 = 98.0;
pub const CTL_GAP_RESET: i64 = 20; // s without fresh data restarts the averages
pub const CTL_MIN_SAMPLES: u32 = 3;
/// MHz below the ceiling at which EPP assist reaches its maximum.
pub const CTL_EPP_SPAN: f64 = 400.0;
pub const CTL_DWELL_DOWN: Ms = 10 * SECOND;
pub const CTL_DWELL_UP: Ms = 30 * SECOND;
pub const CTL_SPIKE_HOLD: Ms = 60 * SECOND;

// Speed recovery (11.10.0), from the first sessions on this laptop: with a 78 °C target the
// cap fell to the 2.8 GHz floor and the 20-second average still stayed near 80 °C with no
// throttling, so the last cuts cost speed without reaching the target. After two minutes at
// the floor in that state, the engine holds the best average reached there plus a small
// margin instead, giving back speed in 100 MHz steps every two minutes. Sustained throttling
// (10% of readings), a 98 °C spike, or the target coming back within reach ends it.
pub const CTL_RECOVER_SETTLE: Ms = 30 * SECOND; // after reaching the floor, before measuring it
pub const CTL_RECOVER_AFTER: Ms = 120 * SECOND; // measured at the floor
pub const CTL_RECOVER_STEP: Ms = 120 * SECOND; // two slow time constants per step
pub const CTL_RECOVER_CUT: Ms = 30 * SECOND;
pub const CTL_SLOW_TAU: f64 = 60.0; // s
pub const CTL_RECOVER_MARGIN: f64 = 1.5; // °C above the best average at the floor
pub const CTL_RECOVER_DUTY_IN: f64 = 0.05; // throttled share at the floor that still allows recovery
pub const CTL_RECOVER_DUTY_OUT: f64 = 0.10; // sustained throttling share that ends it

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlConfig {
    pub target: f64,
    pub upper: u32,
    pub floor: u32,
}

/// One step, explained for the status line and the event log.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ControlDecision {
    pub cap: u32,
    /// "", "hot", "throttling", "spike", "cool", "recovery-start", "recover-speed", "recovery-hot".
    pub reason: &'static str,
    pub filtered: f64,
    pub duty: f64,
    pub error: f64,
    pub fresh: bool,
    /// Speed recovery: the target is out of reach and nothing throttles.
    pub recovering: bool,
    /// Best average reached at the minimum cap (speed recovery reference).
    pub best: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ThermalController {
    last_poll: i64,
    ema: f64,
    duty: f64,
    /// Fresh samples since the averages (re)started.
    samples: u32,
    last_down: Option<Ms>,
    last_change: Option<Ms>,
    last_spike: Option<Ms>,
    floor_since: Option<Ms>,
    floor_sum: f64,
    floor_n: u32,
    floor_thr: u32,
    recovering: bool,
    best: f64,
    /// 60-second average: recovery is a slow trade, decided on a calm signal.
    slow: f64,
    /// Speed recovery switched off (Go's ctlRecovery = false; tests only).
    pub recovery_off: bool,
}

fn since(t: Option<Ms>, now: Ms, d: Ms) -> bool {
    t.is_none_or(|t| now - t >= d)
}

impl ThermalController {
    /// Consumes one sample taken at `now` (Unix ms) and returns the cap to apply. It never
    /// raises the cap on stale, duplicate or missing data and never leaves [floor, upper].
    pub fn step(&mut self, now: Ms, s: &SensorSample, cur: u32, cfg: &ControlConfig) -> ControlDecision {
        let mut d = ControlDecision { cap: cur, filtered: self.ema, duty: self.duty, ..Default::default() };
        let unix = now.div_euclid(1000);
        if !finite(s.temp, 0.0, 125.0) || s.poll <= self.last_poll || unix - s.poll > 15 || s.poll > unix + 2 {
            return d;
        }
        let gap = s.poll - self.last_poll;
        self.last_poll = s.poll;
        let thr = if s.throttle { 1.0 } else { 0.0 };
        if self.samples == 0 || gap > CTL_GAP_RESET {
            self.ema = s.temp;
            self.slow = s.temp;
            self.duty = thr * CTL_DUTY_ALLOW;
            self.samples = 0;
        } else {
            let dt = gap as f64;
            self.ema += (1.0 - (-dt / CTL_FILTER_TAU).exp()) * (s.temp - self.ema);
            self.slow += (1.0 - (-dt / CTL_SLOW_TAU).exp()) * (s.temp - self.slow);
            self.duty += (1.0 - (-dt / CTL_DUTY_TAU).exp()) * (thr - self.duty);
        }
        self.samples += 1;
        let excess = (self.duty - CTL_DUTY_ALLOW).max(0.0) * CTL_DUTY_WEIGHT;
        let e = self.ema - cfg.target + excess;
        d.filtered = self.ema;
        d.duty = self.duty;
        d.error = e;
        d.fresh = true;
        // One reading is noise: decide only once the average holds three fresh samples.
        if self.samples < CTL_MIN_SAMPLES || cur < cfg.floor || cur > cfg.upper {
            return d;
        }
        let spike = s.temp >= CTL_SPIKE_TEMP && self.ema >= cfg.target - 1.0;
        if spike {
            self.last_spike = Some(now);
        }
        // The target is back within reach only when the calm 60-second average says so.
        if self.recovering && (spike || self.duty >= CTL_RECOVER_DUTY_OUT || self.slow < cfg.target - CTL_DEAD_UP || self.recovery_off) {
            self.recovering = false;
            self.floor_since = None;
        }
        // Floor measurement: settle 30 s at the floor, then two minutes. If that average is
        // above the target with throttling in at most 5% of the readings, the floor does not
        // buy the target: recovery starts from it, or, when already recovering, takes it as the
        // new reference, so the reference follows heat soak and room temperature.
        if !self.recovery_off && cur == cfg.floor && cfg.floor < cfg.upper && self.duty < CTL_RECOVER_DUTY_OUT {
            if self.floor_since.is_none() {
                self.floor_since = Some(now);
                self.floor_sum = 0.0;
                self.floor_n = 0;
                self.floor_thr = 0;
            }
            let at_floor = now - self.floor_since.unwrap();
            if at_floor >= CTL_RECOVER_SETTLE {
                self.floor_sum += self.slow;
                self.floor_n += 1;
                if s.throttle {
                    self.floor_thr += 1;
                }
            }
            if at_floor >= CTL_RECOVER_SETTLE + CTL_RECOVER_AFTER && self.floor_n >= 12 {
                let mean = self.floor_sum / self.floor_n as f64;
                let share = self.floor_thr as f64 / self.floor_n as f64;
                self.floor_since = None;
                if mean > cfg.target + 0.5 && share <= CTL_RECOVER_DUTY_IN && !self.recovering {
                    self.recovering = true;
                    self.best = mean;
                    self.last_change = Some(now); // the first raise waits a full step
                    d.recovering = true;
                    d.best = self.best;
                    d.reason = "recovery-start";
                    return d;
                } else if mean > cfg.target + 0.5 && share <= CTL_RECOVER_DUTY_IN {
                    self.best = mean;
                } else {
                    self.recovering = false; // the floor reaches the target now, or throttles
                }
            }
        } else if cur != cfg.floor || self.duty >= CTL_RECOVER_DUTY_OUT {
            self.floor_since = None;
        }
        if self.recovering {
            d.recovering = true;
            d.best = self.best;
            let allowed = self.best + CTL_RECOVER_MARGIN;
            if self.slow > allowed + 1.0 && cur > cfg.floor && since(self.last_down, now, CTL_RECOVER_CUT) {
                d.cap = cur - 100;
                d.reason = "recovery-hot";
                self.last_down = Some(now);
                self.last_change = Some(now);
            } else if self.slow < allowed - 0.5
                && cur < cfg.upper
                && since(self.last_change, now, CTL_RECOVER_STEP)
                && since(self.last_spike, now, CTL_SPIKE_HOLD)
            {
                d.cap = cur + 100;
                d.reason = "recover-speed";
                self.last_change = Some(now);
            }
            return d;
        }
        if (e > CTL_DEAD_DOWN || spike) && cur > cfg.floor && (spike || since(self.last_down, now, CTL_DWELL_DOWN)) {
            let mut steps = ((e.max(0.0) / CTL_STEP_GAIN).round() as i64).clamp(1, CTL_MAX_STEPS);
            d.reason = if excess > self.ema - cfg.target { "throttling" } else { "hot" };
            if spike {
                steps = steps.clamp(2, CTL_MAX_STEPS);
                d.reason = "spike";
            }
            let cut = (100 * steps as u32).min(cur - cfg.floor);
            d.cap = cur - cut;
            self.last_down = Some(now);
            self.last_change = Some(now);
            return d;
        }
        if e < -CTL_DEAD_UP
            && self.duty < CTL_DUTY_ALLOW / 2.0
            && cur < cfg.upper
            && since(self.last_change, now, CTL_DWELL_UP)
            && since(self.last_spike, now, CTL_SPIKE_HOLD)
        {
            d.cap = (cur + 100).min(cfg.upper);
            d.reason = "cool";
            self.last_change = Some(now);
        }
        d
    }
}

/// Raises an EPP value from its base toward `top` while the cap is below the ceiling (fully at
/// 400 MHz below) and returns it to the base as the cap recovers, so both levers move together
/// and the feedback loop absorbs EPP's unknown strength.
pub fn coupled_epp(base: u32, top: u32, upper: u32, cap: u32) -> u32 {
    if top <= base || cap >= upper {
        return base;
    }
    let frac = ((upper - cap) as f64 / CTL_EPP_SPAN).min(1.0);
    base + ((top - base) as f64 * frac).round() as u32
}

/// A separate class cap tracks the same absolute reduction, never below its own ceiling/floor.
pub fn secondary_cap(upper: u32, secondary_upper: u32, floor: u32, current: u32) -> u32 {
    if secondary_upper == 0 || current > upper {
        return secondary_upper;
    }
    let reduction = upper - current;
    let low = floor.min(secondary_upper);
    if reduction >= secondary_upper - low {
        low
    } else {
        secondary_upper - reduction
    }
}

pub const SOURCE_HWINFO: &str = "HWiNFO";
pub const SOURCE_WINDOWS: &str = "Windows";

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CapFps {
    pub n: usize,
    pub sum: f64,
}

/// One adaptive session summarized for events.log, so sessions and settings can be compared:
/// temperatures, throttling, the caps used and, when HWiNFO's PresentMon group follows the
/// game itself, the FPS reached at each cap.
#[derive(Debug, Clone)]
pub struct SessionStats {
    pub n: usize,
    pub throttle: usize,
    pub power_n: usize,
    pub at_floor: usize,
    pub sum: f64,
    pub max: f64,
    pub watts: f64,
    pub cap_sum: f64,
    pub epp_sum: f64,
    pub cap_min: u32,
    pub hist: [usize; 126],
    pub last: i64,
    pub fps_n: usize,
    pub fps_seen: usize,
    pub fps_sum: f64,
    pub fps_game: String,
    pub by_cap: BTreeMap<u32, CapFps>,
    pub sources: BTreeMap<String, usize>,
    /// 5-second readings with no temperature source, and why (most recently).
    pub waits: usize,
    pub last_wait: String,
    /// Readings in speed recovery, and its latest reference.
    pub rec_n: usize,
    pub best: f64,
}

impl Default for SessionStats {
    fn default() -> Self {
        SessionStats {
            n: 0,
            throttle: 0,
            power_n: 0,
            at_floor: 0,
            sum: 0.0,
            max: 0.0,
            watts: 0.0,
            cap_sum: 0.0,
            epp_sum: 0.0,
            cap_min: 0,
            hist: [0; 126],
            last: 0,
            fps_n: 0,
            fps_seen: 0,
            fps_sum: 0.0,
            fps_game: String::new(),
            by_cap: BTreeMap::new(),
            sources: BTreeMap::new(),
            waits: 0,
            last_wait: String::new(),
            rec_n: 0,
            best: 0.0,
        }
    }
}

impl SessionStats {
    /// One reading in speed recovery and its reference.
    pub fn recovery(&mut self, best: f64) {
        self.rec_n += 1;
        self.best = best;
    }

    /// One reading without a temperature source, and why.
    pub fn wait(&mut self, reason: &str) {
        self.waits += 1;
        self.last_wait = reason.to_string();
    }

    pub fn add(&mut self, x: &SensorSample, cap: u32, floor: u32, epp: u32, game: &str, source: &str) {
        if x.poll <= self.last || !finite(x.temp, 0.0, 125.0) {
            return;
        }
        self.last = x.poll;
        self.n += 1;
        *self.sources.entry(source.to_string()).or_default() += 1;
        self.sum += x.temp;
        if x.temp > self.max {
            self.max = x.temp;
        }
        self.hist[(x.temp.round() as i64).clamp(0, 125) as usize] += 1;
        if x.throttle {
            self.throttle += 1;
        }
        if finite(x.watts, 0.0, 200.0) {
            self.power_n += 1;
            self.watts += x.watts;
        }
        self.cap_sum += cap as f64;
        self.epp_sum += epp as f64;
        if self.cap_min == 0 || cap < self.cap_min {
            self.cap_min = cap;
        }
        if cap <= floor {
            self.at_floor += 1;
        }
        if !finite(x.fps, 0.0, 1000.0) {
            return;
        }
        self.fps_seen += 1;
        if game.is_empty() || !x.fps_group.contains(&format!("[{game}]")) {
            return;
        }
        self.fps_game = game.to_string();
        self.fps_n += 1;
        self.fps_sum += x.fps;
        let c = self.by_cap.entry(cap).or_default();
        c.n += 1;
        c.sum += x.fps;
    }

    pub fn percentile(&self, p: f64) -> usize {
        let want = (p * self.n as f64).ceil() as usize;
        let mut seen = 0;
        for (t, &c) in self.hist.iter().enumerate() {
            seen += c;
            if seen >= want && c > 0 {
                return t;
            }
        }
        0
    }

    pub fn summary(&self, epp_assist: bool) -> String {
        if self.n == 0 {
            if !self.last_wait.is_empty() {
                return format!("no temperature data during the session, so the fixed cap stayed applied: {}", self.last_wait);
            }
            return "no fresh samples".into();
        }
        let w = if self.power_n > 0 { format!("{:.1} W", self.watts / self.power_n as f64) } else { "n/a".into() };
        let n = self.n as f64;
        let mut out = format!(
            "{} samples | CPU mean {:.1} C, p95 {} C, max {:.0} C | throttling in {:.0}% of samples ({}) | package {} | cap mean {:.2} GHz, min {:.1} GHz, at floor {:.0}%",
            self.n,
            self.sum / n,
            self.percentile(0.95),
            self.max,
            100.0 * self.throttle as f64 / n,
            self.throttle,
            w,
            self.cap_sum / n / 1000.0,
            self.cap_min as f64 / 1000.0,
            100.0 * self.at_floor as f64 / n
        );
        if self.waits > 0 {
            out += &format!(" | no temperature data in {:.0}% of the session ({})", 100.0 * self.waits as f64 / (self.waits + self.n) as f64, self.last_wait);
        }
        if self.rec_n > 0 {
            out += &format!(
                " | speed recovery in {:.0}% of the session: the target was out of reach (best {:.1} C at the minimum cap); a target of {:.0} C matches what this laptop reaches",
                100.0 * self.rec_n as f64 / n,
                self.best,
                self.best.ceil()
            );
        }
        if epp_assist {
            out += &format!(" | EPP mean {:.0}", self.epp_sum / n);
        }
        for (i, (k, v)) in self.sources.iter().enumerate() {
            let sep = if i == 0 { " | source " } else { ", " };
            out += &format!("{sep}{k} {:.0}%", 100.0 * *v as f64 / n);
        }
        if self.fps_n > 0 {
            let mut caps: Vec<u32> = self.by_cap.iter().filter(|(_, c)| c.n >= 6).map(|(&cap, _)| cap).collect();
            caps.sort_by(|a, b| b.cmp(a));
            caps.truncate(8);
            out += &format!(" | FPS ({}) mean {:.1} in {} samples", self.fps_game, self.fps_sum / self.fps_n as f64, self.fps_n);
            for (i, c) in caps.iter().enumerate() {
                let sep = if i == 0 { "; by cap: " } else { ", " };
                let b = self.by_cap[c];
                out += &format!("{sep}{:.1} GHz {:.1} (n={})", *c as f64 / 1000.0, b.sum / b.n as f64, b.n);
            }
        } else if self.fps_seen > 0 {
            out += " | FPS not attributed: HWiNFO's PresentMon group did not follow the game";
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::policy::auto_profile::{default_auto_profile, new_auto_session, AutoProfileConfig, AutoProfileSession};
    use crate::policy::gorand::GoRand;

    pub const T0: Ms = 1_800_000_000_000;

    /// Drives the controller with one reading every 5 s (poll = tick time); returns the cap
    /// after each tick.
    fn feed(c: &mut ThermalController, cfg: &ControlConfig, mut cap: u32, start: i64, temps: &[f64], throttle: &[bool]) -> (u32, Vec<ControlDecision>) {
        let mut out = Vec::new();
        for (i, &temp) in temps.iter().enumerate() {
            let now = T0 + (start + 5 * i as i64) * SECOND;
            let th = !throttle.is_empty() && throttle[i % throttle.len()];
            let d = c.step(now, &SensorSample { poll: now / 1000, temp, throttle: th, ..Default::default() }, cap, cfg);
            cap = d.cap;
            out.push(d);
        }
        (cap, out)
    }

    fn repeat(v: f64, n: usize) -> Vec<f64> {
        vec![v; n]
    }

    fn cfg(target: f64, upper: u32, floor: u32) -> ControlConfig {
        ControlConfig { target, upper, floor }
    }

    #[test]
    fn controller_waits_for_average() {
        let mut c = ThermalController::default();
        assert_eq!(feed(&mut c, &cfg(80.0, 3800, 2800), 3800, 0, &[99.0, 99.0], &[]).0, 3800, "acted on fewer than three readings");
    }

    #[test]
    fn controller_ignores_noise_around_target() {
        let mut c = ThermalController::default();
        // ±5 °C scatter around 80 °C for five minutes: the average stays inside the deadband.
        let temps: Vec<f64> = (0..60).map(|i| 80.0 + 5.0 * (i as f64 * 2.1).sin()).collect();
        assert_eq!(feed(&mut c, &cfg(80.0, 3800, 2800), 3800, 0, &temps, &[]).0, 3800, "reacted to noise");
    }

    #[test]
    fn controller_cuts_in_proportion() {
        for (temp, cut) in [(82.0, 100), (83.0, 200), (84.5, 200), (92.0, 300)] {
            let mut ctl = ThermalController::default();
            let (_, ds) = feed(&mut ctl, &cfg(80.0, 3800, 2800), 3800, 0, &repeat(temp, 3), &[]);
            assert_eq!(3800 - ds[2].cap, cut, "{temp} °C");
        }
    }

    #[test]
    fn controller_dwell_and_floor() {
        let mut c = ThermalController::default();
        let (cap, ds) = feed(&mut c, &cfg(80.0, 3800, 3000), 3800, 0, &repeat(95.0, 12), &[]);
        let cuts = (1..ds.len()).filter(|&i| ds[i].cap < ds[i - 1].cap).count();
        // 3 x 300 MHz would overshoot: the last cut stops at the floor; cuts are >= 10 s apart.
        assert!(cap == 3000 && cuts <= 3 && ds[2].cap == 3500 && ds[3].cap == 3500 && ds[4].cap == 3200, "{cap} {cuts} {} {} {}", ds[2].cap, ds[3].cap, ds[4].cap);
    }

    #[test]
    fn controller_recovers_slowly() {
        let mut c = ThermalController::default();
        let cf = cfg(80.0, 3800, 2800);
        let (cap, _) = feed(&mut c, &cf, 3800, 0, &repeat(92.0, 6), &[]);
        assert!(cap < 3800, "no cut");
        let low = cap;
        // Cool for two minutes: +100 MHz at most every 30 s.
        let (cap, ds) = feed(&mut c, &cf, cap, 30, &repeat(70.0, 24), &[]);
        let mut raises = 0;
        for (i, d) in ds.iter().enumerate() {
            let prev = if i > 0 { ds[i - 1].cap } else { low };
            if d.cap > prev {
                raises += 1;
                assert!(d.cap - prev == 100 && d.reason == "cool", "raise must be 100 MHz: {prev} -> {}", d.cap);
            }
        }
        assert!((3..=4).contains(&raises) && cap <= low + 400, "{raises} {low} {cap}");
    }

    #[test]
    fn controller_throttling_pushes_down() {
        let cf = cfg(85.0, 3800, 2800);
        let mut c = ThermalController::default();
        // Average at the target, but throttling reported in every reading.
        let (cap, ds) = feed(&mut c, &cf, 3800, 0, &repeat(85.0, 24), &[true]);
        assert!(cap < 3800, "ignored constant throttling");
        for d in &ds {
            assert!(!(d.cap < 3800 && !d.reason.is_empty() && d.reason != "throttling"), "reason {}", d.reason);
        }
        // Occasional throttling (1 in 20 readings) at the same temperature is tolerated.
        let mut calm = ThermalController::default();
        let mut pattern = vec![true];
        pattern.extend([false; 19]);
        assert_eq!(feed(&mut calm, &cf, 3800, 0, &repeat(85.0, 60), &pattern).0, 3800, "over-reacted to rare throttling");
    }

    #[test]
    fn controller_spike() {
        let cf = cfg(80.0, 3800, 2800);
        let mut c = ThermalController::default();
        let (cap, _) = feed(&mut c, &cf, 3800, 0, &[80.0, 80.0, 80.0, 81.0], &[]);
        assert_eq!(cap, 3800);
        // A 99 °C reading while the average sits at the target: at least 200 MHz at once.
        let (cap, ds) = feed(&mut c, &cf, cap, 20, &[99.0], &[]);
        assert!(cap <= 3600 && ds[0].reason == "spike", "{cap} {}", ds[0].reason);
        // No raise for 60 s after a spike, even when it is cool.
        assert_eq!(feed(&mut c, &cf, cap, 25, &repeat(70.0, 10), &[]).0, cap, "raised within 60 s of a spike");
        // An isolated spike on a cool system does not cut.
        let mut cool = ThermalController::default();
        assert_eq!(feed(&mut cool, &cf, 3800, 0, &[65.0, 65.0, 65.0, 99.0], &[]).0, 3800, "cut on an isolated spike");
    }

    #[test]
    fn controller_stale_and_bounds() {
        let cf = cfg(80.0, 3800, 2800);
        let mut c = ThermalController::default();
        for i in 0..5 {
            // the same poll time repeated: one fresh sample only
            let d = c.step(T0 + 5 * i * SECOND, &SensorSample { poll: T0 / 1000, temp: 99.0, ..Default::default() }, 3800, &cf);
            assert_eq!(d.cap, 3800, "acted on a duplicate");
        }
        let mut old = ThermalController::default();
        let d = old.step(T0, &SensorSample { poll: T0 / 1000 - 20, temp: 99.0, ..Default::default() }, 3800, &cf);
        assert!(!d.fresh && d.cap == 3800, "acted on stale data");
        let mut nan = ThermalController::default();
        assert!(!feed(&mut nan, &cf, 3800, 0, &[f64::NAN; 4], &[]).1[3].fresh, "accepted NaN");
        let mut out = ThermalController::default();
        assert_eq!(feed(&mut out, &cf, 4200, 0, &repeat(99.0, 6), &[]).0, 4200, "moved a cap outside its bounds");
    }

    #[test]
    fn coupled_epp_cases() {
        for (base, top, cap, want) in [(33, 65, 3800, 33), (33, 65, 3700, 41), (33, 65, 3600, 49), (33, 65, 3400, 65), (33, 65, 2800, 65), (70, 65, 3000, 70)] {
            assert_eq!(coupled_epp(base, top, 3800, cap), want, "{base} {top} {cap}");
        }
    }

    #[test]
    fn separate_class_policies() {
        let c = AutoProfileConfig { cap: 3500, class1_cap: 3300, class1_epp: 65, adaptive: true, target_temp: 85, floor: 3000, ..default_auto_profile() };
        let b = [0, 0, 2, 20, 30];
        let s = new_auto_session(&c, b);
        assert!(c.valid() && s.valid() && s.target == [3500, 3300, 2, 20, 65] && s.restore == b, "{s:?}");
        assert_eq!((secondary_cap(3500, 3300, 3000, 3000), secondary_cap(3500, 2800, 3000, 3300)), (3000, 2800));
        assert!(!AutoProfileConfig { class1_cap: 1, ..c }.valid(), "adaptive accepts unlimited second class");
    }

    #[test]
    fn session_plan_and_validity() {
        let mut c = AutoProfileConfig { cap: 3800, adaptive: true, target_temp: 78, floor: 2800, epp_assist: 65, ..default_auto_profile() };
        let before = [0, 0, 2, 33, 25];
        let s = new_auto_session(&c, before);
        assert!(c.valid() && s.valid() && s.count == 5 && s.epp_base == 33 && s.epp_base1 == 25 && s.epp_class1 && s.restore == [0, 0, 2, 33, 25], "{s:?}");
        assert_eq!(s.plan(3400), [3400, 3400, 2, 65, 65]);
        assert_eq!(s.plan(3800), [3800, 3800, 2, 33, 25]);
        c.class1_epp = -1; // class 1 EPP left alone
        let s = new_auto_session(&c, before);
        assert!(!s.epp_class1 && s.plan(3000)[4] == 25 && s.plan(3000)[3] == 65, "{:?}", s.plan(3000));
        c.class1_epp = 0;
        c.epp_assist = 0;
        let s = new_auto_session(&c, before);
        assert!(s.count == 3 && s.plan(3000) == [3000, 3000, 2, 33, 25], "assist off must leave EPP alone: {:?}", s.plan(3000));
        let bad: [fn(&mut AutoProfileConfig); 4] = [|c| c.target_temp = 74, |c| c.floor = 2500, |c| c.epp_assist = 70, |c| c.floor = 3900];
        for b in bad {
            let mut x = AutoProfileConfig { cap: 3800, adaptive: true, target_temp: 75, floor: 2600, ..default_auto_profile() };
            assert!(x.valid(), "75 °C / 2600 MHz should be valid");
            b(&mut x);
            assert!(!x.valid(), "accepted {x:?}");
        }
        // A floor of 2600 MHz must be writable for the linked class 1 cap too.
        let c = AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 75, floor: 2600, ..default_auto_profile() };
        let mut s = new_auto_session(&c, before);
        s.target = s.plan(2600);
        assert!(s.valid() && s.target[1] == 2600, "{:?}", s.target);
    }

    #[test]
    fn session_stats() {
        let mut s = SessionStats::default();
        let g = "presentmon [rdr2.exe]";
        let x = |poll, temp, watts, throttle, fps, group: &str| SensorSample { poll, temp, watts, throttle, fps, fps_group: group.into(), ..Default::default() };
        s.add(&x(1, 85.0, 29.0, false, 88.0, g), 3500, 3000, 33, "rdr2.exe", SOURCE_HWINFO);
        s.add(&x(1, 90.0, 30.0, false, 0.0, ""), 3500, 3000, 33, "rdr2.exe", SOURCE_HWINFO); // duplicate poll
        s.add(&x(2, 95.0, f64::NAN, true, 86.0, g), 3300, 3000, 49, "rdr2.exe", SOURCE_HWINFO);
        s.add(&x(3, 80.0, 28.0, false, 140.0, "presentmon [dwm.exe]"), 3000, 3000, 65, "rdr2.exe", SOURCE_WINDOWS);
        assert!(s.n == 3 && s.throttle == 1 && s.max == 95.0 && s.sum == 260.0 && s.power_n == 2 && s.cap_min == 3000 && s.at_floor == 1 && s.fps_n == 2 && s.fps_seen == 3, "{s:?}");
        assert_eq!(s.percentile(0.95), 95);
        let sum = s.summary(true);
        for want in ["3 samples", "p95 95 C", "throttling in 33%", "cap mean 3.27 GHz", "at floor 33%", "EPP mean 49", "FPS (rdr2.exe) mean 87.0 in 2 samples", "source HWiNFO 67%, Windows 33%"] {
            assert!(sum.contains(want), "summary lacks {want:?}: {sum}");
        }
        let mut other = SessionStats::default();
        other.add(&x(1, 80.0, 0.0, false, 140.0, "presentmon [dwm.exe]"), 3500, 3000, 0, "rdr2.exe", SOURCE_HWINFO);
        assert!(other.summary(false).contains("FPS not attributed"));
    }

    // ---- Closed-loop simulation ---------------------------------------------------------
    //
    // The plant reproduces what this laptop's HWiNFO logs show (fitted, not copied): package
    // temperature follows power within ~8 s, ~1.3 °C per CPU watt and ~0.15 °C per GPU watt, a
    // slow 4 °C heat soak, 0.47 W and 0.9 °C less per 100 MHz of cap at full load,
    // right-skewed scatter (std ~4.2 °C, whole degrees) and throttling from near 81 °C. A fixed
    // 3.5 GHz cap gives ~83 °C and ~34% throttling in steady gaming (~84 °C and ~40% measured).
    // GoRand reproduces Go's math/rand exactly, so each seed is the stream Go's tests used.

    #[derive(Clone, Copy, Default)]
    pub struct SimPlant {
        pub t: f64,
        h: f64,
        pub direct: f64,
        pub k_p: f64,
        pub k_e: f64,
        /// Throttling probability midpoint, °C (0: 86.5, fitted on the logs).
        pub thr_center: f64,
    }

    impl SimPlant {
        pub fn advance(&mut self, gpu_w: f64, cap: u32, epp: u32, epp0: u32) {
            let load = ((gpu_w - 5.0) / 70.0).clamp(0.0, 1.0);
            let below = (3500.0 - cap as f64) / 100.0;
            let cpu_w = 8.0 + 0.27 * gpu_w - self.k_p * below * load - self.k_e * (epp as f64 - epp0 as f64).max(0.0) / 10.0 * load;
            self.h += (4.0 * load - self.h) / 400.0;
            let ss = 37.1 + 0.15 * gpu_w + 1.3 * cpu_w - self.direct * below * load + self.h - 4.0;
            self.t += (1.0 - (-1.0f64 / 8.0).exp()) * (ss - self.t);
        }

        pub fn read(&self, rng: &mut GoRand) -> (f64, bool) {
            let mut n = rng.norm_float64() * 2.4 - 1.2;
            if rng.float64() >= 0.72 {
                n = rng.norm_float64() * 4.2 + 4.2;
            }
            let t = (self.t + n).round();
            let c = if self.thr_center == 0.0 { 86.5 } else { self.thr_center };
            (t, t >= 80.0 && rng.float64() < 1.0 / (1.0 + (-(t - c) / 3.5).exp()))
        }
    }

    pub fn gaming(t: f64) -> f64 {
        if t < 60.0 {
            8.0
        } else {
            75.0 + 6.0 * (t / 37.0).sin() + 3.0 * (t / 11.0).sin()
        }
    }

    #[derive(Debug, Default, Clone, Copy)]
    struct SimResult {
        mean_t: f64,
        p95: f64,
        throttle: f64,
        mean_cap: f64,
        at_floor: f64,
        min_cap: u32,
        max_cap: u32,
        final_cap: u32,
        writes: usize,
    }

    /// One session: HWiNFO polls every 2 s, the Auto loop decides every 5 s. Statistics skip
    /// the first two minutes.
    fn simulate(seed: i64, minutes: usize, gpu: &dyn Fn(f64) -> f64, mut s: AutoProfileSession, mut p: SimPlant, fixed: bool, recovery: bool) -> SimResult {
        let mut rng = GoRand::new(seed);
        p.t = 60.0;
        let mut ctl = ThermalController { recovery_off: !recovery, ..Default::default() };
        let mut sample = SensorSample::default();
        let mut r = SimResult { min_cap: s.target[0], ..Default::default() };
        let mut temps = Vec::new();
        let (mut n, mut thr, mut cnt) = (0usize, 0usize, 0usize);
        let cf = ControlConfig { target: s.target_temp as f64, upper: s.upper, floor: s.floor };
        for i in 0..minutes * 60 {
            let t = i as f64;
            p.advance(gpu(t), s.target[0], s.target[3], s.before[3]);
            if i % 2 == 0 {
                let (temp, th) = p.read(&mut rng);
                sample = SensorSample { poll: T0 / 1000 + i as i64, temp, throttle: th, ..Default::default() };
                if i >= 120 {
                    temps.push(temp);
                    if th {
                        thr += 1;
                    }
                }
            }
            if i % 5 == 0 && i > 0 && !fixed {
                let d = ctl.step(T0 + i as i64 * SECOND, &sample, s.target[0], &cf);
                let v = s.plan(d.cap);
                if v != s.target {
                    s.target = v;
                    r.writes += 1;
                }
            }
            if i >= 120 {
                n += 1;
                r.mean_t += p.t;
                r.mean_cap += s.target[0] as f64;
                if s.target[0] <= s.floor {
                    cnt += 1;
                }
                r.min_cap = r.min_cap.min(s.target[0]);
                r.max_cap = r.max_cap.max(s.target[0]);
            }
        }
        temps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        r.mean_t /= n as f64;
        r.mean_cap /= n as f64;
        r.at_floor = cnt as f64 / n as f64;
        r.p95 = temps[(0.95 * (temps.len() - 1) as f64) as usize];
        r.throttle = thr as f64 / temps.len() as f64;
        r.final_cap = s.target[0];
        r
    }

    pub fn session(cap: u32, floor: u32, target: i32, assist: i32) -> AutoProfileSession {
        let c = AutoProfileConfig { cap, adaptive: true, target_temp: target, floor, epp_assist: assist, ..default_auto_profile() };
        new_auto_session(&c, [0, 0, 2, 33, 33])
    }

    fn average(seeds: i64, run: impl Fn(i64) -> SimResult) -> SimResult {
        let mut a = SimResult { min_cap: u32::MAX, ..Default::default() };
        let k = seeds as f64;
        for i in 0..seeds {
            let r = run(i + 1);
            a.mean_t += r.mean_t / k;
            a.p95 += r.p95 / k;
            a.throttle += r.throttle / k;
            a.mean_cap += r.mean_cap / k;
            a.at_floor += r.at_floor / k;
            a.writes += r.writes;
            a.min_cap = a.min_cap.min(r.min_cap);
            a.max_cap = a.max_cap.max(r.max_cap);
        }
        a.writes /= seeds as usize;
        a
    }

    pub const CALIBRATED: SimPlant = SimPlant { t: 0.0, h: 0.0, direct: 0.9, k_p: 0.47, k_e: 0.0, thr_center: 0.0 };

    #[test]
    fn simulation_matches_logs_at_fixed_cap() {
        let r = average(8, |seed| simulate(seed, 30, &gaming, session(3500, 3000, 80, 0), CALIBRATED, true, true));
        assert!((81.0..=85.5).contains(&r.mean_t) && (0.25..=0.45).contains(&r.throttle), "plant drifted from the logs: {r:?}");
    }

    #[test]
    fn simulation_holds_target() {
        let fixed = average(8, |seed| simulate(seed, 30, &gaming, session(3500, 3000, 80, 0), CALIBRATED, true, true));
        let r = average(8, |seed| simulate(seed, 30, &gaming, session(3800, 2800, 78, 0), CALIBRATED, false, true));
        assert!(!(r.mean_t > 79.0 || r.mean_t < 74.0 || r.throttle > 0.10 || r.min_cap < 2800 || r.max_cap > 3800 || r.writes > 60), "{r:?}");
        assert!(!(r.mean_t > fixed.mean_t - 4.0 || r.throttle > fixed.throttle / 3.0 || r.p95 > fixed.p95 - 4.0), "not clearly cooler than a fixed 3.5 GHz cap: {r:?} vs {fixed:?}");
    }

    #[test]
    fn simulation_stops_at_floor() {
        let weak = SimPlant { direct: 0.3, k_p: 0.2, ..Default::default() };
        for seed in 1..=4 {
            let r = simulate(seed, 20, &gaming, session(3800, 3000, 75, 0), weak, false, true);
            assert!(r.min_cap >= 3000 && r.at_floor >= 0.7, "seed {seed}: {r:?}");
        }
    }

    #[test]
    fn simulation_recovers_after_load() {
        let heavy_then_menu = |t: f64| if t < 600.0 { gaming(t) } else { 15.0 };
        for seed in 1..=4 {
            let r = simulate(seed, 20, &heavy_then_menu, session(3800, 2800, 78, 0), CALIBRATED, false, true);
            assert!(r.min_cap < 3800 && r.final_cap == 3800, "seed {seed}: cut to {}, ended at {}", r.min_cap, r.final_cap);
        }
    }

    /// EPP assist must not cost temperature when EPP does nothing, and must let the engine
    /// keep a higher cap at the same temperature when it does save power.
    #[test]
    fn simulation_epp_assist() {
        for k_e in [0.0, 0.6] {
            let p = SimPlant { k_e, ..CALIBRATED };
            let off = average(8, |seed| simulate(seed, 30, &gaming, session(3800, 2800, 78, 0), p, false, true));
            let on = average(8, |seed| simulate(seed, 30, &gaming, session(3800, 2800, 78, 65), p, false, true));
            assert!(on.mean_t <= off.mean_t + 0.5, "assist made it hotter: {on:?} vs {off:?}");
            assert!(k_e == 0.0 || on.mean_cap >= off.mean_cap + 40.0, "assist did not buy frequency back: {on:?} vs {off:?}");
        }
    }

    #[test]
    fn speed_recovery() {
        let cf = cfg(78.0, 3500, 2800);
        let mut c = ThermalController::default();
        // At the floor, 80 °C, no throttling. Averages are ready from t = 10 s; the floor is
        // measured from t = 40 s (30 s to settle) for two minutes, so recovery starts at 160 s.
        let (cap, ds) = feed(&mut c, &cf, 2800, 0, &repeat(80.0, 33), &[]);
        assert!(cap == 2800 && !ds[31].recovering && ds[32].recovering && ds[32].reason == "recovery-start" && (ds[32].best - 80.0).abs() <= 0.01, "start: cap {cap}, {:?}", ds[32]);
        // Then 100 MHz every two minutes while the calm average stays below best + 1 °C.
        let (cap, _) = feed(&mut c, &cf, cap, 165, &repeat(80.0, 48), &[]); // four more minutes
        assert_eq!(cap, 3000, "recovered to {cap}, want 3000");
        // Hotter than best + 2.5 °C on the calm average: back off 100 MHz at a time.
        let (cap, ds) = feed(&mut c, &cf, cap, 405, &repeat(85.0, 24), &[]);
        assert!(cap < 3000 && ds.last().unwrap().recovering, "recovery-hot: cap {cap}");
        // Sustained throttling ends recovery; the normal rules (78 °C target) cut to the floor.
        let (cap, ds) = feed(&mut c, &cf, 3000, 530, &repeat(80.0, 12), &[true]);
        assert!(!ds.last().unwrap().recovering && cap == 2800, "after throttling: cap {cap}");
        // Throttling in more than 5% of the floor readings prevents recovery from starting.
        let mut thr = ThermalController::default();
        let mut pattern = vec![true];
        pattern.extend([false; 9]);
        assert!(!feed(&mut thr, &cf, 2800, 0, &repeat(80.0, 60), &pattern).1[59].recovering, "recovered despite throttling");
        // A floor that reaches the target never starts recovery.
        let mut ok = ThermalController::default();
        assert!(!feed(&mut ok, &cf, 2800, 0, &repeat(78.0, 60), &[]).1[59].recovering, "recovered although the floor reaches the target");
        // Recovery ends when the calm average says the target is within reach again.
        let mut cool = ThermalController::default();
        let (cap, _) = feed(&mut cool, &cf, 2800, 0, &repeat(80.0, 33), &[]);
        let (cap, ds) = feed(&mut cool, &cf, cap, 165, &repeat(70.0, 36), &[]);
        assert!(!ds.last().unwrap().recovering && cap > 2800, "cool: cap {cap}");
    }

    /// On a plant like this laptop's first adaptive sessions (2026-11-29): at 2.8 to 3.0 GHz the
    /// average moved only about 0.8 °C, 78 °C was out of reach at the floor, and throttling was
    /// rare. Recovery must give speed back for a bounded temperature cost.
    #[test]
    fn simulation_speed_recovery() {
        let flat = SimPlant { direct: 0.3, k_p: 0.2, thr_center: 101.0, ..Default::default() };
        let run = |p: SimPlant, on: bool| average(6, |seed| simulate(seed, 30, &gaming, session(3500, 2800, 78, 0), p, false, on));
        let (off, on) = (run(flat, false), run(flat, true));
        assert!(!(off.mean_t < 79.5 || on.mean_cap < off.mean_cap + 50.0 || on.mean_t > off.mean_t + 1.0 || on.throttle > off.throttle + 0.01), "off {off:?} | on {on:?}");
        // Where throttling is common at those temperatures, recovery must not take hold.
        let hot = SimPlant { thr_center: 82.0, ..flat };
        let (off_hot, on_hot) = (run(hot, false), run(hot, true));
        assert!(on_hot.mean_cap <= off_hot.mean_cap + 60.0, "recovery took hold despite throttling: {on_hot:?} vs {off_hot:?}");
    }
}
