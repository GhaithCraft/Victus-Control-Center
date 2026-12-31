//! The Control Center window (the window part of ui.go): drawing the scene from crate::ui with
//! GDI+, mouse and keyboard, the notification-area icon and its balloons, hotkeys, power,
//! display, session and device notifications, and the startup and shutdown sequence.
//!
//! Every message that touches the program state goes through `dispatch`: handled at once when
//! the state is free, or queued when the state is in use further up the stack (Windows can
//! deliver a message while a call such as Shell_NotifyIconW waits). Dialogs (effects) run with
//! the state free, so power and display notifications are handled even while one is open.

use crate::draw::palette;
use crate::forms::{self, Field};
use crate::logf;
use crate::policy::display_guard::{explains_wake, input_source, Ident, InputSource};
use crate::policy::game_tools::{Tool, START as COMPANIONS};
use crate::policy::hwinfo_launch::HwinfoEvent;
use crate::ui::{self, Act, Btn, Drop, Frame, List, LiveView, Page, Scroller, Tog, Tone, View};
use crate::win::app::*;
use crate::win::gdip::Gdip;
use crate::win::sys::wide;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    RegisterSuspendResumeNotification, UnregisterPowerSettingNotification, UnregisterSuspendResumeNotification, POWERBROADCAST_SETTING,
};
use windows_sys::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Controls::Dialogs::{CommDlgExtendedError, GetOpenFileNameW, OPENFILENAMEW};
use windows_sys::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETCUEBANNER, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, RAWINPUTHEADER, RIDI_DEVICENAME, RID_HEADER, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "VictusPointerGuardV11Window";
use crate::win::language;

pub const WINDOW_TITLE: &str = "Victus Pointer Guard | Control Center";
const TRAY_MESSAGE: u32 = 0x8001;
const FOCUS_MESSAGE: u32 = WM_APP + 0x71;
/// Out-of-context WinEvents arrive on the registering thread. Record the PID
/// before a second switch can occur, and defer all state and RTSS work.
unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, event: u32, w: HWND, _: i32, _: i32, _: u32, _: u32) {
    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }
    let hwnd = HWND_MAIN.with(Cell::get);
    if hwnd.is_null() {
        return;
    }
    let mut pid = 0;
    if !w.is_null() {
        GetWindowThreadProcessId(w, &mut pid);
    }
    PENDING.with(|q| q.borrow_mut().push_back(Event::Foreground((pid != 0).then_some(pid))));
    PostMessageW(hwnd, FOCUS_MESSAGE, 0, 0);
}
const NIN_BALLOONUSERCLICK: u32 = 0x0405; // WM_USER + 5
const EDIT_ID: usize = 300;
const MENU_OPEN: usize = 1;
const MENU_OFF: usize = 2;
const MENU_WAKE: usize = 3;
const MENU_EXIT: usize = 4;
const MENU_TOOL: usize = 20;

/// What the window tells the program.
#[derive(Debug)]
pub enum Event {
    Act(Act),
    Hover(Option<Act>),
    Down(Option<Act>),
    Up(Option<Act>),
    Wheel(Scroller, i32),
    Escape,
    Timer(usize),
    /// A hotkey id, and for the key lock's shortcut its HELD_* flags (None: RegisterHotKey).
    Hotkey(i32, Option<usize>),
    Display(u32),
    Power(u32),
    Session(u32),
    /// WM_DEVICECHANGE; while a guard is armed, the device: (arrival, interface path).
    DeviceChange(Option<(bool, String)>),
    /// WM_INPUT_DEVICE_CHANGE: (arrival, raw input handle).
    RawDevice(bool, isize),
    QueryEnd,
    Close,
    TaskbarCreated,
    TrayOpen,
    /// A notification was clicked (12.8.0).
    BalloonClick,
    TrayCommand(usize),
    Foreground(Option<u32>),
    ToolWindow(usize, usize, bool),
    Shown,
    Answer(Then, bool),
    GamePicked(Result<Option<String>, String>),
    HwinfoPicked(Result<Option<String>, String>),
    /// The setup check's thread is done (12.1.0).
    SetupChecked,
}

struct Gfx {
    gdip: Gdip,
    frame: Option<Frame>,
    /// (scale, x offset, y offset) of the last drawing, for mapping the mouse.
    transform: (f32, f32, f32),
    painted: Option<(View, ui::Ui)>,
    edit_font: HFONT,
    edit_font_px: i32,
    edit_rect: Option<RECT>,
    tracking: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static PENDING: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static GFX: RefCell<Option<Gfx>> = const { RefCell::new(None) };
    static HWND_MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static TRAY_ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    static EDIT_BRUSH: Cell<HBRUSH> = const { Cell::new(null_mut()) };
}

fn colorref(c: crate::draw::Color) -> u32 {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}

pub(crate) fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

/// Whether another program's full-screen window (a game) is in front of this one on its
/// screen: the window cannot be seen then (12.2.1). The desktop and the taskbar cover the
/// screen without hiding windows.
pub(crate) fn covered(hwnd: HWND) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    full_screen_other(hwnd).is_some_and(|m| m == unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

/// The monitor another program's foreground window covers whole (a game in full screen or in a
/// borderless window), if any; the desktop and the taskbar do not count (12.3.0: the setup
/// check waits for any such window, on any monitor).
/// The process whose window fills a screen in front, as full_screen_other finds it (12.8.0).
pub(crate) fn full_screen_pid(hwnd: HWND) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    full_screen_other(hwnd)?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (pid != 0).then_some(pid)
}

pub(crate) fn full_screen_other(hwnd: HWND) -> Option<windows_sys::Win32::Graphics::Gdi::HMONITOR> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == hwnd {
            return None;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
        {
            return None;
        }
        let m = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        if m.is_null() {
            return None;
        }
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let mut r: RECT = zeroed();
        let whole = GetMonitorInfoW(m, &mut mi) != 0
            && GetWindowRect(fg, &mut r) != 0
            && r.left <= mi.rcMonitor.left
            && r.top <= mi.rcMonitor.top
            && r.right >= mi.rcMonitor.right
            && r.bottom >= mi.rcMonitor.bottom;
        whole.then_some(m)
    }
}

// ------------------------------------------------------------------ dispatch

/// Handles an event now, or queues it when the program state is in use further up the stack.
pub fn dispatch(ev: Event) {
    let queued = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => {
            if let Some(app) = g.as_mut() {
                handle(app, ev);
            }
            None
        }
        Err(_) => Some(ev),
    });
    if let Some(ev) = queued {
        PENDING.with(|q| q.borrow_mut().push_back(ev));
        return;
    }
    drain();
}

/// Handles events queued meanwhile, then runs the dialogs they asked for, with the state free.
fn drain() {
    loop {
        while let Some(ev) = PENDING.with(|q| q.borrow_mut().pop_front()) {
            let back = APP.with(|a| match a.try_borrow_mut() {
                Ok(mut g) => {
                    if let Some(app) = g.as_mut() {
                        handle(app, ev);
                    }
                    None
                }
                Err(_) => Some(ev),
            });
            if let Some(ev) = back {
                PENDING.with(|q| q.borrow_mut().push_front(ev));
                return;
            }
        }
        let effects = APP
            .with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|app| std::mem::take(&mut app.effects))))
            .unwrap_or_default();
        if effects.is_empty() {
            break;
        }
        for e in effects {
            run_effect(e);
        }
    }
    repaint_if_changed();
}

