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

/// The process HWiNFO's PresentMon group follows: "presentmon [dwm.exe]" -> "dwm.exe" (12.3.0).
pub fn fps_process(group: &str) -> Option<String> {
    let (i, j) = (group.rfind('[')?, group.rfind(']')?);
    (j > i + 1).then(|| group[i + 1..j].to_string())
}

/// A real number within [lo, hi].
pub fn finite(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v >= lo && v <= hi
}
