//! Coordination on the existing window thread. Settings are frozen when a game
//! starts. The RTSS journal is independent of CPU power and HWiNFO availability.
use super::{
    app::{root, App, TIMER_FRAMES},
    limiter,
    sys::{mono_ms, utc_offset_min},
};
use crate::{
    logf,
    policy::{
        auto_profile::AutoProfileConfig,
        game_tools::{Flags, Tool},
        sample::SensorSample,
        tuning::{self, Context, Key, Live, Preferences},
    },
};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};

#[derive(Default)]
pub(super) struct Runtime {
    pub game: String,
    pub prefs: Preferences,
    pub status: String,
    pub status_game: String,
    pub live: Option<Live>,
    pub pending: bool,
    pub fallback: bool,
    missing: u32,
    pids: Vec<u32>,
    scan_ms: i64,
}
fn mode() -> String {
    unsafe {
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 {
            return "Display unknown".into();
        }
        format!("{} × {} · {} Hz", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency)
    }
}

/// A named process can be open behind another application. A missing or
/// ambiguous foreground identity is excluded from performance learning.
fn in_front(pids: &[u32]) -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    if pids.len() != 1 || pids[0] == 0 {
        return None;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    }
    (pid != 0).then(|| pid == pids[0])
}
impl App {
    /// A listed game in front: with a controller, neither mouse nor keyboard moves.
    pub(super) fn game_in_front(&self) -> bool {
        !self.center.cooling && self.auto_session.is_some() && in_front(&self.tune.pids) == Some(true)
    }
    pub(super) fn active_preferences(&self, name: &str) -> Preferences {
        if !self.tune.game.is_empty() && (name.is_empty() || self.tune.game == name) {
            self.tune.prefs
        } else {
            self.saved.prefs(name)
        }
    }
    pub(super) fn toggle_fc5(&mut self) {
        if !self.selected_game.and_then(|i| self.sorted_games().get(i).cloned()).is_some_and(|g| g == crate::settings::FC5) {
            return;
        }
        if self.auto_session.is_some() || self.omen.monitoring() || !self.scan_games().is_ok_and(|s| s.0.is_empty()) {
            self.alert("Close listed games and wait for recovery before changing this preset.");
            return;
        }
        let before = self.saved.clone();
        if let Err(e) = self.saved.toggle_fc5().and_then(|()| self.save_settings()) {
            self.saved = before;
            self.alert(format!("Cannot save tuning. {e}"));
            return;
        }
        let active = self.saved.fc5_backup.is_some();
        logf!("Far Cry 5 preset: enabled={active}. Global profile and OMEN switch unchanged.");
        // Keep other games' drafts isolated from this named preset.
        if self.profile_game.as_deref() == Some(crate::settings::FC5) {
            let clean = self.form == self.profile_base;
            self.profile_base = crate::forms::ProfileForm::show(
                self.saved.game_profiles.get(crate::settings::FC5).unwrap_or(&self.saved.auto_profile),
            );
            if clean {
                self.form = self.profile_base;
            }
        }
        self.tune.status_game = crate::settings::FC5.into();
        self.tune.status = if active {
            "Far Cry 5 saved. Start in Balanced. Auto CPU is required for the CPU limits."
        } else {
            "Previous Far Cry 5 settings restored."
        }
        .into();
    }

