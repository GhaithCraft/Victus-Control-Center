//! Small Win32 helpers shared by the program, the recovery worker and the installer:
//! UTF-16 strings, owned handles, Go-style error texts, clocks and the event log.

use crate::policy::Ms;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::System::Diagnostics::Debug::{FormatMessageW, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

/// NUL-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// UTF-16 up to the first NUL (or the whole slice).
pub fn from_wide(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

/// A kernel handle closed on drop.
pub struct Handle(pub HANDLE);

impl Handle {
    /// None for NULL and INVALID_HANDLE_VALUE.
    pub fn new(h: HANDLE) -> Option<Handle> {
        (!h.is_null() && h != INVALID_HANDLE_VALUE).then_some(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// The text Windows gives for an error code, as Go's syscall.Errno.Error() shows it:
/// US English if available, without the trailing line break ("Access is denied.").
pub fn errno(code: u32) -> String {
    let mut b = [0u16; 300];
    for lang in [0x0409u32, 0] {
        let n = unsafe { FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, std::ptr::null(), code, lang, b.as_mut_ptr(), b.len() as u32, std::ptr::null()) } as usize;
        if n > 0 {
            let mut n = n;
            while n > 0 && (b[n - 1] == '\n' as u16 || b[n - 1] == '\r' as u16) {
                n -= 1;
            }
            return String::from_utf16_lossy(&b[..n]);
        }
    }
    format!("winapi error #{code}")
}

pub fn last_error() -> u32 {
    unsafe { GetLastError() }
}

pub fn last_error_text() -> String {
    errno(last_error())
}

/// Go's "%v" of an io::Error from the os package: the Windows message for OS errors.
pub fn io_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => errno(code as u32),
        None => e.to_string(),
    }
}

/// Wall clock, Unix milliseconds.
pub fn now_ms() -> Ms {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as Ms).unwrap_or(0)
}

/// A monotonic clock in milliseconds (for durations; unaffected by clock changes).
pub fn mono_ms() -> Ms {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as Ms
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn systemtime_ms(t: &SYSTEMTIME) -> Ms {
    let days = days_from_civil(t.wYear as i64, t.wMonth as u32, t.wDay as u32);
    ((days * 24 + t.wHour as i64) * 60 + t.wMinute as i64) * 60_000 + t.wSecond as i64 * 1000 + t.wMilliseconds as i64
}

/// The local time zone's current offset from UTC in minutes (Riyadh: 180).
pub fn utc_offset_min() -> i32 {
    unsafe {
        let mut local: SYSTEMTIME = std::mem::zeroed();
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        GetSystemTime(&mut utc);
        GetLocalTime(&mut local);
        let diff = systemtime_ms(&local) - systemtime_ms(&utc);
        ((diff as f64) / 60_000.0).round() as i32
    }
}

static LOG: OnceLock<PathBuf> = OnceLock::new();

/// Sets the event log file once at startup (events.log in the data folder).
pub fn set_log(path: PathBuf) {
    let _ = LOG.set(path);
}

/// Past this size events.log becomes events.old.log (replacing the previous one), so a long
/// guard that keeps answering display wakes cannot fill the disk or slow the Events page.
const LOG_LIMIT: u64 = 2 * 1024 * 1024;

/// One line in events.log with the local time, like the Go program's logf.
pub fn logf(text: &str) {
    if let Some(p) = LOG.get() {
        if std::fs::metadata(p).is_ok_and(|m| m.len() > LOG_LIMIT) {
            let _ = std::fs::rename(p, p.with_file_name("events.old.log"));
        }
        crate::store::append_log(p, now_ms(), utc_offset_min(), text);
    }
}

/// `logf!("...", args)`: format and append one line to events.log.
#[macro_export]
macro_rules! logf {
    ($($t:tt)*) => { $crate::win::sys::logf(&format!($($t)*)) };
}

/// Go's %v for a []string: "[a b c]".
pub fn go_list(v: &[String]) -> String {
    format!("[{}]", v.join(" "))
}

/// Go's %q for a []string: `["a" "b"]`.
pub fn go_quoted_list(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join(" "))
}

/// %SystemRoot%\System32\<name>: libraries and tools are used by absolute path, never
/// through the search order, because this program runs elevated.
pub fn system32(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").filter(|v| !v.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

/// Go's time.Duration String() for whole seconds: "8s", "1m30s", "2m0s", "1h0m0s".
pub fn go_duration(ms: Ms) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        format!("{h}h{m}m{s}s")
    } else if m > 0 {
        format!("{m}m{s}s")
    } else {
        format!("{s}s")
    }
}
