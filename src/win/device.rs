//! The USB mouse guard on the device level (device.go). External USB mice are disabled only
//! temporarily (no driver is deleted, nothing is disabled persistently): every exact device ID
//! is written to the recovery journal (pending.json) before the device is changed, and a
//! separate worker process restores the mice when the guard ends, when this program stops or
//! when anything goes wrong.

use crate::logf;
use crate::policy::display_guard::{armed_mice_plan, journaled_id, MAX_DISABLE_FAILURES, REDISABLE_WINDOW};
use crate::policy::guard_health::{record_resolved, DevState};
use crate::policy::protected::{auto_arm_allowed, stale_heartbeat_elapsed};
use crate::policy::selection::{external_evidence, mouse_ids, mouse_usage, physical_usb, targets, touch_marker, Device, CM_DRP_CAPABILITIES, CM_DRP_DEVICEDESC, CM_DRP_FRIENDLYNAME, CM_DRP_REMOVAL_POLICY, DN_STARTED};
use crate::policy::Ms;
use crate::store::write_atomic;
use crate::win::sys::{errno, go_list, go_quoted_list, io_text, last_error, mono_ms, now_ms, system32, wide, Handle};
use cm::CR_SUCCESS;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};

pub const PROBLEM_DISABLED: u32 = 22;
const WORKER_LOCK: &str = "Local\\VictusPointerGuardV11Worker";

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Sets the data folder (%LOCALAPPDATA%\VictusPointerGuardV11) once at startup.
pub fn set_root(p: PathBuf) {
    let _ = ROOT.set(p);
}

pub fn root() -> &'static Path {
    ROOT.get().map(|p| p.as_path()).unwrap_or(Path::new("."))
}

pub fn journal() -> PathBuf {
    root().join("pending.json")
}

/// The recovery journal: the exact IDs this guard disabled, and its session folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    #[serde(rename = "IDs")]
    pub ids: Vec<String>,
    #[serde(rename = "Session")]
    pub session: String,
}

#[derive(Debug)]
pub enum RecordError {
    Missing,
    Other(String),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::Missing => f.write_str("The system cannot find the file specified."),
            RecordError::Other(s) => f.write_str(s),
        }
    }
}

fn device_id(d: u32) -> Result<String, String> {
    cm::id(d).map_err(|r| format!("CM_Get_Device_IDW 0x{r:X}"))
}

fn locate(id: &str) -> Result<u32, String> {
    cm::locate(id).map_err(|r| format!("CM_Locate_DevNodeW 0x{r:X}"))
}

fn dev_status(d: u32) -> Result<(u32, u32), String> {
    cm::status(d).map_err(|r| format!("CM_Get_DevNode_Status 0x{r:X}"))
}

fn prop(d: u32, property: u32) -> Result<(Vec<u8>, u32), String> {
    cm::property(d, property).map_err(|r| format!("property {property}: 0x{r:X}"))
}