fn handle(app: &mut App, ev: Event) {
    if app.center.readonly {
        match ev {
            Event::Close | Event::QueryEnd => app.effects.push(Effect::Destroy),
            Event::Timer(crate::win::center::TIMER) => app.meter_tick(),
            Event::Act(a) => act(app, a),
            Event::Down(a) => app.ui.pressed = a,
            Event::Hover(a) => app.ui.hover = a,
            Event::Up(a) => {
                let prev = app.ui.pressed.take();
                if let Some(a) = a.filter(|a| Some(*a) == prev) {
                    act(app, a);
                }
            }
            Event::Power(_) => app.center.invalidate(),
            _ => {}
        }
        return;
    }
    match ev {
        Event::Act(a) => act(app, a),
        Event::Hover(a) => app.ui.hover = a,
        Event::Down(a) => app.ui.pressed = a,
        Event::Up(a) => {
            let pressed = app.ui.pressed.take();
            if let Some(a) = a.filter(|a| Some(*a) == pressed) {
                act(app, a);
            }
        }
        Event::Wheel(s, notches) => {
            let delta = -notches * 3;
            let max = s.rows.saturating_sub(s.visible) as i64;
            let slot = match s.list {
                Some(l) => &mut app.ui.scroll[l as usize],
                None => &mut app.ui.drop_scroll,
            };
            *slot = ((*slot as i64).min(max) + delta as i64).clamp(0, max) as usize;
        }
        Event::Escape => app.ui.open = None,
        Event::Foreground(pid) => app.foreground_changed(pid),
        Event::ToolWindow(hook, window, shown) => app.tool_window_event(hook, window, shown),
        Event::Timer(id) => match id {
            crate::win::omen::TIMER => app.omen_tick(),
            crate::win::center::TIMER => app.meter_tick(),
            crate::win::center::TIMER_PICKUP => app.pickup_tick(),
            crate::win::whatsapp::TIMER => app.whatsapp_tick(),
            crate::win::gpu_lock::TIMER => app.gpu_tick(),
            crate::win::rest::TIMER => app.rest_tick(),
            TIMER_FRAMES => app.frames_tick(),
            TIMER_TOOL_START => app.tool_start_tick(),
            TIMER_AUTO_CPU => app.auto_cpu_tick(),
            TIMER_TOOL_CLOSE => app.tool_close_tick(),
            TIMER_POLL => app.poll(),
            crate::win::app::TIMER_WAKE => app.wake_tick(),
            crate::win::app::TIMER_SIGN_IN => {
                app.kill_timer(crate::win::app::TIMER_SIGN_IN);
                crate::win::sign_in::release("guard ended");
            }
            TIMER_HWINFO_TEST => app.hwinfo_test_tick(),
            TIMER_REFRESH => app.refresh_tick(),
            TIMER_TRAY => tray_ready(app),
            crate::win::setup_check::TIMER_SETUP => app.setup_tick(),
            _ => {}
        },
        Event::Hotkey(id, lock) => app.shortcut(id, lock),
        Event::Display(v) => app.on_display(v),
        Event::Power(wp) => app.on_power(wp),
        Event::Session(wp) => app.on_session(wp),
        Event::DeviceChange(notice) => app.on_device_change(notice),
        Event::RawDevice(arrival, h) => app.raw_device_change(arrival, h),
        Event::QueryEnd => {
            app.omen_exit(false);
            app.close_tools_on_exit(false);
            if let Err(e) = app.finish_auto_session() {
                logf!("Shutdown CPU recovery pending: {e}");
            }
            app.rest_end("Windows shutdown", false);
            if app.active {
                app.stop("Windows shutdown", false);
            }
        }
        Event::Close => {
            if app.active && !app.protected_sleep {
                app.stop("window closed", true);
            }
            hide_window(app);
        }
        Event::TaskbarCreated => {
            // The taskbar started (again): every icon must be added anew.
            app.tray_added = false;
            tray_ready(app);
            if !app.tray_added && unsafe { IsWindowVisible(app.hwnd) } == 0 {
                hide_window(app);
            }
        }
        Event::TrayOpen => reveal(app),
        // The question alone, without opening the window behind it.
        Event::BalloonClick if app.gpu_ask() => {}
        Event::BalloonClick => {
            // The one that named a possible game opens the Games page, its name in the box.
            if app.games_balloon {
                app.ui.page = Some(Page::Games);
            }
            reveal(app)
        }
        Event::Shown => {
            app.set_timer(TIMER_REFRESH, 150);
        }
        Event::TrayCommand(c) => match c {
            MENU_OPEN => reveal(app),
            MENU_OFF => app.begin(false),
            MENU_WAKE => app.manual_restore(),
            MENU_EXIT => exit(app),
            id if (MENU_TOOL..MENU_TOOL + COMPANIONS.len()).contains(&id) => app.show_tool(COMPANIONS[id - MENU_TOOL]),
            _ => {}
        },
        Event::Answer(then, yes) => app.answered(then, yes),
        Event::GamePicked(r) => app.game_picked(r),
        Event::HwinfoPicked(r) => app.hwinfo_picked(r),
        Event::SetupChecked => app.setup_checked(),
    }
}

fn exit(app: &mut App) {
    if let Err(e) = app.finish_auto_session() {
        app.alert(format!("Cannot restore CPU profile: {e}"));
        return;
    }
    app.omen_exit(true);
    app.close_tools_on_exit(true);
    app.rest_end("exit", false);
    let active = app.active;
    app.stop("exit", active);
    app.effects.push(Effect::Destroy);
}

fn set_game_cue(edit: HWND) {
    let cue = wide(&language::display("Or enter name, e.g. game.exe"));
    if !edit.is_null() {
        unsafe {
            SendMessageW(edit, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM);
        }
    }
}

// Local shortcuts only. No additional global hotkeys or keyboard hooks.
unsafe fn navigation_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || GetKeyState(VK_CONTROL as i32) >= 0 || GetKeyState(VK_MENU as i32) < 0 {
        return false;
    }
    let key = msg.wParam as u16;
    let action = APP.with(|slot| {
        let app = slot.try_borrow().ok()?;
        let a = app.as_ref()?;
        if msg.hwnd != a.hwnd && msg.hwnd != a.edit {
            return None;
        }
        if key == VK_TAB {
            Some(ui::next_tab(a.ui.page(), a.center.tab, GetKeyState(VK_SHIFT as i32) < 0, a.center.readonly))
        } else if !a.center.readonly && (VK_1..=VK_5).contains(&key) {
            ui::section_shortcut((key - VK_1 + 1) as usize)
        } else {
            None
        }
    });
    if let Some(a) = action {
        if msg.lParam & (1 << 30) == 0 {
            dispatch(Event::Act(a));
        }
        true
    } else {
        false
    }
}

