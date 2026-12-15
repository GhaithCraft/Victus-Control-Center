//! Check sensors (hwinfo_check.go): one on-demand, read-only look at HWiNFO's shared memory,
//! made through the same parser the Auto loop uses, plus the Windows sensors, the calibration,
//! the HWiNFO start mode and the processor. It changes no settings and adds no polling. The
//! report (hwinfo-check.txt) lists only CPU, GPU and PresentMon groups: other groups may
//! include serial numbers, so they are counted, not named, and the text can be shared.

use super::adaptive::{CTL_DEAD_DOWN, CTL_DEAD_UP, CTL_DUTY_ALLOW, CTL_SPIKE_TEMP, SOURCE_HWINFO, SOURCE_WINDOWS};
use super::builtin_sensors::{effective_target, pick_source, SensorCalibration, WindowsSensors, CAL_MAX_RESID, CAL_MIN_R2, WINDOWS_TARGET_CAP, WINDOWS_TARGET_MARGIN};
use super::cpu_topology::{clock_over, CoreTypes, I7_13700H};
use super::hwinfo_launch::{valid_hwinfo_start, HWINFO_MANUAL, HWINFO_START_LABELS, HWINFO_WITH_APP};
use super::sample::{finite, SensorSample};
use super::sensors::{context_group, engine_cpu_group, engine_gpu_group, hw_signature_ok, hw_version_ok, metric, SensorRow, SensorTrace, SmError, HW_MAX_TRACE_ROWS};
use super::thermal::ThermalValues;
use super::{format_clock, format_datetime, Ms};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use super::sensors::Fault;

#[derive(Debug, Clone)]
pub struct HwinfoCheck {
    /// When the check ran (Unix ms) and the local UTC offset, for the report's times.
    pub time: Ms,
    pub utc_offset_min: i32,
    /// Running HWiNFO executable, "" if none was found.
    pub process: String,
    pub process_err: Option<String>,
    /// acquired, missing, busy or abandoned.
    pub mutex: String,
    /// None when the shared memory was mapped and read.
    pub map_err: Option<Fault>,
    pub map_size: u64,
    /// None when the engine accepts the data.
    pub parse_err: Option<SmError>,
    pub sample: SensorSample,
    pub trace: SensorTrace,
    pub target_temp: i32,
    /// Built-in sources, read in the same check.
    pub win: WindowsSensors,
    /// Saved calibration of a Windows thermal zone.
    pub cal: SensorCalibration,
    /// Start HWiNFO: manually, with games, with this app.
    pub start_mode: i32,
    /// The user's HWiNFO executable, "" if not found.
    pub exe_path: String,
    /// exe_path is the location the user chose.
    pub chosen: bool,
    /// A saved location whose file no longer exists.
    pub missing_at: String,
    /// P/E cores as Windows reports them.
    pub types: CoreTypes,
    /// AC values now: class 0 cap, class 1 cap, boost.
    pub applied: ThermalValues,
    pub applied_err: Option<String>,
}

