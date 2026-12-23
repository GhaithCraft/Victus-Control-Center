//! RTSS SDK v2.5 frame-time ring. Keep only new intervals from one live game.
//! A lost, ambiguous or overrun interval is never expanded from the FPS counter.
use super::activity::{slowest, Activity};
use super::sample::{finite, SensorSample};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SLOTS: usize = 1024;
const START: usize = 924;
const POSITION: usize = START + 4 * SLOTS;
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub pid: u32,
    pub pos: u32,
    pub us: [u32; SLOTS],
}

/// Validate both the layout and the exact executable, like the basic rate reader.
/// Verify the cursor twice because the producer keeps publishing during reads.
pub fn snapshot(len: usize, word: impl Fn(usize) -> u32, game: &str, pids: &[u32], now: u32) -> Option<Snapshot> {
    if pids.len() != 1 || pids[0] == 0 || game.is_empty() || game.eq_ignore_ascii_case("dwm.exe") || len < 36 {
        return None;
    }
    let header = || [word(0), word(4), word(8), word(12), word(16)];
    let h = header();
    if h[0] != u32::from_be_bytes(*b"RTSS") || !(0x20005..0x30000).contains(&h[1]) {
        return None;
    }
    let (stride, base, n) = (h[2] as usize, h[3] as usize, h[4] as usize);
    if stride < POSITION + 4
        || stride % 4 != 0
        || base < 36
        || base % 4 != 0
        || !(1..=1024).contains(&n)
        || base.checked_add(stride.checked_mul(n)?)? > len
    {
        return None;
    }
    let mut out = None;
    for i in 0..n {
        let p = base + i * stride;
        if word(p) != pids[0] || now.wrapping_sub(word(p + 272)) > 3000 {
            continue;
        }
        let name = || {
            let mut buf = [0; 260];
            for (i, q) in buf.chunks_exact_mut(4).enumerate() {
                q.copy_from_slice(&word(p + 4 + i * 4).to_le_bytes())
            }
            buf
        };
        let b = name();
        let end = b.iter().position(|&v| v == 0)?;
        if !b[..end]
            .rsplit(|&v| v == b'\\' || v == b'/')
            .next()?
            .eq_ignore_ascii_case(game.as_bytes())
        {
            continue;
        }
        let pos = word(p + POSITION);
        let us = std::array::from_fn(|k| word(p + START + k * 4));
        if pos != word(p + POSITION) || word(p) != pids[0] || b != name() || out.is_some() {
            return None;
        }
        out = Some(Snapshot { pid: pids[0], pos, us });
    }
    if h == header() {
        out
    } else {
        None
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Frames {
    pub n: u64,
    pub gaps: u64,
    pub span_us: u64,
    pub mean_ms: f64,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
    pub stalls: u64,
    pub stall_us: u64,
    pub longest_us: u32,
    pub matched: u64,
    pub near_vram: u64,
    pub near_throttle: u64,
    pub near_heat: u64,
    pub near_power: u64,
    pub near_clock: u64,
    pub near_cap_change: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Stream {
    pub activity: Activity,
    previous: Option<(i64, Snapshot)>,
    histogram: BTreeMap<u32, u64>,
    total: Frames,
    in_stall: bool,
    pending: u64,
    window: Vec<u32>,
    prev_clock: Option<f64>,
    prev_cap: u32,
}
impl Stream {
    fn interrupted(&mut self) {
        self.in_stall = false;
        self.window.clear();
        self.pending = 0;
        self.activity.gap();
    }
    pub fn gap(&mut self) {
        if self.previous.take().is_some() {
            self.total.gaps += 1;
        }
        self.interrupted();
    }
    /// Use only the most recent contiguous frames for the load-matched comparison.
    pub fn window_stats(&self, target: u32) -> (u64, u64, u64) {
        let threshold = 33_333.max(2_000_000 / target.max(1));
        let mut elapsed = 0;
        let mut slow = 0;
        for &us in &self.window {
            elapsed += us as u64;
            if us > threshold {
                slow += us as u64;
            }
        }
        (elapsed / 1000, self.window.len() as u64, slow)
    }
    pub fn window_rate(&self) -> Option<f64> {
        let us = self.window.iter().map(|&v| u64::from(v)).sum::<u64>();
        (self.window.len() >= 60 && (2_000_000..=8_000_000).contains(&us)).then(|| self.window.len() as f64 * 1e6 / us as f64)
    }
    pub fn take_low(&mut self) -> Option<f64> {
        let n = self.window.len();
        let result = if n >= 100 {
            let k = n.div_ceil(100);
            self.window.select_nth_unstable(n - k);
            let slow = self.window[n - k..].iter().map(|&x| x as u64).sum::<u64>();
            Some(1e6 * k as f64 / slow as f64)
        } else {
            None
        };
        self.window.clear();
        result
    }
    pub fn poll(&mut self, ms: i64, s: Option<Snapshot>, target: u32) {
        self.activity.begin(ms);
        let Some(s) = s else {
            self.gap();
            return;
        };
        let prior = self.previous.replace((ms, s));
        let Some((before, old)) = prior else { return };
        let new = &self.previous.as_ref().unwrap().1;
        let delta = ms.saturating_sub(before);
        let mut count = new.pos.wrapping_sub(old.pos) as usize;
        if new.pos < old.pos && new.pos < 1024 && old.pos < 1024 {
            count = (count + 1024) % 1024;
        }
        if count == 0 && old.us == new.us {
            self.interrupted();
            return;
        }
        let start = old.pos as usize % SLOTS;
        let at = |k: usize| new.us[(start + k) % SLOTS];
        // Both a modulo and a monotonically increasing cursor are in use. Reject
        // hidden full turns by checking unchanged slots and elapsed wall time.
        let valid = old.pid == new.pid
            && (1..=SLOTS).contains(&count)
            && (100..=4000).contains(&delta)
            && (count..SLOTS).all(|k| at(k) == old.us[(start + k) % SLOTS])
            && (0..count).all(|k| (100..=2_000_000).contains(&at(k)));
        if !valid {
            self.total.gaps += 1;
            self.interrupted();
            return;
        }
        let elapsed = (0..count).map(|k| at(k) as i64).sum::<i64>();
        if elapsed < delta * 600 || elapsed > delta * 1600 + 100000 {
            self.total.gaps += 1;
            self.interrupted();
            return;
        }
        let threshold = 33_333.max(2_000_000 / target.max(1));
        let mut remaining = elapsed;
        for i in 0..count {
            let us = at(i);
            // Reconstruct the start from monotonic arrival and actual frame
            // durations. An offset is approximate, never a GPU timestamp.
            self.activity.frame(ms - remaining / 1000, us, us > threshold, us > threshold && !self.in_stall);
            remaining -= us as i64;
            if self.window.len() >= 8192 {
                self.window.clear()
            }
            self.window.push(us);
            *self.histogram.entry(us).or_default() += 1;
            self.total.n += 1;
            self.total.span_us += us as u64;
            if us > threshold {
                if !self.in_stall {
                    self.pending += 1;
                    self.total.stalls += 1
                }
                self.total.stall_us += us as u64;
                self.total.longest_us = self.total.longest_us.max(us);
            }
            self.in_stall = us > threshold;
        }
    }
    /// Associate bursts only with the immediately adjacent sensor window.
    pub fn associate(&mut self, s: &SensorSample, cap: u32, continuous: bool) -> u64 {
        let n = std::mem::take(&mut self.pending);
        let clock = s.gpu_effective_mhz.or(s.gpu_clock_mhz).filter(|v| finite(*v, 1., 6000.));
        if continuous {
            self.total.matched += n;
            if s.vram_pct.is_some_and(|v| finite(v, 95., 100.)) {
                self.total.near_vram += n
            }
            if s.throttle || s.gpu_limit_heat == Some(true) {
                self.total.near_throttle += n
            }
            if s.temp >= 85. || s.gpu >= 80. {
                self.total.near_heat += n
            }
            if s.gpu_limit_power == Some(true) {
                self.total.near_power += n
            }
            if clock.zip(self.prev_clock).is_some_and(|(c, p)| c < p * 0.85) {
                self.total.near_clock += n
            }
            if cap != self.prev_cap && self.prev_cap > 0 {
                self.total.near_cap_change += n
            }
        }
        self.prev_clock = clock;
        self.prev_cap = cap;
        if continuous {
            n
        } else {
            0
        }
    }
    pub fn finish(&self) -> Frames {
        let mut f = self.total.clone();
        if f.n > 0 {
            f.mean_ms = f.span_us as f64 / 1000. / f.n as f64;
        }
        // Reciprocal of mean frame time of the slowest ceil(N/k) observed frames.
        f.low1 = slowest(&self.histogram, f.n, 100);
        f.low01 = slowest(&self.histogram, f.n, 1000);
        f
    }
}
