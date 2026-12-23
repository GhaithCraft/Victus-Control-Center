//! Single owner for optional workload changes. Windows adapters are responsible
//! for verification and durable recovery. No hardware operations in this module.
use super::{Load, Mode, Options, Priority, Snapshot, Task};
use crate::policy::auto_profile::AutoProfileSession;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Decision {
    pub at: i64,
    pub epoch: u64,
    pub task: Task,
    pub load: Load,
    pub old: u32,
    pub proposed: u32,
    pub requested: u32,
    pub verified: Option<u32>,
    pub reason: String,
    pub outcome: String,
    pub fps_change: Option<u32>,
    pub fps_outcome: String,
    pub source_age_ms: Option<i64>,
    pub measured_fps: Option<f64>,
    pub cpu_c: Option<f64>,
    pub predicted_c: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum FpsAction {
    #[default]
    Keep,
    Reduce(u32),
    Return,
}
pub const BACKGROUND_DELAY_MS: i64 = 5 * 60 * 1000;
pub const BACKGROUND_FPS: u32 = 30;
const RENDER_FPS: u32 = 60;

fn away_from_game(game_pid: u32, front: Option<u32>) -> bool {
    game_pid != 0 && front.is_some_and(|pid| pid != 0 && pid != game_pid)
}

/// Two known desktop processes are equivalent for the game's focus. Losing
/// the foreground identity, or switching to/from the game, is a real boundary.
pub fn same_game_focus(game_pid: u32, before: Option<u32>, after: Option<u32>) -> bool {
    before == after || (away_from_game(game_pid, before) && away_from_game(game_pid, after))
}

#[derive(Default, Clone, Debug)]
pub struct Owner {
    pub epoch: u64,
    pub away_since: Option<i64>,
    pub active: Option<u32>,
    pub refused: bool,
    pub since_render: Option<i64>,
    pub pause_until: i64,
}
impl Owner {
    pub fn reset(&mut self, epoch: u64) {
        self.epoch = epoch;
        self.away_since = None;
        self.since_render = None;
        self.refused = false;
    }
    /// Foreground notifications can cancel or restore, never apply a new cap.
    /// A short return between adjacent samples must restart the full delay.
    pub fn foreground(&mut self, now: i64, game_pid: u32, event_pid: Option<u32>, front: Option<u32>) -> FpsAction {
        // A queued event may describe a brief return already over by the time
        // the window thread runs. Both the event and live focus must agree.
        let away = away_from_game(game_pid, front) && event_pid != Some(game_pid);
        let playing = game_pid != 0 && front == Some(game_pid) && event_pid.is_none_or(|p| p == game_pid);
        if !away {
            self.away_since = None;
        }
        if !playing {
            self.since_render = None;
        }
        if now >= self.pause_until
            && ((self.active == Some(BACKGROUND_FPS) && !away) || (self.active == Some(RENDER_FPS) && !playing))
        {
            FpsAction::Return
        } else {
            FpsAction::Keep
        }
    }
    pub fn background_remaining_secs(&self, now: i64) -> Option<u32> {
        if self.active.is_some() || self.refused || self.pause_until > 0 {
            return None;
        }
        let elapsed = now.saturating_sub(self.away_since?).clamp(0, BACKGROUND_DELAY_MS);
        Some(((BACKGROUND_DELAY_MS - elapsed + 999) / 1000) as u32)
    }
    pub fn decide(&mut self, now: i64, s: &Snapshot, options: Options, goal: u32, confirmed: bool) -> FpsAction {
        // Retry an interrupted restore before considering any new override.
        if self.pause_until > 0 {
            return if now < self.pause_until {
                FpsAction::Keep
            } else {
                FpsAction::Return
            };
        }
        let ok = s.epoch == self.epoch
            && s.fresh(now)
            && s.ac == Some(true)
            && confirmed
            && options.managed()
            && s.game.as_ref().is_some_and(|p| p.born != 0 && p.pid != 0)
            && !self.refused;
        let background = ok && options.background_limit && s.task == Task::Away && goal > BACKGROUND_FPS;
        let render = ok
            && options.priority == Priority::Render
            && s.task == Task::Game
            && (s.marked || (s.renderer.is_some() && s.load.external()))
            && goal > RENDER_FPS;
        if !background {
            self.away_since = None;
        }
        if !render {
            self.since_render = None;
        }
        let desired = if background {
            let since = *self.away_since.get_or_insert(now);
            (now.saturating_sub(since) >= BACKGROUND_DELAY_MS).then_some(BACKGROUND_FPS)
        } else if render {
            let since = *self.since_render.get_or_insert(now);
            (now - since >= 5000).then_some(RENDER_FPS)
        } else {
            None
        };
        match (self.active, desired) {
            (Some(a), Some(b)) if a == b => FpsAction::Keep,
            (Some(_), _) => FpsAction::Return,
            (None, Some(n)) => FpsAction::Reduce(n),
            _ => FpsAction::Keep,
        }
    }
}
/// Per-setting compare before restore. Interrupted writes can leave a mixture
/// of the old and new targets. Never overwrite an unrelated third value.
pub fn restore_owned(s: &AutoProfileSession, now: [u32; 5], prior: Option<[u32; 5]>) -> ([u32; 5], bool) {
    let mut want = now;
    let mut changed = false;
    for i in 0..(s.count as usize).min(5) {
        if now[i] == s.target[i] || prior.is_some_and(|old| now[i] == old[i]) {
            want[i] = s.restore[i];
        } else if now[i] != s.restore[i] {
            changed = true;
        }
    }
    (want, changed)
}
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capability {
    pub resource: String,
    pub source: String,
    pub state: String,
    pub requested: String,
    pub observed: String,
    pub verified: bool,
    pub error: String,
    pub age_ms: Option<i64>,
    pub restorable: bool,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    #[default]
    Observe,
    Managed,
    Legacy,
    Safe,
    Priority,
    Background,
    Mark,
    Privacy,
    Export,
    Recheck,
    Overview,
    Device,
    Analysis,
    Diagnostics,
    Preview,
    Work,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Observe => "Observe",
            Self::Managed => "Smart control",
            Self::Safe => "Safe mode",
            Self::Legacy => "V14 mode",
        }
    }
}
impl Priority {
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Game,
            Self::Game => Self::Render,
            Self::Render => Self::Both,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "Keep both running",
            Self::Game => "Prefer the game",
            Self::Render => "Prefer the render",
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Panel {
    pub options: Options,
    pub tab: u8,
    pub marked: bool,
    pub note: String,
    pub latest: Snapshot,
    pub age: Option<i64>,
    pub stale: bool,
    pub summary: Option<super::Study>,
    pub decision: Option<Decision>,
    pub capabilities: Vec<Capability>,
    pub elapsed: u64,
    pub preview: bool,
    pub export_counts: [usize; 3],
    pub readonly: bool,
    pub label: String,
    pub active: Option<u32>,
    pub background_remaining_secs: Option<u32>,
    pub setup: String,
    pub work_history: Vec<Job>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub task: Task,
    pub seconds: u64,
    pub samples: u64,
    pub peak_cpu: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Record {
    pub version: u32,
    pub capabilities: Vec<Capability>,
    pub start_unix: i64,
    pub game: String,
    pub summary: Option<super::Study>,
    pub events: Vec<super::Episode>,
    pub decisions: Vec<Decision>,
    pub windows: Vec<Snapshot>,
    pub dropped: u32,
    pub markers: Vec<(i64, bool)>,
    pub jobs: Vec<Job>,
}
impl Record {
    /// Rebuild a shareable copy. No free-form strings from local files are
    /// included in the anonymous export, even when the log was edited manually.
    pub fn sanitize(&mut self, names: bool) {
        self.start_unix = 0;
        self.capabilities.clear();
        if !names {
            self.game.clear();
        }
        for s in &mut self.windows {
            s.front = None;
            for p in [&mut s.game, &mut s.cpu, &mut s.gpu, &mut s.renderer]
                .into_iter()
                .flatten()
            {
                let label = if names { p.name.clone() } else { String::new() };
                p.hide();
                p.name = label;
            }
        }
        for d in &mut self.decisions {
            if !REASONS.contains(&d.fps_outcome.as_str()) {
                d.fps_outcome.clear();
            }
            if !matches!(
                d.outcome.as_str(),
                "Held" | "Verified" | "Conflict" | "Verification failed" | "Pending"
            ) {
                d.outcome.clear();
            }
            if !REASONS.contains(&d.reason.as_str()) {
                d.reason.clear();
            }
        }
    }
}
pub const REASONS: &[&str] = &[
    "Goal met",
    "GPU busy",
    "Checking CPU demand",
    "Waiting for stable play",
    "Forecast heat risk",
    "Restore trial baseline",
    "Thermal or trial rollback",
    "External workload",
    "Insufficient data",
    "Waiting for thermal clearance",
    "Trial interrupted",
    "Checking baseline again",
    "Testing lower cap",
    "Comparison recorded",
    "Workload changed",
    "Test a 100 MHz saving",
    "Measured CPU demand",
    "Collecting evidence",
    "Heat protection",
    "Manual FPS change kept",
    "Temporary FPS limit verified",
    "FPS recovery pending",
    "Temporary limit restored",
    "No verified limit change",
];
/// Compare at the write boundary, then verify all keys. Roll back only keys
/// still holding values this transaction attempted to write.
pub fn apply_if_owned(
    store: &mut dyn crate::policy::auto_profile::ProfileStore,
    count: usize,
    expected: [u32; 5],
    target: [u32; 5],
) -> Result<(), String> {
    if !matches!(count, 3 | 5)
        || target[0] > 10000
        || target[1] > 10000
        || target[2] > 6
        || (count == 5 && (target[3] > 100 || target[4] > 100))
    {
        return Err("invalid CPU policy".into());
    }
    let mut progress = expected;
    let mut attempted = [false; 5];
    let result = (|| {
        for i in 0..count {
            if target[i] == expected[i] {
                continue;
            }
            if store.read_profile(count)? != progress {
                return Err("external CPU change kept".to_string());
            }
            attempted[i] = true;
            store.write_profile(i, target[i])?;
            progress[i] = target[i];
        }
        if store.read_profile(count)? != target {
            return Err("CPU readback mismatch".into());
        }
        if attempted.contains(&true) {
            store.activate()?;
        }
        if store.read_profile(count)? != target {
            return Err("CPU verification failed".into());
        }
        Ok(())
    })();
    if result.is_err() {
        let mut revert = false;
        for i in (0..count).rev() {
            if attempted[i]
                && store.read_profile(count).is_ok_and(|v| v[i] == target[i])
                && store.write_profile(i, expected[i]).is_ok()
            {
                revert = true;
            }
        }
        if revert {
            let _ = store.activate();
        }
        if !store.read_profile(count).is_ok_and(|v| v == expected) {
            return Err("CPU recovery pending or external changes kept".into());
        }
    }
    result
}