impl Default for HwinfoCheck {
    fn default() -> Self {
        let nan = f64::NAN;
        HwinfoCheck {
            time: 0,
            utc_offset_min: 0,
            process: String::new(),
            process_err: None,
            mutex: String::new(),
            map_err: None,
            map_size: 0,
            parse_err: None,
            sample: SensorSample { temp: nan, watts: nan, gpu: nan, fps: nan, gpu_usage: nan, p_clock: nan, e_clock: nan, ..Default::default() },
            trace: SensorTrace::default(),
            target_temp: 0,
            win: super::builtin_sensors::empty_windows_sensors(),
            cal: SensorCalibration::default(),
            start_mode: 0,
            exe_path: String::new(),
            chosen: false,
            missing_at: String::new(),
            types: CoreTypes::default(),
            applied: [0, 0, 0],
            applied_err: None,
        }
    }
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

/// Signature bytes for the report: printable ASCII, other bytes as '.'.
fn printable(b: &[u8]) -> String {
    b.iter().map(|&c| if (0x20..=0x7e).contains(&c) { c as char } else { '.' }).collect()
}

/// A reading with its unit; Yes/No flags as words, small values with up to three decimals.
pub fn format_reading(v: f64, unit: &str) -> String {
    if !v.is_finite() {
        return "--".into();
    }
    if unit.eq_ignore_ascii_case("yes/no") {
        return if v > 0.0 { "Yes" } else { "No" }.into();
    }
    let n = if v.abs() < 10.0 {
        // Voltages and small values need more digits: 1.052 V, 0.8 V.
        format!("{v:.3}").trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{v:.1}")
    };
    if unit.is_empty() {
        n
    } else {
        format!("{n} {unit}")
    }
}

const ROLE_TITLES: [(&str, &str); 15] = [
    ("temp", "CPU temperature (the engine uses the highest)"),
    ("watts", "CPU package power"),
    ("throttle", "Thermal throttling readings that are active"),
    ("gpu-temp", "GPU temperature (display only)"),
    ("gpu-load", "GPU load (display only)"),
    ("gpu-voltage", "GPU core voltage"),
    ("gpu-clock", "GPU core clock"),
    ("gpu-effective", "GPU effective clock"),
    ("gpu-memory-clock", "GPU memory clock"),
    ("gpu-memory-temp", "GPU memory junction"),
    ("fps", "PresentMon FPS and monitored process"),
    ("fps-low-window", "PresentMon 1% low for this polling window"),
    ("frame-time", "Presented frame time for this polling window"),
    ("p-clock", "P-core clocks (the highest is checked against the cap's limit)"),
    ("e-clock", "E-core clocks (the highest is checked against the cap's limit)"),
];

impl HwinfoCheck {
    /// The core types, the limits the applied values allow, and whether HWiNFO's current
    /// clocks respect them.
    pub fn processor_lines(&self, hw_ok: bool) -> Vec<String> {
        let mut out = vec![format!("Processor      : {}", self.types.describe())];
        if let Some(e) = &self.applied_err {
            out.push(format!("   Applied now : CPU power settings could not be read ({e})"));
        } else if self.types.detected {
            let v = self.applied;
            out.push(format!("   Applied now : E-cores {}, P-cores {} MHz (0 = no cap), boost {} → {}", v[0], v[1], v[2], I7_13700H.describe_limits(v[0], v[1], v[2])));
            let s = &self.sample;
            if hw_ok && (finite(s.p_clock, 1.0, 10_000.0) || finite(s.e_clock, 1.0, 10_000.0)) {
                let (p, e) = I7_13700H.core_limits(v[0], v[1], v[2]);
                let verdict = if clock_over(s.p_clock, p, I7_13700H.bus_mhz) || clock_over(s.e_clock, e, I7_13700H.bus_mhz) {
                    "ABOVE the limit: the cap is not in force (another tool or power plan may override it)"
                } else {
                    "within these limits"
                };
                let f0 = |v: f64| format!("{v:.0}");
                out.push(format!("   HWiNFO now  : highest P-core {} MHz, E-core {} MHz, {verdict}", metric(s.p_clock, f0), metric(s.e_clock, f0)));
            }
        }
        out
    }

    /// True only when the Auto loop itself would accept this read: the mutex, the mapping and
    /// a parse without errors.
    pub fn usable(&self) -> bool {
        self.map_err.is_none() && self.parse_err.is_none() && self.mutex == "acquired"
    }

    /// What happened and how to fix it, in plain words.
    pub fn verdict(&self) -> (bool, String, String) {
        let unavailable = self.map_err == Some(Fault::Sm(SmError::Unavailable));
        let no = |what: &str, how: &str| (false, what.to_string(), how.to_string());
        if unavailable && !self.process.is_empty() {
            return no("HWiNFO is running but is not sharing its sensor data.",
                "In HWiNFO, open Settings, turn on Shared Memory Support, and keep the Sensors window open (minimized is fine). The free version turns sharing off after 12 hours; restarting HWiNFO turns it back on.");
        }
        if unavailable && self.process_err.is_none() {
            return no("HWiNFO is not running, so there is no sensor data to read.", "Start HWiNFO in Sensors-only mode with Shared Memory Support turned on, then check again.");
        }
        if unavailable {
            return no("HWiNFO's sensor data is not available.", "Make sure HWiNFO is running in Sensors-only mode with Shared Memory Support turned on, then check again.");
        }
        if let Some(e) = &self.map_err {
            return (false, format!("Windows could not open HWiNFO's sensor data ({e})."), "Restart HWiNFO and check again. If this repeats, send this report.".into());
        }
        match self.mutex.as_str() {
            "missing" => return no("HWiNFO's sensor data exists, but its lock (mutex) does not. The engine only reads while holding that lock.", "Restart HWiNFO and check again. If this stays, send this report."),
            "busy" => return no("HWiNFO was updating its data during every attempt.", "Check again. If this repeats, send this report."),
            "abandoned" => return no("HWiNFO's lock was left open by a program that closed unexpectedly.", "Restart HWiNFO, then check again."),
            _ => {}
        }
        match self.parse_err {
            None => (true, "The adaptive engine accepts HWiNFO's data.".into(), String::new()),
            Some(SmError::Version(v)) => (false, format!("This HWiNFO version uses data layout {v}, which this build does not accept."), "Send this report so the new layout can be added and tested.".into()),
            Some(SmError::Signature | SmError::Truncated) => no("The shared memory does not carry HWiNFO's live signature.", "Restart HWiNFO and check again. If this repeats, send this report."),
            Some(SmError::Stale) => (
                false,
                format!("HWiNFO's data is {} seconds old; the engine accepts at most 15.", self.time.div_euclid(1000) - self.trace.poll),
                "Keep the HWiNFO Sensors window open (minimized is fine) and make sure sensor polling is not paused.".into(),
            ),
            Some(SmError::NoCpuTemp) => no("No Intel Core i7-13700H package temperature in Celsius was found.", "In HWiNFO, keep the CPU [#0] DTS and Enhanced sensors enabled and show temperatures in Celsius."),
            Some(SmError::Bounds) => no("HWiNFO's data failed the layout safety checks.", "Send this report."),
            Some(e) => (false, format!("{e}."), "Send this report.".into()),
        }
    }

