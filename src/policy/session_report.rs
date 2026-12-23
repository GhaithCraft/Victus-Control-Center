//! Game session reports (12.1.0): what a game session was like, measured, against the
//! comfort bands you play by. Reading only: a report changes nothing.
//!
//! Temperatures are judged by their 95th percentile, what the session held, not by one peak:
//! - CPU: comfortable up to 80 °C, worth watching up to 90 °C, worth a look above;
//! - GPU: comfortable up to 75 °C, worth watching up to 82 °C, worth a look above.
//!
//! FPS comes from game-matched PresentMon or RTSS, sampled every 5 s, so "lowest" is the lowest 5-second
//! reading, not a frame-time percentile (which those readings cannot give). FPS per watt counts
//! the CPU package and the GPU only, not the whole laptop.
//!
//! 12.2.0 adds, for the Health page (policy::health): the readings at each frequency cap, why
//! the GPU held its clocks (from the NVIDIA driver), its video memory and hot spot, the
//! temperature the session started from, and the battery while playing.

use serde::{Deserialize, Serialize};

use crate::policy::adaptive::{Probe, CTL_FILTER_TAU, GUARD_GPU_MIN};
use crate::policy::sample::{finite, fps_process, SensorSample};

/// Comfortable up to the first value, worth watching up to the second.
pub const CPU_BANDS: (f64, f64) = (80.0, 90.0);
pub const GPU_BANDS: (f64, f64) = (75.0, 82.0);
/// A session shorter than this, or with fewer readings, gets no report.
pub const MIN_SECONDS: i64 = 60;
pub const MIN_SAMPLES: usize = 10;
/// Reports kept (12.2.0: months of sessions, for cooling over time; about 1 KB each).
pub const KEEP: usize = 300;
/// The start temperature is the lowest GPU reading among the first ones, before the GPU warms.
pub const START_READINGS: usize = 6;

/// NVML's clock event reasons (nvml.h, nvmlClocksEventReason*).
pub mod reasons {
    pub const IDLE: u64 = 0x1;
    pub const POWER_CAP: u64 = 0x4;
    pub const HW_SLOWDOWN: u64 = 0x8;
    pub const SW_THERMAL: u64 = 0x20;
    pub const HW_THERMAL: u64 = 0x40;
    pub const HW_POWER_BRAKE: u64 = 0x80;
}

/// What is read beside the sensors at each step of a session (12.2.0).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Extras {
    /// Why the GPU holds its clocks (NVML clock event reasons), when the driver says.
    pub gpu_reasons: Option<u64>,
    /// Video memory in use and in all, bytes.
    pub vram: Option<(u64, u64)>,
    /// Battery charge, %.
    pub battery_pct: Option<f64>,
    pub plugged: Option<bool>,
    pub charging: Option<bool>,
    /// Battery temperature, °C, when the battery reports it.
    pub battery_temp: Option<f64>,
}

/// One reading, for the readings at each cap.
#[derive(Debug, Clone, Copy, Default)]
struct Row {
    cap: u32,
    fps: f64,
    load: f64,
    cpu_w: f64,
    cpu_t: f64,
    gpu_w: f64,
    thr: bool,
    /// The game played: the GPU busy on its 20-second average, as the engine reads it, or its
    /// power unknown (12.7.1; 12.7.0 took the reading alone).
    play: bool,
}

/// Readings collected during one session.
#[derive(Debug, Clone, Default)]
pub struct Recorder {
    pub game: String,
    pub start: i64,
    last: i64,
    performance: super::performance::Collector,
    cpu: Vec<f64>,
    gpu: Vec<f64>,
    gpu_load: Vec<f64>,
    cpu_w: Vec<f64>,
    gpu_w: Vec<f64>,
    fps: Vec<f64>,
    caps: Vec<f64>,
    samples: usize,
    throttled: usize,
    rows: Vec<Row>,
    hotspot: Vec<f64>,
    /// Reasons of the readings where the GPU was not idle.
    reasons: Vec<u64>,
    vram_used: Vec<f64>,
    vram_total: f64,
    battery: Vec<f64>,
    plugged: Vec<bool>,
    charging: Vec<bool>,
    battery_t: Vec<f64>,
    /// GPU temperatures of the first readings.
    first_gpu: Vec<f64>,
    /// FPS readings HWiNFO's PresentMon took from another process than the game, by process.
    others: std::collections::BTreeMap<String, usize>,
    /// The battery's full-charge capacity at the end of the session, Wh (set by the caller).
    pub battery_full_wh: Option<f64>,
    /// This program's own CPU time (ms) at the start and the end of the session, and the
    /// processor threads (set by the caller; 12.2.1).
    pub own_cpu_start: Option<u64>,
    pub own_cpu_end: Option<u64>,
    pub threads: u32,
    /// The GPU's power on a 20-second average, W (None: none yet, or a reading without it; 12.7.1).
    gpu_avg: Option<f64>,
    /// The session's probes above the learned safe cap (set by the caller; 12.7.1).
    pub probe: Option<Probe>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    #[serde(rename = "Insights", default, skip_serializing_if = "Option::is_none")]
    pub insights: Option<super::tuning::Analysis>,
    #[serde(rename = "Game")]
    pub game: String,
    /// Start, Unix seconds.
    #[serde(rename = "Start")]
    pub start: i64,
    #[serde(rename = "Seconds")]
    pub seconds: i64,
    #[serde(rename = "Samples")]
    pub samples: usize,
    #[serde(rename = "Cpu")]
    pub cpu: Option<Temps>,
    #[serde(rename = "Gpu")]
    pub gpu: Option<Temps>,
    #[serde(rename = "CpuWatts")]
    pub cpu_watts: Option<f64>,
    #[serde(rename = "GpuWatts")]
    pub gpu_watts: Option<f64>,
    #[serde(rename = "Fps")]
    pub fps: Option<Fps>,
    /// Share of readings with thermal throttling.
    #[serde(rename = "Throttling")]
    pub throttling: f64,
    /// Mean frequency cap, MHz (0: none).
    #[serde(rename = "Cap")]
    pub cap: f64,
    /// What held the frame rate back, if the readings say: "GPU", "Frame cap", or "".
    #[serde(rename = "Limit")]
    pub limit: String,
    // 12.2.0; absent in 12.1.0 reports.
    /// The readings at each frequency cap the session ran at.
    #[serde(rename = "ByCap", default)]
    pub by_cap: Vec<CapStat>,
    /// The same, for the readings while the game played: the GPU drew 30 W or more (12.7.0;
    /// absent before). What a cut buys and the safe cap are learned from these: a menu or a
    /// paused game is no evidence for a cap.
    #[serde(rename = "ByCapPlay", default, skip_serializing_if = "Option::is_none")]
    pub by_cap_play: Option<Vec<CapStat>>,
    /// Its probes of 100 MHz above the learned safe cap (12.7.1; absent without one): probes
    /// that keep bringing bursts wait longer in the next sessions (health::probe_failures).
    #[serde(rename = "Probe", default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<Probe>,
    #[serde(rename = "Hotspot", default)]
    pub hotspot: Option<Temps>,
    #[serde(rename = "GpuLimits", default)]
    pub gpu_limits: Option<GpuLimits>,
    #[serde(rename = "Vram", default)]
    pub vram: Option<Vram>,
    /// The temperature the session started from (the lowest of the first GPU readings), °C.
    #[serde(rename = "StartTemp", default)]
    pub start_temp: Option<f64>,
    #[serde(rename = "Battery", default)]
    pub battery: Option<BatteryUse>,
    /// This program's own share of the CPU (all threads) during the session (12.2.1).
    #[serde(rename = "OwnCpu", default)]
    pub own_cpu: Option<f64>,
    /// When the game's FPS were not measured: the process HWiNFO's PresentMon followed instead
    /// (12.3.0).
    #[serde(rename = "FpsFollowed", default, skip_serializing_if = "String::is_empty")]
    pub fps_followed: String,
    /// Optional for reports saved before 12.9.
    #[serde(rename = "Performance", default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<super::performance::Performance>,
}

