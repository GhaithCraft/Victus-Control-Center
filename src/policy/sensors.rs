//! Read-only HWiNFO shared memory ("SM2"), packed little endian (adaptive_policy.go:
//! readSensors). Never uses historical max/min values.
//!
//! Live HWiNFO 8.x publishes the signature bytes "HWiS" (the DWORD 'SiWH' stored little
//! endian), header version 2 and larger elements (sensor 392, reading 460 bytes); version 1
//! used 264/316. Field offsets are the same in both, so the arrays are always strided by the
//! header-reported sizes.

use super::sample::{finite, fps_process, matches_game, SensorSample};
use std::fmt;

pub const HW_HEADER_SIZE: usize = 44;
const HW_MIN_SENSOR: u64 = 264; // szSensorNameOrig ends at 136; version 1 element size
const HW_MIN_READING: u64 = 292; // Value (double) ends at 292
const HW_MAX_SENSORS: u64 = 2048;
const HW_MAX_READINGS: u64 = 20_000;
pub const HW_MAX_TRACE_ROWS: usize = 1500;

/// Why shared memory gave no usable snapshot (Go's errSM* values, same messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmError {
    Truncated,
    Signature,
    Version(u32),
    Stale,
    Bounds,
    NoCpuTemp,
    /// The named mapping does not exist: HWiNFO is closed, or sharing is off or expired.
    Unavailable,
    /// HWiNFO's lock does not exist: sharing is off (or HWiNFO is closed).
    NoMutex,
}

impl fmt::Display for SmError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SmError::Truncated => write!(f, "HWiNFO header truncated"),
            SmError::Signature => write!(f, "unsupported HWiNFO signature"),
            SmError::Version(v) => write!(f, "unsupported HWiNFO layout version {v}"),
            SmError::Stale => write!(f, "stale sensor publication"),
            SmError::Bounds => write!(f, "invalid sensor section bounds"),
            SmError::NoCpuTemp => write!(f, "CPU package temperature unavailable for i7-13700H"),
            SmError::Unavailable => write!(f, "HWiNFO shared memory unavailable"),
            SmError::NoMutex => write!(f, "enable HWiNFO Shared Memory Support"),
        }
    }
}

/// An error reading HWiNFO's data: one of the shared-memory errors, or a message (a busy or
/// abandoned lock, a mapping that cannot be used).
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    Sm(SmError),
    Text(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Fault::Sm(e) => e.fmt(f),
            Fault::Text(s) => f.write_str(s),
        }
    }
}

/// "HWiS" is what live HWiNFO publishes; "SiWH" is the same magic in the other byte order.
/// Anything else ("DEAD" after HWiNFO stops publishing, zeros, garbage) is rejected.
pub fn hw_signature_ok(sig: &[u8]) -> bool {
    sig == b"HWiS" || sig == b"SiWH"
}

pub fn hw_version_ok(v: u32) -> bool {
    v == 1 || v == 2
}

fn until_nul(b: &[u8]) -> &[u8] {
    b.iter().position(|&c| c == 0).map_or(b, |i| &b[..i])
}

/// A NUL-terminated single-byte string for matching: trimmed and lowercased.
pub fn zstr(b: &[u8]) -> String {
    display(b).to_lowercase()
}

/// A NUL-terminated single-byte HWiNFO string for people: the code page's degree sign 0xB0
/// becomes "°".
pub fn display(b: &[u8]) -> String {
    until_nul(b).iter().map(|&c| c as char).collect::<String>().trim().to_string()
}

/// Names where FPS came from: nothing when PresentMon follows the session's game, otherwise
/// the process it follows, so an unrelated FPS is never mistaken for the game's.
pub fn fps_source(s: &SensorSample, game: &str) -> String {
    if s.game_fps(game).is_some() {
        return if s.from_rtss() { " (RTSS)".into() } else { String::new() };
    }
    if let Some(p) = fps_process(&s.fps_group) {
        return if p.eq_ignore_ascii_case(game) { " (no current reading)".into() } else { format!(" ({p}, not the game)") };
    }
    if s.fps.is_nan() { String::new() } else { " (not attributed)".into() }
}

/// "--" for NaN, otherwise the value formatted by `f`.
pub fn metric(v: f64, f: impl Fn(f64) -> String) -> String {
    if v.is_nan() {
        "--".into()
    } else {
        f(v)
    }
}

