//! Core types and real frequency limits (cpu_topology.go, 11.9.0).
//!
//! Windows numbers hybrid cores by efficiency class: on the i7-13700H the 6 performance
//! cores (12 threads) are class 1 and the 8 efficiency cores class 0, and the power settings
//! "for Processor Power Efficiency Class 1" apply to class 1. The classes are read from
//! Windows, and the controls say P-cores and E-cores only when Windows confirms that layout.

use super::sample::{finite, SensorSample};
use std::collections::{BTreeMap, BTreeSet};

/// One logical processor as GetSystemCpuSetInformation reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuSetEntry {
    /// EfficiencyClass: higher numbers are the faster cores.
    pub class: u8,
    pub group: u16,
    pub core: u8,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoreTypes {
    pub detected: bool,
    pub p_cores: usize,
    pub p_threads: usize,
    pub e_cores: usize,
    pub e_threads: usize,
    pub note: String,
}

/// Decodes GetSystemCpuSetInformation's buffer: entries of `Size` bytes; type 0 entries carry
/// Group (u16 at +12), CoreIndex (+15) and EfficiencyClass (+18).
pub fn parse_cpu_sets(b: &[u8]) -> Vec<CpuSetEntry> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 20 <= b.len() {
        let size = u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as usize;
        if size < 20 || off + size > b.len() {
            break;
        }
        if u32::from_le_bytes(b[off + 4..off + 8].try_into().unwrap()) == 0 {
            out.push(CpuSetEntry { group: u16::from_le_bytes([b[off + 12], b[off + 13]]), core: b[off + 15], class: b[off + 18] });
        }
        off += size;
    }
    out
}

/// Accepts exactly two classes, 0 (efficiency) and 1 (performance): only then do the class 0
/// and class 1 power settings map onto E-cores and P-cores.
pub fn classify_cores(entries: &[CpuSetEntry]) -> CoreTypes {
    if entries.is_empty() {
        return CoreTypes { note: "Windows returned no core information".into(), ..Default::default() };
    }
    let mut cores: BTreeMap<u8, BTreeSet<(u16, u8)>> = BTreeMap::new();
    let mut threads: BTreeMap<u8, usize> = BTreeMap::new();
    for e in entries {
        cores.entry(e.class).or_default().insert((e.group, e.core));
        *threads.entry(e.class).or_default() += 1;
    }
    let classes: Vec<u8> = cores.keys().copied().collect();
    if classes != [0, 1] {
        let list = classes.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
        return CoreTypes { note: format!("Windows reports efficiency classes [{list}]; P/E names need exactly classes 0 and 1"), ..Default::default() };
    }
    CoreTypes { detected: true, p_cores: cores[&1].len(), p_threads: threads[&1], e_cores: cores[&0].len(), e_threads: threads[&0], note: String::new() }
}

impl CoreTypes {
    pub fn describe(&self) -> String {
        if !self.detected {
            return format!("core types not identified ({})", self.note);
        }
        format!("{} P-cores ({} threads, class 1) and {} E-cores ({} threads, class 0)", self.p_cores, self.p_threads, self.e_cores, self.e_threads)
    }
}

/// What Windows does with a maximum-frequency value on this CPU, measured on this laptop: the
/// value becomes whole percent of the 2.4 GHz nominal clock, that percent of each core type's
/// base multiplier is the new limit, rounded down, never above its turbo maximum. It
/// reproduces all six maximum clocks in the HWiNFO logs exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuModel {
    pub nominal_mhz: u32,
    pub bus_mhz: f64,
    /// Multipliers: P 2.4/5.0 GHz, E 1.8/3.7 GHz.
    pub p_base: u32,
    pub p_max: u32,
    pub e_base: u32,
    pub e_max: u32,
}

pub const I7_13700H: CpuModel = CpuModel { nominal_mhz: 2400, bus_mhz: 99.76, p_base: 24, p_max: 50, e_base: 18, e_max: 37 };