fn utf16_units(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

fn multi_ids(d: u32, property: u32) -> Vec<String> {
    let Ok((b, t)) = prop(d, property) else { return Vec::new() };
    if t != 7 || b.len() % 2 != 0 {
        return Vec::new();
    }
    utf16_units(&b).split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

fn compatible_ids(d: u32) -> Vec<String> {
    mouse_ids(|p| multi_ids(d, p))
}

fn text_prop(d: u32, property: u32) -> String {
    match prop(d, property) {
        Ok((b, 1)) if b.len() % 2 == 0 => crate::win::sys::from_wide(&utf16_units(&b)),
        _ => String::new(),
    }
}

fn dword_prop(d: u32, property: u32) -> Result<u32, String> {
    let (b, t) = prop(d, property)?;
    if t != 4 || b.len() != 4 {
        return Err(format!("unexpected DWORD type/size {t}/{}", b.len()));
    }
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn nil_or<T>(r: &Result<T, String>) -> String {
    match r {
        Ok(_) => "<nil>".into(),
        Err(e) => e.clone(),
    }
}

/// Whether a mouse-class device is an external USB mouse, and why (for the log).
fn mouse_decision(mut d: u32, id: &str) -> (bool, String) {
    let ids = compatible_ids(d);
    if !id.to_uppercase().starts_with(r"HID\VID_") {
        return (false, "not a HID VID device".into());
    }
    if !mouse_usage(&ids) {
        return (false, format!("no confirmed mouse usage or digitizer; IDs={}", go_quoted_list(&ids)));
    }
    for _ in 0..16 {
        if touch_marker(&text_prop(d, CM_DRP_DEVICEDESC)) || touch_marker(&text_prop(d, CM_DRP_FRIENDLYNAME)) {
            return (false, "touchpad name on device/ancestor".into());
        }
        let (parent, r) = match cm::parent(d) {
            Ok(p) => (p, CR_SUCCESS),
            Err(r) => (d, r),
        };
        if r != CR_SUCCESS || parent == d {
            return (false, format!("USB ancestor not found (CM_Get_Parent 0x{r:X})"));
        }
        let p = match device_id(parent) {
            Ok(p) => p,
            Err(e) => return (false, e),
        };
        if physical_usb(&p) {
            if touch_marker(&text_prop(parent, CM_DRP_DEVICEDESC)) || touch_marker(&text_prop(parent, CM_DRP_FRIENDLYNAME)) {
                return (false, "touchpad name on USB parent".into());
            }
            let caps = dword_prop(parent, CM_DRP_CAPABILITIES);
            let policy = dword_prop(parent, CM_DRP_REMOVAL_POLICY);
            let reason = format!(
                "USB parent {p}; caps=0x{:X} ({}); removal policy={} ({})",
                caps.as_ref().copied().unwrap_or(0),
                nil_or(&caps),
                policy.as_ref().copied().unwrap_or(0),
                nil_or(&policy)
            );
            return (external_evidence(caps.unwrap_or(0), policy.unwrap_or(0)), reason);
        }
        d = parent;
    }
    (false, "USB ancestor search limit".into())
}

fn usb_mouse(d: u32, id: &str) -> bool {
    mouse_decision(d, id).0
}

/// Whether a present device is an external USB mouse, the kind the guard switches off; None
/// when it is not present (switched off or unplugged).
pub fn external_usb_mouse(id: &str) -> Option<bool> {
    let d = locate(id).ok()?;
    Some(usb_mouse(d, id))
}

/// Whether a present keyboard or mouse is connected over USB (12.0.2): the device itself, or
/// for a HID device the nearest ancestor that is not HID, is a USB device. Bluetooth (BTHENUM),
/// the touchpad (I2C, ACPI) and the laptop keyboard (PS/2, ACPI) are not. None when it is not
/// present.
pub fn on_usb(id: &str) -> Option<bool> {
    let mut d = cm::locate(id).ok()?;
    let mut cur = id.to_string();
    for _ in 0..8 {
        if !cur.to_uppercase().starts_with("HID\\") {
            return Some(cur.to_uppercase().starts_with("USB\\"));
        }
        let p = cm::parent(d).ok()?;
        if p == d {
            return Some(false);
        }
        d = p;
        cur = cm::id(d).ok()?;
    }
    Some(false)
}

/// Whether a device is not connected at all (no device node). The guard's disable does not
/// outlast that: the device starts normally when it is connected again, in any port.
fn absent(id: &str) -> bool {
    matches!(cm::locate(id), Err(r) if r == cm::CR_NO_SUCH_DEVNODE)
}

pub fn enumerate() -> Result<Vec<Device>, String> {
    enumerate_mode(false)
}

/// The external USB mice present now, sorted by ID. `diagnostic` logs every mouse-class
/// candidate with the reason it was accepted or rejected.
pub fn enumerate_mode(diagnostic: bool) -> Result<Vec<Device>, String> {
    let mut ds = Vec::new();
    for dev in cm::mouse_class()? {
        let Ok(id) = device_id(dev) else { continue };
        let (eligible, reason) = mouse_decision(dev, &id);
        if diagnostic {
            logf!("Mouse class candidate {id} | HID IDs {} | accepted {eligible} | {reason}", go_list(&compatible_ids(dev)));
        }
        if !eligible {
            continue;
        }
        if let Ok((s, p)) = dev_status(dev) {
            ds.push(Device { id, flags: s, problem: p });
        }
    }
    ds.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(ds)
}

pub fn write_record(r: &Record) -> Result<(), String> {
    let b = serde_json::to_vec(r).map_err(|e| e.to_string())?;
    write_atomic(&journal(), &b).map_err(|e| io_text(&e))
}

pub fn read_record() -> Result<Record, RecordError> {
    let b = match std::fs::read(journal()) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(RecordError::Missing),
        Err(e) => return Err(RecordError::Other(io_text(&e))),
    };
    let r: Record = serde_json::from_slice(&b).map_err(|e| RecordError::Other(e.to_string()))?;
    if r.ids.is_empty() || r.ids.len() > 8 || r.session.is_empty() {
        return Err(RecordError::Other("invalid recovery journal".into()));
    }
    if r.ids.iter().any(|id| !id.to_uppercase().starts_with(r"HID\VID_")) {
        return Err(RecordError::Other("invalid recovery ID".into()));
    }
    Ok(r)
}

/// Whether a journal file exists (any state, readable or not), like Go's
/// `!os.IsNotExist(os.Stat(journal()))`.
pub fn journal_present() -> bool {
    !matches!(std::fs::metadata(journal()), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The worker lock: only one process restores or disables mice at a time.
pub fn worker_mutex() -> Result<Handle, String> {
    let name = wide(WORKER_LOCK);
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let e = last_error();
    let Some(h) = Handle::new(h) else { return Err(errno(e)) };
    if e == ERROR_ALREADY_EXISTS {
        return Err("another recovery worker is running".into());
    }
    Ok(h)
}

fn status_file(dir: &Path, s: &str) -> Result<(), String> {
    let r = write_atomic(&dir.join("status"), s.as_bytes()).map_err(|e| io_text(&e));
    if let Err(e) = &r {
        logf!("status write: {e}");
    }
    logf!("{s}");
    r
}

fn current(id: &str) -> Result<(u32, u32, u32), String> {
    let d = locate(id)?;
    let (s, p) = dev_status(d)?;
    Ok((d, s, p))
}

/// pnputil /enable-device <id>, hidden, ended after 10 seconds.
fn pnputil_enable(id: &str) {
    use std::os::windows::process::CommandExt;
    let child = std::process::Command::new(system32("pnputil.exe"))
        .args(["/enable-device", id])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let child = match child {
        Ok(c) => c,
        Err(e) => {
            logf!("PnPUtil enable exact ID: {} ", io_text(&e));
            return;
        }
    };
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            let err = if out.status.success() { "<nil>".to_string() } else { format!("exit status {}", out.status.code().unwrap_or(-1)) };
            logf!("PnPUtil enable exact ID: {err} {text}");
        }
        Ok(Err(e)) => logf!("PnPUtil enable exact ID: {} ", io_text(&e)),
        Err(_) => {
            unsafe {
                if let Some(h) = Handle::new(OpenProcess(PROCESS_TERMINATE, 0, pid)) {
                    TerminateProcess(h.0, 1);
                }
            }
            logf!("PnPUtil enable exact ID: context deadline exceeded ");
        }
    }
}

/// Enables one disabled mouse and waits until it works (about 8 seconds, with pnputil as a
/// fallback once).
fn restore_one(id: &str) -> Result<(), String> {
    let mut last = String::new();
    let mut fallback = false;
    let mut away = 0;
    for i in 0..22 {
        // 12.0.2: a mouse that is not connected (unplugged, moved to another port) keeps
        // nothing of the disable; three looks about a second apart make sure it is not just
        // being detected again.
        if absent(id) {
            away += 1;
            if away >= 3 {
                logf!("{id}: not connected; nothing to restore (it starts normally when connected again)");
                return Ok(());
            }
        } else {
            away = 0;
        }
        match current(id) {
            Ok((d, s, p)) => {
                if s & DN_STARTED != 0 && p == 0 {
                    return Ok(());
                }
                if p == PROBLEM_DISABLED {
                    let cr = cm::enable(d);
                    last = format!("CM_Enable_DevNode 0x{cr:X}");
                    if i >= 4 && !fallback {
                        fallback = true;
                        pnputil_enable(id);
                    }
                } else {
                    last = format!("device not started, problem {p}");
                }
            }
            Err(e) => last = e,
        }
        std::thread::sleep(Duration::from_millis(350));
    }
    Err(last)
}

/// Restores every mouse in the record; errors are joined line by line like errors.Join.
pub fn restore(r: &Record) -> Result<(), String> {
    let errs: Vec<String> = r.ids.iter().filter_map(|id| restore_one(id).err().map(|e| format!("{id}: {e}"))).collect();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("\n"))
    }
}

