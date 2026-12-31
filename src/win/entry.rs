//! The program's start (Go's main): the data folder and log, the recovery worker, elevation,
//! Emergency Restore, the single instance, then the window.

use crate::logf;
use crate::policy::cpu_topology::{classify_cores, CoreTypes};
use crate::policy::hwinfo_check::APP_VERSION;
use crate::settings::Settings;
use crate::win::app::{App, TITLE};
use crate::win::sys::{last_error, wide, Handle};
use crate::win::{device, power, sys, window};
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, SetForegroundWindow, ShowWindow, MB_ICONINFORMATION, MB_ICONWARNING, SW_RESTORE, SW_SHOWNORMAL};

fn alert(text: &str, flags: u32) {
    let (t, c) = (wide(&super::language::display(text)), wide(TITLE));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), super::language::flags(flags)) };
}

pub fn main() {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let root = local.join("VictusPointerGuardV11");
    if let Err(e) = std::fs::create_dir_all(&root) {
        alert(&sys::io_text(&e), MB_ICONWARNING);
        return;
    }
    device::set_root(root.clone());
    sys::set_log(root.join("events.log"));
    let args: Vec<String> = std::env::args().collect();
    crate::win::omen::worker_entry(&args);
    let auto_start = args.len() == 2 && args[1] == "--startup";
    if args.len() == 4 && args[1] == "--sleep-guard" {
        super::guard_process::serve(&args[2], &args[3]);
        return;
    }
    if args.len() == 4 && args[1] == "--tool" {
        super::hwinfo::tool_worker(&args[2], &args[3]);
        return;
    }
    if args.len() == 6 && args[1] == "--limit" {
        std::process::exit(!super::limiter::worker(&args[2], &args[3], &args[4], &args[5]) as i32);
    }
    if args.len() == 5 && args[1] == "--worker" {
        if super::guard_process::privileged() {
            if let Some(path) = super::guard_process::cycle(&args[2], &args[3], &args[4]) {
                if let Some(name) = path.to_str() {
                    device::worker(name, &args[3], &args[4]);
                }
            } else {
                logf!("Invalid or expired guard request rejected");
            }
        }
        return;
    }
    if args.len() == 2 && args[1] == "--monitor" {
        let mut saved = Settings::load(std::fs::read_to_string(root.join("settings.json")).ok().as_deref());
        saved.center = Default::default();
        let mut app = App::new(saved, CoreTypes::default());
        app.center.readonly = true;
        app.load_reports();
        app.load_setup();
        window::run(app, false);
        return;
    }
    let safe = args.len() == 2 && args[1] == "--safe";
    let restore = args.len() == 2 && args[1] == "--restore";
    if restore && unsafe { IsUserAnAdmin() } == 0 {
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                alert(&sys::io_text(&e), MB_ICONWARNING);
                return;
            }
        };
        let pass = "--restore";
        let (verb, file, params) = (wide("runas"), sys::wide_path(&exe), wide(pass));
        let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
        if (r as isize) <= 32 {
            alert("Administrator permission required for temporary device control.", MB_ICONWARNING);
        }
        return;
    }
    if restore {
        let r = device::worker_mutex().and_then(|lock| {
            let r = device::recover_pending();
            crate::win::display_off::restore("emergency restore");
            crate::win::sign_in::release("emergency restore");
            drop(lock);
            r
        });
        match r {
            Err(e) => alert(&format!("Recovery: {e}. Use Ctrl+Alt+F12 if running, or restart Windows."), MB_ICONWARNING),
            Ok(()) => alert("Recovery complete; no pending device.", MB_ICONINFORMATION),
        }
        return;
    }
    let name = wide("Local\\VictusPointerGuardV11");
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let e = last_error();
    let Some(_instance) = Handle::new(h) else {
        alert("Instance lock failed", MB_ICONWARNING);
        return;
    };
    if e == ERROR_ALREADY_EXISTS {
        if !auto_start {
            let class = wide(window::CLASS);
            let other = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
            if !other.is_null() {
                unsafe {
                    ShowWindow(other, SW_RESTORE);
                    SetForegroundWindow(other);
                }
            } else {
                alert("Victus Control Center is already running; open it from the notification area.", MB_ICONWARNING);
            }
        }
        return;
    }
    // A display timeout left set by a guard that did not end normally (12.0.3). Only here, with
    // the instance lock held: a running instance may be guarding with it.
    crate::win::display_off::restore("left by an earlier run");
    crate::win::display_off::repair();
    crate::win::sign_in::release("left by an earlier run");
    let saved = Settings::load(std::fs::read_to_string(root.join("settings.json")).ok().as_deref());
    let types = match power::read_cpu_sets() {
        Ok(entries) => classify_cores(&entries),
        Err(e) => CoreTypes { note: e, ..Default::default() },
    };
    logf!("Processor: {}", types.describe());
    let mut app = App::new(saved, types);
    if safe {
        app.saved.center.mode = crate::policy::center::Mode::Safe;
        app.ui.page = Some(crate::ui::Page::Center);
    }
    app.load_auto_session();
    app.load_reports();
    app.load_setup();
    logf!("Victus Pointer Guard {APP_VERSION} started");
    window::run(app, auto_start);
}
