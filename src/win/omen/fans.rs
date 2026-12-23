//! Run after the power readback but before the return journal is cleared.
//! Re-read power and thermal settings together. Keep all UIA objects scoped
//! to the verified HP window for this sample. Never edit a curve point.
use super::{
    automation::{Automation, Tree},
    hub::{Block, Mouse},
    Hub,
};
use crate::{
    logf,
    policy::{
        omen::{self, Mode, MouseWait, Route, Task},
        omen_fan_pixels::Panel,
        omen_fans::{self, Action, Anchor, Decision, FanProbe, Group, Reading, FAN_TIMEOUT_MS},
    },
    win::power::on_ac,
};
use std::time::{Duration, Instant};

pub const UNREADABLE: i32 = 40;
pub const UNCHECKED: i32 = 41;
pub const NOT_AUTO: i32 = 42;
pub const LOST_POWER: i32 = 43;
pub const BLOCKED: i32 = 44;
pub const MANUAL_FAILED: i32 = 45;
pub const NO_AC: i32 = 46;

pub fn error(code: i32) -> Option<&'static str> {
    Some(match code {
        UNREADABLE => "Fan setting unreadable. Keep Performance Control visible and retry.",
        UNCHECKED => "Dynamic fan curve not confirmed. Check the box in OMEN and retry.",
        NOT_AUTO => "Automatic fans not confirmed. Check Auto in OMEN and retry.",
        LOST_POWER => "Power mode changed during the fan check. Review OMEN rules.",
        BLOCKED => "Fan control unavailable. Allow mouse clicks in OMEN and keep the window clear.",
        MANUAL_FAILED => "Manual fan mode not confirmed. Check Thermal Control in OMEN.",
        NO_AC => "Charger disconnected during fan setup.",
        _ => return None,
    })
}

struct Frame {
    power: Mode,
    reading: Reading,
    tree: Option<Tree>,
    group: Option<Group>,
    check: Option<usize>,
    panel: Option<Panel>,
}

impl Frame {
    fn get(h: &Hub, u: Option<&Automation>, task: Task) -> Option<Self> {
        if !h.stable() {
            return None;
        }
        let tree = u.and_then(|a| a.tree(h));
        let nodes = tree.as_ref().map_or(&[][..], |t| t.nodes.as_slice());
        let pair = u.zip(tree.as_ref());
        let row = omen::row(nodes);
        let anchor = row.map(|r| Anchor::from_row(nodes, r));
        let state = pair.zip(row).and_then(|((a, t), r)| a.selected(h, t, r));
        let capture = |surface: bool| {
            h.capture(surface, |px| {
                let tiles = px.find();
                let base = tiles.map(|v| Anchor {
                    x: v.centers[1].0,
                    y: v.centers[1].1,
                    step: v.step,
                });
                let mut panel = base.or(anchor).and_then(|a| px.fans(a));
                // Balanced restores the selector only. The stored Manual
                // checkbox may be hidden, disabled or indeterminate.
                if task == Task::Balanced {
                    if let Some(p) = &mut panel {
                        p.read.curve = None
                    }
                }
                Some((tiles.map(|t| t.mode), base, panel))
            })
        };
        let (mut picture, mut layout, mut panel) = capture(false).unwrap_or_default();
        if panel.is_none()
            || task == Task::Performance
                && panel.is_some_and(|p| p.read.fan == Some(omen_fans::Fan::Manual) && p.read.curve.is_none())
            || (picture.is_none() && state.is_none())
        {
            if let Some((second, b, p)) = capture(true) {
                if picture.is_some() && second.is_some() && picture != second {
                    return None;
                }
                if let (Some(first), Some(next)) = (panel, p) {
                    first.read.merge(next.read)?;
                }
                picture = picture.or(second);
                layout = layout.or(b);
                panel = p.or(panel);
            }
        }
        if let (Some(from_uia), Some(from_pic)) = (anchor, layout) {
            let d = from_pic.step;
            if (from_uia.x - from_pic.x).abs() > d / 5
                || (from_uia.y - from_pic.y).abs() > d / 3
                || (from_uia.step - d).abs() > d / 5
            {
                return None;
            }
        }
        let power = omen::agree(state, picture)?;
        let base = layout.or(anchor)?;
        let group = Group::find(base, nodes);
        let check = if task == Task::Balanced {
            None
        } else {
            match group {
                Some(g) => g.curve,
                None => omen_fans::checkbox_index(base, nodes),
            }
        };
        let native = if let Some((a, t)) = pair {
            a.read_fans(h, t, group, check).ok()?
        } else {
            Reading::default()
        };
        let reading = native.merge(panel.map(|p| p.read).unwrap_or_default())?;
        if !h.stable() {
            return None;
        }
        Some(Self {
            power,
            reading,
            tree,
            group,
            check,
            panel,
        })
    }
    fn target(&self, a: Action) -> Option<usize> {
        if a == Action::EnableCurve {
            self.check
        } else {
            self.group?.target(a)
        }
    }
    fn point(&self, a: Action) -> Option<((i32, i32), bool)> {
        if let Some(pt) = self.panel.and_then(|p| p.point(a)) {
            return Some((pt, true));
        }
        let n = self.tree.as_ref()?.nodes[self.target(a)?];
        (n.role == a.role()).then_some(((n.cx(), n.cy()), false))
    }
    fn unchanged(&self, old: &Frame, task: Task, action: Action) -> bool {
        old.power == self.power
            && old.reading == self.reading
            && omen_fans::decide(task, Some(self.power), self.reading) == Decision::Press(action)
    }
}
fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms))
}
fn missing(task: Task, r: Reading) -> i32 {
    if task == Task::Balanced {
        NOT_AUTO
    } else if r.fan == Some(omen_fans::Fan::Manual) {
        UNCHECKED
    } else if r.fan.is_some() {
        MANUAL_FAILED
    } else {
        UNREADABLE
    }
}

