//! The adaptive thermal engine (adaptive_policy.go, 11.6.0 – 11.10.0).
//!
//! Calibrated on this laptop's HWiNFO logs: package temperature reacts to a power change
//! within about 10 s, but single readings scatter about ±5 °C around the trend, and thermal
//! throttling appears from about 81 °C and becomes likely above 90 °C. So the controller
//! regulates a 20-second average instead of single readings, and counts how often throttling
//! is reported instead of reacting to every flag. Cuts are fast and sized to the error;
//! recovery is slow.

use super::builtin_sensors::HWINFO_STARTING;
use super::sample::{finite, fps_process, SensorSample};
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

// Cuts that buy little (12.3.0). In a two-hour Red Dead Redemption 2 session on this laptop
// the GPU drew 83 to 87 W at its power limit and the CPU package 19 to 21 W, and the engine cut
// in heavy scenes and raised in light ones: 100 changes, a fifth of the session at the minimum
// cap. Compared at the same GPU power, each 100 MHz of cap bought about 0.1 °C and 0.2 W: the
// shared cooling brings the GPU's heat to the CPU, and the CPU's temperature followed the
// scenes more than the cap. A trial of a minute cannot tell cuts from scenes (readings scatter
// about 4 °C, and scenes move the average more than the cuts do), so the measure comes from
// the game's earlier sessions (health::cuts_buy). Where each 100 MHz bought less than a quarter
// of a degree, the cap holds while the GPU makes most of the heat (the CPU package less than a
// third of the power of both, the GPU busy) and gives the speed back, 100 MHz a minute. Five
// degrees above the target, sustained throttling or a 98 °C reading pause the hold, and the
// engine cuts as usual.
pub const GUARD_SHARE: f64 = 1.0 / 3.0;
pub const GUARD_GPU_MIN: f64 = 30.0; // W: the GPU is busy
pub const GUARD_MARGIN: f64 = CTL_SAFE_MARGIN; // °C above the target that pauses a hold
pub const GUARD_RAISE: Ms = 60 * SECOND;

// Comfort and safety (12.4.0). A battle heats the CPU for a minute or two, and that is when
// its speed matters most; what wears a laptop is heat that stays. So the target is held on a
// three-minute average (1.5 °C above it: 100 to 200 MHz, at most once a minute, after a
// minute of readings), and the 20-second average cuts at once only for safety: five degrees
// above the target, sustained throttling, or a 98 °C reading. Speed comes back as before, on
// the 20-second average, unless the three-minute one is still 1.5 °C above the target.
// In closed-loop simulations of this laptop with a two-minute battle every ten minutes, the
// engine before kept the mean 0.7 to 2.7 °C under a 78 °C target; this one keeps it up to
// the target, with 35 to 250 MHz more in battles and about 40 % fewer changes.
pub const CTL_COMFORT_TAU: f64 = 180.0; // s
pub const CTL_COMFORT_DWELL: Ms = 60 * SECOND;
pub const CTL_COMFORT_MIN: u32 = 12; // readings, a minute
pub const CTL_COMFORT_STEPS: i64 = 2;
pub const CTL_SAFE_MARGIN: f64 = 5.0; // °C above the target where the 20-second average cuts at once

// Short bursts (12.5.0). In the first Red Dead Redemption 2 session with 12.4.0 the cap held at
// 3.5 GHz most of the time. In the heavy last 25 minutes the CPU jumped to 94 to 96 °C for a
// few seconds five times in 11 minutes at 3.5 GHz (each throttled or crossed the safety line,
// and each cut 300 MHz) while the three-minute average stayed at or under the target; in 15
// minutes at 3.0 to 3.4 GHz in the same scenes, never. The cap hardly moves the average in that
// game (the GPU's heat does), but it seems to set how high a short burst of CPU work peaks, and
// the owner's rule is 80 °C to work at and nothing above 85. So a safety cut that breaks a hold
// on a comfortable three-minute average (at most 1.5 °C above the target) counts as a burst:
// speed comes back only to 100 MHz below the cap it happened at, a burst under that limit takes
// it another 100 MHz lower, never more than 300 MHz below the profile's cap, and the limit
// lifts 100 MHz at a time after 15 minutes without a burst (30 after a second within the hour,
// 60 from a third). In one-hour simulations of that game's plant with a burst every five
// minutes, where a burst peaks 3 °C lower per 100 MHz less, the limit took away 41 % of the
// readings of 94 °C or more, 16 % of the throttling and 44 % of the changes for 115 MHz of mean
// cap; where bursts do not depend on the cap it bought nothing for 120 MHz, and without bursts
// it cost 36 MHz. Also, after a hold paused, a throttling share that only decays no longer
// cuts again: a further cut on it needs a new throttled reading (twice in that session the
// hold lost 400 and 500 MHz within 25 seconds, the last cuts on the tail of one throttling
// moment).
pub const CTL_BURST_WAIT: Ms = 15 * 60 * SECOND;
pub const CTL_BURST_MEMORY: Ms = 60 * 60 * SECOND;
pub const CTL_BURST_SPAN: u32 = 500; // MHz below the profile's cap, at most (300 before 12.7.0)

// Every burst, and the safe cap (12.6.0). In the next session of that game the limit let the
// speed back too soon. A second burst, 65 s after the first and at 3.3 GHz (97 °C, throttled),
// came while the hold was still paused, so it did not count; two more did not count because the
// three-minute average stood just above the 1.5 °C mark (the GPU's heat keeps it near there in
// heavy scenes). The limit lifted on time, and bursts came back at 3.4 and 3.5 GHz: throttling
// in 2 % of the readings, up to 97 °C. Over both sessions with per-cap throttling, readings at
// 3.2 GHz or less never throttled (815) while 9 of 577 at 3.3 GHz or more did. So, where cuts buy
// little, every safety cut is a burst, whatever the three-minute average: the one that pauses a
// hold, and one in a pause 30 s or more after the last (a cut 10 s after another is the same
// burst still in the 20-second average). And a session starts at the highest cap that did not
// throttle in the game's earlier sessions (health::safe_cap), tries 100 MHz more after an hour
// without a burst, and comes back to it after one.
pub const CTL_BURST_GAP: Ms = 30 * SECOND;
pub const CTL_LEARN_WAIT: Ms = 60 * 60 * SECOND;

// Probes that keep failing wait longer (12.7.1). In a 92-minute session of 12.7.0 the probe of
// 3.2 GHz throttled at 92 °C within 90 s, as 3.2 GHz had in 12 of about 1100 play readings
// before (none of 2365 at 3.1 GHz and below): an hour of play later it would have tried again.
// Each probe that brings a burst doubles the play before the next one, up to four hours, in the
// session and in the next ones (health::probe_failures); one that holds its hour starts over.
pub const CTL_PROBE_MAX: Ms = 4 * CTL_LEARN_WAIT;

/// The play before a probe after `failed` probes in a row that brought a burst (12.7.1).
pub fn probe_wait(failed: u32) -> Ms {
    (CTL_LEARN_WAIT << failed.min(2)).min(CTL_PROBE_MAX)
}

// Throttling, not the GPU's heat (12.7.0). The next long session of that game, with 12.6.0,
// had hot scenes where the GPU drew 87 W and held the CPU's three-minute average at 81 to
// 82 °C at every cap. The 20-second average crossed the safety line every couple of minutes,
// and the engine cut 29 times (92 changes), 28 of them to 2.9 GHz or lower, giving the speed
// back in between. While the game played, the CPU drew 19 to 21 W at every cap from 2.8 to
// 3.5 GHz in every session, so those cuts cooled nothing. What the cap did change was
// throttling in a burst: in those hot scenes 3.2 GHz throttled 3 times in about 150 readings
// and 3.1 GHz and below never, in about 600. So where cuts buy little, once a limit is in
// force (learned, or after a burst) and the cap is at or below it, a 20-second average between
// the safety line and the owner's ceiling (7 °C above the target: 85 °C) no longer cuts.
// - A throttled reading cuts 100 MHz when the 20-second average is at the safety line or
//   throttling is sustained (10 % of the readings), and as a burst takes the limit 100 MHz
//   lower, down to 500 MHz below the profile's cap.
// - The ceiling and a spike cut at once, as before.
// - The comfort loop's cuts stay off there too: they buy little.
// - A limit's wait counts only time while the game plays (the GPU busy, or its power
//   unknown). That hour had let a probe start after 55 minutes of a paused game.
// - And where cuts buy little the comfort loop cuts only while the 20-second average is above
//   the target too. When the game paused, the three-minute average the GPU's heat had left
//   behind cut 100 MHz with the CPU at 69 °C and cooling, and the speed came back 30 s later.
pub const CTL_CEILING: f64 = 7.0; // °C above the target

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
    /// "", "hot", "throttling", "spike", "cool", "recovery-start", "recover-speed", "recovery-hot",
    /// "gpu-heat" (speed given back while the cap holds, 12.3.0), "warm" (the three-minute
    /// average above the target, 12.4.0), "learned" (down to the safe cap learned from the
    /// game's earlier sessions, 12.6.0).
    pub reason: &'static str,
    pub filtered: f64,
    /// The three-minute average the target is held on (12.4.0).
    pub comfort: f64,
    pub duty: f64,
    pub error: f64,
    pub fresh: bool,
    /// Speed recovery: the target is out of reach and nothing throttles.
    pub recovering: bool,
    /// Best average reached at the minimum cap (speed recovery reference).
    pub best: f64,
    /// Cuts buy little in this game and the GPU makes most of the heat: the cap holds (12.3.0).
    pub held: bool,
    /// The 20-second power averages behind that, W.
    pub cpu_w: f64,
    pub gpu_w: f64,
    /// Set on the step that paused a hold: "hot", "throttling" or "spike".
    pub paused: &'static str,
    /// The burst limit in force, MHz (0: none), and when it rises next (Unix ms); on the step
    /// that set it "burst", on a burst under it "lower" or "again" (already as low as it goes),
    /// on the step that raised it "raised" (12.5.0). A burst at or above it "kept"; a raise
    /// above the learned safe cap "probe" (12.6.0).
    pub limit: u32,
    pub limit_until: Ms,
    pub limit_note: &'static str,
    /// The limit's wait: on a burst the new one, on "raised" the one that just ended.
    pub limit_wait: Ms,
    /// The safe cap learned from the game's earlier sessions, MHz (0: none; 12.6.0).
    pub learned: u32,
    /// Cuts buy little, the GPU makes the heat and the cap is at or below its limit: it answers
    /// throttling, the ceiling and spikes only (12.7.0).
    pub gpu_heat: bool,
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
    /// Three-minute average (12.4.0).
    comfort: f64,
    /// The engine before 12.4.0, every cut on the 20-second average (tests only).
    pub legacy: bool,
    /// 20-second averages of the CPU package's and the GPU's power, and their fresh samples
    /// (both are needed; 12.3.0).
    cpu_w: f64,
    gpu_w: f64,
    w_n: u32,
    /// The game's earlier sessions showed that each 100 MHz bought less than a quarter of a
    /// degree (set when the session starts); whether the cap held on the last step, and
    /// whether the hold is paused.
    pub weak_cuts: bool,
    holding: bool,
    paused: bool,
    /// The burst limit (12.5.0): raises stop at `limit` MHz (0: none) until `limit_until`; the
    /// bursts of the last hour; a throttled reading since the last safety cut.
    limit: u32,
    limit_until: Ms,
    limit_wait: Ms,
    bursts: Vec<Ms>,
    thr_new: bool,
    /// The engine of 12.4.0: no burst limit, and a decaying throttling share cuts again (tests
    /// only).
    pub v124: bool,
    /// The safe cap learned from the game's earlier sessions (12.6.0; 0: none), and the last
    /// safety cut.
    learned: u32,
    last_safety: Option<Ms>,
    /// The engine of 12.5.x: a burst only on the step that pauses a hold, on a comfortable
    /// three-minute average (tests only).
    pub v125: bool,
    /// Time at play since the limit was set or last rose (12.7.0).
    limit_played: Ms,
    /// The engine of 12.6.0: the safety line cuts at the limit too, limits 300 MHz deep at
    /// most, their waits on the clock (tests only).
    pub v126: bool,
    /// Play before the next probe (12.7.1; 0: an hour), and this session's probes of 100 MHz
    /// above the safe cap: started, brought a burst, held their hour.
    pub probe_wait: Ms,
    pub waits: std::collections::BTreeMap<u32, Ms>,
    probe_tries: u32,
    probe_failed: u32,
    probe_held: bool,
}

