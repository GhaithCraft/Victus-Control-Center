//! The program's state and the USB guard orchestration (ui.go): starting and stopping a guard,
//! the recovery worker, display-off handling, Windows sleep, hotkeys and the status texts.
//! Go's globals are the fields of `App`; its functions are methods with the same names.
//! Everything runs on the window's thread. Modal dialogs are queued as effects and run
//! after the current message is handled, so no dialog ever runs while the state is in use.

use super::guard_process::{self, GuardProcess};
use crate::forms::{self, ProfileForm};
use crate::logf;
use crate::policy::adaptive::{SessionStats, ThermalController};
use crate::policy::auto_cpu::{AutoCpuState, AutoNoticeState};
use crate::policy::auto_profile::AutoProfileSession;
use crate::policy::builtin_sensors::Calibrator;
use crate::policy::cpu_topology::{ClockCheck, CoreTypes};
use crate::policy::display_guard::{
    end_wakes_display, explains_wake, is_user_input, reoff_retry_delay, toggle_without_guard, DisplayOn, Ident, InputSource, Toggle, Wakes,
    DISPLAY_STATE_CHECK, FOREIGN_DESKTOP_INPUT, LATE_CAUSE, REWAKE_WINDOW, WAKE_CHECK, WAKE_TRIES,
};
use crate::policy::display_timeout::{reoff_step, ReoffStep, IDLE_OFF_FALLBACK, IDLE_OFF_OVERRIDES};
use crate::policy::guard_health::{active_sleep_state, off_confirmation, release_overdue, ActiveSleep, OffCheck, OFF_CONFIRM_WAIT, RELEASE_DEADLINE};
use crate::policy::power::sleep_wanted_for_mode;
use crate::policy::protected::{
    auto_arm_allowed, release_for_power_event, release_for_session_event, session_event_name, suspend_action, SleepCycle, SuspendAction,
};
use crate::policy::sample::SensorSample;
use crate::policy::selection::{targets, Device};
use crate::policy::Ms;
use crate::settings::Settings;
use crate::store::write_atomic;
use crate::ui::{Page, Ui};
use crate::win::builtin::PdhQuery;
use crate::win::device::{self, enumerate, enumerate_mode, journal_present, quick_recover, recover_pending, worker_mutex};
use crate::win::display_off;
use crate::win::hwinfo;
use crate::win::input_lock;
use crate::win::sys::{go_duration, io_text, last_error_text, mono_ms, now_ms, system32, wide};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, SetThreadExecutionState, UnregisterPowerSettingNotification, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    HPOWERNOTIFY,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, RegisterHotKey, LASTINPUTINFO};
use windows_sys::Win32::UI::Input::{
    GetRawInputDeviceList, RegisterRawInputDevices, RAWINPUTDEVICE, RAWINPUTDEVICELIST, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    KillTimer, PostMessageW, RegisterDeviceNotificationW, SetTimer, UnregisterDeviceNotification, DBT_DEVTYP_DEVICEINTERFACE,
    DEVICE_NOTIFY_ALL_INTERFACE_CLASSES, DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, HDEVNOTIFY, SC_MONITORPOWER, WM_SYSCOMMAND,
};

pub const TITLE: &str = "Victus Control Center";

/// GUID_CONSOLE_DISPLAY_STATE.
pub const DISPLAY_GUID: windows_sys::core::GUID = crate::win::power::guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);

pub const HOT_TOGGLE: i32 = 1;
pub const HOT_WAKE: i32 = 2;

pub const TIMER_POLL: usize = 3;
pub const TIMER_REFRESH: usize = 4;
pub const TIMER_AUTO_CPU: usize = 5;
pub const TIMER_HWINFO_TEST: usize = 6;
/// Checks a wake you asked for (12.0.6).
pub const TIMER_WAKE: usize = 7;
/// Tries the notification-area icon again until Windows takes it (12.5.1).
pub const TIMER_TRAY: usize = 9;
pub const TIMER_TOOL_CLOSE: usize = 10;
pub const TIMER_FRAMES: usize = 12;
pub const TIMER_TOOL_START: usize = 11;
pub const TIMER_SIGN_IN: usize = 15;

/// Questions whose answer continues a command.
#[derive(Debug, Clone, PartialEq)]
pub enum Then {
    ResetGames,
    RemoveGame(String),
    Profile(crate::ui::Btn, Option<String>, ProfileForm),
    TestHwinfo,
    OpenReport(PathBuf),
    Hibernate,
}

/// Work that must run after the current message, outside the program state: dialogs and
/// window destruction.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// A warning box titled with the program's name.
    Alert(String),
    /// A message box: text, title, MessageBoxW flags.
    Message(String, String, u32),
    /// A Yes/No box; Yes continues with `Then`.
    Ask(String, String, u32, Then),
    PickGame,
    PickHwinfo,
    /// Opens a file with its program; `fallback` is shown if that fails.
    Open(PathBuf, String),
    Destroy,
}

/// Live readings for the Overview page, collected only while the window is open.
#[derive(Debug, Clone, Default)]
pub struct Live {
    pub points: VecDeque<(i64, f64, bool)>,
    pub last: Option<SensorSample>,
    /// FPS is kept separate so an RTSS-only reading cannot create fake CPU/GPU values.
    pub tool_fps: Option<(String, f64)>,
    pub source: String,
    pub note: String,
    pub now: i64,
}

