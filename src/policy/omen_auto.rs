//! Decides from a game's readings whether OMEN Performance is worth its heat. Balanced caps
//! the GPU's power lower. Performance helps only a GPU that sits at that cap below the FPS
//! goal, so it starts there and is compared with the play just before it. It stays only for
//! more frames without more hitches or CPU throttling: the GPU's extra heat shares the CPU's
//! cooling. It ends when the game would fit in Balanced. Counts are readings of play, about
//! one every five seconds.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Two minutes, before switching on and for heat.
const SHORT: usize = 24;
/// Five minutes in Performance before judging what it gave.
const TRIAL: usize = 60;
/// Ten minutes that Balanced would have covered, and the wait before another start.
const LONG: usize = 120;
/// Each switch opens OMEN for about 25 seconds.
const STARTS: u32 = 2;
/// What the GPU must draw beyond its Balanced ceiling, W.
const GAIN: f64 = 4.;
/// The least rise in FPS and GPU clock worth the heat.
const FASTER: f64 = 1.03;
/// Average °C (GPU, CPU) to start from, and to stay under.
const COOL: (f64, f64) = (78., 85.);
const HOT: (f64, f64) = (83., 90.);
/// A game where it did not help is measured again after a week.
const RETRY_S: i64 = 7 * 86_400;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub usage: f64,
    pub watts: f64,
    /// The GPU reports its power limit. None: HWiNFO does not show it.
    pub limited: Option<bool>,
    pub gpu: f64,
    pub cpu: f64,
    pub fps: f64,
    /// Effective GPU clock, MHz.
    pub clock: Option<f64>,
    /// The CPU throttled.
    pub throttle: bool,
    /// Hitches since the reading before.
    pub hitches: u64,
}

/// Play in Balanced that a trial of Performance is compared with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Base {
    /// Readings; 0: nothing to compare with.
    pub n: usize,
    pub watts: f64,
    pub fps: f64,
    /// 0: unknown.
    pub clock: f64,
    pub throttled: usize,
    pub hitches: u64,
}
impl Base {
    fn of<'a>(v: impl Iterator<Item = &'a Reading> + Clone) -> Self {
        Self {
            n: v.clone().count(),
            watts: mean(v.clone().map(|r| r.watts)),
            fps: mean(v.clone().map(|r| r.fps)),
            clock: mean(v.clone().filter_map(|r| r.clock)),
            throttled: v.clone().filter(|r| r.throttle).count(),
            hitches: v.map(|r| r.hitches).sum(),
        }
    }
    /// What this play would show over `n` readings.
    fn expect(&self, count: f64, n: usize) -> f64 {
        count * n as f64 / self.n.max(1) as f64
    }
}

/// What a game's earlier sessions showed, at one FPS goal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Memory {
    pub helps: bool,
    pub goal: u32,
    pub base: Base,
    /// Unix seconds.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Why {
    #[default]
    Measuring,
    Remembered,
    Limited,
    Helps,
    Light,
    NoGain,
    Hot,
    Throttled,
    Rough,
    Blocked,
    Blind,
}
impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Self::Measuring => "Balanced is enough so far",
            Self::Remembered => "Performance helped in the last session",
            Self::Limited => "The GPU is at its power limit",
            Self::Helps => "Performance is faster and as smooth",
            Self::Light => "Balanced is enough now",
            Self::NoGain => "Performance did not raise the frame rate",
            Self::Throttled => "Performance made the CPU throttle",
            Self::Rough => "Performance brought more hitches",
            Self::Hot => "Performance ran too hot",
            Self::Blind => "No readings, so back to Balanced",
            Self::Blocked => "Performance did not help in this game before",
        }
    }
}

#[derive(Debug, Default)]
pub struct Need {
    game: String,
    goal: u32,
    on: bool,
    blocked: bool,
    judged: bool,
    /// The comparison comes from an earlier session, where the scenes and FPS differed.
    remembered: bool,
    base: Base,
    starts: u32,
    wait: usize,
    why: Why,
    window: VecDeque<Reading>,
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (n, sum) = v.fold((0, 0.), |(n, s), x| (n + 1, s + x));
    sum / f64::from(n.max(1))
}

