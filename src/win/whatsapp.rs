//! Keeps WhatsApp responsive while the PC is busy (15.8.0). In the background its processes can
//! run at Idle priority in Windows' efficiency mode, so any heavy work makes it wait: with 40
//! busy processes on the laptop, a small job in that state once took 3 s. At Above normal and
//! without efficiency mode it took 7 ms, as on an idle PC. While a listed game runs, Normal is
//! enough and the game keeps its share. Nothing is written to Windows: the changes end with the
//! WhatsApp process, and the first values go back when the switch goes off or Victus closes.

use crate::logf;
use crate::win::sys::{from_wide, last_error_text, Handle};
use std::collections::{BTreeSet, HashMap, HashSet};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::*;

pub const TIMER: usize = 16;
pub const EVERY: u32 = 5000;
const NAMES: [&str; 2] = ["whatsapp.root.exe", "whatsapp.exe"];

struct Proc {
    pid: u32,
    parent: u32,
    name: String,
}

/// WhatsApp and everything it started (its pages run in msedgewebview2.exe).
fn family(all: &[Proc]) -> Vec<u32> {
    let mut ids: Vec<u32> = all.iter().filter(|p| NAMES.contains(&p.name.as_str())).map(|p| p.pid).collect();
    let mut seen: HashSet<u32> = ids.iter().copied().collect();
    let mut i = 0;
    while i < ids.len() {
        let parent = ids[i];
        for p in all.iter().filter(|p| p.parent == parent && p.pid != 0) {
            if seen.insert(p.pid) {
                ids.push(p.pid);
            }
        }
        i += 1;
    }
    ids
}

fn rank(class: u32) -> u32 {
    match class {
        IDLE_PRIORITY_CLASS => 0,
        BELOW_NORMAL_PRIORITY_CLASS => 1,
        NORMAL_PRIORITY_CLASS => 2,
        ABOVE_NORMAL_PRIORITY_CLASS => 3,
        _ => 4, // High and Realtime are left alone
    }
}

/// The class a process should have: never below the one it came with.
fn wanted(first: u32, game: bool) -> u32 {
    let least = if game { NORMAL_PRIORITY_CLASS } else { ABOVE_NORMAL_PRIORITY_CLASS };
    if rank(first) > rank(least) {
        first
    } else {
        least
    }
}

fn processes() -> Option<Vec<Proc>> {
    let mut all = Vec::with_capacity(300);
    unsafe {
        let snap = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut e);
        while ok != 0 {
            all.push(Proc { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name: from_wide(&e.szExeFile).to_lowercase() });
            ok = Process32NextW(snap.0, &mut e);
        }
    }
    Some(all)
}

fn open(pid: u32) -> Option<(Handle, u64)> {
    unsafe {
        let h = Handle::new(OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
        let (mut born, mut a, mut b, mut c): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        if GetProcessTimes(h.0, &mut born, &mut a, &mut b, &mut c) == 0 {
            return None;
        }
        Some((h, ((born.dwHighDateTime as u64) << 32) | born.dwLowDateTime as u64))
    }
}

fn power(h: &Handle) -> Option<PROCESS_POWER_THROTTLING_STATE> {
    let mut s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: 0, StateMask: 0 };
    let ok = unsafe { GetProcessInformation(h.0, ProcessPowerThrottling, (&mut s as *mut PROCESS_POWER_THROTTLING_STATE).cast(), std::mem::size_of_val(&s) as u32) };
    (ok != 0).then_some(s)
}

fn set_power(h: &Handle, control: u32, state: u32) -> bool {
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: control, StateMask: state };
    unsafe { SetProcessInformation(h.0, ProcessPowerThrottling, (&s as *const PROCESS_POWER_THROTTLING_STATE).cast(), std::mem::size_of_val(&s) as u32) != 0 }
}