/// Supported identities only. HWiNFO names the discrete GPU "dGPU [#1]" when an integrated
/// GPU is also present (as on this laptop) and "GPU [#0]" otherwise.
pub fn engine_cpu_group(g: &str) -> bool {
    g.starts_with("cpu [#0]:") && g.contains("intel core i7-13700h")
}

pub fn engine_gpu_group(g: &str) -> bool {
    (g.starts_with("gpu [#") || g.starts_with("dgpu [#")) && g.contains("rtx 4060")
}

/// The groups Check HWiNFO lists in full. Drive, battery and network groups can carry serial
/// numbers, so the report only counts them.
pub fn context_group(g: &str) -> bool {
    ["cpu [#", "gpu [#", "dgpu [#", "igpu [#", "presentmon"].iter().any(|p| g.starts_with(p))
}

/// Per-core clock labels: Some(true) for "P-core 0 Clock", Some(false) for "E-core 6 Clock"
/// (either with a suffix such as "(perf #1/2)"), and "Core N Clock" by index (cores 0-5 are
/// this CPU's P-cores). Effective clocks and "Core Clocks (avg)" are not core clocks.
pub fn core_clock_type(l: &str) -> Option<bool> {
    if !l.contains(" clock") || l.contains("effective") || l.contains("clocks") {
        return None;
    }
    if l.starts_with("p-core ") {
        return Some(true);
    }
    if l.starts_with("e-core ") {
        return Some(false);
    }
    let rest = l.strip_prefix("core ")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || !rest[digits.len()..].starts_with(" clock") {
        return None;
    }
    Some(digits.parse::<u64>().ok()? < 6)
}

/// One current reading copied out for Check HWiNFO. `role` names what the engine used it for:
/// temp, watts, throttle, p-clock, e-clock, gpu-temp, gpu-load, fps, or "" (context).
#[derive(Debug, Clone, PartialEq)]
pub struct SensorRow {
    pub group: usize,
    pub label: String,
    pub unit: String,
    pub value: f64,
    pub role: &'static str,
}

/// What read_sensors saw. The Auto loop passes none; Check HWiNFO passes one, so its report
/// shows exactly what the same parser extracted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SensorTrace {
    /// The buffer held a full 44-byte header.
    pub header: bool,
    pub signature: [u8; 4],
    pub version: u32,
    pub revision: u32,
    pub poll: i64,
    pub sensor_offset: u32,
    pub sensor_size: u32,
    pub sensor_count: u32,
    pub reading_offset: u32,
    pub reading_size: u32,
    pub reading_count: u32,
    pub groups: Vec<String>,
    pub rows: Vec<SensorRow>,
    pub truncated: bool,
    pub throttle_checked: usize,
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// How many bytes the header says are in use, so a reader copies only those; None if the
/// header itself is incomplete.
pub fn used_len(b: &[u8]) -> Option<usize> {
    if b.len() < HW_HEADER_SIZE {
        return None;
    }
    let u = |i: usize| u32_at(b, i) as u64; // u32 × u32 + u32 cannot overflow u64
    let end = (u(20) + u(24) * u(28)).max(u(32) + u(36) * u(40)).max(HW_HEADER_SIZE as u64);
    Some(usize::try_from(end).unwrap_or(usize::MAX))
}

/// Decodes one snapshot taken at `now` (Unix seconds). Like Go, the sample comes back with
/// what was read even when an error says it cannot be used.
pub fn read_sensors(b: &[u8], now: i64, t: Option<&mut SensorTrace>) -> (SensorSample, Option<SmError>) {
    read_for_game(b, now, t, "")
}

