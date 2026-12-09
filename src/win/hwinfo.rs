//! HWiNFO on Windows (adaptive_windows.go, hwinfo_launch_windows.go): reading its shared
//! memory under its lock, finding the HWiNFO the user has (running, chosen, remembered or
//! installed), and starting or closing the copy this program started. A running HWiNFO is
//! never restarted, and a copy the user started is never closed.

use crate::policy::hwinfo_launch::is_hwinfo_process;
use crate::policy::sample::SensorSample;
use crate::policy::sensors::{read_sensors, Fault, SmError};
use crate::policy::Ms;
use crate::win::sys::{errno, from_wide, last_error, wide, Handle};
use std::path::Path;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, SW_SHOWMINNOACTIVE, WM_CLOSE};

/// The lock state the read saw: "missing", "acquired", "abandoned" or "busy".
pub type MutexState = &'static str;

/// Maps HWiNFO's shared memory read-only and calls `use_` while the publisher's mutex is held.
/// The Auto loop (diagnostic=false, tries=1) never waits and never reads without the mutex.
/// Check sensors (diagnostic=true) retries a busy mutex for at most ~80 ms and still reads when
/// the mutex is missing, busy or abandoned, so its report can show the header; the returned
/// state tells the report what happened.
pub fn read_shared_memory<R>(tries: u32, diagnostic: bool, use_: impl FnOnce(&[u8]) -> R) -> (MutexState, u64, Result<R, Fault>) {
    let mut state: MutexState = "missing";
    let name = wide(r"Global\HWiNFO_SM2_MUTEX");
    // SYNCHRONIZE | MUTEX_MODIFY_STATE
    let m = Handle::new(unsafe { OpenMutexW(0x0010_0000 | MUTEX_MODIFY_STATE, 0, name.as_ptr()) });
    // Released when this function returns, after the data was used.
    struct Held<'a>(&'a Handle);
    impl Drop for Held<'_> {
        fn drop(&mut self) {
            unsafe { ReleaseMutex(self.0 .0) };
        }
    }
    let mut _held = None;
    if let Some(m) = &m {
        for i in 0..tries {
            let wait = unsafe { WaitForSingleObject(m.0, 0) };
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                // WAIT_ABANDONED also transfers ownership: release it either way.
                _held = Some(Held(m));
                state = if wait == WAIT_ABANDONED { "abandoned" } else { "acquired" };
                break;
            }
            state = "busy";
            if i + 1 < tries {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    if !diagnostic {
        match state {
            "missing" => return (state, 0, Err(Fault::Sm(SmError::NoMutex))),
            "busy" => return (state, 0, Err(Fault::Text("sensor publisher busy".into()))),
            "abandoned" => return (state, 0, Err(Fault::Text("sensor publisher abandoned mutex".into()))),
            _ => {}
        }
    }
    let map_name = wide(r"Global\HWiNFO_SENS_SM2");
    let Some(h) = Handle::new(unsafe { OpenFileMappingW(FILE_MAP_READ, 0, map_name.as_ptr()) }) else {
        return (state, 0, Err(Fault::Sm(SmError::Unavailable)));
    };
    let view = unsafe { MapViewOfFile(h.0, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        return (state, 0, Err(Fault::Text("cannot map sensors".into())));
    }
    struct View(MEMORY_MAPPED_VIEW_ADDRESS);
    impl Drop for View {
        fn drop(&mut self) {
            unsafe { UnmapViewOfFile(self.0) };
        }
    }
    let view = View(view);
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(view.0.Value, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
    let size = info.RegionSize as u64;
    let protect = info.Protect;
    if n < 48 || info.State != MEM_COMMIT || ![PAGE_READONLY, PAGE_READWRITE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE].contains(&protect) || !(44..=64 << 20).contains(&size) {
        return (state, size, Err(Fault::Text("invalid sensor mapping".into())));
    }
    let data = unsafe { std::slice::from_raw_parts(view.0.Value as *const u8, size as usize) };
    let r = use_(data);
    (state, size, Ok(r))
}

/// One non-blocking read for the Auto loop, through the same parser Check sensors uses.
pub fn live_sensors(now_unix: i64) -> (SensorSample, Option<Fault>) {
    match read_shared_memory(1, false, |b| read_sensors(b, now_unix, None)) {
        (_, _, Err(e)) => (SensorSample::default(), Some(e)),
        (_, _, Ok((s, perr))) => (s, perr.map(Fault::Sm)),
    }
}

/// True when the engine itself could use HWiNFO's data right now.
pub fn sharing(now_unix: i64) -> bool {
    let (m, _, r) = read_shared_memory(1, true, |b| read_sensors(b, now_unix, None).1);
    matches!(r, Ok(None)) && m == "acquired"
}

/// The name and process id of a running HWiNFO, or "" if none.
pub fn process_info() -> Result<(String, u32), String> {
    unsafe {
        let Some(snap) = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else {
            return Err(errno(last_error()));
        };
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut pe);
        while ok != 0 {
            let n = from_wide(&pe.szExeFile);
            if is_hwinfo_process(&n) {
                return Ok((n, pe.th32ProcessID));
            }
            ok = Process32NextW(snap.0, &mut pe);
        }
        let e = last_error();
        if e != ERROR_NO_MORE_FILES {
            return Err(errno(e));
        }
        Ok((String::new(), 0))
    }
}

/// Seconds since a process started (None if that cannot be read).
pub fn process_age(pid: u32) -> Option<i64> {
    unsafe {
        let h = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
        let (mut c, mut e, mut k, mut u, mut now): (FILETIME, FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        if GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) == 0 {
            return None;
        }
        windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now);
        let ft = |f: &FILETIME| ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
        Some((ft(&now) - ft(&c)) / 10_000_000)
    }
}

/// Full path of a process's executable ("" if it cannot be read).
pub fn process_path(pid: u32) -> String {
    unsafe {
        let Some(h) = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)) else { return String::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        if QueryFullProcessImageNameW(h.0, 0, b.as_mut_ptr(), &mut n) == 0 || n == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&b[..n as usize])
    }
}

