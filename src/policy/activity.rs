//! Foreground and load are observations, not game internals. Menu and loading
//! are estimates. Ambiguous boundaries are never counted as active play.
use super::sample::{finite, SensorSample};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Play,
    MenuOrPause,
    Loading,
    Background,
    #[default]
    Unknown,
}

pub fn classify(x: &SensorSample, game: &str, focus: Option<bool>) -> Phase {
    match focus {
        Some(false) => return Phase::Background,
        None => return Phase::Unknown,
        _ => {}
    }
    if !finite(x.gpu_watts, 0.1, 400.) || !finite(x.gpu_usage, 0., 100.) {
        return Phase::Unknown;
    }
    let Some(fps) = x.game_fps(game) else {
        return Phase::Unknown;
    };
    if x.gpu_watts >= 30. && x.gpu_usage >= 35. {
        Phase::Play
    } else if fps < 25. || x.frame_ms.is_some_and(|v| finite(v, 45., 2000.)) {
        Phase::Loading
    } else {
        Phase::MenuOrPause
    }
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Slice {
    pub frames: u64,
    pub duration_us: u64,
    pub hitches: u64,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
}
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Breakdown {
    pub play: Slice,
    pub menu_or_pause: Slice,
    pub loading: Slice,
    pub background: Slice,
    pub unknown: Slice,
    pub omitted_events: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Reading {
    pub unix: i64,
    pub cap_mhz: u32,
    pub cpu_c: Option<f64>,
    pub cpu_w: Option<f64>,
    pub gpu_c: Option<f64>,
    pub gpu_w: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub gpu_mhz: Option<f64>,
    pub vram_pct: Option<f64>,
    pub fps: Option<f64>,
    pub throttled: bool,
    pub power: Option<bool>,
    pub thermal: Option<bool>,
}
impl Reading {
    pub fn from_sample(x: &SensorSample, game: &str, cap: u32) -> Self {
        let positive = |v: f64| (v.is_finite() && v > 0.).then_some(v);
        Self {
            unix: x.poll,
            cap_mhz: cap,
            cpu_c: positive(x.temp),
            cpu_w: positive(x.watts),
            gpu_c: positive(x.gpu),
            gpu_w: positive(x.gpu_watts),
            gpu_pct: finite(x.gpu_usage, 0., 100.).then_some(x.gpu_usage),
            gpu_mhz: x.gpu_effective_mhz.or(x.gpu_clock_mhz).and_then(positive),
            vram_pct: x.vram_pct.and_then(positive),
            fps: x.game_fps(game),
            throttled: x.throttle,
            power: x.gpu_limit_power,
            thermal: x.gpu_limit_heat,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Hitch {
    #[serde(default)]
    pub segment: u32,
    pub offset_ms: i64,
    pub phase: Phase,
    pub span_us: u64,
    pub worst_frame_us: u32,
    pub before: Option<Reading>,
    pub after: Option<Reading>,
}
/// The most recently completed session. Serialize by reference so that
/// closing a long session does not clone the trace into a JSON value tree.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Timeline<'a> {
    pub game: &'a str,
    pub session_start_unix: i64,
    pub offset_unit: &'static str,
    pub phases: Option<&'a Breakdown>,
    pub hitches: &'a [Hitch],
}
pub fn slowest(hist: &BTreeMap<u32, u64>, frames: u64, k: u64) -> Option<f64> {
    if frames < k {
        return None;
    }
    let n = frames.div_ceil(k);
    let (mut left, mut sum) = (n, 0_u64);
    for (&us, &count) in hist.iter().rev() {
        let take = left.min(count);
        sum += take * us as u64;
        left -= take;
        if left == 0 {
            break;
        }
    }
    (left == 0 && sum > 0).then(|| 1e6 * n as f64 / sum as f64)
}
#[derive(Clone, Debug, Default)]
struct Summary {
    data: Slice,
    hist: BTreeMap<u32, u64>,
}
impl Summary {
    fn finish(&self) -> Slice {
        let n = self.data.frames;
        Slice {
            low1: slowest(&self.hist, n, 100),
            low01: slowest(&self.hist, n, 1000),
            ..self.data.clone()
        }
    }
}
const TRACE_MAX: usize = 16384;
#[derive(Clone, Debug, Default)]
pub struct Activity {
    start: Option<i64>,
    segment: u32,
    phases: [Summary; 5],
    // Only the current sensor window waits for a label. Histograms are
    // accumulated after classification, not written to disk per frame.
    awaiting: Vec<(u32, bool)>,
    last: Option<(Phase, Reading)>,
    events: Vec<Hitch>,
    next: usize,
    omitted: u64,
    last_event: Option<usize>,
    interrupted: bool,
}
impl Activity {
    pub fn begin(&mut self, ms: i64) {
        self.start.get_or_insert(ms);
    }
    pub fn interrupt(&mut self) {
        self.segment = self.segment.wrapping_add(1);
        self.interrupted = true;
    }
    pub fn frame(&mut self, ms: i64, us: u32, slow: bool, onset: bool) {
        if self.awaiting.len() >= 8192 {
            self.gap();
        }
        self.awaiting.push((us, onset));
        if onset {
            self.last_event = None;
            if self.events.len() < TRACE_MAX {
                self.last_event = Some(self.events.len());
                self.events.push(Hitch {
                    segment: self.segment,
                    offset_ms: ms.saturating_sub(self.start.unwrap_or(ms)).max(0),
                    span_us: 0,
                    worst_frame_us: 0,
                    phase: Phase::Unknown,
                    before: None,
                    after: None,
                });
            } else {
                self.omitted += 1;
            }
        }
        if slow {
            if let Some(i) = self.last_event {
                let e = &mut self.events[i];
                e.span_us += us as u64;
                e.worst_frame_us = e.worst_frame_us.max(us);
            }
        } else {
            self.last_event = None;
        }
    }
    fn commit(&mut self, phase: Phase, before: Option<Reading>, after: Option<Reading>) {
        let s = &mut self.phases[phase as usize];
        for (us, onset) in self.awaiting.drain(..) {
            s.data.frames += 1;
            s.data.hitches += u64::from(onset);
            s.data.duration_us += us as u64;
            *s.hist.entry(us).or_default() += 1;
        }
        for e in &mut self.events[self.next..] {
            e.phase = phase;
            e.before = before;
            e.after = after;
        }
        self.next = self.events.len();
    }
    pub fn gap(&mut self) {
        self.segment = self.segment.wrapping_add(1);
        self.commit(Phase::Unknown, None, None);
        self.last = None;
        self.interrupted = true;
        self.last_event = None;
    }
    pub fn close(&mut self, phase: Phase, now: Reading, continuous: bool) -> Phase {
        let prev = self.last.replace((phase, now));
        let before = prev.filter(|_| continuous);
        let label = if before.is_some_and(|(p, _)| p == phase) && !self.interrupted {
            phase
        } else {
            Phase::Unknown
        };
        if label == Phase::Unknown {
            self.segment = self.segment.wrapping_add(1);
        }
        self.commit(label, before.map(|(_, v)| v), Some(now));
        self.interrupted = false;
        label
    }
    pub fn finish(&self) -> Breakdown {
        // Unobserved tail frames still count in the whole-session totals.
        let mut tail = self.phases[Phase::Unknown as usize].clone();
        for &(us, start) in &self.awaiting {
            tail.data.frames += 1;
            tail.data.hitches += u64::from(start);
            tail.data.duration_us += us as u64;
            *tail.hist.entry(us).or_default() += 1;
        }
        let get = |p: Phase| self.phases[p as usize].finish();
        Breakdown {
            play: get(Phase::Play),
            menu_or_pause: get(Phase::MenuOrPause),
            loading: get(Phase::Loading),
            background: get(Phase::Background),
            unknown: tail.finish(),
            omitted_events: self.omitted,
        }
    }
    pub fn events(&self) -> &[Hitch] {
        &self.events
    }
}