    /// A raw sensor diagnostic always identifies its source. Game FPS is shown in Overview.
    fn frame_diagnostic(&self) -> String {
        let s = &self.sample;
        match super::sample::fps_process(&s.fps_group) {
            Some(p) => format!("PresentMon [{p}] {}", metric(s.fps, |v| format!("{v:.0} FPS"))),
            None => "PresentMon process unavailable".into(),
        }
    }

    /// The one-line reading the engine would act on.
    pub fn summary(&self) -> String {
        let s = &self.sample;
        format!(
            "CPU {} | package {} | throttling {} | GPU {}, load {} | {}",
            metric(s.temp, |v| format!("{v:.0} °C")),
            metric(s.watts, |v| format!("{v:.1} W")),
            yes_no(s.throttle),
            metric(s.gpu, |v| format!("{v:.0} °C")),
            metric(s.gpu_usage, |v| format!("{v:.0} %")),
            self.frame_diagnostic()
        )
    }

    /// This single reading against the target. The engine itself acts on a 20-second average
    /// and on how often throttling is reported, never on one reading.
    pub fn controller_view(&self) -> String {
        let (t, temp) = (self.target_temp as f64, self.sample.temp);
        let rule = format!(
            "The engine averages about 20 s of readings: it lowers the cap when that average is more than {:.1} °C above the target or throttling is reported in more than {:.0}% of readings, and raises it 100 MHz at a time when the average is {:.1} °C below the target with almost no throttling.",
            CTL_DEAD_DOWN, 100.0 * CTL_DUTY_ALLOW, CTL_DEAD_UP
        );
        if temp >= CTL_SPIKE_TEMP {
            format!("a spike ({temp:.0} °C, {:.0} °C over the target). If the average is also near the target, the cap drops at least 200 MHz at once. {rule}", temp - t)
        } else if temp >= t {
            format!("{:.0} °C above the target. {rule}", temp - t)
        } else {
            format!("{:.0} °C below the target. {rule}", t - temp)
        }
    }

    /// What the adaptive engine would regulate on right now.
    pub fn source(&self) -> (&'static str, f64) {
        let hw_err = (!self.usable()).then_some(Fault::Sm(SmError::Unavailable));
        pick_source(hw_err.as_ref(), &self.cal, &self.win)
    }

    /// Which source the engine uses and the one thing to do, if any.
    pub fn overall(&self) -> (&'static str, String, String) {
        let (source, est) = self.source();
        let (_, hw_what, hw_how) = self.verdict();
        let (mut what, how);
        match source {
            SOURCE_HWINFO => {
                what = "The adaptive engine uses HWiNFO (per-core sensors and throttling flags).".to_string();
                how = if self.cal.usable() {
                    format!("Nothing to do. Windows sensor {} is calibrated, so the engine keeps working when HWiNFO is closed.", self.cal.zone)
                } else if self.cal.failed {
                    "Keep HWiNFO for adaptive mode: in the last calibration no Windows thermal zone followed the CPU closely enough.".into()
                } else if self.win.zone_err.is_some() {
                    "Keep HWiNFO for adaptive mode: Windows provides no thermal zone on this laptop.".into()
                } else {
                    "Play one game session of at least 10 minutes with HWiNFO running. The program then calibrates the Windows sensors by itself, and HWiNFO becomes optional.".into()
                };
            }
            SOURCE_WINDOWS => {
                what = format!("The adaptive engine uses the Windows sensor {}: CPU about {est:.0} °C now. HWiNFO is not needed.", self.cal.zone);
                how = String::new();
            }
            _ => {
                what = if self.win.zone_err.is_some() {
                    "No CPU temperature source: Windows provides no thermal zone on this laptop and HWiNFO is not available. Adaptive holds the profile's fixed cap."
                } else if self.cal.failed {
                    "No CPU temperature source: Windows sensors do not follow this CPU closely enough and HWiNFO is not available. Adaptive holds the profile's fixed cap."
                } else {
                    "No CPU temperature source yet: the Windows sensors are not calibrated and HWiNFO is not available. Adaptive holds the profile's fixed cap."
                }
                .to_string();
                how = if !self.process.is_empty() {
                    what += &format!(" HWiNFO: {hw_what}");
                    hw_how
                } else if self.exe_path.is_empty() && !self.missing_at.is_empty() {
                    format!("HWiNFO is no longer at {}. Press Choose HWiNFO... and select HWiNFO64.exe in its new folder.", self.missing_at)
                } else if self.exe_path.is_empty() {
                    "Install HWiNFO (free for personal use) from hwinfo.com, or press Choose HWiNFO... to select your copy; turn on Sensors-only and Shared Memory Support in its settings once, then set Start HWiNFO to With games so this program opens it when you play.".into()
                } else if self.start_mode == HWINFO_MANUAL {
                    "Set Start HWiNFO to With games: this program then opens your HWiNFO when you play and closes it afterwards.".into()
                } else if self.start_mode == HWINFO_WITH_APP {
                    "Start HWiNFO is set to With this app, but HWiNFO is not running: start it, or exit and reopen this program.".into()
                } else if self.win.zone_err.is_some() || self.cal.failed {
                    "Start a game: this program opens HWiNFO for the session.".into()
                } else {
                    "Start a game: this program opens HWiNFO for the session, and after 10 minutes of play it also calibrates the Windows sensors, so HWiNFO becomes optional.".into()
                };
            }
        }
        (source, what, how)
    }