pub struct App {
    pub hwnd: HWND,
    pub edit: HWND,
    pub saved: Settings,
    pub types: CoreTypes,
    // ui.go
    pub active: bool,
    pub off_requested: bool,
    pub seen_off: bool,
    pub test_mode: bool,
    pub hot_ok: bool,
    pub releasing: bool,
    pub protected_sleep: bool,
    pub auto_cycle: SleepCycle,
    pub display_known: bool,
    pub display_off: bool,
    /// The last display state Windows reported (0 off, 1 on, 2 dimmed).
    pub display_value: u32,
    pub auto_arm_deadline: Ms,
    pub session_dir: PathBuf,
    pub devices: Vec<Device>,
    pub(super) worker: Option<GuardProcess>,
    pub(super) standby: Option<guard_process::Standby>,
    pub worker_ending: bool,
    pub worker_restoring: bool,
    pub last_status: String,
    pub arm_time: Ms,
    pub last_heartbeat: Ms,
    pub off_request_time: Ms,
    pub sleep_held: bool,
    pub off_input_tick: u32,
    pub off_input_known: bool,
    pub off_send_at: Option<Ms>,
    pub off_retries: usize,
    pub wake_at_end: bool,
    pub guard_note: String,
    pub release_since: Option<Ms>,
    pub off_rechecked_at: Option<Ms>,
    pub hot_toggle_ok: bool,
    pub hot_wake_ok: bool,
    pub notify: HPOWERNOTIFY,
    pub status: String,
    pub record_pending: bool,
    /// External USB mice found by the last refresh (None: not listed yet).
    pub targets_found: Option<usize>,
    // 12.0.1 and 12.0.2: where input came from while the display was off (raw input), and
    // what else turned the display on.
    /// Raw input is registered for this guard.
    pub raw_input: bool,
    /// You pressed a key, used the touchpad or a device that was connected before the guard.
    pub user_input_off: bool,
    /// Screen off by itself while you are away; apart from the guard.
    pub rest: crate::win::rest::Rest,
    /// Raw input devices present when the guard was armed (None: not known; then every device
    /// counts as present, as in 12.0.1).
    pub raw_known: Option<HashSet<isize>>,
    /// Raw input devices connected during the guard, and when.
    pub raw_arrived: HashMap<isize, Ms>,
    /// Raw input devices already identified, by handle.
    pub raw_devices: HashMap<isize, Ident>,
    /// The last device change, charger change or input from a device the guard ignores, and
    /// what it was: a display wake soon after it is put down to it.
    pub cause: Option<(Ms, &'static str)>,
    /// The last device connected or removed, or charger plugged in or out (12.0.3): USB input
    /// soon after it is part of it.
    pub changed_at: Option<Ms>,
    /// When to turn the display off once more if it is still on, and how often that was done
    /// since the last wake (12.0.3).
    pub reoff_next: Option<Ms>,
    pub reoff_tries: u32,
    /// When to ask Windows for the display state again (12.0.3).
    pub state_check_at: Ms,
    /// This guard turns the display off through Windows' display timeout, because the PC uses
    /// Modern Standby (12.0.3, see display_off); since when, and whether it fell back to
    /// turning it off directly.
    pub idle_off: bool,
    pub idle_off_since: Option<Ms>,
    pub idle_fallback_sent: bool,
    /// The programs holding display requests were looked up for this display-off (12.0.4).
    pub idle_overrides_done: bool,
    /// Only Ctrl+Alt+F9 / F12 end this guard; keys and the touchpad are swallowed while the
    /// screen is off (12.0.5), and whether that lock is on.
    pub shortcut_only: bool,
    pub input_locked: bool,
    /// Whether this guard can tell when another desktop (the lock screen, Ctrl+Alt+Del) has
    /// the keyboard; read when the lock starts, with you at the desktop (12.0.6).
    pub desktop_check: bool,
    /// Windows locked the session during this guard, and when the lock screen last came on
    /// without input we could see (12.5.2).
    pub session_locked: bool,
    pub locked_wake: Option<Ms>,
    /// When the screen last came on from off, and when a guard last ended: Ctrl+Alt+F9 then
    /// wakes instead of starting a guard (12.0.6).
    pub display_on_at: Option<Ms>,
    pub guard_ended_at: Option<Ms>,
    /// A wake you asked for, while it is checked (TIMER_WAKE): tries so far (0: none under
    /// way) and why.
    pub wake_tries: u32,
    pub wake_why: String,
    /// The display wakes of this guard.
    pub wakes: Wakes,
    /// When the display was last turned off again after a wake.
    pub reoff_at: Option<Ms>,
    /// Device notifications for every interface class, while a display guard is armed.
    pub dev_notify: HDEVNOTIFY,
    /// What this guard logged already (each device and input source once).
    pub logged: HashSet<String>,
    /// Whether the PC runs on the charger, as last reported.
    pub ac_line: Option<bool>,
    // auto_cpu_windows.go
    pub game_names: BTreeSet<String>,
    pub whatsapp: crate::win::whatsapp::Keeper,
    pub gpu_lock: crate::win::gpu_lock::Watch,
    pub(super) game_icons: std::collections::BTreeMap<String, String>,
    pub cpu_state: AutoCpuState,
    pub cpu_notice: AutoNoticeState,
    pub cpu_paused_until: Option<Ms>,
    pub auto_message: String,
    // auto_profile_windows.go
    pub auto_session: Option<AutoProfileSession>,
    pub session_error: Option<String>,
    pub session_verified: bool,
    pub recovery_on_startup: bool,
    pub form: ProfileForm,
    // Unsaved CPU edits belong to the named executable, or None for global.
    pub profile_game: Option<String>,
    pub profile_base: ProfileForm,
    pub profile_drafts: HashMap<Option<String>, ProfileForm>,
    pub profile_status: String,
    // adaptive_windows.go
    pub adaptive: ThermalController,
    pub adaptive_stats: SessionStats,
    /// The game session's readings for its report, and the reports kept (12.1.0).
    pub report: Option<crate::policy::session_report::Recorder>,
    pub reports: Vec<crate::policy::session_report::Report>,
    /// Your saved setup and the last check of it (12.1.0).
    pub setup: crate::win::setup_check::SetupState,
    /// The battery during a game session (12.2.0).
    pub session_battery: Option<crate::win::battery::SessionBattery>,
    /// When the GPU's strain and the battery are read next in a session (every 30 s, 12.2.1).
    pub extras_due: Ms,
    /// The open window's live view rests while a full-screen program covers it (12.2.1).
    pub live_resting: bool,
    pub adaptive_clocks: ClockCheck,
    pub adaptive_wait_since: Option<Ms>,
    pub adaptive_wait_logged: String,
    pub adaptive_wait_notified: bool,
    pub warned_floor: bool,
    /// Since when the cap is at the minimum with the average above the target (12.6.0).
    pub floor_since: Option<Ms>,
    /// The session the controller state belongs to (Go compared session pointers).
    pub adaptive_game: Option<(String, Ms)>,
    pub session_started: Ms,
    pub session_pdh: Option<PdhQuery>,
    /// A game not in the library (12.8.0): who fills the screen, the GPU engines' use while
    /// one does, the program named in this run, and whether the last notification named it.
    pub finder: crate::policy::game_finder::Finder,
    pub gpu_engines: Option<crate::win::builtin::GpuEngines>,
    pub suggested: Option<String>,
    pub games_balloon: bool,
    pub calib: Calibrator,
    pub sensor_status: String,
    pub last_session_sample: Option<SensorSample>,
    // thermal_windows.go
    pub thermal_text: String,
    pub preset: Option<usize>,
    pub applied: Option<[u32; 3]>,
    // Process handles and game-only lifecycle, independent of CPU policy.
    pub(super) omen: crate::win::omen::Runtime,
    pub(super) center: crate::win::center::Runtime,
    pub(super) tune: crate::win::tuning::Runtime,
    pub(super) tools: crate::win::game_tools::GameTools,
    pub hw_test: Option<(String, Ms)>,
    pub check_note: String,
    // The window
    pub ui: Ui,
    pub selected_game: Option<usize>,
    pub live: Live,
    pub events: Vec<String>,
    pub effects: Vec<Effect>,
    pub tray_added: bool,
    /// The window waits minimized on the taskbar only because the notification-area icon is
    /// missing; it moves there once the icon is added (12.5.1).
    pub tray_fallback: bool,
    /// Tries since the icon went missing (0: none missing).
    pub tray_tries: u32,
}

pub fn root() -> PathBuf {
    device::root().to_path_buf()
}

pub fn session_path() -> PathBuf {
    root().join("auto-cpu-session.json")
}

impl App {
    pub fn new(saved: Settings, types: CoreTypes) -> App {
        let form = ProfileForm::show(&saved.auto_profile);
        App {
            hwnd: std::ptr::null_mut(),
            edit: std::ptr::null_mut(),
            saved,
            types,
            active: false,
            off_requested: false,
            seen_off: false,
            test_mode: false,
            hot_ok: false,
            releasing: false,
            protected_sleep: false,
            auto_cycle: SleepCycle::new(0, false),
            display_known: false,
            display_off: false,
            display_value: 0,
            auto_arm_deadline: 0,
            session_dir: PathBuf::new(),
            devices: Vec::new(),
            worker: None,
            standby: None,
            worker_ending: false,
            worker_restoring: false,
            last_status: String::new(),
            arm_time: 0,
            last_heartbeat: 0,
            off_request_time: 0,
            sleep_held: false,
            off_input_tick: 0,
            off_input_known: false,
            off_send_at: None,
            off_retries: 0,
            wake_at_end: false,
            guard_note: String::new(),
            release_since: None,
            off_rechecked_at: None,
            hot_toggle_ok: false,
            hot_wake_ok: false,
            notify: 0,
            status: "Ready.".into(),
            record_pending: false,
            targets_found: None,
            raw_input: false,
            user_input_off: false,
            rest: Default::default(),
            raw_known: None,
            raw_arrived: HashMap::new(),
            raw_devices: HashMap::new(),
            cause: None,
            changed_at: None,
            reoff_next: None,
            reoff_tries: 0,
            state_check_at: 0,
            idle_off: false,
            idle_off_since: None,
            idle_fallback_sent: false,
            idle_overrides_done: false,
            shortcut_only: false,
            input_locked: false,
            desktop_check: false,
            session_locked: false,
            locked_wake: None,
            display_on_at: None,
            guard_ended_at: None,
            wake_tries: 0,
            wake_why: String::new(),
            wakes: Wakes::default(),
            reoff_at: None,
            dev_notify: std::ptr::null_mut(),
            logged: HashSet::new(),
            ac_line: None,
            game_names: BTreeSet::new(),
            whatsapp: Default::default(),
            gpu_lock: Default::default(),
            game_icons: Default::default(),
            cpu_state: AutoCpuState::default(),
            cpu_notice: AutoNoticeState::default(),
            cpu_paused_until: None,
            auto_message: "Auto is off. Manual profiles available.".into(),
            auto_session: None,
            session_error: None,
            session_verified: false,
            recovery_on_startup: false,
            form,
            profile_game: None,
            profile_base: form,
            profile_drafts: HashMap::new(),
            profile_status: "Editing global profile. Changes apply next game session.".into(),
            adaptive: ThermalController::default(),
            adaptive_stats: SessionStats::default(),
            report: None,
            reports: Vec::new(),
            setup: Default::default(),
            session_battery: None,
            extras_due: 0,
            live_resting: false,
            adaptive_clocks: ClockCheck::default(),
            adaptive_wait_since: None,
            adaptive_wait_logged: String::new(),
            adaptive_wait_notified: false,
            warned_floor: false,
            floor_since: None,
            adaptive_game: None,
            session_started: 0,
            session_pdh: None,
            finder: Default::default(),
            gpu_engines: None,
            suggested: None,
            games_balloon: false,
            calib: Calibrator::default(),
            sensor_status: "Idle | sensor polling off".into(),
            last_session_sample: None,
            thermal_text: "Reading CPU settings...".into(),
            preset: None,
            applied: None,
            omen: Default::default(),
            center: Default::default(),
            tune: Default::default(),
            tools: Default::default(),
            hw_test: None,
            check_note: String::new(),
            ui: Ui {
                arabic: crate::win::language::arabic(),
                page: Some(Page::Overview),
                ..Default::default()
            },
            selected_game: None,
            live: Live::default(),
            events: Vec::new(),
            effects: Vec::new(),
            tray_added: false,
            tray_fallback: false,
            tray_tries: 0,
        }
    }

    pub fn alert(&mut self, s: impl Into<String>) {
        self.effects.push(Effect::Alert(s.into()));
    }

    /// state(): the guard's status line, also written to the log.
    pub fn state(&mut self, s: impl Into<String>) {
        self.status = s.into();
        logf!("{}", self.status);
    }