/// A fresh reading is mandatory before every dispatch, including when focus
/// moved or HP restored a saved checkbox while the worker was waiting.
fn dispatch(
    h: &Hub,
    task: Task,
    ui: Option<&Automation>,
    mouse: &mut Mouse,
    old: &Frame,
    action: Action,
    wait: &mut MouseWait,
    start: Instant,
) -> Result<Option<Route>, i32> {
    let open = || start.elapsed() < Duration::from_millis(FAN_TIMEOUT_MS) && (task != Task::Performance || on_ac());
    let ms = || start.elapsed().as_millis() as u64;
    if !open() {
        return Ok(None);
    }
    if mouse.allowed {
        if let Some((xy, visual)) = old.point(action) {
            let outcome = mouse.click(h, task, action.role(), Some(old.power), xy, |pt| {
                let Some(now) = Frame::get(h, ui, task) else { return false };
                if !now.unchanged(old, task, action) || now.point(action) != Some((xy, visual)) {
                    return false;
                }
                if let Some((a, (tree, i))) = ui.zip(now.tree.as_ref().zip(now.target(action))) {
                    if !a.actionable(h, tree, i) || (!visual && !a.matches_point(h, pt, tree.nodes[i])) {
                        return false;
                    }
                } else if !visual {
                    return false;
                }
                open()
            });
            match outcome {
                Ok(()) => return Ok(Some(Route::Mouse)),
                Err(Block::Partial) => return Err(BLOCKED),
                Err(reason) => {
                    if wait.waiting(ms()) {
                        return Ok(None);
                    }
                    logf!(
                        "OMEN: {} mouse click withheld ({reason:?}). Checking the HP provider.",
                        action.label()
                    );
                }
            }
        }
    }
    let Some(now) = Frame::get(h, ui, task) else { return Ok(None) };
    if !now.unchanged(old, task, action) || !open() {
        return Ok(None);
    }
    if let Some((a, (tree, i))) = ui.zip(now.tree.as_ref().zip(now.target(action))) {
        if !a.actionable(h, tree, i) {
            return Ok(None);
        }
        if let Some(sent) = a.set_fan(h, tree, i, action) {
            // If Toggle was attempted, even a failing HRESULT must not be
            // followed by another click. Treat the outcome as uncertain.
            if !sent {
                return Err(BLOCKED);
            }
            return Ok(Some(if action == Action::EnableCurve {
                Route::Toggle
            } else {
                Route::Select
            }));
        }
    }
    // With mouse permission off, only the verified application's own window
    // can receive this message. Do not post to a button covered during a tap.
    if !mouse.allowed {
        if let Some((xy, true)) = now.point(action) {
            if old.point(action) == Some((xy, true)) && open() && h.click_in_hub(xy.0, xy.1) {
                return Ok(Some(Route::Window));
            }
        }
    }
    if !wait.waiting(ms()) {
        return Err(BLOCKED);
    }
    Ok(None)
}