    pub(super) fn tuning_pick(&mut self, k: Key, i: usize) {
        let Some(game) = self.selected_game.and_then(|id| self.sorted_games().get(id).cloned()) else {
            return;
        };
        let before = self.saved.tuning.clone();
        let mut p = self.saved.prefs(&game);
        p.set(k, i);
        self.saved.tuning.insert(game.clone(), p);
        if let Err(e) = self.save_settings() {
            self.saved.tuning = before;
            self.alert(format!("Cannot save tuning. {e}"));
            return;
        }
        // Companion policy only starts or closes tools, so the running game follows it at once.
        // Every other preference stays frozen until the game closes.
        if k == Key::Tools && self.tune.game == game && self.tune.prefs.tools != p.tools {
            self.tune.prefs.tools = p.tools;
            if let Some(l) = &mut self.tune.live {
                l.ctx.mixed = true;
            }
            logf!("Companion policy for {game} changed during play: {}", p.label(Key::Tools));
            self.sync_tool_settings();
        }
    }
    /// What NVIDIA App sets for a game; its global settings for one added since the last reading.
    pub(super) fn nvidia(&self, game: &str) -> Option<crate::policy::nvidia::Nvidia> {
        let read = &self.setup.nvidia;
        read.get(game).or_else(|| read.get(crate::win::nvidia::OTHERS)).copied()
    }
    /// The game's settings for play. Frames that NVIDIA App stops are no reason for more CPU speed
    /// or OMEN Performance, so its stricter limit becomes the goal.
    pub(super) fn play_prefs(&self, game: &str) -> Preferences {
        let mut p = self.saved.prefs(game);
        if p.multiple() == 1 {
            let chosen = self.saved.tuning.get(game).map(|t| t.fps);
            p.fps = crate::policy::nvidia::goal(chosen, self.nvidia(game).and_then(|n| n.fps), p.fps);
        }
        p
    }
    pub(super) fn suggestion(&self, game: &str) -> crate::policy::suggest::Verdict {
        crate::policy::suggest::suggest(&self.reports, game, self.saved.prefs(game), self.nvidia(game))
    }
    /// The last game played, when its goal has a better one.
    pub(super) fn better_goal(&self) -> Option<String> {
        use crate::policy::suggest::Verdict;
        let g = &self.reports.last()?.game;
        let p = self.saved.prefs(g);
        let found = self.saved.rtss_games && !p.monitor_only && matches!(self.suggestion(g), Verdict::Set { .. });
        (found && self.sorted_games().contains(g)).then(|| g.clone())
    }
    /// The goal suggested for the selected game, saved like a pick from the list.
    pub(super) fn apply_suggestion(&mut self) {
        use crate::policy::suggest::Verdict;
        let Some(game) = self.selected_game.and_then(|id| self.sorted_games().get(id).cloned()) else {
            return;
        };
        let mut p = self.saved.prefs(&game);
        let Verdict::Set { fps, why } = self.suggestion(&game) else { return };
        logf!("Suggestion applied: {game} · {} to {fps} FPS · {why}", p.fps);
        p.fps = fps;
        self.tuning_pick(Key::Goal, p.index(Key::Goal));
    }
    pub(super) fn restore_limit(&mut self) {
        if !self.undo_scene_limit() {
            self.tune.pending = true;
            return;
        }
        let path = self.tools.path(Tool::Rtss);
        match limiter::restore(path) {
            Ok(s) if !s.is_empty() => {
                logf!("FPS control: {s}");
                self.tune.status = s;
                self.tune.pending = false;
            }
            Ok(_) => {
                self.tune.pending = false;
            }
            Err(e) => {
                self.tune.status = format!("RTSS restore pending. {e}");
                self.tune.pending = true;
                logf!("FPS control: {}", self.tune.status);
            }
        }
    }
    pub(super) fn planned_tools(&self, name: &str) -> Flags {
        let fallback = self.tune.fallback && (self.tune.game == name || name.is_empty());
        let prefs = self.active_preferences(name);
        let mut flags = prefs.flags(self.saved.game_tools(), fallback);
        // Eco + MSI names Afterburner for this game, so it starts whatever its settings are.
        flags[Tool::Afterburner.i()] &= prefs.tools == 3 || !self.tools.msi_idle;
        flags
    }
    /// Called before issuing close requests or starting a different game.
    pub(super) fn sync_limit(&mut self, name: &str, enabled: Flags, ending: bool) {
        if !self.tune.game.is_empty()
            && (ending || (!name.is_empty() && self.tune.game != name) || !enabled[Tool::Rtss.i()] && self.tune.pending)
        {
            self.restore_limit();
            self.tune.game.clear();
            self.tune.missing = 0;
            self.tune.fallback = false;
        }
        if self.saved.center.mode == crate::policy::center::Mode::Safe || (self.saved.center.managed() && !super::power::on_ac()) {
            return;
        }
        if name.is_empty() || ending {
            return;
        }
        const WAIT_FOR_RTSS: &str = "RTSS unavailable · measuring only";
        if name != self.tune.game {
            self.tune.game = name.into();
            self.tune.status_game = name.into();
            self.tune.prefs = self.play_prefs(name);
            if self.tune.prefs.fps != self.saved.prefs(name).fps {
                logf!("FPS control: {name} follows NVIDIA App's limit of {} FPS.", self.tune.prefs.fps);
            }
            self.tune.missing = 0;
            self.tune.fallback = false;
        } else if self.tune.status != WAIT_FOR_RTSS || !enabled[Tool::Rtss.i()] || !self.tools.rtss_ready() {
            // A late or manually opened RTSS can still serve this session.
            // A failed profile write, however, must not repeat every scan.
            return;
        }
        let p = self.tune.prefs;
        if self.tune.pending {
            return;
        }
        self.tune.status = if p.monitor_only {
            "Measure only".into()
        } else if !enabled[Tool::Rtss.i()] {
            "RTSS disabled".into()
        } else if !self.tools.rtss_ready() {
            WAIT_FOR_RTSS.into()
        } else {
            let exe = self.tools.path(Tool::Rtss);
            match limiter::apply(exe, name, p.target()) {
                Ok(msg) => msg,
                Err(e) => format!("Measuring only · {e}"),
            }
        };
        self.tune.pending = limiter::journal().exists();
        if let Some(live) = &mut self.tune.live {
            if live.ctx.limit != self.tune.status {
                live.ctx.mixed = true;
                live.learned = None;
            }
        }
        logf!("FPS control: {name} · {} · target {} · FG factor {}", self.tune.status, p.fps, p.multiple());
    }
    pub(super) fn prepare_analysis(&self, game: &str, cpu: AutoProfileConfig) -> Live {
        let prefs = self.active_preferences(game);
        let driver = self
            .setup
            .facts
            .iter()
            .find(|f| f.key == "gpu.driver")
            .and_then(|f| f.compared.clone())
            .unwrap_or_else(|| "Driver unknown".into());
        let limit = if self.tune.game == game { self.tune.status.clone() } else { "Tools off".into() };
        let ctx = Context {
            prefs,
            display: mode(),
            driver,
            plan: "Balanced AC".into(),
            omen: self.omen_label(game),
            cpu,
            limit,
            mixed: false,
        };
        use crate::policy::center::{prior, Lab};
        let options = self.saved.center;
        let (fit, proven) = prior(&self.reports, game, &ctx, options.priority);
        let best = if options.managed() { proven } else { tuning::efficient(&self.reports, game, &ctx) };
        logf!("Session context: {game} · {} · matched ceiling {:?} MHz", ctx.name(), best);
        let mut live = Live::new(ctx, best);
        if options.collecting() {
            live.lab = Some(Lab::new(options, fit, proven));
        }
        if let Some(prev) = self
            .reports
            .iter()
            .rev()
            .filter(|r| r.game == game)
            .filter_map(|r| r.insights.as_ref())
            .find(|r| live.ctx.matches(&r.context) && !r.disagreement())
        {
            live.governor.remember(&prev.tests);
        }
        live
    }
    pub(super) fn start_analysis(&mut self, mut live: Live) {
        let prefs = live.ctx.prefs;
        let now = mono_ms();
        self.center_start(now);
        live.stream.activity.begin(now);
        self.tune.live = Some(live);
        self.tune.pids.clear();
        if !prefs.polls_only && self.saved.rtss_games && !self.set_timer(TIMER_FRAMES, 1000) {
            logf!("Frame timer unavailable. Sensor polls only.")
        }
    }
    pub(super) fn for_frames(&mut self, pids: &[u32]) {
        self.monitor_pids(pids);
        self.tune.pids = pids.to_vec();
        self.tune.scan_ms = mono_ms();
    }
    pub(super) fn frames_tick(&mut self) {
        let (Some(s), Some(live)) = (&self.auto_session, &mut self.tune.live) else {
            return;
        };
        let now = mono_ms();
        if self.active
            || self.releasing
            || self.display_off
            || !self.saved.rtss_games
            || now - self.tune.scan_ms > 6500
            || self.tune.pids.len() != 1
        {
            live.stream.gap();
            return;
        }
        let focus = in_front(&self.tune.pids);
        live.note_focus(focus);
        let snap = super::rtss::frames(&s.game, &self.tune.pids);
        live.stream.poll(now, snap, live.ctx.prefs.target());
        self.record_frames();
    }
    pub(super) fn observe_game(&mut self, game: &str, sample: &SensorSample, cap: u32) {
        if let Some(live) = &mut self.tune.live {
            let now = mono_ms();
            live.workload = self.center.input(now);
            live.rival = self.center.latest.rival();
            if sample.temp.is_finite() && sample.temp > 0. {
                self.center.last_sensor = now;
            }
            let focus = in_front(&self.tune.pids);
            live.observe_focus(sample, game, cap, focus);
            if !self.tune.fallback && live.ctx.prefs.tools != 0 && live.ctx.prefs.polls_only && live.ctx.prefs.monitor_only {
                if sample.game_fps(game).is_some() {
                    self.tune.missing = 0;
                } else {
                    self.tune.missing += 1
                }
                if self.tune.missing >= 6 && self.saved.rtss_games {
                    self.tune.fallback = true;
                    logf!("Eco: enabling RTSS fallback after six missing game FPS readings.");
                }
            }
            self.omen_measure(game, sample, focus);
        }
    }
    pub(super) fn write_review(&self, game: &str) {
        let v = tuning::review(&self.reports, game, utc_offset_min());
        if let Err(e) = crate::store::write_atomic(&root().join("last-session.txt"), v.text(game).as_bytes()) {
            logf!("Session text could not be saved ({e})");
        }
        if let crate::policy::suggest::Verdict::Set { fps, why } = self.suggestion(game) {
            logf!("Suggestion for {game}: {fps} FPS. {why}");
        }
        logf!("Session review: {} | {} | {} | {} | {}", v.frames, v.hitches, v.memory, v.vs, v.advice.replace('\n', " "));
    }
}