/// This session's probes of 100 MHz above the learned safe cap (12.7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Probe {
    #[serde(rename = "Cap")]
    pub cap: u32,
    #[serde(rename = "Tries")]
    pub tries: u32,
    /// Tries that brought a short burst.
    #[serde(rename = "Failed")]
    pub failed: u32,
    /// One held its hour.
    #[serde(rename = "Held")]
    pub held: bool,
}

fn since(t: Option<Ms>, now: Ms, d: Ms) -> bool {
    t.is_none_or(|t| now - t >= d)
}

impl ThermalController {
    /// Consumes one sample taken at `now` (Unix ms) and returns the cap to apply. It never
    /// raises the cap on stale, duplicate or missing data and never leaves [floor, upper].
    pub fn step(&mut self, now: Ms, s: &SensorSample, cur: u32, cfg: &ControlConfig) -> ControlDecision {
        self.thermal_step(now, s, cur, cfg, false)
    }

    /// Observe the sample through Live first. Thermal offers are provisional:
    /// a vetoed recovery is not an applied change and earns no new dwell.
    pub fn step_for_game(&mut self, now: Ms, s: &SensorSample, cur: u32, cfg: &ControlConfig, live: &mut super::tuning::Live) -> ControlDecision {
        let managed = !live.ctx.prefs.thermal_only && live.ctx.cpu.adaptive && live.ctx.cpu.class1_cap == 0;
        let previous_change = self.last_change;
        let mut d = self.thermal_step(now, s, cur, cfg, managed);
        if !d.fresh {
            return d;
        }
        if matches!(d.limit_note, "burst" | "lower" | "again" | "kept") {
            live.burst(cur);
        }
        if !managed || cur < cfg.floor || cur > cfg.upper {
            return d;
        }
        let offer = d.cap;
        let allowed = if live.governor.timing_available() { offer } else { offer.min(cur) };
        let mut next = live.guide(cur, allowed, cfg.floor);
        if next == cur && offer > cur && self.ema < cfg.target && live.give_back(cur) {
            next = offer.min(cur + 100);
        }
        if next > cur {
            d.reason = live.governor.reason;
        }
        if next != offer {
            debug_assert!(next <= offer && next >= cfg.floor);
            d.cap = next;
            d.reason = live.governor.reason;
            if next == cur {
                self.last_change = previous_change;
            } else {
                self.last_change = Some(now);
                if d.reason == "fast-heat" {
                    self.last_down = Some(now);
                    self.thr_new = false;
                }
            }
        }
        d
    }

    fn thermal_step(&mut self, now: Ms, s: &SensorSample, cur: u32, cfg: &ControlConfig, managed: bool) -> ControlDecision {
        let mut d = ControlDecision {
            cap: cur,
            filtered: self.ema,
            duty: self.duty,
            ..Default::default()
        };
        let unix = now.div_euclid(1000);
        if !finite(s.temp, 0.0, 125.0) || s.poll <= self.last_poll || unix - s.poll > 15 || s.poll > unix + 2 {
            return d;
        }
        let gap = s.poll - self.last_poll;
        self.last_poll = s.poll;
        let thr = if s.throttle { 1.0 } else { 0.0 };
        let restart = self.samples == 0 || gap > CTL_GAP_RESET;
        if restart {
            self.ema = s.temp;
            self.slow = s.temp;
            self.comfort = s.temp;
            self.duty = thr * CTL_DUTY_ALLOW;
            self.samples = 0;
            self.thr_new = false;
        } else {
            let dt = gap as f64;
            self.ema += (1.0 - (-dt / CTL_FILTER_TAU).exp()) * (s.temp - self.ema);
            self.slow += (1.0 - (-dt / CTL_SLOW_TAU).exp()) * (s.temp - self.slow);
            // Until three minutes of readings, the plain mean of them all: the first reading
            // does not weigh for minutes.
            let k = (1.0 - (-dt / CTL_COMFORT_TAU).exp()).max(1.0 / (self.samples + 1) as f64);
            self.comfort += k * (s.temp - self.comfort);
            self.duty += (1.0 - (-dt / CTL_DUTY_TAU).exp()) * (thr - self.duty);
        }
        self.samples += 1;
        if s.throttle {
            self.thr_new = true;
        }
        // Power of the CPU package and of the GPU, averaged like the temperature; a reading
        // without either starts them again.
        if finite(s.watts, 0.1, 300.0) && finite(s.gpu_watts, 0.1, 400.0) {
            if restart || self.w_n == 0 {
                (self.cpu_w, self.gpu_w, self.w_n) = (s.watts, s.gpu_watts, 0);
            } else {
                let k = 1.0 - (-(gap as f64) / CTL_FILTER_TAU).exp();
                self.cpu_w += k * (s.watts - self.cpu_w);
                self.gpu_w += k * (s.gpu_watts - self.gpu_w);
            }
            self.w_n += 1;
        } else {
            self.w_n = 0;
        }
        // A limit's wait counts time at play: the GPU busy, or its power unknown (12.7.0).
        if !restart && self.limit > 0 && (self.w_n == 0 || self.gpu_w >= GUARD_GPU_MIN) {
            self.limit_played += gap * SECOND;
        }
        let excess = (self.duty - CTL_DUTY_ALLOW).max(0.0) * CTL_DUTY_WEIGHT;
        let e = self.ema - cfg.target + excess;
        d.filtered = self.ema;
        d.comfort = self.comfort;
        d.duty = self.duty;
        d.error = e;
        d.fresh = true;
        // One reading is noise: decide only once the average holds three fresh samples.
        if self.samples < CTL_MIN_SAMPLES || cur < cfg.floor || cur > cfg.upper {
            return d;
        }
        // The burst limit rises 100 MHz once its wait is over, and ends at the profile's cap.
        // Above the learned safe cap each step is a probe, an hour long (12.6.0); the wait
        // counts play only (12.7.0).
        let over = if self.v126 { now >= self.limit_until } else { self.limit_played >= self.limit_wait };
        if self.limit > 0 && over {
            // A probe that held its hour starts the waits over (12.7.1).
            if self.learned > 0 && self.limit == self.learned + 100 && !self.v126 {
                self.probe_held = true;
                self.probe_wait = 0;
            }
            self.limit += 100;
            let probe = self.learned > 0 && self.limit > self.learned && self.limit < cfg.upper;
            if probe && self.limit == self.learned + 100 {
                self.probe_tries += 1;
            }
            (d.limit_note, d.limit_wait) = (if probe { "probe" } else { "raised" }, self.limit_wait);
            if self.limit >= cfg.upper {
                self.limit = 0;
            } else {
                self.limit_wait = self.burst_wait(now);
                self.limit_until = now + self.limit_wait;
                self.limit_played = 0;
            }
        }
        (d.limit, d.limit_until) = if self.limit > 0 { (self.limit, self.until(now)) } else { (0, 0) };
        d.learned = self.learned;
        let top = self.top(cfg.upper);
        let spike = s.temp >= CTL_SPIKE_TEMP && self.ema >= cfg.target - 1.0;
        if spike {
            self.last_spike = Some(now);
        }
        // A session starts at the safe cap learned from the game's earlier sessions: the first
        // decision brings the profile's cap down to it (12.6.0).
        if cur > top {
            d.cap = top.max(cfg.floor);
            d.reason = "learned";
            self.last_down = Some(now);
            self.last_change = Some(now);
            return d;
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
            } else if self.slow < allowed - 0.5 && cur < top && since(self.last_change, now, CTL_RECOVER_STEP) && since(self.last_spike, now, CTL_SPIKE_HOLD) {
                d.cap = (cur + 100).min(top);
                d.reason = "recover-speed";
                self.last_change = Some(now);
            }
            return d;
        }
        // Cuts that buy little: the cap holds while the GPU makes most of the heat and it is
        // calm. Five degrees above the target, sustained throttling or a spike pause the hold;
        // after a pause it resumes a degree lower and below half that throttling, so it does
        // not flap.
        // Where the GPU makes the heat and the cap is at or below its limit, the hold answers
        // throttling, the ceiling and spikes only (12.7.0): after a pause it resumes below half
        // the throttling allowance and under the ceiling. Not a degree under it: the GPU's heat
        // can sit there for minutes, and the cap would wait where the cut left it, for nothing.
        let little = self.weak_cuts && !self.legacy && !self.v124 && !self.v125 && !self.v126;
        let gpu_heat = little && self.limit > 0 && cur <= top && self.gpu_heavy();
        d.gpu_heat = gpu_heat;
        let calm = if gpu_heat {
            let duty_max = if self.paused { CTL_RECOVER_DUTY_IN } else { f64::INFINITY };
            let thr_hot = self.thr_new && (self.ema >= cfg.target + CTL_SAFE_MARGIN || self.duty >= CTL_DUTY_ALLOW);
            !spike && !thr_hot && self.duty < duty_max && self.ema < cfg.target + CTL_CEILING
        } else {
            let (duty_max, above) = if self.paused {
                (CTL_RECOVER_DUTY_IN, GUARD_MARGIN - 1.0)
            } else {
                (CTL_DUTY_ALLOW, GUARD_MARGIN)
            };
            !spike && self.duty < duty_max && self.ema < cfg.target + above
        };
        let hold = self.weak_cuts && calm && self.gpu_heavy();
        if self.holding && !calm {
            self.paused = true;
            d.paused = if spike {
                "spike"
            } else if self.duty >= CTL_DUTY_ALLOW || (gpu_heat && self.thr_new && self.ema < cfg.target + CTL_CEILING) {
                "throttling"
            } else {
                "hot"
            };
        }
        if hold {
            self.paused = false;
        }
        self.holding = hold;
        (d.cpu_w, d.gpu_w) = (self.cpu_w, self.gpu_w);
        if hold {
            // Hold, and give the speed back: a minute a step, or the usual 30 s when cool.
            d.held = true;
            let cool = e < -CTL_DEAD_UP;
            if cur < top && since(self.last_change, now, if cool { CTL_DWELL_UP } else { GUARD_RAISE }) && since(self.last_spike, now, CTL_SPIKE_HOLD) {
                d.cap = (cur + 100).min(top);
                d.reason = if cool { "cool" } else { "gpu-heat" };
                self.last_change = Some(now);
            }
            return d;
        }
        // Safety, on the 20-second average: five degrees above the target, sustained
        // throttling or a spike cut at once, sized to the error (every cut before 12.4.0). After
        // a hold paused, the throttling share cuts again only after a new throttled reading
        // (12.5.0): where cuts buy little, its decaying tail is no reason for another.
        // Where the GPU makes the heat (12.7.0), a throttled reading cuts at once, and the
        // ceiling: not the safety line, below which nothing the cap does would cool.
        let thr_fresh = self.thr_new || !self.paused || self.legacy || self.v124;
        let thr_hot = self.thr_new && (self.ema >= cfg.target + CTL_SAFE_MARGIN || self.duty >= CTL_DUTY_ALLOW);
        let unsafe_now = if gpu_heat {
            spike || thr_hot || self.ema >= cfg.target + CTL_CEILING
        } else {
            spike || (self.duty >= CTL_DUTY_ALLOW && thr_fresh) || self.ema >= cfg.target + CTL_SAFE_MARGIN
        };
        let fast = if self.legacy { e > CTL_DEAD_DOWN || spike } else { unsafe_now };
        if fast && cur > cfg.floor && (spike || since(self.last_down, now, CTL_DWELL_DOWN)) {
            let mut steps = ((e.max(0.0) / CTL_STEP_GAIN).round() as i64).clamp(1, CTL_MAX_STEPS);
            // There a throttled reading takes 100 MHz: the cap sets how high a burst peaks, and
            // the 20-second average it is sized by is the GPU's heat (12.7.0).
            if gpu_heat && !spike {
                steps = 1;
            }
            d.reason = if excess > self.ema - cfg.target || (gpu_heat && thr_hot && self.ema < cfg.target + CTL_CEILING) {
                "throttling"
            } else {
                "hot"
            };
            if spike {
                steps = steps.clamp(2, CTL_MAX_STEPS);
                d.reason = "spike";
            }
            let cut = (100 * steps as u32).min(cur - cfg.floor);
            d.cap = cur - cut;
            self.last_down = Some(now);
            self.last_change = Some(now);
            self.thr_new = false;
            // A burst where cuts buy little: speed comes back only to 100 MHz below where it
            // happened. Since 12.6.0 every safety cut that pauses a hold, or comes in a pause 30 s
            // after the last, whatever the three-minute average (12.5.x: only the one that paused
            // it, on a comfortable average).
            let pausing = !d.paused.is_empty();
            let burst = if self.legacy || self.v124 {
                false
            } else if self.v125 {
                pausing && self.comfort <= cfg.target + CTL_DEAD_DOWN
            } else {
                self.paused && (pausing || since(self.last_safety, now, CTL_BURST_GAP))
            };
            self.last_safety = Some(now);
            if burst {
                let note = self.burst(now, cur, cfg);
                (d.limit, d.limit_until, d.limit_note, d.limit_wait) = (self.limit, self.limit_until, note, self.limit_wait);
            }
            return d;
        }
        // Where the GPU makes the heat, nothing else cuts: the comfort loop's cuts buy little
        // there (12.7.0).
        if gpu_heat {
            return d;
        }
        // Comfort, on the three-minute average: heat that stays above the target. Where cuts buy
        // little, only while the 20-second average is above it too (12.7.0): when the game
        // pauses, the GPU's heat keeps the three-minute average up for a minute while the CPU
        // cools, and a cut then cools nothing.
        // With FPS guidance the lower edge is the selected target. Widen
        // only the slow comfort band. Fast cuts, the burst ceiling, spikes
        // and existing throttling checks above are unchanged.
        let band = if managed { 4.0 } else { CTL_DEAD_DOWN };
        let warm = self.comfort - cfg.target;
        if !self.legacy
            && warm > band
            && (!little || e > 0.0)
            && self.samples >= CTL_COMFORT_MIN
            && cur > cfg.floor
            && since(self.last_down, now, CTL_COMFORT_DWELL)
        {
            let steps = if managed {
                1
            } else {
                ((warm / CTL_STEP_GAIN).round() as i64).clamp(1, CTL_COMFORT_STEPS)
            };
            d.cap = cur - (100 * steps as u32).min(cur - cfg.floor);
            d.reason = "warm";
            self.last_down = Some(now);
            self.last_change = Some(now);
            return d;
        }
        if e < (if managed { 0.0 } else { -CTL_DEAD_UP })
            && (self.legacy || warm <= band)
            && self.duty < CTL_DUTY_ALLOW / 2.0
            && cur < top
            && since(self.last_change, now, CTL_DWELL_UP)
            && since(self.last_spike, now, CTL_SPIKE_HOLD)
        {
            d.cap = (cur + 100).min(top);
            d.reason = "cool";
            self.last_change = Some(now);
        }
        d
    }

    /// Whether the GPU makes most of the heat now: it is busy and the CPU package draws less
    /// than a third of the power of both (20-second averages).
    fn gpu_heavy(&self) -> bool {
        self.w_n >= CTL_MIN_SAMPLES && self.gpu_w >= GUARD_GPU_MIN && self.cpu_w < GUARD_SHARE * (self.cpu_w + self.gpu_w)
    }

    /// When the limit rises next, at play from now on (12.7.0; on the clock before).
    fn until(&self, now: Ms) -> Ms {
        if self.v126 {
            self.limit_until
        } else {
            now + (self.limit_wait - self.limit_played).max(0)
        }
    }

    /// How far below the profile's cap a limit may go: 500 MHz (300 before 12.7.0).
    fn span(&self) -> u32 {
        if self.v125 || self.v126 {
            300
        } else {
            CTL_BURST_SPAN
        }
    }

    /// The highest cap a raise may reach: the profile's, or the burst limit below it.
    fn top(&self, upper: u32) -> u32 {
        if self.limit > 0 {
            self.limit.min(upper)
        } else {
            upper
        }
    }

    /// A burst at `cur` MHz broke the hold: raises stop 100 MHz below it, never more than
    /// 500 MHz below the profile's cap (300 before 12.7.0), until the wait is over. "burst" for
    /// a new limit, "lower" when a burst under the limit took it 100 MHz lower, "again" when it
    /// was already as low as it goes, "kept" when it came above the limit (12.6.0); its wait
    /// starts over each time.
    fn burst(&mut self, now: Ms, cur: u32, cfg: &ControlConfig) -> &'static str {
        // A burst on a probe doubles the play before the next one (12.7.1).
        if self.learned > 0 && self.limit > self.learned && !self.v126 {
            if self.limit == self.learned + 100 {
                self.probe_failed += 1;
            }
            self.probe_wait = (self.to_probe() * 2).min(CTL_PROBE_MAX);
        }
        let lowest = cfg.upper.saturating_sub(self.span()).max(cfg.floor);
        let level = cur.saturating_sub(100).max(lowest);
        let note = match self.limit {
            0 => "burst",
            l if level < l => "lower",
            l if l <= lowest => "again",
            _ => "kept",
        };
        self.limit = if self.limit > 0 { self.limit.min(level) } else { level };
        self.bursts.retain(|&t| now - t < CTL_BURST_MEMORY);
        self.bursts.push(now);
        self.limit_wait = self.burst_wait(now);
        self.limit_until = now + self.limit_wait;
        self.limit_played = 0;
        note
    }

    /// 15 minutes; 30 after the second burst within the hour, 60 from the third. At or above
    /// the learned safe cap, an hour (12.6.0); at it, the play before the next probe (12.7.1).
    fn burst_wait(&mut self, now: Ms) -> Ms {
        self.bursts.retain(|&t| now - t < CTL_BURST_MEMORY);
        let wait = CTL_BURST_WAIT << (self.bursts.len().clamp(1, 3) as u32 - 1);
        if self.learned > 0 && self.limit == self.learned {
            wait.max(self.to_probe()).max(*self.waits.get(&(self.limit + 100)).unwrap_or(&0))
        } else if self.learned > 0 && self.limit > self.learned {
            wait.max(CTL_LEARN_WAIT).max(*self.waits.get(&(self.limit + 100)).unwrap_or(&0))
        } else {
            wait
        }
    }

    fn to_probe(&self) -> Ms {
        if self.probe_wait > 0 {
            self.probe_wait
        } else {
            CTL_LEARN_WAIT
        }
    }

    /// This session's probes, for its report (12.7.1).
    pub fn probe(&self) -> Option<Probe> {
        (self.probe_tries > 0).then_some(Probe {
            cap: self.learned + 100,
            tries: self.probe_tries,
            failed: self.probe_failed,
            held: self.probe_held,
        })
    }

    /// Starts the session at `cap` MHz, the safe cap learned from the game's earlier sessions
    /// (health::safe_cap; 12.6.0): raises stop there for an hour, then each step above it is
    /// tried for an hour, and a burst brings the limit back. Set before the first step, with
    /// the cap already bounded by the profile (SafeCap::start).
    pub fn learn(&mut self, cap: u32, now: Ms) {
        if cap == 0 || self.legacy || self.v124 || self.v125 {
            return;
        }
        self.learned = cap;
        self.limit = cap;
        self.limit_wait = self.to_probe().max(*self.waits.get(&(cap + 100)).unwrap_or(&0));
        self.limit_until = now + self.limit_wait;
        self.limit_played = 0;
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
    /// Readings where the cap held because cuts buy little (12.3.0).
    pub held_n: usize,
    /// The processes HWiNFO's PresentMon followed instead of the game, and how often (12.3.0).
    pub fps_other: BTreeMap<String, usize>,
    /// Short bursts, readings under a burst limit, and the lowest limit (12.5.0).
    pub bursts: usize,
    pub limited_n: usize,
    pub limit_min: u32,
    /// The safe cap the session started at, learned from the game's earlier sessions (12.6.0).
    pub learned: u32,
    /// Readings where the GPU's heat held the 20-second average past the safety line and the cap
    /// stayed, since a lower one would not cool it (12.7.0).
    pub gpu_hot_n: usize,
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
            held_n: 0,
            fps_other: BTreeMap::new(),
            bursts: 0,
            limited_n: 0,
            limit_min: 0,
            learned: 0,
            gpu_hot_n: 0,
        }
    }
}

