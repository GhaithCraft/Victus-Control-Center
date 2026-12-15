//! Launch only installed companions. A matching process in a snapshot is never
//! adopted. All shutdown operations require a still-live original process handle.
use crate::logf;
use crate::policy::auto_profile::game_profile;
use crate::policy::game_tools::{Action, CloseStep, Closing, Flags, Session, Tool, START, STOP};
use crate::policy::hwinfo_launch::{HWINFO_WITH_APP, HWINFO_WITH_GAMES};
use crate::settings::Settings;
use crate::win::app::{App, TIMER_TOOL_CLOSE};
use crate::win::hwinfo::{file_exists, installation_dirs, reg_string, Owned};
use crate::win::sys::{mono_ms, wide};
use std::path::Path;
use std::time::Duration;
use windows_sys::Win32::System::Registry::*;
use Tool::{Afterburner, Hwinfo, Rtss};

/// Only machine install records and real Program Files roots. Never launch
/// MSI/RTSS from a working directory, PATH, user registry or a process name.
fn machine_value(key: &str, name: &str, view: u32) -> String {
    unsafe {
        let mut h = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), 0, KEY_READ | view, &mut h) != 0 {
            return String::new();
        }
        let result = reg_string(h, name);
        RegCloseKey(h);
        result
    }
}

fn locations(saved: &Settings) -> [String; 3] {
    let mut paths: [String; 3] = Default::default();
    // Respect HWiNFO's existing explicit selection and portable installations.
    let hw = &saved.hwinfo_path;
    if Hwinfo.matches_path(hw) && file_exists(hw) {
        paths[Hwinfo.i()] = hw.clone();
    }
    let mut candidate = |t: Tool, dir: &str| {
        if dir.is_empty() || !paths[t.i()].is_empty() {
            return;
        }
        let dir = dir.trim_matches('"').trim_end_matches(['\\', '/']);
        let path = Path::new(dir).join(t.exe()).to_string_lossy().into_owned();
        if t.matches_path(&path) && file_exists(&path) {
            paths[t.i()] = path;
        }
    };
    for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        for (t, k) in [
            (Rtss, r"SOFTWARE\Unwinder\RTSS"),
            (Afterburner, r"SOFTWARE\Unwinder\MSI Afterburner"),
            (Afterburner, r"SOFTWARE\Unwinder\Afterburner"),
            (Afterburner, r"SOFTWARE\MSI\Afterburner"),
        ] {
            for v in ["InstallDir", "InstallLocation"] {
                candidate(t, &machine_value(k, v, view));
            }
        }
    }
    for (t, dir) in installation_dirs() {
        candidate(t, &dir);
        if t == Afterburner {
            candidate(Rtss, &format!(r"{}\RivaTuner Statistics Server", dir.trim_end_matches('\\')));
        }
    }
    for field in ["ProgramFilesDir (x86)", "ProgramFilesDir"] {
        let dir = machine_value(r"SOFTWARE\Microsoft\Windows\CurrentVersion", field, KEY_WOW64_64KEY);
        if dir.is_empty() {
            continue;
        }
        candidate(Rtss, &format!(r"{dir}\RivaTuner Statistics Server"));
        candidate(Rtss, &format!(r"{dir}\MSI Afterburner\RivaTuner Statistics Server"));
        candidate(Afterburner, &format!(r"{dir}\MSI Afterburner"));
        candidate(Hwinfo, &format!(r"{dir}\HWiNFO64"));
    }
    paths
}

#[derive(Default)]
struct Slot {
    path: String,
    owned: Owned,
    closing: Option<Closing>,
    status: &'static str,
    running: bool,
}

#[derive(Default)]
pub(crate) struct GameTools {
    session: Session,
    slots: [Slot; 3],
    game: String,
    live_pids: Vec<u32>,
    scanned_at: i64,
    scan_error: bool,
}

impl GameTools {
    pub(super) fn hwinfo(&mut self) -> &mut Owned {
        &mut self.slots[Hwinfo.i()].owned
    }

    pub(super) fn active(&self) -> bool {
        self.session.active()
    }

    pub(super) fn game(&self) -> &str {
        if self.session.playing() && !self.scan_error {
            &self.game
        } else {
            ""
        }
    }

    /// Read only on a visible dashboard without a valid session FPS sample.
    pub(super) fn live_fps(&self, game: &str) -> Option<f64> {
        if self.scan_error || self.game() != game || game.is_empty() || mono_ms() - self.scanned_at > 6500 {
            return None;
        }
        crate::win::rtss::fps(game, &self.live_pids)
    }

    pub(super) fn path(&self, tool: Tool) -> &str {
        &self.slots[tool.i()].path
    }

