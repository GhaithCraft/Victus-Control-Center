//! Automatic game profiles and everything around them (auto_cpu_windows.go,
//! auto_profile_windows.go, adaptive_windows.go, thermal_windows.go, hwinfo_launch_windows.go,
//! hwinfo_check_windows.go): the game library, the Auto tick, game sessions with their
//! recovery file, the adaptive engine, manual CPU profiles, HWiNFO start and Check sensors.

use crate::forms::{self, cap_name, ProfileForm, PRESETS};
use crate::logf;
use crate::policy::adaptive::{probe_wait, ControlConfig, SessionStats, ThermalController, CTL_CEILING, CTL_DEAD_DOWN, CTL_RECOVER_DUTY_IN, CTL_RECOVER_MARGIN, CTL_SAFE_MARGIN, GUARD_MARGIN, SOURCE_HWINFO, SOURCE_WINDOWS};
use crate::policy::game_tools::{Flags, Tool};
use crate::policy::health::{alert_notice, alerts, game_cuts_little, game_safe_cap, probe_failures, to_tell};
use crate::policy::auto_cpu::{change_game, parse_games, AutoCpuState, AutoNoticeState, DEFAULT_GAMES};
use crate::policy::auto_profile::{apply_profile, choose_game, game_profile, new_auto_session, AutoProfileConfig, AutoProfileSession, ProfileStore};
use crate::policy::builtin_sensors::{effective_target, hwinfo_starting, merge_calibration, pick_source, wait_reason, Calibrator, HWINFO_STARTING, SOURCE_NONE};
use crate::policy::cpu_topology::{ClockCheck, I7_13700H};
use crate::policy::hwinfo_check::HwinfoCheck;
use crate::policy::hwinfo_launch::{check_hwinfo_choice, choose_hwinfo_path, hwinfo_plan, hwinfo_test_message, valid_hwinfo_start, HwinfoEvent, HwinfoTestResult, HWINFO_START_LABELS, HWINFO_TEST_WAIT, HWINFO_WITH_APP};
use crate::policy::sample::SensorSample;
use crate::policy::session_report::{gpu_strain, keep, Extras, Recorder, Report};
use crate::policy::sensors::{fps_source, metric, read_for_game};
use crate::policy::thermal::{apply_thermal, thermal_preset, ThermalStore};
use crate::policy::{format_clock, Ms};
use crate::store::write_atomic;
use crate::ui::{Btn, Page};
use crate::win::app::{root, session_path, App, Effect, Then, TIMER_AUTO_CPU, TIMER_HWINFO_TEST};
use crate::win::builtin::{Nvml, PdhQuery};
use crate::win::hwinfo::{self, file_exists, installed, process_age, process_info, process_path, read_shared_memory, unix_secs};
use crate::win::power::{balanced_active, on_ac, WindowsProfile, WindowsThermal};
use crate::win::sys::{from_wide, io_text, last_error_text, now_ms, utc_offset_min, Handle};
use crate::win::window::{profile_notice, quiet_notice};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextW, SetWindowTextW, MB_ICONINFORMATION, MB_ICONWARNING, MB_YESNO};

impl App {
    pub fn auto_message(&mut self, s: impl Into<String>) {
        self.auto_message = s.into();
    }

    pub fn sensor_status(&mut self, s: impl Into<String>) {
        self.sensor_status = s.into();
    }

    pub fn options_status(&mut self, s: impl Into<String>) {
        self.profile_status = s.into();
    }

    // ---------------------------------------------------------------- game library

    /// At startup: the saved list, or the built-in names when it cannot be read.
    pub fn load_games(&mut self) {
        match parse_games(&self.saved.game_names) {
            Ok(m) => self.game_names = m,
            Err(_) => {
                self.saved.game_names = DEFAULT_GAMES.into();
                self.game_names = parse_games(DEFAULT_GAMES).unwrap_or_default();
                self.saved.auto_cpu = false;
            }
        }
        if self.saved.auto_cpu {
            self.auto_message("Auto enabled; checking games...");
        }
    }