impl CpuModel {
    fn limit(&self, setting: u32, base: u32, top: u32, turbo: bool) -> f64 {
        let mut r = if turbo { top } else { base };
        if setting > 0 {
            let pct = setting * 100 / self.nominal_mhz;
            r = r.min(base * pct / 100);
        }
        r as f64 * self.bus_mhz
    }

    /// The highest clocks P-cores and E-cores can reach under the AC values for class 0
    /// (E-cores), class 1 (P-cores) and the boost mode (0 = turbo disabled).
    pub fn core_limits(&self, class0: u32, class1: u32, boost: u32) -> (f64, f64) {
        let turbo = boost != 0;
        (self.limit(class1, self.p_base, self.p_max, turbo), self.limit(class0, self.e_base, self.e_max, turbo))
    }

    pub fn describe_limits(&self, class0: u32, class1: u32, boost: u32) -> String {
        let (p, e) = self.core_limits(class0, class1, boost);
        format!("P-cores up to {:.2} GHz · E-cores up to {:.2} GHz", p / 1000.0, e / 1000.0)
    }
}

/// An observed clock above the predicted limit by at least half a multiplier step: the cap is
/// not in force (another tool, or a different plan).
pub fn clock_over(observed: f64, limit: f64, bus: f64) -> bool {
    finite(observed, 1.0, 10_000.0) && observed > limit + bus / 2.0
}

/// Observed P/E clocks against the limits in force, over a session.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClockCheck {
    pub n: usize,
    pub p_over: usize,
    pub e_over: usize,
    pub p_max: f64,
    pub e_max: f64,
    pub last: i64,
}

impl ClockCheck {
    pub fn add(&mut self, x: &SensorSample, p_limit: f64, e_limit: f64, bus: f64) {
        let (p_ok, e_ok) = (finite(x.p_clock, 1.0, 10_000.0), finite(x.e_clock, 1.0, 10_000.0));
        if x.poll <= self.last || (!p_ok && !e_ok) {
            return;
        }
        self.last = x.poll;
        self.n += 1;
        if p_ok {
            self.p_max = self.p_max.max(x.p_clock);
        }
        if e_ok {
            self.e_max = self.e_max.max(x.e_clock);
        }
        if clock_over(x.p_clock, p_limit, bus) {
            self.p_over += 1;
        }
        if clock_over(x.e_clock, e_limit, bus) {
            self.e_over += 1;
        }
    }