fn act(app: &mut App, a: Act) {
    if app.center.readonly {
        match a {
            Act::Btn(Btn::Center(a)) => app.center_action(a),
            Act::Btn(Btn::Exit) => app.effects.push(Effect::Destroy),
            Act::Btn(Btn::Language) => app.ui.arabic = !app.ui.arabic,
            _ => {}
        }
        return;
    }
    match a {
        Act::Nav(p) => {
            let previous = app.ui.page();
            app.ui.hover = None;
            app.ui.page = Some(p);
            app.ui.open = None;
            match p {
                Page::Games | Page::Tuning | Page::Review | Page::Health if app.selected_game.is_none() => {
                    let names = app.sorted_games();
                    app.selected_game = app
                        .auto_session
                        .as_ref()
                        .and_then(|session| names.iter().position(|n| n == &session.game))
                        .or_else(|| app.reports.iter().rev().find_map(|r| names.iter().position(|n| n == &r.game)))
                        .or_else(|| (!names.is_empty()).then_some(0));
                }
                Page::Profile if previous != Page::Profile => app.edit_selection(),
                Page::Events => app.load_events(),
                Page::Cpu if !app.active => app.refresh_thermal(),
                Page::System => app.check_setup_if_stale(),
                _ => {}
            }
            if p == Page::Tuning {
                app.check_nvidia_if_stale();
            }
            if p == Page::Games {
                app.reveal_selection();
            }
        }
        Act::Btn(b) => match b {
            Btn::Language => {
                let result = language::toggle();
                app.ui.arabic = language::arabic();
                app.ui.hover = None;
                app.ui.open = None;
                set_game_cue(app.edit);
                let title = wide(&language::display(WINDOW_TITLE));
                unsafe {
                    SetWindowTextW(app.hwnd, title.as_ptr());
                }
                if app.tray_added {
                    tray(app.hwnd, NIM_MODIFY);
                }
                if result.is_err() {
                    app.alert("The language changed for this session only. Unable to save the preference.");
                }
            }
            Btn::Exit => exit(app),
            Btn::RefreshDevices => app.refresh(),
            Btn::AuthorizeGuard => app.authorize_standby(),
            Btn::Test => app.begin(true),
            Btn::DisplayOff => app.begin(false),
            Btn::RestTime(longer) => {
                let was = app.saved.rest_minutes;
                app.saved.rest_minutes = crate::policy::rest::step(was, longer);
                if app.save_settings().is_err() {
                    app.saved.rest_minutes = was;
                }
                app.rest_configure();
            }
            Btn::Wake => app.manual_restore(),
            Btn::BrowseGame => app.effects.push(Effect::PickGame),
            Btn::RemoveGame => app.remove_game(),
            Btn::ResetGames => app.reset_games(),
            Btn::AddGame => app.add_game_name(),
            Btn::FarCryPreset => app.toggle_fc5(),
            Btn::Suggest => app.apply_suggestion(),
            Btn::Center(a) => app.center_action(a),
            Btn::EditGame | Btn::SaveGlobal | Btn::LoadGlobal | Btn::LoadGame | Btn::SaveGame | Btn::ClearGame => {
                app.profile_action(b)
            }
            Btn::Preset(k) => app.thermal_command(Some(k as usize)),
            Btn::ThermalRefresh => app.thermal_command(None),
            Btn::ChooseHwinfo => app.effects.push(Effect::PickHwinfo),
            Btn::TestHwinfo => app.hwinfo_test_command(),
            Btn::CheckOmen => app.omen_action(false),
            Btn::TestOmen => app.omen_action(true),
            Btn::RescanTools => app.rescan_tools(),
            Btn::CheckSensors => app.hwinfo_check_command(),
            Btn::CheckSetup => app.check_setup(),
            Btn::SaveSetup => app.save_setup(),
            Btn::ReloadEvents => app.load_events(),
            Btn::OpenFolder => {
                let root = root();
                let fallback = format!("The program's data folder is:\n{}", root.display());
                app.effects.push(Effect::Open(root, fallback));
            }
        },
        Act::Toggle(t) => match t {
            Tog::KeepAwake => app.toggle_saved(|s| &mut s.keep_awake, true),
            // Applies from the next guard.
            Tog::WakeShortcut => app.toggle_saved(|s| &mut s.wake_shortcut_only, false),
            Tog::ScreenRest => {
                app.toggle_saved(|s| &mut s.screen_rest, false);
                app.rest_configure();
            }
            Tog::WhatsApp => {
                app.toggle_saved(|s| &mut s.whatsapp_fast, false);
                app.whatsapp_tick();
            }
            Tog::AutoSleep => {
                app.toggle_saved(|s| &mut s.auto_sleep, true);
                app.authorize_standby();
            }
            Tog::Omen => app.toggle_omen(),
            Tog::OmenGame => app.toggle_omen_game(),
            Tog::OmenAuto => app.toggle_omen_auto(),
            Tog::OmenTap => app.toggle_omen_tap(),
            Tog::AutoCpu => app.toggle_auto_cpu(),
            Tog::Afterburner => app.toggle_companion(Tool::Afterburner),
            Tog::Rtss => app.toggle_companion(Tool::Rtss),
            Tog::EndHidden => app.toggle_hidden_close(),
            Tog::QuietStart => {
                if app.omen_busy() {
                    app.sensor_status("OMEN is busy. Change Quiet start when it finishes.");
                } else {
                    app.toggle_saved(|s| &mut s.quiet_start, false);
                }
            }
            Tog::Notifications => {
                app.form.notifications = !app.form.notifications;
                app.auto_preview();
            }
            Tog::Adaptive => {
                app.form.adaptive = !app.form.adaptive;
                app.auto_preview();
            }
        },
        Act::Open(d) => {
            if app.ui.open == Some(d) {
                app.ui.open = None;
            } else {
                app.ui.open = Some(d);
                let current = match d {
                    Drop::Field(Field::HwinfoStart) => app.saved.hwinfo_start.max(0) as usize,
                    Drop::Field(f) => app.form.get(f),
                    Drop::Game => app.selected_game.unwrap_or(0),
                    Drop::Tuning(k) => app
                        .selected_game
                        .and_then(|id| app.sorted_games().get(id).map(|name| app.saved.prefs(name).index(k)))
                        .unwrap_or(0),
                };
                app.ui.drop_scroll = current.saturating_sub(3);
            }
        }
        Act::Pick(d, i) => {
            app.ui.open = None;
            match d {
                Drop::Field(Field::HwinfoStart) => app.hwinfo_start_changed(i),
                Drop::Field(f) => {
                    app.form.set(f, i);
                    app.auto_preview();
                }
                Drop::Game => {
                    app.selected_game = Some(i);
                    if app.ui.page() == Page::Profile {
                        app.edit_selection();
                    }
                }
                Drop::Tuning(k) => app.tuning_pick(k, i),
            }
        }
        Act::Row(List::Games, i) => app.selected_game = Some(i),
        Act::Row(..) | Act::Inert => {}
        Act::Dismiss => app.ui.open = None,
    }
}

// ------------------------------------------------------------------ the view

fn view_of(a: &App) -> View {
    let names = a.sorted_games();
    let (word, tone) = if a.active && (a.releasing || a.worker_restoring) {
        ("Restoring", Tone::Busy)
    } else if a.active && a.last_status == "ARMED" {
        ("Armed", Tone::Busy)
    } else if a.active {
        ("Starting", Tone::Busy)
    } else if a.record_pending {
        ("Recovery pending", Tone::Bad)
    } else if a.targets_found == Some(0) {
        ("No USB mouse", Tone::Neutral)
    } else if !a.hot_ok {
        ("Ready", Tone::Warn)
    } else {
        ("Ready", Tone::Good)
    };
    let selected = a.selected_game.and_then(|i| names.get(i));
    let summary = |config: &crate::policy::auto_profile::AutoProfileConfig| {
        let mut effective = *config;
        if a.saved.center.managed() {
            effective.restore_previous = true;
        }
        forms::profile_summary(&effective)
    };
    let selected_note = match selected {
        None => "Select a game in the list to see which profile it uses.".to_string(),
        Some(n) => match a.saved.game_profiles.get(n) {
            Some(c) => format!("Has its own profile: {}", summary(c)),
            None => format!("Uses the global profile: {}", summary(&a.saved.auto_profile)),
        },
    };
    let selected_report = selected
        .and_then(|n| a.reports.iter().rev().find(|r| &r.game == n))
        .map(|r| r.lines(&crate::policy::session_report::stamp(r.start, crate::win::sys::utc_offset_min())))
        .unwrap_or_default();
    let session = a.auto_session.as_ref().map(|s| format!("{} · {}", s.game, forms::cap_name(s.target[0]))).unwrap_or_default();
    let cpu_title = match (&a.auto_session, a.applied) {
        (Some(s), _) if a.center.cooling => format!("Cooling · {}", forms::cap_name(s.target[0])),
        (Some(s), _) => format!("Game session · {}", forms::cap_name(s.target[0])),
        (None, None) => "Not available".to_string(),
        (None, Some(_)) => String::new(),
    };
    let target = match &a.auto_session {
        Some(s) if s.adaptive => Some(s.target_temp),
        Some(_) => None,
        None if a.saved.auto_profile.adaptive => Some(a.saved.auto_profile.target_temp),
        None => None,
    };
    let l = &a.live;
    let last = l.last.as_ref();
    let fin = |v: f64| v.is_finite().then_some(v);
    let recent: Vec<f64> = l.points.iter().filter(|p| p.0 > l.now - 20).map(|p| p.1).collect();
    let (cap, cap_note) = a.cap_text();
    let (own, own_note) = own_use_text(a);
    let game = a.auto_session.as_ref().map(|s| s.game.as_str()).unwrap_or_else(|| a.tools.game());
    let fallback = l.tool_fps.as_ref().filter(|(name, _)| name == game).map(|(_, fps)| *fps);
    let live = LiveView {
        now: l.now,
        points: l.points.iter().copied().collect(),
        avg: (!recent.is_empty() && last.is_some()).then(|| recent.iter().sum::<f64>() / recent.len() as f64),
        temp: last.and_then(|s| fin(s.temp)),
        watts: last.and_then(|s| fin(s.watts)),
        gpu: last.and_then(|s| fin(s.gpu)),
        gpu_load: last.and_then(|s| fin(s.gpu_usage)),
        gpu_detail: last.map(|s| s.gpu_detail()).unwrap_or_default(),
        fps: last.and_then(|s| s.game_fps(game)).or(fallback),
        fps_note: if fallback.is_some() { format!("RTSS · {game}") } else { last.map(|s| s.fps_label(game)).unwrap_or_default() },
        source: l.source.clone(),
        note: if l.note.is_empty() { "Readings start when the window opens".into() } else { l.note.clone() },
        target,
        cap,
        cap_note,
    };
    View {
        version: crate::policy::hwinfo_check::APP_VERSION.into(),
        guard_word: word.into(),
        guard_tone: tone,
        guard_state: a.status.clone(),
        guard_active: a.active,
        devices: a.device_labels(),
        keep_awake: a.saved.keep_awake,
        whatsapp_fast: a.saved.whatsapp_fast,
        wake_shortcut: a.saved.wake_shortcut_only,
        screen_rest: a.saved.screen_rest,
        rest_minutes: a.saved.rest_minutes,
        auto_sleep: a.saved.auto_sleep,
        standby_ready: a.standby.is_some(),
        control_mode: a.saved.center.mode,
        profile_game: a.profile_game.clone(),
        profile_dirty: a.form != a.profile_base,
        hotkeys_ok: a.hot_ok,
        auto_cpu: a.saved.auto_cpu,
        omen_games: a.saved.omen_games,
        omen_only: a.saved.omen_only.as_ref().map(|only| only.iter().cloned().collect::<Vec<_>>().join(", ")),
        omen_this: selected.is_some_and(|g| a.saved.use_omen_for(g)),
        omen_tap: a.saved.omen_tap,
        omen_auto: a.saved.omen_auto,
        omen_why: if a.saved.omen_auto { a.omen.why().into() } else { String::new() },
        omen_game: a.omen.game.clone(),
        omen_note: a.omen.note.clone(),
        omen_last: a.omen.last.clone(),
        omen_busy: a.omen.busy,
        omen_warning: a.omen.warning,
        omen_sync: a.omen.sync_button(),
        auto_message: a.auto_message.clone(),
        sensor_status: a.sensor_status.clone(),
        session,
        games: forms::game_captions(&names, &a.saved.game_profiles),
        game_icons: a.game_icons.clone(),
        game_count: forms::game_count(names.len()),
        selected_game: a.selected_game.filter(|&i| i < names.len()),
        selected_note,
        selected_report,
        form: a.form,
        types: a.types.clone(),
        profile_status: a.profile_status.clone(),
        preview: a.profile_preview(),
        cpu_title,
        thermal_text: a.thermal_text.clone(),
        preset: a.preset,
        processor: format!("Processor: {}", a.types.describe()),
        hwinfo_path: if a.tools.path(Tool::Hwinfo).is_empty() {
            a.saved.hwinfo_path.clone()
        } else {
            a.tools.path(Tool::Hwinfo).to_string()
        },
        tool_status: crate::policy::game_tools::START.map(|t| a.tools.status(t).into()),
        tool_note: if a.uses_game_tools() { a.tools.note() } else { "Game tools off".into() },
        tool_off: tool_off(a),
        afterburner_games: a.saved.afterburner_games,
        rtss_games: a.saved.rtss_games,
        end_hidden_tools: a.saved.end_hidden_tools,
        quiet_start: a.saved.quiet_start,
        hwinfo_note: hwinfo_note(a),
        hwinfo_start: a.saved.hwinfo_start.max(0) as usize,
        check_note: if a.check_note.is_empty() { "Not checked since the program started.".into() } else { a.check_note.clone() },
        calibration: a.saved.sensor_cal.describe(),
        setup_rows: crate::ui::setup_rows(&a.setup.facts, &a.setup.baseline),
        setup_note: crate::policy::setup_check::summary(&a.setup.facts, &a.setup.baseline, &a.setup.checked, &a.setup.note),
        setup_saved: !a.setup.baseline.is_empty(),
        setup_drift: !a.setup.baseline.told.is_empty(),
        own_use: own,
        own_note,
        health: health_of(a, &names),
        fc5_backup: a.saved.fc5_backup.is_some(),
        center: a.center_panel(),
        tuning: selected.map(|n| a.saved.prefs(n)).unwrap_or_default(),
        tune_status: if selected == Some(&a.tune.status_game) || a.tune.status.starts_with("RTSS restore pending") {
            a.tune.status.clone()
        } else {
            String::new()
        },
        suggest: match selected {
            Some(g) if a.ui.page() == Page::Tuning => a.suggestion(g),
            _ => Default::default(),
        },
        nvidia: selected.and_then(|g| a.nvidia(g)),
        review: if a.ui.page() == Page::Review {
            crate::policy::tuning::review(&a.reports, selected.map(|s| s.as_str()).unwrap_or(""), crate::win::sys::utc_offset_min())
        } else {
            Default::default()
        },
        live,
        events: a.events.clone(),
    }
}