/// quickRecover clears a leftover recovery record in one quick pass, without retries or
/// pnputil, so it can run before a guard starts (even inside the two seconds Windows grants
/// before sleeping) and after every device change. A listed mouse that is present but still
/// disabled by this program is enabled once. The record is removed only when every listed
/// mouse is working or not connected at all (record_resolved); it returns true when no record
/// remains.
/// Callers make sure no guard is active; the worker lock guards against a running worker.
pub fn quick_recover(reason: &str) -> bool {
    let r = match read_record() {
        Err(RecordError::Missing) => return true,
        Err(_) => return false,
        Ok(r) => r,
    };
    let Ok(_lock) = worker_mutex() else { return false };
    let states: Vec<DevState> = r
        .ids
        .iter()
        .map(|id| {
            let mut cur = current(id);
            if let Ok((d, _, p)) = cur {
                if p == PROBLEM_DISABLED {
                    cm::enable(d);
                    cur = current(id);
                }
            }
            match cur {
                Ok((_, s, p)) => DevState { present: true, started: s & DN_STARTED != 0, problem: p },
                Err(_) => DevState { present: !absent(id), started: false, problem: 0 },
            }
        })
        .collect();
    if !record_resolved(&states) {
        return false;
    }
    if let Err(e) = std::fs::remove_file(journal()) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return false;
        }
    }
    logf!("Leftover recovery record cleared ({reason}): every listed mouse is back and working, or no longer connected");
    true
}