impl Need {
    pub fn on(&self) -> bool {
        self.on
    }
    pub fn why(&self) -> Why {
        self.why
    }
    pub fn game(&self) -> &str {
        &self.game
    }
    /// A game started. What helped it before starts with it, during its loading screen.
    pub fn begin(&mut self, game: &str, goal: u32, memory: Option<Memory>, now_s: i64) {
        *self = Self { game: game.into(), goal, ..Default::default() };
        let Some(m) = memory.filter(|m| m.goal == goal) else { return };
        if m.helps && m.base.n > 0 {
            self.on = true;
            self.remembered = true;
            self.base = m.base;
            self.starts = 1;
            self.why = Why::Remembered;
        } else if !m.helps && (0..RETRY_S).contains(&(now_s - m.at)) {
            self.blocked = true;
            self.why = Why::Blocked;
        }
    }
    /// What to keep for the next session. None: nothing learned, measure again.
    pub fn memory(&self, now_s: i64) -> Option<Memory> {
        let helps = self.on && self.judged;
        (helps || matches!(self.why, Why::NoGain | Why::Hot | Why::Throttled | Why::Rough)).then_some(Memory {
            helps,
            goal: self.goal,
            base: self.base,
            at: now_s,
        })
    }
    fn last(&self, n: usize) -> Option<std::iter::Skip<std::collections::vec_deque::Iter<'_, Reading>>> {
        (self.window.len() >= n).then(|| self.window.iter().skip(self.window.len() - n))
    }
    /// The readings stopped, so nothing watches the heat. What was learned stays.
    pub fn lose(&mut self) {
        if self.on {
            self.reject(Why::Blind);
        }
    }
    /// Ends Performance for this session and keeps the game in Balanced for a week.
    fn reject(&mut self, why: Why) -> bool {
        self.blocked = true;
        self.set(false, why)
    }
    fn set(&mut self, on: bool, why: Why) -> bool {
        self.on = on;
        self.why = why;
        self.judged = false;
        self.starts += u32::from(on);
        self.wait = if on { 0 } else { LONG };
        self.window.clear();
        true
    }
    /// One reading of play. `performance` is the confirmed mode, None while it is unknown or
    /// changing. Returns whether the answer or what is known about the game changed.
    pub fn add(&mut self, r: Reading, performance: Option<bool>) -> bool {
        if performance != Some(self.on) {
            self.window.clear();
            return false;
        }
        if ![r.usage, r.watts, r.gpu, r.cpu, r.fps].iter().all(|v| v.is_finite() && *v > 0.) {
            return false;
        }
        self.window.push_back(r);
        if self.window.len() > LONG {
            self.window.pop_front();
        }
        self.wait = self.wait.saturating_sub(1);
        let Some(recent) = self.last(SHORT) else { return false };
        let (gpu, cpu) = (mean(recent.clone().map(|r| r.gpu)), mean(recent.clone().map(|r| r.cpu)));
        if !self.on {
            if self.blocked || self.wait > 0 || self.starts >= STARTS || gpu > COOL.0 || cpu > COOL.1 {
                return false;
            }
            // A few frames short are not worth a switch.
            let goal = f64::from(self.goal) * 0.95;
            let held = |r: &&Reading| r.usage >= 90. && r.limited != Some(false) && r.fps < goal;
            if recent.filter(held).count() * 2 < SHORT {
                return false;
            }
            self.base = Base::of(self.window.iter().filter(held));
            self.remembered = false;
            return self.set(true, Why::Limited);
        }
        if gpu > HOT.0 || cpu > HOT.1 {
            return self.reject(Why::Hot);
        }
        if let Some(trial) = self.last(TRIAL) {
            let goal = f64::from(self.goal) * 0.97;
            // Menus and loading say nothing: the GPU works at full load or the goal is met.
            let play = trial.filter(|r| r.usage >= 90. || r.fps >= goal);
            let now = Base::of(play.clone());
            if now.n * 2 >= TRIAL {
                let throttled = self.base.expect(self.base.throttled as f64, now.n);
                if now.throttled >= 3 && now.throttled as f64 > 2. * throttled {
                    return self.reject(Why::Throttled);
                }
                // Hitches come in clusters, so a few more are no evidence.
                let hitches = self.base.expect(self.base.hitches as f64, now.n);
                if now.hitches as f64 > 1.5 * hitches + 5. {
                    return self.reject(Why::Rough);
                }
                if !self.judged {
                    // Easier now than when it was needed: a remembered start, or a lighter scene.
                    if play.clone().filter(|r| r.watts > self.base.watts).count() * 10 < now.n
                        && play.clone().filter(|r| r.fps >= goal).count() * 2 >= now.n
                    {
                        return self.set(false, Why::Light);
                    }
                    let reached = play.filter(|r| r.fps >= goal).count() * 2 >= now.n;
                    let clock = now.clock <= 0. || self.base.clock <= 0. || now.clock >= self.base.clock * FASTER;
                    let fps = self.remembered || now.fps >= self.base.fps * FASTER;
                    if !reached && !(now.watts >= self.base.watts + GAIN && clock && fps) {
                        return self.reject(Why::NoGain);
                    }
                    self.judged = true;
                    self.why = Why::Helps;
                    return true;
                }
            }
        }
        if let Some(long) = self.last(LONG) {
            if long.filter(|r| r.watts > self.base.watts).count() * 10 < LONG {
                return self.set(false, Why::Light);
            }
        }
        false
    }
}
