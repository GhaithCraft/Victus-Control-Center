//! Display off is only the screen (15.7.2). On a Modern Standby PC, Windows locks the session
//! once the display has been off for "If you've been away, when should Windows require you to
//! sign in again" (DelayLockInterval, in seconds), although nothing slept. While a guard keeps
//! the PC awake that is set to never. The value it had is kept in sign-in-delay.json until it is
//! written back, so it survives a crash. A real sleep during the guard locks the session
//! (App::on_suspend), so sleep still asks for sign-in.

use crate::logf;
use crate::win::device::root;
use crate::win::sys::{errno, io_text, wide};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD};

const KEY: &str = r"Control Panel\Desktop";
const VALUE: &str = "DelayLockInterval";
const NEVER: u32 = u32::MAX;

fn file() -> PathBuf {
    root().join("sign-in-delay.json")
}

/// The delay in seconds; None when Windows has no value (its own default).
fn read(key: &str) -> Result<Option<u32>, String> {
    let (k, n) = (wide(key), wide(VALUE));
    let (mut v, mut size) = (0u32, 4u32);
    match unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut size) } {
        0 => Ok(Some(v)),
        ERROR_FILE_NOT_FOUND => Ok(None),
        r => Err(errno(r)),
    }
}

fn write(key: &str, v: Option<u32>) -> Result<(), String> {
    let (k, n) = (wide(key), wide(VALUE));
    let r = unsafe {
        match v {
            Some(v) => RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, (&v as *const u32).cast(), 4),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()),
        }
    };
    if r == 0 {
        Ok(())
    } else {
        Err(errno(r))
    }
}

fn hold_in(key: &str, file: &Path) -> Result<Option<String>, String> {
    let was = read(key)?;
    if was == Some(NEVER) {
        return Ok(None); // yours, or still held from a guard that ended a moment ago
    }
    let json = serde_json::to_string(&was).map_err(|e| e.to_string())?;
    crate::store::write_atomic(file, json.as_bytes()).map_err(|e| io_text(&e))?;
    if let Err(e) = write(key, Some(NEVER)) {
        let _ = std::fs::remove_file(file);
        return Err(e);
    }
    Ok(Some(was.map_or("Windows' default".into(), |v| format!("after {v} s"))))
}

/// Whether a guard's value was written back. One you changed meanwhile is left alone.
fn release_in(key: &str, file: &Path) -> Result<bool, String> {
    let Ok(json) = std::fs::read_to_string(file) else { return Ok(false) };
    // An unreadable file: Windows' default asks for sign-in, the safe side.
    let was: Option<u32> = serde_json::from_str(&json).unwrap_or(None);
    let ours = read(key)? == Some(NEVER);
    if ours {
        write(key, was)?;
    }
    std::fs::remove_file(file).map_err(|e| io_text(&e))?;
    Ok(ours)
}

/// Windows asks for no sign-in for a display that is only off.
pub fn hold() {
    match hold_in(KEY, &file()) {
        Ok(Some(was)) => logf!("Sign-in after the display goes off: never while the guard is on (was {was}); a real sleep still locks"),
        Ok(None) => {}
        Err(e) => logf!("The sign-in delay could not be changed ({e}); Windows may ask for sign-in after the display was off"),
    }
}

/// Writes your value back. Returns whether a guard had changed it.
pub fn release(reason: &str) -> bool {
    match release_in(KEY, &file()) {
        Ok(true) => {
            logf!("Sign-in delay restored ({reason})");
            true
        }
        Ok(false) => false,
        Err(e) => {
            logf!("Sign-in delay could not be restored ({reason}): {e}; trying again at the next start");
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn the_sign_in_delay_comes_back() {
        // A key of its own: the real setting is not touched.
        let key = format!(r"Software\VictusSignInTest{}", std::process::id());
        let file = std::env::temp_dir().join(format!("victus-sign-in-{}.json", std::process::id()));
        for was in [Some(900), Some(0), None] {
            write(&key, Some(1)).unwrap(); // creates the key
            write(&key, was).unwrap();
            assert!(hold_in(&key, &file).unwrap().is_some());
            assert_eq!(read(&key), Ok(Some(NEVER)));
            // A second guard before the release keeps the first saved value.
            assert_eq!(hold_in(&key, &file), Ok(None));
            assert_eq!(release_in(&key, &file), Ok(true));
            assert_eq!(read(&key), Ok(was));
            assert_eq!(release_in(&key, &file), Ok(false));
        }
        // Never chosen by you: nothing is saved or changed.
        write(&key, Some(NEVER)).unwrap();
        assert_eq!(hold_in(&key, &file), Ok(None));
        assert_eq!(release_in(&key, &file), Ok(false));
        assert_eq!(read(&key), Ok(Some(NEVER)));
        // Changed by you during a guard: kept.
        write(&key, Some(900)).unwrap();
        hold_in(&key, &file).unwrap();
        write(&key, Some(60)).unwrap();
        assert_eq!(release_in(&key, &file), Ok(false));
        assert_eq!(read(&key), Ok(Some(60)));
        assert!(!file.exists());
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
    }
}