/// Prefer the active game's PresentMon group regardless of the order of the readings.
/// The unfiltered diagnostic path can still explain a mismatch such as dwm.exe.
pub fn read_for_game(b: &[u8], now: i64, mut t: Option<&mut SensorTrace>, game: &str) -> (SensorSample, Option<SmError>) {
    let nan = f64::NAN;
    let mut s = SensorSample { temp: nan, watts: nan, gpu: nan, fps: nan, gpu_usage: nan, gpu_watts: nan, gpu_hotspot: nan, p_clock: nan, e_clock: nan, ..Default::default() };
    if b.len() < HW_HEADER_SIZE {
        return (s, Some(SmError::Truncated));
    }
    let u = |i: usize| u32_at(b, i) as u64;
    let version = u32_at(b, 4);
    s.poll = u64_at(b, 12) as i64;
    let (so, ss, sn, ro, rs, rn) = (u(20), u(24), u(28), u(32), u(36), u(40));
    if let Some(t) = t.as_deref_mut() {
        *t = SensorTrace {
            header: true,
            signature: b[..4].try_into().unwrap(),
            version,
            revision: u32_at(b, 8),
            poll: s.poll,
            sensor_offset: so as u32,
            sensor_size: ss as u32,
            sensor_count: sn as u32,
            reading_offset: ro as u32,
            reading_size: rs as u32,
            reading_count: rn as u32,
            ..Default::default()
        };
    }
    if !hw_signature_ok(&b[..4]) {
        return (s, Some(SmError::Signature));
    }
    if !hw_version_ok(version) {
        return (s, Some(SmError::Version(version)));
    }
    let age = now.saturating_sub(s.poll);
    if !(-2..=15).contains(&age) {
        return (s, Some(SmError::Stale));
    }
    let len = b.len() as u64;
    if so < HW_HEADER_SIZE as u64
        || ro < HW_HEADER_SIZE as u64
        || ss < HW_MIN_SENSOR
        || rs < HW_MIN_READING
        || sn > HW_MAX_SENSORS
        || rn > HW_MAX_READINGS
        || so + ss * sn > len
        || ro + rs * rn > len
    {
        return (s, Some(SmError::Bounds));
    }
    let mut groups = Vec::with_capacity(sn as usize);
    for i in 0..sn {
        let p = (so + i * ss) as usize;
        let orig = &b[p + 8..p + 136];
        let current = &b[p + 136..p + 264];
        let mut name = zstr(orig);
        let mut shown = orig;
        // Some publishers put the process only in the current sensor name. Do not
        // attribute a custom alias when the original names a different process.
        if name == "presentmon" || name.starts_with("presentmon [") {
            let cur = zstr(current);
            if cur.starts_with("presentmon [") && fps_process(&cur).is_some() {
                if fps_process(&name).is_some() && fps_process(&name) != fps_process(&cur) {
                    name = "presentmon".to_owned();
                    shown = b"PresentMon (ambiguous)";
                } else {
                    name = cur;
                    shown = current;
                }
            }
        }
        groups.push(name);
        if let Some(t) = t.as_deref_mut() {
            t.groups.push(display(shown));
        }
    }
    let mut core_load = false;
    #[derive(Default)]
    struct Frames { avg: Option<f64>, low: Option<f64>, ms: Option<f64> }
    let mut frames = std::collections::BTreeMap::<usize, Frames>::new();
    for i in 0..rn {
        let p = (ro + i * rs) as usize;
        let r = &b[p..p + HW_MIN_READING as usize];
        let idx = u32_at(r, 4) as usize;
        let Some(g) = groups.get(idx) else { continue };
        let l = zstr(&r[12..140]);
        let unit = zstr(&r[268..284]);
        let v = f64::from_bits(u64_at(r, 284));
        let (cpu, gpu) = (engine_cpu_group(g), engine_gpu_group(g));
        let mut role = "";
        if cpu && matches!(l.as_str(), "cpu package" | "core max" | "cpu package temperature") && finite(v, 0.0, 125.0) && unit.ends_with('c') {
            role = "temp";
            if s.temp.is_nan() || v > s.temp {
                s.temp = v;
            }
        }
        if cpu && l == "cpu package power" && unit == "w" && finite(v, 0.0, 200.0) {
            role = "watts";
            s.watts = v;
        }
        if cpu && l.contains("thermal throttling") && finite(v, 0.0, 100.0) {
            if let Some(t) = t.as_deref_mut() {
                t.throttle_checked += 1;
            }
            if v > 0.0 {
                role = "throttle";
                s.throttle = true;
            }
        }
        // Per-core clocks, not effective clocks: the highest per type is compared with the
        // limit the cap should allow.
        if let Some(p_core) = core_clock_type(&l) {
            if cpu && unit == "mhz" && finite(v, 1.0, 10_000.0) {
                let slot = if p_core { &mut s.p_clock } else { &mut s.e_clock };
                role = if p_core { "p-clock" } else { "e-clock" };
                if slot.is_nan() || v > *slot {
                    *slot = v;
                }
            }
        }
        if gpu && l == "gpu temperature" && finite(v, 0.0, 120.0) && unit.ends_with('c') {
            role = "gpu-temp";
            s.gpu = v;
        }
        // Exact labels keep clocks and voltages of the iGPU, memory and power rails apart.
        if gpu {
            match (l.as_str(), unit.as_str()) {
                ("gpu core voltage", "v" | "mv") => {
                    let mv = if unit == "v" { 1000.0 * v } else { v };
                    if finite(mv, 100.0, 2000.0) {
                        role = "gpu-voltage";
                        s.gpu_mv = Some(mv);
                    }
                }
                ("gpu clock" | "gpu core clock", "mhz") if finite(v, 1.0, 6000.0) => {
                    role = "gpu-clock";
                    s.gpu_clock_mhz = Some(v);
                }
                ("gpu effective clock", "mhz") if finite(v, 1.0, 6000.0) => {
                    role = "gpu-effective";
                    s.gpu_effective_mhz = Some(v);
                }
                ("gpu memory clock", "mhz") if finite(v, 1.0, 30000.0) => {
                    role = "gpu-memory-clock";
                    s.gpu_memory_mhz = Some(v);
                }
                ("gpu memory junction temperature", u) if u.ends_with('c') && finite(v, 1.0, 150.0) => {
                    role = "gpu-memory-temp";
                    s.gpu_memory_temp = Some(v);
                }
                _ => {}
            }
        }
        // The GPU's hot spot for session reports (12.2.0), where HWiNFO shows it.
        if gpu && l == "gpu hot spot temperature" && finite(v, 0.0, 150.0) && unit.ends_with('c') {
            role = "gpu-hotspot";
            s.gpu_hotspot = v;
        }
        // The GPU's limits and video memory for session reports (12.3.1), from what HWiNFO
        // reads anyway: this program makes no calls into the NVIDIA driver while a game runs.
        if gpu && l == "performance limit - power" && finite(v, 0.0, 1.0) {
            role = "gpu-limit-power";
            s.gpu_limit_power = Some(v > 0.0);
        }
        if gpu && l == "performance limit - thermal" && finite(v, 0.0, 1.0) {
            role = "gpu-limit-heat";
            s.gpu_limit_heat = Some(v > 0.0);
        }
        if gpu && l == "gpu memory allocated" && unit == "mb" && finite(v, 1.0, 1_000_000.0) {
            role = "vram-mb";
            s.vram_mb = Some(v);
        }
        if gpu && l == "gpu memory usage" && unit == "%" && finite(v, 0.1, 100.0) {
            role = "vram-pct";
            s.vram_pct = Some(v);
        }
        // GPU power for session reports: "GPU Power", else the board's total.
        if gpu && (l == "gpu power" || (l == "total board power" && s.gpu_watts.is_nan())) && unit == "w" && finite(v, 0.0, 400.0) {
            role = "gpu-power";
            s.gpu_watts = v;
        }
        // Prefer GPU Core Load (overall utilization); D3D Usage is a fallback.
        if gpu && (l == "gpu core load" || (l == "gpu d3d usage" && !core_load)) && finite(v, 0.0, 100.0) {
            role = "gpu-load";
            s.gpu_usage = v;
            core_load = core_load || l == "gpu core load";
        }
        if g == "presentmon" || g.starts_with("presentmon [") {
            let frame = frames.entry(idx).or_default();
            match (l.as_str(), unit.as_str()) {
                ("framerate presented (avg)", "fps") if finite(v, 0.0, 1000.0) => {
                    role = "fps";
                    frame.avg = Some(v);
                }
                ("framerate" | "frame rate" | "fps", "fps") if finite(v, 0.0, 1000.0) => {
                    role = "fps";
                    frame.avg.get_or_insert(v);
                }
                ("framerate presented (1% low)", "fps") if finite(v, 0.1, 1000.0) => {
                    role = "fps-low-window";
                    frame.low = Some(v);
                }
                ("frame time presented (avg)", "ms") if finite(v, 0.1, 1000.0) => {
                    role = "frame-time";
                    frame.ms = Some(v);
                }
                _ => {}
            }
        }
        if let Some(t) = t.as_deref_mut() {
            if !role.is_empty() || context_group(g) {
                if t.rows.len() < HW_MAX_TRACE_ROWS {
                    t.rows.push(SensorRow { group: idx, label: display(&r[12..140]), unit: display(&r[268..284]), value: v, role });
                } else {
                    t.truncated = true;
                }
            }
        }
    }
    if let Some((i, f)) = frames.iter().filter(|(_, f)| f.avg.is_some())
        .max_by_key(|(i, f)| (matches_game(&groups[**i], game), f.avg.unwrap_or(0.0) >= 1.0, fps_process(&groups[**i]).is_some())) {
        s.fps_group = groups[*i].clone();
        s.fps = f.avg.unwrap_or(f64::NAN);
        if s.game_fps(game).is_some() {
            s.fps_low_window = f.low;
            s.frame_ms = f.ms;
        }
    }
    if !finite(s.temp, 0.0, 125.0) {
        return (s, Some(SmError::NoCpuTemp));
    }
    (s, None)
}

