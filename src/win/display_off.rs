//! Turning the display off through Windows' display timeout on Modern Standby PCs, without
//! stopping your work (12.0.3, 12.0.4); the reasons are in `policy::display_timeout`. The
//! settings of the active plan are saved to display-timeout.json, changed while a guard has
//! the display off, and written back when the guard ends, by the recovery worker, or at the
//! next start after a crash. 12.0.7: with only the shortcut waking the screen, its
//! brightness is saved there too and set to 0 while it is off.

use crate::logf;
use crate::policy::display_timeout::{
    display_request_processes, guid_text, parse_guid, process_overrides, restorable, Brightness, Saved, SleepTimeouts, DEFAULT_AC, DEFAULT_BRIGHTNESS, DEFAULT_DC, DEFAULT_SLEEP_AC, DEFAULT_SLEEP_DC, DEFAULT_UNATTENDED,
    IDLE_OFF_SECONDS,
};
use crate::win::device::root;
use crate::win::power::{active_scheme, guid, guid_eq};
use crate::win::sys::{errno, system32};
use std::path::PathBuf;
use windows_sys::core::GUID;
use windows_sys::Win32::System::Power::{PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex};

/// Display subgroup, and its "Turn off display after" setting (seconds, 0 = never).
const SUB_VIDEO: GUID = guid(0x7516b95f, 0xf776, 0x4464, [0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99]);
const VIDEOIDLE: GUID = guid(0x3c0bc021, 0xc8a8, 0x4e07, [0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e]);
/// "Display brightness" (percent): how Microsoft asks programs to change the brightness.
const VIDEONORMALLEVEL: GUID = guid(0xaded5e82, 0xb909, 0x4619, [0x99, 0x49, 0xf5, 0xd7, 0x1d, 0xac, 0x0b, 0xcb]);
/// Sleep subgroup: "Sleep after" and "System unattended sleep timeout" (seconds, 0 = never).
const SUB_SLEEP: GUID = guid(0x238c9fa8, 0x0aad, 0x41ed, [0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20]);
const STANDBYIDLE: GUID = guid(0x29f6c1db, 0x86da, 0x48c5, [0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda]);
const UNATTENDSLEEP: GUID = guid(0x7bc4a2f9, 0xd8fc, 0x4469, [0xb0, 0x7b, 0x33, 0xeb, 0x78, 0x5a, 0xac, 0xa0]);

fn file() -> PathBuf {
    root().join("display-timeout.json")
}

/// Whether this PC uses Modern Standby (S0 low power idle), where turning the display off
/// directly puts it to sleep.
#[cfg(not(feature = "fakedev"))]
pub fn modern_standby() -> bool {
    use windows_sys::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
    unsafe {
        let mut caps: SYSTEM_POWER_CAPABILITIES = std::mem::zeroed();
        GetPwrCapabilities(&mut caps) != 0 && caps.AoAc != 0
    }
}

/// Test build: Modern Standby when C:\fakedev\aoac.txt exists.
#[cfg(feature = "fakedev")]
pub fn modern_standby() -> bool {
    std::path::Path::new(r"C:\fakedev\aoac.txt").exists()
}

fn text(g: &GUID) -> String {
    guid_text(g.data1, g.data2, g.data3, g.data4)
}

fn read(scheme: &GUID, sub: &GUID, setting: &GUID, dc: bool) -> Result<u32, String> {
    let mut v = 0u32;
    let r = unsafe {
        if dc {
            PowerReadDCValueIndex(std::ptr::null_mut(), scheme, sub, setting, &mut v)
        } else {
            PowerReadACValueIndex(std::ptr::null_mut(), scheme, sub, setting, &mut v)
        }
    };
    if r == 0 {
        Ok(v)
    } else {
        Err(errno(r))
    }
}

fn write(scheme: &GUID, sub: &GUID, setting: &GUID, ac: u32, dc: u32) -> Result<(), String> {
    for (dc_value, v) in [(false, ac), (true, dc)] {
        let r = unsafe {
            if dc_value {
                PowerWriteDCValueIndex(std::ptr::null_mut(), scheme, sub, setting, v)
            } else {
                PowerWriteACValueIndex(std::ptr::null_mut(), scheme, sub, setting, v)
            }
        };
        if r != 0 {
            return Err(errno(r));
        }
    }
    Ok(())
}

/// Applies the changed settings when `scheme` is the active plan.
fn apply(scheme: &GUID) -> Result<(), String> {
    if active_scheme().is_ok_and(|a| guid_eq(&a, scheme)) {
        let r = unsafe { PowerSetActiveScheme(std::ptr::null_mut(), scheme) };
        if r != 0 {
            return Err(format!("apply the power plan: {}", errno(r)));
        }
    }
    Ok(())
}

