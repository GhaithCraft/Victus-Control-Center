mod meter;
use super::{
    app::{root, App},
    sys::mono_ms,
};
use crate::policy::{center::*, game_tools::Tool};
use crate::policy::{sample::SensorSample, session_report::Report, tuning::Live};
use crate::{logf, store::write_atomic};
use std::collections::VecDeque;

pub const TIMER: usize = 14;
/// Picks up a slow reading soon after it was asked for, so a new render is cooled at once.
pub const TIMER_PICKUP: usize = 19;
#[derive(Default)]
pub(super) struct Runtime {
    worker: Option<meter::Worker>,
    pub latest: Snapshot,
    pub epoch: u64,
    pub tab: u8,
    pub marked: bool,
    pub owner: Owner,
    pub flight: Flight,
    pub decisions: VecDeque<Decision>,
    pub last: Option<Study>,
    pub origin: i64,
    pub last_window: i64,
    pub pid: u32,
    pub event_count: usize,
    pub last_seq: u64,
    pub note: String,
    pub preview: bool,
    pub export: Option<Record>,
    pub readonly: bool,
    pub jobs: VecDeque<Job>,
    pub last_cpu: Option<(u64, u64, u64)>,
    pub applied: u32,
    pub interval: u32,
    pub last_sensor: i64,
    pub last_verify: i64,
    pub previous_task: Task,
    pub task_since: i64,
    pub job_samples: u64,
    pub job_peak: f64,
    pub last_render: i64,
    pub cpu_lock: bool,
    /// The running CPU session is a render's, not a game's.
    pub cooling: bool,
}
impl Runtime {
    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.owner.reset(self.epoch);
        self.latest = Snapshot::default();
        self.flight.recent.clear();
        self.last_seq = 0;
        self.last_window = 0;
        self.last_sensor = 0;
        self.last_render = 0;
        self.task_since = 0;
        self.previous_task = Task::Unknown;
    }
    fn start(&mut self, ms: i64) {
        self.invalidate();
        self.flight = Flight { origin: ms, ..Default::default() };
        self.origin = ms;
        self.pid = 0;
        self.event_count = 0;
        self.decisions.clear();
        self.last_cpu = Some(super::setup_check::own_use());
        self.applied = 0;
        self.cpu_lock = false;
    }
    pub fn input(&mut self, ms: i64) -> Load {
        let dt = ms - self.last_window;
        self.last_window = ms;
        if self.last_seq == 0 || self.pid == 0 || !self.latest.fresh(ms) || self.owner.active.is_some() {
            return Load::Unknown;
        }
        self.flight.interval(ms, dt, self.pid)
    }
}
impl App {
    pub(super) fn center_timer(&mut self) {
        let next = if !self.saved.center.collecting() {
            0
        } else if (self.auto_session.is_some() && !self.center.cooling) || self.center.latest.game.is_some() || self.center.marked {
            1000
        } else {
            5000
        };
        if next == 0 {
            self.kill_timer(TIMER);
            self.center.worker = None;
        } else if self.center.interval != next {
            self.set_timer(TIMER, next);
        }
        self.center.interval = next;
    }
    pub(super) fn open_meter(&mut self) {
        if let Some(r) = read_record() {
            self.center.jobs = r.jobs.into_iter().take(40).collect();
            self.center.decisions = r.decisions.into_iter().rev().take(1).collect();
        }
        self.center.last = self.reports.iter().rev().find_map(|r| r.insights.as_ref()?.center.clone());
        self.center_timer();
        self.meter_tick();
        self.save_capabilities();
    }
    pub(super) fn center_start(&mut self, ms: i64) {
        self.center.start(ms);
        self.center_timer();
    }
    pub(super) fn monitor_pids(&mut self, pids: &[u32]) {
        let id = if pids.len() == 1 { pids[0] } else { 0 };
        if self.center.pid != id {
            self.center.invalidate();
            self.center.pid = id;
        }
    }
    fn collect_readings(&mut self, now: i64) {
        let pending = self.center.worker.as_ref().map(|w| w.take()).unwrap_or_default();
        for mut m in pending {
            if m.epoch != self.center.epoch {
                continue;
            }
            if self.center.last_seq != 0 && m.seq != self.center.last_seq + 1 {
                m.gap = true;
            }
            if self.center.latest.game.as_ref().zip(m.game.as_ref()).is_some_and(|(a, b)| a.pid == b.pid && a.born != b.born) {
                m.gap = true;
                self.center.flight.recent.clear();
                if let Some(l) = &mut self.tune.live {
                    if self.saved.center.managed() {
                        l.ctx.mixed = true;
                        l.note_focus(None);
                    }
                    if let Some(lab) = &mut l.lab {
                        lab.reset();
                    }
                }
            }
            self.center.last_seq = m.seq;
            // Several worker samples can be drained together. A brief return or
            // measurement gap inside that batch breaks the five-minute streak.
            if m.gap || m.task != Task::Away {
                self.center.owner.away_since = None;
            }
            if m.task != self.center.previous_task {
                let c = &mut self.center;
                if matches!(c.previous_task, Task::Build | Task::Render) && c.task_since > 0 && c.job_samples >= 2 {
                    if c.jobs.len() >= 40 {
                        c.jobs.pop_front();
                    }
                    c.jobs.push_back(Job {
                        task: c.previous_task,
                        seconds: ((now - c.task_since).max(0) / 1000) as u64,
                        samples: c.job_samples,
                        peak_cpu: c.job_peak,
                    });
                }
                self.center.previous_task = m.task;
                self.center.task_since = m.at;
                self.center.job_samples = 0;
                self.center.job_peak = 0.;
            }
            if !m.gap && m.renderer.is_some() {
                if self.center.last_render == 0 {
                    self.center.last_render = m.at;
                }
            } else {
                self.center.last_render = 0;
            }
            self.center.job_samples += 1;
            self.center.job_peak = self.center.job_peak.max(m.other_cpu);
            if let Some(l) = &mut self.tune.live {
                if m.gap {
                    if self.saved.center.managed() {
                        l.stream.activity.interrupt();
                        l.governor.reset_window();
                    }
                    if let Some(lab) = &mut l.lab {
                        lab.reset();
                    }
                }
                if self.saved.center.managed() && m.task != Task::Game {
                    l.note_focus(if m.task == Task::Away { Some(false) } else { None });
                }
                self.center.flight.push(m.clone());
            }
            self.center.latest = m;
        }
    }
    pub(super) fn meter_tick(&mut self) {
        if !self.saved.center.collecting() {
            return;
        }
        let now = mono_ms();
        if self.center.worker.is_none() {
            self.center.worker = meter::Worker::spawn();
        }
        self.collect_readings(now);
        let req = meter::Request {
            at: now,
            epoch: self.center.epoch,
            pid: self.center.pid,
            marked: self.center.marked,
            games: self.game_names.iter().cloned().collect(),
        };
        if !self.center.worker.as_ref().is_some_and(|w| w.submit(req)) {
            self.center.worker = None;
            self.center.invalidate();
            self.center.note = "Counter worker unavailable".into();
        }
        self.center_timer();
        self.workload_controls(now);
        if self.center.interval > 1000 && self.auto_session.is_none() {
            self.set_timer(TIMER_PICKUP, 500);
        }
    }
    pub(super) fn pickup_tick(&mut self) {
        self.kill_timer(TIMER_PICKUP);
        self.collect_readings(mono_ms());
        if self.auto_session.is_none() && self.render_to_cool().is_some() {
            self.auto_cpu_tick();
        }
    }
    pub(super) fn record_frames(&mut self) {
        if !self.saved.center.collecting() {
            return;
        }
        if let Some(l) = &self.tune.live {
            let ev = l.stream.activity.events();
            let from = self.center.event_count.saturating_sub(1).min(ev.len());
            for h in &ev[from..] {
                self.center.flight.capture(h.offset_ms, h.offset_ms + (h.span_us / 1000) as i64);
            }
            self.center.event_count = ev.len();
        }
    }
}
impl App {
    /// Called on the window thread by the foreground event hook. Never wait
    /// for a counters sample to give the session's RTSS limit back to the game.
    pub(super) fn foreground_changed(&mut self, event_pid: Option<u32>) {
        if self.center.readonly || (self.center.pid == 0 && self.center.owner.active.is_none()) {
            return;
        }
        if self.center.owner.foreground(mono_ms(), self.center.pid, event_pid, meter::focus()) == FpsAction::Return {
            self.undo_scene_limit();
        }
    }
    pub(super) fn undo_scene_limit(&mut self) -> bool {
        let file = super::limiter::temporary_path();
        if self.center.owner.active.is_none() && matches!(file.try_exists(), Ok(false)) {
            self.center.owner.pause_until = 0;
            return true;
        }
        match super::limiter::undo_temporary(self.tools.path(Tool::Rtss)) {
            Ok(msg) => {
                let external =
                    msg.ends_with(" · external FPS change kept") || msg.ends_with(" · externally removed profile left alone");
                if !msg.is_empty() {
                    logf!("Scene limit: {msg}");
                    let reason = if external { "Manual FPS change kept" } else { "Temporary limit restored" };
                    self.fps_log(None, reason);
                    self.center.note = reason.into();
                }
                if external {
                    self.center.owner.refused = true;
                }
                self.center.owner.active = None;
                self.center.owner.pause_until = 0;
                self.center.owner.away_since = None;
                self.center.owner.since_render = None;
                true
            }
            Err(e) => {
                self.center.note = "FPS recovery pending".into();
                self.fps_log(None, "FPS recovery pending");
                self.center.owner.pause_until = mono_ms() + 10000;
                logf!("Workload restore pending: {e}");
                false
            }
        }
    }
    pub(super) fn meter_transition(&mut self) {
        self.undo_scene_limit();
        self.center.invalidate();
        self.center.marked = false;
        if let Some(l) = &mut self.tune.live {
            if self.saved.center.managed() {
                l.stream.gap();
                l.note_focus(None);
            }
            if let Some(lab) = &mut l.lab {
                lab.reset();
            }
        }
    }
    /// The render whose CPU speed is held now, when no listed game runs.
    pub(super) fn render_to_cool(&self) -> Option<String> {
        let o = self.saved.center;
        if !(o.managed() && o.keep_render_awake) {
            return None;
        }
        let held = self.auto_session.as_ref().filter(|_| self.center.cooling).map(|s| s.game.as_str());
        self.center.latest.render_to_cool(mono_ms(), self.center.last_render, held)
    }
    fn workload_controls(&mut self, now: i64) {
        let o = self.saved.center;
        if !o.managed() {
            return;
        }
        let s = &self.center.latest;
        let active = !self.active && !self.releasing && !self.display_off && !self.protected_sleep && super::power::on_ac();
        if o.keep_render_awake
            && !self.active
            && !self.protected_sleep
            && !self.releasing
            && s.ac == Some(true)
            && super::power::on_ac()
            && now - s.at < 6500
            && !s.gap
            && s.renderer.is_some()
            && self.center.last_render > 0
            && s.at - self.center.last_render >= 10000
        {
            // Pulse only the system idle timer. Never turn on a display or leave a persistent request.
            unsafe {
                windows_sys::Win32::System::Power::SetThreadExecutionState(windows_sys::Win32::System::Power::ES_SYSTEM_REQUIRED);
            }
        }
        let game = self.tune.game.clone();
        // The timer also works when the hook is unavailable. Compare game vs.
        // background rather than the identities of unrelated desktop apps.
        let front = meter::focus();
        if self.center.owner.foreground(now, self.center.pid, None, front) == FpsAction::Return {
            self.undo_scene_limit();
            return;
        }
        let valid = active
            && front.is_some()
            && same_game_focus(self.center.pid, s.front, front)
            && !self.center.cpu_lock
            && self.session_verified
            && !self.tune.prefs.monitor_only
            && self.tune.prefs.generation <= 1
            && self.tune.pending
            && !game.is_empty()
            && self.tune.status.starts_with("RTSS profile verified")
            && s.game.as_ref().is_some_and(|p| p.name == game && p.pid == self.center.pid);
        let goal = self.tune.prefs.target();
        let decision = self.center.owner.decide(now, s, o, goal, valid);
        match decision {
            FpsAction::Keep => {}
            FpsAction::Return => {
                self.undo_scene_limit();
            }
            FpsAction::Reduce(fps) => {
                let Some(p) = &s.game else { return };
                if !super::power::balanced_active().unwrap_or(false)
                    || !meter::same_process(p.pid, p.born)
                    || !self.tools.rtss_ready()
                    || !same_game_focus(p.pid, s.front, meter::focus())
                {
                    return;
                }
                match super::limiter::temporary(self.tools.path(Tool::Rtss), &game, goal, fps) {
                    Ok(msg) if msg.starts_with("RTSS profile verified") => {
                        self.fps_log(Some(fps), "Temporary FPS limit verified");
                        self.center.owner.active = Some(fps);
                        self.center.note = "Temporary FPS limit verified".into();
                        logf!("Temporary RTSS goal for {game}: {fps} FPS");
                        if let Some(l) = &mut self.tune.live {
                            l.governor.reset_window();
                            if let Some(lab) = &mut l.lab {
                                lab.reset();
                            }
                        }
                        // Focus may have changed during RTSS verification.
                        self.foreground_changed(None);
                    }
                    _ => {
                        self.fps_log(Some(fps), "No verified limit change");
                        self.center.owner.refused = true;
                        self.center.note = "No verified limit change".into();
                        self.undo_scene_limit();
                    }
                }
            }
        }
    }
}
impl App {
    fn fps_log(&mut self, change: Option<u32>, reason: &str) {
        let c = &self.center;
        if !self.saved.center.collecting() || self.tune.live.is_none() {
            return;
        }
        self.push_decision(Decision {
            at: (mono_ms() - c.origin).max(0),
            epoch: c.epoch,
            fps_change: change,
            fps_outcome: reason.into(),
            task: c.latest.task,
            load: c.latest.load,
            ..Default::default()
        });
    }
    fn push_decision(&mut self, d: Decision) {
        let c = &mut self.center;
        if c.decisions.len() >= 2048 {
            c.decisions.pop_front();
            c.flight.dropped += 1;
        }
        c.decisions.push_back(d);
    }
    pub(super) fn decision(&mut self, x: &SensorSample, old: u32, next: u32, reason: &str) {
        if !self.saved.center.collecting() {
            return;
        }
        let Some(live) = &self.tune.live else { return };
        let Some(lab) = &live.lab else { return };
        let now = mono_ms();
        let c = &self.center;
        let s = &c.latest;
        let ok = s.fresh(now);
        let why = if next < old && !lab.in_trial() {
            "Heat protection"
        } else if reason == "heat-passed" {
            "Heat passed"
        } else if !ok || !lab.eligible {
            if live.workload.external() {
                "External workload"
            } else {
                "Insufficient data"
            }
        } else {
            lab.why
        };
        let suggested = if !ok || !lab.eligible || lab.proposed == 0 { old.min(next) } else { lab.proposed };
        self.push_decision(Decision {
            at: (now - c.origin).max(0),
            epoch: c.epoch,
            task: if ok { s.task } else { Task::Unknown },
            load: live.workload,
            old,
            proposed: suggested,
            requested: next,
            fps_change: None,
            fps_outcome: String::new(),
            verified: if old == next && self.session_verified { Some(old) } else { None },
            reason: why.into(),
            outcome: if next == old { "Held" } else { "Pending" }.into(),
            source_age_ms: (s.seq > 0).then_some(now - s.at),
            measured_fps: x.game_fps(&self.tune.game),
            cpu_c: (x.temp > 0. && x.temp.is_finite()).then_some(x.temp),
            predicted_c: lab.predictor.current,
        });
    }
    pub(super) fn decision_result(&mut self, n: Option<u32>, result: &str) {
        if let Some(d) = self.center.decisions.back_mut().filter(|d| d.outcome == "Pending") {
            d.verified = n;
            d.outcome = result.into();
            self.center.applied += u32::from(n.is_some());
        }
    }
    pub(super) fn finish_center(&mut self, rep: &mut Report, live: &Live) {
        let Some(summary) = rep.insights.as_mut().and_then(|a| a.center.as_mut()) else {
            return;
        };
        let capabilities = self.capabilities();
        let c = &mut self.center;
        summary.decisions = c.decisions.len() as u32;
        summary.applied = c.applied;
        let (cpu, dt, mem) = super::setup_check::own_use();
        if let Some((base, start, _)) = c.last_cpu.filter(|(b, t, _)| *b <= cpu && *t > 0 && dt > *t) {
            summary.budget_cpu =
                Some((cpu - base) as f64 * 100. / (dt - start) as f64 / super::setup_check::cpu_threads().max(1) as f64);
        }
        summary.private_mb = (mem > 0).then_some(mem as f64 / 1048576.);
        c.last = Some(summary.clone());
        let data = Record {
            version: 15,
            capabilities,
            start_unix: rep.start,
            game: rep.game.clone(),
            summary: c.last.clone(),
            events: episodes(live.stream.activity.events(), 1500),
            decisions: c.decisions.iter().cloned().collect(),
            windows: std::mem::take(&mut c.flight.selected),
            dropped: c.flight.dropped,
            markers: c.flight.marks.iter().copied().collect(),
            jobs: c.jobs.iter().cloned().collect(),
        };
        if !save_record("last-control.json", &data) {
            c.note = "Session trace could not be saved".into();
            logf!("V15 session write failed");
        }
    }
    fn preview_record(&mut self) {
        let mut data =
            read_record().unwrap_or_else(|| Record { version: 15, summary: self.center.last.clone(), ..Default::default() });
        data.jobs = self.center.jobs.iter().cloned().collect();
        data.sanitize(self.saved.center.private_export_names);
        self.center.export = Some(data);
        self.center.preview = true;
    }
    fn export_record(&mut self) {
        let Some(data) = self.center.export.take() else { return };
        self.center.note =
            if save_record("Victus-Diagnostics.json", &data) { "Diagnostics saved locally" } else { "Diagnostics could not be saved" }
                .into();
        self.center.preview = false;
    }
    pub(super) fn center_action(&mut self, a: Action) {
        use Action::*;
        let c = &mut self.center;
        match a {
            Overview | Device | Analysis | Diagnostics => {
                self.ui.page = Some(crate::ui::Page::Center);
                self.ui.open = None;
                self.ui.hover = None;
                c.tab = match a {
                    Device => 1,
                    Analysis => 2,
                    Diagnostics => 3,
                    _ => 0,
                };
                c.preview = false;
                c.export = None;
                return;
            }
            _ if c.readonly => return,
            Preview => {
                self.preview_record();
                return;
            }
            Export if c.preview => {
                self.export_record();
                return;
            }
            Mark if self.saved.center.collecting() => {
                c.marked = !c.marked;
                c.flight.mark(mono_ms(), c.marked);
                c.invalidate();
                if let Some(l) = &mut self.tune.live {
                    if self.saved.center.managed() {
                        l.governor.reset_window();
                    }
                    if let Some(lab) = &mut l.lab {
                        lab.reset();
                    }
                }
                self.center_timer();
                self.meter_tick();
                return;
            }
            Recheck => {
                if self.auto_session.is_none() {
                    self.check_setup();
                } else {
                    self.center.note = "Finish the game before checking compatibility".into();
                }
                return;
            }
            _ => {}
        }
        let old = self.saved.center;
        let mut next = old;
        match a {
            Observe => next.mode = Mode::Observe,
            Managed => next.mode = Mode::Managed,
            Legacy => next.mode = Mode::Legacy,
            Safe => next.mode = Mode::Safe,
            Priority(p) => next.priority = p,
            Background => next.background_limit = !old.background_limit,
            Work => next.keep_render_awake = !old.keep_render_awake,
            Privacy => next.private_export_names = !old.private_export_names,
            _ => return,
        }
        if next == old {
            return;
        }
        self.saved.center = next;
        if self.save_settings().is_err() {
            self.saved.center = old;
            self.center.note = "Could not save changes".into();
            return;
        }
        self.center.preview = false;
        self.center.export = None;
        if a == Privacy {
            return;
        }
        self.center.note.clear();
        self.meter_transition();
        if let Some(l) = &mut self.tune.live {
            l.ctx.mixed = true;
            l.learned = None;
            l.governor.reset_window();
            if next.collecting() {
                let lab = l.lab.get_or_insert_with(|| Lab::new(next, Default::default(), None));
                lab.options = next;
                lab.reset();
            } else {
                l.lab = None;
            }
        }
        if next.mode == Mode::Safe {
            self.sync_omen(Some(""));
            self.restore_limit();
            if self.finish_auto_session().is_err() {
                self.center.note = "CPU recovery pending".into();
            }
        }
        if old.mode == Mode::Safe || next.mode == Mode::Safe {
            self.configure_standby();
            self.rest_configure();
        }
        self.center_timer();
        self.update_auto_timer();
        self.meter_tick();
    }
}
fn save_record(name: &str, data: &Record) -> bool {
    serde_json::to_vec(data).is_ok_and(|v| write_atomic(&root().join(name), &v).is_ok())
}
fn read_record() -> Option<Record> {
    let path = root().join("last-control.json");
    if path.metadata().ok()?.len() > 24 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice::<Record>(&std::fs::read(path).ok()?).ok().filter(|x| x.version == 15)
}
impl App {
    pub(super) fn center_panel(&self) -> Panel {
        if self.ui.page() != crate::ui::Page::Center {
            return Panel::default();
        }
        let c = &self.center;
        let s = &c.latest;
        let now = mono_ms();
        let age = (s.seq != 0).then_some(now - s.at);
        let stale = age.is_none_or(|v| v < 0 || v > i64::from(c.interval) + 1650) || s.gap;
        let mut panel = Panel {
            options: self.saved.center,
            tab: c.tab,
            marked: c.marked,
            note: c.note.clone(),
            age,
            stale,
            latest: if stale { Snapshot::default() } else { s.clone() },
            summary: c.last.clone(),
            decision: c.decisions.iter().rev().find(|x| x.old > 0).cloned(),
            export_counts: c.export.as_ref().map(|r| [r.events.len(), r.windows.len(), r.decisions.len()]).unwrap_or_default(),
            elapsed: if c.task_since > 0 && !stale { (now - c.task_since).max(0) as u64 / 1000 } else { 0 },
            preview: c.preview,
            readonly: c.readonly,
            label: self
                .reports
                .iter()
                .rev()
                .find(|r| r.insights.as_ref().is_some_and(|a| a.center.is_some()))
                .map(|r| r.game.clone())
                .unwrap_or_default(),
            active: c.owner.active,
            background_remaining_secs: c.owner.background_remaining_secs(now),
            setup: self.setup.checked.clone(),
            work_history: c.jobs.iter().rev().take(2).cloned().collect(),
            ..Default::default()
        };
        if c.tab == 1 {
            panel.capabilities = self.capabilities();
        }
        panel
    }
    fn capabilities(&self) -> Vec<Capability> {
        let c = &self.center;
        let s = &c.latest;
        let now = mono_ms();
        let age = (s.seq != 0).then_some(now - s.at);
        let stale = age.is_none_or(|v| v < 0 || v > i64::from(c.interval) + 1650) || s.gap;
        let mut items = Vec::new();
        let mut row = |name: &str, src: &str, ask: String, got: String, ok: bool, owned: bool, age: Option<i64>, reason: &str| {
            items.push(Capability {
                resource: name.into(),
                source: src.into(),
                requested: ask,
                observed: got,
                verified: ok,
                state: if !reason.is_empty() {
                    reason
                } else if ok {
                    "Verified"
                } else {
                    "Unconfirmed"
                }
                .into(),
                error: if matches!(reason, "Conflict" | "Unconfirmed") { reason.into() } else { String::new() },
                age_ms: age,
                restorable: owned,
            });
        };
        let opt = self.auto_session.as_ref();
        let elapsed = (c.last_sensor > 0).then_some(now - c.last_sensor);
        let x = self.last_session_sample.as_ref().filter(|_| elapsed.is_some_and(|t| (0..=9000).contains(&t)));
        let cpu = opt.map(|v| format!("{} MHz", v.target[0])).unwrap_or_default();
        let checked = (c.last_verify > 0).then_some(now - c.last_verify);
        let valid = opt.is_some() && self.session_verified && !c.cpu_lock && checked.is_some_and(|age| (0..=8000).contains(&age));
        row(
            "CPU cap",
            "Windows",
            cpu,
            if valid { opt.map(|v| format!("{} MHz", v.target[0])).unwrap_or_default() } else { String::new() },
            valid,
            opt.is_some(),
            checked,
            if c.cpu_lock {
                "Conflict"
            } else if opt.is_none() {
                "Idle"
            } else if valid {
                "Last check"
            } else {
                "Unconfirmed"
            },
        );
        let freq = |v: f64| {
            if v > 0. && v.is_finite() {
                format!("{v:.0}")
            } else {
                "—".into()
            }
        };
        let clocks = x
            .filter(|x| x.p_clock > 0. || x.e_clock > 0.)
            .map(|x| format!("{} / {} MHz", freq(x.p_clock), freq(x.e_clock)))
            .unwrap_or_default();
        row("P / E", "HWiNFO", "".into(), clocks.clone(), !clocks.is_empty(), false, elapsed, "Read only");
        let fps =
            c.decisions.back().and_then(|d| d.measured_fps).filter(|_| x.is_some()).map(|n| format!("{n:.1} FPS")).unwrap_or_default();
        let has_goal = !self.tune.game.is_empty();
        let active = has_goal && self.tune.pending && self.tune.status.starts_with("RTSS profile verified") && !c.owner.refused;
        row(
            "Frame rate",
            "RTSS",
            if has_goal { format!("{} FPS", c.owner.active.unwrap_or_else(|| self.tune.prefs.target())) } else { String::new() },
            fps,
            active,
            self.tune.pending,
            elapsed,
            if active {
                "Profile verified"
            } else if c.owner.refused {
                "Conflict"
            } else {
                "Measure only"
            },
        );
        let v = self.omen.session_label();
        let verified = v == "Performance" && !self.omen.warning && !self.omen.busy;
        row(
            "OMEN",
            "HP",
            if self.omen.requested() {
                "Performance".into()
            } else if self.omen.why().is_empty() {
                "Manual".into()
            } else {
                "Balanced".into()
            },
            if verified { v } else { "Unconfirmed".into() },
            verified,
            verified,
            None,
            if verified { "UI only" } else { "Manual" },
        );
        row(
            "GPU engines",
            "Windows PDH",
            "".into(),
            if s.valid_gpu && !stale {
                format!("{}%", freq(s.game.as_ref().and_then(|g| g.gpu).unwrap_or_default()))
            } else {
                String::new()
            },
            !stale && s.valid_gpu,
            false,
            age,
            "Read only",
        );
        let batt =
            self.reports.iter().rev().find_map(|r| r.battery.as_ref()?.full_wh).map(|v| format!("{v:.1} Wh")).unwrap_or_default();
        row("Battery", "Windows", "".into(), batt.clone(), !batt.is_empty(), false, None, "Last session");
        row("Fan control", "HP", "".into(), "Manual".into(), false, false, None, "OEM only");
        items
    }
    pub(super) fn save_capabilities(&self) {
        if !self.center.readonly && self.saved.center.collecting() {
            if let Ok(json) = serde_json::to_vec_pretty(&self.capabilities()) {
                let _ = write_atomic(&root().join("device-status.json"), &json);
            }
        }
    }
}