/// What a process had before Victus first changed it.
struct First {
    born: u64,
    class: u32,
    power: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct Keeper {
    kept: HashMap<u32, First>,
    /// Times a value had to be set again, so the log shows who keeps lowering it.
    again: u32,
    failed: bool,
}

impl Keeper {
    /// Raises WhatsApp's processes where needed. Returns how many are looked after.
    pub fn tick(&mut self, games: &BTreeSet<String>) -> usize {
        let Some(all) = processes() else { return self.kept.len() };
        let game = all.iter().any(|p| games.contains(&p.name));
        let ids = family(&all);
        self.kept.retain(|pid, _| ids.contains(pid));
        // WhatsApp starts and ends page processes all day: only the first look is logged.
        let first = self.kept.is_empty();
        let mut news = Vec::new();
        for pid in ids {
            let Some((h, born)) = open(pid) else { continue };
            let class = unsafe { GetPriorityClass(h.0) };
            if class == 0 {
                continue;
            }
            let now = power(&h);
            let eco = now.is_some_and(|s| s.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0);
            let known = self.kept.get(&pid).is_some_and(|f| f.born == born);
            if !known {
                self.kept.insert(pid, First { born, class, power: now.map(|s| (s.ControlMask, s.StateMask)) });
            }
            let want = wanted(self.kept[&pid].class, game);
            if known && (rank(class) < rank(NORMAL_PRIORITY_CLASS) || eco) {
                self.again += 1;
                if self.again <= 5 {
                    logf!("WhatsApp: process {pid} was lowered again (priority class 0x{class:X}, efficiency mode {eco}); raised");
                }
            }
            let mut ok = class == want || unsafe { SetPriorityClass(h.0, want) } != 0;
            // Explicitly off, so Windows does not choose efficiency mode for it later.
            if eco || !known {
                let (control, state) = now.map_or((0, 0), |s| (s.ControlMask, s.StateMask));
                ok &= set_power(&h, control | PROCESS_POWER_THROTTLING_EXECUTION_SPEED, state & !PROCESS_POWER_THROTTLING_EXECUTION_SPEED);
            }
            if !ok && !self.failed {
                self.failed = true;
                logf!("WhatsApp: process {pid} could not be raised: {}", last_error_text());
            }
            if !known {
                news.push(format!("{pid} 0x{class:X}{}", if eco { " efficiency" } else { "" }));
            }
        }
        if first && !news.is_empty() {
            logf!("WhatsApp kept responsive{}: {}", if game { " (a game runs: Normal)" } else { "" }, news.join(", "));
        }
        self.kept.len()
    }

    /// Puts the first values back.
    pub fn release(&mut self) {
        for (pid, f) in self.kept.drain() {
            if let Some((h, born)) = open(pid) {
                if born == f.born {
                    unsafe { SetPriorityClass(h.0, f.class) };
                    if let Some((control, state)) = f.power {
                        set_power(&h, control, state);
                    }
                }
            }
        }
        self.again = 0;
        self.failed = false;
    }
}

impl crate::win::app::App {
    pub fn whatsapp_tick(&mut self) {
        if self.saved.whatsapp_fast && self.saved.center.mode != crate::policy::center::Mode::Safe {
            self.whatsapp.tick(&self.game_names);
        } else {
            self.whatsapp.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatsapp_and_its_web_pages_only() {
        let p = |pid, parent, name: &str| Proc { pid, parent, name: name.into() };
        let all = [
            p(0, 0, "[system process]"),
            p(10, 4, "explorer.exe"),
            p(22, 21, "msedgewebview2.exe"),
            p(20, 10, "whatsapp.root.exe"),
            p(21, 20, "msedgewebview2.exe"),
            p(30, 10, "msedgewebview2.exe"),
            p(31, 10, "chrome.exe"),
        ];
        let mut ids = family(&all);
        ids.sort();
        assert_eq!(ids, [20, 21, 22]);
        assert!(family(&all[..2]).is_empty());
    }

    #[test]
    fn raised_but_never_lowered() {
        for (first, idle_pc, in_game) in [
            (IDLE_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS),
            (NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS),
            (ABOVE_NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS),
            (HIGH_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, HIGH_PRIORITY_CLASS),
        ] {
            assert_eq!((wanted(first, false), wanted(first, true)), (idle_pc, in_game));
        }
    }
}
