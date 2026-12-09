//! Built-in sensing (builtin_sensors.go, 11.7.0): what Windows itself provides, with no extra
//! program.
//!
//! The CPU's own digital sensors and throttling flags can only be read through a kernel
//! driver, which is why HWiNFO ships one; this program installs no driver. Windows does expose
//! ACPI thermal zones (from the laptop's firmware) as performance counters, and the NVIDIA
//! driver exposes GPU readings through nvml.dll. A thermal zone may or may not track the CPU on
//! a given laptop, so a zone is used only after it has been calibrated against HWiNFO during
//! one ordinary game session; after that HWiNFO is optional.

use super::adaptive::{CTL_FILTER_TAU, CTL_GAP_RESET, SOURCE_HWINFO, SOURCE_WINDOWS};
use super::sample::finite;
use super::sensors::{Fault, SmError};
use super::{format_date, Ms};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SOURCE_NONE: &str = "";

#[derive(Debug, Clone, PartialEq)]
pub struct WindowsZone {
    pub name: String,
    pub celsius: f64,
}

pub fn zone(name: &str, celsius: f64) -> WindowsZone {
    WindowsZone { name: name.into(), celsius }
}

/// One read of the built-in sources. NaN or empty means unavailable.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowsSensors {
    pub zones: Vec<WindowsZone>,
    pub zone_err: Option<String>,
    /// "Energy Meter" counters, raw values (units unconfirmed).
    pub energy: Vec<WindowsZone>,
    pub energy_err: Option<String>,
    /// Processor Information(_Total)\% Performance Limit.
    pub perf_limit: f64,
    pub gpu_name: String,
    pub gpu_temp: f64,
    pub gpu_power_w: f64,
    pub gpu_load: f64,
    pub gpu_err: Option<String>,
}

pub fn empty_windows_sensors() -> WindowsSensors {
    let nan = f64::NAN;
    WindowsSensors { zones: vec![], zone_err: None, energy: vec![], energy_err: None, perf_limit: nan, gpu_name: String::new(), gpu_temp: nan, gpu_power_w: nan, gpu_load: nan, gpu_err: None }
}

impl WindowsSensors {
    pub fn zone(&self, name: &str) -> Option<f64> {
        self.zones.iter().find(|z| z.name == name && finite(z.celsius, 0.0, 125.0)).map(|z| z.celsius)
    }
}

/// Maps one thermal zone to the CPU temperature the engine regulates (HWiNFO's, averaged):
/// CPU ≈ Slope × zone + Offset. Stored in settings.json as "SensorCal" (Go field names).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SensorCalibration {
    #[serde(rename = "Zone")]
    pub zone: String,
    #[serde(rename = "Slope")]
    pub slope: f64,
    #[serde(rename = "Offset")]
    pub offset: f64,
    #[serde(rename = "R2")]
    pub r2: f64,
    #[serde(rename = "Resid")]
    pub resid: f64,
    #[serde(rename = "Samples")]
    pub samples: i64,
    #[serde(rename = "Date")]
    pub date: String,
    /// The latest attempt found no usable zone.
    #[serde(rename = "Failed")]
    pub failed: bool,
    /// Why it failed, for the report.
    #[serde(rename = "Note")]
    pub note: String,
}

pub const CAL_MIN_SAMPLES: i64 = 120; // steady paired 5-second readings: at least 10 minutes of play
pub const CAL_MIN_R2: f64 = 0.6;
pub const CAL_MAX_RESID: f64 = 3.5; // °C
pub const CAL_MIN_SLOPE: f64 = 0.5;
pub const CAL_MAX_SLOPE: f64 = 2.0;
pub const CAL_MIN_ZONE_SD: f64 = 1.0; // °C: a zone that barely moves cannot follow the CPU
pub const CAL_MIN_CPU_SD: f64 = 2.0; // °C: the session must contain real temperature changes
/// Without throttling flags the engine aims 1 °C lower and never above 80 °C: on this laptop
/// throttling starts near 81 °C.
pub const WINDOWS_TARGET_CAP: f64 = 80.0;
pub const WINDOWS_TARGET_MARGIN: f64 = 1.0;