/// The readings at one frequency cap, as sums and counts so sessions add up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CapStat {
    /// MHz; 0: no cap.
    #[serde(rename = "Cap")]
    pub cap: u32,
    #[serde(rename = "N")]
    pub n: usize,
    #[serde(rename = "FpsSum")]
    pub fps_sum: f64,
    #[serde(rename = "FpsN")]
    pub fps_n: usize,
    /// Readings with the GPU at 95 % load or more, of those with the load known.
    #[serde(rename = "Bound")]
    pub bound: usize,
    #[serde(rename = "LoadN")]
    pub load_n: usize,
    #[serde(rename = "CpuWSum")]
    pub cpu_w_sum: f64,
    #[serde(rename = "CpuWN")]
    pub cpu_w_n: usize,
    #[serde(rename = "CpuTSum")]
    pub cpu_t_sum: f64,
    #[serde(rename = "CpuTN")]
    pub cpu_t_n: usize,
    #[serde(rename = "GpuWSum")]
    pub gpu_w_sum: f64,
    #[serde(rename = "GpuWN")]
    pub gpu_w_n: usize,
    /// The highest CPU reading and the throttled readings at this cap (12.5.0; absent before,
    /// so 0).
    #[serde(rename = "CpuTMax", default)]
    pub cpu_t_max: f64,
    #[serde(rename = "Thr", default)]
    pub thr: usize,
}

impl CapStat {
    fn avg(sum: f64, n: usize) -> Option<f64> {
        (n > 0).then(|| sum / n as f64)
    }
    pub fn fps(&self) -> Option<f64> {
        Self::avg(self.fps_sum, self.fps_n)
    }
    pub fn cpu_w(&self) -> Option<f64> {
        Self::avg(self.cpu_w_sum, self.cpu_w_n)
    }
    pub fn cpu_t(&self) -> Option<f64> {
        Self::avg(self.cpu_t_sum, self.cpu_t_n)
    }
    pub fn gpu_w(&self) -> Option<f64> {
        Self::avg(self.gpu_w_sum, self.gpu_w_n)
    }
    /// Share of readings where the GPU set the pace (95 % load or more).
    pub fn gpu_bound(&self) -> Option<f64> {
        (self.load_n > 0).then(|| self.bound as f64 / self.load_n as f64)
    }
    /// Adds another session's readings at the same cap.
    pub fn merge(&mut self, o: &CapStat) {
        self.n += o.n;
        self.fps_sum += o.fps_sum;
        self.fps_n += o.fps_n;
        self.bound += o.bound;
        self.load_n += o.load_n;
        self.cpu_w_sum += o.cpu_w_sum;
        self.cpu_w_n += o.cpu_w_n;
        self.cpu_t_sum += o.cpu_t_sum;
        self.cpu_t_n += o.cpu_t_n;
        self.gpu_w_sum += o.gpu_w_sum;
        self.gpu_w_n += o.gpu_w_n;
        self.cpu_t_max = self.cpu_t_max.max(o.cpu_t_max);
        self.thr += o.thr;
    }
}

/// Why the GPU held its clocks, as shares of the readings where it was busy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuLimits {
    #[serde(rename = "N")]
    pub n: usize,
    /// At its power limit (normal under full load).
    #[serde(rename = "Power")]
    pub power: f64,
    /// Slowed down by its own temperature.
    #[serde(rename = "Heat")]
    pub heat: f64,
    /// Slowed down by the hardware (a power brake or a slowdown signal).
    #[serde(rename = "Hardware")]
    pub hardware: f64,
}

/// Video memory, GB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vram {
    #[serde(rename = "Peak")]
    pub peak: f64,
    #[serde(rename = "Mean")]
    pub mean: f64,
    #[serde(rename = "Total")]
    pub total: f64,
}

