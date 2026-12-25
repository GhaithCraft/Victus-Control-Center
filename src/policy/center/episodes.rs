//! A long slowdown and an isolated freeze are different events. Keep both.
use super::{Load, Snapshot, Task};
use crate::policy::activity::{Hitch, Phase};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Episode {
    pub start_ms: i64,
    pub end_ms: i64,
    pub bursts: u32,
    pub slow_us: u64,
    pub worst_us: u32,
    pub segment: u32,
    pub phase: Phase,
}
pub fn episodes(events: &[Hitch], gap_ms: i64) -> Vec<Episode> {
    let mut out: Vec<Episode> = Vec::new();
    for h in events {
        let end = h
            .offset_ms
            .saturating_add((h.span_us.div_ceil(1000).min(i64::MAX as u64)) as i64);
        if let Some(e) = out.last_mut().filter(|e| {
            e.segment == h.segment
                && e.phase == h.phase
                && h.offset_ms >= e.start_ms
                && h.offset_ms <= e.end_ms.saturating_add(gap_ms)
        }) {
            e.end_ms = e.end_ms.max(end);
            e.bursts += 1;
            e.slow_us = e.slow_us.saturating_add(h.span_us);
            e.worst_us = e.worst_us.max(h.worst_frame_us);
        } else {
            out.push(Episode {
                start_ms: h.offset_ms,
                end_ms: end,
                bursts: 1,
                slow_us: h.span_us,
                worst_us: h.worst_frame_us,
                segment: h.segment,
                phase: h.phase,
            });
        }
    }
    out
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Exposure {
    pub observed_ms: u64,
    pub episodes: u32,
    pub slow_us: u64,
    pub frames: u64,
    pub polls: u32,
    pub reached: u32,
    pub fps_sum: f64,
    pub low_sum: f64,
    pub low_n: u32,
}
impl Exposure {
    pub fn low(&self) -> Option<f64> {
        (self.low_n > 0).then(|| self.low_sum / self.low_n as f64)
    }
    pub fn goal_pct(&self) -> Option<f64> {
        (self.polls > 0).then(|| self.reached as f64 * 100. / self.polls as f64)
    }
    pub fn rate(&self) -> Option<f64> {
        (self.observed_ms >= 60000).then(|| self.episodes as f64 * 60000. / self.observed_ms as f64)
    }
    pub fn slow_per_min(&self) -> Option<f64> {
        (self.observed_ms >= 60000).then(|| self.slow_us as f64 * 60. / self.observed_ms as f64)
    }
    pub fn fps(&self) -> Option<f64> {
        (self.polls > 0).then(|| self.fps_sum / self.polls as f64)
    }
}
/// One program that was busy during play, and the slowdowns that started then.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Program {
    pub name: String,
    pub observed_ms: u64,
    pub episodes: u32,
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Impact {
    pub gap_ms: i64,
    pub play: u32,
    pub high: u32,
    pub total_slow_us: u64,
    pub longest: Option<Episode>,
    pub freeze: Option<Episode>,
    pub alone: Exposure,
    pub competing: Exposure,
    pub unknown: Exposure,
    pub vram_high: Exposure,
    pub vram_normal: Exposure,
    pub partial: bool,
    pub sampled: u32,
    pub missing: u32,
    pub excluded: u32,
    pub eligible: u32,
    pub throttled: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<Program>,
}
impl Impact {
    /// The program with the most slowdowns, if they came at least twice as often as when the
    /// game ran alone, and how many times as often (None: there were none alone). A minute of
    /// each is needed. It is an association, not proof.
    pub fn culprit(&self) -> Option<(&str, Option<f64>)> {
        let alone = self.alone.rate()?;
        let p = self
            .programs
            .iter()
            .filter(|p| p.observed_ms >= 60000 && p.episodes >= 3)
            .max_by_key(|p| p.episodes)?;
        let rate = p.episodes as f64 * 60000. / p.observed_ms as f64;
        (rate >= 2. * alone && rate - alone >= 0.5).then(|| (p.name.as_str(), (alone > 0.).then(|| rate / alone)))
    }
    pub fn culprit_text(&self) -> Option<String> {
        self.culprit().map(|(name, times)| match times {
            Some(n) => format!("Hitches came {n:.1} times as often while {name} was busy. Close it and compare."),
            None => format!("Hitches came only while {name} was busy. Close it and compare."),
        })
    }
    pub fn vram_evidence(&self) -> bool {
        !self.partial
            && self.vram_high.episodes >= 3
            && self.vram_high.observed_ms >= 120000
            && self.vram_normal.observed_ms >= 120000
            && self
                .vram_high
                .rate()
                .zip(self.vram_normal.rate())
                .is_some_and(|(h, n)| h >= 2. * n && h - n >= 0.5)
    }
}
#[derive(Clone, Debug, Default)]
pub struct Flight {
    pub origin: i64,
    pub recent: VecDeque<Snapshot>,
    pub selected: Vec<Snapshot>,
    pub(crate) post: i64,
    pub(crate) last_saved: i64,
    pub dropped: u32,
    pub marks: VecDeque<(i64, bool)>,
}
impl Flight {
    pub fn mark(&mut self, ms: i64, on: bool) {
        if self.marks.len() >= 128 {
            self.marks.pop_front();
        }
        self.marks.push_back(((ms - self.origin).max(0), on));
    }
    pub fn push(&mut self, mut s: Snapshot) {
        s.at -= self.origin;
        if s.at < 0 {
            return;
        }
        while self.recent.front().is_some_and(|x| x.at < s.at - 30000) || self.recent.len() >= 64 {
            self.recent.pop_front();
        }
        if self.post > 0 && s.at <= self.post {
            self.save(&s);
        }
        self.recent.push_back(s);
    }
    fn save(&mut self, s: &Snapshot) {
        if s.at <= self.last_saved && !self.selected.is_empty() {
            return;
        }
        self.last_saved = s.at;
        if self.selected.len() < 7200 {
            self.selected.push(s.clone())
        } else {
            self.dropped += 1;
        }
    }
    pub fn capture(&mut self, at: i64, end: i64) {
        self.post = self.post.max(end + 10000);
        for i in 0..self.recent.len() {
            let s = &self.recent[i];
            if s.at >= at - 10000 && s.at <= self.post && (self.selected.is_empty() || s.at > self.last_saved) {
                self.save(&s.clone());
            }
        }
    }
    /// Require continuous coverage for the full interval, including its left boundary.
    pub fn interval(&self, now: i64, dt: i64, pid: u32) -> Load {
        if !(1000..=8000).contains(&dt) || pid == 0 {
            return Load::Unknown;
        }
        let end = now - self.origin;
        let start = end - dt;
        let mut prev = end;
        let mut load = None;
        let mut id = None;
        let mut n = 0;
        for s in self.recent.iter().rev().filter(|s| s.at <= end) {
            let Some(g) = s.game.as_ref() else { return Load::Unknown };
            let key = (s.epoch, g.born, &g.adapter);
            if g.pid != pid
                || g.born == 0
                || s.gap
                || s.task != Task::Game
                || s.ac != Some(true)
                || prev - s.at > 2100
                || id.is_some_and(|i| i != key)
                || load.is_some_and(|l| l != s.load)
            {
                return Load::Unknown;
            }
            prev = s.at;
            load = Some(s.load);
            id = Some(key);
            n += 1;
            if prev <= start + 300 && n >= 2 {
                return s.load;
            }
        }
        Load::Unknown
    }
}
#[derive(Default, Clone, Debug)]
pub struct Tracker {
    pub impact: Impact,
    /// The program behind the current external load.
    pub program: Option<String>,
    last: usize,
    previous: Option<(Episode, Load, Option<bool>)>,
}
fn group(a: &mut Impact, load: Load) -> &mut Exposure {
    match load {
        Load::Clear => &mut a.alone,
        Load::Unknown => &mut a.unknown,
        _ => &mut a.competing,
    }
}
fn memory(a: &mut Impact, high: bool) -> &mut Exposure {
    if high {
        &mut a.vram_high
    } else {
        &mut a.vram_normal
    }
}
impl Tracker {
    pub fn low(&mut self, class: Load, n: f64) {
        let b = group(&mut self.impact, class);
        b.low_n += 1;
        b.low_sum += n;
    }
    #[allow(clippy::too_many_arguments)]
    pub fn window(
        &mut self,
        events: &[Hitch],
        load: Load,
        vram: Option<bool>,
        duration: u64,
        frames: u64,
        fps: Option<f64>,
        goal: f64,
    ) {
        let stats = &mut self.impact;
        let before = stats.competing.episodes;
        stats.gap_ms = 1500;
        let add = |x: &mut Exposure| {
            x.observed_ms += duration;
            x.frames += frames;
            if let Some(v) = fps {
                x.polls += 1;
                x.fps_sum += v;
                x.reached += u32::from(v >= goal * 0.97);
            }
        };
        add(group(stats, load));
        if let Some(high) = vram {
            add(memory(stats, high));
        }
        for h in &events[self.last.min(events.len())..] {
            if h.phase != Phase::Play {
                self.previous = None;
                continue;
            }
            let joined = self.previous.as_ref().is_some_and(|(e, _, _)| {
                e.segment == h.segment && h.offset_ms <= e.end_ms + 1500 && h.offset_ms >= e.start_ms
            });
            if !joined {
                group(stats, load).episodes += 1;
                if let Some(v) = vram {
                    memory(stats, v).episodes += 1;
                }
            }
            self.previous = Some((
                Episode {
                    segment: h.segment,
                    start_ms: h.offset_ms,
                    end_ms: h.offset_ms + h.span_us.div_ceil(1000) as i64,
                    ..Default::default()
                },
                load,
                vram,
            ));
        }
        self.last = events.len();
        if let Some(name) = self.program.as_ref().filter(|_| load.external()) {
            let i = stats.programs.iter().position(|p| p.name == *name).unwrap_or_else(|| {
                stats.programs.push(Program { name: name.clone(), ..Default::default() });
                stats.programs.len() - 1
            });
            stats.programs[i].observed_ms += duration;
            stats.programs[i].episodes += stats.competing.episodes - before;
        }
    }
    pub fn finish(&self, events: &[Hitch], omitted: u64) -> Impact {
        let mut a = self.impact.clone();
        a.partial = omitted != 0;
        a.gap_ms = 1500;
        for e in episodes(events, 1500).into_iter().filter(|e| e.phase == Phase::Play) {
            a.play += 1;
            a.high += u32::from(e.worst_us >= 100000);
            a.total_slow_us += e.slow_us;
            if a.longest.as_ref().is_none_or(|k| e.slow_us > k.slow_us) {
                a.longest = Some(e.clone());
            }
            if a.freeze.as_ref().is_none_or(|k| e.worst_us > k.worst_us) {
                a.freeze = Some(e);
            }
        }
        a
    }
    pub fn slow(&mut self, load: Load, vram: Option<bool>, us: u64) {
        group(&mut self.impact, load).slow_us += us;
        if let Some(v) = vram {
            memory(&mut self.impact, v).slow_us += us;
        }
    }
}