/// A tool switched on in Sensors that the running game's Companion policy keeps closed: say
/// so beside its switch, instead of showing a switch that is on while nothing starts.
fn tool_off(a: &App) -> [String; 3] {
    let game = a.tools.game().to_string();
    let global = a.saved.game_tools();
    let mut off: [String; 3] = Default::default();
    let msi = Tool::Afterburner.i();
    let tools = a.active_preferences(&game).tools;
    if global[msi] && a.tools.msi_idle && (game.is_empty() || tools == 0) {
        off[msi] = "Not needed: it has no GPU settings to apply.".into();
    }
    if game.is_empty() {
        return off;
    }
    let planned = a.planned_tools(&game);
    let policy = a.active_preferences(&game).label(crate::policy::tuning::Key::Tools);
    for t in crate::policy::game_tools::START {
        if global[t.i()] && !planned[t.i()] && off[t.i()].is_empty() {
            off[t.i()] = format!("Off for {game}: Companion policy is {policy}.");
        }
    }
    off
}

/// The Health page for the selected game, else the game of the last session; worked out only
/// while the page shows.
fn health_of(a: &App, names: &[String]) -> crate::policy::health::Health {
    if a.ui.page() != Page::Health {
        return Default::default();
    }
    let game =
        a.selected_game.and_then(|i| names.get(i).cloned()).or_else(|| a.reports.last().map(|r| r.game.clone())).unwrap_or_default();
    crate::policy::health::health(&a.reports, &game, crate::win::sys::utc_offset_min())
}

/// The program's own CPU and memory use, read only while the System page shows it.
fn own_use_text(a: &App) -> (String, String) {
    if a.ui.page() != Page::System {
        return (String::new(), String::new());
    }
    let (cpu, run, private) = crate::win::setup_check::own_use();
    let cpus = crate::win::setup_check::cpu_threads();
    // Its share during the last game session (12.2.1), when that session measured it.
    let session = a
        .reports
        .iter()
        .rev()
        .find_map(|r| {
            r.own_cpu.map(|c| {
                format!(
                    "During the last game session ({}, {}): {} of the CPU. ",
                    r.game,
                    crate::policy::session_report::duration(r.seconds),
                    crate::policy::setup_check::cpu_share(c)
                )
            })
        })
        .unwrap_or_default();
    (
        crate::policy::setup_check::own_use(cpu, run, cpus, private),
        format!(
            "{session}Running for {}. As Windows measures this program's own process, across all {cpus} processor threads. The setup check above only reads: it never changes a setting.",
            crate::policy::session_report::duration((run / 1000) as i64)
        ),
    )
}

fn hwinfo_note(a: &App) -> String {
    let p = &a.saved.hwinfo_path;
    if !a.tools.path(Tool::Hwinfo).is_empty() && a.tools.path(Tool::Hwinfo) != p {
        "Found in the installed programs.".into()
    } else if p.is_empty() {
        "Select HWiNFO64.exe if you use a portable copy.".into()
    } else if !crate::win::hwinfo::file_exists(p) {
        "This file no longer exists: press Choose HWiNFO... to select its new folder.".into()
    } else if a.saved.hwinfo_chosen {
        "Chosen by you.".into()
    } else {
        "Found automatically (remembered from a running copy or the installer).".into()
    }
}

fn repaint_if_changed() {
    let hwnd = HWND_MAIN.with(|h| h.get());
    if hwnd.is_null() {
        return;
    }
    let now = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|app| (view_of(app), app.ui.clone()))));
    let Some(now) = now else { return };
    let changed = GFX.with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().map(|x| x.painted.as_ref() != Some(&now))).unwrap_or(true));
    if changed {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

// ------------------------------------------------------------------ notification area

fn tray(hwnd: HWND, op: u32) -> bool {
    #[cfg(feature = "fakedev")]
    if op != NIM_DELETE && TRAY_BLOCKED.with(|b| b.get()).is_some_and(|t| std::time::Instant::now() < t) {
        return false;
    }
    unsafe {
        let mut d: NOTIFYICONDATAW = zeroed();
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = hwnd;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = TRAY_MESSAGE;
        let icon = TRAY_ICON.with(|i| i.get());
        d.hIcon = if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon };
        copy_wide(&mut d.szTip, &language::display("Victus Control Center | Ctrl+Alt+F9 toggle / F12 restore"));
        Shell_NotifyIconW(op, &d) != 0
    }
}

fn copy_wide(dst: &mut [u16], s: &str) {
    // Leave a trailing NUL even if the text is very long.
    let last = dst.len() - 1;
    for (d, c) in dst.iter_mut().take(last).zip(s.encode_utf16().chain(std::iter::repeat(0))) {
        *d = c;
    }
    dst[last] = 0;
}

/// A Windows notification from the notification-area icon (Windows decides how to show it).
fn balloon(app: &mut App, kind: &str, title: &str, body: &str) {
    logf!("{kind}: {title} | {body}");
    show_balloon(app, kind, title, body);
}

/// The notification without its own log line (the caller logs the whole story).
fn show_balloon(app: &mut App, kind: &str, title: &str, body: &str) {
    notify(app, kind, title, body, NIIF_INFO);
}

fn notify(app: &mut App, kind: &str, title: &str, body: &str, flags: u32) {
    if app.saved.quiet_start && kind != "Protection notification" {
        // The caller records profile, setup, health and library events locally.
        return;
    }
    app.games_balloon = kind == "Game notification";
    tray_ready(app);
    if !app.tray_added {
        logf!("{kind} unavailable: tray icon not registered");
        return;
    }
    unsafe {
        let mut d: NOTIFYICONDATAW = zeroed();
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = app.hwnd;
        d.uID = 1;
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = flags;
        copy_wide(&mut d.szInfo, &language::display(body));
        copy_wide(&mut d.szInfoTitle, &language::display(title));
        if Shell_NotifyIconW(NIM_MODIFY, &d) == 0 {
            logf!("{kind}: Shell_NotifyIconW rejected message");
        }
    }
}

