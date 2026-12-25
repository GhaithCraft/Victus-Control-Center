//! Per-game preferences and comparable-play evidence. A profile cap is always
//! an upper bound. The thermal controller has priority over any FPS decision.
use super::{
    activity::{classify, Breakdown, Phase, Reading},
    auto_profile::AutoProfileConfig,
    frame_stream::{Frames, Stream},
    governor::{Governor, Mode, Outcomes},
    sample::{finite, SensorSample},
    session_report::Report,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Key {
    Goal,
    Limit,
    Generation,
    Learn,
    Resolution,
    Quality,
    Scaling,
    Power,
    Tools,
    Capture,
}
use Key::*;
pub const KEYS: [Key; 10] = [
    Goal, Limit, Generation, Learn, Resolution, Quality, Scaling, Power, Tools, Capture,
];
pub(super) const GOALS: [u32; 21] = [
    30, 40, 45, 48, 50, 60, 72, 75, 80, 85, 90, 95, 100, 110, 120, 138, 144, 160, 165, 180, 240,
];
impl Key {
    pub fn title(self) -> &'static str {
        match self {
            Goal => "Target FPS",
            Limit => "FPS control",
            Generation => "Frame generation",
            Learn => "CPU strategy",
            Resolution => "Game resolution",
            Quality => "Graphics preset",
            Scaling => "Upscaling / AA",
            Power => "Laptop mode",
            Tools => "Companion policy",
            Capture => "Frame detail",
        }
    }
    pub fn items(self) -> Vec<String> {
        let names: &[&str] = match self {
            Goal => return GOALS.iter().map(|v| format!("{v} FPS")).collect(),
            Limit => &["RTSS per game", "Measure only"],
            Generation => &[
                "Unspecified",
                "Off",
                "On · final FPS",
                "On · base FPS ×2",
                "On · base FPS ×3",
                "On · base FPS ×4",
            ],
            Learn => &["Efficiency", "Balanced", "Performance", "Heat only"],
            Resolution => &[
                "Use display mode",
                "1280 × 720",
                "1600 × 900",
                "1920 × 1080",
                "1920 × 1200",
                "2560 × 1440",
                "2560 × 1600",
                "3200 × 1800",
                "3840 × 2160",
                "Custom A",
                "Custom B",
            ],
            Quality => &[
                "Unspecified",
                "Low",
                "Medium",
                "High",
                "Very high",
                "Ultra",
                "Custom A",
                "Custom B",
                "Custom C",
            ],
            Scaling => &[
                "Unspecified",
                "Native",
                "DLAA",
                "DLSS Quality",
                "DLSS Balanced",
                "DLSS Performance",
                "DLSS Ultra Perf.",
                "FSR",
                "XeSS",
                "Other",
            ],
            Power => &["Windows plan", "Quiet", "Balanced", "Performance", "Custom"],
            Tools => &["All enabled", "Eco · as needed", "Eco + overlay", "Eco + MSI"],
            Capture => &["RTSS frames", "Sensor polls only"],
        };
        names.iter().map(|s| s.to_string()).collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preferences {
    pub fps: u32,
    pub monitor_only: bool,
    pub generation: usize,
    pub thermal_only: bool,
    /// 0 preserves the former Balanced choice. HeatOnly wins for old files.
    pub strategy: usize,
    pub resolution: usize,
    pub quality: usize,
    pub scaling: usize,
    pub power: usize,
    pub tools: usize,
    pub polls_only: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            fps: 90,
            monitor_only: false,
            generation: 0,
            thermal_only: false,
            strategy: 0,
            resolution: 0,
            quality: 0,
            scaling: 0,
            power: 0,
            tools: 0,
            polls_only: false,
        }
    }
}
impl Preferences {
    pub fn index(self, k: Key) -> usize {
        match k {
            Goal => GOALS.iter().position(|&n| n == self.fps).unwrap_or(10),
            Limit => self.monitor_only as usize,
            Generation => self.generation,
            Learn => match self.mode() {
                Mode::Efficiency => 0,
                Mode::Balanced => 1,
                Mode::Performance => 2,
                Mode::HeatOnly => 3,
            },
            Resolution => self.resolution,
            Quality => self.quality,
            Scaling => self.scaling,
            Power => self.power,
            Tools => self.tools,
            Capture => self.polls_only as usize,
        }
    }
    pub fn valid(self) -> bool {
        self.strategy <= 2 && GOALS.contains(&self.fps) && KEYS.into_iter().all(|k| self.index(k) < k.items().len())
    }
    pub fn set(&mut self, k: Key, n: usize) {
        if n >= k.items().len() {
            return;
        }
        match k {
            Goal => self.fps = GOALS[n],
            Limit => self.monitor_only = n != 0,
            Generation => self.generation = n,
            Learn => {
                self.thermal_only = n == 3;
                self.strategy = match n {
                    0 => 1,
                    2 => 2,
                    _ => 0,
                };
            }
            Resolution => self.resolution = n,
            Quality => self.quality = n,
            Scaling => self.scaling = n,
            Power => self.power = n,
            Tools => self.tools = n,
            Capture => self.polls_only = n != 0,
        }
    }
    pub fn label(self, k: Key) -> String {
        k.items().get(self.index(k)).cloned().unwrap_or_else(|| "Unknown".into())
    }
    /// Mapping is explicit. A high reading never implies frame generation.
    pub fn multiple(self) -> u32 {
        match self.generation {
            3 => 2,
            4 => 3,
            5 => 4,
            _ => 1,
        }
    }
    pub fn target(self) -> u32 {
        (self.fps / self.multiple()).max(1)
    }
    pub fn flags(self, global: [bool; 3], fallback: bool) -> [bool; 3] {
        if self.tools == 0 {
            return global;
        }
        [
            global[0],
            global[1] && (!self.monitor_only || !self.polls_only || self.tools == 2 || fallback),
            global[2] && self.tools == 3,
        ]
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Context {
    pub prefs: Preferences,
    pub display: String,
    pub driver: String,
    pub plan: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub omen: String,
    pub cpu: AutoProfileConfig,
    pub limit: String,
    pub mixed: bool,
}
impl Context {
    pub fn matches(&self, b: &Self) -> bool {
        !self.mixed && !b.mixed && self.omen != "Unconfirmed" && self == b
    }
    pub fn resolution(&self) -> String {
        if self.prefs.resolution == 0 {
            self.display.clone()
        } else {
            self.prefs.label(Resolution)
        }
    }
    pub fn name(&self) -> String {
        format!(
            "{} · {} · {} · FG {} · {} FPS · {} · {}",
            self.resolution(),
            self.prefs.label(Quality),
            self.prefs.label(Scaling),
            self.prefs.label(Generation),
            self.prefs.fps,
            self.driver,
            if !self.omen.is_empty() {
                format!("OMEN {}",self.omen)
            } else if self.prefs.power == 0 {
                self.plan.clone()
            } else {
                self.prefs.label(Power)
            }
        )
    }
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Vram {
    pub polls: u32,
    pub high: u32,
    pub longest: u32,
    pub peak: f64,
    pub rising: bool,
    pub near_stalls: u64,
}
impl Vram {
    pub fn warn(&self) -> bool {
        self.longest >= 6 || self.near_stalls >= 2 || (self.rising && self.peak >= 95.)
    }
    /// Whether hitches gathered in the readings with full memory: at least three, and twice the
    /// share chance alone would put there. `hitches`: all hitches matched to a reading.
    pub fn linked(&self, hitches: u64) -> bool {
        self.near_stalls >= 3
            && self.high > 0
            && self.near_stalls as f64 * self.polls as f64 >= 2. * self.high as f64 * hitches as f64
    }
    pub fn text(&self) -> String {
        if self.polls == 0 {
            return "No VRAM samples".into();
        }
        let state = if self.longest >= 6 {
            "sustained"
        } else if self.high > 0 {
            "brief"
        } else {
            "below 95%"
        };
        format!(
            "{:.1}% peak · {state} · {} of {} polls ≥95%{}{}",
            self.peak,
            self.high,
            self.polls,
            if self.rising { " · rising" } else { "" },
            if self.near_stalls > 0 {
                format!(" · {} nearby hitches", self.near_stalls)
            } else {
                String::new()
            }
        )
    }
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Bucket {
    pub cap: u32,
    pub gpu_w: u32,
    pub load: u32,
    pub rtss: bool,
    pub raw: bool,
    pub n: u32,
    pub fps: f64,
    pub lows: f64,
    pub low_n: u32,
    pub cpu_w: f64,
    pub temp: f64,
    pub throttled: u32,
    pub stalls: u64,
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Trial {
    pub cap: u32,
    pub n: u32,
    pub throttled: u32,
    pub visits: u32,
    pub bursts: u32,
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Analysis {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<super::center::Study>,
    pub context: Context,
    pub frames: Frames,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phases: Option<Breakdown>,
    pub tests: Outcomes,
    pub possible_limit: Option<u32>,
    pub vram: Vram,
    pub groups: Vec<Bucket>,
    pub trials: Vec<Trial>,
    pub play: u32,
    pub reached: u32,
    pub above: u32,
    pub longest_above: u32,
    pub measured: f64,
    /// PresentMon poll and adjacent contiguous RTSS frame window, same game.
    pub paired_windows: u32,
    pub different_windows: u32,
    pub paired_present_sum: f64,
    pub paired_rtss_sum: f64,
    pub learned: Option<u32>,
    pub guard_steps: u32,
}
impl Analysis {
    pub fn average(&self) -> Option<f64> {
        (self.play > 0).then(|| self.measured / self.play as f64)
    }
    pub fn disagreement(&self) -> bool {
        self.paired_windows >= 12 && self.different_windows as f64 >= 0.75 * self.paired_windows as f64
    }
    pub fn excess(&self) -> bool {
        self.longest_above >= 6
    }
}
#[derive(Default, Clone, Debug)]
pub struct Live {
    pub ctx: Context,
    pub stream: Stream,
    /// Hitches between the last two readings.
    pub hitches: u64,
    pub learned: Option<u32>,
    data: Analysis,
    groups: BTreeMap<(u32, u32, u32, bool, bool), Bucket>,
    trials: BTreeMap<u32, Trial>,
    last_poll: i64,
    last_cap: u32,
    streak: u32,
    over: u32,
    vram: Vec<f64>,
    pub governor: Governor,
    pub lab: Option<super::center::Lab>,
    pub workload: super::center::Load,
    /// The program behind an external workload.
    pub rival: Option<String>,
    prev_vram: Option<bool>,
    candidate: Option<(u32, u32)>,
    last_focus: Option<bool>,
    switched: bool,
    /// The last two minutes of play: whether more CPU speed could have helped each reading.
    wanting: std::collections::VecDeque<bool>,
}
impl Live {
    pub fn new(ctx: Context, learned: Option<u32>) -> Self {
        Self {
            ctx,
            learned,
            ..Self::default()
        }
    }
    pub fn burst(&mut self, cap: u32) {
        let t = self.trials.entry(cap).or_default();
        t.cap = cap;
        t.bursts += 1;
    }
    pub fn note_focus(&mut self, focus: Option<bool>) {
        if self.last_focus != focus || focus.is_none() {
            self.switched = true;
            self.stream.activity.interrupt();
            self.candidate = None;
            self.governor.reset_window();
            self.governor.recount_calm();
        }
        self.last_focus = focus;
    }
    pub fn observe(&mut self, x: &SensorSample, game: &str, cap: u32) {
        self.observe_focus(x, game, cap, Some(true));
    }
    pub fn observe_focus(&mut self, x: &SensorSample, game: &str, cap: u32, focus: Option<bool>) {
        if x.poll <= self.last_poll {
            return;
        }
        let continuous = self.last_poll > 0 && x.poll - self.last_poll <= 8;
        self.last_poll = x.poll;
        self.governor.sensor(x, continuous, cap);
        let managed = self.lab.as_ref().is_some_and(|l| l.options.managed());
        let (duration, frames, slow) = self.stream.window_stats(self.ctx.prefs.target());
        self.note_focus(focus);
        let changed = std::mem::take(&mut self.switched) && continuous;
        let phase = classify(x, game, focus);
        let interval = self.stream.activity.close(phase, Reading::from_sample(x, game, cap), continuous);
        let mem = x.vram_pct.filter(|v| finite(*v, 0.1, 100.)).map(|v| v >= 95.);
        let pressure = mem.filter(|n| self.prev_vram == Some(*n));
        self.prev_vram = mem;
        if let Some(lab) = &mut self.lab {
            lab.load = self.workload;
            lab.tracker.program = self.rival.clone();
            lab.eligible = false;
            let a = &mut lab.tracker.impact;
            if self.workload == super::center::Load::Unknown {
                a.missing += 1;
            } else {
                a.sampled += 1;
            }
            a.throttled += x.throttle as u32;
            if phase == Phase::Play {
                a.excluded += 1;
            }
            let play = interval == Phase::Play;
            let class = if play { self.workload } else { super::center::Load::Unknown };
            let clear = class == super::center::Load::Clear;
            let high = pressure.filter(|_| clear);
            lab.tracker.window(
                self.stream.activity.events(),
                class,
                high,
                if play { duration } else { 0 },
                if play { frames } else { 0 },
                x.game_fps(game).filter(|_| play),
                self.ctx.prefs.target() as f64,
            );
            if play {
                lab.tracker.slow(class, high, slow);
            }
            if !clear || !continuous || changed || x.throttle || self.ctx.mixed || self.ctx.omen == "Unconfirmed" {
                lab.reset();
            }
        }
        let same_cap = self.last_cap == cap;
        let rate = self
            .stream
            .window_rate()
            .filter(|_| continuous && same_cap && interval == Phase::Play && !x.from_rtss());
        let raw = self.stream.take_low().filter(|_| continuous && self.last_cap == cap && interval == Phase::Play);
        if let (Some(lab), Some(n)) = (&mut self.lab, raw) {
            lab.tracker.low(self.workload, n);
        }
        let stalls = self.stream.associate(x, cap, continuous);
        self.hitches = stalls;
        let d = &mut self.data;
        if !continuous {
            self.streak = 0;
            self.over = 0;
            self.candidate = None;
        }
        if let Some(v) = x.vram_pct.filter(|v| finite(*v, 0.1, 100.0)) {
            self.vram.push(v);
            d.vram.polls += 1;
            d.vram.peak = d.vram.peak.max(v);
            if v >= 95. {
                self.streak += 1;
                d.vram.high += 1;
                d.vram.longest = d.vram.longest.max(self.streak);
                d.vram.near_stalls += stalls;
            } else {
                self.streak = 0
            }
        } else {
            self.streak = 0
        }
        let t = self.trials.entry(cap).or_default();
        t.cap = cap;
        t.n += 1;
        t.throttled += x.throttle as u32;
        if self.last_cap != cap || !continuous {
            t.visits += 1;
            self.last_cap = cap;
        }
        let Some(fps) = x.game_fps(game).filter(|_| phase == Phase::Play && !changed) else {
            if let Some(l) = &mut self.lab {
                l.reset();
            }
            self.over = 0;
            self.candidate = None;
            self.governor.reset_window();
            return;
        };
        let goal = self.ctx.prefs.target() as f64;
        d.play += 1;
        d.measured += fps;
        let reached = fps >= goal * 0.97;
        // A GPU at full load sets the pace itself. A hitch may be the CPU's.
        self.wanting.push_back(!reached && !(x.gpu_usage >= 95.) || stalls > 0);
        if self.wanting.len() > 24 {
            self.wanting.pop_front();
        }
        d.reached += reached as u32;
        if fps > goal * 1.05 {
            self.over += 1;
            d.above += 1;
            d.longest_above = d.longest_above.max(self.over)
        } else {
            self.over = 0
        }
        if let Some(rtss) = rate.filter(|v|finite(*v, 1., 1000.)) {
            d.paired_windows += 1;
            d.paired_present_sum += fps;
            d.paired_rtss_sum += rtss;
            if (fps - rtss).abs() > fps.max(rtss) * 0.20 {
                d.different_windows += 1;
                if let Some(lab) = &mut self.lab {
                    lab.reset();
                }
                // Do not learn a lower CPU ceiling from mismatched counters.
                self.candidate = None;
                self.governor.reset_window();
                return;
            }
        }
        let low = raw.or_else(|| x.fps_low_window.filter(|v| !x.from_rtss() && finite(*v, 1., 1000.)));
        if !finite(x.temp, 1., 125.) || !finite(x.watts, 0.1, 300.) || cap == 0 || self.ctx.mixed || self.ctx.omen == "Unconfirmed" {
            if let Some(l) = &mut self.lab {
                l.reset();
            }
            self.candidate = None;
            self.governor.reset_window();
            return;
        }
        if let Some(lab) = &mut self.lab {
            let clean = interval == Phase::Play
                && self.workload == super::center::Load::Clear
                && !x.throttle
                && !d.disagreement()
                && !d.excess()
                && !self.ctx.mixed
                && self.ctx.omen != "Unconfirmed"
                && x.gpu_limit_heat != Some(true)
                && !mem.unwrap_or(false);
            if clean && !same_cap && continuous {
                // A transition window may contain frames from both arms.
                if managed {
                    return;
                }
            } else if let Some(v) = low.filter(|_| clean) {
                lab.tracker.impact.eligible += 1;
                lab.tracker.impact.excluded = lab.tracker.impact.excluded.saturating_sub(1);
                lab.sample(
                    super::center::Sample {
                        at: x.poll,
                        cap,
                        fps,
                        low: v,
                        load: x.gpu_usage,
                        gpu_w: x.gpu_watts,
                        watts: x.watts,
                        temp: x.temp,
                        slow_ms: slow as f64 / 1000.,
                        duration,
                        raw: raw.is_some(),
                        rtss: x.from_rtss(),
                        cpu_busy: finite(x.p_clock, cap as f64 * 0.93, 6000.),
                    },
                    self.ctx.cpu.target_temp as f64,
                    goal,
                );
            } else {
                lab.reset();
                if managed {
                    self.governor.reset_window();
                    return;
                }
            }
        }
        // A raw time window across a cap change belongs to neither test arm.
        if !same_cap && continuous && self.governor.testing_raw() {
            return;
        }
        self.governor.play(x, low, raw.is_some(), stalls, goal as u32);
        if let Some(limit) = self.governor.plateau {
            let count = self.candidate.filter(|v| v.0 == limit).map_or(1, |v| v.1 + 1);
            self.candidate = Some((limit, count));
            if count >= 3 {
                d.possible_limit = Some(limit);
            }
        } else {
            self.candidate = None;
            if d.possible_limit.is_some_and(|n| fps > n as f64 * 1.05) {
                d.possible_limit = None;
            }
        }
        let k = (
            cap,
            x.gpu_watts as u32 / 5 * 5,
            (x.gpu_usage.min(99.99) as u32) / 10 * 10,
            x.from_rtss(),
            raw.is_some(),
        );
        let b = self.groups.entry(k).or_insert_with(|| Bucket {
            cap,
            gpu_w: k.1,
            load: k.2,
            rtss: k.3,
            raw: k.4,
            ..Default::default()
        });
        b.n += 1;
        b.fps += fps;
        b.temp += x.temp;
        b.cpu_w += x.watts;
        b.throttled += x.throttle as u32;
        b.stalls += stalls;
        if let Some(v) = low {
            b.lows += v;
            b.low_n += 1
        }
    }
    /// Start from matched evidence only when the stored profile and live
    /// session agree. The user's upper bound stays in the restoration journal.
    pub fn starting_cap(&self) -> u32 {
        let c = &self.ctx;
        if c.cpu.adaptive && c.cpu.class1_cap == 0 && !c.mixed && c.omen != "Unconfirmed" && matches!(c.prefs.mode(), Mode::Efficiency | Mode::Balanced) {
            if let Some(n) = self.learned.filter(|v| *v >= c.cpu.floor && *v <= c.cpu.cap && *v % 100 == 0) {
                return n;
            }
        }
        c.cpu.cap
    }
    pub fn guide(&mut self, current: u32, thermal: u32, floor: u32) -> u32 {
        if self.data.disagreement() {
            self.governor.reset_window();
        }
        if let Some(l) = &self.lab {
            self.governor.separate_trials = l.options.managed();
            self.governor.suppress_raise = l.options.managed() && (l.in_trial() || !l.eligible);
        }
        let baseline = self.governor.guide(&self.ctx, self.learned, current, thermal, floor);
        let next = if let Some(l) = &mut self.lab {
            let v = l.choose(current, thermal, baseline, &self.ctx).clamp(floor, thermal.max(floor));
            if v != baseline {
                self.governor.reason = if v < current {
                    "v15-test-down"
                } else if v > current {
                    "v15-restore"
                } else {
                    "v15-hold"
                };
            }
            v
        } else {
            baseline
        };
        if next != thermal {
            self.data.guard_steps += 1;
        }
        next
    }
    /// While the game meets its goal smoothly, or the GPU sets the pace, speed taken by heat
    /// stays off: it would only bring the heat back. Without FPS there is nothing to judge.
    fn wants_speed(&self) -> bool {
        self.wanting.is_empty() || self.wanting.iter().filter(|w| **w).count() >= 3
    }
    pub(super) fn give_back(&mut self, current: u32) -> bool {
        self.wants_speed() && self.last_focus == Some(true) && !self.lab.as_ref().is_some_and(|l| l.in_trial()) && self.governor.give_back(current)
    }
    pub fn finish(&self) -> Analysis {
        let mut d = self.data.clone();
        d.context = self.ctx.clone();
        d.frames = self.stream.finish();
        d.phases = Some(self.stream.activity.finish());
        d.tests = self.governor.outcomes.clone();
        if let Some(l) = &self.lab {
            d.center = Some(l.finish(self.stream.activity.events(), d.phases.as_ref().unwrap().omitted_events));
        }
        if d.disagreement() || d.excess() || self.ctx.mixed || self.ctx.prefs.generation > 1 || self.ctx.omen == "Unconfirmed" {
            d.possible_limit = None;
        }
        d.learned = self.learned;
        d.groups = self.groups.values().cloned().collect();
        d.trials = self.trials.values().cloned().collect();
        // Four successive 1/4-session medians, at least 10 minutes of sensor polls.
        let size = self.vram.len() / 4;
        if size >= 30 {
            let q: [f64; 4] = std::array::from_fn(|k| {
                let mut a = self.vram[k * size..(k + 1) * size].to_vec();
                a.sort_by(f64::total_cmp);
                a[size / 2]
            });
            d.vram.rising = q[3] - q[0] >= 8.0 && q.windows(2).all(|w| w[1] - w[0] >= 1.);
        }
        d
    }
}

/// Only compare within a session, for adjacent caps in the same 5 W and
/// ten-point GPU-load bins, with the same FPS source. Weight by the smaller N.
pub fn efficient(reports: &[Report], game: &str, ctx: &Context) -> Option<u32> {
    if ctx.mixed || matches!(ctx.prefs.mode(), Mode::HeatOnly | Mode::Performance) || !ctx.cpu.adaptive || ctx.cpu.class1_cap != 0 {
        return None;
    }
    #[derive(Default)]
    struct Evidence {
        n: u64,
        sessions: u32,
        held: u64,
        score: f64,
        unsafe_low: bool,
    }
    let mut scores: BTreeMap<u32, Evidence> = BTreeMap::new();
    let mut highest = 0;
    for r in reports
        .iter()
        .rev()
        .filter(|r| r.game == game)
        .filter_map(|r| r.insights.as_ref())
        .filter(|r| !r.disagreement() && ctx.matches(&r.context))
        .take(12)
    {
        if r.possible_limit.is_some() || r.excess() {
            continue;
        }
        let mut seen = std::collections::BTreeSet::new();
        for a in &r.groups {
            if a.n < 6 || a.cap < ctx.cpu.floor || a.cap > ctx.cpu.cap || a.cap > 4200 {
                continue;
            }
            highest = highest.max(a.cap);
            let entry = scores.entry(a.cap).or_default();
            entry.unsafe_low |= a.throttled > 0 || r.tests.regression.contains_key(&a.cap);
            let Some(b) = r
                .groups
                .iter()
                .find(|b| b.cap == a.cap + 100 && b.gpu_w == a.gpu_w && b.load == a.load && b.rtss == a.rtss && a.raw == b.raw && b.n >= 6)
            else {
                continue;
            };
            // Never claim smoothness parity where only averages are known.
            if a.low_n < 6 || b.low_n < 6 || a.low_n < a.n / 2 || b.low_n < b.n / 2 {
                continue;
            }
            let n = a.n.min(b.n) as u64;
            let (na, nb) = (a.n as f64, b.n as f64);
            let keep = a.fps / na >= ctx.prefs.target() as f64 * 0.97
                && a.lows / a.low_n as f64 >= 0.95 * b.lows / b.low_n as f64
                && a.stalls as f64 / na <= b.stalls as f64 / nb + 0.01
                && a.cpu_w / na <= b.cpu_w / nb + 0.5
                && a.temp / na <= b.temp / nb + 1.0;
            entry.n += n;
            entry.sessions += seen.insert(a.cap) as u32;
            entry.held += if keep { n } else { 0 };
            entry.score += (b.cpu_w / nb - a.cpu_w / na) * n as f64;
        }
        for t in &r.trials {
            if t.bursts > 0 || t.throttled > 0 {
                scores.entry(t.cap).or_default().unsafe_low = true;
            }
        }
    }
    let mut best = highest;
    while let Some(lo) = best.checked_sub(100) {
        let Some(e) = scores.get(&lo) else { break };
        if e.n < 60 || e.sessions < 2 || e.held * 10 < e.n * 9 || e.unsafe_low || e.score < -0.1 * e.n as f64 {
            break;
        }
        best = lo;
    }
    (best < highest).then_some(best)
}

/// Backoff for every attempted frequency, including the second and later steps.
pub fn waits(reports: &[Report], game: &str, ctx: &Context) -> BTreeMap<u32, i64> {
    let mut counts = BTreeMap::new();
    for r in reports
        .iter()
        .filter(|r| r.game == game)
        .filter_map(|r| r.insights.as_ref())
        .filter(|r| ctx.matches(&r.context))
    {
        for t in &r.trials {
            let n = counts.entry(t.cap).or_insert(0u32);
            if t.bursts > 0 || t.throttled > 0 {
                *n = n.saturating_add(t.bursts.max(1))
            } else if t.n >= 720 {
                *n = 0
            }
        }
    }
    counts
        .into_iter()
        .filter(|(_, v)| *v > 0)
        .map(|(k, v)| (k, super::adaptive::probe_wait(v)))
        .collect()
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Review {
    pub detail: String,
    pub headline: String,
    pub workload: String,
    pub temps: String,
    pub frames: String,
    pub hitches: String,
    pub nearby: String,
    pub memory: String,
    pub vs: String,
    pub advice: String,
    pub context: String,
    pub trials: String,
    pub limit: String,
}
fn shown(x: Option<f64>) -> String {
    x.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into())
}
pub const LOWER_TEXTURES: &str = "Video memory was full and hitches gathered there. Lower Textures one step in the game.";
pub fn review(reports: &[Report], game: &str, offset: i32) -> Review {
    let mut history = reports.iter().rev().filter(|r| r.game == game);
    let Some(r) = history.next() else {
        return Review {
            headline: "No completed session yet".into(),
            advice: "Play for at least one minute with Auto and HWiNFO enabled.".into(),
            ..Default::default()
        };
    };
    let mut v = Review {
        headline: format!(
            "{} · {} h {:02} min · {} readings",
            super::session_report::stamp(r.start, offset),
            r.seconds / 3600,
            r.seconds / 60 % 60,
            r.samples
        ),
        workload: format!(
            "Session {} FPS · CPU {} W · GPU {} W",
            shown(r.fps.map(|x| x.mean)),
            shown(r.cpu_watts),
            shown(r.gpu_watts)
        ),
        temps: format!(
            "CPU {} °C · GPU {} °C · {:.0} throttled CPU readings",
            shown(r.cpu.map(|x| x.mean)),
            shown(r.gpu.map(|x| x.mean)),
            r.throttling * r.samples as f64
        ),
        frames: "No raw frames recorded".into(),
        memory: r
            .vram
            .map(|m| format!("{:.1} of {:.1} GB at peak", m.peak, m.total))
            .unwrap_or_default(),
        ..Default::default()
    };
    let Some(a) = &r.insights else {
        v.context = "Earlier version · graphics context unavailable".into();
        v.advice = "The previous report is preserved. New comparisons start with two matching sessions.".into();
        if let Some(low) = r.performance.as_ref().and_then(|p| p.window_1pct_low_fps) {
            v.hitches = format!("Mean of sensor windows' 1% lows    {:.1} FPS", low.mean)
        }
        return v;
    };
    let ctx = &a.context;
    let p = ctx.prefs;
    v.context = if a.phases.is_some() {
        format!("{} · CPU {}", ctx.name(), p.label(Learn))
    } else {
        ctx.name()
    };
    if a.play > 0 {
        v.workload = format!(
            "Active {} FPS · {:.0}% near or above {} · {} polls over +5%",
            shown(a.average()),
            100. * a.reached as f64 / a.play as f64,
            p.target(),
            a.above
        )
    }
    v.limit = format!(
        "{} · {} FPS measured target{}",
        ctx.limit,
        p.target(),
        if p.multiple() > 1 {
            format!(" · ×{} assumed, final FPS unverified", p.multiple())
        } else {
            String::new()
        }
    );
    v.memory = a.vram.text();
    let f = &a.frames;
    if f.n > 0 {
        v.frames = format!(
            "{} frames · {:.2} ms mean · 1% {} · 0.1% {} FPS",
            f.n,
            f.mean_ms,
            shown(f.low1),
            shown(f.low01)
        );
        v.hitches = format!(
            "{} hitches · {:.2} s total · {:.1} ms worst · {:.0}% covered · {} gaps",
            f.stalls,
            f.stall_us as f64 / 1e6,
            f.longest_us as f64 / 1000.,
            (f.span_us as f64 / (r.seconds.max(1) as f64 * 1e4)).min(100.),
            f.gaps
        );
        v.nearby = format!(
            "Nearby polls ({})  ·  heat {}  ·  throttle {}  ·  power limit {}  ·  GPU clock dip {}  ·  CPU cap change {}",
            f.matched, f.near_heat, f.near_throttle, f.near_power, f.near_clock, f.near_cap_change
        );
    } else {
        v.hitches = if let Some(low) = r.performance.as_ref().and_then(|m| m.window_1pct_low_fps) {
            format!(
                "Sensor 1% low windows averaged {:.1} FPS. Session lows unavailable.",
                low.mean
            )
        } else {
            "No per-frame timing available.".into()
        };
        v.nearby = if p.polls_only {
            "RTSS frame capture was off."
        } else {
            "No continuous RTSS frame stream. Check game detection and RTSS frame statistics."
        }
        .into();
    }
    if let Some(ph) = &a.phases {
        let x = &ph.play;
        let session = format!("{}\r\n{}\r\n{}", v.frames, v.hitches, v.nearby);
        if f.n > 0 {
            v.frames = format!("Estimated play · {} frames · 1% {} · 0.1% {} FPS", x.frames, shown(x.low1), shown(x.low01));
            v.hitches = format!(
                "Hitches · play {} · menus {} · loading {} · background {} · unknown {} · total {}",
                x.hitches, ph.menu_or_pause.hitches, ph.loading.hitches, ph.background.hitches, ph.unknown.hitches, f.stalls
            );
            v.nearby = format!(
                "Entire session · 1% {} · 0.1% {} FPS · {:.1} ms worst · {:.0}% covered · {} gaps",
                shown(f.low1),
                shown(f.low01),
                f.longest_us as f64 / 1000.,
                (f.span_us as f64 / (r.seconds.max(1) as f64 * 1e4)).min(100.),
                f.gaps
            );
        }
        let t = &a.tests;
        v.detail=format!("Entire session\r\n{session}\r\nPlay, menus and loading are estimates. Timeline in last-hitches.json. Omitted events {}.\r\nCPU tests · up {} · down {} · kept {} · no gain {} · regressions {} · inconclusive {}",
         ph.omitted_events,t.up_tests,t.down_tests,t.kept,t.no_gain.values().sum::<u32>(),t.regression.values().sum::<u32>(),t.inconclusive);
    }
    if a.paired_windows > 0 {
        let n = a.paired_windows as f64;
        v.limit = format!(
            "{} · {} active windows · PresentMon {:.1} FPS · RTSS {:.1} FPS",
            v.limit,
            a.paired_windows,
            a.paired_present_sum / n,
            a.paired_rtss_sum / n
        );
    }
    let mut trials = a.trials.clone();
    trials.sort_by_key(|t| std::cmp::Reverse(t.n));
    v.trials = trials
        .iter()
        .take(4)
        .map(|t| format!("{:.1} GHz  {}/{}", t.cap as f64 / 1000., t.throttled, t.n))
        .collect::<Vec<_>>()
        .join("    ·    ");
    let previous = history.clone().next();
    let matched = history.find(|b| b.insights.as_ref().is_some_and(|a| ctx.matches(&a.context)));
    v.vs = match matched {
        Some(b) => {
            let delta = |new: Option<f64>, old: Option<f64>| {
                new.zip(old)
                    .map(|(x, y)| format!("{:+.1}", x - y))
                    .unwrap_or_else(|| "—".into())
            };
            let old = b.insights.as_ref().unwrap();
            format!(
                "{} {}  ·  {} FPS  ·  {} CPU °C  ·  {} GPU W  ·  {} FPS at 1% low",
                if previous.is_some_and(|x| x.start == b.start) {
                    "Previous"
                } else {
                    "Last match"
                },
                super::session_report::stamp(b.start, offset),
                delta(a.average(), old.average()),
                delta(r.cpu.map(|x| x.mean), b.cpu.map(|x| x.mean)),
                delta(r.gpu_watts, b.gpu_watts),
                match (&a.phases, &old.phases) {
                    (Some(x), Some(y)) => delta(x.play.low1, y.play.low1),
                    (None, None) => delta(f.low1, old.frames.low1),
                    _ => "—".to_string(),
                }
            )
        }
        None if ctx.mixed => "Session conditions changed. Excluded from learning and comparison.".into(),
        None if previous.is_some() => "Previous settings differed or were unknown. Waiting for a matching session.".into(),
        None => "First session. Comparisons start after the next matching run.".into(),
    };
    let mut notes = Vec::new();
    if ctx.mixed {
        notes.push("Conditions changed during the session, by you or by automatic OMEN. Not compared.".into())
    }
    if a.disagreement() {
        let n = a.paired_windows as f64;
        notes.push(format!("FPS counters differ in {}/{} active windows. PresentMon {:.1}, RTSS {:.1}. Actual cap unconfirmed. Check frame generation.",
            a.different_windows,a.paired_windows,a.paired_present_sum/n,a.paired_rtss_sum/n));
    } else if a.excess() {
        notes.push("Sustained FPS overshoot. Check RTSS and the selected FG counting mode.".to_string())
    }
    let lower = suspected_limit(reports, game);
    if let Some(n) = lower {
        notes.push(format!("Possible {} FPS limit. Check the game, driver and RTSS before lowering graphics.", n));
    }
    let textures = lower.is_none() && a.vram.linked(a.frames.matched);
    if textures {
        notes.push(LOWER_TEXTURES.into());
    }
    if let Some(v) = &a.center {
        if let Some(s) = v.impact.culprit_text() {
            notes.push(s);
        } else if v.impact.competing.observed_ms >= 10000 {
            notes.push("Compare the same scene without the background workload.".into());
        } else if !textures && v.impact.vram_evidence() && lower.is_none() {
            notes.push("Repeated slowdowns during high VRAM use. Compare one texture setting.".into());
        } else if v.impact.missing > v.impact.sampled {
            notes.push("Partial process coverage. Check the Windows counters.".into());
        }
    } else if !textures && a.vram.warn() {
        notes.push("Memory pressure detected. Watch frame times before reducing textures.".into())
    } else if !textures && a.vram.high > 0 {
        notes.push("Brief VRAM peak. Keep textures unchanged for now.".into())
    }
    let learned = if let Some(v) = a.center.as_ref().filter(|v| v.mode == super::center::Mode::Managed) {
        super::center::prior(reports, game, ctx, v.priority).1
    } else {
        efficient(reports, game, ctx)
    };
    if let Some(cap) = learned.filter(|_| !a.disagreement()) {
        notes.push(format!("Matched loads support a {:.1} GHz ceiling.", cap as f64 / 1000.))
    } else if let Some(t) = trials.iter().find(|t| t.bursts > 0) {
        notes.push(format!("Delay the next {:.1} GHz test after throttling or a heat spike.", t.cap as f64 / 1000.))
    }
    if notes.is_empty() {
        notes.push(
            if ctx.mixed {
                "Use a single configuration for the next comparison."
            } else if a.play < 12 {
                "More active gameplay is needed to judge this target."
            } else if a.reached as f64 / (a.play as f64) < 0.8 {
                "Target often missed. Compare a lower graphics preset under similar load."
            } else {
                "Keep this profile. No repeated pressure detected in the available samples."
            }
            .into(),
        )
    }
    if let Some(study) = &a.center {
        let m = &study.impact;
        let mut more = format!(
            "\r\nV15 · {:?} · {:?} · {} measured / {} unknown polls · {} eligible\r\n",
            study.mode, study.priority, m.sampled, m.missing, m.eligible
        );
        if m.play > 0 || m.alone.frames + m.competing.frames + m.unknown.frames > 0 {
            more += &format!(
                "Play episodes {} · events separated by at most {} ms · {:.3} s slow frames · {} episodes with frames >=100 ms. Partial trace {}\r\n",
                m.play,
                m.gap_ms,
                m.total_slow_us as f64 / 1e6,
                m.high,
                m.partial
            );
            if let Some(e) = &m.longest {
                more += &format!(
                    "Largest episode +{:.2}s · {} bursts · {:.3}s slow · {:.1}% of slow time\r\n",
                    e.start_ms as f64 / 1000.,
                    e.bursts,
                    e.slow_us as f64 / 1e6,
                    e.slow_us as f64 * 100. / m.total_slow_us.max(1) as f64
                );
            }
            if let Some(e) = &m.freeze {
                more += &format!(
                    "Worst frame at episode +{:.2}s · {:.1} ms\r\n",
                    e.start_ms as f64 / 1000.,
                    e.worst_us as f64 / 1000.
                );
            }
            for (name, b) in [("Solo", &m.alone), ("External load", &m.competing), ("Unknown", &m.unknown)] {
                more += &format!(
                    "{name} · {:.1} s · {} episodes/min · {} slow ms/min · {} FPS · {} mean window 1% low · {}% target windows\r\n",
                    b.observed_ms as f64 / 1000.,
                    shown(b.rate()),
                    shown(b.slow_per_min()),
                    shown(b.fps()),
                    shown(b.low()),
                    shown(b.goal_pct())
                );
            }
            more += "Differences across scenes are associations only. Missing intervals are excluded.\r\n";
        } else {
            more += "No frame trace for comparing episodes.\r\n";
        }
        more += &format!(
            "{} comparisons · {} interrupted · {} verified CPU writes · {} forecast checks · app CPU {}% · private {} MiB\r\n",
            study.trials.len(),
            study.incomplete,
            study.applied,
            study.fit.seen,
            shown(study.budget_cpu),
            shown(study.private_mb)
        );
        for t in &study.trials {
            more += &format!(
                "{} MHz · 1% window FPS {:.1} / {:.1} / {:.1} · CPU °C {:.1} / {:.1} / {:.1} · qualified {}\r\n",
                t.cap,
                t.before.low,
                t.lower.low,
                t.after.low,
                t.before.temp,
                t.lower.temp,
                t.after.temp,
                t.qualifies(a.context.prefs.target() as f64)
            );
        }
        v.detail.push_str(&more);
    }
    v.advice = notes.into_iter().take(3).collect::<Vec<_>>().join("\n");
    v
}
impl Review {
    pub fn text(&self, game: &str) -> String {
        format!(
            concat!(
                "Victus 15   /   {}\r\n{}\r\n{}\r\n{}\r\n\r\n",
                "{}\r\n{}\r\n{}\r\n{}\r\n{}\r\nVRAM    {}\r\nCPU throttled / sampled    {}\r\n\r\n",
                "{}\r\n{}\r\n\r\n{}\r\n"
            ),
            game,
            self.headline,
            self.context,
            self.limit,
            self.workload,
            self.temps,
            self.frames,
            self.hitches,
            self.nearby,
            self.memory,
            self.trials,
            self.vs,
            self.advice,
            self.detail
        )
    }
}

/// New sessions use individual observations. V13 only stored percentiles
/// and bins. Require two matching sessions for that coarser evidence.
pub fn suspected_limit(reports: &[Report], game: &str) -> Option<u32> {
    let mut history = reports.iter().rev().filter(|r| r.game == game);
    let latest = history.next()?;
    let a = latest.insights.as_ref()?;
    let ctx = &a.context;
    if ctx.mixed || ctx.omen == "Unconfirmed" || ctx.prefs.generation > 1 || a.disagreement() || a.excess() {
        return None;
    }
    if let Some(rate) = ctx
        .limit
        .strip_prefix("Existing limit ")
        .and_then(|s| s.strip_suffix(" FPS kept"))
        .and_then(|s| s.parse::<f64>().ok())
    {
        if rate + 0.5 < ctx.prefs.target() as f64 {
            return Some(rate.round() as u32);
        }
    }
    if a.phases.is_some() {
        return a.possible_limit;
    }
    let candidate = |r: &Report| -> Option<u32> {
        let a = r.insights.as_ref()?;
        if !ctx.matches(&a.context) || a.disagreement() || a.excess() || a.play < 24 {
            return None;
        }
        let stats = r.performance.as_ref()?.session.fps?;
        // The median can be pulled below the limit by slow scenes.
        // Validate both shoulders before using their midpoint.
        let rate = ((stats.median + stats.p95) * 0.5).round();
        let width = (rate * 0.02).max(1.5);
        if !finite(rate, 24., ctx.prefs.target() as f64 * 0.94) || (stats.p95 - rate).abs() > width || stats.p95 - stats.median > width {
            return None;
        }
        let spare = a
            .groups
            .iter()
            .filter(|b| b.n > 0 && b.load < 90 && b.throttled == 0 && (b.fps / b.n as f64 - rate).abs() <= width)
            .map(|b| b.n as u64)
            .sum::<u64>();
        (spare >= 6).then_some(rate as u32)
    };
    let n = candidate(latest)?;
    history.take(8).filter_map(candidate).any(|k| n.abs_diff(k) <= 1).then_some(n)
}