/// Writes the guard's values: the 1 s display timeout, and with `awake` sleep never.
fn set_guard(scheme: &GUID, awake: bool) -> Result<(), String> {
    write(scheme, &SUB_VIDEO, &VIDEOIDLE, IDLE_OFF_SECONDS, IDLE_OFF_SECONDS).map_err(|e| format!("write the display timeout: {e}"))?;
    if awake {
        write(scheme, &SUB_SLEEP, &STANDBYIDLE, 0, 0).map_err(|e| format!("write the sleep timeout: {e}"))?;
        write(scheme, &SUB_SLEEP, &UNATTENDSLEEP, 0, 0).map_err(|e| format!("write the unattended sleep timeout: {e}"))?;
    }
    apply(scheme)
}

fn load() -> Option<Result<Saved, String>> {
    let s = std::fs::read_to_string(file()).ok()?;
    Some(serde_json::from_str::<Saved>(&s).map_err(|e| e.to_string()))
}

fn save(s: &Saved) -> Result<(), String> {
    let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
    crate::store::write_atomic(&file(), json.as_bytes()).map_err(|e| format!("save the display settings: {}", crate::win::sys::io_text(&e)))
}

fn scheme_of(s: &Saved) -> Option<GUID> {
    parse_guid(&s.scheme).map(|(a, b, c, d)| guid(a, b, c, d))
}

/// Saves the display timeout of the active plan (a leftover is written back first) and sets it
/// to IDLE_OFF_SECONDS; with `keep_awake`, also saves "Sleep after" and the unattended sleep
/// timeout and sets them to never, so the PC keeps working with the display off. Returns what
/// to log.
pub fn begin(keep_awake: bool) -> Result<String, String> {
    restore("left by an earlier guard");
    let scheme = active_scheme()?;
    let video = |dc| read(&scheme, &SUB_VIDEO, &VIDEOIDLE, dc).map_err(|e| format!("read the display timeout: {e}"));
    let (ac, dc) = (video(false)?, video(true)?);
    let sleep = if keep_awake {
        let get = |setting: &GUID, dc| read(&scheme, &SUB_SLEEP, setting, dc).map_err(|e| format!("read the sleep settings: {e}"));
        Some(SleepTimeouts { ac: get(&STANDBYIDLE, false)?, dc: get(&STANDBYIDLE, true)?, unattended_ac: get(&UNATTENDSLEEP, false)?, unattended_dc: get(&UNATTENDSLEEP, true)? })
    } else {
        None
    };
    let saved = Saved { scheme: text(&scheme), ac: restorable(ac, DEFAULT_AC), dc: restorable(dc, DEFAULT_DC), sleep, overrides: Vec::new(), brightness: None };
    save(&saved)?;
    if let Err(e) = set_guard(&scheme, keep_awake) {
        restore("could not be set");
        return Err(e);
    }
    let was = |v: u32| if v == 0 { "never".to_string() } else { format!("{v} s") };
    let mut note = format!("display timeout {IDLE_OFF_SECONDS} s while the guard is on (was {} on AC, {} on battery)", was(saved.ac), was(saved.dc));
    if let Some(s) = sleep {
        note.push_str(&format!(
            "; sleep never while the guard is on, so your work goes on (sleep after was {} on AC, {} on battery; unattended sleep {} on AC, {} on battery)",
            was(s.ac),
            was(s.dc),
            was(s.unattended_ac),
            was(s.unattended_dc)
        ));
    }
    Ok(note)
}

/// Windows lights the screen by itself for a key press, before any program sees the key, and
/// for some devices and the charger. While the screen is off, its brightness is 0 (saved
/// first), so such a moment shows nothing; the key lock covers it in black too. Returns what to
/// log.
pub fn dim() -> String {
    let mut saved = match load() {
        Some(Ok(s)) => s,
        _ => return "Brightness left as it is: no display settings are saved for this guard".into(),
    };
    if saved.brightness.is_some() {
        return "Brightness already 0 for this guard".into();
    }
    let Some(scheme) = scheme_of(&saved) else { return "Brightness left as it is: the saved plan is not a GUID".into() };
    let level = |dc| read(&scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, dc);
    let (ac, dc) = match (level(false), level(true)) {
        (Ok(ac), Ok(dc)) => (ac, dc),
        (Err(e), _) | (_, Err(e)) => return format!("Brightness left as it is: it could not be read ({e})"),
    };
    saved.brightness = Some(Brightness { ac, dc });
    if let Err(e) = save(&saved) {
        return format!("Brightness left as it is: {e}");
    }
    match write(&scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, 0, 0).and_then(|()| apply(&scheme)) {
        Ok(()) => format!("Brightness 0 while the screen is off (was {ac}% on AC, {dc}% on battery), so a moment Windows lights it shows nothing"),
        Err(e) => {
            restore_values("brightness could not be set");
            format!("Brightness could not be set to 0: {e}")
        }
    }
}