    /// The short message shown right after the check.
    pub fn dialog(&self) -> String {
        let (source, what, how) = self.overall();
        let mut b = what;
        if source == SOURCE_HWINFO {
            let s = &self.sample;
            b += &format!(
                "\n\nCPU {} | package {} | throttling {}\nGPU {} | {} (sensor only)",
                metric(s.temp, |v| format!("{v:.0} °C")),
                metric(s.watts, |v| format!("{v:.1} W")),
                yes_no(s.throttle),
                metric(s.gpu, |v| format!("{v:.0} °C")),
                self.frame_diagnostic()
            );
            let detail = s.gpu_detail();
            if !detail.is_empty() { b += &format!("\nGPU · {detail}"); }
        } else if source == SOURCE_WINDOWS {
            b += &format!("\n\nGPU {}, load {} (NVIDIA driver)", metric(self.win.gpu_temp, |v| format!("{v:.0} °C")), metric(self.win.gpu_load, |v| format!("{v:.0} %")));
        }
        if self.types.detected && self.applied_err.is_none() {
            b += &format!("\nApplied now: {}", I7_13700H.describe_limits(self.applied[0], self.applied[1], self.applied[2]));
        }
        if !how.is_empty() {
            b += &format!("\n\n{how}");
        }
        b
    }