/// CPU notices (game profile applied, restored, adaptive engine warnings).
pub fn profile_notice(app: &mut App, title: &str, body: &str) {
    balloon(app, "CPU notification", title, body);
}

/// What is worth a look after a game session (12.3.0), without a sound; the caller logs it.
pub fn quiet_notice(app: &mut App, title: &str, body: &str) {
    notify(app, "Health notification", title, body, NIIF_INFO | NIIF_NOSOUND);
}

/// A program that looks like a game and is not in the library (12.8.0); the caller logs it.
pub fn game_notice(app: &mut App, title: &str, body: &str) {
    notify(app, "Game notification", title, body, NIIF_INFO | NIIF_NOSOUND);
}

/// A change to your saved setup (12.1.0); the check logs the change itself.
pub fn setup_notice(app: &mut App, title: &str, body: &str) {
    show_balloon(app, "Setup notification", title, body);
}

/// Tells the user when sleep or display protection could not run, so a hidden window never
/// hides a skipped protection.
pub fn guard_notice(app: &mut App, title: &str, body: &str) {
    balloon(app, "Protection notification", title, body);
}

fn reveal(app: &mut App) {
    unsafe {
        ShowWindow(app.hwnd, SW_RESTORE);
        SetForegroundWindow(app.hwnd);
    }
    if !app.active {
        app.refresh();
    }
    app.read_live();
    match app.ui.page() {
        Page::Events => app.load_events(),
        Page::System => app.check_setup_if_stale(),
        _ => {}
    }
    app.set_timer(TIMER_REFRESH, 2000);
    app.gpu_ask();
}

/// Closing the window hides it in the notification area. Without the icon there the window
/// waits minimized on the taskbar instead, so the app stays reachable, until the icon is in.
fn hide_window(app: &mut App) {
    if !app.tray_added {
        tray_ready(app);
    }
    if app.tray_added {
        unsafe { ShowWindow(app.hwnd, SW_HIDE) };
    } else {
        unsafe { ShowWindow(app.hwnd, SW_SHOWMINNOACTIVE) };
        app.tray_fallback = true;
    }
}

/// Adds the notification-area icon if it is missing, and tries again every 3 seconds until
/// Windows takes it (12.5.1). At sign-in the task can start this program before the taskbar
/// is ready; Windows then announces the taskbar, but only to programs that let the message in
/// (this one runs as administrator), so before 12.5.1 the icon stayed missing and a closed
/// window waited on the taskbar until the next start. Once the icon is in, a window that
/// waits minimized for it moves there.
fn tray_ready(app: &mut App) {
    if app.tray_added {
        return;
    }
    // An add that Windows answered late may have gone through: then the icon can be changed.
    app.tray_added = tray(app.hwnd, NIM_ADD) || tray(app.hwnd, NIM_MODIFY);
    if !app.tray_added {
        if app.tray_tries == 0 {
            logf!("Notification area not ready (Windows may still be starting): the icon is tried again every 3 s; until then a closed window waits on the taskbar");
        }
        app.tray_tries += 1;
        app.set_timer(TIMER_TRAY, 3000);
        return;
    }
    app.kill_timer(TIMER_TRAY);
    let waited = app.tray_fallback && unsafe { IsIconic(app.hwnd) } != 0;
    if app.tray_tries > 0 {
        logf!(
            "Notification area icon added after {} tries{}",
            app.tray_tries,
            if waited { "; the closed window moved there from the taskbar" } else { "" }
        );
    }
    if waited {
        unsafe { ShowWindow(app.hwnd, SW_HIDE) };
    }
    (app.tray_fallback, app.tray_tries) = (false, 0);
}

// ------------------------------------------------------------------ dialogs

fn message_box(text: &str, title: &str, flags: u32) -> i32 {
    let hwnd = HWND_MAIN.with(|h| h.get());
    let (t, c) = (wide(&language::display(text)), wide(&language::display(title)));
    unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), language::flags(flags)) }
}

fn pick_file(title: &str, filter: &[(&str, &str)], initial_dir: Option<String>) -> Result<Option<String>, String> {
    let hwnd = HWND_MAIN.with(|h| h.get());
    let mut buf = vec![0u16; 32768];
    let mut f: Vec<u16> = Vec::new();
    for (name, pattern) in filter {
        f.extend(language::display(name).encode_utf16().chain(Some(0)));
        f.extend(pattern.encode_utf16().chain(Some(0)));
    }
    f.push(0);
    let title = wide(&language::display(title));
    let dir = initial_dir.map(|d| wide(&d));
    unsafe {
        let mut o: OPENFILENAMEW = zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = hwnd;
        o.lpstrFilter = f.as_ptr();
        o.nFilterIndex = 1;
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrInitialDir = dir.as_ref().map_or(null(), |d| d.as_ptr());
        o.lpstrTitle = title.as_ptr();
        // Explorer style, the file and its path must exist, keep the current folder.
        o.Flags = 0x0008_0000 | 0x1000 | 0x800 | 0x8;
        if GetOpenFileNameW(&mut o) == 0 {
            let e = CommDlgExtendedError();
            if e != 0 {
                return Err(format!("File picker error 0x{e:x}"));
            }
            return Ok(None);
        }
    }
    Ok(Some(crate::win::sys::from_wide(&buf)))
}

fn run_effect(e: Effect) {
    let hwnd = HWND_MAIN.with(|h| h.get());
    match e {
        Effect::Alert(s) => {
            message_box(&s, TITLE, MB_ICONWARNING);
        }
        Effect::Message(text, title, flags) => {
            message_box(&text, &title, flags);
        }
        Effect::Ask(text, title, flags, then) => {
            let yes = message_box(&text, &title, flags) == IDYES;
            dispatch(Event::Answer(then, yes));
        }
        Effect::PickGame => {
            let r = pick_file("Select the game's executable (EXE)", &[("Executable files", "*.exe")], None);
            dispatch(Event::GamePicked(r));
        }
        Effect::PickHwinfo => {
            let dir = APP.with(|a| {
                a.try_borrow().ok().and_then(|g| {
                    g.as_ref().and_then(|app| {
                        let p = std::path::Path::new(&app.saved.hwinfo_path);
                        p.parent()
                            .filter(|d| !app.saved.hwinfo_path.is_empty() && d.is_dir())
                            .map(|d| d.to_string_lossy().into_owned())
                    })
                })
            });
            let r =
                pick_file("Select HWiNFO64.exe", &[("HWiNFO (HWiNFO64.exe)", "HWiNFO*.exe"), ("All programs (*.exe)", "*.exe")], dir);
            dispatch(Event::HwinfoPicked(r));
        }
        Effect::Open(path, fallback) => {
            let (verb, p) = (wide("open"), crate::win::sys::wide_path(&path));
            let r = unsafe { ShellExecuteW(hwnd, verb.as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL) };
            if (r as isize) <= 32 {
                message_box(&fallback, TITLE, MB_ICONWARNING);
            }
        }
        Effect::Destroy => unsafe {
            DestroyWindow(hwnd);
        },
    }
}

/// The notification-area icon's menu.
fn tray_menu(hwnd: HWND) {
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            return;
        }
        for (id, label) in [(MENU_OPEN, "Open Control Center"), (MENU_OFF, "Turn display off"), (MENU_WAKE, "Wake / restore")] {
            let l = wide(&language::display(label));
            AppendMenuW(m, MF_STRING, id, l.as_ptr());
        }
        let managed =
            APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|app| app.tools.menu_tools()))).unwrap_or_default();
        if managed.contains(&true) {
            AppendMenuW(m, MF_SEPARATOR, 0, null());
            for t in COMPANIONS {
                if managed[t.i()] {
                    let title = wide(&language::display(&format!("Show {}", t.name())));
                    AppendMenuW(m, MF_STRING, MENU_TOOL + t.i(), title.as_ptr());
                }
            }
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        let l = wide(&language::display("Exit completely"));
        AppendMenuW(m, MF_STRING, MENU_EXIT, l.as_ptr());
        SetMenuDefaultItem(m, MENU_OPEN as u32, 0);
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY | if language::arabic() { TPM_LAYOUTRTL } else { 0 },
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        if cmd > 0 {
            dispatch(Event::TrayCommand(cmd as usize));
        }
    }
}

// ------------------------------------------------------------------ input sources (12.0.1, 12.0.2)

