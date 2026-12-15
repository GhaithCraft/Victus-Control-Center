//! One HWiNFO snapshot as the engine uses it (Go's sensorSample in adaptive_policy.go).

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SensorSample {
    pub poll: i64,
    pub temp: f64,
    pub watts: f64,
    pub gpu: f64,
    pub fps: f64,
    pub gpu_usage: f64,
    /// GPU power, W (0 or NaN: unknown; 12.1.0, for session reports).
    pub gpu_watts: f64,
    /// GPU hot spot temperature, °C, when HWiNFO shows it (0 or NaN: unknown; 12.2.0).
    pub gpu_hotspot: f64,
    /// Current discrete GPU values, only when the matching HWiNFO sensor published them.
    pub gpu_mv: Option<f64>,
    pub gpu_clock_mhz: Option<f64>,
    pub gpu_effective_mhz: Option<f64>,
    pub gpu_memory_mhz: Option<f64>,
    pub gpu_memory_temp: Option<f64>,
    /// HWiNFO's presented-frame metrics for the same process and polling interval as FPS.
    pub fps_low_window: Option<f64>,
    pub frame_ms: Option<f64>,
    pub throttle: bool,
    /// Lowercased group that supplied FPS, e.g. "presentmon [rdr2.exe]".
    pub fps_group: String,
    /// Highest current P-core / E-core clock, MHz (0 or NaN: unknown).
    pub p_clock: f64,
    pub e_clock: f64,
    /// HWiNFO's "Performance Limit - Power" and "- Thermal" for the GPU, and its video memory
    /// ("GPU Memory Allocated", MB; "GPU Memory Usage", %), where it shows them: what the
    /// session report keeps about the GPU's strain, without calls into the NVIDIA driver
    /// (12.3.1).
    pub gpu_limit_power: Option<bool>,
    pub gpu_limit_heat: Option<bool>,
    pub vram_mb: Option<f64>,
    pub vram_pct: Option<f64>,
}

/// An entire process name, never a substring or a second bracketed token.
pub fn fps_process(group: &str) -> Option<String> {
    let group = group.trim().to_lowercase();
    let (source, tail) = group.split_once('[')?;
    if !matches!(source.trim(), "presentmon" | "rtss") {
        return None;
    }
    let exe = tail.strip_suffix(']')?.trim();
    (!exe.is_empty() && exe.len() <= 259 && !exe.contains(['[', ']', '/', '\\']) && !exe.chars().any(char::is_control))
        .then(|| exe.to_owned())
}

pub fn matches_game(group: &str, game: &str) -> bool {
    !game.is_empty()
        && !game.eq_ignore_ascii_case("dwm.exe")
        && fps_process(group).is_some_and(|name| name.eq_ignore_ascii_case(game))
}

impl SensorSample {
    /// Shared gate for the dashboard, history, adaptive summary and per-cap comparisons.
    pub fn game_fps(&self, game: &str) -> Option<f64> {
        (finite(self.fps, 1.0, 1000.0) && matches_game(&self.fps_group, game)).then_some(self.fps)
    }

    pub fn from_rtss(&self) -> bool {
        self.fps_group.starts_with("rtss [")
    }

    pub fn fps_label(&self, game: &str) -> String {
        if game.is_empty() {
            return "Waiting for a game session".into();
        }
        if self.game_fps(game).is_some() {
            let source = if self.from_rtss() { "RTSS" } else { "PresentMon" };
            return format!("{source} · {game}");
        }
        match fps_process(&self.fps_group) {
            Some(other) if !other.eq_ignore_ascii_case(game) => format!("Ignored {other} · no game FPS"),
            _ => "No game FPS · check RTSS or PresentMon".into(),
        }
    }

    /// Replace only the FPS fields. A PresentMon low or frame time from a different
    /// process must never be combined with a valid RTSS reading.
    pub fn use_rtss(&mut self, game: &str, fps: f64) {
        if self.game_fps(game).is_none() && finite(fps, 1.0, 1000.0) && matches_game(&format!("rtss [{game}]"), game) {
            self.fps = fps;
            self.fps_group = format!("rtss [{game}]");
            self.fps_low_window = None;
            self.frame_ms = None;
        }
    }

    pub fn gpu_detail(&self) -> String {
        let mut v = Vec::new();
        if let Some(mhz) = self.gpu_clock_mhz {
            v.push(format!("{mhz:.0} MHz"));
        }
        if let Some(mv) = self.gpu_mv {
            v.push(format!("{mv:.0} mV"));
        }
        if finite(self.gpu_watts, 0.1, 400.0) {
            v.push(format!("{:.1} W", self.gpu_watts));
        }
        v.join(" · ")
    }
}

/// A real number within [lo, hi].
pub fn finite(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v >= lo && v <= hi
}