/// read_sensors without a trace, as a Result.
pub fn parse_sensors(b: &[u8], now: i64) -> Result<SensorSample, SmError> {
    match read_sensors(b, now, None) {
        (s, None) => Ok(s),
        (_, Some(e)) => Err(e),
    }
}

/// Builds shared-memory images like HWiNFO's (Go's fakeLayout), for tests and test tools.
#[doc(hidden)]
pub mod synth {
    pub struct Reading<'a>(pub u32, pub &'a str, pub &'a [u8], pub f64);

    pub const DEG_C: &[u8] = b"\xb0C";

    /// A shared-memory image. The historical maximum is set to 102 everywhere, so a decoder
    /// that used it instead of the current value would be caught.
    pub fn layout(now: i64, sig: &[u8], version: u32, sensor_size: u32, reading_size: u32, groups: &[&str], rs: &[Reading]) -> Vec<u8> {
        let ro = 44 + groups.len() as u32 * sensor_size;
        let mut b = vec![0u8; (ro + rs.len() as u32 * reading_size) as usize];
        b[..sig.len().min(4)].copy_from_slice(&sig[..sig.len().min(4)]);
        b[4..8].copy_from_slice(&version.to_le_bytes());
        b[8..12].copy_from_slice(&1u32.to_le_bytes());
        b[12..20].copy_from_slice(&(now as u64).to_le_bytes());
        for (i, v) in [44, sensor_size, groups.len() as u32, ro, reading_size, rs.len() as u32].iter().enumerate() {
            b[20 + i * 4..24 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, g) in groups.iter().enumerate() {
            let p = 44 + i * sensor_size as usize + 8;
            let n = g.len().min(sensor_size as usize - 8);
            b[p..p + n].copy_from_slice(&g.as_bytes()[..n]);
        }
        for (i, Reading(group, label, unit, v)) in rs.iter().enumerate() {
            let p = ro as usize + i * reading_size as usize;
            b[p + 4..p + 8].copy_from_slice(&group.to_le_bytes());
            b[p + 12..p + 12 + label.len()].copy_from_slice(label.as_bytes());
            b[p + 268..p + 268 + unit.len()].copy_from_slice(unit);
            b[p + 284..p + 292].copy_from_slice(&v.to_bits().to_le_bytes());
            if reading_size >= 308 {
                b[p + 300..p + 308].copy_from_slice(&102f64.to_bits().to_le_bytes());
            }
        }
        b
    }

    /// Group names as HWiNFO reports them on this laptop (from its logs). The S.M.A.R.T. group
    /// stands in for groups that carry serial numbers.
    pub const LIVE_GROUPS: [&str; 6] = [
        "CPU [#0]: Intel Core i7-13700H: DTS",
        "dGPU [#1]: NVIDIA GeForce RTX 4060 Laptop",
        "CPU [#0]: Intel Core i7-13700H: Enhanced",
        "PresentMon [dwm.exe]",
        "S.M.A.R.T.: Example SSD (SERIAL0001) [C:]",
        "iGPU [#0]: Intel Iris Xe Graphics",
    ];

    pub fn live_readings() -> Vec<Reading<'static>> {
        vec![
            Reading(0, "CPU Package", DEG_C, 87.0),
            Reading(0, "Core Max", DEG_C, 92.0),
            Reading(0, "Core Thermal Throttling (avg)", b"Yes/No", 1.0),
            Reading(0, "Package/Ring Thermal Throttling", b"Yes/No", 0.0),
            Reading(2, "CPU Package", DEG_C, 90.0),
            Reading(2, "CPU Package Power", b"W", 29.0),
            Reading(1, "GPU Temperature", DEG_C, 70.0),
            Reading(1, "GPU D3D Usage", b"%", 97.0),
            Reading(3, "Framerate Presented (avg)", b"FPS", 86.0),
            Reading(4, "Drive Temperature", DEG_C, 41.0),
            Reading(5, "GPU Temperature", DEG_C, 55.0),
            Reading(5, "GPU D3D Usage", b"%", 3.0),
        ]
    }