/// Writes back the saved display timeout, sleep timeouts and brightness (no overrides).
fn write_back(s: &Saved, scheme: &GUID) -> Result<(), String> {
    let mut result = write(scheme, &SUB_VIDEO, &VIDEOIDLE, s.ac, s.dc).map_err(|e| format!("write the display timeout: {e}"));
    if let (Ok(()), Some(t)) = (&result, s.sleep) {
        result = write(scheme, &SUB_SLEEP, &STANDBYIDLE, t.ac, t.dc).and_then(|()| write(scheme, &SUB_SLEEP, &UNATTENDSLEEP, t.unattended_ac, t.unattended_dc)).map_err(|e| format!("write the sleep settings: {e}"));
    }
    if let (Ok(()), Some(b)) = (&result, s.brightness) {
        result = write(scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, b.ac, b.dc).map_err(|e| format!("write the brightness: {e}"));
    }
    result.and_then(|()| apply(scheme))
}

/// The quick half of restore, for the moment the screen comes on for you: the brightness and
/// the timeouts go back at once, the file stays until restore (which removes the overrides,
/// one powercfg run each, and writes the values again).
pub fn restore_values(reason: &str) {
    if let Some(Ok(s)) = load() {
        if let Some(scheme) = scheme_of(&s) {
            if let Err(e) = write_back(&s, &scheme) {
                logf!("Display settings could not be put back yet ({reason}): {e}");
            }
        }
    }
}

/// Sets the guard's values again on the saved plan (something may have changed them).
pub fn reassert() {
    if let Some(Ok(s)) = load() {
        if let Some(scheme) = scheme_of(&s) {
            if let Err(e) = set_guard(&scheme, s.sleep.is_some()) {
                logf!("Display timeout could not be set again: {e}");
            }
        }
    }
}