/// The battery while playing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BatteryUse {
    #[serde(rename = "N")]
    pub n: usize,
    #[serde(rename = "MeanPct")]
    pub mean_pct: f64,
    /// Shares of the readings: at 99 % or more, plugged in, charging.
    #[serde(rename = "Full")]
    pub full: f64,
    #[serde(rename = "Plugged")]
    pub plugged: f64,
    #[serde(rename = "Charging")]
    pub charging: f64,
    #[serde(rename = "Temp")]
    pub temp: Option<Temps>,
    /// Full-charge capacity at the end of the session, Wh.
    #[serde(rename = "FullWh")]
    pub full_wh: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Temps {
    #[serde(rename = "Mean")]
    pub mean: f64,
    #[serde(rename = "P95")]
    pub p95: f64,
    #[serde(rename = "Max")]
    pub max: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Fps {
    #[serde(rename = "Mean")]
    pub mean: f64,
    #[serde(rename = "Median")]
    pub median: f64,
    /// The lowest 5-second reading.
    #[serde(rename = "Lowest")]
    pub lowest: f64,
}

/// How warm a session ran, by its 95th percentiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Comfort {
    Comfortable,
    Watch,
    Look,
}

impl Comfort {
    pub fn of(p95: f64, bands: (f64, f64)) -> Comfort {
        if p95 <= bands.0 {
            Comfort::Comfortable
        } else if p95 <= bands.1 {
            Comfort::Watch
        } else {
            Comfort::Look
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            Comfort::Comfortable => "comfortable",
            Comfort::Watch => "warm, worth watching",
            Comfort::Look => "hot, worth a look",
        }
    }
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// The value at the given share of the sorted readings (nearest rank).
fn percentile(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let i = ((p * s.len() as f64).ceil() as usize).clamp(1, s.len()) - 1;
    s[i]
}

impl Recorder {
    pub fn new(game: &str, start: i64) -> Recorder {
        Recorder {
            game: game.to_string(),
            start,
            ..Default::default()
        }
    }

    /// One reading (taken every 5 s). The FPS counts only when the source identifies
    /// this game. `cap` is the frequency cap in MHz (0: none); `e` what was read beside the
    /// sensors.
    pub fn add(&mut self, x: &SensorSample, cap: u32, e: &Extras) {
        if x.poll <= self.last {
            return;
        }
        let gap = if self.last > 0 { (x.poll - self.last).clamp(1, 60) } else { 0 };
        self.last = x.poll;
        self.samples += 1;
        let ok = |v: f64, lo: f64, hi: f64| if finite(v, lo, hi) { v } else { f64::NAN };
        let fps = x.game_fps(&self.game).unwrap_or(f64::NAN);
        self.performance.add(x, &self.game);
        if fps.is_nan() {
            if let Some(p) = fps_process(&x.fps_group).filter(|p| !p.eq_ignore_ascii_case(&self.game)) {
                *self.others.entry(p).or_default() += 1;
            }
        }
        let gpu_w = ok(x.gpu_watts, 0.1, 400.0);
        // A throttled CPU starves the GPU for a reading: its power dips under 30 W just then.
        // Judged on the reading alone, the readings that throttled dropped out of the play
        // (12.7.0: the only throttled one of a 92-minute session); on the 20-second average
        // they stay, and a pause still leaves within half a minute (12.7.1).
        self.gpu_avg = match (gpu_w.is_finite(), self.gpu_avg) {
            (false, _) => None,
            (true, Some(a)) if gap > 0 => Some(a + (1.0 - (-(gap as f64) / CTL_FILTER_TAU).exp()) * (gpu_w - a)),
            (true, _) => Some(gpu_w),
        };
        let play = self.gpu_avg.is_none_or(|a| a >= GUARD_GPU_MIN);
        let row = Row {
            cap,
            fps,
            load: ok(x.gpu_usage, 0.0, 100.0),
            cpu_w: ok(x.watts, 0.1, 300.0),
            cpu_t: ok(x.temp, 1.0, 125.0),
            gpu_w,
            thr: x.throttle,
            play,
        };
        let put = |v: &mut Vec<f64>, x: f64| {
            if x.is_finite() {
                v.push(x);
            }
        };
        put(&mut self.cpu, row.cpu_t);
        put(&mut self.gpu_load, row.load);
        put(&mut self.cpu_w, row.cpu_w);
        put(&mut self.gpu_w, row.gpu_w);
        put(&mut self.fps, row.fps);
        let gpu_t = ok(x.gpu, 1.0, 125.0);
        put(&mut self.gpu, gpu_t);
        if self.samples <= START_READINGS {
            put(&mut self.first_gpu, gpu_t);
        }
        put(&mut self.hotspot, ok(x.gpu_hotspot, 1.0, 150.0));
        self.rows.push(row);
        if cap > 0 {
            self.caps.push(cap as f64);
        }
        if x.throttle {
            self.throttled += 1;
        }
        if let Some(r) = e.gpu_reasons.filter(|r| r & reasons::IDLE == 0) {
            self.reasons.push(r);
        }
        if let Some((used, total)) = e.vram.filter(|&(u, t)| t > 0 && u <= t) {
            let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
            self.vram_used.push(gb(used));
            self.vram_total = gb(total);
        }
        if let Some(p) = e.battery_pct.filter(|p| finite(*p, 0.0, 100.0)) {
            self.battery.push(p);
            if let Some(v) = e.plugged {
                self.plugged.push(v);
            }
            if let Some(v) = e.charging {
                self.charging.push(v);
            }
        }
        put(&mut self.battery_t, e.battery_temp.map(|t| ok(t, -20.0, 90.0)).unwrap_or(f64::NAN));
    }

