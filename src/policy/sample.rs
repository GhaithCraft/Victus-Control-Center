//! One HWiNFO snapshot as the engine uses it (Go's sensorSample in adaptive_policy.go).

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SensorSample {
    pub poll: i64,
    pub temp: f64,
    pub watts: f64,
    pub gpu: f64,
    pub fps: f64,
    pub gpu_usage: f64,
    pub throttle: bool,
    /// Lowercased group that supplied FPS, e.g. "presentmon [rdr2.exe]".
    pub fps_group: String,
    /// Highest current P-core / E-core clock, MHz (0 or NaN: unknown).
    pub p_clock: f64,
    pub e_clock: f64,
}

/// A real number within [lo, hi].
pub fn finite(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v >= lo && v <= hi
}
