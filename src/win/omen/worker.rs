//! All vendor calls are outside the control center and game sampling loop.
use super::{
    automation::Automation,
    fans,
    hub::{self, Block, Mouse},
    journal, quiet, Access, Hub,
};
use crate::{
    logf,
    policy::omen::{self, Mode, Probe, Role, Route, Step, Task},
    win::{
        power::on_ac,
        sys::{wide, Handle},
    },
};
use std::{
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0},
    System::{Com::*, Threading::*},
};

pub const ALREADY_ON: i32 = 13;
pub const MOUSE_PERFORMANCE: i32 = 14;
pub const MOUSE_BALANCED: i32 = 15;
pub const TIMEOUT: i32 = 20;
const NA: i32 = 21;
const NO_WINDOW: i32 = 22;
const NO_CONTROLS: i32 = 23;
const NO_STATE: i32 = 24;
const NO_ACTION: i32 = 25;
const NOT_VERIFIED: i32 = 26;
pub(super) const DISK: i32 = 27;
pub(super) const AC: i32 = 28;
const BUSY: i32 = 29;
pub const CREATE: i32 = 30;
const CONFLICT: i32 = 31;
const CHANGED: i32 = 32;
const TRY_TAP: i32 = 33;
const UNCHANGED: i32 = 34;
const TAP_BLOCKED: i32 = 35;
const NO_DISPATCH: i32 = 36;
pub fn result(code: i32) -> Result<Mode, &'static str> {
    match code {
        10 => Ok(Mode::Eco),
        11 | MOUSE_BALANCED => Ok(Mode::Balanced),
        12 | ALREADY_ON | MOUSE_PERFORMANCE => Ok(Mode::Performance),
        quiet::WINDOW => Err("Quiet mode needs an open OMEN window. Open Performance Control and select Sync now."),
        quiet::CONTROLS => {
            Err("Quiet mode could not verify the background controls. Open Performance Control and select Sync now.")
        }
        CONFLICT => Err("The control and tile disagree. Check Performance Control."),
        CHANGED => Err("OMEN changed modes again. Check its automatic rules."),
        TRY_TAP => Err("OMEN did not switch. Try Allow mouse clicks in OMEN."),
        UNCHANGED => Err("OMEN kept its mode after the request. Check HP prompts and the charger."),
        TAP_BLOCKED => Err("Mouse click blocked. Check for a covered button or busy pointer and retry."),
        NO_DISPATCH => Err("OMEN selection did not stabilize. No switch sent. Open Performance Control and retry."),
        TIMEOUT => Err("OMEN timed out. Open Performance Control and retry."),
        NA => Err("HP package not found or launch unavailable. Open OMEN and retry."),
        NO_WINDOW => Err("OMEN window unavailable. Finish setup in Gaming Hub and retry."),
        NO_CONTROLS => Err("Power controls not found. Open VICTUS Laptop > Performance Control in English."),
        NO_STATE => Err("Cannot read the selected tile. Keep Performance Control visible and retry."),
        NO_ACTION => Err("The mode control is unavailable. Check OMEN and the charger."),
        NOT_VERIFIED => Err("Selection not confirmed. Check the highlighted tile inside OMEN."),
        DISK => Err("Cannot update the OMEN recovery record. Check the data folder."),
        AC => Err("Performance requires AC power. Connect the charger to retry."),
        BUSY => Err("Another OMEN request is already running."),
        _ => Err(fans::error(code).unwrap_or("OMEN worker unavailable. Retry after restarting Victus.")),
    }
}
fn wait(ms: u64) {
    sleep(Duration::from_millis(ms))
}
fn worker(t: Task, allow_mouse: bool) -> Result<(Mode, Option<Route>), i32> {
    if t == Task::Performance && !on_ac() {
        return Err(AC);
    }
    let mut mouse = Mouse::new(allow_mouse && t != Task::Check);
    logf!(
        "OMEN: {} using {}.",
        t.label(),
        if mouse.allowed {
            "verified mouse clicks"
        } else {
            "background controls"
        }
    );
    let first = Hub::find();
    let minimize = first.as_ref().is_none_or(|w| w.minimized());
    if let Some(w) = &first {
        if w.minimized() {
            w.restore();
            wait(450)
        }
    } else {
        if !hub::launch() {
            return Err(NA);
        }
        logf!("OMEN: launched HP Gaming Hub via its registered Windows application ID.");
        wait(650)
    }
    let mut used = None;
    let r = drive(t, &mut used, &mut mouse);
    if let Some(w) = used {
        mouse.finish(&w);
        if minimize {
            w.minimize()
        }
    }
    r
}
fn drive(t: Task, used: &mut Option<Hub>, mouse: &mut Mouse) -> Result<(Mode, Option<Route>), i32> {
    let uia = Automation::open();
    let started = Instant::now();
    let elapsed = || started.elapsed().as_millis() as u64;
    let allow_mouse = mouse.allowed;
    let mut device = omen::NavAttempt::default();
    let mut page = omen::NavAttempt::default();
    let mut mouse_wait = omen::MouseWait::default();
    let mut armed = false;
    let mut blocked = None;
    let mut use_provider = false;
    let mut page_seen = false;
    let mut modes_seen = false;
    let mut probe = Probe::default();
    let mut last = NO_WINDOW;
    let mut restored = false;
    let mut evidence = None;
    let mut swaps = 0;
    let mut deadline = omen::HubDeadline::default();
    while deadline.open(elapsed()) {
        if t == Task::Performance && !on_ac() {
            return Err(AC);
        }
        let Some(w) = Hub::find() else {
            probe.observe(t, None, false, elapsed(), allow_mouse);
            last = NO_WINDOW;
            wait(450);
            continue;
        };
        if w.minimized() {
            probe.observe(t, None, false, elapsed(), allow_mouse);
            if !restored {
                w.restore();
                restored = true;
            }
            wait(450);
            continue;
        }
        if used.as_ref().is_some_and(|h| h.pid != w.pid || h.top != w.top) {
            // The packaged startup window can be replaced by the main frame.
            // A new window must pass Hub::find independently and starts fresh.
            if probe.sent.is_some() || swaps >= 3 {
                return Err(NO_WINDOW);
            }
            swaps += 1;
            logf!("OMEN: re-acquired a verified HP window during launch ({swaps}).");
            probe = Probe::default();
            device = omen::NavAttempt::default();
            page = omen::NavAttempt::default();
            mouse_wait = omen::MouseWait::default();
            blocked = None;
            use_provider = false;
            page_seen = false;
            modes_seen = false;
            evidence = None;
            restored = false;
        }
        *used = Some(w);
        let hub = used.as_ref().unwrap();
        let tree = uia.as_ref().and_then(|a| a.tree(hub));
        let nodes = tree.as_ref().map_or(&[][..], |d| d.nodes.as_slice());
        let row = omen::row(nodes);
        let pair = uia.as_ref().zip(tree.as_ref());
        let state = pair.zip(row).and_then(|((a, d), r)| a.selected(hub, d, r));
        let visual = hub.tiles().filter(|v| {
            row.is_none_or(|r| {
                r.iter().enumerate().all(|(i, &j)| {
                    (nodes[j].cx() - v.centers[i].0).abs() < v.step / 5
                        && (nodes[j].cy() - v.centers[i].1).abs() < v.step / 3
                })
            })
        });
        if !hub.stable() {
            probe.observe(t, None, false, elapsed(), allow_mouse);
            wait(400);
            continue;
        }
        let picture = visual.map(|v| v.mode);
        let facts = (tree.is_some(), nodes.len(), row.is_some(), state, picture);
        if evidence != Some(facts) {
            logf!(
                "OMEN: automation={} recognized={} mode_row={} selection={} visual={}.",
                facts.0,
                facts.1,
                facts.2,
                state.map_or("-", Mode::label),
                picture.map_or("-", Mode::label)
            );
            evidence = Some(facts);
        }
        if !page_seen && nodes.iter().any(|n| n.role == Role::Page) {
            page_seen = true;
            logf!("OMEN: Performance Control entry visible.");
        }
        if !modes_seen && (row.is_some() || visual.is_some()) {
            modes_seen = true;
            logf!("OMEN: power mode row visible.");
        }
        let current = omen::agree(state, picture);
        // Reading HP controls may itself block. Discard a late sample before
        // any request, even if the iteration began within the time limit.
        let now = elapsed();
        if !deadline.open(now) {
            break;
        }
        if current.is_some() && deadline.first_read(now) {
            logf!(
                "OMEN: first readable mode at {now} ms. Control deadline {} ms.",
                deadline.limit_ms()
            );
        }
        let action = probe.observe(t, current, state.is_some(), now, allow_mouse);
        if let Some(m) = current {
            let source = match (state, picture) {
                (Some(_), Some(_)) => "UI Automation + tile layout",
                (Some(_), None) => "UI Automation",
                _ => "tile layout",
            };
            match action {
                Step::Confirm(m) => {
                    if t == Task::Performance {
                        if !on_ac() {
                            return Err(AC);
                        }
                        mark()?
                    }
                    logf!(
                        "OMEN: {} confirmed twice using {}. Actions: {:?}.",
                        m.label(),
                        source,
                        probe.tried
                    );
                    // Thermal state can reset on power changes. Even an
                    // already-selected Performance tile must pass this gate.
                    if t != Task::Check {
                        fans::ensure(hub, t, uia.as_ref(), mouse)?;
                        if t == Task::Balanced && journal().exists() {
                            std::fs::remove_file(journal()).map_err(|_| DISK)?
                        }
                    }
                    return Ok((m, probe.sent.map(|(route, _)| route)));
                }
                Step::Wait => {
                    last = NOT_VERIFIED;
                    wait(550);
                    continue;
                }
                Step::Reverted => return Err(CHANGED),
                Step::Unchanged => return Err(if allow_mouse { UNCHANGED } else { TRY_TAP }),
                Step::Background => {}
            }
            let Some(target) = Mode::target(t) else {
                return Err(NO_ACTION);
            };
            let index = if target == Mode::Performance { 2 } else { 1 };
            if t == Task::Performance {
                if !on_ac() {
                    return Err(AC);
                }
                if !armed {
                    mark()?;
                    armed = true;
                }
            }
            // When opted in, send a regular mouse click before asking a
            // provider to select an item. Selection can update focus alone.
            if allow_mouse && !use_provider && !probe.tried.contains(&Route::Mouse) {
                let named = pair.zip(row).map(|((a, d), r)| (a, d, r, r[index]));
                let xy = named
                    .map(|(_, d, _, i)| (d.nodes[i].cx(), d.nodes[i].cy()))
                    .or_else(|| visual.map(|v| v.centers[index]));
                if let Some(point) = xy {
                    let outcome = mouse.click(hub, t, Role::Tile(target), Some(m), point, |pt| {
                        let verified = if let Some((a, d, ids, i)) = named {
                            let fresh = a.selected(hub, d, ids);
                            a.actionable(hub, d, i)
                                && a.matches_point(hub, pt, d.nodes[i])
                                && if let Some(v) = visual {
                                    hub.tiles() == Some(v) && omen::agree(fresh, Some(v.mode)) == Some(m)
                                } else {
                                    fresh == Some(m)
                                }
                        } else {
                            // Only a complete, unchanged HP layout can replace
                            // missing accessibility controls. No guessed points.
                            visual.is_some_and(|v| v.mode == m && hub.tiles() == Some(v))
                        };
                        verified && deadline.open(elapsed())
                    });
                    match outcome {
                        Ok(()) => {
                            logf!(
                                "OMEN: mouse click sent to {}. Previous selection {} via {}.",
                                target.label(),
                                m.label(),
                                source
                            );
                            probe.sent_via(Route::Mouse, elapsed());
                            last = NOT_VERIFIED;
                            wait(650);
                            continue;
                        }
                        Err(Block::Partial) => return Err(TAP_BLOCKED),
                        Err(reason) => {
                            if blocked != Some((Role::Tile(target), reason)) {
                                logf!("OMEN: {} mouse click withheld ({reason:?}).", target.label());
                                blocked = Some((Role::Tile(target), reason));
                            }
                            if mouse_wait.waiting(elapsed()) {
                                last = TAP_BLOCKED;
                                wait(350);
                                continue;
                            }
                            // Re-read after a layout or focus change. Do not act
                            // on a tree that no longer identifies this control.
                            if matches!(reason, Block::Changed | Block::Obscured) {
                                use_provider = true;
                                last = TAP_BLOCKED;
                                wait(450);
                                continue;
                            }
                        }
                    }
                }
            }
            if !deadline.open(elapsed()) {
                break;
            }
            // Rebuild the tree for each attempt. A visual request from an early
            // frame must never prevent a later Select on the real mode row.
            let control = if let Some(((a, d), r)) = pair.zip(row) {
                a.press_mode(hub, d, r[index], &probe.tried).map_err(|_| NO_ACTION)?
            } else {
                None
            };
            let route = if let Some(method) = control {
                method
            } else {
                let Some(v) = visual.filter(|v| v.mode == m && hub.tiles() == Some(*v)) else {
                    if probe.sent.is_some_and(|(_, when)| elapsed().saturating_sub(when) < 4500) {
                        wait(480);
                        continue;
                    }
                    return Err(if probe.sent.is_some() { NO_STATE } else { NO_ACTION });
                };
                if target == Mode::Performance && !on_ac() {
                    return Err(AC);
                }
                let (x, y) = v.centers[index];
                if use_provider {
                    return Err(TAP_BLOCKED);
                }
                if !probe.tried.contains(&Route::Window) && hub.click_in_hub(x, y) {
                    Route::Window
                } else if probe.sent.is_some_and(|(_, when)| elapsed().saturating_sub(when) < 4500) {
                    wait(480);
                    continue;
                } else {
                    return Err(if allow_mouse { TAP_BLOCKED } else { TRY_TAP });
                }
            };
            logf!(
                "OMEN: requested {} via {:?}. Previous selection {} via {}.",
                t.label(),
                route,
                m.label(),
                source
            );
            probe.sent_via(route, elapsed());
            last = NOT_VERIFIED;
            wait(650);
            continue;
        }
        if state.is_some() && picture.is_some() {
            last = CONFLICT;
        } else if probe.sent.is_some() || row.is_some() {
            last = NO_STATE;
        } else {
            last = NO_CONTROLS;
            // Only navigate before the first reliable mode snapshot.
            // A delayed submenu is observed again, not assumed open.
            if !modes_seen {
                if let (Some(i), Some((a, d))) = (omen::navigation(nodes), pair) {
                    let n = nodes[i];
                    let step = if n.role == Role::Device { &mut device } else { &mut page };
                    let how = step.next(now, allow_mouse);
                    let pressed = match how {
                        omen::NavAction::Mouse => {
                            let outcome = mouse.click(hub, t, n.role, None, (n.cx(), n.cy()), |pt| {
                                let Some(fresh) = a.tree(hub) else { return false };
                                let Some(j) = omen::navigation(&fresh.nodes) else {
                                    return false;
                                };
                                let new = fresh.nodes[j];
                                new.role == n.role
                                    && new.cx().abs_diff(n.cx()) <= 3
                                    && new.cy().abs_diff(n.cy()) <= 3
                                    && a.actionable(hub, &fresh, j)
                                    && a.matches_point(hub, pt, new)
                                    && hub.tiles().is_none()
                                    && deadline.open(elapsed())
                            });
                            match outcome {
                                Ok(()) => true,
                                Err(Block::Partial) => return Err(TAP_BLOCKED),
                                Err(why) => {
                                    if blocked != Some((n.role, why)) {
                                        logf!("OMEN: {:?} mouse click withheld ({why:?}).", n.role);
                                        blocked = Some((n.role, why));
                                    }
                                    last = TAP_BLOCKED;
                                    false
                                }
                            }
                        }
                        omen::NavAction::Control => {
                            hub.stable()
                                && a.actionable(hub, d, i)
                                && (a.press(hub, d, i) || (!allow_mouse && hub.click_in_hub(n.cx(), n.cy())))
                        }
                        omen::NavAction::Wait => {
                            wait(450);
                            continue;
                        }
                    };
                    step.record(how, pressed, elapsed());
                    if pressed || how == omen::NavAction::Control {
                        logf!(
                            "OMEN: navigation {:?} via {how:?} dispatched={pressed}. Waiting for next screen.",
                            n.role
                        );
                    }
                    wait(if pressed { 850 } else { 420 });
                    continue;
                }
            }
        }
        if probe.sent.is_some_and(|(_, when)| elapsed().saturating_sub(when) > 6000) {
            break;
        }
        wait(550);
    }
    if t != Task::Check && last == NOT_VERIFIED && probe.tried.is_empty() {
        last = NO_DISPATCH;
    }
    logf!(
        "OMEN: incomplete readback. Device={device:?}, page={page:?}, actions={:?}, status={last}.",
        probe.tried
    );
    Err(last)
}
pub(super) fn mark() -> Result<(), i32> {
    crate::store::write_atomic(&journal(), b"Return OMEN Gaming Hub to Balanced + Auto\r\n").map_err(|_| DISK)
}
pub(super) fn run(task: Task, access: Access) -> i32 {
    // Includes a bound for an unresponsive external UI Automation provider.
    std::thread::spawn(|| {
        wait(omen::WORKER_TIMEOUT_MS);
        std::process::exit(TIMEOUT)
    });
    unsafe {
        let Some(mutex) = Handle::new(CreateMutexW(
            std::ptr::null(),
            0,
            wide(r"Local\VictusPointerGuard_OMEN").as_ptr(),
        )) else {
            return BUSY;
        };
        if !matches!(WaitForSingleObject(mutex.0, 2500), WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return BUSY;
        }
        let com = CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
        let r = if com >= 0 {
            let res = match access {
                Access::Quiet => quiet::run(task),
                Access::VisibleTap => worker(task, task != Task::Check),
                Access::Normal => worker(task, false),
            };
            CoUninitialize();
            res
        } else {
            Err(CREATE)
        };
        ReleaseMutex(mutex.0);
        match r {
            Ok((Mode::Eco, _)) => 10,
            Ok((Mode::Balanced, Some(Route::Mouse))) => MOUSE_BALANCED,
            Ok((Mode::Performance, Some(Route::Mouse))) => MOUSE_PERFORMANCE,
            Ok((Mode::Balanced, _)) => 11,
            Ok((Mode::Performance, None)) => ALREADY_ON,
            Ok((Mode::Performance, Some(_))) => 12,
            Err(code) => code,
        }
    }
}