    /// The readings at each cap, highest cap first (no cap counts as the highest); with `play`,
    /// only those while the game played.
    fn by_cap(&self, play: bool) -> Vec<CapStat> {
        let mut out: Vec<CapStat> = Vec::new();
        for r in self.rows.iter().filter(|r| r.play || !play) {
            let i = match out.iter().position(|c| c.cap == r.cap) {
                Some(i) => i,
                None => {
                    out.push(CapStat { cap: r.cap, ..Default::default() });
                    out.len() - 1
                }
            };
            let c = &mut out[i];
            c.n += 1;
            let add = |sum: &mut f64, n: &mut usize, v: f64| {
                if v.is_finite() {
                    *sum += v;
                    *n += 1;
                }
            };
            add(&mut c.fps_sum, &mut c.fps_n, r.fps);
            add(&mut c.cpu_w_sum, &mut c.cpu_w_n, r.cpu_w);
            add(&mut c.cpu_t_sum, &mut c.cpu_t_n, r.cpu_t);
            add(&mut c.gpu_w_sum, &mut c.gpu_w_n, r.gpu_w);
            if r.cpu_t.is_finite() {
                c.cpu_t_max = c.cpu_t_max.max(r.cpu_t);
            }
            c.thr += r.thr as usize;
            if r.load.is_finite() {
                c.load_n += 1;
                if r.load >= 95.0 {
                    c.bound += 1;
                }
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(cap_rank(c.cap)));
        out
    }

    /// The report, if the session was long enough and something was measured.
    pub fn finish(&self, end: i64) -> Option<Report> {
        let seconds = end - self.start;
        if seconds < MIN_SECONDS || self.samples < MIN_SAMPLES {
            return None;
        }
        let temps = |v: &[f64]| {
            (v.len() >= MIN_SAMPLES).then(|| Temps {
                mean: mean(v),
                p95: percentile(v, 0.95),
                max: v.iter().cloned().fold(f64::MIN, f64::max),
            })
        };
        let avg = |v: &[f64]| (v.len() >= MIN_SAMPLES).then(|| mean(v));
        let fps = (self.fps.len() >= MIN_SAMPLES).then(|| Fps {
            mean: mean(&self.fps),
            median: percentile(&self.fps, 0.5),
            lowest: self.fps.iter().cloned().fold(f64::MAX, f64::min),
        });
        let share = |k: usize, n: usize| if n == 0 { 0.0 } else { k as f64 / n as f64 };
        let gpu_limits = (self.reasons.len() >= MIN_SAMPLES).then(|| {
            let n = self.reasons.len();
            let count = |m: u64| self.reasons.iter().filter(|&&r| r & m != 0).count();
            GpuLimits {
                n,
                power: share(count(reasons::POWER_CAP), n),
                heat: share(count(reasons::SW_THERMAL | reasons::HW_THERMAL), n),
                hardware: share(count(reasons::HW_SLOWDOWN | reasons::HW_POWER_BRAKE), n),
            }
        });
        let vram = (self.vram_used.len() >= MIN_SAMPLES).then(|| Vram {
            peak: self.vram_used.iter().cloned().fold(0.0, f64::max),
            mean: mean(&self.vram_used),
            total: self.vram_total,
        });
        let battery = (self.battery.len() >= MIN_SAMPLES).then(|| BatteryUse {
            n: self.battery.len(),
            mean_pct: mean(&self.battery),
            full: share(self.battery.iter().filter(|&&p| p >= 99.0).count(), self.battery.len()),
            plugged: share(self.plugged.iter().filter(|&&v| v).count(), self.plugged.len()),
            charging: share(self.charging.iter().filter(|&&v| v).count(), self.charging.len()),
            temp: temps(&self.battery_t),
            full_wh: self.battery_full_wh,
        });
        let r = Report {
            insights: None,
            game: self.game.clone(),
            start: self.start,
            seconds,
            samples: self.samples,
            cpu: temps(&self.cpu),
            gpu: temps(&self.gpu),
            cpu_watts: avg(&self.cpu_w),
            gpu_watts: avg(&self.gpu_w),
            fps,
            throttling: self.throttled as f64 / self.samples as f64,
            cap: if self.caps.is_empty() { 0.0 } else { mean(&self.caps) },
            limit: limit(&self.gpu_load, &self.fps),
            by_cap: self.by_cap(false),
            by_cap_play: Some(self.by_cap(true)),
            probe: self.probe,
            hotspot: temps(&self.hotspot),
            gpu_limits,
            vram,
            start_temp: (!self.first_gpu.is_empty()).then(|| self.first_gpu.iter().cloned().fold(f64::MAX, f64::min)),
            battery,
            own_cpu: match (self.own_cpu_start, self.own_cpu_end) {
                (Some(a), Some(b)) if b >= a && self.threads > 0 => Some(crate::policy::setup_check::cpu_share_of(b - a, seconds as u64 * 1000, self.threads)),
                _ => None,
            },
            performance: Some(self.performance.finish()),
            fps_followed: match self.others.iter().max_by_key(|(_, n)| **n) {
                Some((p, n)) if fps.is_none() && *n >= MIN_SAMPLES => p.clone(),
                _ => String::new(),
            },
        };
        (r.cpu.is_some() || r.gpu.is_some() || r.fps.is_some()).then_some(r)
    }
}

/// The GPU's limits and video memory for the report, from HWiNFO's readings (12.3.1): the
/// reasons as the NVIDIA driver's bits (power cap, heat; idle below 30 % load), and the video
/// memory used and in all, in bytes. None where HWiNFO does not show them.
pub fn gpu_strain(x: &SensorSample) -> (Option<u64>, Option<(u64, u64)>) {
    let limits = (x.gpu_limit_power.is_some() || x.gpu_limit_heat.is_some()).then(|| {
        let mut r = 0;
        if finite(x.gpu_usage, 0.0, 100.0) && x.gpu_usage < 30.0 {
            r |= reasons::IDLE;
        }
        if x.gpu_limit_power == Some(true) {
            r |= reasons::POWER_CAP;
        }
        if x.gpu_limit_heat == Some(true) {
            r |= reasons::SW_THERMAL;
        }
        r
    });
    let vram = match (x.vram_mb, x.vram_pct) {
        (Some(mb), Some(pct)) if mb > 0.0 && pct > 0.0 => {
            let used = mb * (1u64 << 20) as f64;
            Some((used as u64, (used * 100.0 / pct) as u64))
        }
        _ => None,
    };
    (limits, vram)
}

/// A share of readings that stays readable when small: "3 %" (with `space` before the sign), or
/// "1 of 1369 readings" below 1 % (12.3.0).
pub fn share_of(k: usize, n: usize, space: &str) -> String {
    if k == 0 || n == 0 || k * 100 >= n {
        format!("{:.0}{space}%", if n == 0 { 0.0 } else { 100.0 * k as f64 / n as f64 })
    } else {
        format!("{k} of {n} readings")
    }
}

/// Orders caps: no cap (0) above every cap.
pub fn cap_rank(cap: u32) -> u32 {
    if cap == 0 {
        u32::MAX
    } else {
        cap
    }
}

/// What held the frame rate back, if the readings show it clearly:
/// - "GPU": the GPU was at 95 % load or more for most of the session (the CPU cap did not cost
///   frames then);
/// - "Frame cap": the FPS sat at one value (within 3 %) for most of the session, below full
///   GPU load: a limit such as the one in NVIDIA App.
///
/// Otherwise nothing is claimed.
pub fn limit(gpu_load: &[f64], fps: &[f64]) -> String {
    if gpu_load.len() >= MIN_SAMPLES && gpu_load.iter().filter(|&&l| l >= 95.0).count() * 10 >= gpu_load.len() * 7 {
        return "GPU".into();
    }
    if fps.len() >= MIN_SAMPLES {
        let m = percentile(fps, 0.5);
        let flat = fps.iter().filter(|&&f| (f - m).abs() <= m * 0.03).count() * 10 >= fps.len() * 8;
        let load_ok = gpu_load.is_empty() || percentile(gpu_load, 0.5) < 90.0;
        if flat && load_ok {
            return "Frame cap".into();
        }
    }
    String::new()
}

impl Report {
    /// The warmest band of CPU and GPU.
    pub fn comfort(&self) -> Option<Comfort> {
        let c = self.cpu.map(|t| Comfort::of(t.p95, CPU_BANDS));
        let g = self.gpu.map(|t| Comfort::of(t.p95, GPU_BANDS));
        c.max(g)
    }