    pub fn summary(&self) -> String {
        if self.n == 0 {
            return String::new();
        }
        let out = format!(" | clocks: P max {:.0}, E max {:.0} MHz", self.p_max, self.e_max);
        if self.p_over == 0 && self.e_over == 0 {
            return out + &format!(", within the predicted limits in all {} readings", self.n);
        }
        // Only the E-cores above it, session after session on this laptop (12.3.0): the P-cores
        // follow each lower cap and the E-cores keep the clock of the highest one. Not another
        // tool, which would lift both.
        if self.p_over == 0 {
            return out + &format!(", the E-cores above the predicted limit in {} of {} readings while the P-cores kept to theirs: the E-cores did not follow the lower caps", self.e_over, self.n);
        }
        out + &format!(", above the predicted limit in {} (P) and {} (E) of {} readings: another tool may be overriding the cap", self.p_over, self.e_over, self.n)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The i7-13700H as Windows lists it: 6 P-cores with two threads (class 1), 8 E-cores.
    pub fn i7_layout() -> Vec<CpuSetEntry> {
        let mut out = Vec::new();
        for c in 0..6 {
            out.push(CpuSetEntry { class: 1, group: 0, core: c });
            out.push(CpuSetEntry { class: 1, group: 0, core: c });
        }
        for c in 6..14 {
            out.push(CpuSetEntry { class: 0, group: 0, core: c });
        }
        out
    }

    #[test]
    fn classify_cores_cases() {
        let ct = classify_cores(&i7_layout());
        assert!(ct.detected && (ct.p_cores, ct.p_threads, ct.e_cores, ct.e_threads) == (6, 12, 8, 8));
        assert_eq!(ct.describe(), "6 P-cores (12 threads, class 1) and 8 E-cores (8 threads, class 0)");
        let e = |class, core| CpuSetEntry { class, group: 0, core };
        for c in [vec![], vec![e(0, 0), e(0, 1)], vec![e(0, 0), e(2, 1)]] {
            let ct = classify_cores(&c);
            assert!(!ct.detected && ct.describe().contains("not identified"), "{c:?} -> {ct:?}");
        }
        assert_eq!(classify_cores(&[e(0, 0), e(2, 1)]).note, "Windows reports efficiency classes [0 2]; P/E names need exactly classes 0 and 1");
    }

    /// Every maximum clock in the two HWiNFO logs, predicted from the setting alone.
    #[test]
    fn core_limits_reproduce_logs() {
        for (class0, class1, boost, p, e) in [
            (3800, 3800, 2, 3691.0, 2793.0),
            (3500, 3500, 2, 3392.0, 2594.0),
            (0, 0, 2, 4988.0, 3691.0),
            (0, 0, 0, 2394.0, 1796.0),    // turbo disabled: base clocks
            (2800, 3800, 2, 3691.0, 1995.0), // E-cores (class 0) lower than P-cores (class 1)
        ] {
            let (gp, ge) = I7_13700H.core_limits(class0, class1, boost);
            assert_eq!((gp.round(), ge.round()), (p, e), "{class0} {class1} {boost}");
        }
        assert_eq!(I7_13700H.describe_limits(3500, 3500, 2), "P-cores up to 3.39 GHz · E-cores up to 2.59 GHz");
    }

    #[test]
    fn clock_check() {
        let (p, e) = I7_13700H.core_limits(3500, 3500, 2);
        let s = |poll, p_clock, e_clock| SensorSample { poll, p_clock, e_clock, ..Default::default() };
        let bus = I7_13700H.bus_mhz;
        let mut ok = ClockCheck::default();
        ok.add(&s(1, 3391.8, 2593.8), p, e, bus);
        ok.add(&s(1, 4988.0, 2593.8), p, e, bus); // duplicate poll: ignored
        ok.add(&s(2, 2900.0, f64::NAN), p, e, bus);
        ok.add(&s(3, f64::NAN, f64::NAN), p, e, bus); // no clocks: not counted
        assert!(ok.n == 2 && ok.p_over == 0 && ok.summary().contains("within the predicted limits in all 2 readings"), "{ok:?}");
        let mut bad = ClockCheck::default();
        bad.add(&s(1, 4988.0, 3691.0), p, e, bus);
        bad.add(&s(2, 3392.0, 2594.0), p, e, bus);
        assert!(bad.p_over == 1 && bad.e_over == 1 && bad.summary().contains("another tool may be overriding the cap"), "{bad:?}");
        let e_only = ClockCheck { n: 1369, e_over: 699, p_max: 3392.0, e_max: 2594.0, ..Default::default() };
        assert!(e_only.summary().ends_with("the E-cores above the predicted limit in 699 of 1369 readings while the P-cores kept to theirs: the E-cores did not follow the lower caps"), "{}", e_only.summary());
        assert_eq!(ClockCheck::default().summary(), "");
    }

    #[test]
    fn decodes_cpu_set_buffers() {
        let mut b = Vec::new();
        for entry in i7_layout() {
            let mut x = [0u8; 32];
            x[0..4].copy_from_slice(&32u32.to_le_bytes());
            x[15] = entry.core;
            x[18] = entry.class;
            b.extend_from_slice(&x);
        }
        assert_eq!(parse_cpu_sets(&b), i7_layout());
        assert_eq!(parse_cpu_sets(&b[..b.len() - 1]).len(), 19);
        b[0..4].copy_from_slice(&8u32.to_le_bytes());
        assert!(parse_cpu_sets(&b).is_empty());
    }
}
