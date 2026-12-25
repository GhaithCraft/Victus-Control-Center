//! Global game rule independent of the Windows CPU profile, RTSS and HWiNFO.
//! Only transition workers touch OMEN. The UI thread just polls a process handle.
mod automation;
mod fans;
mod hidden;
mod hub;
mod quiet;
mod worker;
use super::{
    app::{root, App},
    power::on_ac,
    sys::mono_ms,
};
use crate::{
    logf,
    policy::{
        activity::{classify, Phase},
        omen::{Mode, Schedule, Task, PARENT_TIMEOUT_MS},
        omen_auto::{Need, Reading, Why},
        sample::SensorSample,
    },
};
use hub::Hub;
use std::{
    path::PathBuf,
    process::{Child, Command},
};
pub(super) const TIMER: usize = 13;
/// Automatic Performance ends after this long without a reading. HWiNFO needs half a minute to start.
const BLIND_MS: i64 = 180_000;
fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
fn journal() -> PathBuf {
    root().join("omen-return-balanced.pending")
}

/// Quiet is a separate worker path, not just a disabled mouse checkbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Normal,
    VisibleTap,
    Quiet,
}
impl Access {
    fn for_request(task: Task, quiet: bool, tap: bool, explicit: bool) -> Self {
        if quiet && !explicit {
            Self::Quiet
        } else if tap && task != Task::Check {
            Self::VisibleTap
        } else {
            Self::Normal
        }
    }
    fn flag(self) -> Option<&'static str> {
        match self {
            Self::Quiet => Some("--quiet"),
            Self::VisibleTap => Some("--visible-tap"),
            Self::Normal => None,
        }
    }
    fn parse(flags: &[String]) -> Option<Self> {
        match flags {
            [] => Some(Self::Normal),
            [flag] if flag == "--quiet" => Some(Self::Quiet),
            [flag] if flag == "--visible-tap" => Some(Self::VisibleTap),
            _ => None,
        }
    }
}