/// Raw input while a display guard is armed: told apart by source, without redrawing.
fn raw_input(kind: u32, device: HANDLE) {
    APP.with(|a| {
        let Ok(mut g) = a.try_borrow_mut() else { return };
        let Some(app) = g.as_mut() else { return };
        let resting = app.rest.since.is_some();
        if !app.raw_input || !(resting || app.active && app.seen_off) {
            return;
        }
        let keyboard = match kind {
            RIM_TYPEKEYBOARD => true,
            RIM_TYPEMOUSE => false,
            _ => return,
        };
        let source = if device.is_null() {
            // Software input, and touchpad gestures Windows turns into mouse input: you.
            if keyboard {
                InputSource::Keyboard
            } else {
                InputSource::Other
            }
        } else {
            let now = crate::win::sys::mono_ms();
            let h = device as isize;
            let ident = *app.raw_devices.entry(h).or_insert_with(|| identify(device));
            let known = app.raw_known.as_ref().is_none_or(|k| k.contains(&h));
            let arrived = if known { now } else { *app.raw_arrived.entry(h).or_insert(now) };
            let changed = explains_wake(app.changed_at, now);
            input_source(keyboard, ident, known, arrived, changed, now)
        };
        if resting {
            let changed = explains_wake(app.changed_at, crate::win::sys::mono_ms());
            app.rest_input(source, changed);
        } else {
            app.input_from(source);
        }
    });
}

/// The device's name, as raw input reports it (a device interface path).
fn raw_device_name(device: HANDLE) -> Option<String> {
    unsafe {
        let mut n = 0u32;
        GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, null_mut(), &mut n);
        if n == 0 || n > 4096 {
            return None;
        }
        let mut b = vec![0u16; n as usize + 1];
        let r = GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, b.as_mut_ptr().cast(), &mut n);
        (r != u32::MAX && r > 0).then(|| crate::win::sys::from_wide(&b))
    }
}

/// What a keyboard or mouse that sent input is, logged once per device and guard.
fn identify(device: HANDLE) -> Ident {
    let Some(name) = raw_device_name(device) else {
        logf!("Guard: input from a device that is no longer present");
        return Ident::Gone;
    };
    let Some(id) = crate::policy::selection::instance_id_from_interface(&name) else {
        logf!("Guard: input from {name}, not a USB device");
        return Ident::NotUsb;
    };
    let ident = match crate::win::device::external_usb_mouse(&id) {
        Some(true) => Ident::ExternalUsbMouse,
        Some(false) => match crate::win::device::on_usb(&id) {
            Some(true) => Ident::Usb,
            Some(false) => Ident::NotUsb,
            None => Ident::Gone,
        },
        None => Ident::Gone,
    };
    let what = match ident {
        Ident::ExternalUsbMouse => "an external USB mouse",
        Ident::Usb => "a USB device",
        Ident::NotUsb => "not a USB device",
        Ident::Gone => "no longer present",
    };
    logf!("Guard: input from {id}, {what}");
    ident
}

/// The device named by WM_DEVICECHANGE: (arrival, device interface path), for the device
/// notifications a guard registers; volumes and the unnamed DBT_DEVNODES_CHANGED give None.
unsafe fn device_notice(wp: WPARAM, lp: LPARAM) -> Option<(bool, String)> {
    let arrival = match wp as u32 {
        DBT_DEVICEARRIVAL => true,
        DBT_DEVICEREMOVECOMPLETE => false,
        _ => return None,
    };
    if lp == 0 {
        return None;
    }
    let hdr = &*(lp as *const DEV_BROADCAST_HDR);
    let head = std::mem::offset_of!(DEV_BROADCAST_DEVICEINTERFACE_W, dbcc_name);
    if hdr.dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE || (hdr.dbch_size as usize) < head + 2 {
        return None;
    }
    let units = ((hdr.dbch_size as usize - head) / 2).min(1024);
    let name = std::slice::from_raw_parts((lp as *const u8).add(head).cast::<u16>(), units);
    Some((arrival, crate::win::sys::from_wide(name)))
}

// ------------------------------------------------------------------ painting

fn to_logical(lp: LPARAM) -> (f32, f32) {
    let (x, y) = ((lp & 0xFFFF) as i16 as f32, ((lp >> 16) & 0xFFFF) as i16 as f32);
    GFX.with(|g| match g.try_borrow().ok().as_deref().and_then(|g| g.as_ref()) {
        Some(g) => {
            let (s, ox, oy) = g.transform;
            ((x - ox) / s.max(0.01), (y - oy) / s.max(0.01))
        }
        None => (-1.0, -1.0),
    })
}

fn hit(x: f32, y: f32) -> Option<Act> {
    GFX.with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().and_then(|g| g.frame.as_ref().and_then(|f| f.hit(x, y)))))
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let state = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|app| (view_of(app), app.ui.clone(), app.edit))));
    if let Some((view, ui_state, edit)) = state {
        let mut rc: RECT = zeroed();
        GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        if w > 0 && h > 0 {
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            let frame = ui::build(&view, &ui_state);
            GFX.with(|g| {
                if let Some(g) = g.borrow_mut().as_mut() {
                    g.transform = g.gdip.draw_fit(mem, w, h, (ui::WIDTH, ui::HEIGHT), &frame.cmds);
                    place_edit(g, edit, frame.input);
                    g.frame = Some(frame);
                    g.painted = Some((view, ui_state));
                }
            });
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
    }
    EndPaint(hwnd, &ps);
}

/// Puts the game-name text box over its place in the scene (Games page only).
unsafe fn place_edit(g: &mut Gfx, edit: HWND, r: Option<crate::draw::Rect>) {
    if edit.is_null() {
        return;
    }
    let (s, ox, oy) = g.transform;
    let want = r.map(|r| {
        let pad = 12.0;
        let h = (16.0 * s).round();
        RECT {
            left: (ox + (r.x + pad) * s).round() as i32,
            top: (oy + r.y * s + (r.h * s - h) / 2.0).round() as i32,
            right: (ox + (r.x + r.w - pad) * s).round() as i32,
            bottom: (oy + r.y * s + (r.h * s + h) / 2.0).round() as i32,
        }
    });
    let px = (12.5 * s).round() as i32;
    if px != g.edit_font_px {
        let face = wide("Segoe UI");
        let f = CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        if !f.is_null() {
            SendMessageW(edit, WM_SETFONT, f as WPARAM, 1);
            if !g.edit_font.is_null() {
                DeleteObject(g.edit_font);
            }
            g.edit_font = f;
            g.edit_font_px = px;
        }
    }
    if want.map(|r| (r.left, r.top, r.right, r.bottom)) == g.edit_rect.map(|r| (r.left, r.top, r.right, r.bottom)) {
        return;
    }
    g.edit_rect = want;
    match want {
        Some(r) => {
            SetWindowPos(
                edit,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        None => {
            ShowWindow(edit, SW_HIDE);
        }
    }
}

// ------------------------------------------------------------------ window procedure

/// Test build only (feature "fakedev", for Wine, which sends no display notifications): the
/// message "VictusFakeEvent" stands in for them. wParam 1: display state lParam; 2: input from
/// lParam 1 keyboard, 2 external USB mouse, 3 other, 4 a device connected during the guard;
/// 3: a device change (lParam 1 connected, 2 removed, else unnamed); 4: the charger (lParam 1
/// plugged in, 0 unplugged).
#[cfg(feature = "fakedev")]
fn fake_event(wp: WPARAM, lp: LPARAM) {
    match wp {
        1 => dispatch(Event::Display(lp as u32)),
        2 => {
            let s = match lp {
                1 => InputSource::Keyboard,
                2 => InputSource::UsbMouse,
                4 => InputSource::NewDevice,
                _ => InputSource::Other,
            };
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.input_from(s);
                    }
                }
            });
        }
        3 => dispatch(Event::DeviceChange(match lp {
            1 | 2 => Some((lp == 1, r"\\?\USB#VID_0781&PID_5581#4C530001#{a5dcbf10-6530-11d2-901f-00c04fb951ed}".to_string())),
            _ => None,
        })),
        4 => {
            let ac = lp != 0;
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.power_status_changed(ac);
                    }
                }
            });
        }
        // A hotkey as RegisterHotKey delivers it (Wine never delivers Ctrl+Alt+F-keys).
        5 => dispatch(Event::Hotkey(lp as i32, None)),
        // The window thread stops answering for lp ms (the key lock's watchdog).
        6 => std::thread::sleep(std::time::Duration::from_millis(lp as u64)),
        // The notification-area icon goes missing, as at an early sign-in (lp 0); the
        // window's state is told (lp 1).
        7 => APP.with(|a| {
            if let Ok(mut g) = a.try_borrow_mut() {
                if let Some(app) = g.as_mut() {
                    if lp == 0 {
                        tray(app.hwnd, NIM_DELETE);
                        app.tray_added = false;
                        TRAY_BLOCKED.with(|b| b.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(8))));
                        logf!("Test: notification-area icon removed; the taskbar takes none for 8 s");
                    } else {
                        let (shown, min) = unsafe { (IsWindowVisible(app.hwnd) != 0, IsIconic(app.hwnd) != 0) };
                        logf!("Test: window shown {shown}, minimized {min}, icon {}", app.tray_added);
                    }
                }
            }
        }),
        _ => {}
    }
}