pub fn file_exists(p: &str) -> bool {
    std::fs::metadata(p).map(|m| !m.is_dir()).unwrap_or(false)
}

fn reg_string(key: HKEY, name: &str) -> String {
    unsafe {
        let n16 = wide(name);
        let (mut typ, mut n) = (0u32, 0u32);
        if RegQueryValueExW(key, n16.as_ptr(), std::ptr::null(), &mut typ, std::ptr::null_mut(), &mut n) != 0 || !(2..=4096).contains(&n) || (typ != REG_SZ && typ != REG_EXPAND_SZ) {
            return String::new();
        }
        let mut b = vec![0u16; n as usize / 2 + 1];
        if RegQueryValueExW(key, n16.as_ptr(), std::ptr::null(), &mut typ, b.as_mut_ptr().cast(), &mut n) != 0 {
            return String::new();
        }
        from_wide(&b).trim().to_string()
    }
}

fn join(dir: &str, file: &str) -> String {
    Path::new(dir).join(file).to_string_lossy().into_owned()
}

/// Where an installed HWiNFO64 should be: the installer's InstallLocation (both registry
/// views), then the standard Program Files folders.
pub fn installed() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let sub = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let mut root: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ | view, &mut root) != 0 {
                continue;
            }
            for i in 0..4000u32 {
                let mut name = [0u16; 256];
                let mut n = name.len() as u32;
                if RegEnumKeyExW(root, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                    break;
                }
                let mut key: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(root, name.as_ptr(), 0, KEY_READ | view, &mut key) != 0 {
                    continue;
                }
                if reg_string(key, "DisplayName").to_lowercase().starts_with("hwinfo") {
                    let loc = reg_string(key, "InstallLocation");
                    if !loc.is_empty() {
                        out.push(join(&loc, "HWiNFO64.EXE"));
                    }
                }
                RegCloseKey(key);
            }
            RegCloseKey(root);
        }
    }
    for env in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(env).filter(|v| !v.is_empty()) {
            out.push(Path::new(&pf).join("HWiNFO64").join("HWiNFO64.EXE").to_string_lossy().into_owned());
        }
    }
    out
}