    /// The full text saved to hwinfo-check.txt (Windows line endings).
    pub fn report(&self) -> String {
        let mut b = String::new();
        let mut line = |s: String| {
            b.push_str(&s);
            b.push_str("\r\n");
        };
        let (ok, hw_what, hw_how) = self.verdict();
        let (source, what, how) = self.overall();
        line(format!("Victus Control Center {APP_VERSION} - Check sensors"));
        line(format!("{}. Read-only: no settings were changed.", format_datetime(self.time, self.utc_offset_min)));
        line(String::new());
        line(format!("RESULT: {what}"));
        if !how.is_empty() {
            line(format!("What to do: {how}"));
        }
        if source == SOURCE_WINDOWS {
            line(format!(
                "Without HWiNFO there is no throttling flag, so the engine aims {:.0} °C (1 °C under the target, never above {:.0} °C).",
                effective_target(self.target_temp, SOURCE_WINDOWS),
                WINDOWS_TARGET_CAP - WINDOWS_TARGET_MARGIN
            ));
        }
        line(String::new());
        for l in self.processor_lines(ok) {
            line(l);
        }
        let hw_now = if ok { self.sample.temp } else { f64::NAN };
        line(String::new());
        line("1. Windows sensors (no extra program)".into());
        if let (Some(e), true) = (&self.win.zone_err, self.win.zones.is_empty()) {
            line(format!("   Thermal zones  : not available ({e})"));
        }
        for z in &self.win.zones {
            let mut val = "no reading".to_string();
            if finite(z.celsius, 0.0, 125.0) {
                val = format!("{:.1} °C", z.celsius);
                if !hw_now.is_nan() {
                    val += &format!("  (HWiNFO CPU now {hw_now:.0} °C, difference {:+.1})", z.celsius - hw_now);
                }
                if self.cal.usable() && z.name == self.cal.zone {
                    val += &format!("  <- calibrated: CPU about {:.1} °C", self.cal.estimate(z.celsius));
                }
            }
            line(format!("   Thermal zone   : {:<24} {val}", z.name));
        }
        if !self.win.energy.is_empty() {
            for e in &self.win.energy {
                line(format!("   Energy meter   : {:<24} {:.0} (raw, not used yet)", e.name, e.celsius));
            }
        } else if let Some(e) = &self.win.energy_err {
            line(format!("   Energy meter   : not available ({e})"));
        }
        line(format!("   Performance limit (Windows): {}", metric(self.win.perf_limit, |v| format!("{v:.0} %"))));
        if let Some(e) = &self.win.gpu_err {
            line(format!("   NVIDIA GPU     : not available ({e})"));
        } else if !self.win.gpu_name.is_empty() {
            line(format!(
                "   NVIDIA GPU     : {}, {}, {}, load {} (driver library)",
                self.win.gpu_name,
                metric(self.win.gpu_temp, |v| format!("{v:.0} °C")),
                metric(self.win.gpu_power_w, |v| format!("{v:.1} W")),
                metric(self.win.gpu_load, |v| format!("{v:.0} %"))
            ));
        }
        line(String::new());
        line("2. Calibration of the Windows sensors".into());
        line(format!("   Status: {}", self.cal.describe()));
        line(format!("   How it works: during any game session with HWiNFO running, each thermal zone is compared with HWiNFO's averaged CPU temperature; after 10 minutes the zone that follows it best is kept (fit R² at least {CAL_MIN_R2:.1}, typical error at most {CAL_MAX_RESID:.1} °C). The engine then uses it whenever HWiNFO is not running."));
        line(String::new());
        if ok {
            line(format!("3. HWiNFO (optional): OK. {hw_what}"));
            line(format!("   Engine reading: {}", self.summary()));
            line(format!("   Against the global target of {} °C this reading is {}", self.target_temp, self.controller_view()));
        } else {
            line(format!("3. HWiNFO (optional): not usable. {hw_what}"));
            line(format!("   What to do if you want HWiNFO: {hw_how}"));
        }
        let mode = HWINFO_START_LABELS[if valid_hwinfo_start(self.start_mode) { self.start_mode as usize } else { HWINFO_MANUAL as usize }];
        let exe = if !self.exe_path.is_empty() && self.chosen {
            format!("{} (chosen by you)", self.exe_path)
        } else if !self.exe_path.is_empty() {
            format!("{} (found automatically)", self.exe_path)
        } else if !self.missing_at.is_empty() {
            format!("no longer at {}: press Choose HWiNFO... to select its new folder", self.missing_at)
        } else {
            "not found: press Choose HWiNFO... to select HWiNFO64.exe, or install it from hwinfo.com (free for personal use)".into()
        };
        line(format!("   Start HWiNFO   : {mode} | executable: {exe}"));
        line("   This program starts your own HWiNFO; it does not include HWiNFO, and never restarts it to get around the free version's 12-hour sharing limit.".into());
        line("   HWiNFO details:".into());
        if !self.process.is_empty() {
            line(format!("   Program        : {} is running", self.process));
        } else if let Some(e) = &self.process_err {
            line(format!("   Program        : process list unavailable ({e})"));
        } else {
            line("   Program        : no HWiNFO process found".into());
        }
        line(format!("   Lock (mutex)   : Global\\HWiNFO_SM2_MUTEX {}", self.mutex));
        match &self.map_err {
            Some(e) => line(format!("   Shared memory  : Global\\HWiNFO_SENS_SM2 not available ({e})")),
            None => line(format!("   Shared memory  : Global\\HWiNFO_SENS_SM2 mapped read-only, {} bytes", self.map_size)),
        }
        let t = &self.trace;
        if !t.header {
            return b;
        }
        let sig_hex = t.signature.iter().map(|c| format!("{c:02X}")).collect::<Vec<_>>().join(" ");
        line(String::new());
        line("4. HWiNFO header".into());
        line(format!("   Signature      : {sig_hex} \"{}\" ({})", printable(&t.signature), if hw_signature_ok(&t.signature) { "accepted" } else { "rejected" }));
        line(format!("   Layout version : {}, revision {} ({}; this build accepts 1 and 2)", t.version, t.revision, if hw_version_ok(t.version) { "accepted" } else { "rejected" }));
        line(format!(
            "   Last update    : {}, {} s before this check (the engine accepts up to 15 s)",
            format_clock(t.poll * 1000, self.utc_offset_min),
            self.time.div_euclid(1000) - t.poll
        ));
        line(format!("   Sensor groups  : {} x {} bytes at offset {}", t.sensor_count, t.sensor_size, t.sensor_offset));
        line(format!("   Readings       : {} x {} bytes at offset {}", t.reading_count, t.reading_size, t.reading_offset));
        if let Some(e) = self.parse_err {
            line(format!("   Parser         : {e}"));
        }
        if t.groups.is_empty() {
            return b;
        }
        let group = |i: usize| t.groups.get(i).map_or("?", String::as_str);
        line(String::new());
        line("5. What the engine reads from HWiNFO (same parser as the Auto loop)".into());
        let s = &self.sample;
        let used = |role: &str| match role {
            "temp" => Some(s.temp),
            "watts" => Some(s.watts),
            "gpu-temp" => Some(s.gpu),
            "gpu-load" => Some(s.gpu_usage),
            "fps" => Some(s.fps),
            _ => None,
        };
        for (role, title) in ROLE_TITLES {
            let rows: Vec<&SensorRow> = t.rows.iter().filter(|x| x.role == role).collect();
            let title = if role == "throttle" { format!("{title} ({} of {})", rows.len(), t.throttle_checked) } else { title.to_string() };
            line(format!("   {title}:"));
            if rows.is_empty() {
                line("      none".into());
            }
            for x in &rows {
                let mark = if used(role) == Some(x.value) && rows.len() > 1 { "  <- used" } else { "" };
                line(format!("      {:<12} {:<34} {}{mark}", format_reading(x.value, &x.unit), x.label, group(x.group)));
            }
        }
        line(String::new());
        line("6. HWiNFO sensor groups".into());
        let mut others = 0;
        for (i, g) in t.groups.iter().enumerate() {
            let l = g.to_lowercase();
            let tag = if engine_cpu_group(&l) {
                "  (engine CPU group)"
            } else if engine_gpu_group(&l) {
                "  (engine GPU group)"
            } else if !context_group(&l) {
                others += 1;
                continue;
            } else {
                ""
            };
            line(format!("   [{i}] {g}{tag}"));
        }
        match others {
            0 => {}
            1 => line("   1 other group is not listed (drives, battery and network can include serial numbers).".into()),
            n => line(format!("   {n} other groups are not listed (drives, battery and network can include serial numbers).")),
        }
        line(String::new());
        line("7. HWiNFO readings in the groups above".into());
        let mut last = None;
        for x in &t.rows {
            if !context_group(&group(x.group).to_lowercase()) {
                continue;
            }
            if last != Some(x.group) {
                last = Some(x.group);
                line(format!("   [{}]", group(x.group)));
            }
            line(format!("      {:<40} {}", x.label, format_reading(x.value, &x.unit)));
        }
        if t.truncated {
            line(format!("   (list shortened to {HW_MAX_TRACE_ROWS} readings)"));
        }
        b
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::policy::builtin_sensors::{empty_windows_sensors, zone};
    use crate::policy::cpu_topology::classify_cores;
    use crate::policy::cpu_topology::tests::i7_layout;
    use crate::policy::hwinfo_launch::{is_hwinfo_process, HWINFO_WITH_GAMES};
    use crate::policy::sensors::synth::{layout, live_readings, LIVE_GROUPS};
    use crate::policy::sensors::{display, read_sensors};

    const NOW_MS: Ms = 1_800_000_000_000;

    pub fn live_check(version: u32) -> HwinfoCheck {
        let mut c = HwinfoCheck { time: NOW_MS, process: "HWiNFO64.EXE".into(), mutex: "acquired".into(), map_size: 123_456, target_temp: 85, ..Default::default() };
        let (s, e) = read_sensors(&layout(NOW_MS / 1000, b"HWiS", version, 392, 460, &LIVE_GROUPS, &live_readings()), NOW_MS / 1000, Some(&mut c.trace));
        c.sample = s;
        c.parse_err = e;
        c
    }

    fn unavailable() -> HwinfoCheck {
        HwinfoCheck { time: NOW_MS, mutex: "missing".into(), map_err: Some(Fault::Sm(SmError::Unavailable)), target_temp: 78, ..Default::default() }
    }

    #[test]
    fn hwinfo_process_names() {
        for (n, want) in [("HWiNFO64.EXE", true), ("hwinfo32.exe", true), ("HWiNFO64A.exe", true), ("notepad.exe", false), ("myhwinfo.exe", false), ("HWiNFO64.dll", false)] {
            assert_eq!(is_hwinfo_process(n), want, "{n}");
        }
        assert_eq!(display(b"\xb0C\0junk"), "°C", "degree sign");
    }

    #[test]
    fn check_verdicts() {
        let chk = |f: fn(&mut HwinfoCheck)| {
            let mut c = HwinfoCheck::default();
            f(&mut c);
            c
        };
        let cases: Vec<(HwinfoCheck, bool, &str)> = vec![
            (chk(|c| { c.process = "HWiNFO64.EXE".into(); c.map_err = Some(Fault::Sm(SmError::Unavailable)) }), false, "12 hours"),
            (chk(|c| c.map_err = Some(Fault::Sm(SmError::Unavailable))), false, "is not running"),
            (chk(|c| { c.map_err = Some(Fault::Sm(SmError::Unavailable)); c.process_err = Some("denied".into()) }), false, "not available"),
            (chk(|c| { c.process = "HWiNFO64.EXE".into(); c.map_err = Some(Fault::Text("invalid sensor mapping".into())) }), false, "could not open"),
            (chk(|c| c.mutex = "missing".into()), false, "lock (mutex)"),
            (chk(|c| c.mutex = "busy".into()), false, "updating"),
            (chk(|c| c.mutex = "abandoned".into()), false, "closed unexpectedly"),
            (chk(|c| { c.mutex = "acquired".into(); c.parse_err = Some(SmError::Version(3)) }), false, "layout 3"),
            (chk(|c| { c.mutex = "acquired".into(); c.parse_err = Some(SmError::Signature) }), false, "live signature"),
            (chk(|c| { c.mutex = "acquired".into(); c.parse_err = Some(SmError::Stale); c.time = NOW_MS; c.trace.poll = NOW_MS / 1000 - 40 }), false, "40 seconds old"),
            (chk(|c| { c.mutex = "acquired".into(); c.parse_err = Some(SmError::NoCpuTemp) }), false, "Celsius"),
            (chk(|c| { c.mutex = "acquired".into(); c.parse_err = Some(SmError::Bounds) }), false, "safety checks"),
            (chk(|c| c.mutex = "acquired".into()), true, "accepts"),
        ];
        for (c, ok, want) in cases {
            let (got_ok, what, how) = c.verdict();
            assert!(got_ok == ok && format!("{what} {how}").contains(want) && got_ok == c.usable() && (ok || !how.is_empty()), "{want}: {got_ok} {what:?} {how:?}");
        }
    }

    #[test]
    fn controller_view_cases() {
        for (temp, want) in [(99.0, "200 MHz"), (88.0, "3 °C above the target"), (80.0, "5 °C below the target")] {
            let mut c = HwinfoCheck { target_temp: 85, ..Default::default() };
            c.sample.temp = temp;
            let v = c.controller_view();
            assert!(v.contains(want) && v.contains("20 s") && v.contains("10%"), "{temp}: {v}");
        }
    }

    #[test]
    fn check_report() {
        let c = live_check(2);
        assert!(c.usable(), "{:?}", c.parse_err);
        let r = c.report();
        for want in [
            "Check sensors", "RESULT: The adaptive engine uses HWiNFO", "3. HWiNFO (optional): OK.", "48 57 69 53 \"HWiS\" (accepted)", "Layout version : 2, revision 1 (accepted",
            "Core Max", "<- used", "CPU [#0]: Intel Core i7-13700H: Enhanced  (engine CPU group)",
            "dGPU [#1]: NVIDIA GeForce RTX 4060 Laptop  (engine GPU group)", "PresentMon [dwm.exe]",
            "(1 of 2)", "1 other group is not listed", "this reading is 7 °C above the target", "\r\n",
        ] {
            assert!(r.contains(want), "report lacks {want:?}:\n{r}");
        }
        assert!(!r.contains("SERIAL0001") && !r.contains("Drive Temperature"), "report exposes a group that may carry serial numbers");
        let d = c.dialog();
        assert!(d.contains("uses HWiNFO") && d.contains("CPU 92 °C"), "{d}");
        let bad = live_check(3);
        let r = bad.report();
        assert!(!bad.usable() && r.contains("3. HWiNFO (optional): not usable.") && r.contains("Layout version : 3, revision 1 (rejected") && r.contains("What to do:"), "{r}");
        let d = bad.dialog();
        assert!(d.contains("No CPU temperature source") && d.contains("layout 3"), "{d}");
        let none = HwinfoCheck { target_temp: 85, ..unavailable() };
        let r = none.report();
        assert!(r.contains("no HWiNFO process found") && !r.contains("4. HWiNFO header"), "{r}");
    }

    /// From builtin_sensors_test.go.
    #[test]
    fn check_sensors_overall() {
        let mut zones = empty_windows_sensors();
        zones.zones = vec![zone(r"\_TZ.CPUZ", 70.0)];
        let good = SensorCalibration { zone: r"\_TZ.CPUZ".into(), slope: 1.1, offset: 4.0, r2: 0.9, resid: 1.2, samples: 200, date: "2026-11-29".into(), ..Default::default() };
        let hw = live_check(2);
        let none = unavailable();
        let mut no_zones = empty_windows_sensors();
        no_zones.zone_err = Some("Windows lists no thermal zones on this PC".into());
        let with = |mut c: HwinfoCheck, f: &dyn Fn(&mut HwinfoCheck)| {
            f(&mut c);
            c
        };
        #[allow(clippy::type_complexity)]
        let cases: Vec<(&str, HwinfoCheck, &str, &str, &str, Vec<&str>)> = vec![
            ("HWiNFO, not calibrated", with(hw.clone(), &|c| c.win = zones.clone()), SOURCE_HWINFO, "uses HWiNFO", "at least 10 minutes", vec![r"\_TZ.CPUZ", "difference", "not calibrated yet"]),
            ("HWiNFO, calibrated", with(hw.clone(), &|c| { c.win = zones.clone(); c.cal = good.clone() }), SOURCE_HWINFO, "uses HWiNFO", "keeps working when HWiNFO is closed", vec!["<- calibrated"]),
            ("Windows only", with(none.clone(), &|c| { c.win = zones.clone(); c.cal = good.clone() }), SOURCE_WINDOWS, "uses the Windows sensor", "", vec!["HWiNFO is not needed", "aims 77 °C", "no HWiNFO process found"]),
            ("nothing calibrated, HWiNFO not installed", with(none.clone(), &|c| c.win = zones.clone()), "", "not calibrated", "Install HWiNFO", vec!["fixed cap"]),
            ("nothing calibrated, HWiNFO starts with games", with(none.clone(), &|c| { c.win = zones.clone(); c.start_mode = HWINFO_WITH_GAMES; c.exe_path = r"C:\Program Files\HWiNFO64\HWiNFO64.EXE".into() }), "", "not calibrated", "after 10 minutes of play", vec!["With games"]),
            ("no zones", with(none.clone(), &|c| c.win = no_zones.clone()), "", "no thermal zone", "Shared Memory Support", vec!["not available (Windows lists no thermal zones"]),
            ("calibration failed", with(none.clone(), &|c| { c.win = zones.clone(); c.cal = SensorCalibration { failed: true, note: r"\_TZ.CPUZ: R² 0.20".into(), ..Default::default() } }), "", "do not follow this CPU", "Shared Memory Support", vec!["R² 0.20"]),
        ];
        for (name, chk, src, what, how, report_has) in cases {
            let (got_src, got_what, got_how) = chk.overall();
            let r = chk.report();
            assert!(got_src == src && got_what.contains(what) && (if how.is_empty() { got_how.is_empty() } else { got_how.contains(how) }), "{name}: {got_src} | {got_what:?} | {got_how:?}");
            for want in report_has.iter().chain(&["1. Windows sensors", "2. Calibration"]) {
                assert!(r.contains(want), "{name}: report lacks {want:?}:\n{r}");
            }
            assert!(chk.dialog().contains(&got_what), "{name}: dialog");
        }
    }

    /// From cpu_topology_test.go.
    #[test]
    fn check_sensors_processor_lines() {
        let mut c = live_check(2);
        c.types = classify_cores(&i7_layout());
        c.applied = [3500, 3500, 2];
        c.sample.p_clock = 3391.8;
        c.sample.e_clock = 2593.8;
        let r = c.report();
        for want in ["Processor      : 6 P-cores (12 threads, class 1)", "E-cores 3500, P-cores 3500 MHz", "P-cores up to 3.39 GHz · E-cores up to 2.59 GHz", "within these limits"] {
            assert!(r.contains(want), "report lacks {want:?}:\n{r}");
        }
        assert!(c.dialog().contains("Applied now: P-cores up to 3.39 GHz"), "{}", c.dialog());
        c.sample.p_clock = 4988.0; // the cap is not in force
        assert!(c.report().contains("ABOVE the limit"));
        c.types = CoreTypes { note: "Windows returned no core information".into(), ..Default::default() };
        let r = c.report();
        assert!(r.contains("core types not identified") && !r.contains("Applied now :"), "{r}");
    }

    /// From hwinfo_launch_test.go (TestCheckSensorsHWiNFOStartAdvice).
    #[test]
    fn check_sensors_hwinfo_start_advice() {
        let mut zones = empty_windows_sensors();
        zones.zones = vec![zone(r"\_TZ.CPUZ", 70.0)];
        let exe = r"C:\Program Files\HWiNFO64\HWiNFO64.EXE";
        for (mode, path, how) in [
            (HWINFO_MANUAL, "", "Install HWiNFO"),
            (HWINFO_MANUAL, exe, "Set Start HWiNFO to With games"),
            (HWINFO_WITH_GAMES, exe, "after 10 minutes of play it also calibrates"),
            (HWINFO_WITH_APP, exe, "exit and reopen this program"),
        ] {
            let chk = HwinfoCheck { win: zones.clone(), start_mode: mode, exe_path: path.into(), ..unavailable() };
            let (_, _, got_how) = chk.overall();
            assert!(got_how.contains(how), "{mode} {path}: {got_how:?}");
            let r = chk.report();
            assert!(r.contains(&format!("Start HWiNFO   : {}", HWINFO_START_LABELS[mode as usize])) && r.contains("does not include HWiNFO"), "{r}");
            assert!(if path.is_empty() { r.contains("executable: not found") } else { r.contains(path) }, "executable line:\n{r}");
        }
    }

    /// From hwinfo_launch_test.go (TestChosenHWiNFOLocation): the report's location lines.
    #[test]
    fn chosen_and_missing_locations_in_the_report() {
        let chk = HwinfoCheck { missing_at: r"E:\moved\HWiNFO64.exe".into(), ..unavailable() };
        let (_, _, how) = chk.overall();
        assert!(how.contains("Choose HWiNFO") && chk.report().contains("no longer at"), "{how}");
        let chk = HwinfoCheck { exe_path: r"D:\New\HWiNFO\HWiNFO64.exe".into(), chosen: true, ..unavailable() };
        assert!(chk.report().contains("(chosen by you)"));
    }

    #[test]
    fn readings_format() {
        for (v, unit, want) in [(1.052, "V", "1.052 V"), (0.8, "V", "0.8 V"), (85.0, "°C", "85.0 °C"), (1.0, "Yes/No", "Yes"), (0.0, "yes/no", "No"), (f64::NAN, "W", "--"), (3.0, "", "3")] {
            assert_eq!(format_reading(v, unit), want);
        }
    }
}
