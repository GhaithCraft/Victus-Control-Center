//! Scheduling and control recognition for the opt-in OMEN Gaming Hub bridge.
//! No dependency on the Windows power scheme or on the sensor helpers.
use super::omen_fans::{Fan, FAN_TIMEOUT_MS};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Check,
    Performance,
    Balanced,
}
impl Task {
    pub fn label(self) -> &'static str {
        match self {
            Self::Check => "Check",
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Eco,
    Balanced,
    Performance,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }
    pub fn target(t: Task) -> Option<Self> {
        match t {
            Task::Check => None,
            Task::Balanced => Some(Self::Balanced),
            Task::Performance => Some(Self::Performance),
        }
    }
}

// A splash screen, device navigation and the mode page may take most of
// the startup time. Start a separate bounded interval on the first readable
// mode. Later samples and window replacements must not restart either timer.
const LOAD_MS: u64 = 40_000;
const CONTROL_MS: u64 = 15_000;
pub const WORKER_TIMEOUT_MS: u64 = LOAD_MS + CONTROL_MS + FAN_TIMEOUT_MS + 7_000;
pub const PARENT_TIMEOUT_MS: i64 = WORKER_TIMEOUT_MS as i64 + 2_000;

#[derive(Default, Debug)]
pub struct HubDeadline {
    ready_ms: Option<u64>,
}
impl HubDeadline {
    pub fn limit_ms(&self) -> u64 {
        // Preserve the original 25 s minimum for a hub that was already open.
        self.ready_ms.map_or(LOAD_MS, |m| (m + CONTROL_MS).max(25_000))
    }

    pub fn open(&self, now: u64) -> bool {
        now < self.limit_ms()
    }

    pub fn first_read(&mut self, now: u64) -> bool {
        if self.ready_ms.is_some() || !self.open(now) {
            return false;
        }
        self.ready_ms = Some(now);
        true
    }
}

#[derive(Default, Debug)]
pub struct Schedule {
    want_performance: bool,
    // If the thermal stage fails, avoid leaving Manual at a fixed speed.
    // Once recovered, do not re-enter Performance until a game edge or Sync.
    fail_safe: bool,
    // Only the bridge creates this obligation. Never impose Balanced at idle by default.
    pub pending: bool,
    pub running: Option<Task>,
    pub verified: Option<Mode>,
    pub testing: bool,
    pub tested_performance: bool,
    attempts: u8,
    due: i64,
    known: bool,
    last_ac: Option<bool>,
}
impl Schedule {
    fn reset(&mut self) {
        self.attempts = 0;
        self.due = 0;
    }
    pub fn requested(&self) -> bool {
        self.want_performance
    }
    pub fn recovering(&self) -> bool {
        self.fail_safe
    }
    pub fn recover_fans(&mut self) {
        if self.want_performance && self.pending && self.running.is_none() && !self.testing {
            self.fail_safe = true;
            self.reset();
        }
    }
    /// None means an incomplete process enumeration, not a game exit.
    pub fn update(&mut self, enabled: bool, playing: Option<bool>, plugged: bool) {
        // A laptop may lock every mode but Eco while on battery. Allow a
        // pending restore to run again on AC even after both retries failed.
        if self.last_ac.replace(plugged) == Some(false) && plugged && self.pending && self.running.is_none() {
            self.reset();
        }
        if !enabled || !plugged || playing.is_some() {
            self.known = true;
        }
        if playing == Some(true) || !plugged {
            self.testing = false;
            self.tested_performance = false;
        }
        let next = enabled && plugged && playing.unwrap_or(self.want_performance);
        if next != self.want_performance {
            self.want_performance = next;
            self.fail_safe = false;
            self.verified = None;
            self.reset();
        }
    }
    pub fn test(&mut self) -> bool {
        if self.running.is_some() || self.pending || self.want_performance || self.testing {
            return false;
        }
        self.known = true;
        self.verified = None;
        self.testing = true;
        self.tested_performance = false;
        self.reset();
        true
    }
    pub fn retry(&mut self) {
        if self.running.is_none() {
            self.fail_safe = false;
            self.verified = None;
            self.reset();
        }
    }
    pub fn next(&self, now: i64) -> Option<Task> {
        if !self.known || self.running.is_some() || now < self.due {
            return None;
        }
        if (self.want_performance && !self.fail_safe) || self.testing && !self.tested_performance {
            if self.verified != Some(Mode::Performance) && self.attempts < 1 {
                return Some(Task::Performance);
            }
        } else if self.pending && self.attempts < 2 {
            return Some(Task::Balanced);
        }
        None
    }
    pub fn start(&mut self, t: Task) {
        self.running = Some(t);
        if t != Task::Check {
            self.attempts += 1;
        }
    }
    // The journal is flushed immediately before any Performance request and
    // cleared only on verified Balanced with Auto fans. Even a timed-out worker can leave it.
    pub fn finish(&mut self, now: i64, observed: Option<Mode>, journal: bool) {
        let Some(t) = self.running.take() else { return };
        self.pending = journal;
        if t == Task::Check {
            return;
        }
        self.verified = observed;
        if self.testing && t == Task::Performance {
            self.tested_performance = observed == Some(Mode::Performance) && journal;
            if !self.tested_performance {
                self.testing = false;
            }
            self.reset();
            self.due = now + 750;
        } else if self.testing && t == Task::Balanced {
            self.testing = false;
            self.tested_performance = false;
        }
        if t == Task::Balanced && self.pending && (!self.want_performance || self.fail_safe) {
            self.due = now + 15000;
        }
    }
    pub fn stop(&mut self) {
        self.testing = false;
        self.tested_performance = false;
        self.update(false, Some(false), false);
        self.reset();
    }
}

