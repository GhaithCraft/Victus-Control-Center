//! Auto CPU (auto_cpu_policy.go): the game library, the enter/leave decision and the
//! session notices.

use super::thermal::ThermalValues;
use super::{Ms, SECOND};
use std::collections::BTreeSet;

pub const DEFAULT_GAMES: &str = "ACOdyssey.exe, FarCry5.exe, RDR2.exe, RE8.exe, ItTakesTwo.exe, TheWolfAmongUs.exe";

/// Executable names separated by , ; or new lines, lowercased; names only, .exe or .dat.
pub fn parse_games(raw: &str) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    for s in raw.split([',', ';', '\n', '\r']) {
        let s = s.trim().to_lowercase();
        if s.is_empty() {
            continue;
        }
        if s.len() > 259 || s.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || (!s.ends_with(".exe") && !s.ends_with(".dat")) {
            return Err(format!("Use executable names only, e.g. RDR2.exe: {s}"));
        }
        out.insert(s);
    }
    if out.len() > 100 {
        return Err("Enter at most 100 executable names".into());
    }
    Ok(out)
}

pub fn sorted_games(m: &BTreeSet<String>) -> Vec<String> {
    m.iter().cloned().collect()
}

/// Adds or removes one game; the library comes back sorted and lowercased.
pub fn change_game(raw: &str, name: &str, remove: bool) -> Result<String, String> {
    let mut m = parse_games(raw)?;
    let name = name.trim().to_lowercase();
    if name.is_empty() || name.contains([',', ';', '\r', '\n']) {
        return Err("Enter one executable name".into());
    }
    match parse_games(&name) {
        Ok(one) if one.len() == 1 => {}
        _ => return Err("Use one executable name, e.g. RDR2.exe".into()),
    }
    if remove {
        m.remove(&name);
    } else {
        m.insert(name);
    }
    if m.len() > 100 {
        return Err("At most 100 games".into());
    }
    Ok(sorted_games(&m).join(", "))
}

/// A game enters at once; full performance returns only after 20 s of continuous absence.
#[derive(Debug, Clone, Copy, Default)]
pub struct AutoCpuState {
    pub last_game: Option<Ms>,
    pub idle_since: Option<Ms>,
}

impl AutoCpuState {
    pub fn decide(&mut self, now: Ms, found: bool) -> (u32, bool) {
        if found {
            self.last_game = Some(now);
            self.idle_since = None;
            return (3800, true);
        }
        let since = *self.idle_since.get_or_insert(now);
        (0, now - since >= 20 * SECOND)
    }
}

/// Notices are session transitions, not periodic scans: call only after the requested values
/// were verified, so sleep, a transient scan error or a library edit cannot repeat them.
#[derive(Debug, Clone, Copy, Default)]
pub struct AutoNoticeState {
    pub gaming: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoNotice {
    None,
    Gaming,
    Restored,
}

impl AutoNoticeState {
    pub fn verified(&mut self, target: ThermalValues) -> AutoNotice {
        match target {
            [3800, 3800, 2] if !self.gaming => {
                self.gaming = true;
                AutoNotice::Gaming
            }
            [0, 0, 2] if self.gaming => {
                self.gaming = false;
                AutoNotice::Restored
            }
            _ => AutoNotice::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::thermal::tests::MockThermal;
    use crate::policy::thermal::{apply_thermal, thermal_preset};

    #[test]
    fn game_list() {
        let m = parse_games(" RDR2.exe ; farcry5.EXE, RDR2.exe").unwrap();
        assert!(m.len() == 2 && m.contains("rdr2.exe") && m.contains("farcry5.exe"));
        for s in [r"C:\game.exe", "*.exe", "game.txt"] {
            assert!(parse_games(s).is_err(), "{s}");
        }
    }

    #[test]
    fn auto_cpu() {
        let mut s = AutoCpuState::default();
        let now: Ms = 1_000_000;
        assert!(!s.decide(now, false).1, "early reset");
        assert_eq!(s.decide(now + 5 * SECOND, true), (3800, true));
        assert!(!s.decide(now + 10 * SECOND, false).1, "early restore");
        assert!(!s.decide(now + 25 * SECOND, false).1, "early restore");
        assert_eq!(s.decide(now + 30 * SECOND, false), (0, true));
        assert_eq!(s.decide(now + 31 * SECOND, true), (3800, true));
    }

    #[test]
    fn game_library() {
        let raw = change_game("RDR2.exe", "FarCry5.EXE", false).unwrap();
        assert_eq!(raw, "farcry5.exe, rdr2.exe");
        let raw = change_game(&raw, "FARCRY5.exe", false).unwrap();
        assert_eq!(raw, "farcry5.exe, rdr2.exe");
        let raw = change_game(&raw, "rdr2.exe", true).unwrap();
        assert_eq!(raw, "farcry5.exe");
        let raw = change_game(&raw, "farcry5.exe", true).unwrap();
        assert_eq!(raw, "");
        assert!(parse_games(&raw).unwrap().is_empty());
        for n in ["", "a.exe,b.exe", r"C:\a.exe", "*.exe"] {
            assert!(change_game(&raw, n, false).is_err(), "{n}");
        }
    }

    #[test]
    fn auto_notice_transitions() {
        let mut s = AutoNoticeState::default();
        let (def, game) = (thermal_preset(0).unwrap(), thermal_preset(3800).unwrap());
        use AutoNotice::*;
        for (i, (target, want)) in [(def, None), (game, Gaming), (game, None), (game, None), (def, Restored), (def, None), (game, Gaming), (def, Restored)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(s.verified(target), want, "step {i}");
        }
    }

    #[test]
    fn auto_notice_only_after_successful_apply() {
        let mut s = AutoNoticeState::default();
        let mut m = MockThermal { values: [0, 0, 2], fail_index: Some(1), ..Default::default() };
        let game = thermal_preset(3800).unwrap();
        assert!(apply_thermal(&mut m, game).is_err(), "expected failed write");
        assert!(!s.gaming, "failed write must not mark session");
        assert_eq!(apply_thermal(&mut m, game), Ok(()));
        assert_eq!(s.verified(game), AutoNotice::Gaming);
        let def = thermal_preset(0).unwrap();
        m.failed = false;
        assert!(apply_thermal(&mut m, def).is_err(), "expected failed restore");
        assert!(s.gaming, "failed restore must retain session");
        assert_eq!(apply_thermal(&mut m, def), Ok(()));
        assert_eq!(s.verified(def), AutoNotice::Restored);
    }
}
