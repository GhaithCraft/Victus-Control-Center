//! Keep the interactive UI at the caller's integrity level. The only elevated
//! commands are a bounded device cycle, recovery of its journal, requests to close,
//! hide or show the windows of a game companion, and one edit of a game's RTSS profile.
use super::{
    device,
    sys::{wide, wide_path, Handle},
};
use std::{io, os::windows::process::ExitStatusExt, path::Path, process::ExitStatus};
use windows_sys::Win32::{
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    UI::Shell::{IsUserAnAdmin, ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
};
pub struct GuardProcess(Rc<Handle>, Option<Rc<SignalSet>>);
pub fn privileged() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}
fn request(arg: &str) -> io::Result<Handle> {
    let exe = std::env::current_exe()?;
    let verb = wide("runas");
    let file = wide_path(&exe);
    let args = wide(arg);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = args.as_ptr();
        info.nShow = 1;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        Handle::new(info.hProcess).ok_or_else(|| io::Error::other("no guard process"))
    }
}
/// Runs "close", "hide" or "show" on a companion's own windows, elevated as it is.
pub fn tool_request(action: &str, pid: u32) -> io::Result<()> {
    request(&format!("--tool {action} {pid}")).map(drop)
}
/// Has an elevated copy make one edit of a game's RTSS profile, and waits for its answer.
pub(super) fn limit_request(rtss: &Path, game: &str, edit: &str, until: i64) -> io::Result<bool> {
    let rtss = rtss.to_str().filter(|p| !p.contains('"')).ok_or_else(|| io::Error::other("unsupported RTSS path"))?;
    let helper = request(&format!("--limit \"{rtss}\" \"{game}\" {edit} {until}"))?;
    let mut code = 1;
    unsafe {
        // Past `until` the helper refuses to write, so a longer wait only covers a slow save.
        if WaitForSingleObject(helper.0, 8000) != 0 {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        if GetExitCodeProcess(helper.0, &mut code) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(code == 0)
}
pub fn needs_tool_helper() -> bool {
    !privileged() && elevates_silently()
}
/// Whether Windows elevates this account without showing a consent prompt.
pub fn elevates_silently() -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevationType, TokenElevationTypeLimited, TOKEN_QUERY};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    if privileged() {
        return true;
    }
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = Handle(token);
        let (mut kind, mut n) = (0i32, 0u32);
        if GetTokenInformation(token.0, TokenElevationType, (&mut kind as *mut i32).cast(), 4, &mut n) == 0
            || kind != TokenElevationTypeLimited
        {
            return false;
        }
        let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System");
        let value = wide("ConsentPromptBehaviorAdmin");
        let (mut consent, mut size) = (u32::MAX, 4u32);
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut consent as *mut u32).cast(),
            &mut size,
        ) == 0
            && consent == 0
    }
}
pub fn recovery() -> io::Result<()> {
    request("--restore").map(drop)
}
/// Reconstruct a cycle path under this account's data directory. No path, device
/// identifier, shell command, or executable is accepted from the caller.
pub fn cycle(token: &str, parent: &str, mode: &str) -> Option<std::path::PathBuf> {
    let n = token.strip_prefix("cycle-")?;
    if n.is_empty() || n.len() > 9 || !n.bytes().all(|b| b.is_ascii_digit()) || parent.parse::<u32>().ok()? == 0 {
        return None;
    }
    if !matches!(mode, "20" | "86400") {
        let limit = mode.strip_prefix("sleep:")?.parse::<i64>().ok()?;
        if !(1..=2000).contains(&(limit.checked_sub(super::sys::now_ms())?)) {
            return None;
        }
    }
    let dir = device::root().join(token);
    use std::os::windows::fs::MetadataExt;
    for path in [device::root(), dir.as_path()] {
        let info = std::fs::symlink_metadata(path).ok()?;
        if !info.is_dir() || info.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    if !dir.join("heartbeat").is_file() || dir.join("status").exists() {
        return None;
    }
    Some(dir)
}
impl GuardProcess {
    pub fn start(dir: &Path, mode: &str) -> io::Result<Self> {
        let token = dir.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let pid = std::process::id().to_string();
        if cycle(token, &pid, mode).as_deref() != Some(dir) {
            return Err(io::Error::other("invalid guard cycle"));
        }
        request(&format!("--worker {token} {pid} {mode}")).map(|h| Self(Rc::new(h), None))
    }
    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        if self.1.as_ref().is_some_and(|s| unsafe { WaitForSingleObject(s.done.0, 0) == 0 }) {
            return Ok(Some(ExitStatus::from_raw(0)));
        }
        let mut code = 0;
        unsafe {
            match WaitForSingleObject(self.0 .0, 0) {
                258 => Ok(None),
                0 if GetExitCodeProcess(self.0 .0, &mut code) != 0 => Ok(Some(ExitStatus::from_raw(code))),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
    pub fn kill(&self) -> io::Result<()> {
        if unsafe { windows_sys::Win32::System::Threading::TerminateProcess(self.0 .0, 1) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

// A suspend broadcast gives the UI too little time for an interactive consent
// prompt. Authorize this one purpose up front when AutoSleep is enabled.
// The worker sleeps in a kernel wait until its matching UI requests a cycle,
// exits, or disarms. It never accepts commands, paths, or device identifiers.
use std::rc::Rc;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    CreateEventW, OpenEventW, OpenProcess, QueryFullProcessImageNameW, ResetEvent, SetEvent, WaitForMultipleObjects,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
struct SignalSet {
    stop: Handle,
    start: Handle,
    done: Handle,
}
impl SignalSet {
    fn new(pid: u32, ticket: u64, create: bool) -> io::Result<Self> {
        let event = |name: &str, manual: i32| {
            let name = wide(&format!("Local\\Victus-Sleep-{pid}-{ticket}-{name}"));
            let raw = unsafe {
                if create {
                    CreateEventW(std::ptr::null(), manual, 0, name.as_ptr())
                } else {
                    OpenEventW(0x00100002, 0, name.as_ptr())
                }
            };
            let error = unsafe { GetLastError() };
            let h = Handle::new(raw).ok_or_else(io::Error::last_os_error)?;
            if create && error == ERROR_ALREADY_EXISTS {
                return Err(io::Error::other("guard event already exists"));
            }
            Ok(h)
        };
        Ok(Self { stop: event("close", 1)?, start: event("suspend", 0)?, done: event("finished", 1)? })
    }
}
fn handoff(pid: u32, ticket: u64) -> std::path::PathBuf {
    device::root().join(format!("sleep-{pid}-{ticket}.request"))
}
pub struct Standby {
    worker: Rc<Handle>,
    signal: Rc<SignalSet>,
    ticket: u64,
}
impl Drop for Standby {
    fn drop(&mut self) {
        unsafe { SetEvent(self.signal.stop.0) };
        let _ = std::fs::remove_file(handoff(std::process::id(), self.ticket));
    }
}
impl Standby {
    fn new() -> io::Result<Self> {
        let ticket = super::sys::now_ms() as u64;
        let pid = std::process::id();
        let signal = Rc::new(SignalSet::new(pid, ticket, true)?);
        let worker = Rc::new(request(&format!("--sleep-guard {pid} {ticket}"))?);
        let a = [worker.0, signal.done.0];
        if unsafe { WaitForMultipleObjects(2, a.as_ptr(), 0, 4000) } != 1 {
            unsafe { SetEvent(signal.stop.0) };
            return Err(io::Error::other("automatic sleep guard unavailable"));
        }
        Ok(Self { worker, signal, ticket })
    }
    pub fn arm(&self, dir: &Path, mode: &str) -> io::Result<GuardProcess> {
        let token = dir.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let pid = std::process::id();
        if !mode.starts_with("sleep:")
            || cycle(token, &pid.to_string(), mode).as_deref() != Some(dir)
            || unsafe { WaitForSingleObject(self.worker.0, 0) } != WAIT_TIMEOUT
        {
            return Err(io::Error::other("automatic sleep guard unavailable"));
        }
        let path = handoff(pid, self.ticket);
        crate::store::write_atomic(&path, format!("{token} {mode}").as_bytes())?;
        if unsafe { ResetEvent(self.signal.done.0) } == 0 || unsafe { SetEvent(self.signal.start.0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(GuardProcess(self.worker.clone(), Some(self.signal.clone())))
    }
}
pub fn serve(parent: &str, ticket: &str) {
    let (Ok(pid), Ok(ticket)) = (parent.parse::<u32>(), ticket.parse::<u64>()) else {
        return;
    };
    if !privileged() || pid == 0 {
        return;
    }
    let Some(ph) = Handle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) }) else {
        return;
    };
    let mut buf = vec![0u16; 32768];
    let mut n = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(ph.0, 0, buf.as_mut_ptr(), &mut n) } == 0 {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if !exe.to_string_lossy().eq_ignore_ascii_case(&String::from_utf16_lossy(&buf[..n as usize])) {
        return;
    }
    let Ok(events) = SignalSet::new(pid, ticket, false) else {
        return;
    };
    let set = [ph.0, events.stop.0, events.start.0];
    let path = handoff(pid, ticket);
    loop {
        if unsafe { SetEvent(events.done.0) } == 0 || unsafe { WaitForMultipleObjects(3, set.as_ptr(), 0, u32::MAX) } != 2 {
            break;
        }
        if !path.metadata().is_ok_and(|x| x.len() <= 64) {
            continue;
        }
        let Ok(payload) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some((token, mode)) = payload.split_once(' ') else {
            continue;
        };
        if !mode.starts_with("sleep:") {
            continue;
        }
        if let Some(dir) = cycle(token, parent, mode) {
            if let Some(path) = dir.to_str() {
                device::worker(path, parent, mode);
            }
        }
    }
}
impl super::app::App {
    pub(super) fn configure_standby(&mut self) {
        self.configure_sleep_helper(false);
    }
    pub(super) fn authorize_standby(&mut self) {
        self.configure_sleep_helper(true);
    }
    fn configure_sleep_helper(&mut self, manual: bool) {
        if !self.saved.auto_sleep || self.saved.center.mode == crate::policy::center::Mode::Safe || self.center.readonly {
            self.standby = None;
            return;
        }
        if self.standby.is_some() {
            return;
        }
        if self.saved.quiet_start && !manual && !privileged() {
            crate::logf!("Quiet start: automatic sleep protection is off until authorized in Sleep guard.");
            self.state("Sleep guard is off. Authorize protection for this session in Sleep guard.");
            return;
        }
        match Standby::new() {
            Ok(w) => {
                self.standby = Some(w);
                if !self.active {
                    self.state("Sleep helper ready");
                }
                crate::logf!("Sleep guard ready");
            }
            Err(e) => {
                crate::logf!("Sleep guard inactive: {e}");
                self.state("Automatic sleep guard unavailable. Turn sleep protection off and on to retry.");
                super::window::guard_notice(
                    self,
                    "Sleep protection skipped",
                    "Automatic sleep guard unavailable. Turn sleep protection off and on to retry.",
                );
            }
        }
    }
}