    pub fn save_settings(&mut self) -> Result<(), String> {
        let r = write_atomic(&root().join("settings.json"), self.saved.to_json().as_bytes()).map_err(|e| io_text(&e));
        if let Err(e) = &r {
            logf!("settings save: {e}");
        }
        r
    }

    pub fn monitor(&self, value: isize) {
        unsafe { PostMessageW(self.hwnd, WM_SYSCOMMAND, SC_MONITORPOWER as usize, value) };
    }

    /// Ctrl+Alt+F9 or Ctrl+Alt+F12, from RegisterHotKey (`lock` None) or from the key lock
    /// (its HELD_* flags). Every one is logged (12.0.6).
    pub fn shortcut(&mut self, id: i32, lock: Option<usize>) {
        let name = match id {
            HOT_TOGGLE => "Ctrl+Alt+F9",
            HOT_WAKE => "Ctrl+Alt+F12",
            _ => return,
        };
        let via = match lock {
            None => "hotkey".to_string(),
            Some(f) => {
                let held: Vec<&str> = [(input_lock::HELD_CTRL, "Ctrl"), (input_lock::HELD_ALT, "Alt")]
                    .into_iter()
                    .filter(|&(b, _)| f & b != 0)
                    .map(|(_, n)| n)
                    .collect();
                if held.is_empty() {
                    "heard by the key lock".to_string()
                } else {
                    format!("heard by the key lock; {} held from before the lock", held.join(" and "))
                }
            }
        };
        logf!("Shortcut {name} ({via})");
        if id == HOT_WAKE {
            self.manual_restore();
        } else if self.active {
            self.stop("F9", true);
        } else {
            match toggle_without_guard(self.display_known && self.display_off, self.display_on_at, self.guard_ended_at, mono_ms()) {
                Toggle::Start => self.begin(false),
                Toggle::WakeOnly(why) => {
                    logf!("Ctrl+Alt+F9 starts no guard now ({why}); it wakes the screen");
                    self.wake_screen("Ctrl+Alt+F9");
                }
            }
        }
    }

    /// Turns the screen on for you. SC_MONITORPOWER -1 alone often leaves it dark since
    /// Windows 8, so a one-pixel software pointer move goes with it (the key lock lets software
    /// input through) and the display idle timer is reset; the screen's state is then checked
    /// every WAKE_CHECK, and the wake sent again while it still reports off, up to WAKE_TRIES
    /// (12.0.6).
    pub fn wake_screen(&mut self, why: &str) {
        self.monitor(-1);
        if self.wake_tries > 0 || (self.display_known && self.display_value == 1) {
            return; // a wake under way, or the screen is on
        }
        self.wake_why = why.to_string();
        self.wake_nudge();
        self.set_timer(TIMER_WAKE, WAKE_CHECK as u32);
    }