    /// The live layout with two groups: signature "HWiS", version 2, 392/460-byte elements.
    pub fn fake_sensors(now: i64) -> Vec<u8> {
        layout(now, b"HWiS", 2, 392, 460, &LIVE_GROUPS[..2], &[
            Reading(0, "CPU Package", DEG_C, 87.0),
            Reading(0, "Core Max", DEG_C, 92.0),
            Reading(0, "CPU Package Power", b"W", 29.0),
            Reading(0, "Core Thermal Throttling", b"Yes/No", 1.0),
            Reading(1, "GPU Temperature", DEG_C, 70.0),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::synth::*;
    use super::*;

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn sensor_decode_current_not_historical() {
        let s = parse_sensors(&fake_sensors(NOW), NOW).unwrap();
        assert!(s.temp == 92.0 && s.watts == 29.0 && s.gpu == 70.0 && s.throttle && s.fps.is_nan(), "{s:?}");
    }

    #[test]
    fn sensor_reject_stale_and_malformed() {
        let mut b = fake_sensors(NOW);
        assert!(parse_sensors(&b, NOW + 16).is_err(), "accepted stale");
        assert!(parse_sensors(&b[..80], NOW).is_err(), "accepted truncated");
        b[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_sensors(&b, NOW).is_err(), "accepted invalid count");
    }

    #[test]
    fn sensor_reject_wrong_cpu() {
        let mut b = fake_sensors(NOW);
        let fake = b"GPU [#9]: Not CPU i7-13700H           ";
        b[52..52 + fake.len()].copy_from_slice(fake);
        assert!(parse_sensors(&b, NOW).is_err(), "accepted unrelated group");
    }

    #[test]
    fn sensor_live_header_v2() {
        let s = parse_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS, &live_readings()), NOW).unwrap();
        assert!(s.temp == 92.0 && s.watts == 29.0 && s.throttle && s.gpu == 70.0 && s.gpu_usage == 97.0 && s.fps == 86.0, "{s:?}");
        assert_eq!(s.fps_group, "presentmon [dwm.exe]");
    }

    #[test]
    fn sensor_header_variants() {
        for (sig, ver, ss, rs, want) in [
            (&b"HWiS"[..], 2, 392, 460, None),
            (b"HWiS", 1, 264, 316, None),
            (b"SiWH", 1, 264, 316, None),
            (b"DEAD", 2, 392, 460, Some(SmError::Signature)),
            (b"\0\0\0\0", 2, 392, 460, Some(SmError::Signature)),
            (b"HWiS", 3, 392, 460, Some(SmError::Version(3))),
            (b"HWiS", 0, 392, 460, Some(SmError::Version(0))),
        ] {
            let (_, e) = read_sensors(&layout(NOW, sig, ver, ss, rs, &LIVE_GROUPS, &live_readings()), NOW, None);
            assert_eq!(e, want, "{sig:?} v{ver} {ss}/{rs}");
        }
        let (_, e) = read_sensors(&layout(NOW, b"HWiS", 2, 263, 460, &LIVE_GROUPS, &live_readings()), NOW, None);
        assert_eq!(e, Some(SmError::Bounds), "accepted a sensor element smaller than the v1 layout");
        assert_eq!(SmError::Version(3).to_string(), "unsupported HWiNFO layout version 3");
    }

    /// HWiNFO names the RTX 4060 "dGPU [#1]" when the Intel iGPU is also listed; the iGPU must
    /// never feed GPU values.
    #[test]
    fn sensor_gpu_groups() {
        for (group, gpu) in [
            ("dGPU [#1]: NVIDIA GeForce RTX 4060 Laptop", 70.0),
            ("GPU [#0]: NVIDIA GeForce RTX 4060 Laptop GPU", 70.0),
            ("iGPU [#0]: Intel Iris Xe Graphics", f64::NAN),
            ("GPU [#0]: NVIDIA GeForce RTX 4070 Laptop GPU", f64::NAN),
        ] {
            let b = layout(NOW, b"HWiS", 2, 392, 460, &[LIVE_GROUPS[0], group], &[Reading(0, "CPU Package", DEG_C, 80.0), Reading(1, "GPU Temperature", DEG_C, 70.0)]);
            let s = parse_sensors(&b, NOW).unwrap();
            assert!(s.gpu == gpu || (s.gpu.is_nan() && gpu.is_nan()), "{group}: {}", s.gpu);
        }
    }

    #[test]
    fn sensor_trace() {
        let mut tr = SensorTrace::default();
        let (s, e) = read_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS, &live_readings()), NOW, Some(&mut tr));
        assert!(e.is_none() && tr.header && &tr.signature == b"HWiS" && tr.version == 2 && tr.revision == 1 && tr.sensor_size == 392 && tr.reading_size == 460 && tr.groups.len() == LIVE_GROUPS.len(), "{tr:?} {e:?}");
        let mut roles = std::collections::HashMap::new();
        for r in &tr.rows {
            *roles.entry(r.role).or_insert(0) += 1;
            assert_ne!(r.group, 4, "listed a reading from a group that may carry serial numbers");
        }
        let n = |k| roles.get(k).copied().unwrap_or(0);
        assert!(n("temp") == 3 && n("watts") == 1 && n("throttle") == 1 && tr.throttle_checked == 2 && n("gpu-temp") == 1 && n("gpu-load") == 1 && n("fps") == 1 && s.temp == 92.0, "{roles:?} {}", tr.throttle_checked);
        assert_eq!((tr.rows[0].unit.as_str(), tr.groups[0].as_str()), ("°C", LIVE_GROUPS[0]), "display decoding");
        // A rejected header is still described, so the report can show why.
        let mut tr = SensorTrace::default();
        let (_, e) = read_sensors(&layout(NOW, b"HWiS", 3, 392, 460, &LIVE_GROUPS, &live_readings()), NOW, Some(&mut tr));
        assert!(e == Some(SmError::Version(3)) && tr.header && tr.version == 3 && tr.rows.is_empty(), "{tr:?} {e:?}");
    }

    #[test]
    fn sensor_gpu_limits_and_memory() {
        // 12.3.1: the GPU's limits and video memory, as HWiNFO shows them, only from the GPU's
        // group: the session report needs no call into the NVIDIA driver.
        let read = |rs: Vec<Reading>| {
            let mut all = vec![Reading(0, "CPU Package", DEG_C, 80.0)];
            all.extend(rs);
            parse_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS[..2], &all), NOW).unwrap()
        };
        let s = read(vec![
            Reading(1, "Performance Limit - Power", b"Yes/No", 1.0),
            Reading(1, "Performance Limit - Thermal", b"Yes/No", 0.0),
            Reading(1, "GPU Memory Allocated", b"MB", 7_700.0),
            Reading(1, "GPU Memory Usage", b"%", 94.0),
        ]);
        assert_eq!((s.gpu_limit_power, s.gpu_limit_heat, s.vram_mb, s.vram_pct), (Some(true), Some(false), Some(7_700.0), Some(94.0)));
        let none = read(vec![Reading(0, "Performance Limit - Power", b"Yes/No", 1.0), Reading(1, "GPU Memory Allocated", b"%", 50.0)]);
        assert_eq!((none.gpu_limit_power, none.gpu_limit_heat, none.vram_mb, none.vram_pct), (None, None, None, None));
    }

    #[test]
    fn sensor_gpu_load_prefers_core_load() {
        // GPU power (12.1.0): "GPU Power", else the board's total; either order.
        let power = |gpu: Vec<Reading>| {
            let mut rs = vec![Reading(0, "CPU Package", DEG_C, 80.0)];
            rs.extend(gpu);
            parse_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS[..2], &rs), NOW).unwrap().gpu_watts
        };
        assert_eq!(power(vec![Reading(1, "GPU Power", b"W", 85.0), Reading(1, "Total Board Power", b"W", 95.0)]), 85.0);
        assert_eq!(power(vec![Reading(1, "Total Board Power", b"W", 95.0), Reading(1, "GPU Power", b"W", 85.0)]), 85.0);
        assert_eq!(power(vec![Reading(1, "Total Board Power", b"W", 95.0)]), 95.0);
        assert!(power(vec![Reading(1, "GPU Temperature", DEG_C, 70.0)]).is_nan());
        // The GPU's hot spot (12.2.0), only from the GPU's group.
        let hot = |rs: Vec<Reading>| {
            let mut all = vec![Reading(0, "CPU Package", DEG_C, 80.0)];
            all.extend(rs);
            parse_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS[..2], &all), NOW).unwrap().gpu_hotspot
        };
        assert_eq!(hot(vec![Reading(1, "GPU Temperature", DEG_C, 70.0), Reading(1, "GPU Hot Spot Temperature", DEG_C, 81.5)]), 81.5);
        assert!(hot(vec![Reading(1, "GPU Temperature", DEG_C, 70.0)]).is_nan());
        assert!(hot(vec![Reading(0, "GPU Hot Spot Temperature", DEG_C, 81.5)]).is_nan());
        for order in [[Reading(1, "GPU Core Load", b"%", 94.0), Reading(1, "GPU D3D Usage", b"%", 70.0)], [Reading(1, "GPU D3D Usage", b"%", 70.0), Reading(1, "GPU Core Load", b"%", 94.0)]] {
            let mut rs = vec![Reading(0, "CPU Package", DEG_C, 80.0)];
            rs.extend(order);
            assert_eq!(parse_sensors(&layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS[..2], &rs), NOW).unwrap().gpu_usage, 94.0);
        }
    }

    #[test]
    fn core_clock_labels() {
        for (l, want) in [
            ("p-core 0 clock", Some(true)), ("e-core 6 clock", Some(false)),
            ("p-core 0 clock (perf #1/2)", Some(true)), ("e-core 13 clock (perf #9)", Some(false)),
            ("core 2 clock", Some(true)), ("core 7 clock", Some(false)),
            ("core clocks (avg)", None), ("p-core 0 t0 effective clock", None),
            ("ring/llc clock", None), ("core max", None),
        ] {
            assert_eq!(core_clock_type(l), want, "{l}");
        }
    }

    /// From cpu_topology_test.go: the parser reads per-core clocks and marks their roles.
    #[test]
    fn parser_reads_core_clocks() {
        let groups = ["CPU [#0]: Intel Core i7-13700H", "CPU [#0]: Intel Core i7-13700H: DTS"];
        let mut tr = SensorTrace::default();
        let b = layout(NOW, b"HWiS", 2, 392, 460, &groups, &[
            Reading(0, "P-core 0 Clock", b"MHz", 3391.8), Reading(0, "P-core 5 Clock", b"MHz", 3092.6),
            Reading(0, "E-core 6 Clock", b"MHz", 2593.8), Reading(0, "E-core 13 Clock", b"MHz", 1200.0),
            Reading(0, "P-core 0 T0 Effective Clock", b"MHz", 4500.0), Reading(0, "Core Clocks (avg)", b"MHz", 3300.0),
            Reading(1, "CPU Package", DEG_C, 80.0),
        ]);
        let (s, e) = read_sensors(&b, NOW, Some(&mut tr));
        assert!(e.is_none() && s.p_clock == 3391.8 && s.e_clock == 2593.8, "{} {} {e:?}", s.p_clock, s.e_clock);
        let count = |role| tr.rows.iter().filter(|r| r.role == role).count();
        assert_eq!((count("p-clock"), count("e-clock")), (2, 2));
    }

    #[test]
    fn fps_source_names() {
        let s = |fps: f64, g: &str| SensorSample { fps, fps_group: g.into(), ..Default::default() };
        assert_eq!(fps_source(&s(f64::NAN, ""), "rdr2.exe"), "");
        assert_eq!(fps_source(&s(86.0, "presentmon [rdr2.exe]"), "rdr2.exe"), "");
        assert_eq!(fps_source(&s(86.0, "presentmon [dwm.exe]"), "rdr2.exe"), " (dwm.exe, not the game)");
        assert_eq!(fps_source(&s(86.0, "presentmon"), "rdr2.exe"), " (not attributed)");
        assert_eq!(metric(f64::NAN, |v| format!("{v:.0}")), "--");
    }

    #[test]
    fn used_length_from_the_header() {
        let b = layout(NOW, b"HWiS", 2, 392, 460, &LIVE_GROUPS, &live_readings());
        assert_eq!(used_len(&b), Some(b.len()));
        assert_eq!(used_len(&b[..43]), None);
    }
}
