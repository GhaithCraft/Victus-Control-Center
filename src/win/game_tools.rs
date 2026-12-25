//! Launch only installed companions. A matching process in a snapshot is never
//! adopted. All shutdown operations require a still-live original process handle.
use crate::logf;
use crate::policy::auto_profile::game_profile;
use crate::policy::game_tools::{afterburner_useful, Action, CloseStep, Closing, Flags, MsiStart, Session, Tool, START, STOP};
use crate::policy::hwinfo_launch::{HWINFO_WITH_APP, HWINFO_WITH_GAMES};
use crate::settings::Settings;
use crate::win::app::{App, TIMER_TOOL_CLOSE, TIMER_TOOL_START};
use crate::win::guard_process;
use crate::win::hwinfo::{file_exists, installation_dirs, reg_string, Owned, START_MANUALLY};
use crate::win::sys::{mono_ms, wide};
use crate::win::tray_start::{self, Watch};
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

/// Read again when a game starts: the user may have changed them. Unreadable settings count as
/// useful, so Afterburner still starts.
fn afterburner_idle(exe: &str) -> bool {
    let Some(dir) = Path::new(exe).parent().filter(|_| !exe.is_empty()) else { return false };
    let read = || -> std::io::Result<Vec<String>> {
        let mut texts = Vec::new();
        for entry in std::fs::read_dir(dir.join("Profiles"))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".cfg") && (name.starts_with("ven_") || name == "msiafterburner.cfg") {
                texts.push(String::from_utf8_lossy(&std::fs::read(entry.path())?).into_owned());
            }
        }
        Ok(texts)
    };
    // Without a GPU file and the general one there is nothing to judge.
    read().is_ok_and(|t| t.len() >= 2 && !afterburner_useful(t.iter().map(String::as_str)))
}

#[derive(Default)]
struct Slot {
    path: String,
    owned: Owned,
    startup: Option<Watch>,
    closing: Option<Closing>,
    status: &'static str,
    running: bool,
}

#[derive(Default)]
pub(crate) struct GameTools {
    session: Session,
    msi: MsiStart,
    /// Afterburner has nothing to do with its present settings.
    pub(super) msi_idle: bool,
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

    pub(super) fn menu_tools(&mut self) -> Flags {
        START.map(|t| {
            let s = &mut self.slots[t.i()];
            s.closing.is_none() && s.owned.live_pid().is_some()
        })
    }

    pub(super) fn rtss_ready(&self) -> bool {
        let s = &self.slots[Rtss.i()];
        if !s.running || s.closing.is_some() || s.path.is_empty() {
            return false;
        }
        // An already running RTSS may belong to another installation.
        let Ok(verified) = std::fs::canonicalize(&s.path) else {
            return false;
        };
        unsafe {
            use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
            let Some(snap) = crate::win::sys::Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else {
                return false;
            };
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap.0, &mut pe);
            while ok != 0 {
                if crate::win::sys::from_wide(&pe.szExeFile).eq_ignore_ascii_case("RTSS.exe")
                    && std::fs::canonicalize(crate::win::hwinfo::process_path(pe.th32ProcessID))
                        .is_ok_and(|path| path.as_os_str().eq_ignore_ascii_case(verified.as_os_str()))
                {
                    return true;
                }
                ok = Process32NextW(snap.0, &mut pe);
            }
        }
        false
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
    /// Called exactly once after a verified launch, including HWiNFO's
    /// separate With this app and Test start actions.
    pub(super) fn watch_start(&mut self, t: Tool, quiet: bool) {
        let slot = &mut self.tools.slots[t.i()];
        slot.startup = None;
        if quiet && guard_process::needs_tool_helper() {
            if let Some(pid) = slot.owned.live_pid() {
                match guard_process::tool_request("hide", pid) {
                    Ok(()) => return,
                    Err(e) => logf!("Game tools: {} windows cannot be hidden: {e}", t.name()),
                }
            }
        }
        slot.startup = slot.owned.live_pid().and_then(|pid| Watch::start(pid, quiet));
        self.tool_start_tick();
    }

