//! Switching without mouse clicks. OMEN runs on a hidden desktop for the few
//! seconds it takes, gets real key presses there and is closed again.
use super::{
    automation::{Automation, Tree},
    hidden::Hidden,
    journal, worker, Hub,
};
use crate::{
    logf,
    policy::{
        omen::{self, Mode, Probe, Route, Step, Task},
        omen_fans::{self, Anchor, Decision, FanProbe, Group, Reading},
    },
    win::power::on_ac,
};
use std::time::{Duration, Instant};

pub(super) const WINDOW: i32 = 37;
pub(super) const CONTROLS: i32 = 38;
// Two openings and one switch fit in WORKER_TIMEOUT_MS.
const OPEN_MS: u64 = 22_000;
/// One reading takes a second or more while OMEN is still starting.
const SWITCH_MS: u64 = 26_000;

struct State {
    tree: Tree,
    row: [usize; 3],
    mode: Mode,
    group: Option<Group>,
    fans: Reading,
}

impl State {
    fn read(hub: &Hub, provider: &Automation) -> Option<Self> {
        let tree = provider.tree(hub)?;
        let row = omen::row(&tree.nodes)?;
        let mode = provider.quiet_selected(hub, &tree, row)?;
        let anchor = Anchor::from_row(&tree.nodes, row);
        let group = Group::find(anchor, &tree.nodes);
        let fans = provider.read_fans(hub, &tree, group, group.and_then(|g| g.curve)).ok()?;
        hub.quiet_ready().then_some(Self {
            tree,
            row,
            mode,
            group,
            fans,
        })
    }
}

/// Open Performance Control and return its window once the controls are
/// readable. OMEN shows a startup window first, then replaces it.
fn open(provider: &Automation) -> Result<(Hidden, Hub), i32> {
    let hidden = Hidden::open().ok_or_else(|| {
        logf!("OMEN: hidden desktop unavailable. {}", std::io::Error::last_os_error());
        WINDOW
    })?;
    let start = Instant::now();
    let ms = || start.elapsed().as_millis() as u64;
    let (mut top, mut seen) = (std::ptr::null_mut(), 0);
    while ms() < OPEN_MS {
        std::thread::sleep(Duration::from_millis(250));
        let Some(hub) = Hub::find() else { continue };
        if hub.top != top {
            (top, seen) = (hub.top, ms());
        }
        if ms() >= seen + 1000 && hub.quiet_ready() && State::read(&hub, provider).is_some() {
            logf!("OMEN: Performance Control ready unseen after {} ms.", ms());
            return Ok((hidden, hub));
        }
    }
    Err(CONTROLS)
}

/// OMEN allows one instance, so the hidden one needs the user's window closed.
fn close_open_window() -> Result<(), i32> {
    let Some(hub) = Hub::find() else { return Ok(()) };
    logf!("OMEN: closing its window to continue in the background.");
    hub.close();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if !hub.valid() && Hub::find().is_none() {
            // Its process ends shortly after the window.
            std::thread::sleep(Duration::from_millis(1000));
            return Ok(());
        }
    }
    Err(WINDOW)
}

pub(super) fn run(task: Task) -> Result<(Mode, Option<Route>), i32> {
    if task == Task::Performance && !on_ac() {
        return Err(worker::AC);
    }
    close_open_window()?;
    let provider = Automation::open().ok_or(CONTROLS)?;
    let (hidden, hub) = open(&provider)?;
    let Some(goal) = Mode::target(task) else {
        return Ok((State::read(&hub, &provider).ok_or(CONTROLS)?.mode, None));
    };
    let route = switch(&provider, &hub, task)?;
    drop(hidden);
    if route.is_some() {
        confirm(&provider, task, goal)?;
    }
    if task == Task::Performance {
        // Same return contract as a manually tested, preselected mode.
        worker::mark()?;
    } else if journal().try_exists().map_err(|_| worker::DISK)? {
        std::fs::remove_file(journal()).map_err(|_| worker::DISK)?;
    }
    Ok((goal, route))
}

/// The page that was pressed can show a mode that HP never applied. A new
/// OMEN loads the mode HP stored, so only that one counts as proof.
fn confirm(provider: &Automation, task: Task, goal: Mode) -> Result<(), i32> {
    let (_hidden, hub) = open(provider)?;
    let mut last = None;
    let mut same = 0;
    for _ in 0..8 {
        last = State::read(&hub, provider).map(|s| (s.mode, s.fans));
        let good = last.is_some_and(|(mode, fans)| {
            mode == goal && omen_fans::decide(task, Some(mode), fans) == Decision::Done
        });
        same = if good { same + 1 } else { 0 };
        if same == 2 {
            logf!("OMEN: {} confirmed in a new OMEN window.", task.label());
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    logf!("OMEN: HP did not keep {}. A new window shows {last:?}.", task.label());
    Err(CONTROLS)
}

/// Returns the route when anything was pressed.
fn switch(provider: &Automation, hub: &Hub, task: Task) -> Result<Option<Route>, i32> {
    let start = Instant::now();
    let ms = || start.elapsed().as_millis() as u64;
    let mut last = None;
    let mut mode = Probe::default();
    let mut thermal = FanProbe::new(task);
    let mut confirmed = false;
    let mut pressed = None;
    // Written before the first press toward Performance.
    let arm = || {
        if task != Task::Performance {
            Ok(())
        } else if !on_ac() {
            Err(worker::AC)
        } else {
            worker::mark()
        }
    };
    while ms() < SWITCH_MS {
        std::thread::sleep(Duration::from_millis(500));
        if !hub.quiet_ready() {
            return Err(WINDOW);
        }
        let state = State::read(hub, provider);
        last = state.as_ref().map(|s| (s.mode, s.fans));
        let Some(state) = state else {
            // Controls can briefly disappear while HP repaints.
            mode.observe(task, None, false, ms(), false);
            thermal.reset_read();
            continue;
        };
        if task == Task::Performance && !on_ac() {
            return Err(worker::AC);
        }
        if !confirmed {
            match mode.observe(task, Some(state.mode), true, ms(), false) {
                Step::Wait => continue,
                Step::Confirm(_) => confirmed = true,
                Step::Background if mode.sent.is_none() => {
                    // Never start Performance on a provider with no readable
                    // thermal selector. Still allow a pending Balanced restore.
                    if task == Task::Performance && state.fans.fan.is_none() {
                        return Err(CONTROLS);
                    }
                    let i = state.row[if task == Task::Performance { 2 } else { 1 }];
                    provider.press_off(hub, &state.tree, i, arm)?;
                    pressed = Some(Route::Key);
                    mode.sent_via(Route::Key, ms());
                    continue;
                }
                _ => return Err(CONTROLS),
            }
        }
        match thermal.observe(Some(state.mode), Some(state.fans), ms()) {
            Decision::Wait => continue,
            Decision::Reverted => return Err(CONTROLS),
            Decision::Press(action) => {
                let i = state.group.and_then(|g| g.target(action)).ok_or(CONTROLS)?;
                provider.press_off(hub, &state.tree, i, arm)?;
                pressed = Some(Route::Key);
                thermal.sent(action);
            }
            Decision::Done => return Ok(pressed),
        }
    }
    logf!("OMEN: no confirmation in time. Last reading {last:?}, mode confirmed={confirmed}, thermal={thermal:?}.");
    Err(CONTROLS)
}

/// True when the power modes can already be read, so no page change is needed.
pub(super) fn on_page(hub: &Hub) -> bool {
    Automation::open().is_some_and(|p| State::read(hub, &p).is_some())
}