impl SensorCalibration {
    pub fn usable(&self) -> bool {
        !self.failed
            && !self.zone.is_empty()
            && self.samples >= CAL_MIN_SAMPLES
            && (CAL_MIN_SLOPE..=CAL_MAX_SLOPE).contains(&self.slope)
            && self.r2 >= CAL_MIN_R2
            && self.resid <= CAL_MAX_RESID
            && finite(self.offset, -100.0, 100.0)
    }

    pub fn estimate(&self, zone: f64) -> f64 {
        self.slope * zone + self.offset
    }

    pub fn describe(&self) -> String {
        if self.usable() {
            format!(
                "zone {}: CPU ≈ {:.2} × zone {:+.1} °C (fit R² {:.2}, typical error {:.1} °C, {} readings, {})",
                self.zone, self.slope, self.offset, self.r2, self.resid, self.samples, self.date
            )
        } else if self.failed {
            format!("no Windows thermal zone followed the CPU closely enough: {}", self.note)
        } else {
            "not calibrated yet".into()
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ZoneFit {
    n: i64,
    ema: f64,
    last: Ms,
    sx: f64,
    sy: f64,
    sxx: f64,
    syy: f64,
    sxy: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

pub const CAL_STEADY_WINDOW: usize = 7; // readings: now and 30 s ago at 5-second steps
pub const CAL_STEADY_DELTA: f64 = 1.5; // °C

/// Pairs each zone with the engine's averaged CPU temperature while both HWiNFO and Windows
/// report. Zone readings get the same 20-second average as the CPU, so the fit compares like
/// with like. Only steady stretches are fitted (the averaged CPU temperature moved at most
/// 1.5 °C over the last 30 s): a firmware sensor usually lags the CPU, and fitting through
/// warm-up and cool-down ramps would understate the relationship.
#[derive(Debug, Clone, Default)]
pub struct Calibrator {
    zones: BTreeMap<String, ZoneFit>,
    recent: Vec<f64>,
    last_add: Option<Ms>,
}

impl Calibrator {
    pub fn add(&mut self, now: Ms, cpu_avg: f64, zones: &[WindowsZone]) {
        if !finite(cpu_avg, 0.0, 125.0) {
            return;
        }
        let gap = self.last_add.map(|l| (now - l) as f64 / 1000.0);
        if gap.is_none_or(|g| g <= 0.0 || g > CTL_GAP_RESET as f64) {
            self.recent.clear();
        }
        self.last_add = Some(now);
        self.recent.push(cpu_avg);
        if self.recent.len() > CAL_STEADY_WINDOW {
            self.recent.drain(..self.recent.len() - CAL_STEADY_WINDOW);
        }
        let steady = self.recent.len() == CAL_STEADY_WINDOW && (self.recent[self.recent.len() - 1] - self.recent[0]).abs() <= CAL_STEADY_DELTA;
        for z in zones {
            if !finite(z.celsius, 0.0, 125.0) {
                continue;
            }
            let f = match self.zones.get_mut(&z.name) {
                None => {
                    self.zones.insert(z.name.clone(), ZoneFit { ema: z.celsius, min_x: z.celsius, max_x: z.celsius, min_y: cpu_avg, max_y: cpu_avg, ..Default::default() });
                    self.zones.get_mut(&z.name).unwrap()
                }
                Some(f) => {
                    let dt = (now - f.last) as f64 / 1000.0;
                    if dt <= 0.0 || dt > CTL_GAP_RESET as f64 {
                        f.ema = z.celsius;
                    } else {
                        f.ema += (1.0 - (-dt / CTL_FILTER_TAU).exp()) * (z.celsius - f.ema);
                    }
                    f
                }
            };
            f.last = now;
            if !steady {
                continue;
            }
            let (x, y) = (f.ema, cpu_avg);
            f.n += 1;
            f.sx += x;
            f.sy += y;
            f.sxx += x * x;
            f.syy += y * y;
            f.sxy += x * y;
            f.min_x = f.min_x.min(x);
            f.max_x = f.max_x.max(x);
            f.min_y = f.min_y.min(y);
            f.max_y = f.max_y.max(y);
        }
    }

    /// Fits every zone and returns the best usable one, or a failed record that says why.
    /// None when no zone has enough readings to judge yet. `offset_min` is the local UTC offset
    /// for the date stamp.
    pub fn result(&self, now: Ms, offset_min: i32) -> Option<SensorCalibration> {
        let date = format_date(now, offset_min);
        let mut best: Option<SensorCalibration> = None;
        let mut notes = Vec::new();
        let mut judged = false;
        for (name, f) in &self.zones {
            if f.n < CAL_MIN_SAMPLES {
                continue;
            }
            judged = true;
            let n = f.n as f64;
            let (mx, my) = (f.sx / n, f.sy / n);
            let (vx, vy) = (f.sxx / n - mx * mx, f.syy / n - my * my);
            if vy < CAL_MIN_CPU_SD * CAL_MIN_CPU_SD {
                notes.push(format!("{name}: the CPU temperature hardly changed in this session"));
                continue;
            }
            if vx < CAL_MIN_ZONE_SD * CAL_MIN_ZONE_SD {
                notes.push(format!("{name}: stays near {mx:.0} °C"));
                continue;
            }
            let cov = f.sxy / n - mx * my;
            let slope = cov / vx;
            let r2 = cov * cov / (vx * vy);
            let resid = (vy * (1.0 - r2)).max(0.0).sqrt();
            let cand = SensorCalibration { zone: name.clone(), slope, offset: my - slope * mx, r2, resid, samples: f.n, date: date.clone(), ..Default::default() };
            if !cand.usable() {
                notes.push(format!("{name}: slope {slope:.2}, R² {r2:.2}, typical error {resid:.1} °C"));
                continue;
            }
            if best.as_ref().is_none_or(|b| cand.resid < b.resid) {
                best = Some(cand);
            }
        }
        if best.is_some() {
            return best;
        }
        judged.then(|| SensorCalibration { failed: true, note: notes.join("; "), date, ..Default::default() })
    }
}

/// Keeps a good earlier calibration when a later session cannot confirm one.
pub fn merge_calibration(old: &SensorCalibration, latest: &SensorCalibration) -> SensorCalibration {
    if latest.usable() || !old.usable() {
        latest.clone()
    } else {
        old.clone()
    }
}

/// Prefers HWiNFO (per-core sensors and throttling flags), then a calibrated Windows thermal
/// zone. Without either, the engine holds the profile's fixed cap.
pub fn pick_source(hw_err: Option<&Fault>, cal: &SensorCalibration, w: &WindowsSensors) -> (&'static str, f64) {
    if hw_err.is_none() {
        return (SOURCE_HWINFO, f64::NAN);
    }
    if cal.usable() {
        if let Some(z) = w.zone(&cal.zone) {
            return (SOURCE_WINDOWS, cal.estimate(z));
        }
    }
    (SOURCE_NONE, f64::NAN)
}

/// The temperature the controller aims for with a given source.
pub fn effective_target(target: i32, source: &str) -> f64 {
    if source == SOURCE_WINDOWS {
        (target as f64).min(WINDOWS_TARGET_CAP) - WINDOWS_TARGET_MARGIN
    } else {
        target as f64
    }
}

/// HWiNFO takes a few seconds after it starts before it shares its readings (6 to 10 s on this
/// laptop): within this many seconds of its start, no readings is no fault (12.5.0).
pub const HWINFO_STARTING_SECS: i64 = 60;

/// The reason while HWiNFO is starting; the session summary leaves those readings out.
pub const HWINFO_STARTING: &str = "HWiNFO is starting; its readings usually follow within half a minute";

/// Whether HWiNFO started within the last minute: its process's age, or the time since this
/// program started it, in seconds.
pub fn hwinfo_starting(process_age: Option<i64>, started_by_us: Option<i64>) -> bool {
    [process_age, started_by_us].iter().flatten().any(|&s| (0..HWINFO_STARTING_SECS).contains(&s))
}

/// Why the engine has no temperature source, in plain words. `starting`: HWiNFO started within
/// the last minute.
pub fn wait_reason(hwinfo_running: bool, hw_err: Option<&Fault>, cal: &SensorCalibration, missing_at: &str, starting: bool) -> String {
    let not_shared = hw_err.is_none_or(|e| *e == Fault::Sm(SmError::NoMutex) || *e == Fault::Sm(SmError::Unavailable));
    if starting && not_shared {
        return HWINFO_STARTING.into();
    }
    let mut hw = if missing_at.is_empty() {
        "HWiNFO is not running".to_string()
    } else {
        format!("HWiNFO is no longer at {missing_at}: press Choose HWiNFO... to select its new folder")
    };
    if hwinfo_running {
        hw = "HWiNFO is running but not sharing its data: turn on Shared Memory Support in its settings (the free version also stops sharing after 12 hours)".into();
        if let Some(e) = hw_err.filter(|e| **e != Fault::Sm(SmError::NoMutex) && **e != Fault::Sm(SmError::Unavailable)) {
            hw = format!("HWiNFO's data cannot be used ({e})");
        }
    }
    if cal.failed {
        format!("{hw}; Windows sensors do not follow this CPU")
    } else if !cal.usable() {
        format!("{hw}; Windows sensors are not calibrated yet")
    } else {
        format!("{hw}; Windows sensor {} gave no reading", cal.zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::adaptive::tests::{gaming, session, SimPlant, CALIBRATED, T0};
    use crate::policy::adaptive::{ControlConfig, SessionStats, ThermalController};
    use crate::policy::gorand::GoRand;
    use crate::policy::sample::SensorSample;
    use crate::policy::SECOND;
    use std::cell::RefCell;

    type ZoneFn<'a> = Box<dyn FnMut(usize, f64) -> f64 + 'a>;

    /// A 20-minute session (one reading every 5 s) as the engine sees it: 4 minutes of menus
    /// near 60 °C, a climb, 14 minutes of gaming near 82 °C with scene changes, then a short
    /// cool-down. The calibrator receives the 20-second average, like the controller's.
    fn feed_calibration(c: &mut Calibrator, zones: &mut [(&str, ZoneFn)]) {
        let mut avg = 0.0;
        for i in 0..240usize {
            let x = i as f64;
            let cpu = match i {
                _ if i < 48 => 60.0 + (x / 5.0).sin(),
                _ if i < 60 => 60.0 + 22.0 * (i - 48) as f64 / 12.0,
                _ if i < 228 => 82.0 + 2.0 * (x / 9.0).sin(),
                _ => 82.0 - 15.0 * (i - 228) as f64 / 12.0,
            };
            if i == 0 {
                avg = cpu;
            }
            avg += (1.0 - (-5.0f64 / CTL_FILTER_TAU).exp()) * (cpu - avg);
            let w: Vec<WindowsZone> = zones.iter_mut().map(|(name, f)| zone(name, f(i, cpu))).collect();
            c.add(T0 + 5 * i as i64 * SECOND, avg, &w);
        }
    }

    #[test]
    fn calibration_accepts_a_zone_that_follows_the_cpu() {
        let rng = RefCell::new(GoRand::new(3));
        let mut lag = 0.0;
        let mut c = Calibrator::default();
        let mut zones: Vec<(&str, ZoneFn)> = vec![
            // Firmware sensor: reads lower, scaled, smoothed, with whole-degree steps.
            (r"\_TZ.CPUZ", Box::new(|i, cpu| {
                lag += 0.3 * (cpu - lag);
                if i == 0 {
                    lag = cpu;
                }
                (0.9 * lag - 4.0 + rng.borrow_mut().norm_float64() * 0.4).round()
            })),
            (r"\_TZ.BATZ", Box::new(|_, _| 31.0)), // battery: constant
            (r"\_TZ.EXTZ", Box::new(|_, _| 40.0 + 8.0 * rng.borrow_mut().float64())), // unrelated
        ];
        feed_calibration(&mut c, &mut zones);
        let cal = c.result(T0, 0).unwrap();
        assert!(cal.usable() && cal.zone == r"\_TZ.CPUZ" && (1.0..=1.25).contains(&cal.slope), "{cal:?}");
        for cpu in [60.0, 75.0, 85.0] {
            let est = cal.estimate(0.9 * cpu - 4.0);
            assert!((est - cpu).abs() <= 1.5, "estimate {est:.1} for CPU {cpu}");
        }
        assert!(cal.describe().contains(r"zone \_TZ.CPUZ"), "{}", cal.describe());
    }

    #[test]
    fn calibration_rejects_zones_that_do_not_follow() {
        let rng = RefCell::new(GoRand::new(4));
        let mut c = Calibrator::default();
        let mut zones: Vec<(&str, ZoneFn)> = vec![(r"\_TZ.TZ00", Box::new(|_, _| 27.8)), (r"\_TZ.TZ01", Box::new(|_, _| 45.0 + 10.0 * rng.borrow_mut().float64()))];
        feed_calibration(&mut c, &mut zones);
        let cal = c.result(T0, 0).unwrap();
        assert!(!cal.usable() && cal.failed && cal.note.contains("stays near 28") && cal.note.contains(r"\_TZ.TZ01"), "{cal:?}");
        let mut short = Calibrator::default(); // under 10 minutes: no verdict yet
        for i in 0..CAL_MIN_SAMPLES - 1 {
            short.add(T0 + 5 * i * SECOND, 70.0, &[zone("z", 60.0)]);
        }
        assert!(short.result(T0, 0).is_none(), "judged a zone before 10 minutes of readings");
    }

    fn good() -> SensorCalibration {
        SensorCalibration { zone: "z".into(), slope: 1.1, offset: 4.0, r2: 0.9, resid: 1.2, samples: 200, ..Default::default() }
    }

    #[test]
    fn calibration_merge_and_source() {
        let failed = SensorCalibration { failed: true, note: "z: R² 0.20".into(), ..Default::default() };
        assert_eq!(merge_calibration(&good(), &failed), good(), "a failed session must not erase a good calibration");
        assert_eq!(merge_calibration(&SensorCalibration::default(), &failed), failed);
        let better = SensorCalibration { resid: 0.8, ..good() };
        assert_eq!(merge_calibration(&good(), &better), better, "newer good calibration not kept");
        let mut w = empty_windows_sensors();
        w.zones = vec![zone("z", 70.0), zone("other", 50.0)];
        assert_eq!(pick_source(None, &good(), &w).0, SOURCE_HWINFO, "HWiNFO must be preferred when it works");
        assert_eq!(pick_source(Some(&Fault::Sm(SmError::Unavailable)), &good(), &w), (SOURCE_WINDOWS, 81.0));
        for (cal, ws) in [
            (failed.clone(), w.clone()),
            (SensorCalibration::default(), w.clone()),
            (good(), empty_windows_sensors()),
            // names a present zone but does not qualify (poor fit, or too few readings)
            (SensorCalibration { zone: "z".into(), slope: 1.0, r2: 0.3, resid: 6.0, samples: 200, ..Default::default() }, w.clone()),
            (SensorCalibration { zone: "z".into(), slope: 1.0, r2: 0.9, resid: 1.0, samples: 60, ..Default::default() }, w.clone()),
        ] {
            assert_eq!(pick_source(Some(&Fault::Sm(SmError::Unavailable)), &cal, &ws).0, SOURCE_NONE, "{cal:?}");
        }
        assert_eq!((effective_target(78, SOURCE_WINDOWS), effective_target(85, SOURCE_WINDOWS), effective_target(85, SOURCE_HWINFO)), (77.0, 79.0, 85.0));
    }

    /// Closed loop on a calibrated Windows sensor: the firmware value lags the CPU by ~15 s,
    /// reads 0.9x - 4 and carries no throttling flag. The engine must still hold its (1 °C
    /// lower) target and stay clearly cooler than a fixed 3.5 GHz cap.
    #[test]
    fn simulation_on_windows_sensor() {
        let cal = SensorCalibration { zone: "z".into(), slope: 1.0 / 0.9, offset: 4.0 / 0.9, r2: 0.9, resid: 1.0, samples: 200, ..Default::default() };
        let seeds = 6;
        let (mut sum, mut thr_sum, mut cnt, mut min_cap) = (0.0, 0.0, 0usize, u32::MAX);
        for seed in 1..=seeds {
            let mut rng = GoRand::new(seed);
            let mut p: SimPlant = CALIBRATED;
            p.t = 60.0;
            let mut s = session(3800, 2800, 78, 0);
            let mut ctl = ThermalController::default();
            let mut zone_t = p.t;
            let (mut polls, mut throttled) = (0usize, 0usize);
            for i in 0..30 * 60usize {
                p.advance(gaming(i as f64), s.target[0], s.target[3], s.before[3]);
                zone_t += (1.0 - (-1.0f64 / 15.0).exp()) * (p.t - zone_t);
                if i % 2 == 0 && i >= 120 {
                    // throttling still happens physically; the engine cannot see it
                    if p.read(&mut rng).1 {
                        throttled += 1;
                    }
                    polls += 1;
                }
                if i % 5 == 0 && i > 0 {
                    let mut w = empty_windows_sensors();
                    w.zones = vec![zone("z", (0.9 * zone_t - 4.0).round())];
                    let (src, est) = pick_source(Some(&Fault::Sm(SmError::Unavailable)), &cal, &w);
                    assert_eq!(src, SOURCE_WINDOWS);
                    let cf = ControlConfig { target: effective_target(s.target_temp, src), upper: s.upper, floor: s.floor };
                    let d = ctl.step(T0 + i as i64 * SECOND, &SensorSample { poll: T0 / 1000 + i as i64, temp: est, ..Default::default() }, s.target[0], &cf);
                    s.target = s.plan(d.cap);
                    min_cap = min_cap.min(s.target[0]);
                }
                if i >= 120 {
                    sum += p.t;
                    cnt += 1;
                }
            }
            thr_sum += throttled as f64 / polls as f64;
        }
        let (mean, thr) = (sum / cnt as f64, thr_sum / seeds as f64);
        assert!((72.0..=78.5).contains(&mean) && thr <= 0.12 && min_cap >= 2800, "mean {mean:.1}, throttling {thr:.2}, min cap {min_cap}");
    }

    #[test]
    fn wait_reason_and_summary() {
        for (running, err, cal, want) in [
            (false, Some(Fault::Sm(SmError::NoMutex)), SensorCalibration::default(), vec!["HWiNFO is not running", "not calibrated yet"]),
            // The session of 2026-11-29: HWiNFO open, Shared Memory Support off, nothing calibrated.
            (true, Some(Fault::Sm(SmError::NoMutex)), SensorCalibration::default(), vec!["running but not sharing", "turn on Shared Memory Support", "not calibrated yet"]),
            (true, Some(Fault::Sm(SmError::Unavailable)), SensorCalibration { failed: true, ..Default::default() }, vec!["turn on Shared Memory Support", "do not follow this CPU"]),
            (true, Some(Fault::Sm(SmError::Version(3))), good(), vec!["cannot be used (unsupported HWiNFO layout version 3)", "sensor z gave no reading"]),
            (true, Some(Fault::Text("sensor publisher busy".into())), good(), vec!["HWiNFO's data cannot be used (sensor publisher busy)"]),
        ] {
            let r = wait_reason(running, err.as_ref(), &cal, "", false);
            for w in want {
                assert!(r.contains(w), "{r:?} lacks {w:?}");
            }
        }
        let reason = wait_reason(true, Some(&Fault::Sm(SmError::NoMutex)), &SensorCalibration::default(), "", false);
        let mut none = SessionStats::default(); // the whole session without data
        for _ in 0..180 {
            none.wait(&reason);
        }
        let s = none.summary(false);
        assert!(s.contains("no temperature data during the session, so the fixed cap stayed applied") && s.contains("Shared Memory Support"), "{s}");
        let mut part = SessionStats::default(); // half the session without data
        for i in 0..10 {
            part.wait(&reason);
            part.add(&SensorSample { poll: i + 1, temp: 80.0, ..Default::default() }, 3500, 2800, 33, "rdr2.exe", SOURCE_HWINFO);
        }
        assert!(part.summary(false).contains("no temperature data in 50% of the session"));
        assert_eq!(SessionStats::default().summary(false), "no fresh samples");
    }

    /// HWiNFO shares its readings 6 to 10 s after it starts (12.5.0): in its first minute,
    /// readings missing that way are no fault, and the session summary leaves them out.
    #[test]
    fn hwinfo_starting_is_no_fault() {
        assert!(hwinfo_starting(Some(1), None) && hwinfo_starting(None, Some(59)) && hwinfo_starting(Some(900), Some(3)));
        assert!(!hwinfo_starting(Some(60), None) && !hwinfo_starting(None, None) && !hwinfo_starting(Some(-1), Some(120)));
        let cal = SensorCalibration { failed: true, ..Default::default() };
        for (running, err) in [(true, Some(Fault::Sm(SmError::NoMutex))), (true, Some(Fault::Sm(SmError::Unavailable))), (true, None), (false, Some(Fault::Sm(SmError::NoMutex)))] {
            assert_eq!(wait_reason(running, err.as_ref(), &cal, "", true), HWINFO_STARTING);
            assert!(wait_reason(running, err.as_ref(), &cal, "", false) != HWINFO_STARTING);
        }
        // A real fault is told even then.
        let r = wait_reason(true, Some(&Fault::Sm(SmError::Version(3))), &cal, "", true);
        assert!(r.contains("cannot be used"), "{r}");
        // The session of 2026-12-09: two readings while HWiNFO started, then 828 with data.
        let mut s = SessionStats::default();
        s.wait(HWINFO_STARTING);
        s.wait(HWINFO_STARTING);
        for i in 0..828 {
            s.add(&SensorSample { poll: i + 1, temp: 70.0, ..Default::default() }, 3500, 2800, 0, "rdr2.exe", SOURCE_HWINFO);
        }
        let sum = s.summary(false);
        assert!(sum.starts_with("828 samples") && !sum.contains("no temperature data"), "{sum}");
    }

    /// From hwinfo_launch_test.go (TestChosenHWiNFOLocation): a moved HWiNFO is named.
    #[test]
    fn wait_reason_names_a_moved_hwinfo() {
        let r = wait_reason(false, Some(&Fault::Sm(SmError::NoMutex)), &SensorCalibration::default(), r"E:\moved\HWiNFO64.exe", false);
        assert!(r.contains("no longer at") && r.contains("Choose HWiNFO"), "{r}");
    }

    /// settings.json's "SensorCal" written by the Go program loads as it is.
    #[test]
    fn reads_go_calibration_json() {
        let c: SensorCalibration = serde_json::from_str(r#"{ "Zone": "", "Slope": 0, "Offset": 0, "R2": 0, "Resid": 0, "Samples": 0, "Date": "", "Failed": false, "Note": "" }"#).unwrap();
        assert_eq!(c, SensorCalibration::default());
        assert!(!c.usable());
    }
}
