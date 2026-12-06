//! Starting HWiNFO automatically (hwinfo_launch.go, 11.8.0 – 11.11.0).
//!
//! HWiNFO's license grants a limited right to use it and no right to redistribute it, so the
//! program does not bundle HWiNFO. It starts and closes the user's own installed copy, exactly
//! as a shortcut would, and uses its shared memory. It never modifies HWiNFO and never
//! restarts it to re-enable sharing after the free version's 12-hour limit: that limit
//! requires manual re-enabling, and the engine falls back instead.

/// Never start or close HWiNFO.
pub const HWINFO_MANUAL: i32 = 0;
/// Start when an adaptive game session begins; close it when the session ends.
pub const HWINFO_WITH_GAMES: i32 = 1;
/// Start with this program; close it on Exit completely.
pub const HWINFO_WITH_APP: i32 = 2;
pub const HWINFO_START_LABELS: [&str; 3] = ["Manually", "With games", "With this app"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwinfoEvent {
    AppStart,
    ModeChanged,
    SessionStart,
    SessionEnd,
    AppExit,
}

pub fn is_hwinfo_process(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("hwinfo") && n.ends_with(".exe")
}

/// What to do on an event. `running`: an HWiNFO process exists; `owned`: this program started
/// the HWiNFO process that is still running. Only an instance this program started is ever
/// closed, and a running HWiNFO is never restarted. Returns (start, stop).
pub fn hwinfo_plan(mode: i32, ev: HwinfoEvent, running: bool, owned: bool) -> (bool, bool) {
    match ev {
        HwinfoEvent::AppStart | HwinfoEvent::ModeChanged => (mode == HWINFO_WITH_APP && !running, false),
        HwinfoEvent::SessionStart => (mode == HWINFO_WITH_GAMES && !running, false),
        HwinfoEvent::SessionEnd => (false, mode == HWINFO_WITH_GAMES && owned),
        HwinfoEvent::AppExit => (false, owned),
    }
}

/// The file name of a Windows or slash path.
pub fn win_base(p: &str) -> &str {
    p.rfind(['\\', '/']).map_or(p, |i| &p[i + 1..])
}

/// The executable to start. A location the user chose comes first while that file exists;
/// otherwise the copy running now (its location is current, including portable copies), then
/// the remembered one, then installed locations. Only existing HWiNFO executables qualify.
pub fn choose_hwinfo_path(running: &str, remembered: &str, chosen: bool, installed: &[String], exists: impl Fn(&str) -> bool) -> String {
    let order = if chosen { [remembered, running] } else { [running, remembered] };
    order
        .into_iter()
        .chain(installed.iter().map(String::as_str))
        .find(|p| !p.is_empty() && is_hwinfo_process(win_base(p)) && exists(p))
        .unwrap_or("")
        .to_string()
}

pub fn valid_hwinfo_start(mode: i32) -> bool {
    (HWINFO_MANUAL..=HWINFO_WITH_APP).contains(&mode)
}

/// Test HWiNFO start (11.10.0): start the user's HWiNFO as Start HWiNFO does, wait up to 30 s
/// for its sensor data, report, and close the copy it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwinfoTestResult {
    AlreadySharing,
    AlreadyNotSharing,
    NotFound,
    StartFailed,
    SharedAfter,
    NoData,
    ClosedEarly,
}

pub const HWINFO_TEST_WAIT: u32 = 30; // seconds

