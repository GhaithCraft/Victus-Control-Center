//! The automatic, provider-only path. Pin the first authenticated HP window.
//! No activation, navigation, capture, pointer input or window messages.
use super::{
    automation::{Automation, Tree},
    journal, worker, Hub,
};
use crate::{
    logf,
    policy::{
        omen::{self, Mode, Probe, Route, Step, Task},
        omen_fans::{self, Anchor, Decision, FanProbe, Group, Reading, FAN_TIMEOUT_MS},
    },
    win::power::on_ac,
};
use std::time::{Duration, Instant};

pub(super) const WINDOW: i32 = 37;
pub(super) const CONTROLS: i32 = 38;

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

/// A command is never proof of success. Wait for two fresh mode reads and
/// separately confirm both the power mode and thermal settings before release.
pub(super) fn run(task: Task) -> Result<(Mode, Option<Route>), i32> {
    let goal = Mode::target(task).ok_or(CONTROLS)?;
    let hub = Hub::find().filter(Hub::quiet_ready).ok_or(WINDOW)?;
    let provider = Automation::open().ok_or(CONTROLS)?;
    let start = Instant::now();
    let ms = || start.elapsed().as_millis() as u64;
    let mut mode = Probe::default();
    let mut thermal = FanProbe::new(task);
    let mut confirmed = false;
    let mut armed = false;
    logf!("OMEN: {} via the existing window's UI Automation provider.", task.label());
    while ms() < FAN_TIMEOUT_MS {
        std::thread::sleep(Duration::from_millis(500));
        if !hub.quiet_ready() {
            return Err(WINDOW);
        }
        let Some(state) = State::read(&hub, &provider) else {
            // Controls can briefly disappear while HP repaints after a request.
            if !armed && mode.sent.is_none() && !confirmed {
                return Err(CONTROLS);
            }
            mode.observe(task, None, false, ms(), false);
            thermal.reset_read();
            continue;
        };
        if task == Task::Performance && !on_ac() {
            return Err(worker::AC);
        }
        if ms() >= FAN_TIMEOUT_MS {
            break;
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
                    let route = provider.quiet_select(&hub, &state.tree, i, goal)?;
                    armed = task == Task::Performance;
                    mode.sent_via(route, ms());
                    continue;
                }
                // Never escalate an unanswered request to a second method.
                _ => return Err(CONTROLS),
            }
        }
        match thermal.observe(Some(state.mode), Some(state.fans), ms()) {
            Decision::Wait => continue,
            Decision::Reverted => return Err(CONTROLS),
            Decision::Press(action) => {
                let fresh = State::read(&hub, &provider).ok_or(CONTROLS)?;
                if fresh.mode != goal
                    || fresh.fans != state.fans
                    || omen_fans::decide(task, Some(fresh.mode), fresh.fans) != Decision::Press(action)
                    || ms() >= FAN_TIMEOUT_MS
                {
                    return Err(CONTROLS);
                }
                let i = fresh.group.and_then(|g| g.target(action)).ok_or(CONTROLS)?;
                if task == Task::Performance && !armed {
                    worker::mark()?;
                    armed = true;
                }
                if !hub.quiet_ready() || provider.set_fan(&hub, &fresh.tree, i, action) != Some(true) {
                    return Err(CONTROLS);
                }
                thermal.sent(action);
            }
            Decision::Done => {
                if !hub.quiet_ready() {
                    return Err(WINDOW);
                }
                if task == Task::Performance && !armed {
                    // Same return contract as a manually tested, preselected mode.
                    worker::mark()?;
                } else if task == Task::Balanced && journal().try_exists().map_err(|_| worker::DISK)? {
                    std::fs::remove_file(journal()).map_err(|_| worker::DISK)?;
                }
                return Ok((goal, mode.sent.map(|(route, _)| route)));
            }
        }
    }
    Err(CONTROLS)
}