    /// Readings with thermal throttling.
    pub fn throttled(&self) -> usize {
        (self.throttling * self.samples as f64).round() as usize
    }

    /// "FPS not measured", and why when it is known.
    fn fps_missing(&self) -> String {
        if self.fps_followed.is_empty() {
            "not measured".into()
        } else {
            format!("not measured (HWiNFO's PresentMon followed {})", self.fps_followed)
        }
    }

    /// FPS per watt of CPU package and GPU, when all three were measured.
    pub fn fps_per_watt(&self) -> Option<f64> {
        if let Some(stats) = &self.performance {
            return stats.fps_per_watt;
        }
        // Legacy reports did not store simultaneous readings.
        match (self.fps, self.cpu_watts, self.gpu_watts) {
            (Some(f), Some(c), Some(g)) if c + g > 0.0 => Some(f.mean / (c + g)),
            _ => None,
        }
    }

    /// For the interface: a heading and two lines.
    pub fn lines(&self, when: &str) -> [String; 3] {
        let comfort = self.comfort().map(|c| format!(" · {}", c.text())).unwrap_or_default();
        let head = format!("Last session: {when} · {}{comfort}", duration(self.seconds));
        let t = |name: &str, x: Option<Temps>| x.map(|t| format!("{name} {:.0} °C (P95 {:.0})", t.mean, t.p95));
        let temps = [t("CPU", self.cpu), t("GPU", self.gpu)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let mut perf = Vec::new();
        if let Some(f) = self.fps {
            perf.push(format!("{:.0} FPS (lowest {:.0})", f.mean, f.lowest));
        } else if !self.fps_followed.is_empty() {
            perf.push(format!("FPS unavailable (ignored {})", self.fps_followed));
        } else if self.performance.is_some() {
            perf.push("FPS unavailable".into());
        }
        match (self.cpu_watts, self.gpu_watts) {
            (Some(c), Some(g)) => perf.push(format!("CPU+GPU {:.0} W", c + g)),
            (Some(c), None) => perf.push(format!("CPU {c:.0} W")),
            (None, Some(g)) => perf.push(format!("GPU {g:.0} W")),
            _ => {}
        }
        if let Some(e) = self.fps_per_watt() {
            perf.push(format!("{e:.2} FPS/W"));
        }
        match self.limit.as_str() {
            "GPU" => perf.push("GPU-bound".into()),
            "Frame cap" => perf.push("frame cap".into()),
            _ => {}
        }
        if self.throttling > 0.0 {
            perf.push(format!("throttling {}", share_of(self.throttled(), self.samples, " ")));
        }
        [head, if temps.is_empty() { "No temperatures measured".into() } else { temps }, perf.join(" · ")]
    }

    /// For the events log: one line with every number.
    pub fn log_line(&self) -> String {
        let t = |x: Option<Temps>| {
            x.map(|t| format!("mean {:.1} C, p95 {:.0} C, max {:.0} C", t.mean, t.p95, t.max))
                .unwrap_or_else(|| "not measured".into())
        };
        let w = |x: Option<f64>| x.map(|w| format!("{w:.1} W")).unwrap_or_else(|| "not measured".into());
        let fps = self
            .fps
            .map(|f| format!("mean {:.1}, median {:.0}, lowest reading {:.0}", f.mean, f.median, f.lowest))
            .unwrap_or_else(|| self.fps_missing());
        format!(
            "Session report {} ({}, {} readings): CPU {} | GPU {} | CPU package {} | GPU {} | FPS {} | FPS per W (CPU+GPU) {} | throttling {} | cap {} | limit {} | {}",
            self.game,
            duration(self.seconds),
            self.samples,
            t(self.cpu),
            t(self.gpu),
            w(self.cpu_watts),
            w(self.gpu_watts),
            fps,
            self.fps_per_watt().map(|e| format!("{e:.2}")).unwrap_or_else(|| "not measured".into()),
            share_of(self.throttled(), self.samples, ""),
            if self.cap > 0.0 { format!("{:.2} GHz", self.cap / 1000.0) } else { "none".into() },
            if self.limit.is_empty() { "not clear" } else { &self.limit },
            self.comfort().map(|c| c.text()).unwrap_or("no temperatures"),
        ) + &self.log_extras()
    }

    /// The 12.2.0 readings for the log: each cap, the GPU's limits, memory and hot spot, the
    /// start temperature and the battery.
    fn log_extras(&self) -> String {
        let mut parts = Vec::new();
        let caps: Vec<String> = self
            .by_cap
            .iter()
            .map(|c| {
                let mut v = vec![format!("{} n={}", cap_text(c.cap), c.n)];
                if let Some(f) = c.fps() {
                    v.push(format!("{f:.1} FPS"));
                }
                if let Some(w) = c.cpu_w() {
                    v.push(format!("CPU {w:.1} W"));
                }
                if let Some(t) = c.cpu_t() {
                    v.push(format!("{t:.1} C"));
                }
                if c.cpu_t_max > 0.0 {
                    v.push(format!("max {:.0} C", c.cpu_t_max));
                }
                if c.thr > 0 {
                    v.push(format!("throttled {}", c.thr));
                }
                if let Some(w) = c.gpu_w() {
                    v.push(format!("GPU {w:.1} W"));
                }
                if let Some(b) = c.gpu_bound() {
                    v.push(format!("GPU-bound {:.0}%", b * 100.0));
                }
                v.join(" ")
            })
            .collect();
        if !caps.is_empty() {
            parts.push(format!("by cap: {}", caps.join("; ")));
        }
        if let Some(l) = self.gpu_limits {
            parts.push(format!(
                "GPU held by power {:.0}%, heat {:.0}%, hardware {:.0}% of {} busy readings",
                l.power * 100.0,
                l.heat * 100.0,
                l.hardware * 100.0,
                l.n
            ));
        }
        if let Some(v) = self.vram {
            parts.push(format!("video memory peak {:.1} of {:.1} GB, mean {:.1}", v.peak, v.total, v.mean));
        }
        if let Some(h) = self.hotspot {
            parts.push(format!("GPU hot spot mean {:.1} C, p95 {:.0} C, max {:.0} C", h.mean, h.p95, h.max));
        }
        if let Some(t) = self.start_temp {
            parts.push(format!("started at {t:.0} C"));
        }
        if let Some(b) = self.battery {
            let mut s = format!(
                "battery {:.0}% mean, full {:.0}%, plugged in {:.0}%, charging {:.0}%",
                b.mean_pct,
                b.full * 100.0,
                b.plugged * 100.0,
                b.charging * 100.0
            );
            if let Some(t) = b.temp {
                s += &format!(", {:.1} C mean, max {:.0} C", t.mean, t.max);
            }
            if let Some(w) = b.full_wh {
                s += &format!(", full charge {w:.1} Wh");
            }
            parts.push(s);
        }
        if let Some(stats) = &self.performance {
            stats.append_log(&mut parts);
        }
        if let Some(c) = self.own_cpu {
            parts.push(format!("this program used {} of the CPU", crate::policy::setup_check::cpu_share(c)));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" | {}", parts.join(" | "))
        }
    }
}

/// A cap as shown: "3.4 GHz", "3.45 GHz", or "No cap".
pub fn cap_text(cap: u32) -> String {
    match cap {
        0 => "No cap".into(),
        c if c % 100 == 0 => format!("{:.1} GHz", c as f64 / 1000.0),
        c => format!("{:.2} GHz", c as f64 / 1000.0),
    }
}

/// Local "dd/mm HH:MM" for a Unix time and the UTC offset in minutes.
pub fn stamp(unix: i64, offset_min: i32) -> String {
    let t = unix + offset_min as i64 * 60;
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Days to civil date (H. Hinnant's algorithm).
    let z = days + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{d:02}/{m:02} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

pub fn duration(s: i64) -> String {
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{} min", m.max(1))
    }
}

/// Adds a report to the kept ones (the newest last, at most KEEP).
pub fn keep(reports: &mut Vec<Report>, r: Report) {
    reports.push(r);
    if reports.len() > KEEP {
        let extra = reports.len() - KEEP;
        reports.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(poll: i64, cpu: f64, gpu: f64, load: f64, fps: f64, game: &str) -> SensorSample {
        SensorSample {
            poll,
            temp: cpu,
            gpu,
            gpu_usage: load,
            fps,
            fps_group: format!("presentmon [{game}]"),
            watts: 40.0,
            gpu_watts: 85.0,
            ..Default::default()
        }
    }

    #[test]
    fn the_gpu_strain_from_hwinfo() {
        // 12.3.1: what NVML gave every 30 s, from HWiNFO's readings instead.
        let x = SensorSample {
            gpu_usage: 97.0,
            gpu_limit_power: Some(true),
            gpu_limit_heat: Some(false),
            vram_mb: Some(7_700.0),
            vram_pct: Some(94.0),
            ..Default::default()
        };
        let (r, v) = gpu_strain(&x);
        assert_eq!(r, Some(reasons::POWER_CAP));
        let (used, total) = v.unwrap();
        assert!(used == 7_700 << 20 && (total as f64 / (1u64 << 30) as f64 - 8.0).abs() < 0.01, "{used} {total}");
        let idle = SensorSample {
            gpu_usage: 5.0,
            gpu_limit_heat: Some(true),
            ..Default::default()
        };
        assert_eq!(gpu_strain(&idle).0, Some(reasons::IDLE | reasons::SW_THERMAL));
        assert_eq!(gpu_strain(&SensorSample::default()), (None, None));
        // Through the recorder, as a session sums it up.
        let mut rec = Recorder::new("rdr2.exe", 0);
        for i in 0..20 {
            let mut s = sample(5 * (i + 1), 78.0, 70.0, 97.0, f64::NAN, "rdr2.exe");
            let mb = 7_000.0 + i as f64 * 10.0;
            (s.gpu_limit_power, s.gpu_limit_heat, s.vram_mb, s.vram_pct) = (Some(i % 2 == 0), Some(i == 3), Some(mb), Some(mb / 8_192.0 * 100.0));
            let (gpu_reasons, vram) = gpu_strain(&s);
            rec.add(
                &s,
                3400,
                &Extras {
                    gpu_reasons,
                    vram,
                    ..Default::default()
                },
            );
        }
        let rep = rec.finish(600).unwrap();
        let l = rep.gpu_limits.unwrap();
        assert!(l.n == 20 && l.power == 0.5 && l.heat == 0.05 && l.hardware == 0.0, "{l:?}");
        let v = rep.vram.unwrap();
        assert!((v.peak - 7_190.0 / 1024.0).abs() < 1e-9 && (v.total - 8.0).abs() < 0.01, "{v:?}");
    }

    /// What counts as play: the GPU's 20-second average, so the reading where a throttled CPU
    /// starved the GPU stays in, and a pause leaves within half a minute (12.7.1).
    #[test]
    fn play_on_the_gpus_average() {
        let mut r = Recorder::new("rdr2.exe", 1_000);
        for i in 0..120 {
            let t = 5 * i;
            // 85 W, one throttled reading at 6 W at 300 s, a pause at 9 W from 400 s.
            let gpu_watts = if t == 300 || t >= 400 {
                if t == 300 {
                    6.0
                } else {
                    9.0
                }
            } else {
                85.0
            };
            let x = SensorSample {
                poll: 1_000 + t,
                temp: if t == 300 { 92.0 } else { 80.0 },
                throttle: t == 300,
                watts: 20.0,
                gpu_watts,
                ..Default::default()
            };
            r.add(&x, 3200, &Extras::default());
        }
        let rep = r.finish(1_600).unwrap();
        let play = &rep.by_cap_play.unwrap()[0];
        // 0-395 s and the first readings of the pause, until the average falls under 30 W.
        assert!(play.thr == 1 && (85..=87).contains(&play.n), "{play:?}");
        assert_eq!(rep.by_cap[0].n, 120);
        // Without the GPU's power, every reading counts, as for the engine's waits.
        let mut r = Recorder::new("rdr2.exe", 1_000);
        for i in 0..20 {
            r.add(
                &SensorSample {
                    poll: 1_000 + 5 * i,
                    temp: 80.0,
                    watts: 20.0,
                    gpu_watts: f64::NAN,
                    ..Default::default()
                },
                3200,
                &Extras::default(),
            );
        }
        assert_eq!(r.finish(1_100).unwrap().by_cap_play.unwrap()[0].n, 20);
    }

    #[test]
    fn a_comfortable_gpu_bound_session() {
        let mut r = Recorder::new("rdr2.exe", 1_000);
        for i in 0..240 {
            // 20 minutes every 5 s: CPU 66-75 C, GPU 64-71 C at 97 % load, 95-105 FPS.
            let k = (i % 10) as f64;
            r.add(&sample(1_000 + 5 * i, 66.0 + k, 64.0 + k * 0.7, 97.0, 95.0 + k, "rdr2.exe"), 3400, &Extras::default());
        }
        let rep = r.finish(1_000 + 1_200).unwrap();
        assert_eq!(rep.samples, 240);
        assert_eq!(rep.limit, "GPU");
        assert_eq!(rep.comfort(), Some(Comfort::Comfortable));
        let cpu = rep.cpu.unwrap();
        assert!((cpu.mean - 70.5).abs() < 1e-9 && cpu.p95 == 75.0 && cpu.max == 75.0, "{cpu:?}");
        let f = rep.fps.unwrap();
        assert!(f.lowest == 95.0 && f.median == 99.0, "{f:?}");
        assert!((rep.fps_per_watt().unwrap() - 99.5 / 125.0).abs() < 1e-9);
        assert_eq!(rep.cap, 3400.0);
        let [head, temps, perf] = rep.lines("08/12 21:40");
        assert_eq!(head, "Last session: 08/12 21:40 · 20 min · comfortable");
        assert_eq!(temps, "CPU 70 °C (P95 75) · GPU 67 °C (P95 70)");
        assert_eq!(perf, "100 FPS (lowest 95) · CPU+GPU 125 W · 0.80 FPS/W · GPU-bound");
        assert!(rep.log_line().starts_with("Session report rdr2.exe (20 min, 240 readings): CPU mean 70.5 C, p95 75 C, max 75 C"));
    }

    #[test]
    fn caps_gpu_limits_memory_hot_spot_and_battery() {
        let mut r = Recorder::new("rdr2.exe", 0);
        r.battery_full_wh = Some(74.6);
        // This program: 1.2 s of CPU over the 10 minutes, on 20 threads.
        (r.own_cpu_start, r.own_cpu_end, r.threads) = (Some(5_000), Some(6_200), 20);
        for i in 0..120u64 {
            // 5 minutes at 3.4 GHz, then 5 at 3.1 GHz: the same frames, less CPU power. The
            // GPU warms from 50 C; its hot spot runs 11 C above it.
            let (cap, w, t) = if i < 60 { (3400, 44.0, 78.0) } else { (3100, 37.0, 74.0) };
            let mut x = sample(1 + 5 * i as i64, t, 50.0 + i.min(30) as f64, 97.0, 92.0, "rdr2.exe");
            x.watts = w;
            x.gpu_hotspot = x.gpu + 11.0;
            let why = match i {
                1 => reasons::IDLE,
                _ if i % 10 == 0 => reasons::SW_THERMAL | reasons::POWER_CAP,
                _ if i % 2 == 0 => reasons::POWER_CAP,
                _ => 0,
            };
            let e = Extras {
                gpu_reasons: Some(why),
                vram: Some(((6 << 30) + (i % 4) * (1 << 28), 8 << 30)),
                battery_pct: Some(100.0),
                plugged: Some(true),
                charging: Some(i < 12),
                battery_temp: Some(40.0 + (i % 5) as f64),
            };
            r.add(&x, cap, &e);
        }
        let rep = r.finish(600).unwrap();
        // The readings at each cap, highest first.
        let [hi, lo] = [rep.by_cap[0], rep.by_cap[1]];
        assert_eq!((rep.by_cap.len(), hi.cap, hi.n, lo.cap, lo.n), (2, 3400, 60, 3100, 60));
        assert_eq!(
            (hi.fps(), lo.fps(), hi.cpu_w(), lo.cpu_w(), lo.cpu_t()),
            (Some(92.0), Some(92.0), Some(44.0), Some(37.0), Some(74.0))
        );
        assert_eq!(hi.gpu_bound(), Some(1.0));
        // Why the GPU held its clocks, of the 119 busy readings (one was idle).
        let l = rep.gpu_limits.unwrap();
        assert_eq!(l.n, 119);
        assert!((l.power - 60.0 / 119.0).abs() < 1e-9 && (l.heat - 12.0 / 119.0).abs() < 1e-9 && l.hardware == 0.0, "{l:?}");
        // Video memory, the hot spot, the start (the coolest of the first six GPU readings).
        let v = rep.vram.unwrap();
        assert!((v.peak - 6.75).abs() < 1e-9 && v.total == 8.0, "{v:?}");
        assert_eq!(rep.hotspot.unwrap().max, 91.0);
        assert_eq!(rep.start_temp, Some(50.0));
        // The battery: full and plugged in throughout, charging the first minute.
        let b = rep.battery.unwrap();
        assert!(
            (b.full, b.plugged, b.mean_pct, b.full_wh) == (1.0, 1.0, 100.0, Some(74.6)) && (b.charging - 0.1).abs() < 1e-9,
            "{b:?}"
        );
        assert_eq!(b.temp.unwrap().max, 44.0);
        let log = rep.log_line();
        assert!(
            log.contains("| by cap: 3.4 GHz n=60 92.0 FPS CPU 44.0 W 78.0 C max 78 C GPU 85.0 W GPU-bound 100%; 3.1 GHz n=60"),
            "{log}"
        );
        assert_eq!((hi.cpu_t_max, lo.cpu_t_max, hi.thr + lo.thr), (78.0, 74.0, 0));
        assert!(
            log.contains("GPU held by power 50%, heat 10%, hardware 0% of 119 busy readings") && log.contains("video memory peak 6.8 of 8.0 GB"),
            "{log}"
        );
        assert!(
            log.contains("started at 50 C") && log.contains("battery 100% mean, full 100%, plugged in 100%, charging 10%, 42.0 C mean, max 44 C, full charge 74.6 Wh"),
            "{log}"
        );
        assert!((rep.own_cpu.unwrap() - 1_200.0 / (600_000.0 * 20.0)).abs() < 1e-12);
        assert!(log.ends_with("| this program used 0.01 % of the CPU"), "{log}");
        // A report of 12.1.0 still reads, without the new parts; a new one survives its file.
        let old: Report = serde_json::from_str(
            r#"{"Game":"rdr2.exe","Start":1,"Seconds":600,"Samples":120,"Cpu":null,"Gpu":null,"CpuWatts":null,"GpuWatts":null,"Fps":null,"Throttling":0.0,"Cap":3400.0,"Limit":"GPU"}"#,
        )
        .unwrap();
        assert!(old.by_cap.is_empty() && old.battery.is_none() && old.start_temp.is_none() && old.game == "rdr2.exe");
        assert_eq!(serde_json::from_str::<Report>(&serde_json::to_string(&rep).unwrap()).unwrap(), rep);
        assert_eq!(
            (cap_text(3400), cap_text(3450), cap_text(0)),
            ("3.4 GHz".to_string(), "3.45 GHz".to_string(), "No cap".to_string())
        );
    }

    #[test]
    fn bands_frame_caps_and_what_is_not_claimed() {
        // CPU P95 at 86 C: worth watching; GPU P95 at 84 C: worth a look; the warmer wins.
        assert_eq!(Comfort::of(80.0, CPU_BANDS), Comfort::Comfortable);
        assert_eq!(Comfort::of(86.0, CPU_BANDS), Comfort::Watch);
        assert_eq!(Comfort::of(84.0, GPU_BANDS), Comfort::Look);
        // FPS flat at 120 with the GPU at 70 %: a frame cap.
        let flat: Vec<f64> = (0..30).map(|i| 119.0 + (i % 3) as f64).collect();
        assert_eq!(limit(&[70.0; 30], &flat), "Frame cap");
        // Flat FPS with a full GPU is the GPU; varied FPS with a half-loaded GPU is not claimed.
        assert_eq!(limit(&[98.0; 30], &flat), "GPU");
        let varied: Vec<f64> = (0..30).map(|i| 60.0 + (i * 7 % 40) as f64).collect();
        assert_eq!(limit(&[60.0; 30], &varied), "");
        // FPS only from the game's own PresentMon group.
        let mut r = Recorder::new("rdr2.exe", 0);
        for i in 0..20 {
            r.add(&sample(5 * i, 70.0, 65.0, 50.0, 144.0, "dwm.exe"), 0, &Extras::default());
        }
        let rep = r.finish(100).unwrap();
        assert!(rep.fps.is_none() && rep.fps_per_watt().is_none() && rep.cap == 0.0);
        assert!(rep.log_line().contains("FPS not measured"));
        // Too short, or nothing measured: no report.
        assert!(Recorder::new("x.exe", 0).finish(30).is_none());
        let mut blank = Recorder::new("x.exe", 0);
        for i in 0..20 {
            blank.add(
                &SensorSample {
                    poll: 5 * i,
                    temp: f64::NAN,
                    gpu: f64::NAN,
                    fps: f64::NAN,
                    ..Default::default()
                },
                0,
                &Extras::default(),
            );
        }
        assert!(blank.finish(100).is_none());
        // Kept: the newest KEEP.
        let mut kept = Vec::new();
        for i in 0..(KEEP + 5) {
            keep(
                &mut kept,
                Report {
                    start: i as i64,
                    ..Default::default()
                },
            );
        }
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept[0].start, 5);
        assert_eq!(duration(4_320), "1 h 12 min");
        // 2026-12-06 17:04:13 in Riyadh (UTC+3), and a year's turn.
        assert_eq!(stamp(1_796_565_853, 180), "06/12 17:04");
        assert_eq!(stamp(1_798_761_599, 0), "31/12 23:59");
        assert_eq!(stamp(1_798_761_600, 0), "01/01 00:00");
        assert_eq!(duration(20), "1 min");
    }
}