    pub(super) fn note(&self) -> String {
        if self.scan_error {
            return "Scan failed. No change to running tools.".into();
        }
        if self.slots.iter().any(|s| s.closing.is_some()) {
            return "Closing game tools".into();
        }
        if let Some(ms) = self.session.remaining(mono_ms()) {
            return format!("Closing in {} s", (ms + 999) / 1000);
        }
        if !self.game().is_empty() {
            return format!("Playing  ·  {}", self.game());
        }
        "Waiting for a listed game".into()
    }

    pub(super) fn status(&self, tool: Tool) -> &'static str {
        let s = &self.slots[tool.i()];
        if s.closing.is_some() {
            "Closing"
        } else if !s.status.is_empty() {
            s.status
        } else if s.running {
            "Already open"
        } else if !s.path.is_empty() {
            "Ready"
        } else {
            "Not found"
        }
    }

    pub(super) fn scan_failed(&mut self) {
        self.scan_error = true;
        self.session.scan_failed();
    }
}

impl App {
    pub(super) fn uses_game_tools(&self) -> bool {
        self.saved.game_tools().contains(&true) || self.tools.active()
    }

    /// At startup, after choosing HWiNFO, on explicit rescan, or when the
    /// next session needs a missing installation. Never in the steady polling loop.
    pub(super) fn locate_tools(&mut self) {
        let paths = locations(&self.saved);
        for (s, path) in self.tools.slots.iter_mut().zip(paths) {
            s.path = path;
        }
    }

    pub(super) fn rescan_tools(&mut self) {
        self.locate_tools();
        for t in START {
            let slot = &mut self.tools.slots[t.i()];
            if !slot.owned.running() && slot.closing.is_none() {
                slot.status = "";
                self.tools.session.retry(t);
            }
        }
        self.sync_tool_settings();
    }

    pub(super) fn toggle_companion(&mut self, tool: Tool) {
        let prev = self.saved.clone();
        match tool {
            Afterburner => self.saved.afterburner_games ^= true,
            Rtss => self.saved.rtss_games ^= true,
            Hwinfo => return,
        }
        if let Err(e) = self.save_settings() {
            self.saved = prev;
            self.alert(format!("Could not save game tools. {e}"));
            return;
        }
        logf!("{} with games: {}", tool.name(), self.saved.game_tools()[tool.i()]);
        self.sync_tool_settings();
    }

    pub(super) fn toggle_hidden_close(&mut self) {
        self.saved.end_hidden_tools ^= true;
        if let Err(e) = self.save_settings() {
            self.saved.end_hidden_tools ^= true;
            self.alert(format!("Could not save game tools. {e}"));
        }
    }

    /// Refresh the game/tool snapshot without invoking CPU power changes.
    pub(super) fn sync_tool_settings(&mut self) {
        match self.scan_games() {
            Ok((name, pids, running)) => self.sync_tools(&name, &pids, running),
            Err(_) => self.tools.scan_failed(),
        }
        self.update_auto_timer();
    }

    pub(super) fn sync_tools(&mut self, name: &str, pids: &[u32], running: Flags) {
        let enabled = self.saved.game_tools();
        let now = mono_ms();
        let was_active = self.tools.active();
        self.tools.scan_error = false;
        self.tools.scanned_at = now;
        self.tools.live_pids.clear();
        if self.auto_session.as_ref().is_none_or(|s| s.game == name) {
            self.tools.live_pids.extend_from_slice(pids);
        }
        let game = (!name.is_empty() && enabled.contains(&true))
            .then(|| game_profile(name, &self.saved.auto_profile, &self.saved.game_profiles).delay_seconds);
        let mut owned = [false; 3];
        for t in START {
            let i = t.i();
            let slot = &mut self.tools.slots[i];
            owned[i] = slot.owned.running();
            if !owned[i] && (slot.running != running[i] || slot.status == "Managed") {
                slot.status = if !running[i] && was_active && enabled[i] { "Stopped" } else { "" };
            }
            slot.running = running[i] || owned[i];
            if owned[i] && slot.status != "Still open" {
                slot.status = "Managed";
            }
        }
        // App-lifetime and standalone HWiNFO tests have their own close events.
        if self.saved.hwinfo_start == HWINFO_WITH_APP || self.hw_test.is_some() {
            owned[Hwinfo.i()] = false;
        }
        if game.is_some() && !was_active {
            if START
                .iter()
                .any(|&t| enabled[t.i()] && !running[t.i()] && !file_exists(self.tools.path(t)))
            {
                self.locate_tools();
            }
            logf!("Game tools: {} detected", name);
        }
        let actions = self.tools.session.reconcile(now, game, enabled, running, owned);
        name.clone_into(&mut self.tools.game);
        if was_active && !self.tools.active() {
            logf!("Game tools: last listed game closed");
            self.update_auto_timer();
        }
        for action in actions {
            match action {
                Action::Launch(tool) => self.launch_tool(tool),
                Action::Close(tool) => self.queue_tool_close(tool),
            }
        }
        if self.tools.slots.iter().any(|s| s.closing.is_some()) {
            self.tool_close_tick();
        }
    }