    /// The running listed game Auto should serve now, "" if none.
    /// Reuse the same snapshot to verify RTSS against the live session's process IDs.
    pub(super) fn scan_games(&self) -> Result<(String, Vec<u32>, Flags), String> {
        let mut running = [false; 3];
        let mut matches = Vec::new();
        let mut ids = Vec::new();
        unsafe {
            let Some(snap) = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else {
                return Err(last_error_text());
            };
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap.0, &mut pe);
            while ok != 0 {
                let n = from_wide(&pe.szExeFile).to_lowercase();
                if let Some(tool) = Tool::from_process(&n) {
                    running[tool.i()] = true;
                } else if self.game_names.contains(&n) {
                    matches.push(n);
                    ids.push(pe.th32ProcessID);
                }
                ok = Process32NextW(snap.0, &mut pe);
            }
            if crate::win::sys::last_error() != windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES {
                return Err(last_error_text());
            }
        }
        let chosen = choose_game(&matches, &self.saved.auto_profile, &self.saved.game_profiles);
        let active = self.auto_session.as_ref().map(|s| &s.game).unwrap_or(&chosen);
        let pids = matches.iter().zip(ids).filter_map(|(n, id)| (n == active).then_some(id)).collect();
        Ok((chosen, pids, running))
    }

    /// A program filling the screen with the GPU's 3D engine busy for a minute, not in the
    /// library (12.8.0): named once, in a notification the first time ever, and in the Games
    /// page's box. Nothing is applied until it is added.
    fn look_for_game(&mut self, now: i64) {
        if self.suggested.as_ref().is_some_and(|g| self.game_names.contains(g)) {
            self.suggested = None;
        }
        let pid = crate::win::window::full_screen_pid(self.hwnd);
        if pid.is_none() {
            // Nothing fills the screen: the counters close until something does.
            self.gpu_engines = None;
        }
        let front = pid.and_then(|pid| {
            let exe = crate::policy::hwinfo_launch::win_base(&crate::win::hwinfo::process_path(pid)).to_lowercase();
            if exe.is_empty() || self.game_names.contains(&exe) {
                return None;
            }
            let busy = crate::policy::game_finder::gpu_3d(&self.gpu_engines.get_or_insert_with(crate::win::builtin::GpuEngines::open).read(pid), pid)?;
            Some((exe, busy))
        });
        let Some(exe) = self.finder.look(now, front.as_ref().map(|(e, b)| (e.as_str(), *b))) else { return };
        let busy = front.map(|f| f.1).unwrap_or_default();
        logf!("Possible game: {exe} filled the screen with the GPU's 3D engine busy ({busy:.0}% now) for a minute, and it is not in your game library. Nothing was changed; add it on the Games page to give it a profile.");
        self.suggested = Some(exe.clone());
        let mut buf = [0u16; 8];
        if unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) } == 0 {
            let w = crate::win::sys::wide(&exe);
            unsafe { SetWindowTextW(self.edit, w.as_ptr()) };
        }
        if !self.saved.suggested_games.contains(&exe) {
            self.saved.suggested_games.push(exe.clone());
            let _ = self.save_settings();
            crate::win::window::game_notice(self, &format!("Is {exe} a game?"), "It filled the screen with the GPU busy, and it is not in your game library. Click to open Games: its name is in the box. Nothing changes until you add it.");
        }
    }

    /// Saves a new game list (profiles of removed games are dropped).
    pub fn commit_games(&mut self, raw: &str) -> bool {
        let m = match parse_games(raw) {
            Ok(m) => m,
            Err(e) => {
                self.auto_message(e);
                return false;
            }
        };
        let old = self.saved.game_names.clone();
        let old_profiles = self.saved.game_profiles.clone();
        self.saved.game_profiles.retain(|n, _| m.contains(n));
        self.saved.game_names = raw.to_string();
        if let Err(e) = self.save_settings() {
            self.saved.game_names = old;
            self.saved.game_profiles = old_profiles;
            self.auto_message(format!("Could not save game library: {e}"));
            return false;
        }
        self.game_names = m;
        self.cpu_state = AutoCpuState::default();
        self.selected_game = None;
        self.auto_message("Game library saved.");
        true
    }

    fn change_games(&mut self, name: &str, remove: bool) -> bool {
        match change_game(&self.saved.game_names, name, remove) {
            Ok(raw) => self.commit_games(&raw),
            Err(e) => {
                self.auto_message(e);
                false
            }
        }
    }

    /// "Add name": the name typed in the text box.
    pub fn add_game_name(&mut self) {
        let mut buf = [0u16; 4096];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
        let name = String::from_utf16_lossy(&buf[..n]);
        if self.change_games(&name, false) {
            let empty = [0u16];
            unsafe { SetWindowTextW(self.edit, empty.as_ptr()) };
        }
    }

    /// "+ Browse EXE" finished: the file's name, nothing when cancelled, or the picker's error.
    pub fn game_picked(&mut self, r: Result<Option<String>, String>) {
        match r {
            Err(e) => self.auto_message(e),
            Ok(None) => {}
            Ok(Some(path)) => {
                let base = crate::policy::hwinfo_launch::win_base(&path).to_string();
                self.change_games(&base, false);
            }
        }
    }

    pub fn remove_game(&mut self) {
        let names = self.sorted_games();
        let Some(n) = self.selected_game.and_then(|i| names.get(i)).cloned() else {
            self.auto_message("Select a game to remove first.");
            return;
        };
        self.change_games(&n, true);
    }

    pub fn reset_games(&mut self) {
        self.effects.push(Effect::Ask(
            "Replace your game library with the six built-in names?".into(),
            "Reset game library".into(),
            MB_YESNO | MB_ICONWARNING | 0x100, // MB_DEFBUTTON2
            Then::ResetGames,
        ));
    }

    /// The Auto switch.
    pub fn toggle_auto_cpu(&mut self) {
        let old = self.saved.auto_cpu;
        self.saved.auto_cpu = !old;
        if let Err(e) = self.save_settings() {
            self.saved.auto_cpu = old;
            self.auto_message(format!("Could not save Auto: {e}"));
            return;
        }
        self.cpu_state = AutoCpuState::default();
        self.cpu_notice = AutoNoticeState::default();
        self.update_auto_timer();
        if self.saved.auto_cpu {
            self.auto_message("Auto enabled; checking games...");
            self.auto_cpu_tick();
        } else {
            if self.active || self.releasing {
                self.auto_message("Auto off. Restore deferred until pointer protection ends.");
                return;
            }
            match self.finish_auto_session() {
                Err(e) => self.auto_message(format!("Restore pending: {e}")),
                Ok(()) => self.auto_message("Auto CPU off. Game tools follow your Sensors settings."),
            }
        }
    }

    pub fn update_auto_timer(&mut self) {
        if self.saved.auto_cpu || self.auto_session.is_some() || self.uses_game_tools() {
            self.set_timer(TIMER_AUTO_CPU, 5000);
        } else {
            self.kill_timer(TIMER_AUTO_CPU);
        }
    }

    /// A manual CPU profile turns Auto off.
    pub fn auto_cpu_manual(&mut self) {
        if self.saved.auto_cpu {
            self.saved.auto_cpu = false;
            self.update_auto_timer();
            self.cpu_notice = AutoNoticeState::default();
            let _ = self.save_settings();
            self.auto_message("Auto off: manual profile selected.");
        }
    }

    /// One process snapshot for games, companion detection and RTSS PIDs.
    /// Companions work even with Auto CPU off or paused, on battery, or if
    /// a changed power plan prevents restoring a CPU profile.
    pub fn auto_cpu_tick(&mut self) {
        let now = now_ms();
        let scan = if self.uses_game_tools() {
            let result = self.scan_games();
            match &result {
                Ok((name, pids, running)) => self.sync_tools(name, pids, *running),
                Err(_) => self.tools.scan_failed(),
            }
            Some(result)
        } else { None };
        if self.active || self.releasing || (self.display_known && self.display_off) || self.cpu_paused_until.is_some_and(|t| now < t) {
            self.cpu_state = AutoCpuState::default();
            return;
        }
        if let Some(e) = self.session_error.clone() {
            self.auto_message(format!("Recovery blocked: {e}"));
            return;
        }
        if self.recovery_on_startup {
            if let Err(e) = self.finish_auto_session() {
                self.auto_message(format!("Startup restore pending: {e}"));
                return;
            }
            self.recovery_on_startup = false;
        }
        if !self.saved.auto_cpu {
            self.sensor_status("Idle | sensor polling off");
            if self.auto_session.is_some() {
                if let Err(e) = self.finish_auto_session() {
                    self.auto_message(format!("Restore pending: {e}"));
                }
            }
            return;
        }
        // No CPU profile or sensor polling on battery without an AC session to restore.
        if !on_ac() && self.auto_session.is_none() {
            self.sensor_status("Battery | sensor polling off");
            self.auto_message("Auto ready: AC only");
            return;
        }
        if !matches!(balanced_active(), Ok(true)) {
            self.cpu_state = AutoCpuState::default();
            self.auto_message("Auto paused: Windows Balanced plan required.");
            return;
        }
        let (mut name, pids, _) = match scan.unwrap_or_else(|| self.scan_games()) {
            Ok(n) => n,
            Err(_) => {
                self.cpu_state = AutoCpuState::default();
                self.auto_message("Auto paused: game scan failed; profile unchanged.");
                return;
            }
        };
        if name.is_empty() {
            let Some(delay) = self.auto_session.as_ref().map(|s| s.delay_seconds) else {
                self.sensor_status("Idle | sensor polling off");
                self.look_for_game(now);
                match &self.suggested {
                    Some(g) => self.auto_message(format!("Auto ready: no listed game. {g} filled the screen with the GPU busy: if it is a game, its name is in the box above; press Add name.")),
                    None => self.auto_message("Auto ready: no listed game. No settings changed."),
                }
                return;
            };
            if !self.cpu_state.ready(now, false, delay) {
                self.auto_message(format!("Waiting {delay} seconds after last game before restore."));
                return;
            }
            if self.active || self.releasing {
                self.auto_message("Auto off. Restore deferred until pointer protection ends.");
                return;
            }
            if let Err(e) = self.finish_auto_session() {
                self.auto_message(format!("Restore pending: {e}"));
                return;
            }
            self.auto_message("Auto ready: game settings restored.");
            return;
        }
        self.cpu_state.ready(now, true, self.saved.auto_profile.delay_seconds);
        let cfg = game_profile(&name, &self.saved.auto_profile, &self.saved.game_profiles);
        if let Err(e) = self.start_auto_session(&name, &cfg) {
            self.auto_message(format!("Auto blocked: {e}"));
            return;
        }
        let s = self.auto_session.clone().expect("session");
        if !s.game.is_empty() {
            name = s.game.clone();
        }
        let count = s.count as usize;
        if self.session_verified {
            let actual = WindowsProfile.read_profile(count);
            if actual.map(|a| a != s.target).unwrap_or(true) {
                self.auto_message("Auto paused: power policy changed externally. Restore / restart Auto to resume.");
                self.sensor_status("Adaptive paused: policy conflict");
                return;
            }
        } else if let Err(e) = apply_profile(&mut WindowsProfile, count, s.target) {
            self.auto_message(format!("Auto failed: {e}"));
            logf!("Auto profile: {e}");
            return;
        }
        if !matches!(balanced_active(), Ok(true)) {
            self.auto_message("Auto paused: plan changed; success withheld.");
            return;
        }
        if !self.session_verified {
            self.session_verified = true;
            logf!("Auto game profile verified: {}; game={name}", go_values(&s.target[..count]));
            if s.notifications {
                profile_notice(self, "Gaming mode active", &format!("{name}: {}. AC CPU settings verified.", cap_name(s.target[0])));
            }
        }
        if let Err(e) = self.adjust_session(now, &pids) {
            self.auto_message(format!("Adaptive write failed: {e}"));
            return;
        }
        let s = self.auto_session.clone().expect("session");
        let v = [s.target[0], s.target[1], s.target[2]];
        self.applied = Some(v);
        self.preset = forms::preset_index(v);
        self.thermal_text = forms::thermal_describe(&self.types, v);
        let mut status = format!("Auto: {name} -> {} / boost {}", cap_name(s.target[0]), s.target[2]);
        if s.count == 5 {
            status += &format!(" / EPP {}", s.target[3]);
        }
        self.auto_message(status);
    }

    // ---------------------------------------------------------------- game sessions

    /// The recovery file of a session that did not end (the program or Windows stopped).
    pub fn load_auto_session(&mut self) {
        let b = match std::fs::read(session_path()) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                self.session_error = Some(io_text(&e));
                return;
            }
        };
        match serde_json::from_slice::<AutoProfileSession>(&b) {
            Ok(s) if s.valid() => {
                self.auto_session = Some(s);
                self.session_started = now_ms();
                self.recovery_on_startup = true;
            }
            _ => self.session_error = Some("invalid recovery file; no automatic writes".into()),
        }
    }

    fn start_auto_session(&mut self, name: &str, c: &AutoProfileConfig) -> Result<(), String> {
        if let Some(e) = &self.session_error {
            return Err(e.clone());
        }
        if self.auto_session.is_some() {
            return Ok(());
        }
        let before = WindowsProfile.read_profile(c.key_count())?;
        let mut s = new_auto_session(c, before);
        s.game = name.to_string();
        if !s.valid() {
            return Err("invalid original power settings".into());
        }
        let b = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        write_atomic(&session_path(), b.as_bytes()).map_err(|e| io_text(&e))?;
        self.auto_session = Some(s);
        self.session_started = now_ms();
        self.session_verified = false;
        let mut rec = Recorder::new(name, unix_secs(self.session_started));
        rec.own_cpu_start = Some(crate::win::setup_check::own_use().0);
        self.report = Some(rec);
        self.extras_due = 0;
        Ok(())
    }

    /// The session reports kept from earlier sessions (12.1.0).
    pub fn load_reports(&mut self) {
        if let Ok(b) = std::fs::read(reports_path()) {
            match serde_json::from_slice::<Vec<Report>>(&b) {
                Ok(r) => self.reports = r,
                Err(e) => logf!("Session reports could not be read ({e}); new ones are kept from now"),
            }
        }
    }

    /// After a session, what is worth a look (12.3.0): logged, and told in a notification that
    /// makes no sound, once until it clears. Never during play: the game has ended.
    fn health_alerts(&mut self, game: &str, notify: bool) {
        let current = alerts(&self.reports, game, utc_offset_min());
        let told: Vec<String> = std::fs::read(alerts_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let (new, keep, cleared) = to_tell(&current, &told, game);
        for k in &cleared {
            logf!("Health: no longer seen after {game}: {}", k.split('|').nth(1).unwrap_or(k));
        }
        for a in &new {
            logf!("Health alert after {game}: {}", a.text);
        }
        if keep != told {
            let saved = serde_json::to_string_pretty(&keep).map_err(|e| e.to_string()).and_then(|b| write_atomic(&alerts_path(), b.as_bytes()).map_err(|e| io_text(&e)));
            if let Err(e) = saved {
                logf!("Health alerts could not be saved: {e}");
            }
        }
        if notify {
            if let Some((title, body)) = alert_notice(game, &new) {
                quiet_notice(self, &title, &body);
            }
        }
    }

    fn save_reports(&self) {
        match serde_json::to_string_pretty(&self.reports) {
            Ok(b) => {
                if let Err(e) = write_atomic(&reports_path(), b.as_bytes()) {
                    logf!("Session reports could not be saved: {}", io_text(&e));
                }
            }
            Err(e) => logf!("Session reports could not be saved: {e}"),
        }
    }

    /// Restores the settings saved when the game session began and ends the session.
    pub fn finish_auto_session(&mut self) -> Result<(), String> {
        if let Some(e) = &self.session_error {
            return Err(e.clone());
        }
        let Some(s) = self.auto_session.clone() else { return Ok(()) };
        if !balanced_active()? {
            return Err("select Balanced to restore saved settings".into());
        }
        apply_profile(&mut WindowsProfile, s.count as usize, s.restore)?;
        if let Err(e) = std::fs::remove_file(session_path()) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("restored, but recovery file could not be removed: {}", io_text(&e)));
            }
        }
        if self.adaptive_game == Some((s.game.clone(), self.session_started)) {
            logf!(
                "Adaptive session summary (target {} C, cap {} to {}): {}{}",
                s.target_temp,
                cap_name(s.floor),
                cap_name(s.upper),
                self.adaptive_stats.summary(s.epp_assist > 0),
                self.adaptive_clocks.summary()
            );
            if let Some(latest) = self.calib.result(now_ms(), utc_offset_min()) {
                logf!("Windows sensor calibration: {}", latest.describe());
                let merged = merge_calibration(&self.saved.sensor_cal, &latest);
                if merged != self.saved.sensor_cal {
                    self.saved.sensor_cal = merged;
                    let _ = self.save_settings();
                }
            }
        }
        if let Some(mut rec) = self.report.take() {
            rec.probe = self.adaptive.probe();
            rec.battery_full_wh = self.session_battery.as_mut().and_then(|b| b.full_wh());
            rec.own_cpu_end = Some(crate::win::setup_check::own_use().0);
            rec.threads = crate::win::setup_check::cpu_threads();
            if let Some(rep) = rec.finish(unix_secs(now_ms())) {
                logf!("{}", rep.log_line());
                keep(&mut self.reports, rep);
                self.save_reports();
                self.health_alerts(&s.game, s.notifications);
            }
        }
        self.close_windows_sensors();
        self.auto_session = None;
        self.update_auto_timer();
        self.adaptive_game = None;
        self.last_session_sample = None;
        self.sensor_status("Idle | sensor polling off");
        self.session_verified = false;
        self.cpu_state = AutoCpuState::default();
        logf!("Auto session restored: {}", go_values(&s.restore[..s.count as usize]));
        if s.notifications {
            profile_notice(self, "CPU profile restored", &format!("Restored: {}, boost {}. AC settings verified.", cap_name(s.restore[0]), s.restore[2]));
        }
        self.refresh_thermal();
        Ok(())
    }

    // ---------------------------------------------------------------- adaptive engine

    pub fn close_windows_sensors(&mut self) {
        self.session_pdh = None;
        self.session_battery = None;
    }

    /// What a session step keeps beside the sensors, for the Health page: why the GPU holds its
    /// clocks and its video memory, and the battery. The GPU's come from HWiNFO's readings at
    /// every step (12.3.1; 12.2.x asked the NVIDIA driver itself, which can stall a frame on
    /// current drivers): this program makes no calls into the NVIDIA driver while a game runs.
    /// The battery's charge state, from Windows, every 30 s (12.2.1).
    fn session_extras(&mut self, now: Ms, sample: &SensorSample) -> Extras {
        let (gpu_reasons, vram) = gpu_strain(sample);
        let mut e = Extras { gpu_reasons, vram, ..Default::default() };
        if now >= self.extras_due {
            self.extras_due = now + EXTRAS_EVERY_MS;
            (e.battery_pct, e.plugged, e.charging, e.battery_temp) = self.session_battery.get_or_insert_with(Default::default).read();
        }
        e
    }

    fn session_frames(sample: &mut SensorSample, game: &str, pids: &[u32]) {
        if pids.is_empty() {
            sample.fps = f64::NAN;
            sample.fps_group.clear();
            sample.fps_low_window = None;
            sample.frame_ms = None;
        } else if sample.game_fps(game).is_none() {
            if let Some(rate) = crate::win::rtss::fps(game, pids) {
                sample.use_rtss(game, rate);
            }
        }
    }

    /// One step of the adaptive engine for the running session.
    fn adjust_session(&mut self, now: Ms, pids: &[u32]) -> Result<(), String> {
        let Some(mut s) = self.auto_session.clone() else { return Ok(()) };
        if !s.adaptive {
            // A fixed profile needs no readings. HWiNFO's, when it runs, still go into the
            // session report (12.1.0), with the GPU's strain and the battery (12.2.0).
            let (mut sample, err) = hwinfo::live_sensors(unix_secs(now), &s.game);
            if err.is_none() {
                Self::session_frames(&mut sample, &s.game, pids);
                self.last_session_sample = Some(sample.clone());
                let e = self.session_extras(now, &sample);
                if let Some(r) = self.report.as_mut() {
                    r.add(&sample, s.target[0], &e);
                }
                self.sensor_status("Fixed profile | HWiNFO read for the session report");
            } else {
                self.sensor_status("Fixed profile | no sensor polling");
            }
            return Ok(());
        }
        if !on_ac() {
            self.sensor_status("Adaptive paused on battery");
            return Ok(());
        }
        let id = (s.game.clone(), self.session_started);
        if self.adaptive_game.as_ref() != Some(&id) {
            self.close_windows_sensors();
            self.adaptive = ThermalController::default();
            self.adaptive_stats = SessionStats::default();
            // What a cut bought in this game's earlier sessions, each compared within itself
            // (12.3.0, 12.6.0).
            if let Some((b, little, kept)) = game_cuts_little(&self.reports, &s.game) {
                self.adaptive.weak_cuts = little;
                logf!(
                    "Adaptive: in earlier {} sessions, compared within each session's play at the same GPU power, each 100 MHz of cap bought {:.2} C (within {:.2}) and {:.2} W, and the GPU drew {:.0}% of the power of both ({} readings at {} caps in {} sessions). {}",
                    s.game,
                    b.degrees,
                    2.0 * b.se,
                    b.watts,
                    100.0 * b.gpu_share,
                    b.n,
                    b.caps,
                    b.sessions,
                    if little {
                        format!(
                            "Cuts buy little here{}: while the GPU makes most of the heat, the cap holds and gives back speed it took, 100 MHz a minute; it cuts from {} C, with throttling or on a spike, and after a short burst speed comes back only to 100 MHz below it for 15 min of play or more. Under that limit only throttling over a {} C average, a {} C average or a spike cut: the GPU's heat does not.",
                            if kept { " (kept from earlier sessions: the estimate is still under 0.25 C, only its range grew)" } else { "" },
                            s.target_temp as f64 + GUARD_MARGIN,
                            s.target_temp as f64 + CTL_SAFE_MARGIN,
                            s.target_temp as f64 + CTL_CEILING
                        )
                    } else {
                        "Cuts as usual.".to_string()
                    }
                );
                // Where cuts buy little, the cap sets how high a burst peaks: the session starts
                // at the highest cap that did not throttle in earlier sessions (12.6.0).
                if little {
                    if let Some((sc, cap)) = game_safe_cap(&self.reports, &s.game).and_then(|sc| Some((sc, sc.start(s.upper, s.floor)?))) {
                        // Probes that kept bringing bursts wait longer (12.7.1).
                        let failed = probe_failures(&self.reports, &s.game, cap + 100);
                        self.adaptive.probe_wait = probe_wait(failed);
                        self.adaptive.learn(cap, now);
                        self.adaptive_stats.learned = cap;
                        logf!(
                            "Adaptive: in earlier {} sessions, while it played, the CPU throttled in {} of {} readings at {} and above, and in {} of {} at {} and below ({} likely by chance): the session starts at {}, and {} is tried after {} of play without a short burst{}",
                            s.game,
                            sc.hot_thr,
                            sc.hot_n,
                            cap_name(sc.hot),
                            sc.thr,
                            sc.n,
                            cap_name(sc.cap),
                            if sc.chance < 0.0001 { "under 0.01%".to_string() } else { format!("{:.2}%", 100.0 * sc.chance) },
                            cap_name(cap),
                            cap_name(cap + 100),
                            match probe_wait(failed) / 3_600_000 {
                                1 => "an hour".to_string(),
                                h => format!("{h} hours"),
                            },
                            match failed {
                                0 => String::new(),
                                1 => " (its last try brought one)".to_string(),
                                n => format!(" (its last {n} tries brought one)"),
                            }
                        );
                    }
                }
            }
            self.adaptive_clocks = ClockCheck::default();
            self.adaptive_wait_since = None;
            self.adaptive_wait_logged.clear();
            self.adaptive_wait_notified = false;
            self.calib = Calibrator::default();
            self.warned_floor = false;
            self.floor_since = None;
            self.adaptive_game = Some(id);
        }
        // HWiNFO when it runs (per-core sensors and throttling flags); otherwise a Windows
        // thermal zone calibrated against HWiNFO in an earlier session.
        let (mut sample, hw_err) = hwinfo::live_sensors(unix_secs(now), &s.game);
        let pdh = self.session_pdh.get_or_insert_with(PdhQuery::open);
        let win = pdh.read();
        let (source, estimate) = pick_source(hw_err.as_ref(), &self.saved.sensor_cal, &win);
        if source == SOURCE_NONE {
            let found = process_info().ok().filter(|(n, _)| !n.is_empty());
            let starting = hwinfo_starting(found.as_ref().and_then(|(_, pid)| process_age(*pid)), self.tools.hwinfo().started_secs());
            let why = wait_reason(found.is_some(), hw_err.as_ref(), &self.saved.sensor_cal, &self.missing_hwinfo(), starting);
            self.adaptive_stats.wait(&why);
            let since = *self.adaptive_wait_since.get_or_insert(now);
            if why != self.adaptive_wait_logged {
                self.adaptive_wait_logged = why.clone();
                logf!("Adaptive has no temperature data: {why}. The fixed cap stays applied.");
            }
            // No notice while HWiNFO is starting: it is no fault (12.5.0).
            if !self.adaptive_wait_notified && now - since >= 60_000 && why != HWINFO_STARTING {
                self.adaptive_wait_notified = true;
                if s.notifications {
                    profile_notice(self, "Adaptive engine has no temperature data", &format!("{why}. The fixed cap stays applied."));
                }
            }
            // No fresh data: hold the cap. After 20 s without data the averages restart.
            self.sensor_status(format!("No temperature data: {why} | fixed cap held"));
            return Ok(());
        }
        if source == SOURCE_WINDOWS {
            // The calibrated Windows sensor only: no call into the NVIDIA driver while a game
            // runs (12.3.1), so the GPU's readings stay unknown on this path.
            sample = SensorSample { poll: unix_secs(now), temp: estimate, watts: f64::NAN, gpu: f64::NAN, gpu_usage: f64::NAN, gpu_watts: f64::NAN, fps: f64::NAN, p_clock: f64::NAN, e_clock: f64::NAN, ..Default::default() };
        }
        Self::session_frames(&mut sample, &s.game, pids);
        self.last_session_sample = Some(sample.clone());
        if self.adaptive_wait_since.is_some() {
            logf!("Adaptive: temperature data available (source {source})");
            self.adaptive_wait_since = None;
            self.adaptive_wait_logged.clear();
        }
        self.adaptive_stats.add(&sample, s.target[0], s.floor, s.target[3], &s.game, source);
        let e = self.session_extras(now, &sample);
        if let Some(r) = self.report.as_mut() {
            r.add(&sample, s.target[0], &e);
        }
        if source == SOURCE_HWINFO && self.types.detected {
            let (p, e) = I7_13700H.core_limits(s.target[0], s.target[1], s.target[2]);
            self.adaptive_clocks.add(&sample, p, e, I7_13700H.bus_mhz);
        }
        let old = s.target;
        let target = effective_target(s.target_temp, source);
        let dec = self.adaptive.step(now, &sample, old[0], &ControlConfig { target, upper: s.upper, floor: s.floor });
        if source == SOURCE_HWINFO && dec.fresh && win.zone_err.is_none() {
            self.calib.add(now, dec.filtered, &win.zones);
        }
        let v = s.plan(dec.cap);
        if v != old {
            let mut updated = s.clone();
            updated.target = v;
            if !updated.valid() {
                return Err("invalid adaptive target".into());
            }
            // The original recovery snapshot stays intact; persist the intended values first.
            let b = serde_json::to_string_pretty(&updated).map_err(|e| e.to_string())?;
            write_atomic(&session_path(), b.as_bytes()).map_err(|e| io_text(&e))?;
            apply_profile(&mut WindowsProfile, s.count as usize, v)?;
            s.target = v;
            self.auto_session = Some(s.clone());
            let epp = if s.epp_assist > 0 && v[3] != old[3] { format!(" | EPP {} -> {}", old[3], v[3]) } else { String::new() };
            logf!(
                "Adaptive change: {} -> {} MHz ({}) | CPU {:.0} C, 20 s average {:.1} C, 3 min average {:.1} C, throttling {:.0}% | package {}{} | source {source}",
                old[0],
                v[0],
                dec.reason,
                sample.temp,
                dec.filtered,
                dec.comfort,
                100.0 * dec.duty,
                metric(sample.watts, |w| format!("{w:.1} W")),
                epp
            );
        }
        if s.target[0] > s.floor {
            self.floor_since = None;
        }
        let mut status = format!("Cap {}", cap_name(s.target[0]));
        if s.epp_assist > 0 {
            status += &format!(", EPP {}", s.target[3]);
        }
        if source == SOURCE_WINDOWS {
            status += &format!(
                " | CPU {:.0} °C, average {:.1} (Windows sensor {}) | GPU {}, load {}",
                sample.temp,
                dec.filtered,
                self.saved.sensor_cal.zone,
                metric(sample.gpu, |g| format!("{g:.0} °C")),
                metric(sample.gpu_usage, |u| format!("{u:.0} %"))
            );
        } else {
            status += &format!(
                " | CPU {:.0} °C, average {:.1}, 3 min {:.1} | throttling {:.0}% | {} | GPU {} | FPS {}{}",
                sample.temp,
                dec.filtered,
                dec.comfort,
                100.0 * dec.duty,
                metric(sample.watts, |w| format!("{w:.1} W")),
                metric(sample.gpu, |g| format!("{g:.0} °C")),
                metric(sample.game_fps(&s.game).unwrap_or(f64::NAN), |f| format!("{f:.0}")),
                fps_source(&sample, &s.game)
            );
        }
        let detail = sample.gpu_detail();
        if !detail.is_empty() { status += &format!(" | {detail}"); }
        if dec.fresh && dec.recovering {
            self.adaptive_stats.recovery(dec.best);
        }
        if dec.held {
            self.adaptive_stats.held();
            if dec.gpu_heat && dec.filtered >= target + CTL_SAFE_MARGIN {
                self.adaptive_stats.gpu_hot_n += 1;
            }
        }
        if dec.fresh {
            self.adaptive_stats.limit(dec.limit, dec.limit_note);
        }
        match dec.paused {
            "" => {}
            // Where the GPU makes the heat, only throttling, the ceiling or a spike pause the hold
            // (12.7.0).
            why if dec.gpu_heat => logf!(
                "Adaptive: hold paused at {}: {}",
                cap_name(old[0]),
                match why {
                    "spike" => format!("a {:.0} C reading", sample.temp),
                    "throttling" => "the CPU throttled".to_string(),
                    _ => format!("20 s average {:.1} C, the ceiling {:.0} C above the target", dec.filtered, CTL_CEILING),
                }
            ),
            why => logf!(
                "Adaptive: hold paused, cutting as usual: {}",
                match why {
                    "spike" => format!("a {:.0} C reading", sample.temp),
                    "throttling" => format!("throttling in {:.0}% of readings", 100.0 * dec.duty),
                    _ => format!("20 s average {:.1} C, {:.0} C above the target", dec.filtered, GUARD_MARGIN),
                }
            ),
        }
        let clock = |ms: Ms| format_clock(ms, utc_offset_min())[..5].to_string();
        let minutes = |ms: Ms| ms / 60_000;
        // A session that started at a learned cap has a limit before its first burst (12.6.0).
        let burst = if self.adaptive_stats.bursts > 1 { "another short burst" } else { "short burst" };
        match dec.limit_note {
            "burst" => logf!(
                "Adaptive: short burst at {} ({:.0} C, 3 min average {:.1} C): speed comes back only up to {} until about {}, {} min of play without another (bursts peak higher at a higher cap)",
                cap_name(old[0]),
                sample.temp,
                dec.comfort,
                cap_name(dec.limit),
                clock(dec.limit_until),
                minutes(dec.limit_wait)
            ),
            "lower" => logf!(
                "Adaptive: {burst} at {} ({:.0} C, 3 min average {:.1} C): the limit goes down to {} until about {}, {} min of play without another",
                cap_name(old[0]),
                sample.temp,
                dec.comfort,
                cap_name(dec.limit),
                clock(dec.limit_until),
                minutes(dec.limit_wait)
            ),
            "again" => logf!(
                "Adaptive: {burst} at {} ({:.0} C, 3 min average {:.1} C): the limit stays at {}, as low as it goes ({} MHz below the profile's cap), until about {}",
                cap_name(old[0]),
                sample.temp,
                dec.comfort,
                cap_name(dec.limit),
                s.upper.saturating_sub(dec.limit),
                clock(dec.limit_until)
            ),
            "kept" => logf!("Adaptive: {burst} at {} ({:.0} C): the limit stays at {} until about {}", cap_name(old[0]), sample.temp, cap_name(dec.limit), clock(dec.limit_until)),
            "raised" if dec.limit == 0 => logf!("Adaptive: no short burst for {} min of play: speed may come back up to the profile's {}", minutes(dec.limit_wait), cap_name(s.upper)),
            "raised" => logf!("Adaptive: no short burst for {} min of play: the limit rises to {} until about {}", minutes(dec.limit_wait), cap_name(dec.limit), clock(dec.limit_until)),
            "probe" => logf!(
                "Adaptive: no short burst for {} min of play: trying {}, 100 MHz above the {} learned from earlier sessions, until about {}; a short burst brings it back",
                minutes(dec.limit_wait),
                cap_name(dec.limit),
                cap_name(dec.learned),
                clock(dec.limit_until)
            ),
            _ => {}
        }
        if dec.reason == "recovery-start" {
            logf!(
                "Speed recovery: the {} C target is out of reach at the minimum cap ({:.1} C average there, little or no throttling). Holding within {:.1} C of that and giving speed back 100 MHz every two minutes.",
                s.target_temp,
                dec.best,
                CTL_RECOVER_MARGIN
            );
        }
        if dec.recovering {
            status += &format!(" | speed recovery (best {:.1} °C at min cap)", dec.best);
        } else if dec.held && dec.gpu_heat && dec.filtered >= target + CTL_SAFE_MARGIN {
            status += &format!(" | cap held: the GPU's heat holds the CPU at {:.0} °C, and a lower cap would not cool it (CPU {:.0} W, GPU {:.0} W)", dec.filtered, dec.cpu_w, dec.gpu_w);
        } else if dec.held {
            status += &format!(" | cap held: cuts buy little here (CPU {:.0} W, GPU {:.0} W)", dec.cpu_w, dec.gpu_w);
        } else if s.target[0] <= s.floor && dec.fresh && dec.error > CTL_DEAD_DOWN {
            status += " | at minimum cap";
            // A short burst can cut to the minimum cap with its throttling still in the average:
            // the notice waits for a minute there, so it speaks of the cooling, not of a burst
            // (12.6.0).
            let since = *self.floor_since.get_or_insert(now);
            if !self.warned_floor && now - since >= FLOOR_NOTICE_AFTER {
                self.warned_floor = true;
                if dec.duty >= CTL_RECOVER_DUTY_IN {
                    // Throttling at the lowest allowed frequency is a cooling limit worth a notice.
                    logf!("Adaptive: at the minimum cap and still throttling (average {:.1} C, throttling {:.0}%); no further reduction", dec.filtered, 100.0 * dec.duty);
                    if s.notifications {
                        profile_notice(self, "CPU still throttling at the minimum cap", "The CPU throttles even at the lowest allowed frequency. Check the cooling (vents, fans, thermal paste); no further reduction.");
                    }
                } else {
                    logf!("Adaptive: at the minimum cap, {:.1} C average without throttling: the target is out of reach; speed recovery starts if this holds for two minutes", dec.filtered);
                }
            }
        }
        if dec.limit > 0 {
            let why = match dec.learned {
                0 => "after a short burst",
                l if dec.limit == l => "learned from earlier sessions",
                l if dec.limit > l => "trying",
                _ => "after a short burst",
            };
            status += &format!(" | {why}: up to {} until {}", cap_name(dec.limit), clock(dec.limit_until));
        }
        self.sensor_status(status);
        Ok(())
    }

    // ---------------------------------------------------------------- profile editor

    fn selected_game_name(&mut self) -> Option<String> {
        let names = self.sorted_games();
        match self.selected_game.and_then(|i| names.get(i)) {
            Some(n) => Some(n.clone()),
            None => {
                self.options_status("Select an entry in Game library first.");
                None
            }
        }
    }

    fn read_auto_options(&mut self) -> Option<AutoProfileConfig> {
        match self.form.read() {
            Ok(c) => Some(c),
            Err(e) => {
                self.options_status(e);
                None
            }
        }
    }

    /// Save global / Load global / Load selected game / Save for selected game / Clear override.
    pub fn auto_profile_command(&mut self, b: Btn) {
        match b {
            Btn::LoadGlobal => {
                self.form = ProfileForm::show(&self.saved.auto_profile);
                self.options_status("Editing global profile.");
                return;
            }
            Btn::SaveGlobal => {
                let Some(c) = self.read_auto_options() else { return };
                let old = std::mem::replace(&mut self.saved.auto_profile, c);
                if let Err(e) = self.save_settings() {
                    self.saved.auto_profile = old;
                    self.options_status(format!("Save failed: {e}"));
                    return;
                }
                self.options_status("Global saved. Applies next game session.");
                if self.auto_session.is_none() {
                    self.auto_cpu_tick();
                }
                return;
            }
            _ => {}
        }
        let Some(name) = self.selected_game_name() else { return };
        if b == Btn::LoadGame || b == Btn::EditGame {
            self.form = ProfileForm::show(&game_profile(&name, &self.saved.auto_profile, &self.saved.game_profiles));
            self.options_status(format!("Editing {name} (save for selected game)."));
            if b == Btn::EditGame {
                self.ui.page = Some(Page::Profile);
            }
            return;
        }
        let old = self.saved.game_profiles.get(&name).cloned();
        match b {
            Btn::SaveGame => {
                let Some(c) = self.read_auto_options() else { return };
                self.saved.game_profiles.insert(name.clone(), c);
            }
            Btn::ClearGame => {
                self.saved.game_profiles.remove(&name);
            }
            _ => return,
        }
        if let Err(e) = self.save_settings() {
            match old {
                Some(o) => self.saved.game_profiles.insert(name.clone(), o),
                None => self.saved.game_profiles.remove(&name),
            };
            self.options_status(format!("Save failed: {e}"));
            return;
        }
        self.selected_game = self.sorted_games().iter().position(|n| *n == name);
        if b == Btn::ClearGame {
            self.form = ProfileForm::show(&self.saved.auto_profile);
            self.options_status(format!("Override cleared for {name}"));
        } else {
            self.options_status(format!("Saved for {name}. Applies next game session."));
        }
        if self.auto_session.is_none() {
            self.auto_cpu_tick();
        }
    }

    /// What the selected cap, P-cores cap and boost really allow, as soon as a selection changes.
    pub fn auto_preview(&mut self) {
        if let Some(p) = self.form.preview(&self.types) {
            self.options_status(p);
        }
    }

    // ---------------------------------------------------------------- manual CPU profiles

    pub fn refresh_thermal(&mut self) {
        self.preset = None;
        self.applied = None;
        match balanced_active() {
            Err(e) => {
                self.thermal_text = e;
                return;
            }
            Ok(false) => {
                self.thermal_text = "Select the Windows Balanced power plan to use these controls.".into();
                return;
            }
            Ok(true) => {}
        }
        match WindowsThermal.read() {
            Err(e) => self.thermal_text = e,
            Ok(v) => {
                self.applied = Some(v);
                self.preset = forms::preset_index(v);
                self.thermal_text = forms::thermal_describe(&self.types, v);
            }
        }
    }

    /// A preset button (index into PRESETS) or Refresh (None).
    pub fn thermal_command(&mut self, preset: Option<usize>) {
        if self.active {
            self.thermal_text = "Restore the mouse first; CPU settings are unchanged.".into();
            return;
        }
        let Some(k) = preset else {
            self.refresh_thermal();
            return;
        };
        match balanced_active() {
            Err(e) => {
                self.thermal_text = e;
                return;
            }
            Ok(false) => {
                self.thermal_text = "Select the Windows Balanced power plan first; nothing changed.".into();
                return;
            }
            Ok(true) => {}
        }
        let Some(&(_, cap)) = PRESETS.get(k) else { return };
        if let Err(e) = self.finish_auto_session() {
            self.thermal_text = format!("Automatic recovery pending: {e}");
            return;
        }
        let v = match thermal_preset(cap) {
            Ok(v) => v,
            Err(e) => {
                self.thermal_text = e;
                return;
            }
        };
        if let Err(e) = apply_thermal(&mut WindowsThermal, v) {
            logf!("CPU profile error: {e}");
            self.thermal_text = format!("CPU profile failed: {e}");
            return;
        }
        self.auto_cpu_manual();
        logf!("CPU profile applied (Balanced AC): {}", go_values(&v));
        self.refresh_thermal();
    }

    // ---------------------------------------------------------------- HWiNFO

    /// The executable to start; remembers a running copy's location.
    pub fn find_hwinfo(&self) -> String {
        let running = match process_info() {
            Ok((n, pid)) if !n.is_empty() => process_path(pid),
            _ => String::new(),
        };
        choose_hwinfo_path(&running, &self.saved.hwinfo_path, self.saved.hwinfo_chosen, &installed(), file_exists)
    }

    /// Keeps the location of a running copy, unless the user chose a location that still exists:
    /// a choice is never overridden silently.
    pub fn remember_running_hwinfo(&mut self, path: &str) {
        if path.is_empty() || path == self.saved.hwinfo_path || (self.saved.hwinfo_chosen && file_exists(&self.saved.hwinfo_path)) {
            return;
        }
        self.saved.hwinfo_path = path.to_string();
        self.saved.hwinfo_chosen = false;
        let _ = self.save_settings();
    }

    /// The saved location when its file no longer exists, else "".
    pub fn missing_hwinfo(&self) -> String {
        if !self.saved.hwinfo_path.is_empty() && !file_exists(&self.saved.hwinfo_path) {
            self.saved.hwinfo_path.clone()
        } else {
            String::new()
        }
    }

    fn start_hwinfo(&mut self, path: &str) -> Result<(), String> {
        if let Some(note) = self.tools.hwinfo().start(Tool::Hwinfo, path)? {
            logf!("{note}");
        }
        Ok(())
    }

    fn close_owned_hwinfo(&mut self) {
        if let Some(line) = self.tools.hwinfo().close() {
            logf!("{line}");
        }
    }

    /// Applies the start mode to an event.
    pub fn hwinfo_act(&mut self, ev: HwinfoEvent) {
        let Ok((name, pid)) = process_info() else {
            logf!("Skipping HWiNFO start because process detection failed");
            return;
        };
        if !name.is_empty() {
            let p = process_path(pid);
            self.remember_running_hwinfo(&p);
        }
        let owned = self.tools.hwinfo().running();
        let (start, stop) = hwinfo_plan(self.saved.hwinfo_start, ev, !name.is_empty(), owned);
        if stop {
            self.close_owned_hwinfo();
        }
        if !start {
            return;
        }
        let path = self.find_hwinfo();
        if path.is_empty() {
            let m = self.missing_hwinfo();
            if !m.is_empty() {
                logf!("Start HWiNFO: HWiNFO is no longer at {m}; press Choose HWiNFO... to select its new folder");
            } else {
                logf!("Start HWiNFO: HWiNFO was not found (press Choose HWiNFO... or install it from hwinfo.com)");
            }
            return;
        }
        if let Err(e) = self.start_hwinfo(&path) {
            logf!("Start HWiNFO: could not start {path}: {e}");
            return;
        }
        if path != self.saved.hwinfo_path && !self.saved.hwinfo_chosen {
            self.saved.hwinfo_path = path.clone();
            let _ = self.save_settings();
        }
        logf!("Start HWiNFO ({}): started {path}", HWINFO_START_LABELS[self.saved.hwinfo_start as usize]);
    }

    pub fn hwinfo_start_changed(&mut self, sel: usize) {
        let sel = sel as i32;
        if !valid_hwinfo_start(sel) || sel == self.saved.hwinfo_start {
            return;
        }
        let previous = self.saved.hwinfo_start;
        self.saved.hwinfo_start = sel;
        if let Err(e) = self.save_settings() {
            self.saved.hwinfo_start = previous;
            self.alert(format!("Could not save HWiNFO mode. {e}"));
            return;
        }
        logf!("Start HWiNFO set to {}", HWINFO_START_LABELS[sel as usize]);
        self.hwinfo_act(HwinfoEvent::ModeChanged);
        self.hw_mode_lifecycle(previous);
    }

    pub fn hwinfo_test_command(&mut self) {
        if self.hw_test.is_some() {
            return;
        }
        let Ok((name, pid)) = process_info() else {
            self.alert("Windows could not check for a running HWiNFO. Try again.");
            return;
        };
        if !name.is_empty() {
            let path = process_path(pid);
            self.remember_running_hwinfo(&path);
            let r = if hwinfo::sharing(unix_secs(now_ms())) { HwinfoTestResult::AlreadySharing } else { HwinfoTestResult::AlreadyNotSharing };
            self.hwinfo_test_done(r, &path, 0, "");
            return;
        }
        let path = self.find_hwinfo();
        if path.is_empty() {
            let m = self.missing_hwinfo();
            self.hwinfo_test_done(HwinfoTestResult::NotFound, &m, 0, "");
            return;
        }
        if let Err(e) = self.start_hwinfo(&path) {
            self.hwinfo_test_done(HwinfoTestResult::StartFailed, &path, 0, &e);
            return;
        }
        self.hw_test = Some((path.clone(), now_ms()));
        self.set_timer(TIMER_HWINFO_TEST, 1000);
        logf!("HWiNFO start test: started {path}");
        self.sensor_status("Testing HWiNFO start: waiting for its sensor data...");
    }

    pub fn hwinfo_test_tick(&mut self) {
        let Some((path, begin)) = self.hw_test.clone() else {
            self.kill_timer(TIMER_HWINFO_TEST);
            return;
        };
        let secs = ((now_ms() - begin) / 1000).max(0) as u32;
        if hwinfo::sharing(unix_secs(now_ms())) {
            self.hwinfo_test_done(HwinfoTestResult::SharedAfter, &path, secs, "");
        } else if !self.tools.hwinfo().running() {
            self.hwinfo_test_done(HwinfoTestResult::ClosedEarly, &path, secs, "");
        } else if secs >= HWINFO_TEST_WAIT {
            self.hwinfo_test_done(HwinfoTestResult::NoData, &path, secs, "");
        } else {
            self.sensor_status(format!("Testing HWiNFO start: waiting for its sensor data ({secs} s)..."));
        }
    }

    /// Reports the result and leaves things as they were: the copy the test started is closed,
    /// unless Start HWiNFO is With this app or a game session is running.
    fn hwinfo_test_done(&mut self, r: HwinfoTestResult, path: &str, secs: u32, err: &str) {
        let started = self.hw_test.is_some();
        if started {
            self.kill_timer(TIMER_HWINFO_TEST);
            self.hw_test = None;
        }
        let (ok, mut msg) = hwinfo_test_message(r, path, secs, err);
        if started && self.saved.hwinfo_start != HWINFO_WITH_APP && !(self.tools.active() && self.saved.game_tools()[Tool::Hwinfo.i()]) {
            self.close_owned_hwinfo();
            msg += "\n\nThe test closed the copy of HWiNFO it started.";
        }
        logf!("HWiNFO start test: {}", msg.replace("\n\n", " "));
        self.sensor_status("HWiNFO start test finished");
        self.effects.push(Effect::Message(msg, "Test HWiNFO start".into(), if ok { MB_ICONINFORMATION } else { MB_ICONWARNING }));
    }

    /// Choose HWiNFO... finished.
    pub fn hwinfo_picked(&mut self, r: Result<Option<String>, String>) {
        let path = match r {
            Err(e) => {
                self.alert(e);
                return;
            }
            Ok(None) => return,
            Ok(Some(p)) => p,
        };
        if let Err(e) = check_hwinfo_choice(&path, file_exists) {
            self.alert(format!("Choose HWiNFO: {e}"));
            return;
        }
        if !Tool::Hwinfo.matches_path(&path) {
            self.alert("Choose a local HWiNFO executable, such as HWiNFO64.exe.");
            return;
        }
        self.saved.hwinfo_path = path.clone();
        self.saved.hwinfo_chosen = true;
        let _ = self.save_settings();
        self.locate_tools();
        logf!("HWiNFO location chosen: {path}");
        self.effects.push(Effect::Ask(format!("The program will use HWiNFO from:\n{path}\n\nTest starting it now?"), "Choose HWiNFO".into(), MB_YESNO | MB_ICONINFORMATION, Then::TestHwinfo));
    }

    // ---------------------------------------------------------------- Check sensors

    /// One read-only read on demand. It does not depend on Auto, a running game, AC power or
    /// the adaptive profile, and it changes no settings.
    fn run_hwinfo_check(&mut self, now: Ms) -> HwinfoCheck {
        let mut c = HwinfoCheck { time: now, utc_offset_min: utc_offset_min(), target_temp: 85, ..Default::default() };
        let t = self.saved.auto_profile.target_temp;
        if (78..=88).contains(&t) {
            c.target_temp = t;
        }
        let mut pid = 0;
        match process_info() {
            Ok((n, p)) => {
                c.process = n;
                pid = p;
            }
            Err(e) => c.process_err = Some(e),
        }
        let running = if c.process.is_empty() { String::new() } else { process_path(pid) };
        c.start_mode = self.saved.hwinfo_start;
        c.exe_path = choose_hwinfo_path(&running, &self.saved.hwinfo_path, self.saved.hwinfo_chosen, &installed(), file_exists);
        c.chosen = self.saved.hwinfo_chosen && c.exe_path == self.saved.hwinfo_path;
        c.missing_at = self.missing_hwinfo();
        let mut trace = Default::default();
        let game = self.auto_session.as_ref().map(|s| s.game.as_str()).unwrap_or_else(|| self.tools.game());
        let (m, size, r) = read_shared_memory(5, true, |b| read_for_game(b, unix_secs(now), Some(&mut trace), game));
        c.mutex = m.to_string();
        c.map_size = size;
        c.trace = trace;
        match r {
            Ok((sample, perr)) => {
                c.sample = sample;
                c.parse_err = perr;
            }
            Err(e) => c.map_err = Some(e),
        }
        // Built-in sources: the session's open counters if a game is running, otherwise a
        // short-lived query (two collections ~300 ms apart for rate counters).
        c.cal = self.saved.sensor_cal.clone();
        c.types = self.types.clone();
        match WindowsThermal.read() {
            Ok(v) => c.applied = v,
            Err(e) => c.applied_err = Some(e),
        }
        c.win = match &self.session_pdh {
            Some(q) => q.read(),
            None => {
                let q = PdhQuery::open();
                std::thread::sleep(std::time::Duration::from_millis(300));
                q.read()
            }
        };
        Nvml::open().read(&mut c.win);
        c
    }

    pub fn hwinfo_check_command(&mut self) {
        let now = now_ms();
        let c = self.run_hwinfo_check(now);
        let (source, what, _) = c.overall();
        let ok = source != SOURCE_NONE;
        logf!("Check sensors: {what} | Windows zones {} | calibration: {}", c.win.zones.len(), c.cal.describe());
        self.check_note = format!("Last check {}: {what}", format_clock(now, utc_offset_min()));
        let path = root().join("sensor-check.txt");
        let body = c.dialog();
        let report = format!("\u{feff}{}", c.report());
        if let Err(e) = write_atomic(&path, report.as_bytes()) {
            self.effects.push(Effect::Message(format!("{body}\n\nThe full report could not be saved: {}", io_text(&e)), "Check sensors".into(), MB_ICONWARNING));
            return;
        }
        self.effects.push(Effect::Ask(format!("{body}\n\nOpen the full report?"), "Check sensors".into(), MB_YESNO | if ok { MB_ICONINFORMATION } else { MB_ICONWARNING }, Then::OpenReport(path)));
    }

    /// The answer to a question asked with Effect::Ask.
    pub fn answered(&mut self, then: Then, yes: bool) {
        if !yes {
            return;
        }
        match then {
            Then::ResetGames => {
                self.commit_games(DEFAULT_GAMES);
            }
            Then::TestHwinfo => self.hwinfo_test_command(),
            Then::OpenReport(path) => {
                let fallback = format!("The report is saved here:\n{}", path.display());
                self.effects.push(Effect::Open(path, fallback));
            }
        }
    }
}

/// Go's %v of a []uint32 slice: "[3500 3500 2]".
pub fn go_values(v: &[u32]) -> String {
    format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" "))
}

/// How often a session reads the battery's charge state (12.2.1).
const EXTRAS_EVERY_MS: Ms = 30_000;
/// A minute at the minimum cap with the average above the target before it is told (12.6.0).
const FLOOR_NOTICE_AFTER: Ms = 60_000;

/// Where the session reports are kept (12.1.0).
fn reports_path() -> std::path::PathBuf {
    crate::win::app::root().join("session-reports.json")
}

/// The alerts told after sessions, until they clear (12.3.0).
fn alerts_path() -> std::path::PathBuf {
    crate::win::app::root().join("health-alerts.json")
}