/// Restores the mice in the journal and removes it (no journal: nothing to do).
pub fn recover_pending() -> Result<(), String> {
    let r = match read_record() {
        Err(RecordError::Missing) => return Ok(()),
        Err(e) => return Err(e.to_string()),
        Ok(r) => r,
    };
    restore(&r)?;
    std::fs::remove_file(journal()).map_err(|e| io_text(&e))
}

fn exists(p: &Path) -> bool {
    !matches!(std::fs::metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The recovery worker (`--worker <dir> <pid> <mode>`): disables the external USB mice, keeps
/// them disabled while the guard is armed, and restores them when the guard ends, the main
/// program stops or its heartbeat goes stale. mode is a duration in seconds (20 to 86400) or
/// "sleep:<arm deadline, Unix ms>" for the automatic sleep guard.
pub fn worker(dir: &str, pid_str: &str, duration_str: &str) {
    let dir = Path::new(dir);
    let _lock = match worker_mutex() {
        Ok(l) => l,
        Err(e) => {
            let _ = status_file(dir, &format!("ERROR: {e}"));
            return;
        }
    };
    if journal_present() {
        let _ = status_file(dir, "ERROR: pending recovery; use Restore first");
        return;
    }
    let pid: i64 = pid_str.parse().unwrap_or(0);
    let duration: i64 = duration_str.parse().unwrap_or(0);
    let protected = duration_str.starts_with("sleep:");
    let arm_deadline: Ms = duration_str.trim_start_matches("sleep:").parse().unwrap_or(0);
    let mut armed = false;
    if pid <= 0 || pid > u32::MAX as i64 || (protected && arm_deadline <= now_ms()) || (!protected && !(20..=86400).contains(&duration)) {
        let _ = status_file(dir, "ERROR: invalid session");
        return;
    }
    let Some(ph) = Handle::new(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid as u32) }) else {
        let _ = status_file(dir, "ERROR: parent unavailable");
        return;
    };
    let mut last_observed: Option<Ms> = None;
    let mut heartbeat_mod: Option<std::time::SystemTime> = None;
    let mut stale: Ms = 0;
    let mut stopped = |armed: bool| -> bool {
        if protected && !auto_arm_allowed(now_ms(), arm_deadline, armed) {
            return true;
        }
        let r = unsafe { WaitForSingleObject(ph.0, 0) };
        let hb = std::fs::metadata(dir.join("heartbeat")).and_then(|m| m.modified());
        if r != WAIT_TIMEOUT || exists(&dir.join("release")) {
            return true;
        }
        let Ok(hb) = hb else { return true };
        if !protected {
            return std::time::SystemTime::now().duration_since(hb).map(|d| d > Duration::from_secs(12)).unwrap_or(false);
        }
        let now = mono_ms();
        stale = stale_heartbeat_elapsed(last_observed, now, heartbeat_mod != Some(hb), stale);
        last_observed = Some(now);
        heartbeat_mod = Some(hb);
        stale > 12_000
    };
    if stopped(armed) {
        let _ = status_file(dir, "DONE: cancelled");
        return;
    }
    let ds = match enumerate() {
        Ok(ds) => ds,
        Err(e) => {
            let _ = status_file(dir, &format!("ERROR: {e}"));
            return;
        }
    };
    let targets = match targets(&ds) {
        Ok(t) => t,
        Err(e) => {
            let _ = status_file(dir, &format!("ERROR: {e}"));
            return;
        }
    };
    let session = dir.to_string_lossy().into_owned();
    let mut r = Record { ids: Vec::new(), session: session.clone() };
    let finish = |r: &Record, reason: &str| {
        let _ = status_file(dir, &format!("RESTORING: {reason}"));
        // The display timeout a display guard set (12.0.3), also when the main program is gone.
        crate::win::display_off::restore("recovery worker");
        if !r.ids.is_empty() {
            if let Err(e) = restore(r) {
                let _ = status_file(dir, &format!("ERROR: recovery pending: {e}. Reconnect original port or restart Windows."));
                return;
            }
            if let Err(e) = std::fs::remove_file(journal()) {
                let _ = status_file(dir, &format!("ERROR: restored but journal could not be cleared: {}", io_text(&e)));
                return;
            }
        }
        let _ = status_file(dir, &format!("DONE: mouse restored. {reason}"));
    };
    // disable_one journals id when it is new, disables it and confirms the disable. While
    // armed, a mouse that is no longer there or no longer working is skipped.
    let disable_one = |r: &mut Record, id: &str, armed_phase: bool, stopped: &mut dyn FnMut(bool) -> bool| -> Disable {
        let d = match current(id) {
            Ok((d, s, p)) if s & DN_STARTED != 0 && p == 0 && usb_mouse(d, id) => d,
            _ if armed_phase => return Disable::Skipped,
            _ => return Disable::Failed("device changed before disable".into()),
        };
        if !journaled_id(&r.ids, id) {
            // Persist the exact ID before changing the device. If the write fails, restore
            // only previously journaled IDs.
            let mut next = r.clone();
            next.ids.push(id.to_string());
            if let Err(e) = write_record(&next) {
                return Disable::Failed(format!("cannot persist recovery journal: {e}"));
            }
            *r = next;
        }
        if stopped(armed_phase) {
            return Disable::Cancelled;
        }
        let cr = cm::disable(d);
        logf!("disable exact ID {id}: 0x{cr:X}");
        if cr != 0 {
            return Disable::Failed(format!("disable failed 0x{cr:X}"));
        }
        for _ in 0..15 {
            if let Ok((_, _, p)) = current(id) {
                if p == PROBLEM_DISABLED {
                    return Disable::Done;
                }
            }
            if stopped(armed_phase) {
                return Disable::Cancelled;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        Disable::Failed("disable not confirmed".into())
    };
    for target in &targets {
        if stopped(armed) {
            finish(&r, "cancelled");
            return;
        }
        match disable_one(&mut r, &target.id, false, &mut stopped) {
            Disable::Done | Disable::Skipped => {}
            Disable::Cancelled => {
                finish(&r, "cancelled before device disable");
                return;
            }
            Disable::Failed(e) => {
                finish(&r, &e);
                return;
            }
        }
    }
    if stopped(armed) {
        finish(&r, "arm window expired or cancelled");
        return;
    }
    if status_file(dir, "ARMED").is_err() {
        finish(&r, "could not notify main window");
        return;
    }
    armed = true;
    let deadline = mono_ms() + duration * 1000 + 3000;
    let mut last_check = mono_ms();
    // When each mouse was disabled again, and when disabling it failed, by upper-case ID (the
    // limits are per minute); the mice this guard leaves on (12.0.3).
    let mut redisabled: HashMap<String, Vec<Ms>> = HashMap::new();
    let mut failures: HashMap<String, Vec<Ms>> = HashMap::new();
    let mut left_on: HashSet<String> = HashSet::new();
    // 12.0.1: a mouse plugged in, plugged in again or detected again is reported at once, so
    // it is switched off within milliseconds instead of at the next one-second check.
    let arrivals = cm::Arrivals::new();
    while (protected || mono_ms() < deadline) && !stopped(armed) {
        let arrived = match &arrivals {
            Some(a) => a.wait(100),
            None => {
                std::thread::sleep(Duration::from_millis(100));
                false
            }
        };
        if !arrived && mono_ms() - last_check < 1000 {
            continue;
        }
        last_check = mono_ms();
        let Ok(ds) = enumerate() else { continue };
        // A mouse found working while armed was re-detected by Windows (plugging in or
        // removing a device, replugging it, waking) or newly connected. Until 11.11.2 the
        // guard ended here; now it is disabled as well and the guard continues.
        let working: Vec<String> = ds.iter().filter(|d| d.problem == 0 && d.flags & DN_STARTED != 0).map(|d| d.id.clone()).collect();
        // 12.0.2: a journaled mouse that is no longer connected (unplugged, or moved to another
        // port) keeps nothing of the disable. It leaves the record, so it neither counts toward
        // the limit nor holds up recovery; plugged in again, it is disabled and journaled anew.
        let gone: Vec<String> = r.ids.iter().filter(|id| absent(id)).cloned().collect();
        if !gone.is_empty() {
            let mut next = r.clone();
            next.ids.retain(|id| !journaled_id(&gone, id));
            let saved = if next.ids.is_empty() {
                match std::fs::remove_file(journal()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_text(&e)),
                    _ => Ok(()),
                }
            } else {
                write_record(&next)
            };
            match saved {
                Ok(()) => {
                    logf!("Guard: {} no longer connected; removed from the recovery record, nothing to restore", go_list(&gone));
                    r = next;
                }
                Err(e) => logf!("Guard: could not update the recovery record: {e}"),
            }
        }
        let now = mono_ms();
        let counts: HashMap<String, u32> = redisabled
            .iter_mut()
            .map(|(id, times)| {
                times.retain(|&t| now - t < REDISABLE_WINDOW);
                (id.clone(), times.len() as u32)
            })
            .collect();
        // 12.0.3: no mouse ends an armed guard. One that keeps coming back by itself, or that
        // cannot be switched off, is left on; its input still does not end the guard.
        let plan = armed_mice_plan(&working, &r.ids, &counts, &left_on);
        for (id, why) in plan.skip {
            left_on.insert(id.to_uppercase());
            logf!("Guard: leaving {id} on, {why}; its input still does not end the guard, and the guard continues");
        }
        for id in plan.disable {
            if stopped(armed) {
                break;
            }
            match disable_one(&mut r, &id, true, &mut stopped) {
                Disable::Done => {
                    redisabled.entry(id.to_uppercase()).or_default().push(mono_ms());
                    logf!("Guard: a USB mouse was detected again or newly connected while armed; disabled it as well, the guard continues ({id})");
                }
                Disable::Skipped => {}
                Disable::Cancelled => break,
                Disable::Failed(e) => {
                    let now = mono_ms();
                    let times = failures.entry(id.to_uppercase()).or_default();
                    times.retain(|&t| now - t < REDISABLE_WINDOW);
                    times.push(now);
                    if times.len() >= MAX_DISABLE_FAILURES {
                        left_on.insert(id.to_uppercase());
                        logf!("Guard: could not switch off {id} ({e}); leaving it on, its input still does not end the guard, and the guard continues");
                    } else {
                        logf!("Guard: could not switch off {id} ({e}); trying again, the guard continues");
                    }
                }
            }
        }
    }
    finish(&r, "guard ended");
}

/// What disable_one did with a mouse.
enum Disable {
    Done,
    /// While armed: no longer there or no longer working.
    Skipped,
    Cancelled,
    Failed(String),
}

/// The Configuration Manager and SetupAPI calls the guard makes, returning their CONFIGRET.
#[cfg(not(feature = "fakedev"))]
mod cm {
    use crate::win::sys::{errno, last_error, wide};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, INVALID_HANDLE_VALUE};
    pub use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CR_NO_SUCH_DEVNODE, CR_SUCCESS};

    const MOUSE_CLASS: GUID = GUID { data1: 0x4d36e96f, data2: 0xe325, data3: 0x11ce, data4: [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18] };

    fn ok<T>(r: u32, v: T) -> Result<T, u32> {
        if r == CR_SUCCESS {
            Ok(v)
        } else {
            Err(r)
        }
    }

    pub fn id(d: u32) -> Result<String, u32> {
        let mut b = [0u16; 512];
        let r = unsafe { CM_Get_Device_IDW(d, b.as_mut_ptr(), b.len() as u32, 0) };
        ok(r, ()).map(|_| crate::win::sys::from_wide(&b))
    }

    pub fn locate(id: &str) -> Result<u32, u32> {
        let mut d = 0u32;
        let p = wide(id);
        let r = unsafe { CM_Locate_DevNodeW(&mut d, p.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        ok(r, d)
    }

    pub fn status(d: u32) -> Result<(u32, u32), u32> {
        let (mut s, mut p) = (0u32, 0u32);
        let r = unsafe { CM_Get_DevNode_Status(&mut s, &mut p, d, 0) };
        ok(r, (s, p))
    }

    pub fn parent(d: u32) -> Result<u32, u32> {
        let mut p = 0u32;
        let r = unsafe { CM_Get_Parent(&mut p, d, 0) };
        ok(r, p)
    }

    pub fn property(d: u32, property: u32) -> Result<(Vec<u8>, u32), u32> {
        let mut typ = 0u32;
        let mut b = vec![0u8; 16384];
        let mut n = b.len() as u32;
        let r = unsafe { CM_Get_DevNode_Registry_PropertyW(d, property, &mut typ, b.as_mut_ptr().cast(), &mut n, 0) };
        if r != CR_SUCCESS || n as usize > b.len() {
            return Err(r);
        }
        b.truncate(n as usize);
        Ok((b, typ))
    }

    pub fn disable(d: u32) -> u32 {
        unsafe { CM_Disable_DevNode(d, 0) }
    }

    pub fn enable(d: u32) -> u32 {
        unsafe { CM_Enable_DevNode(d, 0) }
    }

    /// Mouse interface arrivals (a mouse plugged in, replugged or enabled), signalled through an
    /// event so the armed worker can wait for them.
    pub struct Arrivals {
        event: windows_sys::Win32::Foundation::HANDLE,
        notify: HCMNOTIFICATION,
    }

    const GUID_DEVINTERFACE_MOUSE: GUID = GUID { data1: 0x378de44c, data2: 0x56ef, data3: 0x11d1, data4: [0xbc, 0x8c, 0x00, 0xa0, 0xc9, 0x14, 0x05, 0xdd] };

    unsafe extern "system" fn on_arrival(_: HCMNOTIFICATION, context: *const std::ffi::c_void, action: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
        if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL {
            windows_sys::Win32::System::Threading::SetEvent(context as windows_sys::Win32::Foundation::HANDLE);
        }
        0
    }

    impl Arrivals {
        pub fn new() -> Option<Arrivals> {
            use windows_sys::Win32::System::Threading::CreateEventW;
            unsafe {
                let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
                if event.is_null() {
                    return None;
                }
                let mut filter: CM_NOTIFY_FILTER = std::mem::zeroed();
                filter.cbSize = std::mem::size_of::<CM_NOTIFY_FILTER>() as u32;
                filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
                filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_MOUSE;
                let mut notify: HCMNOTIFICATION = std::ptr::null_mut();
                let r = CM_Register_Notification(&filter, event as *const std::ffi::c_void, Some(on_arrival), &mut notify);
                if r != CR_SUCCESS {
                    crate::logf!("Guard: mouse arrival notifications unavailable (0x{r:X}); checking every second");
                    windows_sys::Win32::Foundation::CloseHandle(event);
                    return None;
                }
                Some(Arrivals { event, notify })
            }
        }

        /// Waits up to `ms`; true when a mouse interface arrived meanwhile.
        pub fn wait(&self, ms: u32) -> bool {
            unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.event, ms) == windows_sys::Win32::Foundation::WAIT_OBJECT_0 }
        }
    }

    impl Drop for Arrivals {
        fn drop(&mut self) {
            unsafe {
                CM_Unregister_Notification(self.notify);
                windows_sys::Win32::Foundation::CloseHandle(self.event);
            }
        }
    }

    /// The device instances of the mouse class that are present.
    pub fn mouse_class() -> Result<Vec<u32>, String> {
        unsafe {
            let h = SetupDiGetClassDevsW(&MOUSE_CLASS, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT);
            if h == INVALID_HANDLE_VALUE as HDEVINFO {
                return Err(errno(last_error()));
            }
            struct List(HDEVINFO);
            impl Drop for List {
                fn drop(&mut self) {
                    unsafe { SetupDiDestroyDeviceInfoList(self.0) };
                }
            }
            let list = List(h);
            let mut out = Vec::new();
            for i in 0u32.. {
                let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(list.0, i, &mut info) == 0 {
                    let e = last_error();
                    if e == ERROR_NO_MORE_ITEMS {
                        break;
                    }
                    return Err(errno(e));
                }
                out.push(info.DevInst);
            }
            Ok(out)
        }
    }
}