fn parent_dir(path: &str) -> String {
    Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The HWiNFO process this program started, if any. Only this instance is ever closed.
#[derive(Default)]
pub struct Owned {
    process: Option<Handle>,
    pid: u32,
    /// When this program last started it.
    started: Option<std::time::Instant>,
}

impl Owned {
    /// Starts the user's HWiNFO minimized and without activation, so no window appears over a
    /// game that is starting. Returns a note for the log when the Windows shell had to start it.
    pub fn start(&mut self, path: &str) -> Result<Option<String>, String> {
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.dwFlags = STARTF_USESHOWWINDOW;
            si.wShowWindow = SW_SHOWMINNOACTIVE as u16;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd = wide(&format!("\"{path}\""));
            let dir = wide(&parent_dir(path));
            if CreateProcessW(std::ptr::null(), cmd.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, 0, std::ptr::null(), dir.as_ptr(), &si, &mut pi) == 0 {
                let e = last_error();
                // ERROR_ELEVATION_REQUIRED: Windows refuses a direct start for programs whose
                // manifest or compatibility settings ask for elevation handling (seen on this
                // laptop with HWiNFO, from an elevated caller). The Windows shell handles those.
                if e != ERROR_ELEVATION_REQUIRED {
                    return Err(errno(e));
                }
                let h = shell_start(path).map_err(|err| format!("{}; the Windows shell could not start it either: {err}", errno(e)))?;
                self.pid = GetProcessId(h.0);
                self.process = Some(h);
                self.started = Some(std::time::Instant::now());
                return Ok(Some(format!("Start HWiNFO: started through the Windows shell (a direct start needs elevation handling): {path}")));
            }
            CloseHandle(pi.hThread);
            self.process = Handle::new(pi.hProcess);
            self.pid = pi.dwProcessId;
            self.started = Some(std::time::Instant::now());
            Ok(None)
        }
    }

    /// Seconds since this program last started HWiNFO.
    pub fn started_secs(&self) -> Option<i64> {
        self.started.map(|t| t.elapsed().as_secs() as i64)
    }

    /// Whether the copy this program started is still running.
    pub fn running(&mut self) -> bool {
        let Some(h) = &self.process else { return false };
        if unsafe { WaitForSingleObject(h.0, 0) } == WAIT_TIMEOUT {
            return true;
        }
        self.process = None;
        self.pid = 0;
        false
    }

    /// Asks the HWiNFO this program started to close, like its close button; it is never
    /// forced. A user-started HWiNFO is left alone. Returns the log line, if any.
    pub fn close(&mut self) -> Option<&'static str> {
        if !self.running() {
            return None;
        }
        unsafe extern "system" fn close_window(h: HWND, pid: LPARAM) -> BOOL {
            let mut p = 0u32;
            GetWindowThreadProcessId(h, &mut p);
            if p == pid as u32 {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            1
        }
        let h = self.process.take()?;
        unsafe { EnumWindows(Some(close_window), self.pid as LPARAM) };
        let line = if unsafe { WaitForSingleObject(h.0, 3000) } == WAIT_TIMEOUT {
            "HWiNFO (started by this program) did not close within 3 s; left running"
        } else {
            "HWiNFO closed (it was started by this program)"
        };
        self.pid = 0;
        Some(line)
    }
}

/// Starts a program through the Windows shell, minimized and without taking focus, and returns
/// its process handle.
fn shell_start(path: &str) -> Result<Handle, String> {
    unsafe {
        let file = wide(path);
        let dir = wide(&parent_dir(path));
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpFile = file.as_ptr();
        info.lpDirectory = dir.as_ptr();
        info.nShow = SW_SHOWMINNOACTIVE;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(errno(last_error()));
        }
        Handle::new(info.hProcess).ok_or_else(|| "started without a process handle".to_string())
    }
}

/// Unix seconds for HWiNFO's freshness check.
pub fn unix_secs(now: Ms) -> i64 {
    now.div_euclid(1000)
}