    fn wake_nudge(&mut self) {
        self.wake_tries += 1;
        unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED) };
        if self.wake_tries > 1 {
            self.monitor(-1);
        }
        if let Err(e) = display_off::nudge() {
            logf!("Wake ({}): the pointer nudge was refused ({e})", self.wake_why);
        }
    }

    /// TIMER_WAKE.
    pub fn wake_tick(&mut self) {
        let on = self.display_known && self.display_value == 1;
        if !on && self.display_known && self.wake_tries < WAKE_TRIES {
            self.wake_nudge();
            return;
        }
        self.kill_timer(TIMER_WAKE);
        let (why, tries) = (std::mem::take(&mut self.wake_why), std::mem::replace(&mut self.wake_tries, 0));
        let after = if tries > 1 { format!(" after {tries} tries") } else { String::new() };
        if on {
            logf!("Screen on ({why}){after}");
        } else if !self.display_known {
            logf!("Wake sent ({why}); Windows does not report the display state here");
        } else {
            logf!(
                "Screen still reported {} ({why}){after}; a key or the touchpad turns it on now",
                if self.display_value == 2 { "dimmed" } else { "off" }
            );
        }
    }

    pub fn set_timer(&self, id: usize, ms: u32) -> bool {
        // Background work (Auto's step, the window's refresh, the setup check) may run with
        // Windows' own wake-ups, up to a tenth later, so the CPU wakes less often (12.2.1).
        // The guard's timers stay exact.
        let loose = matches!(id, TIMER_AUTO_CPU | TIMER_REFRESH | crate::win::setup_check::TIMER_SETUP);
        unsafe {
            if loose {
                windows_sys::Win32::UI::WindowsAndMessaging::SetCoalescableTimer(self.hwnd, id, ms, None, (ms / 10).max(1)) != 0
            } else {
                SetTimer(self.hwnd, id, ms, None) != 0
            }
        }
    }

    pub fn kill_timer(&self, id: usize) {
        unsafe { KillTimer(self.hwnd, id) };
    }

    /// Lists the external USB mice (with the reasons for every candidate in the log).
    pub fn refresh(&mut self) {
        if self.active {
            return;
        }
        let ds = match enumerate_mode(true) {
            Ok(ds) => ds,
            Err(e) => {
                self.state(format!("Enumeration failed: {e}"));
                return;
            }
        };
        self.devices = ds;
        self.record_pending = journal_present();
        match targets(&self.devices) {
            Err(e) => {
                self.targets_found = Some(0);
                self.state(format!("{e} See events.log in LocalAppData\\VictusPointerGuardV11 for rejection reasons."))
            }
            Ok(ts) => {
                self.targets_found = Some(ts.len());
                self.state(format!(
                    "Ready: {} external USB mouse interface(s) detected automatically. No selection needed.",
                    ts.len()
                ))
            }
        }
    }

    pub fn device_labels(&self) -> Vec<String> {
        self.devices
            .iter()
            .map(|d| {
                if d.problem != 0 {
                    format!("[problem {}] {}", d.problem, d.id)
                } else {
                    d.id.clone()
                }
            })
            .collect()
    }

    /// All power calls occur on the window's thread. Never keep the system awake unless this
    /// guard has received a confirmed display-off notification.
    pub fn sync_sleep_policy(&mut self) -> bool {
        // 12.0.4: through the display timeout, the PC is kept awake from the moment it is set,
        // not only once the display is off, so the screen-off cannot slip into a sleep.
        let off = self.seen_off || self.idle_off_since.is_some();
        let want = sleep_wanted_for_mode(
            self.protected_sleep,
            self.active,
            self.off_requested,
            off,
            self.releasing,
            self.saved.keep_awake,
        );
        if want == self.sleep_held {
            return true;
        }
        let mut flags = ES_CONTINUOUS; // clears the previous request
        if want {
            flags |= ES_SYSTEM_REQUIRED;
        }
        if unsafe { SetThreadExecutionState(flags) } == 0 {
            logf!("Power policy update failed (want={want}): {}", crate::win::sys::last_error_text());
            return false;
        }
        self.sleep_held = want;
        logf!("Sleep prevention active: {}", self.sleep_held);
        true
    }

    pub fn last_input_tick() -> (u32, bool) {
        let mut v = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let ok = unsafe { GetLastInputInfo(&mut v) } != 0;
        (v.dwTime, ok)
    }

    pub fn stop(&mut self, reason: &str, wake: bool) {
        if wake && self.active {
            self.wake_at_end = true;
        }
        if self.active && self.releasing {
            if wake {
                self.wake_screen(reason);
            }
            return;
        }
        // The keys and touchpad and the display timeout first (before a sleep that may follow),
        // then power, even if mouse recovery is still running. The screen you asked for comes
        // right after the lock (with its black layer) and the brightness and timeouts, which
        // take milliseconds; the overrides, one powercfg run each, follow (12.0.6, 12.0.7).
        input_lock::stop();
        self.input_locked = false;
        display_off::restore_values("guard ending");
        if wake {
            self.wake_screen(reason);
        }
        display_off::restore("guard ending");
        self.releasing = true;
        self.seen_off = false;
        (self.session_locked, self.locked_wake) = (false, None);
        if self.active && self.release_since.is_none() {
            self.release_since = Some(mono_ms());
        }
        if self.active {
            self.guard_ended_at = Some(mono_ms());
        }
        self.sync_sleep_policy();
        if self.active {
            if let Err(e) = std::fs::write(self.session_dir.join("release"), "release") {
                logf!("Release request failed: {}", io_text(&e));
                self.effects.push(Effect::Destroy);
            }
            self.state(format!("Restoring mouse: {reason}"));
        } else {
            self.state(reason);
        }
    }

    /// Called only by Windows' suspend notification; never requests sleep itself.
    pub fn on_suspend(&mut self) {
        logf!("Windows suspend notification");
        self.rest_end("Windows suspend", false);
        match suspend_action(self.active, self.protected_sleep, self.saved.auto_sleep) {
            SuspendAction::ReleaseDisplay => {
                // The PC really sleeps: it asks for sign-in, as Windows would have.
                if crate::win::sign_in::release("Windows suspend") && unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() } == 0 {
                    logf!("The session could not be locked before sleep: {}", last_error_text());
                }
                self.stop("Windows suspend; display guard released", false);
                return;
            }
            SuspendAction::Ignore => {
                if self.active && active_sleep_state(self.protected_sleep, self.releasing || self.worker_restoring) == ActiveSleep::Restoring {
                    logf!("Sleep started while the previous protection was still restoring the mouse; this sleep is not protected");
                    crate::win::window::guard_notice(
                        self,
                        "Sleep protection skipped",
                        "The PC went to sleep again while the previous protection was still restoring the mouse, so this sleep was not protected.",
                    );
                } else if self.active {
                    logf!(
                        "Suspend notification during an armed protection; it stays armed (phase {})",
                        self.auto_cycle.phase as u8
                    );
                }
                return;
            }
            SuspendAction::StartAuto => {}
        }
        if self.standby.is_none() {
            logf!("Automatic sleep protection unavailable. Sleep left unchanged.");
            return;
        }
        self.auto_arm_deadline = now_ms() + 1400;
        self.begin_mode(false, true);
        if !self.active {
            return;
        }
        // The system grants roughly two seconds. Never wait for recovery here.
        while auto_arm_allowed(now_ms(), self.auto_arm_deadline, false) {
            let b = std::fs::read_to_string(self.session_dir.join("status")).unwrap_or_default();
            if b == "ARMED" {
                self.last_status = "ARMED".into();
                self.state("Automatic sleep protection armed. Wake with power button or supported keyboard.");
                return;
            }
            if b.starts_with("ERROR:") || b.starts_with("DONE:") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        self.stop("automatic sleep guard did not arm within safe budget", false);
    }

    pub fn begin(&mut self, test: bool) {
        self.begin_mode(test, false)
    }

    pub fn begin_mode(&mut self, test: bool, protected: bool) {
        let fail = |app: &mut App, s: &str| {
            if protected {
                app.state(format!("Automatic sleep guard skipped: {s}"));
                crate::win::window::guard_notice(app, "Sleep protection skipped", s);
            } else {
                app.alert(s);
            }
        };
        if self.active {
            self.stop("toggle", true);
            return;
        }
        self.rest_end("the display guard starts", false);
        if !self.sync_sleep_policy() {
            fail(self, "Cannot clear previous power request. Restart the guard before proceeding.");
            return;
        }
        if self.notify == 0 || !protected {
            // Fresh display notifications before relying on them: Windows reports the current
            // state at once. A registration that failed earlier is retried here instead of
            // refusing every guard until a restart. Skipped when entering sleep (two seconds).
            self.refresh_display_notifications("");
        }
        if self.notify == 0 {
            fail(self, "Display state notifications unavailable. Guard cannot safely arm.");
            return;
        }
        if !self.ensure_hotkeys("before starting a guard") {
            fail(self, "Emergency hotkeys Ctrl+Alt+F9 and Ctrl+Alt+F12 are in use by another program, so the guard cannot arm safely. Close that program; the guard tries the hotkeys again each time it starts.");
            return;
        }
        for name in [
            "Local\\VictusPointerGuardV10",
            "Local\\VictusPointerGuardV9",
            "Local\\VictusPointerGuardV8",
            "Local\\VictusPointerGuardV7",
        ] {
            let n = wide(name);
            let h = unsafe { windows_sys::Win32::System::Threading::OpenMutexW(0x0010_0000, 0, n.as_ptr()) };
            if crate::win::sys::Handle::new(h).is_some() {
                fail(self, "Close older guard versions before arming.");
                return;
            }
        }
        if !protected {
            let ds = match enumerate() {
                Ok(ds) => ds,
                Err(e) => {
                    self.state(e);
                    return;
                }
            };
            if let Err(e) = targets(&ds) {
                self.refresh();
                self.state(e);
                return;
            }
        }
        if journal_present() && !quick_recover("before starting a guard") {
            fail(
                self,
                "A previous mouse recovery is still pending: the mouse it lists is not back yet. Press Wake / restore, or reconnect the mouse to its original USB port.",
            );
            return;
        }
        let dir = match make_cycle_dir() {
            Ok(d) => d,
            Err(e) => {
                self.state(e);
                return;
            }
        };
        if let Err(e) = std::fs::write(dir.join("heartbeat"), "alive") {
            self.state(io_text(&e));
            return;
        }
        // 12.0.4: up to 24 hours (was 8), so long work with the screen off is not cut short.
        let duration = if test { 20 } else { 86400 };
        let mode = if protected {
            format!("sleep:{}", self.auto_arm_deadline)
        } else {
            duration.to_string()
        };
        let child = if protected {
            self.standby
                .as_ref()
                .ok_or_else(|| std::io::Error::other("automatic sleep guard unavailable"))
                .and_then(|w| w.arm(&dir, &mode))
        } else {
            GuardProcess::start(&dir, &mode)
        };
        if let Err(e) = &child {
            logf!("Guard request was not started: {}", io_text(e));
            let _ = std::fs::remove_file(dir.join("heartbeat"));
            let _ = std::fs::remove_dir(&dir);
        }
        let child = match child {
            Ok(c) => c,
            Err(e) => {
                self.state(io_text(&e));
                return;
            }
        };
        self.worker = Some(child);
        self.worker_ending = false;
        self.worker_restoring = false;
        self.release_since = None;
        self.off_rechecked_at = None;
        self.session_dir = dir;
        self.active = true;
        // Its request to keep the screen on must not hold this guard's screen on.
        self.rest_configure();
        self.protected_sleep = protected;
        let now = mono_ms();
        if protected {
            self.auto_cycle = SleepCycle::new(now, self.display_known && self.display_off);
        }
        self.test_mode = test;
        self.off_send_at = None;
        self.off_retries = 0;
        self.guard_note.clear();
        self.wake_at_end = false;
        self.wakes = Wakes::default();
        self.reoff_at = None;
        self.reoff_next = None;
        self.reoff_tries = 0;
        self.state_check_at = mono_ms() + DISPLAY_STATE_CHECK;
        self.cause = None;
        self.changed_at = None;
        self.logged.clear();
        self.idle_off = !protected && display_off::modern_standby();
        self.idle_off_since = None;
        self.idle_fallback_sent = false;
        self.idle_overrides_done = false;
        self.shortcut_only = !protected && self.saved.wake_shortcut_only;
        self.off_requested = protected;
        self.seen_off = protected && self.display_known && self.display_off;
        self.off_request_time = now;
        self.off_input_known = false;
        if self.seen_off {
            (self.off_input_tick, self.off_input_known) = App::last_input_tick();
        }
        self.releasing = false;
        self.last_status.clear();
        self.arm_time = now;
        self.last_heartbeat = now;
        self.user_input_off = false;
        if !protected {
            self.ac_line = Some(crate::win::power::on_ac());
            self.register_raw_input(true);
            self.register_device_notices(true);
        }
        if !self.set_timer(TIMER_POLL, 100) {
            self.stop("timer failed", false);
            self.effects.push(Effect::Destroy);
            return;
        }
        self.state("Detecting external USB mice and starting independent recovery worker...");
    }

    pub fn poll(&mut self) {
        if !self.active {
            return;
        }
        let now = mono_ms();
        if self.off_send_at.is_some_and(|t| now >= t) {
            self.off_send_at = None;
            self.off_request_time = now;
            self.turn_off(now);
        }
        if self.idle_off && !self.seen_off && !self.releasing {
            let since = self.idle_off_since.map(|t| now - t);
            if !self.idle_overrides_done && since.is_some_and(|d| d >= IDLE_OFF_OVERRIDES) {
                // A program keeping the screen on (a game, a video) holds a display request.
                self.idle_overrides_done = true;
                logf!(
                    "Display still on {} after setting the display timeout: {}",
                    go_duration(IDLE_OFF_OVERRIDES),
                    display_off::hold_display_requests()
                );
            }
            if !self.idle_fallback_sent && since.is_some_and(|d| d >= IDLE_OFF_FALLBACK) {
                self.idle_fallback_sent = true;
                log_power_requests("the display timeout did not turn the display off");
                if self.saved.keep_awake {
                    // Turning it off directly would put this PC to sleep and stop your work.
                    logf!(
                        "Display still on {} after setting the display timeout; it goes off once nothing keeps it on (it is not turned off directly: on this PC that is a sleep)",
                        go_duration(IDLE_OFF_FALLBACK)
                    );
                } else {
                    logf!(
                        "Display still on {} after setting the display timeout; turning it off directly (the PC may sleep: keep awake is off)",
                        go_duration(IDLE_OFF_FALLBACK)
                    );
                    self.monitor(2);
                }
            }
        }
        if now - self.last_heartbeat > 1000 && !self.releasing {
            if std::fs::write(self.session_dir.join("heartbeat"), "alive").is_err() {
                self.stop("heartbeat failed", false);
            }
            self.last_heartbeat = mono_ms();
        }
        if !self.releasing && self.off_requested && self.protected_sleep {
            if let Some(reason) = self.auto_cycle.release_reason(mono_ms()) {
                self.stop(reason, false);
            }
        } else if !self.releasing && self.off_requested {
            match off_confirmation(
                self.seen_off,
                self.off_send_at.is_none(),
                self.off_request_time,
                self.off_rechecked_at,
                mono_ms(),
            ) {
                OffCheck::Recheck => {
                    // A missed notification must not end the guard: ask Windows for the state again.
                    self.off_rechecked_at = Some(mono_ms());
                    logf!(
                        "Display-off not confirmed after {}; asking Windows for the current display state",
                        go_duration(OFF_CONFIRM_WAIT)
                    );
                    self.refresh_display_notifications("display-off not confirmed");
                }
                OffCheck::GiveUp => {
                    log_power_requests("the display did not turn off");
                    self.guard_note = if self.idle_off && self.saved.keep_awake {
                        "Windows did not turn the display off, so the guard stopped. Something kept the screen on: keyboard or touchpad input, or a program or driver whose display request could not be overridden. Turning the display off directly would put this PC to sleep and stop your work, so the program does not do that. events.log lists what Windows reports.".into()
                    } else {
                        "Windows did not turn the display off, so the guard stopped. Another program may be keeping the screen on; events.log lists the programs Windows reports.".into()
                    };
                    self.stop("display-off confirmation timeout", false);
                }
                OffCheck::Wait => {}
            }
            if !self.releasing && self.seen_off {
                let now = mono_ms();
                // 12.0.3: a display still on after it was turned off again is turned off once
                // more on a schedule, until it is off or you are back.
                if !self.display_off && self.reoff_next.is_some_and(|t| now >= t) {
                    self.reoff_tries += 1;
                    self.reoff_next = Some(now + reoff_retry_delay(self.reoff_tries));
                    match reoff_step(self.idle_off, self.saved.keep_awake, self.reoff_tries) {
                        ReoffStep::Direct => {
                            logf!("Display still on; turning it off directly (attempt {})", self.reoff_tries + 1);
                            self.monitor(2);
                        }
                        ReoffStep::Overrides => {
                            logf!("Display still on (attempt {}): {}", self.reoff_tries + 1, display_off::hold_display_requests());
                            display_off::reassert();
                        }
                        ReoffStep::Reassert => {
                            // Windows turns it off a second after the last input; the timeout is
                            // set again in case something changed it.
                            logf!(
                                "Display still on; setting the {} s display timeout again (attempt {})",
                                crate::policy::display_timeout::IDLE_OFF_SECONDS,
                                self.reoff_tries + 1
                            );
                            display_off::reassert();
                        }
                    }
                }
                // In case Windows turned the display on without a notification reaching this
                // program, the state is asked for again now and then (a new registration is
                // answered with the current state).
                if now >= self.state_check_at {
                    self.state_check_at = now + DISPLAY_STATE_CHECK;
                    self.refresh_display_notifications("");
                }
                input_lock::beat();
                if self.input_locked && !input_lock::alive() {
                    logf!("The key lock's thread ended unexpectedly; starting it again");
                    self.input_locked = input_lock::start(self.hwnd, HOT_TOGGLE, HOT_WAKE);
                }
                if self.shortcut_only {
                    // Only Ctrl+Alt+F9 / F12 end the guard (12.0.5).
                } else if self.raw_input {
                    // Only your own input means you are back (see input_from). When the display
                    // was just turned off again because its wake was read before your input,
                    // it is turned on for you.
                    if self.user_input_off {
                        self.stop("user input resumed", self.reoff_at.is_some_and(|t| now - t <= LATE_CAUSE));
                    }
                } else if self.off_input_known {
                    let (tick, ok) = App::last_input_tick();
                    if ok && tick != self.off_input_tick {
                        self.stop("user input resumed", false);
                    }
                }
            }
        }
        if release_overdue(self.releasing || self.worker_restoring, self.release_since, mono_ms()) && self.worker.is_some() && !self.worker_ending {
            // The worker restores each mouse within about 18 s; past the release deadline it is
            // stuck. Ending it lets this guard close: the recovery record is then restored
            // below, as after any worker exit, instead of leaving every later guard blocked.
            self.worker_ending = true;
            logf!(
                "Guard: the recovery worker has not finished {} after the release request; ending it so the guard can close",
                go_duration(RELEASE_DEADLINE)
            );
            if let Some(w) = &mut self.worker {
                if let Err(e) = w.kill() {
                    logf!("Guard: could not end the recovery worker: {}", io_text(&e));
                }
            }
        }
        if !self.sync_sleep_policy() && !self.releasing {
            self.stop("power policy failed", false);
        }
        if !self.off_requested && !self.releasing && mono_ms() - self.arm_time > 15_000 {
            self.stop("arm timeout", false);
        }
        let s = std::fs::read_to_string(self.session_dir.join("status")).unwrap_or_default();
        if !s.is_empty() && s != self.last_status {
            self.last_status = s.clone();
            if s.starts_with("RESTORING:") && self.release_since.is_none() {
                // The worker began restoring by itself (mouse re-detected, time limit): the same
                // stuck-worker limit applies as after a release request.
                self.release_since = Some(mono_ms());
                self.worker_restoring = true;
            }
            if s == "ARMED" && !self.releasing {
                self.off_requested = true;
                self.off_request_time = mono_ms();
                self.off_input_known = false;
                if self.protected_sleep {
                    if self.seen_off {
                        (self.off_input_tick, self.off_input_known) = App::last_input_tick();
                    }
                    self.state("Automatic sleep protection armed. Wake with power button or supported keyboard.");
                } else {
                    self.state(if self.shortcut_only {
                        "Guard armed. Only Ctrl+Alt+F9 or Ctrl+Alt+F12 wakes the screen; keys and the touchpad do nothing while it is off."
                    } else {
                        "Guard armed. F9/F12 or keyboard wakes. Move mouse to test."
                    });
                    // Let the click itself settle; through the display timeout Windows waits for
                    // a second without input anyway.
                    self.off_send_at = Some(mono_ms() + if self.idle_off { 0 } else { 700 });
                    if self.raw_input {
                        // The keyboards and mice you have now; any other is connected later.
                        self.raw_known = raw_device_list();
                        if self.raw_known.is_none() {
                            logf!(
                                "Raw input device list unavailable ({}); input from devices connected later is not told apart",
                                last_error_text()
                            );
                        }
                    }
                }
            } else if s != "ARMED" {
                self.state(s.clone());
            }
        }
        let exited = match &mut self.worker {
            Some(w) => match w.try_wait() {
                Ok(Some(st)) => Some(if st.success() {
                    None
                } else {
                    Some(format!("exit status {}", st.code().unwrap_or(1)))
                }),
                Ok(None) => None,
                Err(e) => Some(Some(io_text(&e))),
            },
            None => Some(None),
        };
        let Some(exit_err) = exited else { return };
        self.active = false;
        self.kill_timer(TIMER_POLL);
        if self.raw_input {
            self.register_raw_input(false);
        }
        self.register_device_notices(false);
        input_lock::stop();
        self.input_locked = false;
        display_off::restore("guard ended");
        // Once the screen is on again: Windows must not count the time it was off.
        if !self.set_timer(TIMER_SIGN_IN, 5000) {
            crate::win::sign_in::release("guard ended");
        }
        if !self.guard_note.is_empty() {
            let note = std::mem::take(&mut self.guard_note);
            self.alert(note);
        }
        self.sync_sleep_policy();
        if end_wakes_display(self.protected_sleep, self.test_mode, self.wake_at_end) {
            self.wake_screen("guard ended");
        } else if !self.protected_sleep {
            logf!("Display guard ended without a request from you; the display is left as it is");
        }
        if let Some(e) = exit_err {
            logf!("worker exit: {e}");
        }
        if std::fs::metadata(device::journal()).is_ok() {
            match worker_mutex() {
                Ok(lock) => {
                    let r = recover_pending();
                    drop(lock);
                    match r {
                        Err(e) => self.state(format!("Recovery pending: {e}. Reconnect original port or restart Windows.")),
                        Ok(()) => self.state("Emergency recovery completed."),
                    }
                }
                Err(e) => self.state(format!("Recovery pending: {e}")),
            }
        } else if self.last_status.starts_with("DONE:") {
            let s = self.last_status.clone();
            self.state(s);
            let _ = std::fs::remove_dir_all(&self.session_dir);
        } else if s.is_empty() || s == "ARMED" {
            self.state("Worker stopped. No pending recovery journal.");
        }
        self.record_pending = journal_present();
        self.devices.clear();
        self.off_requested = false;
        self.seen_off = false;
        (self.session_locked, self.locked_wake) = (false, None);
        self.releasing = false;
        self.protected_sleep = false;
        self.worker = None;
        self.worker_ending = false;
        self.worker_restoring = false;
        self.release_since = None;
        self.off_rechecked_at = None;
        self.rest_configure();
    }

    pub fn manual_restore(&mut self) {
        if self.active {
            self.stop("manual release", true);
            return;
        }
        self.wake_screen("manual release");
        // A restart ends the disable, so usually only the record is left: no administrator needed.
        if !guard_process::privileged() && journal_present() && quick_recover("restore") {
            self.refresh();
            self.state("Ready. No pending disabled mouse.");
            return;
        }
        if !guard_process::privileged() && journal_present() {
            match guard_process::recovery() {
                Err(e) => self.state(io_text(&e)),
                Ok(()) => self.state("Recovery requested. Check the result in the recovery window."),
            }
            return;
        }
        let lock = match worker_mutex() {
            Ok(l) => l,
            Err(e) => {
                self.state(e);
                return;
            }
        };
        let r = recover_pending();
        drop(lock);
        self.record_pending = journal_present();
        if let Err(e) = r {
            self.state(format!("Recovery pending: {e}. Reconnect original port or restart Windows."));
            return;
        }
        self.refresh();
        self.state("Ready. No pending disabled mouse.");
    }

    /// A device arrived or left: refresh the list if it changed (not during a guard).
    pub fn device_changed(&mut self) {
        if self.active {
            return;
        }
        let Ok(ds) = enumerate() else { return };
        if ds != self.devices {
            self.refresh();
        }
    }

    /// Registers whichever emergency hotkey is not registered yet. A hotkey taken by another
    /// program at startup used to disable every guard until the program restarted; now it is
    /// tried again before each guard.
    pub fn ensure_hotkeys(&mut self, reason: &str) -> bool {
        const MODS: u32 = 0x4003; // MOD_ALT | MOD_CONTROL | MOD_NOREPEAT
        if !self.hot_toggle_ok {
            self.hot_toggle_ok = unsafe { RegisterHotKey(self.hwnd, HOT_TOGGLE, MODS, 0x78) } != 0;
            // F9
        }
        if !self.hot_wake_ok {
            self.hot_wake_ok = unsafe { RegisterHotKey(self.hwnd, HOT_WAKE, MODS, 0x7B) } != 0;
            // F12
        }
        let was = self.hot_ok;
        self.hot_ok = self.hot_toggle_ok && self.hot_wake_ok;
        if self.hot_ok && !was && reason != "startup" {
            logf!("Emergency hotkeys registered ({reason})");
        } else if !self.hot_ok && (was || reason == "startup") {
            logf!(
                "Emergency hotkeys unavailable ({reason}): Ctrl+Alt+F9 {}, Ctrl+Alt+F12 {}",
                self.hot_toggle_ok,
                self.hot_wake_ok
            );
        }
        self.hot_ok
    }

    /// Registers for display notifications again. Windows then reports the current display
    /// state at once, so a missed notification or a lost registration heals without a restart.
    /// The new registration is made before the old one is released, so nothing is missed.
    pub fn refresh_display_notifications(&mut self, reason: &str) {
        let h = unsafe { RegisterPowerSettingNotification(self.hwnd as _, &DISPLAY_GUID, 0) };
        if h == 0 {
            logf!("Display notifications: registering again failed; the existing registration stays");
            return;
        }
        if self.notify != 0 {
            unsafe { UnregisterPowerSettingNotification(self.notify) };
        }
        self.notify = h;
        if !reason.is_empty() {
            logf!("Display notifications registered again ({reason})");
        }
    }

    /// Clears a leftover recovery record as soon as the mouse it lists is back, instead of only
    /// at the next program start.
    pub fn retry_leftover_record(&mut self, reason: &str) {
        if self.active || std::fs::metadata(device::journal()).is_err() {
            return;
        }
        if quick_recover(reason) {
            self.record_pending = false;
            self.state("Ready. A leftover mouse recovery record was cleared; protection is available again.");
        }
    }

    /// WM_POWERBROADCAST PBT_POWERSETTINGCHANGE for the display: 0 off, 1 on, 2 dimmed.
    pub fn on_display(&mut self, v: u32) {
        self.rest_display(v);
        // The same state again answers a new registration (see poll): not logged again.
        if !self.display_known || v != self.display_value {
            logf!("Display state: {v}");
        }
        // Only a change from off is a wake: on and dimmed (1, 2) follow each other as Windows
        // dims the display before turning it off, and a registration repeats the state.
        let was_off = !self.display_known || self.display_off;
        if self.display_known && self.display_off && v != 0 {
            self.display_on_at = Some(mono_ms());
        }
        self.display_known = true;
        self.display_off = v == 0;
        self.display_value = v;
        if self.active && self.off_requested && !self.releasing && self.protected_sleep {
            self.auto_cycle.display(v, mono_ms());
            logf!("Sleep cycle display={v} phase={}", self.auto_cycle.phase as u8);
            if v > 2 {
                self.stop("unknown display state", false);
            }
        } else if self.active && self.off_requested && !self.releasing {
            if v == 0 {
                if !self.seen_off {
                    (self.off_input_tick, self.off_input_known) = App::last_input_tick();
                    self.user_input_off = false;
                }
                if self.reoff_tries > 0 {
                    logf!("Display off again after {} attempts", self.reoff_tries + 1);
                }
                self.reoff_next = None;
                self.reoff_tries = 0;
                self.seen_off = true;
                if self.shortcut_only && !self.input_locked {
                    self.input_locked = input_lock::start(self.hwnd, HOT_TOGGLE, HOT_WAKE);
                    if self.input_locked {
                        logf!("Keys and touchpad locked while the screen is off: only Ctrl+Alt+F9 or Ctrl+Alt+F12 wakes it");
                    } else {
                        logf!("Keys and touchpad could not be locked; they still do not wake the screen, and Ctrl+Alt+F9 or Ctrl+Alt+F12 wakes it");
                    }
                    // Read now, with you at the desktop: a check that fails even here is not
                    // used (it would end the guard on every key).
                    self.desktop_check = input_lock::keyboard_on_our_desktop();
                    if !self.desktop_check {
                        logf!("The keyboard's desktop cannot be read; a key on the lock or Ctrl+Alt+Del screen will not end this guard");
                    }
                    // Windows lights the screen by itself for a key press, before the lock
                    // sees it: what it then shows is black (the lock's layer) at brightness 0
                    // (12.0.7).
                    logf!("{}", display_off::dim());
                }
                if !self.sync_sleep_policy() {
                    self.stop("could not prevent sleep", false);
                }
            } else if (self.seen_off && was_off) || self.protected_sleep {
                // Both ON (1) and DIM (2) are not OFF. Your input (a key, the touchpad, a device
                // that was connected before the guard) ends the guard. Every other wake is
                // answered by turning the display off again, and the guard continues (12.0.3:
                // however often, whatever the cause; the program stands in for a lid sensor).
                // A cause is only looked for, for the log: a device connected or removed, the
                // charger, or input from a device the guard ignores (Wakes).
                let now = mono_ms();
                let input = if self.shortcut_only {
                    if self.desktop_check && !input_lock::keyboard_on_our_desktop() {
                        // No program hears keys on the lock screen, the Ctrl+Alt+Del screen or
                        // a secure prompt, the shortcut included (Delete is near F12): there,
                        // a key wakes as without this option, so you are never shut out.
                        let (tick, ok) = App::last_input_tick();
                        let yours = !ok || (unsafe { GetTickCount() }.wrapping_sub(tick) as Ms) <= FOREIGN_DESKTOP_INPUT;
                        logf!(
                            "Display on while another desktop has the keyboard (lock screen, Ctrl+Alt+Del screen or a secure prompt; no program hears the shortcut there): {}",
                            if yours {
                                "input just now, so it is yours and the guard ends"
                            } else {
                                "no input in the last 5 s"
                            }
                        );
                        yours
                    } else {
                        false // only the shortcut wakes (12.0.5)
                    }
                } else if self.raw_input {
                    self.user_input_off
                } else {
                    let (tick, ok) = App::last_input_tick();
                    !ok || !self.off_input_known || tick != self.off_input_tick
                };
                // Locked: the lock screen coming on twice within two minutes, without input we
                // could see, is taken as you trying to sign in, and the guard ends (12.5.2), so a
                // lock screen that does not report your keys can never shut you out.
                if self.session_locked && !input {
                    if self.locked_wake.is_some_and(|t| now - t < REWAKE_WINDOW) {
                        logf!(
                            "Display on again at the lock screen within {}: the guard ends, so you can sign in",
                            go_duration(REWAKE_WINDOW)
                        );
                        self.stop("display on twice at the lock screen", false);
                        return;
                    }
                    self.locked_wake = Some(now);
                }
                let cause = self.cause.filter(|&(t, _)| explains_wake(Some(t), now)).map(|(_, what)| what);
                match self.wakes.display_on(now, input, cause.is_some()) {
                    DisplayOn::End => self.stop("display no longer off", false),
                    DisplayOn::ReOff { counted: false } => {
                        logf!(
                            "Display turned on by {}; turning it off again, the guard continues",
                            cause.unwrap_or("a device")
                        );
                        self.reoff(now);
                    }
                    DisplayOn::ReOff { counted: true } => {
                        self.off_retries += 1;
                        if self.off_retries == 1 {
                            log_power_requests("the display turned back on without input");
                        }
                        logf!(
                            "Display turned back on without keyboard or mouse input; turning it off again, the guard continues ({} in the last {})",
                            self.wakes.count(now),
                            go_duration(REWAKE_WINDOW)
                        );
                        self.reoff(now);
                    }
                }
            }
        }
    }

    /// Turns the display off again after a wake (see on_display); poll tries once more if it is
    /// still on after reoff_retry_delay. Through the display timeout, Windows turns it off by
    /// itself a second after the last input.
    fn reoff(&mut self, now: Ms) {
        self.reoff_at = Some(now);
        self.reoff_tries = 0;
        self.reoff_next = Some(now + reoff_retry_delay(0));
        if !self.idle_off {
            self.monitor(2);
        }
    }

    /// Turns the display off for a guard: through Windows' display timeout on a Modern Standby
    /// PC, where turning it off directly puts the PC to sleep (12.0.3), directly otherwise.
    fn turn_off(&mut self, now: Ms) {
        if self.idle_off {
            match display_off::begin(self.saved.keep_awake) {
                Ok(note) => {
                    logf!("Display off through Windows' display timeout (this PC uses Modern Standby, where turning it off directly puts it to sleep): {note}");
                    self.idle_off_since = Some(now);
                    if self.saved.keep_awake {
                        self.kill_timer(TIMER_SIGN_IN);
                        crate::win::sign_in::hold();
                    }
                    self.sync_sleep_policy();
                    return;
                }
                Err(e) => {
                    logf!("Display timeout could not be used ({e}); turning the display off directly");
                    self.idle_off = false;
                }
            }
        }
        self.monitor(2);
    }

    /// Registers (or removes) raw input for keyboards and mice, delivered even while the window
    /// is hidden, so input during a display guard can be told apart by its source; with arrival
    /// notices (12.0.2), so a device connected during the guard is known as such.
    pub fn register_raw_input(&mut self, on: bool) {
        let register = |flags: u32, target: HWND| {
            let devices = [
                RAWINPUTDEVICE {
                    usUsagePage: 1,
                    usUsage: 2,
                    dwFlags: flags,
                    hwndTarget: target,
                }, // mice
                RAWINPUTDEVICE {
                    usUsagePage: 1,
                    usUsage: 6,
                    dwFlags: flags,
                    hwndTarget: target,
                }, // keyboards
            ];
            unsafe { RegisterRawInputDevices(devices.as_ptr(), devices.len() as u32, std::mem::size_of::<RAWINPUTDEVICE>() as u32) != 0 }
        };
        let ok = if !on {
            register(RIDEV_REMOVE, std::ptr::null_mut())
        } else if register(RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, self.hwnd) {
            true
        } else {
            logf!(
                "Raw input arrival notices unavailable ({}); a device connected later is known from its first input",
                last_error_text()
            );
            register(RIDEV_INPUTSINK, self.hwnd)
        };
        if on && !ok {
            logf!(
                "Raw input unavailable ({}); any keyboard or mouse input ends the guard, as before",
                last_error_text()
            );
        }
        self.raw_input = on && ok;
        self.raw_devices.clear();
        self.raw_arrived.clear();
        self.raw_known = None;
    }

    /// The keyboards and mice you have now; any other is connected later.
    pub fn know_raw_devices(&mut self) {
        self.raw_known = raw_device_list();
    }

    /// Registers (or removes) device notifications for every interface class while a display
    /// guard is armed, so each device connected or removed is seen at once and logged by name.
    pub fn register_device_notices(&mut self, on: bool) {
        unsafe {
            if !self.dev_notify.is_null() {
                UnregisterDeviceNotification(self.dev_notify);
                self.dev_notify = std::ptr::null_mut();
            }
            if on {
                let mut filter: DEV_BROADCAST_DEVICEINTERFACE_W = std::mem::zeroed();
                filter.dbcc_size = std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
                filter.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
                self.dev_notify = RegisterDeviceNotificationW(
                    self.hwnd,
                    (&filter as *const DEV_BROADCAST_DEVICEINTERFACE_W).cast(),
                    DEVICE_NOTIFY_WINDOW_HANDLE | DEVICE_NOTIFY_ALL_INTERFACE_CLASSES,
                );
                if self.dev_notify.is_null() {
                    logf!(
                        "Device notifications unavailable ({}); device changes are still seen, without names",
                        last_error_text()
                    );
                }
            }
        }
    }

    /// Input while the display is off, by source (see on_display and input_source).
    pub fn input_from(&mut self, source: InputSource) {
        if !self.active || self.releasing || !self.raw_input || !self.seen_off {
            return;
        }
        if is_user_input(source) {
            if self.shortcut_only {
                if self.logged.insert("shortcut only".into()) {
                    logf!("Guard: keyboard or touchpad input ignored; only Ctrl+Alt+F9 or Ctrl+Alt+F12 wakes the screen");
                }
                return;
            }
            self.user_input_off = true;
            return;
        }
        let what = if source == InputSource::UsbMouse {
            "an external USB mouse plugged in again or newly connected"
        } else {
            "a USB device being connected or removed"
        };
        if self.logged.insert(format!("{source:?}")) {
            logf!("Guard: input from {what}; it does not end the guard");
        }
        self.device_event(what, false);
    }

    /// A device connected or removed, the charger plugged in or out (`change`), or input from a
    /// device the guard ignores (12.0.2). A display wake up to WAKE_CAUSE_WINDOW after it, or
    /// LATE_CAUSE before it, is put down to it in the log.
    pub fn device_event(&mut self, what: &'static str, change: bool) {
        if !self.active || self.releasing || self.protected_sleep {
            return;
        }
        let now = mono_ms();
        self.cause = Some((now, what));
        if change {
            self.changed_at = Some(now);
            // Ask Windows for the display state 2 s later too, in case it came on unreported.
            self.state_check_at = self.state_check_at.min(now + 2000);
        }
        if self.wakes.change(now) {
            logf!("Guard: the last display wake came from {what}, reported after it; the guard continues");
        }
    }

    /// A device arrived or left (WM_DEVICECHANGE). While a guard is armed, `notice` names it:
    /// (arrival, device interface path).
    pub fn on_device_change(&mut self, notice: Option<(bool, String)>) {
        if self.rest.since.is_some() {
            self.changed_at = Some(mono_ms());
        }
        if self.active && !self.protected_sleep {
            if let Some((arrival, name)) = &notice {
                let id = crate::policy::selection::instance_id_from_interface(name).unwrap_or_else(|| name.clone());
                if self.logged.len() < 64 && self.logged.insert(format!("{arrival} {}", id.to_uppercase())) {
                    logf!("Guard: device {} {id}; the guard continues", if *arrival { "connected:" } else { "removed:" });
                }
            }
            self.device_event(
                match &notice {
                    Some((true, _)) => "a device being connected",
                    Some((false, _)) => "a device being removed",
                    None => "a device being connected or removed",
                },
                true,
            );
        }
        if !self.active {
            self.set_timer(TIMER_REFRESH, 750);
        }
    }

    /// WM_INPUT_DEVICE_CHANGE: a keyboard or mouse connected or removed, by raw input handle.
    pub fn raw_device_change(&mut self, arrival: bool, h: isize) {
        if !(self.active || self.rest.since.is_some()) || !self.raw_input {
            return;
        }
        if arrival {
            if !self.raw_known.as_ref().is_some_and(|k| k.contains(&h)) {
                self.raw_arrived.insert(h, mono_ms());
            }
        } else {
            // A handle can be given to another device later.
            self.raw_devices.remove(&h);
            self.raw_arrived.remove(&h);
            if let Some(k) = &mut self.raw_known {
                k.remove(&h);
            }
        }
        if self.off_requested {
            self.device_event(
                if arrival {
                    "a keyboard or mouse being connected"
                } else {
                    "a keyboard or mouse being removed"
                },
                true,
            );
        }
    }

    /// PBT_APMPOWERSTATUSCHANGE: the charger plugged in or out, or the battery level changed.
    pub fn power_status_changed(&mut self, ac: bool) {
        let previous = self.ac_line.replace(ac);
        if self.rest.since.is_some() && previous != Some(ac) {
            self.changed_at = Some(mono_ms());
        }
        if previous != Some(ac) {
            self.meter_transition();
            if ac {
                self.gpu_check("on the charger");
                // NVIDIA App can hold another limit on battery.
                if previous.is_some() && self.auto_session.is_none() {
                    self.check_setup();
                }
            } else {
                self.gpu_check_stop();
            }
            if !ac && self.saved.center.managed() {
                self.sync_omen(Some(""));
                self.restore_limit();
                self.tune.game.clear();
                if self.auto_session.is_some() && self.finish_auto_session().is_err() {
                    self.center.note = "CPU recovery pending".into();
                }
            }
        }
        if previous.is_some_and(|was| was != ac) {
            if let Some(live) = &mut self.tune.live {
                live.ctx.mixed = true;
            }
            self.device_event(if ac { "the charger being plugged in" } else { "the charger being unplugged" }, true);
        }
    }

    /// Other WM_POWERBROADCAST events (wParam).
    pub fn on_power(&mut self, wp: u32) {
        if matches!(wp, 4 | 7 | 18) {
            self.meter_transition();
        }
        if wp == 18 && crate::win::power::on_ac() {
            self.gpu_check("after a resume");
        }
        if matches!(wp, 7 | 18) && self.auto_session.is_none() {
            self.check_setup();
        }
        if wp == 10 {
            // PBT_APMPOWERSTATUSCHANGE: never ends a guard.
            self.power_status_changed(crate::win::power::on_ac());
        } else if wp == 4 {
            // PBT_APMSUSPEND
            self.cpu_paused_until = Some(now_ms() + 15_000);
            self.cpu_state = AutoCpuState::default();
            self.on_suspend();
        } else if self.active && self.protected_sleep && (wp == 7 || wp == 18) {
            logf!(
                "Sleep cycle: resume notification 0x{wp:X} ignored; phase={} displayOff={}",
                self.auto_cycle.phase as u8,
                self.display_off
            );
        } else if release_for_power_event(self.protected_sleep, self.off_requested, wp) {
            if self.active {
                self.stop("power transition", false);
            } else if wp == 18 {
                // PBT_APMRESUMEAUTOMATIC: sent on every resume
                self.refresh_display_notifications("");
                self.retry_leftover_record("after resume");
            }
        }
    }

    /// WM_WTSSESSION_CHANGE.
    pub fn on_session(&mut self, wp: u32) {
        if self.active && self.protected_sleep {
            logf!("Sleep cycle session notification 0x{wp:X}");
        }
        if !self.active {
            return;
        }
        // A key on the lock screen ends the guard only with the key lock on and the keyboard's
        // desktop readable; without that, a lock ends the guard as before 12.5.2.
        let lock_screen_exit = self.shortcut_only && self.input_locked && self.desktop_check;
        if release_for_session_event(self.protected_sleep, lock_screen_exit, wp) {
            self.stop(&format!("session {}", session_event_name(wp)), false);
        } else if wp == 7 && !self.protected_sleep {
            self.session_locked = true;
            self.locked_wake = None;
            logf!("Session locked while the screen is off (Windows asks for sign-in after you have been away): the guard continues, the mouse stays off, and a key or the touchpad on the lock screen ends it");
        }
    }

    /// A switch kept in settings.json. If the file cannot be written the switch goes back to
    /// where it was and says so, instead of showing a change that is lost on the next start.
    pub fn toggle_saved(&mut self, field: fn(&mut Settings) -> &mut bool, sleep: bool) {
        let value = field(&mut self.saved);
        *value = !*value;
        if let Err(e) = self.save_settings() {
            let value = field(&mut self.saved);
            *value = !*value;
            self.alert(format!("Could not save this switch, so it is unchanged. {e}"));
            return;
        }
        if sleep {
            self.sleep_options_changed();
        }
    }

    /// The Keep awake / Protect sleep switches, once saved.
    pub fn sleep_options_changed(&mut self) {
        if self.active && self.protected_sleep && !self.saved.auto_sleep {
            self.stop("automatic sleep protection disabled", false);
        }
        if !self.sync_sleep_policy() && self.active {
            self.stop("power policy failed", false);
        }
    }

    /// The device-refresh timer: device refresh only on a device event or with the window open;
    /// a leftover recovery record is retried meanwhile.
    pub fn refresh_tick(&mut self) {
        self.kill_timer(TIMER_REFRESH);
        if !self.active {
            self.sync_sleep_policy();
            self.retry_leftover_record("after a device change");
        }
        let visible = crate::win::window::visible(self.hwnd);
        // A game or another full-screen program in front of the window: nothing to show, so
        // nothing is read or drawn until the window is in view again (12.2.1).
        let covered = visible && crate::win::window::covered(self.hwnd);
        #[cfg(feature = "fakedev")]
        if covered != self.live_resting {
            logf!("Test: live view {}", if covered { "resting (covered)" } else { "back" });
        }
        self.live_resting = covered;
        if visible && !covered {
            self.device_changed();
            self.read_live();
        }
        if visible || (!self.active && self.sleep_held) {
            self.set_timer(TIMER_REFRESH, 2000);
        }
    }

    /// One reading for the Overview page (only while the window is open): HWiNFO when it shares
    /// its data, otherwise what the adaptive engine read last.
    pub fn read_live(&mut self) {
        let now = now_ms();
        let game = self.auto_session.as_ref().map(|s| s.game.as_str()).unwrap_or_else(|| self.tools.game());
        let (mut sample, err) = hwinfo::live_sensors(hwinfo::unix_secs(now), game);
        // Reuse the session's PID-checked RTSS interval. No extra poll while drawing the UI.
        if let Some(last) = self
            .last_session_sample
            .as_ref()
            .filter(|s| s.from_rtss() && (0..=5).contains(&(now / 1000 - s.poll)))
        {
            if let Some(rate) = last.game_fps(game) {
                sample.use_rtss(game, rate);
            }
        }
        let (sample, source) = match err {
            None => (Some(sample), "HWiNFO · live, read every 2 s while this window is in view".to_string()),
            Some(e) => match &self.last_session_sample {
                Some(s) if (0..=5).contains(&(now / 1000 - s.poll)) => (Some(s.clone()), "Latest game session reading".to_string()),
                _ => {
                    self.live.note = match e {
                        crate::policy::sensors::Fault::Sm(crate::policy::sensors::SmError::NoMutex | crate::policy::sensors::SmError::Unavailable) => {
                            "No live data: HWiNFO is not sharing its sensors (readings are taken only while this window is in view)".into()
                        }
                        other => format!("No live data: {other}"),
                    };
                    (None, String::new())
                }
            },
        };
        self.live.tool_fps = if sample.as_ref().and_then(|s| s.game_fps(game)).is_none() {
            self.tools.live_fps(game).map(|rate| (game.to_string(), rate))
        } else {
            None
        };
        if sample.is_none() && self.live.tool_fps.is_some() {
            self.live.note = "RTSS is reporting game FPS. Waiting for HWiNFO sensor data.".into();
        }
        self.live.now = now / 1000;
        self.live.source = source;
        if let Some(s) = sample {
            if s.temp.is_finite() && self.live.points.back().is_none_or(|p| p.0 < s.poll) {
                self.live.points.push_back((s.poll, s.temp, s.throttle));
            }
            self.live.last = Some(s);
        } else {
            self.live.last = None;
        }
        while self.live.points.front().is_some_and(|p| p.0 < self.live.now - 300) {
            self.live.points.pop_front();
        }
    }

    /// Reads the last lines of events.log for the Events page.
    pub fn load_events(&mut self) {
        let text = std::fs::read(root().join("events.log"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let from = lines.len().saturating_sub(400);
        self.events = lines[from..].iter().map(|s| s.to_string()).collect();
        self.ui.scroll[crate::ui::List::Events as usize] = self.events.len();
    }

    pub fn profile_preview(&self) -> String {
        self.form.preview(&self.types).unwrap_or_default()
    }

    pub fn sorted_games(&self) -> Vec<String> {
        crate::policy::auto_cpu::sorted_games(&self.game_names)
    }

    pub fn cap_text(&self) -> (String, String) {
        match self.applied {
            Some(v) => {
                let name = if v[0] == v[1] {
                    forms::cap_name(v[0])
                } else {
                    format!("E {} · P {}", forms::cap_name(v[0]), forms::cap_name(v[1]))
                };
                let lim = forms::limits_text(&self.types, v[0], v[1], v[2]);
                (name, lim)
            }
            None => ("--".into(), String::new()),
        }
    }
}

/// A new session folder "cycle-<n>" in the data folder (os.MkdirTemp).
fn make_cycle_dir() -> Result<PathBuf, String> {
    let mut seed = (now_ms() as u64) ^ ((std::process::id() as u64) << 20) ^ mono_ms() as u64;
    for _ in 0..100 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let dir = root().join(format!("cycle-{}", (seed >> 33) % 1_000_000_000));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_text(&e)),
        }
    }
    Err("could not create a session folder".into())
}