#[cfg(feature = "fakedev")]
thread_local! {
    static FAKE_EVENT: Cell<u32> = const { Cell::new(0) };
    /// The taskbar takes no icon until then (an early sign-in, for the tests).
    static TRAY_BLOCKED: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    #[cfg(feature = "fakedev")]
    if msg != 0 && msg == FAKE_EVENT.with(|f| f.get()) {
        fake_event(wp, lp);
        return 0;
    }
    let taskbar = TASKBAR_CREATED.with(|t| t.get());
    if taskbar != 0 && msg == taskbar {
        dispatch(Event::TaskbarCreated);
        return 0;
    }
    match msg {
        FOCUS_MESSAGE => {
            drain();
            0
        }
        TRAY_MESSAGE => {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => dispatch(Event::TrayOpen),
                NIN_BALLOONUSERCLICK => dispatch(Event::BalloonClick),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_ERASEBKGND => 1, // everything is painted in WM_PAINT, double-buffered
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            SetTextColor(hdc, colorref(palette::TEXT));
            SetBkColor(hdc, colorref(palette::BG));
            EDIT_BRUSH.with(|b| b.get()) as LRESULT
        }
        WM_MOUSEMOVE => {
            let (x, y) = to_logical(lp);
            let a = hit(x, y);
            let track = GFX
                .with(|g| g.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|g| !std::mem::replace(&mut g.tracking, true))))
                .unwrap_or(false);
            if track {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
            }
            let current = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|app| app.ui.hover)));
            if current != Some(a) {
                dispatch(Event::Hover(a));
            }
            0
        }
        WM_MOUSELEAVE => {
            GFX.with(|g| {
                if let Ok(mut g) = g.try_borrow_mut() {
                    if let Some(g) = g.as_mut() {
                        g.tracking = false;
                    }
                }
            });
            dispatch(Event::Hover(None));
            0
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            let hover = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().and_then(|app| app.ui.hover)));
            let hand = matches!(hover, Some(a) if !matches!(a, Act::Dismiss | Act::Inert | Act::Row(List::Events, _) | Act::Row(List::Devices, _)));
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            1
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            let (x, y) = to_logical(lp);
            dispatch(Event::Down(hit(x, y)));
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let (x, y) = to_logical(lp);
            dispatch(Event::Up(hit(x, y)));
            0
        }
        WM_MOUSEWHEEL => {
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            ScreenToClient(hwnd, &mut pt);
            let (x, y) = to_logical(((pt.y as u32 & 0xFFFF) << 16 | (pt.x as u32 & 0xFFFF)) as LPARAM);
            let s = GFX
                .with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().and_then(|g| g.frame.as_ref().and_then(|f| f.scroller(x, y)))));
            if let Some(s) = s {
                let notches = ((wp >> 16) & 0xFFFF) as i16 as i32 / 120;
                if notches != 0 {
                    dispatch(Event::Wheel(s, notches));
                }
            }
            0
        }
        WM_INPUT => {
            let mut header: RAWINPUTHEADER = zeroed();
            let mut size = size_of::<RAWINPUTHEADER>() as u32;
            let n = GetRawInputData(
                lp as HRAWINPUT,
                RID_HEADER,
                (&mut header as *mut RAWINPUTHEADER).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if n == size_of::<RAWINPUTHEADER>() as u32 {
                raw_input(header.dwType, header.hDevice);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            dispatch(Event::Escape);
            0
        }
        WM_COMMAND => {
            // Exit completely, sent by setup before it replaces the program (Go's idExit = 104).
            // Notifications from the text box (lParam = its handle) are not needed.
            if lp == 0 && wp & 0xFFFF == 104 {
                logf!("Exit requested by setup");
                dispatch(Event::Act(Act::Btn(Btn::Exit)));
            }
            0
        }
        WM_SHOWWINDOW => {
            // Shown from outside (a second start, the tray): refresh soon.
            if wp != 0 {
                dispatch(Event::Shown);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        // Back in front (from a game, say): the live view refreshes at once (12.2.1).
        WM_ACTIVATE if wp & 0xFFFF != 0 => {
            dispatch(Event::Shown);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DEVICECHANGE => {
            dispatch(Event::DeviceChange(device_notice(wp, lp)));
            1
        }
        WM_INPUT_DEVICE_CHANGE => {
            dispatch(Event::RawDevice(wp as u32 == GIDC_ARRIVAL, lp));
            0
        }
        WM_QUERYENDSESSION => {
            dispatch(Event::QueryEnd);
            1
        }
        WM_HOTKEY => {
            dispatch(Event::Hotkey(wp as i32, None));
            0
        }
        crate::win::input_lock::WM_GUARD_SHORTCUT => {
            dispatch(Event::Hotkey(wp as i32, Some(lp as usize)));
            0
        }
        crate::win::setup_check::WM_SETUP_DONE => {
            dispatch(Event::SetupChecked);
            0
        }
        WM_TIMER => {
            dispatch(Event::Timer(wp));
            0
        }
        WM_POWERBROADCAST => {
            if wp == PBT_POWERSETTINGCHANGE as usize && lp != 0 {
                let s = &*(lp as *const POWERBROADCAST_SETTING);
                if crate::win::power::guid_eq(&s.PowerSetting, &DISPLAY_GUID) && s.DataLength >= 4 {
                    let v = std::ptr::read_unaligned(s.Data.as_ptr() as *const u32);
                    dispatch(Event::Display(v));
                }
            } else {
                dispatch(Event::Power(wp as u32));
            }
            1
        }
        WM_WTSSESSION_CHANGE => {
            dispatch(Event::Session(wp as u32));
            0
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_SIZE => {
            if wp as u32 != SIZE_MINIMIZED {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_CLOSE => {
            dispatch(Event::Close);
            0
        }
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.tray_added = false;
                    }
                }
            });
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ------------------------------------------------------------------ startup and shutdown

/// Dark title bar (Windows 10 20H1 and later; attribute 19 before that) and, on Windows 11,
/// a caption colored like the window's background.
pub(crate) unsafe fn dark_frame(hwnd: HWND) {
    let on: BOOL = 1;
    let p = &on as *const BOOL as *const _;
    if DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, p, 4) != 0 {
        DwmSetWindowAttribute(hwnd, 19, p, 4);
    }
    let caption = colorref(palette::BG);
    DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &caption as *const u32 as *const _, 4);
}

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

unsafe fn outer_size(cw: i32, ch: i32, dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
    AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
    (r.right - r.left, r.bottom - r.top)
}

/// Sizes the window for the scene at the screen's scaling, shrunk if it would not fit in 94%
/// of the work area, and centres it.
unsafe fn fit_window(hwnd: HWND) {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let work = mi.rcWork;
    let (ww, wh) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
    let s = dpi as f32 / 96.0;
    let (cw, ch) = (ui::WIDTH * s, ui::HEIGHT * s);
    let (fw, fh) = outer_size(cw as i32, ch as i32, dpi);
    let (frame_w, frame_h) = (fw as f32 - cw, fh as f32 - ch);
    let fit = ((ww * 0.94 - frame_w) / cw).min((wh * 0.94 - frame_h) / ch).min(1.0);
    let (w, h) = outer_size((cw * fit) as i32, (ch * fit) as i32, dpi);
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.top + (work.bottom - work.top - h) / 2;
    SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn set_icons(hwnd: HWND, gdip: &mut Gdip) -> Vec<HICON> {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let mut out = Vec::new();
    for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        let px = GetSystemMetricsForDpi(metric, dpi).max(16);
        let icon = gdip.icon(px);
        if !icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, which as WPARAM, icon as LPARAM);
            if which == ICON_SMALL {
                TRAY_ICON.with(|t| t.set(icon));
            }
            out.push(icon);
        }
    }
    out
}

