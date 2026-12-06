//! Turning the display off through Windows' display timeout (12.0.3).
//!
//! On a Modern Standby PC, turning the display off directly (SC_MONITORPOWER) is taken as a
//! request to sleep: Windows enters standby within a second or two, even with a keep-awake
//! request, and the guard ends on the suspend notification. Any wake source then turns the
//! screen on again (a USB device, the charger), with nothing guarding it. Windows' own display
//! timeout (VIDEOIDLE, in seconds) turns the display off without sleeping. So for the guard it
//! is set to IDLE_OFF_SECONDS on the active plan, and Windows also turns the display off again
//! by itself a second after anything that wakes it without input. The values it had are kept
//! in display-timeout.json until they are written back, so they survive a crash.
//!
//! 12.0.4: the display goes off without ever stopping your work. With "keep the PC awake" on,
//! the guard never turns the display off directly on such a PC (that is a sleep), and sets
//! "Sleep after" and "System unattended sleep timeout" to never while it is on, so Windows does
//! not sleep on battery or after an unattended wake either. A program that keeps the screen on
//! (a game, a video) holds a display request; the guard asks Windows to ignore those requests
//! from that program while it is on (`powercfg /requestsoverride`), and removes the override
//! afterwards. All of it is written back from display-timeout.json.

use super::Ms;
use serde::{Deserialize, Serialize};

/// The display timeout while a guard has the display off.
pub const IDLE_OFF_SECONDS: u32 = 1;
/// When the display is still on this long after the timeout was set, the programs holding
/// display requests are looked up and overridden.
pub const IDLE_OFF_OVERRIDES: Ms = 3 * 1000;
/// When it is still on this long after, it is turned off directly, but only when the PC may
/// sleep (keep awake off): on a Modern Standby PC that is a sleep.
pub const IDLE_OFF_FALLBACK: Ms = 7 * 1000;
/// Written back when the saved value cannot be the user's: below this many seconds it is a
/// leftover of an interrupted guard (0 means never and is kept).
pub const MIN_RESTORABLE: u32 = 10;
pub const DEFAULT_AC: u32 = 600;
pub const DEFAULT_DC: u32 = 300;
/// Windows' defaults for "Sleep after" (Balanced) and the unattended sleep timeout, written
/// back when a guard's leftover is found without its saved values.
pub const DEFAULT_SLEEP_AC: u32 = 1800;
pub const DEFAULT_SLEEP_DC: u32 = 900;
pub const DEFAULT_UNATTENDED: u32 = 120;
/// Brightness written back when a guard's 0 % was left with nothing saved (12.0.7).
pub const DEFAULT_BRIGHTNESS: u32 = 50;

/// The display timeouts to write back, and the plan they belong to; 12.0.4 adds the sleep
/// timeouts and the request overrides (absent in a 12.0.3 file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(rename = "Scheme")]
    pub scheme: String,
    #[serde(rename = "AC")]
    pub ac: u32,
    #[serde(rename = "DC")]
    pub dc: u32,
    #[serde(rename = "Sleep", default, skip_serializing_if = "Option::is_none")]
    pub sleep: Option<SleepTimeouts>,
    /// Programs whose display requests Windows ignores while the guard is on.
    #[serde(rename = "Overrides", default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<String>,
    /// The display brightness, set to 0 while the screen is off so a moment Windows lights it
    /// shows nothing (12.0.7; absent before, and on a guard that has not dimmed).
    #[serde(rename = "Brightness", default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<Brightness>,
}

/// Display brightness in percent, on AC and on battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brightness {
    #[serde(rename = "AC")]
    pub ac: u32,
    #[serde(rename = "DC")]
    pub dc: u32,
}

/// "Sleep after" and "System unattended sleep timeout", in seconds (0 = never).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepTimeouts {
    #[serde(rename = "AC")]
    pub ac: u32,
    #[serde(rename = "DC")]
    pub dc: u32,
    #[serde(rename = "UnattendedAC")]
    pub unattended_ac: u32,
    #[serde(rename = "UnattendedDC")]
    pub unattended_dc: u32,
}

/// A display timeout worth writing back: `saved`, or `default` for a leftover of a guard.
pub fn restorable(saved: u32, default: u32) -> u32 {
    if saved != 0 && saved < MIN_RESTORABLE {
        default
    } else {
        saved
    }
}

/// What a re-off attempt does (see display_guard::reoff_retry_delay for when).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReoffStep {
    /// Turn the display off directly.
    Direct,
    /// Set the 1 s display timeout again; Windows turns the display off.
    Reassert,
    /// Also have Windows ignore the display requests of the programs holding one.
    Overrides,
}