fn powercfg(args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(system32("powercfg.exe")).args(args).creation_flags(0x0800_0000).stdin(std::process::Stdio::null()).output().map_err(|e| crate::win::sys::io_text(&e))?;
    if !out.status.success() {
        return Err(format!("exit status {}", out.status.code().unwrap_or(-1)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A program that keeps the screen on (a game, a video) holds a display request, and the 1 s
/// timeout does not apply. Windows is asked to ignore the display requests of each such
/// program while the guard is on (`powercfg /requestsoverride PROCESS name DISPLAY`); the names
/// are saved first, and the overrides removed by restore. Overrides you set yourself are left
/// alone. Returns what to log.
pub fn hold_display_requests() -> String {
    let Some(Ok(mut saved)) = load() else { return "nothing saved, so no display requests were overridden".into() };
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let requests = match powercfg(&["/requests"]) {
        Ok(out) => out,
        Err(e) => return format!("powercfg /requests failed: {e}"),
    };
    let holders = display_request_processes(&requests, &own);
    if holders.is_empty() {
        return "no program holds a display request (input, or a driver, keeps the screen on)".into();
    }
    let existing = powercfg(&["/requestsoverride"]).map(|o| process_overrides(&o)).unwrap_or_default();
    let new: Vec<String> = holders.iter().filter(|h| !existing.iter().chain(saved.overrides.iter()).any(|e| e.eq_ignore_ascii_case(h))).cloned().collect();
    if new.is_empty() {
        return format!("display requests from {} are already overridden", holders.join(", "));
    }
    saved.overrides.extend(new.iter().cloned());
    if let Err(e) = save(&saved) {
        return format!("not overriding display requests from {}: {e}", new.join(", "));
    }
    let mut done = Vec::new();
    for name in &new {
        match powercfg(&["/requestsoverride", "PROCESS", name, "DISPLAY"]) {
            Ok(_) => done.push(name.clone()),
            Err(e) => logf!("Display requests from {name} could not be overridden: {e}"),
        }
    }
    format!("Windows now ignores display requests from {} while the guard is on", if done.is_empty() { "no program".to_string() } else { done.join(", ") })
}

/// Writes the saved settings back and removes the guard's request overrides, if any.
pub fn restore(reason: &str) {
    let Some(saved) = load() else { return };
    let path = file();
    let s = match saved {
        Ok(s) => s,
        Err(e) => {
            logf!("Display settings not restored ({reason}): display-timeout.json is unreadable ({e})");
            let _ = std::fs::remove_file(&path);
            repair();
            return;
        }
    };
    // The display timeout and sleep first (12.0.6): a screen woken for you stays on only once
    // the 1-second timeout is gone, and these are quick. Then the overrides, one powercfg run
    // each, which do not depend on the plan.
    let values = scheme_of(&s).map(|scheme| write_back(&s, &scheme));
    let mut kept = Vec::new();
    for name in &s.overrides {
        if let Err(e) = powercfg(&["/requestsoverride", "PROCESS", name]) {
            logf!("Display request override for {name} could not be removed ({reason}): {e}");
            kept.push(name.clone());
        }
    }
    let Some(values) = values else {
        logf!("Display settings not restored ({reason}): the saved plan '{}' is not a GUID", s.scheme);
        let _ = std::fs::remove_file(&path);
        repair();
        return;
    };
    match values {
        Ok(()) if kept.is_empty() => {
            let _ = std::fs::remove_file(&path);
            let sleep = s.sleep.map(|t| format!("; sleep after {} s on AC, {} s on battery, unattended sleep {} s on AC, {} s on battery", t.ac, t.dc, t.unattended_ac, t.unattended_dc)).unwrap_or_default();
            let overrides = if s.overrides.is_empty() { String::new() } else { format!("; display request overrides removed for {}", s.overrides.join(", ")) };
            let brightness = s.brightness.map(|b| format!("; brightness {}% on AC, {}% on battery", b.ac, b.dc)).unwrap_or_default();
            logf!("Display settings restored ({reason}): display timeout {} s on AC, {} s on battery (0 = never){sleep}{brightness}{overrides}", s.ac, s.dc);
        }
        Ok(()) => {
            // Only the overrides that could not be removed stay listed, to try again later.
            let _ = save(&Saved { overrides: kept, ..s });
        }
        Err(e) => logf!("Display settings could not be restored ({reason}): {e}; trying again later"),
    }
}

/// With nothing saved, a display timeout of exactly IDLE_OFF_SECONDS on the active plan can
/// only be a guard's leftover (the saved file was lost): Windows' defaults are written, for
/// sleep too when it was left at never.
pub fn repair() {
    if file().exists() {
        return;
    }
    let Ok(scheme) = active_scheme() else { return };
    let (Ok(ac), Ok(dc)) = (read(&scheme, &SUB_VIDEO, &VIDEOIDLE, false), read(&scheme, &SUB_VIDEO, &VIDEOIDLE, true)) else { return };
    if ac != IDLE_OFF_SECONDS && dc != IDLE_OFF_SECONDS {
        return;
    }
    let (ac, dc) = (restorable(ac, DEFAULT_AC), restorable(dc, DEFAULT_DC));
    let mut result = write(&scheme, &SUB_VIDEO, &VIDEOIDLE, ac, dc);
    let sleep_never = read(&scheme, &SUB_SLEEP, &STANDBYIDLE, false) == Ok(0) && read(&scheme, &SUB_SLEEP, &STANDBYIDLE, true) == Ok(0);
    if result.is_ok() && sleep_never {
        result = write(&scheme, &SUB_SLEEP, &STANDBYIDLE, DEFAULT_SLEEP_AC, DEFAULT_SLEEP_DC).and_then(|()| write(&scheme, &SUB_SLEEP, &UNATTENDSLEEP, DEFAULT_UNATTENDED, DEFAULT_UNATTENDED));
    }
    // A brightness of 0 on AC and on battery beside it is the guard's too (12.0.7).
    let dark = read(&scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, false) == Ok(0) && read(&scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, true) == Ok(0);
    if result.is_ok() && dark {
        result = write(&scheme, &SUB_VIDEO, &VIDEONORMALLEVEL, DEFAULT_BRIGHTNESS, DEFAULT_BRIGHTNESS);
    }
    match result.and_then(|()| apply(&scheme)) {
        Ok(()) => logf!(
            "Display timeout of {IDLE_OFF_SECONDS} s left by a guard; set to {ac} s on AC, {dc} s on battery{}{}",
            if sleep_never { format!("; sleep after set to {DEFAULT_SLEEP_AC} s on AC, {DEFAULT_SLEEP_DC} s on battery") } else { String::new() },
            if dark { format!("; brightness set to {DEFAULT_BRIGHTNESS}%") } else { String::new() }
        ),
        Err(e) => logf!("Display timeout of {IDLE_OFF_SECONDS} s left by a guard could not be reset: {e}"),
    }
}

/// A one-pixel software pointer move there and back. Since Windows 8, SC_MONITORPOWER -1
/// often leaves the screen dark; input turns it on. Software input passes the key lock.
pub fn nudge() -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};
    let step = |dy: i32| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } } };
    let moves = [step(1), step(-1)];
    let sent = unsafe { SendInput(moves.len() as u32, moves.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    if sent == moves.len() as u32 {
        Ok(())
    } else {
        Err(crate::win::sys::last_error_text())
    }
}