/// The main program: one window, the notification-area icon, hotkeys and notifications.
/// `auto_start`: started by the scheduled task at sign-in (stays in the notification area).
pub fn run(mut app: App, auto_start: bool) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Some(mut gdip) = Gdip::start() else {
            let (t, c) = (wide("GDI+ could not be started."), wide(TITLE));
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONERROR);
            return;
        };
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: CreateSolidBrush(colorref(palette::BG)),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        if RegisterClassExW(&wc) == 0 {
            let (t, c) = (wide("Window registration failed"), wide(TITLE));
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONWARNING);
            return;
        }
        let title = wide(&language::display(WINDOW_TITLE));
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1160,
            720,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            let (t, c) = (wide("Window creation failed"), wide(TITLE));
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONWARNING);
            return;
        }
        HWND_MAIN.with(|h| h.set(hwnd));
        dark_frame(hwnd);
        let icons = set_icons(hwnd, &mut gdip);
        fit_window(hwnd);
        EDIT_BRUSH.with(|b| b.set(CreateSolidBrush(colorref(palette::BG))));
        let edit_class = wide("EDIT");
        let empty = wide("");
        // ES_AUTOHSCROLL, no border: the scene draws the box.
        let edit = CreateWindowExW(
            0,
            edit_class.as_ptr(),
            empty.as_ptr(),
            WS_CHILD | WS_TABSTOP | 0x80,
            0,
            0,
            10,
            10,
            hwnd,
            EDIT_ID as HMENU,
            instance,
            null(),
        );
        if !edit.is_null() {
            SendMessageW(edit, EM_LIMITTEXT, 259, 0);
            set_game_cue(edit);
        }
        GFX.with(|g| {
            *g.borrow_mut() = Some(Gfx {
                gdip,
                frame: None,
                transform: (1.0, 0.0, 0.0),
                painted: None,
                edit_font: null_mut(),
                edit_font_px: 0,
                edit_rect: None,
                tracking: false,
            })
        });
        app.hwnd = hwnd;
        app.edit = edit;

        if app.center.readonly {
            app.load_games();
            app.ui.page = Some(Page::Center);
            app.open_meter();
            APP.with(|a| *a.borrow_mut() = Some(app));
            ShowWindow(hwnd, SW_SHOWNORMAL);
            UpdateWindow(hwnd);
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if navigation_key(&msg) {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            APP.with(|a| a.borrow_mut().take());
            return;
        }
        // Include our own process so opening Victus counts as leaving the game.
        let focus_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if focus_hook.is_null() {
            logf!("Foreground notification unavailable. Game focus will be checked by the workload timer.");
        }
        // As Go's main, in the same order.
        app.refresh_thermal();
        app.load_games();
        app.update_auto_timer();
        app.ensure_hotkeys("startup");
        app.refresh_display_notifications("");
        let suspend_notify = RegisterSuspendResumeNotification(hwnd as _, 0);
        if suspend_notify == 0 {
            logf!("Suspend registration failed; ordinary power broadcasts may still be delivered");
        }
        let session_registered = WTSRegisterSessionNotification(hwnd, 0) != 0;
        app.refresh();
        let mut pending = false;
        if crate::win::device::journal_present() {
            app.manual_restore();
            if crate::win::device::journal_present() {
                pending = true;
                app.state("Recovery pending. Use Wake / restore; reconnect original port if needed.");
            }
        }
        let tc = wide("TaskbarCreated");
        let taskbar = RegisterWindowMessageW(tc.as_ptr());
        TASKBAR_CREATED.with(|t| t.set(taskbar));
        // This program runs as administrator, and Windows keeps messages from the taskbar
        // (which does not) out unless they are let in (12.5.1).
        if taskbar != 0 {
            ChangeWindowMessageFilterEx(hwnd, taskbar, MSGFLT_ALLOW, null_mut());
        }
        #[cfg(feature = "fakedev")]
        {
            let fe = wide("VictusFakeEvent");
            FAKE_EVENT.with(|f| f.set(RegisterWindowMessageW(fe.as_ptr())));
        }
        tray_ready(&mut app);
        app.set_timer(TIMER_REFRESH, 2000);
        app.start_setup_checks();
        if !app.hot_ok {
            app.state("Ctrl+Alt+F9 / F12 are in use by another program. The guard tries them again each time it starts.");
        }
        let hide = auto_start && app.hot_ok && !pending;
        if !hide {
            app.read_live();
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        if hide {
            dispatch_with(hide_window);
        } else {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            UpdateWindow(hwnd);
        }
        dispatch_with(|app| {
            if !app.center.readonly {
                app.set_timer(crate::win::whatsapp::TIMER, crate::win::whatsapp::EVERY);
                app.whatsapp_tick();
            }
            if crate::win::power::on_ac() {
                app.gpu_check("at the start");
            }
            if app.saved.center.mode != crate::policy::center::Mode::Safe {
                app.hwinfo_act(HwinfoEvent::AppStart);
            }
            app.configure_standby();
            app.rest_configure();
            app.locate_tools();
            app.restore_limit();
            app.open_meter();
            app.auto_cpu_tick();
        });

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if navigation_key(&msg) {
                continue;
            }
            if msg.hwnd == edit && msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_RETURN {
                dispatch(Event::Act(Act::Btn(Btn::AddGame)));
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_ESCAPE && msg.hwnd == edit {
                dispatch(Event::Escape);
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !focus_hook.is_null() {
            UnhookWinEvent(focus_hook);
        }
        HWND_MAIN.with(|h| h.set(null_mut()));
        // Shutdown, as Go's main after its message loop.
        let app = APP.with(|a| a.borrow_mut().take());
        if let Some(mut app) = app {
            if app.tune.pending {
                app.restore_limit();
            }
            if app.active {
                let _ = std::fs::write(app.session_dir.join("release"), "release");
            }
            crate::win::sign_in::release("program closing");
            app.whatsapp.release();
            windows_sys::Win32::System::Power::SetThreadExecutionState(windows_sys::Win32::System::Power::ES_CONTINUOUS);
            if app.notify != 0 {
                UnregisterPowerSettingNotification(app.notify);
            }
        }
        if session_registered {
            WTSUnRegisterSessionNotification(hwnd);
        }
        UnregisterHotKey(hwnd, HOT_TOGGLE);
        UnregisterHotKey(hwnd, HOT_WAKE);
        if suspend_notify != 0 {
            UnregisterSuspendResumeNotification(suspend_notify);
        }
        for icon in icons {
            DestroyIcon(icon);
        }
        GFX.with(|g| {
            if let Some(g) = g.borrow_mut().take() {
                if !g.edit_font.is_null() {
                    DeleteObject(g.edit_font);
                }
            }
        });
    }
}

/// Runs `f` on the program state as an event would (queued work and dialogs follow).
fn dispatch_with(f: impl FnOnce(&mut App)) {
    let ran = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => {
            if let Some(app) = g.as_mut() {
                f(app);
            }
            true
        }
        Err(_) => false,
    });
    if ran {
        drain();
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use crate::settings::Settings;

    fn fixture() -> App {
        let mut saved = Settings { game_names: "a.exe,b.exe".into(), ..Default::default() };
        let mut custom = saved.auto_profile;
        custom.cap = 3400;
        saved.game_profiles.insert("b.exe".into(), custom);
        let mut app = App::new(saved, Default::default());
        app.load_games();
        app
    }

    #[test]
    fn switching_profiles_preserves_drafts_without_writing_settings() {
        let mut a = fixture();
        let before = a.saved.to_json();
        act(&mut a, Act::Nav(Page::Games));
        assert_eq!(a.selected_game, Some(0));
        act(&mut a, Act::Btn(Btn::EditGame));
        assert_eq!(a.profile_game.as_deref(), Some("a.exe"));
        act(&mut a, Act::Toggle(Tog::Notifications));
        let draft = a.form;
        assert_ne!(draft, a.profile_base);
        act(&mut a, Act::Pick(Drop::Game, 1));
        assert_eq!(a.profile_game.as_deref(), Some("b.exe"));
        assert_eq!(a.form.read().unwrap().cap, 3400);
        assert_eq!(a.form, a.profile_base);
        act(&mut a, Act::Nav(Page::Games));
        act(&mut a, Act::Row(List::Games, 0));
        act(&mut a, Act::Nav(Page::Profile));
        assert_eq!(a.form, draft);
        act(&mut a, Act::Btn(Btn::LoadGame));
        assert!(matches!(a.effects.pop(), Some(Effect::Ask(_, _, _, Then::Profile(Btn::LoadGame, _, _)))));
        act(&mut a, Act::Btn(Btn::SaveGlobal));
        assert!(matches!(a.effects.pop(), Some(Effect::Ask(_, _, _, Then::Profile(Btn::SaveGlobal, _, _)))));
        act(&mut a, Act::Btn(Btn::LoadGlobal));
        assert_eq!(a.profile_game, None);
        act(&mut a, Act::Btn(Btn::SaveGame));
        assert!(matches!(a.effects.pop(), Some(Effect::Ask(_, _, _, Then::Profile(Btn::SaveGame, _, _)))));
        assert_eq!(before, a.saved.to_json());
    }

    #[test]
    fn monitor_tabs_work_from_outside_the_monitor_and_cancel_popups() {
        use crate::policy::center::Action;
        let mut a = fixture();
        for (i, tab) in [Action::Overview, Action::Device, Action::Analysis, Action::Diagnostics].into_iter().enumerate() {
            a.ui.page = Some(Page::Profile);
            a.ui.open = Some(Drop::Game);
            act(&mut a, Act::Btn(Btn::Center(tab)));
            assert_eq!(a.ui.page(), Page::Center);
            assert_eq!(a.center.tab, i as u8);
            assert_eq!(a.ui.open, None);
        }
    }
}