/// Attempt `tries` (1 is 2 s after the wake). Through the display timeout: the second attempt
/// (4 s) overrides display requests, and from the fourth (12 s) the display is turned off
/// directly, but only when the PC may sleep (`keep_awake` off), since on a Modern Standby PC
/// that is a sleep.
pub fn reoff_step(idle: bool, keep_awake: bool, tries: u32) -> ReoffStep {
    if !idle {
        ReoffStep::Direct
    } else if tries == 2 {
        ReoffStep::Overrides
    } else if tries >= 4 && !keep_awake {
        ReoffStep::Direct
    } else {
        ReoffStep::Reassert
    }
}

/// The programs holding a display request, from `powercfg /requests`: the file names of the
/// [PROCESS] entries in its DISPLAY: section, once each, except `own` (this program).
pub fn display_request_processes(out: &str, own: &str) -> Vec<String> {
    let mut section = String::new();
    let mut names: Vec<String> = Vec::new();
    for line in out.lines().map(str::trim) {
        if line.ends_with(':') && line.len() > 1 && line[..line.len() - 1].chars().all(|c| c.is_ascii_uppercase()) {
            section = line[..line.len() - 1].to_string();
            continue;
        }
        let Some(path) = line.strip_prefix("[PROCESS]") else { continue };
        if section != "DISPLAY" {
            continue;
        }
        let name = path.trim().rsplit(['\\', '/']).next().unwrap_or("").trim().to_string();
        if !name.is_empty() && !name.eq_ignore_ascii_case(own) && !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names
}

/// The process names that already have a request override, from `powercfg /requestsoverride`.
pub fn process_overrides(out: &str) -> Vec<String> {
    let mut in_process = false;
    let mut names = Vec::new();
    for line in out.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            in_process = line.eq_ignore_ascii_case("[PROCESS]");
            continue;
        }
        if !in_process || line.is_empty() {
            continue;
        }
        // "chrome.exe DISPLAY SYSTEM": the request types follow the name.
        let mut words: Vec<&str> = line.split_whitespace().collect();
        while words.len() > 1 && words.last().is_some_and(|w| ["DISPLAY", "SYSTEM", "AWAYMODE", "EXECUTION"].contains(&w.to_ascii_uppercase().as_str())) {
            words.pop();
        }
        names.push(words.join(" "));
    }
    names
}