    pub(super) fn tool_start_tick(&mut self) {
        self.kill_timer(TIMER_TOOL_START);
        let mut delay = None;
        for t in START {
            let slot = &mut self.tools.slots[t.i()];
            let Some(watch) = slot.startup.as_mut() else { continue };
            if slot.closing.is_some() || !watch.sweep(&mut slot.owned, t) {
                slot.startup = None;
                continue;
            }
            let interval = match slot.owned.started_secs().unwrap_or(12) {
                0 => 100,
                1..=3 => 200,
                _ => 500,
            };
            delay = Some(interval.min(delay.unwrap_or(interval)));
        }
        if let Some(ms) = delay {
            if !self.set_timer(TIMER_TOOL_START, ms) {
                for s in &mut self.tools.slots {
                    s.startup = None;
                }
                logf!("Game tools: the startup window timer is unavailable");
            }
        }
    }

    pub(super) fn tool_window_event(&mut self, hook: usize, window: usize, shown: bool) {
        for t in START {
            let slot = &mut self.tools.slots[t.i()];
            if let Some(watch) = slot.startup.as_mut().filter(|w| w.matches(hook)) {
                watch.inspect(&mut slot.owned, t, window as _, shown);
                break;
            }
        }
    }

    pub(super) fn show_tool(&mut self, t: Tool) {
        if t == Afterburner {
            self.tools.msi = MsiStart::Idle;
        }
        let slot = &mut self.tools.slots[t.i()];
        // Cancel the entire startup watch first so a restored or freshly
        // created sensor panel never gets minimized by the same request.
        slot.startup = None;
        if slot.closing.is_none() && guard_process::needs_tool_helper() {
            if let Some(pid) = slot.owned.live_pid() {
                if let Err(e) = guard_process::tool_request("show", pid) {
                    logf!("Game tools: {} cannot be shown: {e}", t.name());
                }
                return;
            }
        }
        if slot.closing.is_none() && !tray_start::reveal(&mut slot.owned, t) {
            self.alert(format!("{} has no window ready yet. Try its own tray icon.", t.name()));
        }
    }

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
        self.tools.msi_idle = afterburner_idle(self.tools.path(Afterburner));
    }

    pub(super) fn rescan_tools(&mut self) {
        self.locate_tools();
        if self.tune.status.starts_with("RTSS restore pending") {
            self.restore_limit();
        }
        if !self.tune.pending && self.tune.status.to_lowercase().contains("measur") && !self.tune.prefs.monitor_only {
            self.tune.game.clear();
            if let Some(live) = &mut self.tune.live {
                live.ctx.mixed = true;
            }
        }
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
        if let Some(&pid) = pids.first().filter(|_| !self.game_icons.contains_key(name)) {
            self.learn_game(&crate::win::hwinfo::process_path(pid));
        }
        let was_active = self.tools.active();
        if !was_active && !name.is_empty() {
            self.tools.msi_idle = afterburner_idle(self.tools.path(Afterburner));
        }
        let enabled = self.planned_tools(name);
        let now = mono_ms();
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
                slot.status = if !running[i] && was_active && enabled[i] {
                    "Stopped"
                } else {
                    ""
                };
            }
            slot.running = running[i] || owned[i];
            if owned[i] && slot.status != "Still open" {
                slot.status = "Managed";
            }
        }
        let mut retry_msi = false;
        {
            let i = Afterburner.i();
            let slot = &mut self.tools.slots[i];
            let check = &mut self.tools.msi;
            let eligible = game.is_some() && enabled[i] && was_active && slot.closing.is_none();
            if let Some((pid, age, code)) = slot.owned.exit.take() {
                if slot.closing.is_none() {
                    let status = code.map_or_else(|| "unknown".into(), |c| format!("0x{c:08X}"));
                    logf!(
                        "Game tools: MSI Afterburner PID {pid} exited after {age}s, code={status}, another instance={}.",
                        running[i]
                    );
                    check.lost(now, age < 10 && code.is_some());
                }
            }
            // If quiet launch was enabled while a legacy retry was pending,
            // do not let that earlier attempt open a shell prompt mid-game.
            if self.saved.quiet_start && matches!(*check, MsiStart::RetryAfter(_)) {
                *check = MsiStart::Failed;
            }
            let old = *check;
            let age = if owned[i] { slot.owned.started_secs() } else { None };
            if check.poll(now, eligible, running[i], age) {
                self.tools.session.retry(Afterburner);
                retry_msi = true;
            }
            match *check {
                MsiStart::Running if old != *check => {
                    logf!(
                        "Game tools: MSI Afterburner still running after {}s (original process handle).",
                        age.unwrap_or(0)
                    );
                }
                MsiStart::Watching { .. } if owned[i] => slot.status = "Starting",
                MsiStart::RetryAfter(_) => {
                    if slot.status != "Retry pending" {
                        logf!("Game tools: MSI Afterburner ended during startup. One retry after a fresh process scan.");
                    }
                    slot.status = "Retry pending";
                }
                MsiStart::Failed => slot.status = "Start failed",
                MsiStart::Idle if !owned[i] && matches!(slot.status, "Retry pending" | "Starting") => slot.status = "",
                _ => {}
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
            if self.saved.afterburner_games && !enabled[Afterburner.i()] && self.tools.msi_idle {
                logf!("Game tools: MSI Afterburner not started. It has no GPU settings to apply.");
            }
        }
        let actions = self.tools.session.reconcile(now, game, enabled, running, owned);
        name.clone_into(&mut self.tools.game);
        if was_active && !self.tools.active() {
            logf!("Game tools: last listed game closed");
            self.update_auto_timer();
        }
        let (launches, closes): (Vec<_>, Vec<_>) = actions.into_iter().partition(|a| matches!(a, Action::Launch(_)));
        for action in launches {
            if let Action::Launch(t) = action {
                self.launch_tool(t, t == Afterburner && retry_msi)
            }
        }
        self.sync_limit(name, enabled, !self.tools.active());
        for action in closes {
            if let Action::Close(tool) = action {
                self.queue_tool_close(tool);
            }
        }
        if self.tools.slots.iter().any(|s| s.closing.is_some()) {
            self.tool_close_tick();
        }
    }

    fn launch_tool(&mut self, t: Tool, retry: bool) {
        if self.saved.center.mode == crate::policy::center::Mode::Safe {
            return;
        }
        let quiet = self.saved.quiet_start;
        let slot = &mut self.tools.slots[t.i()];
        if slot.closing.is_some() || slot.owned.running() {
            return;
        }
        let path = slot.path.clone();
        if path.is_empty() || !file_exists(&path) {
            slot.status = "Not found";
            logf!(
                "Game tools: {} not found. Check installation and rescan in Sensors.",
                t.name()
            );
            return;
        }
        if t == Afterburner {
            if retry {
                logf!("Game tools: retrying MSI Afterburner once via Windows shell.");
            }
            // The watcher checks that the process survives startup. A quiet
            // attempt is always final, including if the preference changes.
            self.tools.msi = MsiStart::Watching { second: retry || quiet };
        }
        match slot.owned.start_with(t, &path, retry, quiet) {
            Ok(note) => {
                if let Some(text) = note {
                    logf!("{text}");
                }
                slot.running = true;
                if t == Afterburner {
                    slot.status = "Starting";
                    logf!(
                        "Game tools: MSI Afterburner process created (PID {:?}). Checking startup.",
                        slot.owned.live_pid()
                    );
                } else {
                    slot.status = "Managed";
                    logf!("Game tools: started {} in tray mode from {path}", t.name());
                }
                self.watch_start(t, quiet);
                if t == Hwinfo && !self.saved.hwinfo_chosen && self.saved.hwinfo_path != path {
                    self.saved.hwinfo_path = path;
                    let _ = self.save_settings();
                }
            }
            Err(e) => {
                slot.status = if quiet && e == START_MANUALLY { START_MANUALLY } else { "Start failed" };
                if t == Afterburner {
                    if quiet {
                        self.tools.msi = MsiStart::Idle;
                    } else {
                        self.tools.msi.lost(mono_ms(), true);
                    }
                }
                logf!("Game tools: {} failed to start from {path}: {e}", t.name());
            }
        }
    }

    pub(super) fn queue_tool_close(&mut self, t: Tool) {
        if t == Afterburner {
            self.tools.msi = MsiStart::Idle;
        }
        let slot = &mut self.tools.slots[t.i()];
        slot.startup = None;
        if slot.owned.running() && slot.closing.is_none() {
            slot.closing = Some(Closing::new(t));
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
            let again = close.asked();
            let step = close.step(now, alive, defer, allow, allow && slot.owned.hidden());
            let done = match step {
                CloseStep::Request => {
                    if again {
                        logf!("Game tools: {} is still open. Asking it to close again.", t.name());
                    }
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
            slot.owned.exit = None;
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
        self.restore_limit();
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

pub(super) fn program_roots() -> Vec<std::path::PathBuf> {
    ["ProgramFilesDir (x86)", "ProgramFilesDir"]
        .iter()
        .filter_map(|key| {
            let path = machine_value(r"SOFTWARE\Microsoft\Windows\CurrentVersion", key, KEY_WOW64_64KEY);
            if path.is_empty() {
                return None;
            }
            std::fs::canonicalize(path).ok()
        })
        .collect()
}