pub fn hwinfo_test_message(r: HwinfoTestResult, path: &str, secs: u32, err_text: &str) -> (bool, String) {
    use HwinfoTestResult::*;
    match r {
        AlreadySharing => (true, "HWiNFO is already running and sharing its sensor data, so the program can use it. It never starts a second copy; to test starting it, close HWiNFO and press Test HWiNFO start again.".into()),
        AlreadyNotSharing => (false, "HWiNFO is already running but is not sharing its sensor data. In its settings turn on Shared Memory Support, then restart HWiNFO.".into()),
        NotFound if !path.is_empty() => (false, format!("HWiNFO is no longer at {path} (it may have been moved). Press Choose HWiNFO... and select HWiNFO64.exe in its new folder.")),
        NotFound => (false, "HWiNFO was not found. Press Choose HWiNFO... and select HWiNFO64.exe, or install it from hwinfo.com (free for personal use).".into()),
        StartFailed => (false, format!("Windows could not start HWiNFO ({path}): {err_text}")),
        SharedAfter => (true, format!("The program started HWiNFO ({path}) and received its sensor data after {secs} seconds. Automatic start works.")),
        NoData => (false, format!("The program started HWiNFO ({path}), but no sensor data arrived within {HWINFO_TEST_WAIT} seconds. In HWiNFO's settings turn on Shared Memory Support and Sensors-only, and turn off the welcome screen, so it starts silently and shares its data.")),
        ClosedEarly => (false, "HWiNFO closed before sharing any data. If it showed a window or a question, choose Sensors-only and Shared Memory Support there, then test again.".into()),
    }
}