pub fn ensure(h: &Hub, task: Task, ui: Option<&Automation>, mouse: &mut Mouse) -> Result<(), i32> {
    let Some(goal) = Mode::target(task) else { return Ok(()) };
    let start = Instant::now();
    let ms = || start.elapsed().as_millis() as u64;
    let mut probe = FanProbe::new(task);
    let mut last = if task == Task::Balanced { NOT_AUTO } else { UNREADABLE };
    let mut seen = None;
    let mut wait = MouseWait::default();
    let mut previous_size = (h.w, h.h);
    while ms() < FAN_TIMEOUT_MS {
        if task == Task::Performance && !on_ac() {
            return Err(NO_AC);
        }
        let current = Hub::find().filter(|w| w.pid == h.pid && w.top == h.top);
        let frame = current.as_ref().and_then(|w| Frame::get(w, ui, task));
        let (Some(hub), Some(frame)) = (current.as_ref(), frame) else {
            probe.reset_read();
            if ms() > 950 {
                mouse.show_for_read(h)
            }
            pause(420);
            continue;
        };
        if (hub.w, hub.h) != previous_size {
            previous_size = (hub.w, hub.h);
            probe.reset_read()
        }
        if ms() >= FAN_TIMEOUT_MS {
            break;
        }
        let observed = (frame.power, frame.reading, frame.panel.is_some());
        if seen != Some(observed) {
            logf!(
                "OMEN: thermal readback power={:?} fan={:?} curve={:?} visual={}.",
                frame.power,
                frame.reading.fan,
                frame.reading.curve,
                frame.panel.is_some()
            );
            seen = Some(observed);
        }
        match probe.observe(Some(frame.power), Some(frame.reading), ms()) {
            Decision::Reverted => return Err(LOST_POWER),
            Decision::Done => {
                if task == Task::Performance && !on_ac() {
                    return Err(NO_AC);
                }
                if !hub.stable() {
                    probe.reset_read();
                    continue;
                }
                logf!(
                    "OMEN: {} + {} confirmed twice.",
                    goal.label(),
                    if task == Task::Performance {
                        "Manual + Dynamic fan curve"
                    } else {
                        "Auto"
                    }
                );
                return Ok(());
            }
            Decision::Wait => {
                last = missing(task, frame.reading);
                if ms() > 950 && omen_fans::decide(task, Some(frame.power), frame.reading) == Decision::Wait {
                    mouse.show_for_read(hub)
                }
            }
            Decision::Press(action) => {
                last = missing(task, frame.reading);
                if let Some(route) = dispatch(hub, task, ui, mouse, &frame, action, &mut wait, start)? {
                    logf!(
                        "OMEN: requested {} via {:?}. Waiting for fresh readback.",
                        action.label(),
                        route
                    );
                    probe.sent(action);
                    wait = MouseWait::default();
                    pause(680);
                    continue;
                } else {
                    probe.reset_read()
                }
            }
        }
        pause(510);
    }
    logf!("OMEN: {} fan check incomplete, status={last}.", goal.label());
    Err(last)
}