/// A GUID as text: "381b4222-f694-41f0-9685-ff5bb260df2e".
pub fn guid_text(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> String {
    let tail: String = d4[2..].iter().map(|b| format!("{b:02x}")).collect();
    format!("{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{tail}", d4[0], d4[1])
}

/// The parts of a GUID written by guid_text (any case, braces allowed).
pub fn parse_guid(s: &str) -> Option<(u32, u16, u16, [u8; 8])> {
    let s = s.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = s.split('-').collect();
    let lens: Vec<usize> = parts.iter().map(|p| p.len()).collect();
    if lens != [8, 4, 4, 4, 12] || !s.chars().all(|c| c == '-' || c.is_ascii_hexdigit()) {
        return None;
    }
    let tail = format!("{}{}", parts[3], parts[4]);
    let mut d4 = [0u8; 8];
    for (i, b) in d4.iter_mut().enumerate() {
        *b = u8::from_str_radix(&tail[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some((u32::from_str_radix(parts[0], 16).ok()?, u16::from_str_radix(parts[1], 16).ok()?, u16::from_str_radix(parts[2], 16).ok()?, d4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_round_trip() {
        let balanced = (0x381b4222, 0xf694, 0x41f0, [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e]);
        let text = guid_text(balanced.0, balanced.1, balanced.2, balanced.3);
        assert_eq!(text, "381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(parse_guid(&text), Some(balanced));
        assert_eq!(parse_guid("{381B4222-F694-41F0-9685-FF5BB260DF2E}"), Some(balanced));
        for bad in ["", "381b4222", "381b4222-f694-41f0-9685-ff5bb260df2", "381b4222-f694-41f0-9685-ff5bb260df2g", "381b4222f694-41f0-9685-ff5bb260df2e0"] {
            assert_eq!(parse_guid(bad), None, "{bad}");
        }
    }

    #[test]
    fn saved_timeouts() {
        let s = Saved { scheme: "381b4222-f694-41f0-9685-ff5bb260df2e".into(), ac: 600, dc: 300, sleep: None, overrides: Vec::new(), brightness: None };
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(json, r#"{"Scheme":"381b4222-f694-41f0-9685-ff5bb260df2e","AC":600,"DC":300}"#);
        assert_eq!(serde_json::from_str::<Saved>(&json).unwrap(), s);
        // Never (0) and real timeouts are written back; 1 s can only be a guard's leftover.
        for (saved, want) in [(0, 0), (60, 60), (MIN_RESTORABLE, MIN_RESTORABLE), (IDLE_OFF_SECONDS, DEFAULT_AC), (9, DEFAULT_AC)] {
            assert_eq!(restorable(saved, DEFAULT_AC), want, "{saved}");
        }
        // A 12.0.3 file (no sleep values, no overrides) still reads.
        let old: Saved = serde_json::from_str(r#"{"Scheme":"381b4222-f694-41f0-9685-ff5bb260df2e","AC":600,"DC":300}"#).unwrap();
        assert_eq!((old.sleep, old.overrides.len()), (None, 0));
        let full = Saved { sleep: Some(SleepTimeouts { ac: 1800, dc: 900, unattended_ac: 120, unattended_dc: 120 }), overrides: vec!["RDR2.exe".into()], ..s.clone() };
        let json = serde_json::to_string(&full).unwrap();
        assert_eq!(serde_json::from_str::<Saved>(&json).unwrap(), full);
        // 12.0.7: the brightness from before the guard dimmed it; a 12.0.6 file has none.
        assert_eq!(old.brightness, None);
        let dimmed = Saved { brightness: Some(Brightness { ac: 80, dc: 0 }), ..full };
        let json = serde_json::to_string(&dimmed).unwrap();
        assert!(json.ends_with(r#""Brightness":{"AC":80,"DC":0}}"#), "{json}");
        assert_eq!(serde_json::from_str::<Saved>(&json).unwrap(), dimmed);
    }

    #[test]
    fn reoff_steps() {
        use ReoffStep::*;
        let steps = |idle, keep| (1..=6).map(|t| reoff_step(idle, keep, t)).collect::<Vec<_>>();
        // Turning the display off directly is fine where it does not sleep.
        assert_eq!(steps(false, true), [Direct; 6]);
        // Through the display timeout, keeping the PC awake: never directly (it would sleep).
        assert_eq!(steps(true, true), [Reassert, Overrides, Reassert, Reassert, Reassert, Reassert]);
        // The PC may sleep: directly from the fourth attempt.
        assert_eq!(steps(true, false), [Reassert, Overrides, Reassert, Direct, Direct, Direct]);
    }

    #[test]
    fn programs_keeping_the_screen_on() {
        // powercfg /requests, as on the laptop (English Windows), with a game and a browser.
        let out = "DISPLAY:\r\n[PROCESS] \\Device\\HarddiskVolume3\\Games\\Red Dead Redemption 2\\RDR2.exe\r\n[PROCESS] \\Device\\HarddiskVolume3\\Program Files\\Google\\Chrome\\Application\\chrome.exe\r\nVideo Wake Lock\r\n\r\nSYSTEM:\r\n[PROCESS] \\Device\\HarddiskVolume3\\Program Files\\Victus Pointer Guard\\VictusPointerGuardV11.exe\r\n[PROCESS] \\Device\\HarddiskVolume3\\Steam\\steam.exe\r\n\r\nAWAYMODE:\r\nNone.\r\n\r\nEXECUTION:\r\nNone.\r\n\r\nPERFBOOST:\r\n[DRIVER] Legacy Kernel Caller\r\nPower Manager\r\n\r\nACTIVELOCKSCREEN:\r\nNone.\r\n";
        assert_eq!(display_request_processes(out, "VictusPointerGuardV11.exe"), ["RDR2.exe", "chrome.exe"]);
        // Only the DISPLAY section counts; this program and duplicates are left out.
        let own = "DISPLAY:\n[PROCESS] \\Device\\X\\victuspointerguardv11.exe\n[PROCESS] \\Device\\X\\a.exe\n[PROCESS] \\Device\\Y\\A.EXE\n[DRIVER] Some driver\nSYSTEM:\n[PROCESS] \\Device\\X\\b.exe\n";
        assert_eq!(display_request_processes(own, "VictusPointerGuardV11.exe"), ["a.exe"]);
        assert!(display_request_processes("DISPLAY:\nNone.\nSYSTEM:\nNone.\n", "x.exe").is_empty());
        // powercfg /requestsoverride lists the overrides already set.
        let list = "[SERVICE]\r\n\r\n[PROCESS]\r\nchrome.exe DISPLAY\r\nmy game.exe DISPLAY SYSTEM\r\n\r\n[DRIVER]\r\nRealtek Audio SYSTEM\r\n";
        assert_eq!(process_overrides(list), ["chrome.exe", "my game.exe"]);
        assert!(process_overrides("[SERVICE]\n\n[PROCESS]\n\n[DRIVER]\n").is_empty());
    }
}