/// A file chosen with Choose HWiNFO... is accepted only if it is an existing HWiNFO executable.
pub fn check_hwinfo_choice(path: &str, exists: impl Fn(&str) -> bool) -> Result<(), String> {
    if path.is_empty() {
        Err("no file was selected".into())
    } else if !is_hwinfo_process(win_base(path)) {
        Err(format!("{} is not HWiNFO: select HWiNFO64.exe", win_base(path)))
    } else if !exists(path) {
        Err(format!("{path} does not exist"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HwinfoEvent::*;

    #[test]
    fn hwinfo_plan_cases() {
        for (mode, ev, running, owned, start, stop) in [
            (HWINFO_MANUAL, AppStart, false, false, false, false),
            (HWINFO_WITH_APP, AppStart, false, false, true, false),
            (HWINFO_WITH_APP, AppStart, true, false, false, false), // already running: never a second copy
            (HWINFO_WITH_GAMES, AppStart, false, false, false, false),
            (HWINFO_WITH_GAMES, SessionStart, false, false, true, false),
            (HWINFO_WITH_GAMES, SessionStart, true, false, false, false),
            (HWINFO_WITH_APP, SessionStart, false, false, false, false), // the user closed it: respect that
            (HWINFO_MANUAL, SessionStart, false, false, false, false),
            (HWINFO_WITH_GAMES, SessionEnd, true, true, false, true),
            (HWINFO_WITH_GAMES, SessionEnd, true, false, false, false), // the user's own HWiNFO stays open
            (HWINFO_WITH_APP, SessionEnd, true, true, false, false),
            (HWINFO_MANUAL, AppExit, true, true, false, true), // started under an earlier mode: closed on exit
            (HWINFO_WITH_APP, AppExit, true, true, false, true),
            (HWINFO_WITH_GAMES, AppExit, true, false, false, false),
            (HWINFO_WITH_APP, ModeChanged, false, false, true, false),
            (HWINFO_MANUAL, ModeChanged, true, true, false, false), // switching to Manually never closes it
        ] {
            assert_eq!(hwinfo_plan(mode, ev, running, owned), (start, stop), "{mode} {ev:?} {running} {owned}");
        }
        assert!(!valid_hwinfo_start(3) && !valid_hwinfo_start(-1) && valid_hwinfo_start(HWINFO_WITH_APP));
    }

    fn files<'a>(list: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
        move |p: &str| list.contains(&p)
    }

    #[test]
    fn choose_hwinfo_path_cases() {
        let have = [r"D:\Tools\HWiNFO\HWiNFO64.EXE", r"C:\Program Files\HWiNFO64\HWiNFO64.EXE", r"C:\Windows\notepad.exe"];
        let installed = vec![r"C:\Program Files (x86)\HWiNFO64\HWiNFO64.EXE".to_string(), r"C:\Program Files\HWiNFO64\HWiNFO64.EXE".to_string()];
        for (running, remembered, want) in [
            (r"D:\Tools\HWiNFO\HWiNFO64.EXE", r"C:\Program Files\HWiNFO64\HWiNFO64.EXE", r"D:\Tools\HWiNFO\HWiNFO64.EXE"), // a running portable copy wins
            ("", r"D:\Tools\HWiNFO\HWiNFO64.EXE", r"D:\Tools\HWiNFO\HWiNFO64.EXE"),
            ("", r"E:\gone\HWiNFO64.EXE", r"C:\Program Files\HWiNFO64\HWiNFO64.EXE"),
            ("", r"C:\Windows\notepad.exe", r"C:\Program Files\HWiNFO64\HWiNFO64.EXE"), // only HWiNFO executables
        ] {
            assert_eq!(choose_hwinfo_path(running, remembered, false, &installed, files(&have)), want);
        }
        assert_eq!(choose_hwinfo_path("", "", false, &[r"C:\nowhere\HWiNFO64.EXE".to_string()], files(&have)), "");
        assert_eq!((win_base(r"C:\a\b\HWiNFO64.EXE"), win_base("x/y.exe"), win_base("z.exe")), ("HWiNFO64.EXE", "y.exe", "z.exe"));
    }

    #[test]
    fn hwinfo_test_messages() {
        use HwinfoTestResult::*;
        let exe = r"C:\Tools\HWiNFO\HWiNFO64.EXE";
        for (r, ok, want) in [
            (AlreadySharing, true, "never starts a second copy".to_string()),
            (AlreadyNotSharing, false, "Shared Memory Support".to_string()),
            (NotFound, false, format!("no longer at {exe}")),
            (StartFailed, false, format!("could not start HWiNFO ({exe}): access denied")),
            (SharedAfter, true, "after 7 seconds. Automatic start works.".to_string()),
            (NoData, false, "within 30 seconds".to_string()),
            (ClosedEarly, false, "closed before sharing".to_string()),
        ] {
            let (got_ok, msg) = hwinfo_test_message(r, exe, 7, "access denied");
            assert!(got_ok == ok && msg.contains(&want), "{r:?}: {msg}");
        }
    }

    /// A location the user chose wins over a copy running elsewhere, as long as it exists.
    /// (The check-report and waitReason parts of this Go test are in hwinfo_check.rs.)
    #[test]
    fn chosen_hwinfo_location() {
        let have = [r"D:\New\HWiNFO\HWiNFO64.exe", r"C:\Users\x\Downloads\hwi_860\HWiNFO64.exe", r"C:\Windows\notepad.exe"];
        let (chosen, other) = (r"D:\New\HWiNFO\HWiNFO64.exe", r"C:\Users\x\Downloads\hwi_860\HWiNFO64.exe");
        assert_eq!(choose_hwinfo_path(other, chosen, true, &[], files(&have)), chosen, "chosen location must come first");
        assert_eq!(choose_hwinfo_path(other, chosen, false, &[], files(&have)), other, "without a choice the running copy comes first");
        assert_eq!(choose_hwinfo_path(other, r"E:\moved\HWiNFO64.exe", true, &[], files(&have)), other, "a chosen file that no longer exists must not block the others");
        for (path, want) in [("", "no file was selected"), (r"C:\Windows\notepad.exe", "notepad.exe is not HWiNFO"), (r"E:\moved\HWiNFO64.exe", "does not exist")] {
            let e = check_hwinfo_choice(path, files(&have)).unwrap_err();
            assert!(e.contains(want), "{path}: {e}");
        }
        assert_eq!(check_hwinfo_choice(chosen, files(&have)), Ok(()));
        let (_, msg) = hwinfo_test_message(HwinfoTestResult::NotFound, r"E:\moved\HWiNFO64.exe", 0, "");
        assert!(msg.contains(r"no longer at E:\moved") && msg.contains("Choose HWiNFO"));
        let (_, msg) = hwinfo_test_message(HwinfoTestResult::NotFound, "", 0, "");
        assert!(msg.contains("Choose HWiNFO") && msg.contains("hwinfo.com"));
    }
}