/// Test build (feature "fakedev", for Wine): one simulated external USB mouse whose state is
/// shared by every process through C:\fakedev\state.txt: "present 1|0" and "problem 0|22".
/// Never part of a release.
#[cfg(feature = "fakedev")]
mod cm {
    pub const CR_SUCCESS: u32 = 0;
    pub const CR_NO_SUCH_DEVNODE: u32 = 0x0D;
    const MOUSE: &str = r"HID\VID_046D&PID_C077\7&2A3B4C5D&0&0000";
    const USB: &str = r"USB\VID_046D&PID_C077\5&3A2B1C&0&2";
    const HUB: &str = r"USB\ROOT_HUB30\4&1F2E3D&0&0";
    const STATE: &str = r"C:\fakedev\state.txt";

    fn state() -> (bool, u32) {
        let s = std::fs::read_to_string(STATE).unwrap_or_default();
        let get = |k: &str, d: u32| s.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.trim().parse().ok())).unwrap_or(d);
        (get("present", 1) == 1, get("problem", 0))
    }

    /// "veto 1" in the state file: disables fail, as when a driver refuses them.
    fn vetoed() -> bool {
        std::fs::read_to_string(STATE).unwrap_or_default().lines().any(|l| l.trim() == "veto 1")
    }

    fn set_problem(p: u32) {
        let (present, _) = state();
        let veto = if vetoed() { "veto 1\n" } else { "" };
        let _ = std::fs::create_dir_all(r"C:\fakedev");
        let _ = std::fs::write(STATE, format!("present {}\nproblem {p}\n{veto}", present as u32));
    }

    fn known(d: u32) -> bool {
        matches!(d, 1..=3) && (d != 1 || state().0)
    }

    pub fn id(d: u32) -> Result<String, u32> {
        match d {
            1 if known(1) => Ok(MOUSE.into()),
            2 => Ok(USB.into()),
            3 => Ok(HUB.into()),
            _ => Err(CR_NO_SUCH_DEVNODE),
        }
    }

    pub fn locate(id: &str) -> Result<u32, u32> {
        (1..=3).find(|&d| known(d) && self::id(d).is_ok_and(|x| x.eq_ignore_ascii_case(id))).ok_or(CR_NO_SUCH_DEVNODE)
    }

    pub fn status(d: u32) -> Result<(u32, u32), u32> {
        if !known(d) {
            return Err(CR_NO_SUCH_DEVNODE);
        }
        let p = if d == 1 { state().1 } else { 0 };
        Ok(if p == 0 { (0x0180_200A, 0) } else { (0x0180_0402, p) }) // DN_STARTED set only without a problem
    }

    pub fn parent(d: u32) -> Result<u32, u32> {
        match d {
            1 if known(1) => Ok(2),
            2 => Ok(3),
            3 => Ok(3),
            _ => Err(CR_NO_SUCH_DEVNODE),
        }
    }

    fn multi(v: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for s in v {
            for u in s.encode_utf16().chain(Some(0)) {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        out.extend_from_slice(&[0, 0]);
        out
    }

    pub fn property(d: u32, property: u32) -> Result<(Vec<u8>, u32), u32> {
        use crate::policy::selection::*;
        let text = |s: &str| (s.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>(), 1u32);
        match (d, property) {
            (1, CM_DRP_HARDWAREID) => Ok((multi(&[r"HID\VID_046D&PID_C077&REV_7200", r"HID\VID_046D&PID_C077"]), 7)),
            (1, CM_DRP_COMPATIBLEIDS) => Ok((multi(&["HID_DEVICE_SYSTEM_MOUSE", "HID_DEVICE_UP:0001_U:0002", "HID_DEVICE"]), 7)),
            (1, CM_DRP_DEVICEDESC) => Ok(text("HID-compliant mouse")),
            (2, CM_DRP_DEVICEDESC) => Ok(text("USB Input Device")),
            (2, CM_DRP_CAPABILITIES) => Ok((0x84u32.to_le_bytes().to_vec(), 4)),
            (2, CM_DRP_REMOVAL_POLICY) => Ok((3u32.to_le_bytes().to_vec(), 4)),
            _ => Err(0x25), // CR_NO_SUCH_VALUE
        }
    }

    pub fn disable(d: u32) -> u32 {
        if d != 1 || !known(1) {
            return CR_NO_SUCH_DEVNODE;
        }
        if vetoed() {
            return 0x17; // CR_REMOVE_VETOED
        }
        set_problem(super::PROBLEM_DISABLED);
        CR_SUCCESS
    }

    pub fn enable(d: u32) -> u32 {
        if d != 1 || !known(1) {
            return CR_NO_SUCH_DEVNODE;
        }
        set_problem(0);
        CR_SUCCESS
    }

    pub fn mouse_class() -> Result<Vec<u32>, String> {
        Ok(if state().0 { vec![1] } else { vec![] })
    }

    /// No arrival notifications in the simulation: the one-second check finds the mouse.
    pub struct Arrivals;

    impl Arrivals {
        pub fn new() -> Option<Arrivals> {
            None
        }
        pub fn wait(&self, _ms: u32) -> bool {
            false
        }
    }
}