/// Exact English UI names from the Victus page, and normalized automation IDs.
/// "PERFORMANCE" is also a different navigation entry and is never actionable
/// until it has been associated with the other two tiles in the same row.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Role {
    Device,
    Page,
    Power,
    Thermal,
    Fan(Fan),
    Curve,
    Tile(Mode),
}
pub fn role(name: &str, id: &str) -> Option<Role> {
    let label = name.trim().to_ascii_lowercase();
    let cleaned = label
        .trim_end_matches(" selected")
        .trim_end_matches(", selected")
        .trim_end_matches(',')
        .trim();
    use super::omen_fans::Fan as Setting;
    use Mode::*;
    use Role::*;
    match cleaned {
        "victus laptop" | "victus notebook" | "victus by hp laptop" | "omen laptop" => Some(Device),
        "performance control" => Some(Page),
        "power mode" => Some(Power),
        "thermal control" => Some(Thermal),
        "max" | "max fan" => Some(Fan(Setting::Max)),
        "auto" | "auto fan" => Some(Fan(Setting::Auto)),
        "manual" | "manual fan" => Some(Fan(Setting::Manual)),
        "dynamic fan curve" => Some(Curve),
        "eco" | "eco mode" => Some(Tile(Eco)),
        "balanced" | "balanced mode" => Some(Tile(Balanced)),
        "performance" | "performance mode" => Some(Tile(Performance)),
        _ => match id.to_ascii_lowercase().as_str() {
            "performancecontrol" | "performancecontroltab" | "performancecontrolmenuitem" => Some(Page),
            "manualfanmode" | "fanmanual" | "thermalmanual" => Some(Fan(Setting::Manual)),
            "autofanmode" | "fanauto" | "thermalauto" => Some(Fan(Setting::Auto)),
            "maxfanmode" | "fanmax" | "thermalmax" => Some(Fan(Setting::Max)),
            // Gaming Hub 1101.2612 publishes this checkbox without a name.
            "dynamicfancurve"
            | "dynamicfancurvecheckbox"
            | "fancurvecheckbox"
            | "performancecontrolthermalfancurvecheckbox" => Some(Curve),
            "powermode" | "powermodetitle" => Some(Power),
            "balancedmode" | "balancedbutton" | "powermodebalanced" => Some(Tile(Balanced)),
            "performancemode" | "performancebutton" | "powermodeperformance" => Some(Tile(Performance)),
            "ecomode" | "ecobutton" | "powermodeeco" => Some(Tile(Eco)),
            _ => None,
        },
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub role: Role,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Node {
    pub fn cx(&self) -> i32 {
        self.x + self.w / 2
    }
    pub fn cy(&self) -> i32 {
        self.y + self.h / 2
    }
}
/// Pick a unique row in physical window coordinates. UI Automation may return
/// both a label and its surrounding button. Prefer the wider (button) element.
pub fn row(nodes: &[Node]) -> Option<[usize; 3]> {
    use Mode::*;
    use Role::*;
    if !nodes.iter().any(|n| matches!(n.role, Power | Thermal)) {
        return None;
    }
    let mut found: Option<[usize; 3]> = None;
    if nodes.len() > 160 {
        return None;
    }
    for (i, a) in nodes.iter().enumerate().filter(|(_, a)| a.role == Tile(Eco)) {
        for (j, b) in nodes.iter().enumerate().filter(|(_, b)| b.role == Tile(Balanced)) {
            let d = b.cx() - a.cx();
            if !(50..=1300).contains(&d) || (a.cy() - b.cy()).abs() > d / 6 {
                continue;
            }
            for (k, c) in nodes.iter().enumerate().filter(|(_, c)| c.role == Tile(Performance)) {
                if (c.cx() - b.cx() - d).abs() > d / 6 || (c.cy() - b.cy()).abs() > d / 6 || (c.cy() - a.cy()).abs() > d / 6
                {
                    continue;
                }
                if [a, b, c]
                    .iter()
                    .any(|n| n.w < 8 || n.h < 6 || n.w > d * 11 / 10 || n.h > d * 9 / 10)
                {
                    continue;
                }
                let ids = [i, j, k];
                if let Some(old) = found {
                    if (nodes[old[1]].cx() - b.cx()).abs() > d / 6 || (nodes[old[1]].cy() - b.cy()).abs() > d / 5 {
                        return None;
                    }
                    let score = |ids: [usize; 3]| ids.into_iter().map(|l| nodes[l].w).sum::<i32>();
                    if score(old) >= score(ids) {
                        continue;
                    }
                }
                found = Some(ids);
            }
        }
    }
    found
}
pub fn selection(states: [Option<bool>; 3]) -> Option<Mode> {
    let mut on = [Mode::Eco, Mode::Balanced, Mode::Performance]
        .into_iter()
        .zip(states)
        .filter_map(|(m, s)| (s == Some(true)).then_some(m));
    let m = on.next()?;
    on.next().is_none().then_some(m)
}

/// Every route is tried at most once per worker. A transport's success only
/// starts the observation timer. Only fresh, concordant readings count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A key press on the hidden desktop.
    Key,
    Invoke,
    Select,
    Toggle,
    Legacy,
    Window,
    Mouse,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    Confirm(Mode),
    Background,
    Unchanged,
    Reverted,
}
#[derive(Default, Debug)]
pub struct Probe {
    previous: Option<Mode>,
    first: Option<Mode>,
    saw_target: bool,
    readable_since: Option<u64>,
    pub sent: Option<(Route, u64)>,
    pub tried: Vec<Route>,
}
impl Probe {
    pub fn sent_via(&mut self, route: Route, ms: u64) {
        self.tried.push(route);
        self.sent = Some((route, ms));
        self.previous = None;
    }
    pub fn observe(&mut self, task: Task, current: Option<Mode>, uia_ready: bool, ms: u64, allow_mouse: bool) -> Step {
        let previous = std::mem::replace(&mut self.previous, current);
        let Some(m) = current else {
            self.readable_since = None;
            return Step::Wait;
        };
        let since = *self.readable_since.get_or_insert(ms);
        let stable = previous == Some(m);
        if task == Task::Check || Mode::target(task) == Some(m) {
            self.saw_target = true;
            return if stable { Step::Confirm(m) } else { Step::Wait };
        }
        if !stable {
            return Step::Wait;
        }
        // Do not fight a manual selection or an HP rule that changed the mode.
        if self.saw_target || *self.first.get_or_insert(m) != m {
            return Step::Reverted;
        }
        let Some((route, then)) = self.sent else {
            // OMEN paints the mode tiles before it publishes their radio buttons.
            if !uia_ready && ms.saturating_sub(since) < 2600 {
                return Step::Wait;
            }
            return Step::Background;
        };
        let elapsed = ms.saturating_sub(then);
        match route {
            Route::Mouse if elapsed >= 4500 => Step::Unchanged,
            Route::Mouse => Step::Wait,
            // A successful PostMessage can leave the original tile selected.
            // Re-scan for a newly published provider before considering a tap.
            Route::Window if elapsed >= 2000 && (uia_ready || allow_mouse) => Step::Background,
            Route::Window if elapsed >= 4500 => Step::Unchanged,
            Route::Window => Step::Wait,
            _ if elapsed >= 1750 => Step::Background,
            _ => Step::Wait,
        }
    }
}
/// Two different answers can occur during animation or with a stale provider.
/// A single available source is usable, but a disagreement is not a selection.
pub fn agree(state: Option<Mode>, visual: Option<Mode>) -> Option<Mode> {
    match (state, visual) {
        (Some(a), Some(b)) if a != b => None,
        _ => state.or(visual),
    }
}
pub fn after_restore(reason: &str) -> String {
    format!("Game settings unconfirmed. {reason} Balanced and Auto confirmed.")
}

/// Select the next HP control from a fresh snapshot. The global PERFORMANCE
/// shortcut is not a page tab. Once the power controls exist, stop navigating.
pub fn navigation(nodes: &[Node]) -> Option<usize> {
    if nodes.iter().any(|n| matches!(n.role, Role::Power | Role::Thermal)) {
        return None;
    }
    [Role::Page, Role::Device].into_iter().find_map(|role| {
        nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.role == role && n.w >= 10 && n.h >= 8)
            .min_by_key(|(_, n)| (n.cx(), std::cmp::Reverse(n.w)))
            .map(|(i, _)| i)
    })
}