impl SessionStats {
    /// One reading in speed recovery and its reference.
    pub fn recovery(&mut self, best: f64) {
        self.rec_n += 1;
        self.best = best;
    }

    /// One reading where the cap held because cuts buy little.
    pub fn held(&mut self) {
        self.held_n += 1;
    }

    /// One decision's burst limit and its note (12.5.0).
    pub fn limit(&mut self, limit: u32, note: &str) {
        if matches!(note, "burst" | "lower" | "again" | "kept") {
            self.bursts += 1;
        }
        if limit > 0 {
            self.limited_n += 1;
            if self.limit_min == 0 || limit < self.limit_min {
                self.limit_min = limit;
            }
        }
    }

    /// One reading without a temperature source, and why. Readings while HWiNFO starts are no
    /// fault and stay out of the summary (12.5.0).
    pub fn wait(&mut self, reason: &str) {
        if reason == HWINFO_STARTING {
            return;
        }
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
        if !finite(x.fps, 1.0, 1000.0) {
            return;
        }
        self.fps_seen += 1;
        if x.game_fps(game).is_none() {
            if let Some(name) = fps_process(&x.fps_group) {
                *self.fps_other.entry(name).or_default() += 1;
            }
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
        let w = if self.power_n > 0 {
            format!("{:.1} W", self.watts / self.power_n as f64)
        } else {
            "n/a".into()
        };
        let n = self.n as f64;
        let throttling = if self.throttle == 0 || self.throttle * 100 >= self.n {
            format!("{:.0}% of samples ({})", 100.0 * self.throttle as f64 / n, self.throttle)
        } else {
            format!("{} of {} samples", self.throttle, self.n)
        };
        let mut out = format!(
            "{} samples | CPU mean {:.1} C, p95 {} C, max {:.0} C | throttling in {throttling} | package {} | cap mean {:.2} GHz, min {:.1} GHz, at floor {:.0}%",
            self.n,
            self.sum / n,
            self.percentile(0.95),
            self.max,
            w,
            self.cap_sum / n / 1000.0,
            self.cap_min as f64 / 1000.0,
            100.0 * self.at_floor as f64 / n
        );
        if self.waits > 0 {
            let all = self.waits + self.n;
            let share = if self.waits * 100 >= all {
                format!("{:.0}% of the session", 100.0 * self.waits as f64 / all as f64)
            } else {
                format!("{} of {all} readings", self.waits)
            };
            out += &format!(" | no temperature data in {share} ({})", self.last_wait);
        }
        if self.rec_n > 0 {
            out += &format!(
                " | speed recovery in {:.0}% of the session: the target was out of reach (best {:.1} C at the minimum cap); a target of {:.0} C matches what this laptop reaches",
                100.0 * self.rec_n as f64 / n,
                self.best,
                self.best.ceil()
            );
        }
        if self.held_n > 0 {
            out += &format!(
                " | cap held in {:.0}% of the session: the GPU made most of the heat, and earlier sessions showed that cuts buy little in this game",
                100.0 * self.held_n as f64 / n
            );
        }
        if self.gpu_hot_n > 0 {
            out += &format!(
                " | the GPU's heat held the 20 s average {:.0} to {:.0} C above the target in {:.0}% of the session, and the cap stayed: a lower one would not cool it",
                CTL_SAFE_MARGIN,
                CTL_CEILING,
                100.0 * self.gpu_hot_n as f64 / n
            );
        }
        if self.learned > 0 {
            out += &format!(
                " | started at {:.1} GHz, the highest cap that did not throttle in earlier sessions: a limit held the speed in {:.0}% of the session (lowest {:.1} GHz), short bursts {}",
                self.learned as f64 / 1000.0,
                100.0 * self.limited_n as f64 / n,
                self.limit_min as f64 / 1000.0,
                self.bursts
            );
        } else if self.bursts > 0 {
            out += &format!(
                " | short bursts {}: speed came back only to 100 MHz or more below them in {:.0}% of the session (lowest limit {:.1} GHz)",
                self.bursts,
                100.0 * self.limited_n as f64 / n,
                self.limit_min as f64 / 1000.0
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
            if let Some((name, _)) = self.fps_other.iter().max_by_key(|(_, n)| **n) {
                out += &format!(" (it followed {name})");
            }
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::policy::auto_profile::{default_auto_profile, new_auto_session, AutoProfileConfig, AutoProfileSession};
    use crate::policy::gorand::GoRand;
    use crate::policy::health;
    use crate::policy::session_report::CapStat;

    pub const T0: Ms = 1_800_000_000_000;

    /// Drives the controller with one reading every 5 s (poll = tick time); returns the cap
    /// after each tick.
    fn feed(c: &mut ThermalController, cfg: &ControlConfig, mut cap: u32, start: i64, temps: &[f64], throttle: &[bool]) -> (u32, Vec<ControlDecision>) {
        let mut out = Vec::new();
        for (i, &temp) in temps.iter().enumerate() {
            let now = T0 + (start + 5 * i as i64) * SECOND;
            let th = !throttle.is_empty() && throttle[i % throttle.len()];
            let d = c.step(
                now,
                &SensorSample {
                    poll: now / 1000,
                    temp,
                    throttle: th,
                    ..Default::default()
                },
                cap,
                cfg,
            );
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
        // Five degrees or more above the target: at once, sized to the error (safety).
        for (temp, cut) in [(85.0, 300), (92.0, 300)] {
            let mut ctl = ThermalController::default();
            let (_, ds) = feed(&mut ctl, &cfg(80.0, 3800, 2800), 3800, 0, &repeat(temp, 3), &[]);
            assert_eq!((3800 - ds[2].cap, ds[2].reason), (cut, "hot"), "{temp} °C");
        }
        // Less than that: nothing in the first minute, then for comfort 100 MHz at +2 °C and
        // 200 MHz from +3 °C (12.4.0; before, at once).
        for (temp, cut) in [(82.0, 100), (83.0, 200), (84.5, 200)] {
            let mut ctl = ThermalController::default();
            let (_, ds) = feed(&mut ctl, &cfg(80.0, 3800, 2800), 3800, 0, &repeat(temp, 12), &[]);
            assert!(ds[..11].iter().all(|d| d.cap == 3800), "{temp} °C: cut in the first minute");
            assert_eq!((3800 - ds[11].cap, ds[11].reason), (cut, "warm"), "{temp} °C");
        }
    }

    #[test]
    fn controller_dwell_and_floor() {
        let mut c = ThermalController::default();
        let (cap, ds) = feed(&mut c, &cfg(80.0, 3800, 3000), 3800, 0, &repeat(95.0, 12), &[]);
        let cuts = (1..ds.len()).filter(|&i| ds[i].cap < ds[i - 1].cap).count();
        // 3 x 300 MHz would overshoot: the last cut stops at the floor; cuts are >= 10 s apart.
        assert!(
            cap == 3000 && cuts <= 3 && ds[2].cap == 3500 && ds[3].cap == 3500 && ds[4].cap == 3200,
            "{cap} {cuts} {} {} {}",
            ds[2].cap,
            ds[3].cap,
            ds[4].cap
        );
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
            let d = c.step(
                T0 + 5 * i * SECOND,
                &SensorSample {
                    poll: T0 / 1000,
                    temp: 99.0,
                    ..Default::default()
                },
                3800,
                &cf,
            );
            assert_eq!(d.cap, 3800, "acted on a duplicate");
        }
        let mut old = ThermalController::default();
        let d = old.step(
            T0,
            &SensorSample {
                poll: T0 / 1000 - 20,
                temp: 99.0,
                ..Default::default()
            },
            3800,
            &cf,
        );
        assert!(!d.fresh && d.cap == 3800, "acted on stale data");
        let mut nan = ThermalController::default();
        assert!(!feed(&mut nan, &cf, 3800, 0, &[f64::NAN; 4], &[]).1[3].fresh, "accepted NaN");
        let mut out = ThermalController::default();
        assert_eq!(feed(&mut out, &cf, 4200, 0, &repeat(99.0, 6), &[]).0, 4200, "moved a cap outside its bounds");
    }

    #[test]
    fn coupled_epp_cases() {
        for (base, top, cap, want) in [
            (33, 65, 3800, 33),
            (33, 65, 3700, 41),
            (33, 65, 3600, 49),
            (33, 65, 3400, 65),
            (33, 65, 2800, 65),
            (70, 65, 3000, 70),
        ] {
            assert_eq!(coupled_epp(base, top, 3800, cap), want, "{base} {top} {cap}");
        }
    }

    #[test]
    fn separate_class_policies() {
        let c = AutoProfileConfig {
            cap: 3500,
            class1_cap: 3300,
            class1_epp: 65,
            adaptive: true,
            target_temp: 85,
            floor: 3000,
            ..default_auto_profile()
        };
        let b = [0, 0, 2, 20, 30];
        let s = new_auto_session(&c, b);
        assert!(c.valid() && s.valid() && s.target == [3500, 3300, 2, 20, 65] && s.restore == b, "{s:?}");
        assert_eq!((secondary_cap(3500, 3300, 3000, 3000), secondary_cap(3500, 2800, 3000, 3300)), (3000, 2800));
        assert!(!AutoProfileConfig { class1_cap: 1, ..c }.valid(), "adaptive accepts unlimited second class");
    }

    #[test]
    fn session_plan_and_validity() {
        let mut c = AutoProfileConfig {
            cap: 3800,
            adaptive: true,
            target_temp: 78,
            floor: 2800,
            epp_assist: 65,
            ..default_auto_profile()
        };
        let before = [0, 0, 2, 33, 25];
        let s = new_auto_session(&c, before);
        assert!(
            c.valid() && s.valid() && s.count == 5 && s.epp_base == 33 && s.epp_base1 == 25 && s.epp_class1 && s.restore == [0, 0, 2, 33, 25],
            "{s:?}"
        );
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
            let mut x = AutoProfileConfig {
                cap: 3800,
                adaptive: true,
                target_temp: 75,
                floor: 2600,
                ..default_auto_profile()
            };
            assert!(x.valid(), "75 °C / 2600 MHz should be valid");
            b(&mut x);
            assert!(!x.valid(), "accepted {x:?}");
        }
        // A floor of 2600 MHz must be writable for the linked class 1 cap too.
        let c = AutoProfileConfig {
            cap: 3500,
            adaptive: true,
            target_temp: 75,
            floor: 2600,
            ..default_auto_profile()
        };
        let mut s = new_auto_session(&c, before);
        s.target = s.plan(2600);
        assert!(s.valid() && s.target[1] == 2600, "{:?}", s.target);
    }

    #[test]
    fn session_stats() {
        let mut s = SessionStats::default();
        let g = "presentmon [rdr2.exe]";
        let x = |poll, temp, watts, throttle, fps, group: &str| SensorSample {
            poll,
            temp,
            watts,
            throttle,
            fps,
            fps_group: group.into(),
            ..Default::default()
        };
        s.add(&x(1, 85.0, 29.0, false, 88.0, g), 3500, 3000, 33, "rdr2.exe", SOURCE_HWINFO);
        s.add(&x(1, 90.0, 30.0, false, 0.0, ""), 3500, 3000, 33, "rdr2.exe", SOURCE_HWINFO); // duplicate poll
        s.add(&x(2, 95.0, f64::NAN, true, 86.0, g), 3300, 3000, 49, "rdr2.exe", SOURCE_HWINFO);
        s.add(&x(3, 80.0, 28.0, false, 140.0, "presentmon [dwm.exe]"), 3000, 3000, 65, "rdr2.exe", SOURCE_WINDOWS);
        assert!(
            s.n == 3 && s.throttle == 1 && s.max == 95.0 && s.sum == 260.0 && s.power_n == 2 && s.cap_min == 3000 && s.at_floor == 1 && s.fps_n == 2 && s.fps_seen == 3,
            "{s:?}"
        );
        assert_eq!(s.percentile(0.95), 95);
        let sum = s.summary(true);
        for want in [
            "3 samples",
            "p95 95 C",
            "throttling in 33%",
            "cap mean 3.27 GHz",
            "at floor 33%",
            "EPP mean 49",
            "FPS (rdr2.exe) mean 87.0 in 2 samples",
            "source HWiNFO 67%, Windows 33%",
        ] {
            assert!(sum.contains(want), "summary lacks {want:?}: {sum}");
        }
        let mut other = SessionStats::default();
        other.add(&x(1, 80.0, 0.0, false, 140.0, "presentmon [dwm.exe]"), 3500, 3000, 0, "rdr2.exe", SOURCE_HWINFO);
        other.held();
        let sum = other.summary(false);
        assert!(
            sum.contains("FPS not attributed: HWiNFO's PresentMon group did not follow the game (it followed dwm.exe)"),
            "{sum}"
        );
        assert!(sum.contains("cap held in 100% of the session"), "{sum}");

        // Small shares read as counts: one throttled reading in 200 is not "0%".
        let mut rare = SessionStats::default();
        for i in 0..200 {
            rare.add(&x(i + 1, 70.0, 20.0, i == 7, f64::NAN, ""), 3500, 3000, 0, "rdr2.exe", SOURCE_HWINFO);
        }
        rare.wait("HWiNFO is not sharing its data");
        // Two bursts: 3.4 GHz for 60 decisions, then 3.3 GHz for 30.
        for i in 0..90 {
            let note = match i {
                0 => "burst",
                60 => "lower",
                _ => "",
            };
            rare.limit(if i < 60 { 3400 } else { 3300 }, note);
        }
        let sum = rare.summary(false);
        assert!(
            sum.contains("throttling in 1 of 200 samples") && sum.contains("no temperature data in 1 of 201 readings (HWiNFO"),
            "{sum}"
        );
        assert!(
            sum.contains("short bursts 2: speed came back only to 100 MHz or more below them in 45% of the session (lowest limit 3.3 GHz)"),
            "{sum}"
        );
        assert_eq!(fps_process("presentmon [dwm.exe]").as_deref(), Some("dwm.exe"));
        assert_eq!(fps_process("presentmon"), None);
    }

    #[test]
    fn cuts_that_buy_little() {
        // One reading every 5 s; the temperature, the CPU's and the GPU's power and the
        // throttling flag come from the time.
        let run_v = |weak: bool, v126: bool, world: &dyn Fn(i64) -> (f64, f64, f64, bool), start: u32, secs: i64| {
            let cfg = ControlConfig {
                target: 78.0,
                upper: 3500,
                floor: 2800,
            };
            let mut c = ThermalController {
                weak_cuts: weak,
                v126,
                ..Default::default()
            };
            let mut cap = start;
            let mut ds = Vec::new();
            for i in 0..secs / 5 {
                let now = T0 + i * 5 * SECOND;
                let (temp, watts, gpu_watts, throttle) = world(i * 5);
                let s = SensorSample {
                    poll: now / 1000,
                    temp,
                    watts,
                    gpu_watts,
                    throttle,
                    ..Default::default()
                };
                let d = c.step(now, &s, cap, &cfg);
                cap = d.cap;
                ds.push(d);
            }
            (cap, ds)
        };
        let run = |weak: bool, world: &dyn Fn(i64) -> (f64, f64, f64, bool), start: u32, secs: i64| run_v(weak, false, world, start, secs);
        let changes = |ds: &[ControlDecision]| ds.iter().filter(|d| !d.reason.is_empty()).count();

        // The real session: the GPU at 85 W, the CPU at 20 W and two degrees above the target.
        // Where earlier sessions showed that cuts buy little, the cap holds: no change at all.
        let rdr2 = |_: i64| (80.0, 20.0, 85.0, false);
        let (cap, ds) = run(true, &rdr2, 3500, 600);
        assert!(cap == 3500 && changes(&ds) == 0 && ds[2..].iter().all(|d| d.held), "{cap}");
        assert!((ds[119].cpu_w - 20.0).abs() < 1e-9 && (ds[119].gpu_w - 85.0).abs() < 1e-9);
        // Speed taken before comes back, 100 MHz a minute.
        let (cap, ds) = run(true, &rdr2, 2800, 600);
        assert!(cap == 3500 && ds.iter().filter(|d| d.reason == "gpu-heat").count() == 7, "{cap}");
        // Without that measure the engine cuts, as before.
        let (cap, ds) = run(false, &rdr2, 3500, 120);
        assert!(cap < 3500 && ds.iter().all(|d| !d.held));

        // Five degrees above the target (40 s at 85 °C) pauses the hold: cuts, sized to the
        // error. Since 12.6.0 that cut is a burst too: speed comes back to 3.4 GHz for 15
        // minutes, then to 3.5. Since 12.7.0, with that limit in force, the 20-second average
        // under the 85 °C ceiling cuts no further: the GPU's heat, which no cap cools.
        let warmer = |t: i64| (if (300..340).contains(&t) { 85.0 } else { 80.0 }, 20.0, 85.0, false);
        let (cap, ds) = run(true, &warmer, 3500, 1320);
        assert_eq!(ds.iter().filter(|d| !d.paused.is_empty()).count(), 1);
        let at = ds.iter().position(|d| d.paused == "hot").unwrap();
        assert!(
            (60..70).contains(&at) && ds[at].reason == "hot" && !ds[at].held && ds[at].limit_note == "burst" && ds[at].cap == 3200,
            "{at} {:?}",
            ds[at]
        );
        let calm = at + ds[at..].iter().position(|d| d.held).unwrap();
        assert!(
            ds.iter().map(|d| d.cap).min().unwrap() == 3200 && calm == at + 1 && ds[calm..].iter().all(|d| d.held) && ds[calm..at + 180].iter().all(|d| d.gpu_heat),
            "{calm}"
        );
        assert!(ds[calm..at + 180].iter().all(|d| d.cap <= 3400) && ds[at + 180].limit_note == "raised");
        assert_eq!(cap, 3500);
        // 12.6.0 cut on, every 10 s, while that average stayed five degrees above the target.
        let (_, ds) = run_v(true, true, &warmer, 3500, 600);
        assert!(ds.iter().map(|d| d.cap).min().unwrap() < 3200 && ds.iter().all(|d| !d.gpu_heat));
        // A spike or sustained throttling pause it too.
        let spike = |t: i64| (if t == 300 { 99.0 } else { 80.0 }, 20.0, 85.0, false);
        let (_, ds) = run(true, &spike, 3500, 400);
        assert!(ds.iter().any(|d| d.paused == "spike" && d.reason == "spike"));
        let throttling = |t: i64| (80.0, 20.0, 85.0, t >= 300);
        let (_, ds) = run(true, &throttling, 3500, 400);
        assert!(ds.iter().any(|d| d.paused == "throttling") && ds.last().unwrap().cap < 3500);
        // Throttling in about one reading in eight hovers around the 10 % allowance: the hold
        // pauses once and resumes only below 5 %.
        let hovering = |t: i64| (80.0, 20.0, 85.0, t % 40 == 0);
        let (_, ds) = run(true, &hovering, 3500, 1800);
        let pauses = ds.iter().filter(|d| !d.paused.is_empty()).count();
        assert!(pauses <= 2, "{pauses} pauses");

        // Not for the CPU's own heat (45 of 105 W), a GPU at rest, or without the GPU's power:
        // the engine cuts as before.
        for (watts, gpu_watts) in [(45.0, 60.0), (12.0, 20.0), (20.0, f64::NAN)] {
            let (cap, ds) = run(true, &|_| (80.0, watts, gpu_watts, false), 3500, 300);
            assert!(cap == 3000 && ds.iter().all(|d| !d.held), "{watts} {gpu_watts}: {cap}");
        }
    }

    /// Holding conditions (the GPU at 85 W, the CPU at 20 W, a 78 °C target, 2.8 to 3.5 GHz),
    /// one reading every 5 s from `from` for `secs` seconds; the temperature and the
    /// throttling flag come from the time.
    fn hold_run(c: &mut ThermalController, world: &dyn Fn(i64) -> (f64, bool), mut cap: u32, from: i64, secs: i64) -> (u32, Vec<(i64, ControlDecision)>) {
        let cfg = ControlConfig {
            target: 78.0,
            upper: 3500,
            floor: 2800,
        };
        let mut out = Vec::new();
        for t in (from..from + secs).step_by(5) {
            let now = T0 + t * SECOND;
            let (temp, throttle) = world(t);
            let d = c.step(
                now,
                &SensorSample {
                    poll: now / 1000,
                    temp,
                    watts: 20.0,
                    gpu_watts: 85.0,
                    throttle,
                    ..Default::default()
                },
                cap,
                &cfg,
            );
            cap = d.cap;
            out.push((t, d));
        }
        (cap, out)
    }

    /// 77 °C (the three-minute average under the 78 °C target), and a short burst at each of
    /// `at`: 92 °C, then 96 °C throttled.
    fn bursts_at(t: i64, at: &[i64], base: f64) -> (f64, bool) {
        if at.contains(&t) {
            (92.0, false)
        } else if at.contains(&(t - 5)) {
            (96.0, true)
        } else {
            (base, false)
        }
    }

    #[test]
    fn burst_limit() {
        let at = [300, 900, 1500, 2100];
        let world = |t: i64| bursts_at(t, &at, 77.0);
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        let (_, ds) = hold_run(&mut c, &world, 3500, 0, 8600);
        let step = |t: i64| ds.iter().find(|(u, _)| *u == t).unwrap().1;
        let most = |from: i64, to: i64| ds.iter().filter(|(t, _)| (from..to).contains(t)).map(|(_, d)| d.cap).max().unwrap();
        let limit = |t: i64| {
            let d = step(t);
            (d.limit_note, d.limit, if d.limit > 0 { (d.limit_until - T0) / SECOND } else { 0 })
        };
        // The burst crosses the safety line: 300 MHz at once, and speed comes back to 3.4 GHz,
        // not 3.5, for 15 minutes.
        let b = step(305);
        assert!(b.paused == "hot" && b.reason == "hot" && b.cap == 3200, "{b:?}");
        assert_eq!(limit(305), ("burst", 3400, 305 + 900));
        assert_eq!((step(500).cap, most(305, 905)), (3400, 3400));
        // Bursts under the limit take it 100 MHz lower each, down to 500 MHz below the
        // profile's cap (300 before 12.7.0); the wait doubles with each burst within the hour,
        // up to an hour. There a throttled reading cuts 100 MHz (12.7.0).
        assert_eq!(limit(905), ("lower", 3300, 905 + 1800));
        assert_eq!(limit(1505), ("lower", 3200, 1505 + 3600));
        assert_eq!(limit(2105), ("lower", 3100, 2105 + 3600));
        assert!(
            step(2105).paused == "throttling" && step(2105).reason == "throttling" && step(2105).cap == 3100,
            "{:?}",
            step(2105)
        );
        assert_eq!((most(905, 1505), most(1505, 2105), most(2105, 5705)), (3300, 3200, 3100));
        // Then it lifts 100 MHz every 15 minutes, once those bursts are an hour old, and the
        // hold gives the speed back.
        assert_eq!(limit(5705), ("raised", 3200, 5705 + 900));
        assert_eq!(limit(6605), ("raised", 3300, 6605 + 900));
        assert_eq!(limit(7505), ("raised", 3400, 7505 + 900));
        assert_eq!(limit(8405), ("raised", 0, 0));
        assert_eq!((most(5705, 6605), most(6605, 7505), most(7505, 8405), step(8595).cap), (3200, 3300, 3400, 3500));
        // 12.6.0 stopped 300 MHz below the profile's cap.
        let mut c = ThermalController {
            weak_cuts: true,
            v126: true,
            ..Default::default()
        };
        let (_, ds) = hold_run(&mut c, &world, 3500, 0, 2200);
        assert!(ds.iter().any(|(t, d)| *t == 2105 && d.limit_note == "again" && d.limit == 3200));

        // A burst over heat that stays (the three-minute average 2 °C above the target) counts
        // since 12.6.0: speed comes back to 3.4 GHz only. 12.5.x gave it all back.
        let warm = |t: i64| bursts_at(t, &[300], 80.0);
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        let (cap, ds) = hold_run(&mut c, &warm, 3500, 0, 900);
        assert!(cap == 3400 && ds.iter().any(|(_, d)| d.paused == "hot" && d.limit_note == "burst" && d.comfort > 79.5));
        let mut c = ThermalController {
            weak_cuts: true,
            v125: true,
            ..Default::default()
        };
        let (cap, ds) = hold_run(&mut c, &warm, 3500, 0, 900);
        assert!(cap == 3500 && ds.iter().all(|(_, d)| d.limit == 0 && d.limit_note.is_empty()) && ds.iter().any(|(_, d)| d.paused == "hot"));
        // Neither does the engine of 12.4.0 limit anything.
        let mut c = ThermalController {
            weak_cuts: true,
            v124: true,
            ..Default::default()
        };
        let (cap, ds) = hold_run(&mut c, &world, 3500, 0, 900);
        assert!(cap == 3500 && ds.iter().all(|(_, d)| d.limit == 0));
        // Never more than 500 MHz below the profile's cap: a burst at 3.0 GHz, while the hold
        // gives speed back from 2.8, limits at 3.0 GHz, not 2.9.
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        let (_, ds) = hold_run(&mut c, &|t| bursts_at(t, &[130], 77.0), 2800, 0, 400);
        let b = ds.iter().find(|(_, d)| d.limit_note == "burst").unwrap();
        assert!(b.0 == 135 && b.1.cap < 3000 && b.1.limit == 3000, "{b:?}");
    }

    /// A further cut on the throttling share needs a new throttled reading (12.5.0): two
    /// throttled readings cut once, not three times while the share decays.
    #[test]
    fn cuts_on_fresh_throttling_only() {
        let world = |t: i64| (78.0, t == 300 || t == 305);
        let cuts = |v124: bool| {
            let mut c = ThermalController {
                weak_cuts: true,
                v124,
                ..Default::default()
            };
            let (_, ds) = hold_run(&mut c, &world, 3500, 0, 420);
            ds.iter().filter(|(_, d)| matches!(d.reason, "hot" | "throttling")).map(|(t, d)| (*t, d.cap)).collect::<Vec<_>>()
        };
        assert_eq!(cuts(false), [(305, 3400)]);
        assert_eq!(cuts(true), [(305, 3400), (315, 3300), (325, 3200)]);
        // Throttling that goes on still cuts every 10 s.
        let mut c = ThermalController::default();
        let (cap, ds) = hold_run(&mut c, &|t| (78.0, t >= 300), 3500, 0, 360);
        let n = ds.iter().filter(|(_, d)| d.reason == "throttling").count();
        assert!(n >= 3 && cap <= 3200, "{n} cuts, {cap}");
    }

    /// Every burst counts where cuts buy little (12.6.0): a safety cut in a pause 30 s or more
    /// after the last takes the limit lower; one sooner is the same burst. 12.5.x counted only
    /// the cut that paused the hold.
    #[test]
    fn every_burst_counts() {
        let notes = |at: &[i64], v: u32| {
            let mut c = ThermalController {
                weak_cuts: true,
                v125: v == 125,
                v126: v == 126,
                ..Default::default()
            };
            let (_, ds) = hold_run(&mut c, &|t| bursts_at(t, at, 77.0), 3500, 0, 480);
            ds.iter()
                .filter(|(_, d)| matches!(d.reason, "hot" | "throttling"))
                .map(|(t, d)| (*t, d.cap, d.limit_note, d.limit))
                .collect::<Vec<_>>()
        };
        // A second burst 30 s after the first, the hold still paused: 3.2 GHz, the limit with it
        // (12.6.0). Since 12.7.0, with the limit in force, its throttled reading cuts 100 MHz and
        // takes the limit to 3.1 GHz.
        assert_eq!(notes(&[300, 330], 126), [(305, 3200, "burst", 3400), (335, 2900, "lower", 3200)]);
        assert_eq!(notes(&[300, 330], 125), [(305, 3200, "burst", 3400), (335, 2900, "", 3400)]);
        assert_eq!(notes(&[300, 330], 0), [(305, 3200, "burst", 3400), (335, 3100, "lower", 3100)]);
        // 15 s after it: the same burst, and its cuts 10 s apart go on without counting again
        // (12.6.0). Since 12.7.0 the 20-second average under 85 °C cuts no more, the throttled
        // reading 100 MHz.
        assert_eq!(notes(&[300, 315], 126), [(305, 3200, "burst", 3400), (315, 2900, "", 3400), (325, 2800, "", 3400)]);
        assert_eq!(notes(&[300, 315], 0), [(305, 3200, "burst", 3400), (320, 3100, "", 3400)]);
    }

    /// A session starts at the safe cap learned from earlier sessions, tries 100 MHz more after an
    /// hour without a burst, and comes back after one (12.6.0).
    #[test]
    fn learned_cap() {
        let calm = |_: i64| (77.0, false);
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        c.learn(3200, T0);
        let (cap, ds) = hold_run(&mut c, &calm, 3500, 0, 11_100);
        let step = |t: i64| ds.iter().find(|(u, _)| *u == t).unwrap().1;
        let most = |from: i64, to: i64| ds.iter().filter(|(t, _)| (from..to).contains(t)).map(|(_, d)| d.cap).max().unwrap();
        // The first decision brings 3.5 GHz down to 3.2; raises stop there for an hour.
        assert!(
            step(5).cap == 3500 && step(10).cap == 3200 && step(10).reason == "learned" && step(10).learned == 3200,
            "{:?}",
            step(10)
        );
        assert_eq!((most(10, 3600), step(3595).limit, (step(3595).limit_until - T0) / SECOND), (3200, 3200, 3600));
        // Then 3.3 GHz for an hour, 3.4 for another, and the profile's cap.
        assert_eq!((step(3600).limit_note, step(3600).limit, most(3600, 7200)), ("probe", 3300, 3300));
        assert_eq!((step(7200).limit_note, step(7200).limit, most(7200, 10_800)), ("probe", 3400, 3400));
        assert_eq!((step(10_800).limit_note, step(10_800).limit, cap), ("raised", 0, 3500));
        // A burst at 3.3 GHz brings the limit back to 3.2, and the next try waits two hours
        // (12.7.1; one before), a third four, and four at most.
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        c.learn(3200, T0);
        let (_, ds) = hold_run(&mut c, &|t| bursts_at(t, &[4000, 11_500, 26_000], 77.0), 3500, 0, 40_500);
        let step = |t: i64| ds.iter().find(|(u, _)| *u == t).unwrap().1;
        let b = step(4005);
        assert!(
            b.paused == "throttling" && b.cap == 3200 && b.limit_note == "lower" && b.limit == 3200 && (b.limit_until - T0) / SECOND == 4005 + 7200,
            "{b:?}"
        );
        let probes: Vec<i64> = ds.iter().filter(|(_, d)| d.limit_note == "probe").map(|(t, _)| *t).collect();
        assert_eq!(probes, [3600, 11_205, 25_905, 40_405]);
        assert_eq!(
            c.probe(),
            Some(Probe {
                cap: 3300,
                tries: 4,
                failed: 3,
                held: false
            })
        );
        assert_eq!([probe_wait(0), probe_wait(1), probe_wait(2), probe_wait(9)], [3600, 7200, 14_400, 14_400].map(|s| s * SECOND));
        // From earlier sessions: two probes that brought bursts make the first try wait four
        // hours; one that holds its hour starts the waits over.
        let mut c = ThermalController {
            weak_cuts: true,
            probe_wait: probe_wait(2),
            ..Default::default()
        };
        c.learn(3200, T0);
        let (_, ds) = hold_run(&mut c, &calm, 3500, 0, 18_100);
        let probes: Vec<i64> = ds.iter().filter(|(_, d)| d.limit_note == "probe").map(|(t, _)| *t).collect();
        assert_eq!(probes, [14_400, 18_000]);
        assert_eq!(
            c.probe(),
            Some(Probe {
                cap: 3300,
                tries: 1,
                failed: 0,
                held: true
            })
        );
        // 12.6.0 tried again after an hour.
        let mut c = ThermalController {
            weak_cuts: true,
            v126: true,
            ..Default::default()
        };
        c.learn(3200, T0);
        let (_, ds) = hold_run(&mut c, &|t| bursts_at(t, &[4000], 77.0), 3500, 0, 7700);
        assert_eq!(ds.iter().filter(|(_, d)| d.limit_note == "probe").map(|(t, _)| *t).collect::<Vec<_>>(), [3600, 7605]);
        // A burst at 3.2 GHz takes the limit to 3.1 for 15 minutes, then back to 3.2 for an hour
        // (12.7.0; in 12.6.0 3.2 GHz was as low as it went).
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        c.learn(3200, T0);
        let (_, ds) = hold_run(&mut c, &|t| bursts_at(t, &[1000], 77.0), 3500, 0, 6200);
        let step = |t: i64| ds.iter().find(|(u, _)| *u == t).unwrap().1;
        let b = step(1005);
        assert!(
            b.cap == 3100 && b.limit_note == "lower" && b.limit == 3100 && (b.limit_until - T0) / SECOND == 1005 + 900,
            "{b:?}"
        );
        assert_eq!((step(1905).limit_note, step(1905).limit, (step(1905).limit_until - T0) / SECOND), ("raised", 3200, 1905 + 3600));
        assert_eq!((step(5505).limit_note, step(5505).limit), ("probe", 3300));
        // The hour counts only play: 40 minutes of a paused game (the GPU at 8 W) in the middle
        // move the probe 40 minutes later, within the lag of the GPU's 20-second average.
        let mut c = ThermalController {
            weak_cuts: true,
            ..Default::default()
        };
        c.learn(3200, T0);
        let cfg = ControlConfig {
            target: 78.0,
            upper: 3500,
            floor: 2800,
        };
        let (mut cap, mut probe) = (3500, 0);
        for t in (0..6200).step_by(5) {
            let now = T0 + t * SECOND;
            let gpu_watts = if (1200..3600).contains(&t) { 8.0 } else { 85.0 };
            let d = c.step(
                now,
                &SensorSample {
                    poll: now / 1000,
                    temp: 70.0,
                    watts: 15.0,
                    gpu_watts,
                    ..Default::default()
                },
                cap,
                &cfg,
            );
            if d.limit_note == "probe" {
                probe = t;
            }
            cap = d.cap;
        }
        assert!((5960..6020).contains(&probe), "{probe}");
        // The engines before it start at the profile's cap.
        for v in [ThermalController { v125: true, ..Default::default() }, ThermalController { v124: true, ..Default::default() }] {
            let mut c = ThermalController { weak_cuts: true, ..v };
            c.learn(3200, T0);
            assert_eq!(hold_run(&mut c, &calm, 3500, 0, 60).0, 3500);
        }
    }

    /// Ten minutes of hot scenes (84 °C, the GPU at 87 W) at a learned 3.1 GHz, then the game
    /// pauses (the GPU at 9 W): where the CPU cools, the three-minute average the GPU's heat left
    /// behind cuts nothing (12.7.0); where it stays warm on work of its own, comfort cuts as before.
    #[test]
    fn pause_after_gpu_heat() {
        let run = |after: (f64, f64)| {
            let cfg = ControlConfig {
                target: 78.0,
                upper: 3500,
                floor: 2800,
            };
            let mut c = ThermalController {
                weak_cuts: true,
                ..Default::default()
            };
            c.learn(3100, T0);
            let mut cap = 3500;
            let mut ds = Vec::new();
            for t in (0..900).step_by(5) {
                let now = T0 + t * SECOND;
                let (temp, watts, gpu_watts) = if t < 600 { (84.0, 20.0, 87.0) } else { (after.0, after.1, 9.0) };
                let d = c.step(
                    now,
                    &SensorSample {
                        poll: now / 1000,
                        temp,
                        watts,
                        gpu_watts,
                        ..Default::default()
                    },
                    cap,
                    &cfg,
                );
                cap = d.cap;
                ds.push((t, d));
            }
            ds
        };
        let ds = run((58.0, 12.0));
        assert!(ds.iter().all(|(t, d)| *t < 10 || d.cap == 3100) && ds.iter().filter(|(_, d)| !d.reason.is_empty()).count() == 1);
        let held = ds.iter().filter(|(t, d)| *t < 600 && d.held && d.gpu_heat).count();
        assert!(held >= 115, "{held}");
        // The three-minute average was still 2 °C above the target when the hold ended.
        let end = ds.iter().find(|(t, d)| *t >= 600 && !d.gpu_heat).unwrap();
        assert!(end.1.comfort > 79.5 && end.1.filtered < 70.0, "{end:?}");
        // 81 °C on the CPU's own 40 W: the 20-second average stays above the target, and the
        // three-minute one, falling from 84 °C, cuts.
        let ds = run((81.0, 40.0));
        assert!(ds.iter().any(|(t, d)| *t > 600 && d.reason == "warm"));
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
        /// Throttling probability midpoint, °C (0: 86.5, fitted on the logs), and its spread
        /// (0: 3.5 °C).
        pub thr_center: f64,
        pub thr_scale: f64,
        /// Report the CPU package's and the GPU's power, as HWiNFO does, and tell the engine
        /// that cuts buy little here (12.3.0).
        pub power: bool,
        pub weak_cuts: bool,
        /// Run the engine before 12.4.0 (every cut on the 20-second average).
        pub legacy: bool,
        /// Battles: every `battle[0]` s from `battle[1]` s, `battle[2]` s long, the GPU draws
        /// `battle_w` W more (and the CPU with it). Period 0: none.
        pub battle: [f64; 3],
        pub battle_w: f64,
        pub cpu_w: f64,
        pub gpu_w: f64,
        /// Run the engine of 12.4.0 (no burst limit).
        pub v124: bool,
        /// Short bursts of CPU work (12.5.0): on average every `burst[0]` s while the GPU is
        /// busy, `burst[1]` s long, the readings `burst[2]` °C higher at 3.5 GHz and `burst[3]`
        /// °C less for each 100 MHz below. Period 0: none. `bump` is the current burst's.
        pub burst: [f64; 4],
        pub burst_left: f64,
        pub bump: f64,
        /// Run the engine of 12.5.x (a burst only on the step that pauses a hold, on a
        /// comfortable average), and start at a safe cap learned before (12.6.0; 0: none).
        pub v125: bool,
        pub learned: u32,
        /// Run the engine of 12.6.0 (the safety line cuts at the limit too; 12.7.0).
        pub v126: bool,
    }

    impl SimPlant {
        pub fn advance(&mut self, gpu_w: f64, cap: u32, epp: u32, epp0: u32) {
            let load = ((gpu_w - 5.0) / 70.0).clamp(0.0, 1.0);
            let below = (3500.0 - cap as f64) / 100.0;
            let cpu_w = 8.0 + 0.27 * gpu_w - self.k_p * below * load - self.k_e * (epp as f64 - epp0 as f64).max(0.0) / 10.0 * load;
            (self.cpu_w, self.gpu_w) = (cpu_w, gpu_w);
            self.h += (4.0 * load - self.h) / 400.0;
            let ss = 37.1 + 0.15 * gpu_w + 1.3 * cpu_w - self.direct * below * load + self.h - 4.0;
            self.t += (1.0 - (-1.0f64 / 8.0).exp()) * (ss - self.t);
        }

        pub fn read(&self, rng: &mut GoRand) -> (f64, bool) {
            let mut n = rng.norm_float64() * 2.4 - 1.2;
            if rng.float64() >= 0.72 {
                n = rng.norm_float64() * 4.2 + 4.2;
            }
            let t = (self.t + self.bump + n).round();
            let c = if self.thr_center == 0.0 { 86.5 } else { self.thr_center };
            let k = if self.thr_scale == 0.0 { 3.5 } else { self.thr_scale };
            (t, t >= 80.0 && rng.float64() < 1.0 / (1.0 + (-(t - c) / k).exp()))
        }
    }

    pub fn gaming(t: f64) -> f64 {
        if t < 60.0 {
            8.0
        } else {
            75.0 + 6.0 * (t / 37.0).sin() + 3.0 * (t / 11.0).sin()
        }
    }

    #[derive(Debug, Default, Clone)]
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
        /// Holds paused, steps that held, and the readings at each cap, as a session report
        /// keeps them (12.3.0).
        paused: usize,
        held: usize,
        by_cap: BTreeMap<u32, CapStat>,
        /// The mean cap during battles, and the mean temperature there (12.4.0).
        battle_cap: f64,
        battle_t: f64,
        /// Cuts by reason: safety (hot, throttling, spike) and comfort (warm).
        safety_cuts: usize,
        comfort_cuts: usize,
        /// Bursts started, readings of 94 °C or more, and the share of decisions under a burst
        /// limit (12.5.0).
        bursts: usize,
        hot: usize,
        limited: f64,
        /// Each session's readings per cap, for measures that compare within sessions (12.6.0).
        sessions: Vec<Vec<CapStat>>,
    }

    impl std::fmt::Display for SimResult {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(
                f,
                "mean {:.2} C, p95 {:.1}, throttling {:.2}%, cap {:.0} MHz, at floor {:.0}%, {} changes, {} held, {} paused, battles {:.0} MHz {:.1} C, cuts {} safety {} comfort, bursts {} hot {} limited {:.0}%",
                self.mean_t,
                self.p95,
                100.0 * self.throttle,
                self.mean_cap,
                100.0 * self.at_floor,
                self.writes,
                self.held,
                self.paused,
                self.battle_cap,
                self.battle_t,
                self.safety_cuts,
                self.comfort_cuts,
                self.bursts,
                self.hot,
                100.0 * self.limited
            )
        }
    }

    /// One session: HWiNFO polls every 2 s, the Auto loop decides every 5 s. Statistics skip
    /// the first two minutes.
    fn simulate(seed: i64, minutes: usize, gpu: &dyn Fn(f64) -> f64, mut s: AutoProfileSession, mut p: SimPlant, fixed: bool, recovery: bool) -> SimResult {
        let mut rng = GoRand::new(seed);
        p.t = 60.0;
        let mut ctl = ThermalController {
            recovery_off: !recovery,
            weak_cuts: p.weak_cuts,
            legacy: p.legacy,
            v124: p.v124,
            v125: p.v125,
            v126: p.v126,
            ..Default::default()
        };
        ctl.learn(p.learned, T0);
        let mut limited = 0usize;
        let mut sample = SensorSample::default();
        let mut r = SimResult {
            min_cap: s.target[0],
            ..Default::default()
        };
        let mut temps = Vec::new();
        let (mut n, mut thr, mut cnt) = (0usize, 0usize, 0usize);
        let cf = ControlConfig {
            target: s.target_temp as f64,
            upper: s.upper,
            floor: s.floor,
        };
        let (mut battle_n, mut battle_cap, mut battle_t) = (0usize, 0.0, 0.0);
        for i in 0..minutes * 60 {
            let t = i as f64;
            let in_battle = p.battle[0] > 0.0 && t >= p.battle[1] && (t - p.battle[1]).rem_euclid(p.battle[0]) < p.battle[2];
            p.advance(gpu(t) + if in_battle { p.battle_w } else { 0.0 }, s.target[0], s.target[3], s.before[3]);
            // A short burst lifts the readings for a few seconds, more at a higher cap; drawn
            // from the stream only when bursts are on, so other runs keep theirs.
            if p.burst[0] > 0.0 {
                if p.burst_left > 0.0 {
                    p.burst_left -= 1.0;
                } else if i >= 120 && p.gpu_w >= GUARD_GPU_MIN && rng.float64() < 1.0 / p.burst[0] {
                    p.burst_left = p.burst[1];
                    r.bursts += 1;
                }
                p.bump = if p.burst_left > 0.0 {
                    (p.burst[2] - p.burst[3] * (3500.0 - s.target[0] as f64) / 100.0).max(0.0)
                } else {
                    0.0
                };
            }
            if in_battle && i >= 120 {
                battle_n += 1;
                battle_cap += s.target[0] as f64;
                battle_t += p.t;
            }
            if i % 2 == 0 {
                let (temp, th) = p.read(&mut rng);
                sample = SensorSample {
                    poll: T0 / 1000 + i as i64,
                    temp,
                    throttle: th,
                    ..Default::default()
                };
                if p.power {
                    // Package power scatters about 10% around its trend in the logs.
                    sample.watts = p.cpu_w * (1.0 + 0.1 * rng.norm_float64());
                    sample.gpu_watts = p.gpu_w * (1.0 + 0.03 * rng.norm_float64());
                }
                if i >= 120 {
                    temps.push(temp);
                    if th {
                        thr += 1;
                    }
                    r.hot += (temp >= 94.0) as usize;
                    if p.power {
                        let c = r.by_cap.entry(s.target[0]).or_insert(CapStat {
                            cap: s.target[0],
                            ..Default::default()
                        });
                        c.merge(&CapStat {
                            n: 1,
                            cpu_t_sum: temp,
                            cpu_t_n: 1,
                            cpu_w_sum: sample.watts,
                            cpu_w_n: 1,
                            gpu_w_sum: sample.gpu_watts,
                            gpu_w_n: 1,
                            cpu_t_max: temp,
                            thr: th as usize,
                            ..Default::default()
                        });
                    }
                }
            }
            if i % 5 == 0 && i > 0 && !fixed {
                let d = ctl.step(T0 + i as i64 * SECOND, &sample, s.target[0], &cf);
                r.paused += !d.paused.is_empty() as usize;
                r.safety_cuts += matches!(d.reason, "hot" | "throttling" | "spike") as usize;
                r.comfort_cuts += (d.reason == "warm") as usize;
                r.held += d.held as usize;
                limited += (d.limit > 0) as usize;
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
        if battle_n > 0 {
            (r.battle_cap, r.battle_t) = (battle_cap / battle_n as f64, battle_t / battle_n as f64);
        }
        temps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        r.mean_t /= n as f64;
        r.mean_cap /= n as f64;
        r.at_floor = cnt as f64 / n as f64;
        r.p95 = temps[(0.95 * (temps.len() - 1) as f64) as usize];
        r.throttle = thr as f64 / temps.len() as f64;
        r.final_cap = s.target[0];
        r.limited = limited as f64 / (minutes * 60 / 5) as f64;
        r.sessions = vec![r.by_cap.values().copied().collect()];
        r
    }

    pub fn session(cap: u32, floor: u32, target: i32, assist: i32) -> AutoProfileSession {
        let c = AutoProfileConfig {
            cap,
            adaptive: true,
            target_temp: target,
            floor,
            epp_assist: assist,
            ..default_auto_profile()
        };
        new_auto_session(&c, [0, 0, 2, 33, 33])
    }

    fn average(seeds: i64, run: impl Fn(i64) -> SimResult) -> SimResult {
        let mut a = SimResult {
            min_cap: u32::MAX,
            ..Default::default()
        };
        let k = seeds as f64;
        for i in 0..seeds {
            let r = run(i + 1);
            a.mean_t += r.mean_t / k;
            a.p95 += r.p95 / k;
            a.throttle += r.throttle / k;
            a.mean_cap += r.mean_cap / k;
            a.at_floor += r.at_floor / k;
            a.battle_cap += r.battle_cap / k;
            a.battle_t += r.battle_t / k;
            a.writes += r.writes;
            (a.paused, a.held) = (a.paused + r.paused, a.held + r.held);
            (a.safety_cuts, a.comfort_cuts) = (a.safety_cuts + r.safety_cuts, a.comfort_cuts + r.comfort_cuts);
            (a.bursts, a.hot) = (a.bursts + r.bursts, a.hot + r.hot);
            a.limited += r.limited / k;
            for (k, v) in &r.by_cap {
                a.by_cap.entry(*k).or_insert(CapStat { cap: *k, ..Default::default() }).merge(v);
            }
            a.sessions.extend(r.sessions);
            a.min_cap = a.min_cap.min(r.min_cap);
            a.max_cap = a.max_cap.max(r.max_cap);
        }
        a.writes /= seeds as usize;
        a
    }

    pub const CALIBRATED: SimPlant = SimPlant {
        t: 0.0,
        h: 0.0,
        direct: 0.9,
        k_p: 0.47,
        k_e: 0.0,
        thr_center: 0.0,
        thr_scale: 0.0,
        power: false,
        weak_cuts: false,
        legacy: false,
        battle: [0.0; 3],
        battle_w: 0.0,
        cpu_w: 0.0,
        gpu_w: 0.0,
        v124: false,
        burst: [0.0; 4],
        burst_left: 0.0,
        bump: 0.0,
        v125: false,
        learned: 0,
        v126: false,
    };

    #[test]
    fn simulation_matches_logs_at_fixed_cap() {
        let r = average(8, |seed| simulate(seed, 30, &gaming, session(3500, 3000, 80, 0), CALIBRATED, true, true));
        assert!((81.0..=85.5).contains(&r.mean_t) && (0.25..=0.45).contains(&r.throttle), "plant drifted from the logs: {r:?}");
    }

    #[test]
    fn simulation_holds_target() {
        let fixed = average(8, |seed| simulate(seed, 30, &gaming, session(3500, 3000, 80, 0), CALIBRATED, true, true));
        let r = average(8, |seed| simulate(seed, 30, &gaming, session(3800, 2800, 78, 0), CALIBRATED, false, true));
        assert!(
            !(r.mean_t > 79.0 || r.mean_t < 74.0 || r.throttle > 0.10 || r.min_cap < 2800 || r.max_cap > 3800 || r.writes > 60),
            "{r:?}"
        );
        assert!(
            !(r.mean_t > fixed.mean_t - 4.0 || r.throttle > fixed.throttle / 3.0 || r.p95 > fixed.p95 - 4.0),
            "not clearly cooler than a fixed 3.5 GHz cap: {r:?} vs {fixed:?}"
        );
    }

    #[test]
    fn simulation_stops_at_floor() {
        let weak = SimPlant {
            direct: 0.3,
            k_p: 0.2,
            ..Default::default()
        };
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
        assert!(
            cap == 2800 && !ds[31].recovering && ds[32].recovering && ds[32].reason == "recovery-start" && (ds[32].best - 80.0).abs() <= 0.01,
            "start: cap {cap}, {:?}",
            ds[32]
        );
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
        assert!(
            !feed(&mut ok, &cf, 2800, 0, &repeat(78.0, 60), &[]).1[59].recovering,
            "recovered although the floor reaches the target"
        );
        // Recovery ends when the calm average says the target is within reach again.
        let mut cool = ThermalController::default();
        let (cap, _) = feed(&mut cool, &cf, 2800, 0, &repeat(80.0, 33), &[]);
        let (cap, ds) = feed(&mut cool, &cf, cap, 165, &repeat(70.0, 36), &[]);
        assert!(!ds.last().unwrap().recovering && cap > 2800, "cool: cap {cap}");
    }

    /// Cuts that buy little, in closed loop, the whole way: sessions run by the engine before
    /// 12.4.0 (as the user's reports were) give the per-cap readings, health::cuts_buy
    /// measures them, and the engine holds where it found little. Where cuts cool (the fitted
    /// plant: 0.9 °C and 0.47 W per 100 MHz at full load) nothing may change; where the CPU
    /// follows the GPU's heat (a tenth of that), the hold must keep the speed for little heat.
    #[test]
    fn simulation_cuts_that_buy_little() {
        let lighter = |t: f64| gaming(t) - 15.0;
        let rare = |p: SimPlant| SimPlant { thr_center: 95.0, power: true, ..p };
        for (name, gpu, p, little) in [
            ("cuts cool", &gaming as &dyn Fn(f64) -> f64, rare(CALIBRATED), Some(false)),
            ("cuts cool, lighter load", &lighter, rare(CALIBRATED), Some(false)),
            ("cuts cool, throttling", &gaming, SimPlant { power: true, ..CALIBRATED }, Some(false)),
            (
                "the GPU's heat",
                &lighter,
                rare(SimPlant {
                    direct: 0.06,
                    k_p: 0.03,
                    ..CALIBRATED
                }),
                Some(true),
            ),
            (
                "a third of the fitted cooling",
                &lighter,
                rare(SimPlant {
                    direct: 0.3,
                    k_p: 0.15,
                    ..CALIBRATED
                }),
                None,
            ),
        ] {
            let run = |p: SimPlant| average(8, |seed| simulate(seed, 60, gpu, session(3500, 2800, 78, 0), p, false, true));
            let before = run(SimPlant { legacy: true, ..p });
            let sessions: Vec<&[CapStat]> = before.sessions.iter().map(|s| s.as_slice()).collect();
            let buy = health::cuts_buy(&sessions).unwrap();
            let (now, held) = (run(p), run(SimPlant { weak_cuts: buy.little(), ..p }));
            eprintln!("{name}: {buy:?}\n  before {before}\n  now    {now}\n  held   {held}");
            assert!(little.is_none_or(|l| l == buy.little()), "{name}: {buy:?}");
            if buy.little() {
                // The burst limit (12.5.0) takes about 40 MHz of that here: the plant's own
                // scatter pauses the hold now and then.
                assert!(held.writes * 4 < before.writes && held.mean_cap > before.mean_cap + 200.0, "{name}: {before} -> {held}");
                assert!(held.mean_t < before.mean_t + 0.5 && held.throttle <= before.throttle + 0.002, "{name}: {before} -> {held}");
            } else {
                assert!(held.held == 0 && held.mean_t == now.mean_t, "{name}");
            }
        }
    }

    /// Comfort and safety (12.4.0), against the engine before, with a two-minute battle every
    /// ten minutes (the GPU 12 W busier, and the CPU with it). Where throttling is rare, as in
    /// this laptop's recent sessions, the battles keep more speed and the cap changes less,
    /// while the mean stays at or under the target; where it is common (the fitted plant),
    /// throttling decides and little changes.
    #[test]
    fn simulation_comfort_and_safety() {
        let lighter = |t: f64| gaming(t) - 15.0;
        let battles = |p: SimPlant| SimPlant {
            battle: [600.0, 300.0, 120.0],
            battle_w: 12.0,
            ..p
        };
        for (name, gpu, p) in [
            ("throttling common", &gaming as &dyn Fn(f64) -> f64, battles(CALIBRATED)),
            ("cuts cool", &gaming, battles(SimPlant { thr_center: 95.0, ..CALIBRATED })),
            ("cuts cool, lighter load", &lighter, battles(SimPlant { thr_center: 95.0, ..CALIBRATED })),
            (
                "a third of that",
                &lighter,
                battles(SimPlant {
                    direct: 0.3,
                    k_p: 0.15,
                    thr_center: 95.0,
                    ..CALIBRATED
                }),
            ),
            (
                "the GPU's heat",
                &lighter,
                battles(SimPlant {
                    direct: 0.06,
                    k_p: 0.03,
                    thr_center: 95.0,
                    ..CALIBRATED
                }),
            ),
        ] {
            let run = |legacy: bool| average(8, |seed| simulate(seed, 60, gpu, session(3500, 2800, 78, 0), SimPlant { legacy, ..p }, false, true));
            let (old, new) = (run(true), run(false));
            eprintln!("{name}\n  before {old}\n  now    {new}");
            if name == "throttling common" {
                assert!((new.mean_t - old.mean_t).abs() < 0.3 && new.throttle <= old.throttle + 0.005, "{name}: {old} -> {new}");
                continue;
            }
            assert!(new.battle_cap > old.battle_cap + 25.0 && new.mean_cap > old.mean_cap + 25.0, "{name}: {old} -> {new}");
            assert!(new.writes * 4 < old.writes * 3, "{name}: {old} -> {new}");
            assert!(
                new.mean_t <= 78.1 && new.mean_t < old.mean_t + 1.0 && new.throttle <= old.throttle + 0.006,
                "{name}: {old} -> {new}"
            );
        }
    }

    /// Short bursts (12.5.0), against 12.4.0 and 12.6.0, where cuts buy little (the GPU's heat,
    /// the hold on), eight one-hour sessions each: a burst of CPU work every five minutes on
    /// average lifts the readings 17 °C for ten seconds at 3.5 GHz. How much less it lifts them
    /// at lower caps is what the first 12.4.0 session could not measure (it suggests a lot), so
    /// the limit must pay off where bursts shrink with the cap and cost little where they do
    /// not, or where there are none (the plant's own scatter still pauses the hold). Throttling
    /// here starts near 81 °C, as fitted on the first logs, so it is common at every cap. There
    /// 12.7.0, which answers it, runs 27 to 39 MHz under 12.6.0 where there are bursts (7 over
    /// without), with less throttling, as many hot readings or fewer, and about half the
    /// changes; 176 MHz under 12.4.0 at most, where bursts do not depend on the cap.
    #[test]
    fn simulation_short_bursts() {
        let lighter = |t: f64| gaming(t) - 15.0;
        let gpu_heat = SimPlant {
            direct: 0.06,
            k_p: 0.03,
            thr_center: 95.0,
            power: true,
            weak_cuts: true,
            ..CALIBRATED
        };
        for (name, burst) in [
            ("no bursts", [0.0; 4]),
            ("bursts that do not depend on the cap", [300.0, 10.0, 17.0, 0.0]),
            ("bursts 1 C lower per 100 MHz", [300.0, 10.0, 17.0, 1.0]),
            ("bursts 3 C lower per 100 MHz", [300.0, 10.0, 17.0, 3.0]),
        ] {
            let run = |v124: bool, v126: bool| {
                average(8, |seed| {
                    simulate(seed, 60, &lighter, session(3500, 2800, 78, 0), SimPlant { v124, v126, burst, ..gpu_heat }, false, true)
                })
            };
            let (old, v126, new) = (run(true, false), run(false, true), run(false, false));
            eprintln!("{name}\n  12.4.0 {old}\n  12.6.0 {v126}\n  now    {new}");
            // Against 12.6.0: never more throttling, hot readings or heat, at most 70 % of the
            // changes, and never more than 40 MHz of mean cap.
            assert!(
                new.throttle <= v126.throttle + 0.0005 && new.hot <= v126.hot && new.mean_t <= v126.mean_t + 0.05,
                "{name}: {v126} -> {new}"
            );
            assert!(new.writes * 10 <= v126.writes * 7 && new.mean_cap > v126.mean_cap - 40.0, "{name}: {v126} -> {new}");
            // Against 12.4.0: never more than 200 MHz, and never more heat, throttling or changes.
            assert!(new.mean_cap > old.mean_cap - 200.0 && new.writes <= old.writes, "{name}: {old} -> {new}");
            assert!(
                new.throttle <= old.throttle + 0.0005 && new.mean_t <= old.mean_t + 0.1 && new.hot <= old.hot + 2,
                "{name}: {old} -> {new}"
            );
            // Where bursts shrink with the cap, clearly fewer hot readings and less throttling.
            if burst[3] >= 1.0 {
                assert!(new.hot * 100 <= old.hot * 85 && new.throttle < old.throttle, "{name}: {old} -> {new}");
            }
            if burst[3] >= 3.0 {
                assert!(
                    new.hot * 10 <= old.hot * 7 && new.throttle <= old.throttle - 0.002 && new.writes * 10 <= old.writes * 7,
                    "{name}: {old} -> {new}"
                );
            }
        }
    }

    /// The safe cap (12.6.0), in closed loop: eight one-hour sessions give the per-cap
    /// throttling, health::safe_cap reads it, and eight more start at what it found. Where the
    /// plant throttles near 86 °C, as fitted, every cap throttles alike and nothing may be
    /// learned. Where it throttles only near 97 °C and steeply, as in this laptop's last
    /// sessions, bursts that shrink 3 °C per 100 MHz must teach a cap that takes away much of
    /// the throttling and of the hot readings for about 100 MHz, and keep teaching it; bursts
    /// that do not depend on the cap, or only 1 °C per 100 MHz, teach nothing. With 12.7.0's
    /// first sessions, which cut less, that cap is 3.3 GHz: 7 of 3599 readings there throttled,
    /// just under 1 in 500 (12.6.0 had taught 3.2 GHz, and 3.2 GHz in the 1 °C world, which it
    /// undid a round later).
    #[test]
    fn simulation_safe_cap() {
        use crate::policy::session_report::Report;
        let lighter = |t: f64| gaming(t) - 15.0;
        let gpu_heat = SimPlant {
            direct: 0.06,
            k_p: 0.03,
            thr_center: 95.0,
            power: true,
            weak_cuts: true,
            ..CALIBRATED
        };
        let steep = SimPlant {
            thr_center: 97.0,
            thr_scale: 1.0,
            ..gpu_heat
        };
        let reports = |r: &SimResult| {
            r.sessions
                .iter()
                .map(|s| Report {
                    game: "g".into(),
                    by_cap: s.clone(),
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        for (name, p, burst, want) in [
            ("fitted throttling, no bursts", gpu_heat, [0.0; 4], None),
            ("fitted throttling, bursts 3 C lower per 100 MHz", gpu_heat, [300.0, 10.0, 17.0, 3.0], None),
            ("steep throttling, no bursts", steep, [0.0; 4], None),
            ("steep throttling, bursts that do not depend on the cap", steep, [300.0, 10.0, 17.0, 0.0], None),
            ("steep throttling, bursts 1 C lower per 100 MHz", steep, [300.0, 10.0, 17.0, 1.0], None),
            ("steep throttling, bursts 3 C lower per 100 MHz", steep, [300.0, 10.0, 17.0, 3.0], Some(3300)),
        ] {
            let run = |learned: u32| average(8, |seed| simulate(seed, 60, &lighter, session(3500, 2800, 78, 0), SimPlant { burst, learned, ..p }, false, true));
            let first = run(0);
            let r = reports(&first);
            let safe = health::safe_cap(&r.iter().collect::<Vec<_>>());
            let start = safe.and_then(|s| s.start(3500, 2800));
            eprintln!("{name}: {safe:?}\n  first   {first}");
            assert_eq!(start, want, "{name}");
            let Some(cap) = start else { continue };
            let then = run(cap);
            eprintln!("  learned {then}");
            assert!(
                then.mean_cap > first.mean_cap - 100.0 && then.mean_t <= first.mean_t && then.writes < first.writes,
                "{name}: {first} -> {then}"
            );
            assert!(then.throttle <= first.throttle * 0.6 && then.hot * 100 <= first.hot * 55, "{name}: {first} -> {then}");
            // With those sessions added, it holds.
            let mut all = r.clone();
            all.extend(reports(&then));
            assert_eq!(health::safe_cap(&all.iter().collect::<Vec<_>>()).map(|s| s.cap), Some(cap), "{name}");
        }
    }

    /// Throttling, not the GPU's heat (12.7.0), against 12.6.0, both starting at a learned
    /// 3.2 GHz. Throttling comes only near 97 °C and steeply, as in this laptop's last sessions,
    /// and where the GPU draws 7 W more than in the other worlds its heat alone holds the
    /// CPU's average near 81 °C, as in the hot scenes of 2026-12-11. There 12.6.0 cut on every
    /// crossing of the safety line and gave the speed back: about 60 changes an hour and a
    /// quarter to two fifths of it at the minimum cap. 12.7.0 makes a third to a quarter of the
    /// changes, sits at the minimum a third as long or less and keeps 35 to 70 MHz more. Where
    /// bursts shrink 3 °C per 100 MHz, as the per-cap throttling of those sessions says, it
    /// throttles no more; where they shrink 1 °C or not at all, 0.07 and 0.17 points more.
    #[test]
    fn simulation_gpu_heat() {
        let steep = SimPlant {
            direct: 0.06,
            k_p: 0.03,
            thr_center: 97.0,
            thr_scale: 1.0,
            power: true,
            weak_cuts: true,
            learned: 3200,
            ..CALIBRATED
        };
        for (name, gpu_w, burst) in [
            ("hot, bursts 3 C lower per 100 MHz", -8.0, [300.0, 10.0, 17.0, 3.0]),
            ("hot, bursts 1 C lower per 100 MHz", -8.0, [300.0, 10.0, 17.0, 1.0]),
            ("hot, bursts that do not depend on the cap", -8.0, [300.0, 10.0, 17.0, 0.0]),
            ("hot, no bursts", -8.0, [0.0; 4]),
            ("usual, bursts 3 C lower per 100 MHz", -15.0, [300.0, 10.0, 17.0, 3.0]),
        ] {
            let gpu = move |t: f64| gaming(t) + gpu_w;
            let run = |v126: bool| average(8, |seed| simulate(seed, 60, &gpu, session(3500, 2800, 78, 0), SimPlant { burst, v126, ..steep }, false, true));
            let (old, new) = (run(true), run(false));
            eprintln!("{name}\n  12.6.0 {old}\n  now    {new}");
            assert!(
                new.mean_t <= old.mean_t + 0.1 && new.writes * 3 <= old.writes * 2 && new.mean_cap >= old.mean_cap,
                "{name}: {old} -> {new}"
            );
            if gpu_w > -10.0 {
                assert!(new.at_floor * 1.5 <= old.at_floor && new.mean_cap > old.mean_cap + 30.0, "{name}: {old} -> {new}");
            }
            if burst[3] >= 3.0 {
                assert!(new.throttle <= old.throttle + 0.0002 && new.hot * 100 <= old.hot * 105 + 300, "{name}: {old} -> {new}");
            } else {
                assert!(new.throttle <= old.throttle + 0.002, "{name}: {old} -> {new}");
            }
        }
    }

    /// On a plant like this laptop's first adaptive sessions (2026-11-29): at 2.8 to 3.0 GHz the
    /// average moved only about 0.8 °C, 78 °C was out of reach at the floor, and throttling was
    /// rare. Recovery must give speed back for a bounded temperature cost.
    #[test]
    fn simulation_speed_recovery() {
        let flat = SimPlant {
            direct: 0.3,
            k_p: 0.2,
            thr_center: 101.0,
            ..Default::default()
        };
        let run = |p: SimPlant, on: bool| average(6, |seed| simulate(seed, 30, &gaming, session(3500, 2800, 78, 0), p, false, on));
        let (off, on) = (run(flat, false), run(flat, true));
        assert!(
            !(off.mean_t < 79.5 || on.mean_cap < off.mean_cap + 50.0 || on.mean_t > off.mean_t + 1.0 || on.throttle > off.throttle + 0.01),
            "off {off:?} | on {on:?}"
        );
        // Where throttling is common at those temperatures, recovery must not take hold.
        let hot = SimPlant { thr_center: 82.0, ..flat };
        let (off_hot, on_hot) = (run(hot, false), run(hot, true));
        assert!(on_hot.mean_cap <= off_hot.mean_cap + 60.0, "recovery took hold despite throttling: {on_hot:?} vs {off_hot:?}");
    }
}