/// The raw input devices (keyboards, mice and other HID devices) connected now, by handle.
fn raw_device_list() -> Option<HashSet<isize>> {
    let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    unsafe {
        let mut n = 0u32;
        if GetRawInputDeviceList(std::ptr::null_mut(), &mut n, size) == u32::MAX {
            return None;
        }
        // Room for devices that arrive between the two calls.
        let mut list = vec![std::mem::zeroed::<RAWINPUTDEVICELIST>(); n as usize + 16];
        let mut cap = list.len() as u32;
        let got = GetRawInputDeviceList(list.as_mut_ptr(), &mut cap, size);
        if got == u32::MAX {
            return None;
        }
        Some(list[..got as usize].iter().map(|d| d.hDevice as isize).collect())
    }
}

/// Records which programs Windows reports as keeping the display or the system awake
/// (powercfg /requests, part of Windows), to explain a display that will not stay off.
pub fn log_power_requests(reason: &str) {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(system32("powercfg.exe"))
        .arg("/requests")
        .creation_flags(0x0800_0000)
        .stdin(std::process::Stdio::null())
        .output();
    let out = match out {
        Ok(o) if o.status.success() => o.stdout,
        Ok(o) => {
            logf!("Power requests ({reason}): powercfg failed: exit status {}", o.status.code().unwrap_or(-1));
            return;
        }
        Err(e) => {
            logf!("Power requests ({reason}): powercfg failed: {}", io_text(&e));
            return;
        }
    };
    let text = String::from_utf8_lossy(&out).replace('\r', "");
    let parts: Vec<&str> = text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut text = parts.join(" | ");
    if text.len() > 1500 {
        let mut cut = 1500;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("...");
    }
    logf!("Power requests ({reason}): {text}");
}