/// A successful COM invocation only signals dispatch. Look for the next
/// control and allow one alternate route if the same page is still visible.
#[derive(Default, Debug)]
pub struct NavAttempt {
    pub mouse_sent: bool,
    pub control_tried: bool,
    last: Option<u64>,
    first_block: Option<u64>,
}

#[derive(PartialEq, Eq, Debug, Copy, Clone)]
pub enum NavAction {
    Wait,
    Mouse,
    Control,
}

impl NavAttempt {
    pub fn next(&self, now: u64, mouse_allowed: bool) -> NavAction {
        if self.last.is_some_and(|t| now.saturating_sub(t) < 3_000) {
            return NavAction::Wait;
        }
        if mouse_allowed
            && !self.mouse_sent
            && (self.control_tried || self.first_block.is_none_or(|t| now.saturating_sub(t) < 2500))
        {
            NavAction::Mouse
        } else if !self.control_tried {
            NavAction::Control
        } else {
            NavAction::Wait
        }
    }
    pub fn record(&mut self, method: NavAction, sent: bool, now: u64) {
        match method {
            NavAction::Wait => return,
            NavAction::Mouse if !sent => {
                self.first_block.get_or_insert(now);
                return;
            }
            NavAction::Mouse => self.mouse_sent = true,
            NavAction::Control => self.control_tried = true,
        }
        self.last = Some(now);
    }
}

/// The only roles that may receive desktop input. Coordinates must still be
/// matched against a fresh HP view and foreground hit-test on Windows.
pub fn can_click(allowed: bool, task: Task, role: Role, current: Option<Mode>) -> bool {
    let Some(goal) = Mode::target(task) else { return false };
    allowed
        && match role {
            Role::Device | Role::Page => current.is_none(),
            Role::Fan(Fan::Manual) | Role::Curve => task == Task::Performance && current == Some(goal),
            Role::Fan(Fan::Auto) => task == Task::Balanced && current == Some(goal),
            Role::Tile(m) => m == goal && current.is_some_and(|v| v != goal),
            _ => false,
        }
}

/// A busy desktop can delay the click. Keep the background controls available
/// after a short grace period. Never issue two desktop clicks on the same mode.
#[derive(Default)]
pub struct MouseWait {
    started: Option<u64>,
}
impl MouseWait {
    pub fn waiting(&mut self, now: u64) -> bool {
        now.saturating_sub(*self.started.get_or_insert(now)) < 2500
    }
}