pub(super) fn worker_entry(args: &[String]) {
    if args.get(1).map(String::as_str) != Some("--omen-hub") {
        return;
    }
    // A malformed worker command must not fall through to the desktop app.
    let task = match args.get(2).map(String::as_str) {
        Some("Check") => Task::Check,
        Some("Performance") => Task::Performance,
        Some("Balanced") => Task::Balanced,
        _ => std::process::exit(worker::CREATE),
    };
    let Some(access) = Access::parse(&args[3..]) else {
        std::process::exit(worker::CREATE)
    };
    std::process::exit(worker::run(task, access));
}
pub(super) struct Runtime {
    plan: Schedule,
    child: Option<Child>,
    started: i64,
    pub note: String,
    pub warning: bool,
    pub busy: bool,
    quiet_worker: bool,
    pub last: String,
    pub game: String,
    pub plugged: bool,
    cycle_error: Option<&'static str>,
    already_on: bool,
    clicked_performance: bool,
    need: Need,
    need_poll: i64,
    /// When the game was last measured on AC.
    need_seen: i64,
}
impl Default for Runtime {
    fn default() -> Self {
        let mut plan = Schedule::default();
        plan.pending = journal().exists();
        Self {
            plan,
            child: None,
            started: 0,
            note: String::new(),
            warning: false,
            busy: false,
            quiet_worker: false,
            last: String::new(),
            game: String::new(),
            plugged: on_ac(),
            cycle_error: None,
            already_on: false,
            clicked_performance: false,
            need: Need::default(),
            need_poll: 0,
            need_seen: 0,
        }
    }
}
impl Runtime {
    pub(super) fn requested(&self) -> bool {
        self.plan.requested()
    }
    /// Why automatic switching chose the present mode.
    pub(super) fn why(&self) -> &'static str {
        if self.game.is_empty() || self.need.game() != self.game {
            ""
        } else {
            self.need.why().text()
        }
    }
    pub(super) fn sync_button(&self) -> bool {
        self.plan.pending || self.plan.requested()
    }
    pub(super) fn monitoring(&self) -> bool {
        self.plan.pending || self.plan.running.is_some() || self.plan.testing
    }
    pub(super) fn session_label(&self) -> String {
        if self.plan.requested() && self.plan.verified == Some(Mode::Performance) {
            "Performance".into()
        } else {
            "Unconfirmed".into()
        }
    }
    fn report(&mut self, note: impl Into<String>, warn: bool) {
        self.note = note.into();
        self.warning = warn;
        logf!("OMEN: {}", self.note);
    }
}
impl App {
    pub(super) fn omen_busy(&self) -> bool {
        self.omen.plan.running.is_some() || self.omen.plan.testing
    }
    pub(super) fn omen_active(&self) -> bool {
        self.saved.omen_games || self.omen.monitoring()
    }
    pub(super) fn toggle_omen_tap(&mut self) {
        if self.omen_busy() {
            // The click is not lost silently: the switch cannot change mid-operation.
            self.omen.report(
                "OMEN is busy. Change mouse clicks after the current operation finishes.",
                true,
            );
            return;
        }
        self.saved.omen_tap ^= true;
        if let Err(e) = self.save_settings() {
            self.saved.omen_tap ^= true;
            self.alert(format!("Could not save the optional OMEN tap. {e}"));
            return;
        }
        logf!("OMEN: mouse clicks enabled={}.", self.saved.omen_tap);
    }
    /// The mode a session is compared under. Victus never asked for Performance: no label, as
    /// for a game without OMEN switching.
    pub(super) fn omen_label(&self, game: &str) -> String {
        if !self.saved.use_omen_for(game)
            || self.saved.omen_auto && !self.omen.requested() && !self.omen.monitoring()
        {
            String::new()
        } else {
            self.omen.session_label()
        }
    }
    pub(super) fn toggle_omen_auto(&mut self) {
        let before = self.saved.clone();
        self.saved.omen_auto ^= true;
        self.omen.need = Need::default();
        logf!("OMEN: automatic by readings enabled={}.", self.saved.omen_auto);
        self.omen_switched(before)
    }
    /// One reading of the running game, for automatic switching.
    pub(super) fn omen_measure(&mut self, game: &str, x: &SensorSample, focus: Option<bool>) {
        if !self.saved.omen_auto || self.omen.game != game || self.omen.need.game() != game || x.poll <= self.omen.need_poll {
            return;
        }
        self.omen.need_poll = x.poll;
        self.omen.need_seen = mono_ms();
        if classify(x, game, focus) != Phase::Play {
            return;
        }
        let o = &mut self.omen;
        let mode = if !o.plugged || o.plan.running.is_some() {
            None
        } else if o.plan.requested() {
            (o.plan.verified == Some(Mode::Performance)).then_some(true)
        } else {
            (!o.plan.pending).then_some(false)
        };
        let reading = Reading {
            usage: x.gpu_usage,
            watts: x.gpu_watts,
            limited: x.gpu_limit_power,
            gpu: x.gpu,
            cpu: x.temp,
            fps: x.fps,
            clock: x.gpu_effective_mhz,
            throttle: x.throttle,
            // Another busy program explains its hitches better than the OMEN mode does.
            hitches: self.tune.live.as_ref().filter(|l| l.rival.is_none()).map_or(0, |l| l.hitches),
        };
        let was = o.need.on();
        if !o.need.add(reading, mode) {
            return;
        }
        let (on, why, memory) = (o.need.on(), o.need.why(), o.need.memory(unix_now()));
        logf!("OMEN automatic: {game} · {} · {}.", if on { "Performance" } else { "Balanced" }, why.text());
        // Limited is only the start of a trial, so it says nothing about the game yet.
        if why != Why::Limited {
            match memory {
                Some(m) => self.saved.omen_memory.insert(game.into(), m),
                None => self.saved.omen_memory.remove(game),
            };
            if let Err(e) = self.save_settings() {
                logf!("OMEN automatic: could not remember {game}. {e}");
            }
        }
        if on != was {
            if let Some(l) = &mut self.tune.live {
                l.ctx.mixed = true;
            }
            self.sync_omen(Some(game));
        }
    }
    pub(super) fn toggle_omen(&mut self) {
        let before = self.saved.clone();
        self.saved.omen_games ^= true;
        self.omen_switched(before)
    }
    /// The switch of the game selected in Game tuning.
    pub(super) fn toggle_omen_game(&mut self) {
        let listed = self.sorted_games();
        let Some(game) = self.selected_game.and_then(|i| listed.get(i).cloned()) else { return };
        let before = self.saved.clone();
        self.saved.toggle_omen_for(&game, &listed);
        logf!("OMEN: switching for {game} enabled={}.", self.saved.use_omen_for(&game));
        self.omen_switched(before)
    }
    fn omen_switched(&mut self, before: crate::settings::Settings) {
        if let Err(e) = self.save_settings() {
            self.saved = before;
            self.alert(format!("Could not save OMEN automation. {e}"));
            return;
        }
        if let Some(l) = &mut self.tune.live {
            l.ctx.mixed = true
        }
        self.omen.report(
            if self.saved.omen_games {
                if self.saved.omen_only.is_some() {
                    "Enabled. Waiting for a selected game on AC."
                } else {
                    "Enabled. Waiting for a listed game on AC."
                }
            } else {
                "Automatic switching off."
            },
            false,
        );
        if !self.saved.omen_games {
            self.omen.plan.stop();
        }
        self.omen_scan();
        self.update_auto_timer()
    }
    fn omen_scan(&mut self) {
        let r = self.scan_games();
        self.sync_omen(r.as_ref().ok().map(|(name, _, _)| name.as_str()))
    }
    pub(super) fn sync_omen(&mut self, game: Option<&str>) {
        self.omen_update(game);
        self.omen_tick()
    }
    fn omen_update(&mut self, game: Option<&str>) {
        // The FC5 preset leaves the user's manual mode alone. Treat it as
        // idle for this worker only, so a pending prior restore still runs.
        let game = game.map(|g| {
            if self.saved.center.mode != crate::policy::center::Mode::Safe && self.saved.use_omen_for(g) {
                g
            } else {
                ""
            }
        });
        let auto = self.saved.omen_auto;
        let goal = game.map_or(0, |g| self.play_prefs(g).target());
        let o = &mut self.omen;
        if let Some(g) = game {
            g.clone_into(&mut o.game);
            if !auto || g.is_empty() {
                o.need = Need::default();
            } else if o.need.game() != g {
                // Without Auto CPU nothing measures the game, so what helped before is not enough.
                let memory = self.saved.omen_memory.get(g).copied().filter(|_| self.saved.auto_cpu);
                o.need.begin(g, goal, memory, unix_now());
                o.need_seen = mono_ms();
                logf!("OMEN automatic: {g} · {}.", o.need.why().text());
            }
        }
        if !self.saved.omen_games {
            o.game.clear()
        }
        o.plugged = on_ac();
        if !o.plugged {
            o.need_seen = mono_ms();
        } else if o.need.on() && mono_ms() - o.need_seen > BLIND_MS {
            o.need.lose();
            logf!("OMEN automatic: {} · Balanced · {}.", o.need.game(), o.need.why().text());
            if let Some(l) = &mut self.tune.live {
                l.ctx.mixed = true;
            }
        }
        let need = o.need.on();
        o.plan.update(self.saved.omen_games, game.map(|n| !n.is_empty() && (!auto || need)), o.plugged);
        // An operation that went stale during a slow OMEN launch must never
        // select Performance after the game ended, or Balanced after a restart.
        let stale = match o.plan.running {
            Some(Task::Performance) => !o.plan.requested() && !o.plan.testing,
            Some(Task::Balanced) => o.plan.requested() && !o.plan.recovering(),
            _ => false,
        };
        if stale {
            self.omen_cancel()
        }
    }
    pub(super) fn omen_action(&mut self, test: bool) {
        if self.omen_busy() {
            self.omen
                .report("OMEN is busy. Try again after the current operation finishes.", true);
            return;
        }
        // Sync now is explicit. A due background retry must not consume it.
        if self.saved.quiet_start && !test {
            let r = self.scan_games();
            self.omen_update(r.as_ref().ok().map(|(name, _, _)| name.as_str()));
        } else {
            self.omen_scan();
        }
        if self.omen.plan.running.is_some() {
            return;
        }
        if test {
            if !self.omen.plugged || !self.scan_games().is_ok_and(|s| s.0.is_empty()) || !self.omen.plan.test() {
                self.omen
                    .report("Test requires AC power, no listed game and no pending restore.", true);
                return;
            }
            self.omen.cycle_error = None;
            self.omen.already_on = false;
            self.omen.clicked_performance = false;
            self.omen_tick()
        } else if self.omen.plan.pending || self.omen.plan.requested() {
            let restore = self.saved.quiet_start && self.omen.plan.pending && self.omen.plan.recovering();
            self.omen.plan.retry();
            if restore {
                self.omen.plan.recover_fans();
            }
            self.omen_poll(true)
        } else {
            self.omen_start(Task::Check, true)
        }
    }
    fn omen_cancel(&mut self) {
        if let Some(mut c) = self.omen.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            let pending = journal().try_exists().unwrap_or(self.omen.plan.pending);
            self.omen.plan.finish(mono_ms(), None, pending);
            self.omen.busy = false;
            self.omen
                .report("Request cancelled because the game or power state changed.", false);
        }
    }
    fn omen_start(&mut self, t: Task, explicit: bool) {
        let access = Access::for_request(
            t,
            self.saved.quiet_start,
            self.saved.omen_tap,
            explicit || self.omen.plan.testing,
        );
        self.omen.quiet_worker = access == Access::Quiet;
        self.omen.plan.start(t);
        self.omen.started = mono_ms();
        self.omen.busy = true;
        self.omen.report(format!("Contacting OMEN Gaming Hub · {}", t.label()), false);
        if t == Task::Performance && !self.omen.plan.testing {
            self.omen.cycle_error = None;
        }
        match std::env::current_exe().and_then(|exe| {
            let mut command = Command::new(exe);
            command.args(["--omen-hub", t.label()]);
            command.args(access.flag());
            command.spawn()
        }) {
            Ok(c) => self.omen.child = Some(c),
            Err(_) => self.omen_complete(worker::CREATE),
        }
        self.set_timer(TIMER, 350);
        self.update_auto_timer();
    }
    fn omen_complete(&mut self, code: i32) {
        let o = &mut self.omen;
        let Some(t) = o.plan.running else { return };
        let test = o.plan.testing;
        let first_ok = o.plan.tested_performance;
        o.child = None;
        o.busy = false;
        let result = worker::result(code).and_then(|m| {
            if t == Task::Check || Some(m) == Mode::target(t) {
                Ok(m)
            } else {
                Err("Unexpected mode. Retry in OMEN.")
            }
        });
        let pending = journal().try_exists().unwrap_or(o.plan.pending);
        o.plan.finish(mono_ms(), result.ok(), pending);
        match result {
            Ok(m) => {
                o.last = m.label().into();
                if test && first_ok && m == Mode::Balanced {
                    if o.already_on {
                        o.report(
                            "Performance was already on. Curve verified, then Balanced and Auto confirmed.",
                            true,
                        );
                    } else if o.clicked_performance && code == worker::MOUSE_BALANCED {
                        o.report(
                            "Mouse test passed. Performance with the fan curve and Balanced with Auto fans confirmed.",
                            false,
                        );
                    } else {
                        o.report(
                            "Test passed. Performance with the fan curve and Balanced with Auto fans confirmed.",
                            false,
                        );
                    }
                } else if m == Mode::Balanced && o.cycle_error.is_some() {
                    let reason = o.cycle_error.take().unwrap();
                    o.report(crate::policy::omen::after_restore(reason), true);
                } else {
                    if test && t == Task::Performance {
                        o.already_on = code == worker::ALREADY_ON;
                        o.clicked_performance = code == worker::MOUSE_PERFORMANCE;
                    }
                    match t {
                        Task::Check => o.report(format!("{} confirmed in OMEN Gaming Hub.", m.label()), false),
                        Task::Performance => o.report("Performance, Manual and Dynamic fan curve confirmed.", false),
                        Task::Balanced => o.report("Balanced and Auto fans confirmed.", false),
                    }
                }
            }
            Err(reason) => {
                let thermal = fans::error(code).is_some();
                if t == Task::Performance && o.plan.pending && (o.quiet_worker || test || thermal || code == worker::TIMEOUT)
                {
                    o.cycle_error = Some(reason);
                    if !test {
                        o.plan.recover_fans();
                        logf!("OMEN: fan confirmation unavailable, requesting Balanced + Auto.");
                    }
                }
                o.last.clear();
                if o.quiet_worker && t == Task::Balanced && o.plan.pending {
                    logf!("OMEN: quiet restore deferred: {reason}");
                    o.report(
                        "Balanced and Auto fans restore pending. Open Performance Control and select Sync now.",
                        true,
                    );
                } else if thermal {
                    o.report(reason, true);
                } else {
                    o.report(format!("{} unconfirmed. {reason}", t.label()), true)
                }
            }
        }
        if t == Task::Performance && o.plan.requested() {
            if let Some(l) = &mut self.tune.live {
                if !l.ctx.omen.is_empty() {
                    l.ctx.omen = o.session_label();
                    if let Some(s) = &self.auto_session {
                        if result.is_ok() && !l.ctx.mixed {
                            l.learned = if self.saved.center.managed() {
                                crate::policy::center::prior(&self.reports, &s.game, &l.ctx, self.saved.center.priority).1
                            } else {
                                crate::policy::tuning::efficient(&self.reports, &s.game, &l.ctx)
                            };
                            self.adaptive.waits = crate::policy::tuning::waits(&self.reports, &s.game, &l.ctx);
                        }
                    }
                }
            }
        }
    }
    pub(super) fn omen_tick(&mut self) {
        self.omen_poll(false)
    }
    fn omen_poll(&mut self, explicit: bool) {
        if let Some(c) = self.omen.child.as_mut() {
            let code = match c.try_wait() {
                Ok(Some(s)) => s.code().unwrap_or(worker::CREATE),
                Ok(None) if mono_ms() - self.omen.started < PARENT_TIMEOUT_MS => return,
                _ => {
                    let _ = c.kill();
                    let _ = c.wait();
                    worker::TIMEOUT
                }
            };
            self.omen_complete(code);
        }
        if !self.active && !self.releasing && !(self.display_known && self.display_off) {
            if let Some(t) = self.omen.plan.next(mono_ms()) {
                self.omen_start(t, explicit);
                return;
            }
        }
        if self.omen.plan.running.is_none() && !self.omen.plan.testing {
            self.kill_timer(TIMER);
        }
        self.update_auto_timer();
    }
    pub(super) fn omen_exit(&mut self, wait: bool) {
        self.omen.plan.stop();
        if self.omen.plan.running != Some(Task::Balanced) {
            self.omen_cancel()
        }
        if !wait {
            if self.omen.plan.pending {
                logf!("OMEN: Balanced restore retained for next startup.")
            }
            return;
        }
        if self.omen.plan.pending && self.omen.child.is_none() {
            self.omen_start(Task::Balanced, false)
        }
        // Closing game companions can take several seconds. The bounded
        // Balanced worker may finish independently even after the window exits.
        self.kill_timer(TIMER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_automatic_requests_never_pass_mouse_permission() {
        for task in [Task::Performance, Task::Balanced] {
            for tap in [true, false] {
                let access = Access::for_request(task, true, tap, false);
                assert_eq!(access, Access::Quiet);
                assert_eq!(access.flag(), Some("--quiet"));
                let expected = if tap { Access::VisibleTap } else { Access::Normal };
                assert_eq!(Access::for_request(task, false, tap, false), expected);
                assert_eq!(Access::for_request(task, true, tap, true), expected);
            }
        }
        assert_eq!(Access::for_request(Task::Check, true, true, true), Access::Normal);
    }

    #[test]
    fn worker_access_is_exclusive_and_round_trips() {
        for access in [Access::Quiet, Access::VisibleTap, Access::Normal] {
            let args: Vec<_> = access.flag().into_iter().map(String::from).collect();
            assert_eq!(Access::parse(&args), Some(access));
        }
        assert_eq!(Access::parse(&["--quiet".into(), "--visible-tap".into()]), None);
        assert_eq!(Access::parse(&["--unknown".into()]), None);
        for code in [quiet::WINDOW, quiet::CONTROLS] {
            assert!(worker::result(code).unwrap_err().contains("Sync now"));
        }
    }

    #[test]
    fn unavailable_quiet_restore_keeps_recovery_due() {
        let mut plan = Schedule::default();
        plan.update(true, Some(true), true);
        plan.start(Task::Performance);
        plan.finish(100, None, true); // failure after durable intent
        plan.recover_fans();
        assert_eq!(plan.next(101), Some(Task::Balanced));
        plan.start(Task::Balanced);
        plan.finish(200, worker::result(quiet::WINDOW).ok(), true);
        assert!(plan.pending && plan.recovering());
        assert_eq!(plan.next(201), None);
        assert_eq!(plan.next(15_200), Some(Task::Balanced));
        plan.stop();
        assert!(plan.pending);
        assert_eq!(plan.next(15_201), Some(Task::Balanced));
    }
}
