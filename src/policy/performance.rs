//! Session-only GPU and game frame telemetry. No control decisions depend on these values.
//! Aggregations consume the existing, deduplicated 5-second polls. No per-poll disk writes.
use super::sample::{finite, SensorSample};
use super::session_report::MIN_SAMPLES;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A separate view of demanding scenes. Independent of the engine's play detector.
pub const HIGH_LOAD: f64 = 90.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub p05: f64,
    pub median: f64,
    pub p95: f64,
    pub max: f64,
}
fn summarize(v: &[f64]) -> Option<Stats> {
    if v.len() < MIN_SAMPLES {
        return None;
    }
    let mut sorted = v.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = v.len();
    let rank = |p: usize| sorted[(n * p).div_ceil(100) - 1];
    Some(Stats {
        n,
        mean: v.iter().sum::<f64>() / n as f64,
        p05: rank(5),
        median: rank(50),
        p95: rank(95),
        max: sorted[n - 1],
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct OperatingPoint {
    pub mv: u32,
    pub n: usize,
    pub mean_mhz: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct GpuSummary {
    pub n: usize,
    pub core_mv: Option<Stats>,
    pub clock_mhz: Option<Stats>,
    pub effective_mhz: Option<Stats>,
    pub memory_mhz: Option<Stats>,
    pub memory_junction_c: Option<Stats>,
    pub load_pct: Option<Stats>,
    pub watts: Option<Stats>,
    pub temp_c: Option<Stats>,
    pub fps: Option<Stats>,
    pub power_limit_n: usize,
    pub power_limit_share: Option<f64>,
    pub thermal_limit_n: usize,
    pub thermal_limit_share: Option<f64>,
    /// A clock observed at this voltage in the same polls, never a pair of unrelated peaks.
    pub common_point: Option<OperatingPoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Performance {
    pub session: GpuSummary,
    pub high_load_min_pct: f64,
    pub high_load: Option<GpuSummary>,
    pub present_mon_n: usize,
    pub rtss_n: usize,
    pub paired_power_n: usize,
    pub fps_per_watt: Option<f64>,
    /// Distribution of HWiNFO's individual polling windows. Neither is a raw frame distribution.
    pub window_1pct_low_fps: Option<Stats>,
    pub window_mean_frame_ms: Option<Stats>,
}

#[derive(Clone, Debug, Default)]
struct Fraction {
    n: usize,
    yes: usize,
}
impl Fraction {
    fn add(&mut self, v: Option<bool>) {
        if let Some(on) = v {
            self.n += 1;
            self.yes += on as usize;
        }
    }
    fn finish(&self) -> Option<f64> {
        (self.n >= MIN_SAMPLES).then(|| self.yes as f64 / self.n as f64)
    }
}
#[derive(Clone, Debug, Default)]
struct Bucket {
    n: usize,
    mv: Vec<f64>,
    mhz: Vec<f64>,
    effective: Vec<f64>,
    memory: Vec<f64>,
    junction: Vec<f64>,
    load: Vec<f64>,
    watts: Vec<f64>,
    temp: Vec<f64>,
    fps: Vec<f64>,
    power: Fraction,
    heat: Fraction,
    pairs: BTreeMap<u32, (usize, f64)>,
}

fn push(v: &mut Vec<f64>, value: Option<f64>, min: f64, max: f64) {
    if let Some(x) = value.filter(|&x| finite(x, min, max)) {
        v.push(x);
    }
}

impl Bucket {
    fn add(&mut self, x: &SensorSample, fps: Option<f64>) {
        self.n += 1;
        let mv = x.gpu_mv.filter(|&v| finite(v, 100.0, 2000.0));
        let mhz = x.gpu_clock_mhz.filter(|&v| finite(v, 1.0, 6000.0));
        self.mv.extend(mv);
        self.mhz.extend(mhz);
        if let (Some(v), Some(c)) = (mv, mhz) {
            let entry = self.pairs.entry(v.round() as u32).or_default();
            entry.0 += 1;
            entry.1 += c;
        }
        push(&mut self.effective, x.gpu_effective_mhz, 1.0, 6000.0);
        push(&mut self.memory, x.gpu_memory_mhz, 1.0, 30000.0);
        push(&mut self.junction, x.gpu_memory_temp, 1.0, 150.0);
        push(&mut self.load, Some(x.gpu_usage), 0.0, 100.0);
        push(&mut self.watts, Some(x.gpu_watts), 0.1, 400.0);
        push(&mut self.temp, Some(x.gpu), 1.0, 125.0);
        self.fps.extend(fps);
        self.power.add(x.gpu_limit_power);
        self.heat.add(x.gpu_limit_heat);
    }
    fn finish(&self) -> GpuSummary {
        let common_point = self.pairs.iter().max_by_key(|(_, (n, _))| *n).and_then(|(&mv, &(n, sum))| {
            (n >= MIN_SAMPLES).then(|| OperatingPoint {
                mv,
                n,
                mean_mhz: sum / n as f64,
            })
        });
        GpuSummary {
            n: self.n,
            core_mv: summarize(&self.mv),
            clock_mhz: summarize(&self.mhz),
            effective_mhz: summarize(&self.effective),
            memory_mhz: summarize(&self.memory),
            memory_junction_c: summarize(&self.junction),
            load_pct: summarize(&self.load),
            watts: summarize(&self.watts),
            temp_c: summarize(&self.temp),
            fps: summarize(&self.fps),
            power_limit_n: self.power.n,
            power_limit_share: self.power.finish(),
            thermal_limit_n: self.heat.n,
            thermal_limit_share: self.heat.finish(),
            common_point,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Collector {
    session: Bucket,
    high: Bucket,
    present_mon: usize,
    rtss: usize,
    paired_n: usize,
    paired_fps: f64,
    paired_watts: f64,
    lows: Vec<f64>,
    frame_ms: Vec<f64>,
}
impl Collector {
    pub fn add(&mut self, x: &SensorSample, game: &str) {
        let fps = x.game_fps(game);
        self.session.add(x, fps);
        if finite(x.gpu_usage, HIGH_LOAD, 100.0) {
            self.high.add(x, fps);
        }
        if let Some(fps) = fps {
            if x.from_rtss() {
                self.rtss += 1;
            } else {
                self.present_mon += 1;
                push(&mut self.lows, x.fps_low_window, 0.1, 1000.0);
                push(&mut self.frame_ms, x.frame_ms, 0.1, 1000.0);
            }
            // Same rows in numerator and denominator, including when FPS appears late.
            if finite(x.watts, 0.1, 300.0) && finite(x.gpu_watts, 0.1, 400.0) {
                self.paired_n += 1;
                self.paired_fps += fps;
                self.paired_watts += x.watts + x.gpu_watts;
            }
        }
    }
    pub fn finish(&self) -> Performance {
        Performance {
            session: self.session.finish(),
            high_load_min_pct: HIGH_LOAD,
            high_load: (self.high.n >= MIN_SAMPLES).then(|| self.high.finish()),
            present_mon_n: self.present_mon,
            rtss_n: self.rtss,
            paired_power_n: self.paired_n,
            fps_per_watt: (self.paired_n >= MIN_SAMPLES).then(|| self.paired_fps / self.paired_watts),
            window_1pct_low_fps: summarize(&self.lows),
            window_mean_frame_ms: summarize(&self.frame_ms),
        }
    }
}

impl GpuSummary {
    fn core_line(&self) -> Option<String> {
        let mut v = Vec::new();
        if let Some(c) = self.clock_mhz {
            v.push(format!("{:.0} MHz", c.mean));
        }
        if let Some(m) = self.core_mv {
            v.push(format!("{:.0} mV", m.mean));
        }
        if v.is_empty() {
            return None;
        }
        if let Some(e) = self.effective_mhz {
            v.push(format!("{:.0} MHz effective", e.mean));
        }
        Some(v.join(" · "))
    }
    fn log(&self, name: &str) -> Option<String> {
        let mut v = Vec::new();
        for (value, label) in [
            (self.clock_mhz, "MHz"),
            (self.core_mv, "mV"),
            (self.effective_mhz, "effective MHz"),
            (self.memory_mhz, "memory MHz"),
            (self.memory_junction_c, "memory junction C"),
        ] {
            if let Some(s) = value {
                v.push(format!(
                    "{label} mean {:.1}, p95 {:.1}, max {:.1} (n={})",
                    s.mean, s.p95, s.max, s.n
                ));
            }
        }
        if v.is_empty() {
            return None;
        }
        if let Some(p) = self.common_point {
            v.push(format!("at {} mV mean {:.0} MHz (n={})", p.mv, p.mean_mhz, p.n));
        }
        if let Some(w) = self.watts {
            v.push(format!("{:.1} W mean, {:.1} W peak", w.mean, w.max));
        }
        if let Some(t) = self.temp_c {
            v.push(format!("{:.1} C mean", t.mean));
        }
        if let Some(l) = self.power_limit_share {
            v.push(format!("power limit {:.1}% (n={})", l * 100.0, self.power_limit_n));
        }
        if let Some(l) = self.thermal_limit_share {
            v.push(format!("thermal limit {:.1}% (n={})", l * 100.0, self.thermal_limit_n));
        }
        if let Some(f) = self.fps {
            v.push(format!("{:.1} game FPS (n={})", f.mean, f.n));
        }
        Some(format!("{name} n={}: {}", self.n, v.join(", ")))
    }
}
impl Performance {
    pub fn gpu_row(&self) -> Option<(String, String)> {
        if let Some(line) = self.high_load.as_ref().and_then(GpuSummary::core_line) {
            return Some((format!("GPU ≥{:.0}% load", self.high_load_min_pct), line));
        }
        Some(("GPU average".into(), self.session.core_line()?))
    }
    pub fn frame_source(&self) -> &'static str {
        match (self.present_mon_n > 0, self.rtss_n > 0) {
            (true, true) => "PresentMon + RTSS",
            (false, true) => "RTSS",
            (true, false) => "PresentMon",
            _ => "No game FPS",
        }
    }
    pub fn append_log(&self, parts: &mut Vec<String>) {
        parts.extend(self.session.log("GPU full session"));
        if let Some(h) = &self.high_load {
            parts.extend(h.log(&format!("GPU load >= {:.0}%", self.high_load_min_pct)));
        }
        parts.push(format!(
            "game FPS polls: PresentMon {}, RTSS {}, paired with power {} of {}",
            self.present_mon_n, self.rtss_n, self.paired_power_n, self.session.n
        ));
        if let Some(s) = self.window_mean_frame_ms {
            parts.push(format!("mean frame time {:.2} ms across {} PresentMon windows", s.mean, s.n));
        }
        if let Some(s) = self.window_1pct_low_fps {
            parts.push(format!("mean of {} PresentMon window 1% lows {:.1} FPS", s.n, s.mean));
        }
    }
}