    fn launch_tool(&mut self, t: Tool) {
        let slot = &mut self.tools.slots[t.i()];
        if slot.closing.is_some() || slot.owned.running() {
            return;
        }
        let path = slot.path.clone();
        if path.is_empty() || !file_exists(&path) {
            slot.status = "Not found";
            logf!("Game tools: {} not found. Check installation and rescan in Sensors.", t.name());
            return;
        }
        match slot.owned.start(t, &path) {
            Ok(note) => {
                if let Some(text) = note {
                    logf!("{text}");
                }
                slot.running = true;
                slot.status = "Managed";
                logf!("Game tools: started {} from {path}", t.name());
                if t == Hwinfo && !self.saved.hwinfo_chosen && self.saved.hwinfo_path != path {
                    self.saved.hwinfo_path = path;
                    let _ = self.save_settings();
                }
            }
            Err(e) => {
                slot.status = "Start failed";
                logf!("Game tools: {} failed to start from {path}: {e}", t.name());
            }
        }
    }

    pub(super) fn queue_tool_close(&mut self, t: Tool) {
        let slot = &mut self.tools.slots[t.i()];
        if slot.owned.running() && slot.closing.is_none() {
            slot.closing = Some(Closing::default());
        }
    }

    /// No sleeper or worker during a game. A short timer exists only until
    /// the handles signal or the close deadline passes.
    pub(super) fn tool_close_tick(&mut self) {
        self.kill_timer(TIMER_TOOL_CLOSE);
        let now = mono_ms();
        for t in STOP {
            let i = t.i();
            let defer = t == Rtss && self.tools.slots[Afterburner.i()].closing.is_some();
            let slot = &mut self.tools.slots[i];
            let Some(close) = slot.closing.as_mut() else { continue };
            let alive = slot.owned.running();
            let allow = self.saved.end_hidden_tools && t != Hwinfo && close.deadline_reached(now);
            let step = close.step(now, alive, defer, allow, allow && slot.owned.hidden());
            let done = match step {
                CloseStep::Request => {
                    slot.owned.request_close();
                    continue;
                }
                CloseStep::Wait => continue,
                CloseStep::Finished => true,
                CloseStep::LeftOpen => false,
                CloseStep::EndHidden => {
                    logf!("Game tools: trying opted-in hidden exit for {}", t.name());
                    slot.owned.end_hidden()
                }
            };
            slot.closing = None;
            slot.running = !done;
            slot.status = if done { "" } else { "Still open" };
            if done {
                logf!("Game tools: {} closed", t.name());
            } else {
                logf!("Game tools: {} did not exit. Left running.", t.name());
            }
            // Another game can begin during the brief asynchronous close.
            if self.tools.session.playing() && self.saved.game_tools()[i] {
                self.tools.session.retry(t);
            }
        }
        if self.tools.slots.iter().any(|s| s.closing.is_some()) {
            self.set_timer(TIMER_TOOL_CLOSE, 250);
        }
    }

    /// Normal Exit completely waits for the outstanding requests. During a
    /// Windows shutdown only post the requests, never block the system.
    pub(super) fn close_tools_on_exit(&mut self, wait: bool) {
        for t in STOP {
            self.queue_tool_close(t);
        }
        self.tool_close_tick();
        if !wait {
            if self.tools.slots[Rtss.i()].closing.is_some() {
                self.tools.slots[Rtss.i()].owned.request_close();
            }
            return;
        }
        let deadline = mono_ms() + 8500;
        while self.tools.slots.iter().any(|s| s.closing.is_some()) && mono_ms() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            self.tool_close_tick();
        }
    }

    pub(super) fn hw_mode_lifecycle(&mut self, previous: i32) {
        let mode = self.saved.hwinfo_start;
        if mode == HWINFO_WITH_APP {
            self.tools.slots[Hwinfo.i()].closing = None;
        }
        if previous == HWINFO_WITH_APP && mode == HWINFO_WITH_GAMES && self.hw_test.is_none() {
            if let Ok((name, _, _)) = self.scan_games() {
                if name.is_empty() {
                    self.queue_tool_close(Hwinfo);
                }
            }
        }
        self.sync_tool_settings();
    }
}
