//! Game profiles (auto_profile_policy.go): the AC values a game session applies, the journal
//! that restores them, and which game wins when several start together. Only AC policy
//! indices are touched; EPP is opt-in (-1 leaves both classes untouched).

use super::adaptive::{coupled_epp, secondary_cap};
use super::auto_cpu::AutoCpuState;
use super::{Ms, SECOND};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The settings of a profile, as settings.json stores them (Go field names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoProfileConfig {
    #[serde(rename = "Cap")]
    pub cap: u32,
    #[serde(rename = "Boost")]
    pub boost: u32,
    #[serde(rename = "EPP")]
    pub epp: i32,
    #[serde(rename = "RestorePrevious")]
    pub restore_previous: bool,
    #[serde(rename = "DelaySeconds")]
    pub delay_seconds: i32,
    #[serde(rename = "Notifications")]
    pub notifications: bool,
    /// 0 = inherit EPP; -1 = leave class 1 unchanged; positive = separate EPP.
    #[serde(rename = "Class1EPP")]
    pub class1_epp: i32,
    /// 0 = same cap; 1 = unlimited; otherwise MHz.
    #[serde(rename = "Class1Cap")]
    pub class1_cap: u32,
    #[serde(rename = "Adaptive")]
    pub adaptive: bool,
    #[serde(rename = "TargetTemp")]
    pub target_temp: i32,
    #[serde(rename = "Floor")]
    pub floor: u32,
    /// 0 = off; 65 or 80 = adaptive mode may raise EPP up to this value.
    #[serde(rename = "EPPAssist")]
    pub epp_assist: i32,
}

impl Default for AutoProfileConfig {
    fn default() -> Self {
        default_auto_profile()
    }
}

pub fn default_auto_profile() -> AutoProfileConfig {
    AutoProfileConfig {
        cap: 3800,
        boost: 2,
        epp: -1,
        restore_previous: false,
        delay_seconds: 20,
        notifications: true,
        class1_epp: 0,
        class1_cap: 0,
        adaptive: false,
        target_temp: 0,
        floor: 0,
        epp_assist: 0,
    }
}

pub const CLASS_CAPS: [u32; 17] = [0, 1, 4200, 4100, 4000, 3900, 3800, 3700, 3600, 3500, 3400, 3300, 3200, 3100, 3000, 2900, 2800];
pub const AUTO_CAPS: [u32; 16] = [4200, 4100, 4000, 3900, 3800, 3700, 3600, 3500, 3400, 3300, 3200, 3100, 3000, 2900, 2800, 0];
pub const AUTO_BOOSTS: [u32; 3] = [2, 3, 0];
pub const AUTO_EPPS: [i32; 4] = [-1, 50, 65, 80];
pub const AUTO_DELAYS: [i32; 5] = [5, 10, 20, 30, 60];
pub const EPP_ASSISTS: [i32; 3] = [0, 65, 80];
pub const MIN_ADAPTIVE_FLOOR: u32 = 2600;

impl AutoProfileConfig {
    /// 5 when any EPP value is read or written: an EPP choice, a separate class 1 EPP, or EPP
    /// assist (which needs the original EPP values to restore them).
    pub fn key_count(&self) -> usize {
        if self.epp >= 0 || self.class1_epp > 0 || (self.adaptive && self.epp_assist > 0) {
            5
        } else {
            3
        }
    }

    pub fn valid(&self) -> bool {
        (self.class1_cap == 0 || self.class1_cap == 1 || CLASS_CAPS.contains(&self.class1_cap))
            && (self.class1_epp == 0 || self.class1_epp == -1 || AUTO_EPPS.contains(&self.class1_epp))
            && (!self.adaptive
                || (self.class1_cap != 1
                    && self.cap >= 2800
                    && self.boost != 0
                    && (75..=88).contains(&self.target_temp)
                    && self.floor >= MIN_ADAPTIVE_FLOOR
                    && self.floor <= self.cap))
            && EPP_ASSISTS.contains(&self.epp_assist)
            && AUTO_CAPS.contains(&self.cap)
            && AUTO_BOOSTS.contains(&self.boost)
            && AUTO_EPPS.contains(&self.epp)
            && AUTO_DELAYS.contains(&self.delay_seconds)
    }
}

/// A game session as auto-cpu-session.json journals it (Go field names): the values before,
/// during and after, so a crash or a power cut can still restore them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoProfileSession {
    #[serde(default, rename = "LastApplied", skip_serializing_if = "Option::is_none")]
    pub previous_target: Option<[u32; 5]>,
    #[serde(rename = "Game")]
    pub game: String,
    #[serde(rename = "Before")]
    pub before: [u32; 5],
    #[serde(rename = "Target")]
    pub target: [u32; 5],
    #[serde(rename = "Restore")]
    pub restore: [u32; 5],
    #[serde(rename = "Count")]
    pub count: i32,
    #[serde(rename = "DelaySeconds")]
    pub delay_seconds: i32,
    #[serde(rename = "Notifications")]
    pub notifications: bool,
    #[serde(rename = "Adaptive")]
    pub adaptive: bool,
    #[serde(rename = "Upper")]
    pub upper: u32,
    #[serde(rename = "Floor")]
    pub floor: u32,
    #[serde(rename = "Class1Upper")]
    pub class1_upper: u32,
    #[serde(rename = "TargetTemp")]
    pub target_temp: i32,
    #[serde(rename = "Linked")]
    pub linked: bool,
    /// EPP assist (11.6.0): EPP rises from EPPBase toward EPPAssist as the cap falls.
    #[serde(rename = "EPPAssist")]
    pub epp_assist: u32,
    #[serde(rename = "EPPBase")]
    pub epp_base: u32,
    #[serde(rename = "EPPBase1")]
    pub epp_base1: u32,
    /// Class 1 EPP follows the assist too.
    #[serde(rename = "EPPClass1")]
    pub epp_class1: bool,
}

pub fn new_auto_session(c: &AutoProfileConfig, before: [u32; 5]) -> AutoProfileSession {
    let mut s = AutoProfileSession {
        before,
        target: before,
        restore: before,
        count: c.key_count() as i32,
        delay_seconds: c.delay_seconds,
        notifications: c.notifications,
        ..Default::default()
    };
    s.target[0] = c.cap;
    s.target[1] = c.cap;
    s.target[2] = c.boost;
    if c.class1_cap == 1 {
        s.target[1] = 0;
    } else if c.class1_cap > 1 {
        s.target[1] = c.class1_cap;
    }
    s.adaptive = c.adaptive;
    s.upper = c.cap;
    s.floor = c.floor;
    s.target_temp = c.target_temp;
    s.linked = c.class1_cap == 0;
    s.class1_upper = s.target[1];
    if !c.restore_previous {
        s.restore[0] = 0;
        s.restore[1] = 0;
        s.restore[2] = 2;
    }
    if c.epp >= 0 {
        s.target[3] = c.epp as u32;
        if c.class1_epp == 0 {
            s.target[4] = c.epp as u32;
        }
    }
    if c.class1_epp > 0 {
        s.target[4] = c.class1_epp as u32;
    }
    if c.adaptive && c.epp_assist > 0 {
        s.epp_assist = c.epp_assist as u32;
        s.epp_base = s.target[3];
        s.epp_base1 = s.target[4];
        s.epp_class1 = c.class1_epp != -1;
    }
    s
}

impl AutoProfileSession {
    /// The AC values for a class 0 cap: the class 1 cap follows the same absolute reduction,
    /// and with EPP assist the EPP values follow the cap.
    pub fn plan(&self, cap: u32) -> [u32; 5] {
        let mut v = self.target;
        v[0] = cap;
        v[1] = secondary_cap(self.upper, self.class1_upper, self.floor, cap);
        if self.epp_assist > 0 {
            v[3] = coupled_epp(self.epp_base, self.epp_assist, self.upper, cap);
            if self.epp_class1 {
                v[4] = coupled_epp(self.epp_base1, self.epp_assist, self.upper, cap);
            }
        }
        v
    }

    pub fn valid(&self) -> bool {
        if self.adaptive
            && (self.class1_upper < 2800
                || self.class1_upper > 4200
                || self.target[1] > self.class1_upper
                || self.target[1] < MIN_ADAPTIVE_FLOOR
                || self.floor < MIN_ADAPTIVE_FLOOR
                || self.upper > 4200
                || self.floor > self.upper
                || self.target[0] < self.floor
                || self.target[0] > self.upper
                || !(75..=88).contains(&self.target_temp))
        {
            return false;
        }
        if self.epp_assist > 0
            && (!self.adaptive || self.count != 5 || (self.epp_assist != 65 && self.epp_assist != 80) || self.epp_base > 100 || self.epp_base1 > 100)
        {
            return false;
        }
        if (self.count != 3 && self.count != 5) || !AUTO_DELAYS.contains(&self.delay_seconds) {
            return false;
        }
        [self.before, self.target, self.restore, self.previous_target.unwrap_or(self.target)]
            .iter()
            .all(|v| v[2] <= 6 && v[0] <= 10_000 && v[1] <= 10_000 && !(self.count == 5 && (v[3] > 100 || v[4] > 100)))
    }
}

impl AutoCpuState {
    /// Ready to restore after `delay` seconds of continuous absence; a game resets the wait.
    pub fn ready(&mut self, now: Ms, found: bool, delay: i32) -> bool {
        if found {
            self.idle_since = None;
            return true;
        }
        let since = *self.idle_since.get_or_insert(now);
        now - since >= delay as Ms * SECOND
    }
}

/// Where profile values live (the power plan on Windows, a mock in tests).
pub trait ProfileStore {
    fn read_profile(&mut self, count: usize) -> Result<[u32; 5], String>;
    fn write_profile(&mut self, index: usize, value: u32) -> Result<(), String>;
    fn activate(&mut self) -> Result<(), String>;
}

/// A transaction with rollback over the explicitly selected keys only.
pub fn apply_profile(p: &mut dyn ProfileStore, count: usize, target: [u32; 5]) -> Result<(), String> {
    if count != 3 && count != 5 {
        return Err("invalid profile key count".into());
    }
    let old = p.read_profile(count)?;
    if old == target {
        return Ok(());
    }
    let rollback = |p: &mut dyn ProfileStore, cause: String| -> String {
        let mut failed = false;
        for (i, v) in old.iter().enumerate().take(count) {
            failed |= p.write_profile(i, *v).is_err();
        }
        failed |= p.activate().is_err();
        failed |= !p.read_profile(count).is_ok_and(|got| got == old);
        if failed {
            format!("{cause}; rollback incomplete; recovery saved")
        } else {
            format!("{cause}; previous values restored")
        }
    };
    for i in 0..count {
        if target[i] != old[i] {
            if let Err(e) = p.write_profile(i, target[i]) {
                return Err(rollback(p, e));
            }
        }
    }
    if let Err(e) = p.activate() {
        return Err(rollback(p, e));
    }
    match p.read_profile(count) {
        Err(e) => Err(rollback(p, e)),
        Ok(actual) if actual != target => Err(rollback(p, "profile verification mismatch".into())),
        Ok(_) => Ok(()),
    }
}

/// When several games begin together, the strongest cap wins; equal caps go by name. Once a
/// session begins, its configuration is frozen until it ends.
pub fn choose_game(names: &[String], global: &AutoProfileConfig, overrides: &BTreeMap<String, AutoProfileConfig>) -> String {
    let mut best = String::new();
    let mut score = 0u32;
    for n in names {
        let c = overrides.get(n).filter(|v| v.valid()).unwrap_or(global);
        let rank = if c.cap == 0 { 10_001 } else { c.cap };
        if best.is_empty() || rank < score || (rank == score && *n < best) {
            best = n.clone();
            score = rank;
        }
    }
    best
}

pub fn game_profile(name: &str, global: &AutoProfileConfig, overrides: &BTreeMap<String, AutoProfileConfig>) -> AutoProfileConfig {
    *overrides.get(name).filter(|c| c.valid()).unwrap_or(global)
}

/// The CPU cap in MHz during a render or other heavy work. 3000 left a load on every core at
/// 91 to 98 C; 2600 held it at 66 C with no less work done, as a CPU at 97 C slows itself (15.12.0).
pub const RENDER_CAP: u32 = 2600;

/// The profile while a render runs: the global one, held at `RENDER_CAP`. Fixed, as the
/// adaptive engine needs a game and HWiNFO. A pause between two frames must not end it.
pub fn render_profile(global: &AutoProfileConfig) -> AutoProfileConfig {
    AutoProfileConfig {
        cap: RENDER_CAP,
        class1_cap: 0,
        adaptive: false,
        epp_assist: 0,
        delay_seconds: global.delay_seconds.max(20),
        ..*global
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_render_is_held_lower_and_steady() {
        for (cap, class1) in [(3500, 0), (2800, 3500), (0, 1)] {
            let g = AutoProfileConfig { cap, class1_cap: class1, delay_seconds: 5, ..default_auto_profile() };
            let r = render_profile(&g);
            let s = new_auto_session(&r, [0, 0, 2, 0, 0]);
            assert!(s.valid() && !r.adaptive && r.delay_seconds == 20);
            assert_eq!(s.target[..2], [2600, 2600]);
        }
    }

    #[test]
    fn auto_config_defaults() {
        let mut c = default_auto_profile();
        assert!(c.valid() && c.cap == 3800 && c.epp == -1 && c.notifications);
        c.epp = 101;
        assert!(!c.valid(), "accepted invalid EPP");
    }

    #[test]
    fn session_restore_modes() {
        let b = [4200, 4000, 3, 17, 34];
        let mut c = default_auto_profile();
        c.epp = 65;
        let s = new_auto_session(&c, b);
        assert!(s.valid() && s.count == 5, "{s:?}");
        assert_eq!((s.target, s.restore), ([3800, 3800, 2, 65, 65], [0, 0, 2, 17, 34]));
        c.restore_previous = true;
        let s = new_auto_session(&c, b);
        assert_eq!(s.restore, b);
        let mut r: AutoProfileSession = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(r, s);
        r.count = 6;
        assert!(!r.valid(), "bad journal");
    }

    #[test]
    fn session_no_epp() {
        assert_eq!(new_auto_session(&default_auto_profile(), [0, 0, 2, 0, 0]).count, 3);
    }

    #[test]
    fn configured_delay() {
        let mut s = AutoCpuState::default();
        let n: Ms = 1_000_000;
        assert!(!s.ready(n, false, 5) && !s.ready(n + 4 * SECOND, false, 5) && s.ready(n + 5 * SECOND, false, 5), "wrong delay");
        s.ready(n + 6 * SECOND, true, 5);
        assert!(!s.ready(n + 7 * SECOND, false, 5), "absence not reset");
    }

    #[test]
    fn per_game_profile() {
        let c = default_auto_profile();
        let quiet = AutoProfileConfig { cap: 3300, ..c };
        let m = BTreeMap::from([("rdr2.exe".to_string(), quiet)]);
        assert_eq!(game_profile("rdr2.exe", &c, &m), quiet);
        assert_eq!(game_profile("other.exe", &c, &m), c);
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(choose_game(&names(&["other.exe", "rdr2.exe"]), &c, &m), "rdr2.exe");
        assert_eq!(choose_game(&names(&["b.exe", "a.exe"]), &c, &m), "a.exe");
    }

    #[derive(Default)]
    pub struct MockProfile {
        pub v: [u32; 5],
        pub fail: Option<usize>,
        pub failed: bool,
        pub writes: Vec<usize>,
        pub fail_activate: bool,
    }

    impl ProfileStore for MockProfile {
        fn read_profile(&mut self, n: usize) -> Result<[u32; 5], String> {
            let mut v = self.v;
            for x in v.iter_mut().skip(n) {
                *x = 0;
            }
            Ok(v)
        }
        fn write_profile(&mut self, i: usize, v: u32) -> Result<(), String> {
            self.writes.push(i);
            if Some(i) == self.fail && !self.failed {
                self.failed = true;
                return Err("write failed".into());
            }
            self.v[i] = v;
            Ok(())
        }
        fn activate(&mut self) -> Result<(), String> {
            if self.fail_activate {
                self.fail_activate = false;
                return Err("activation failed".into());
            }
            Ok(())
        }
    }

    #[test]
    fn profile_transaction() {
        let original = [0, 0, 2, 20, 30];
        let mut m = MockProfile { v: original, ..Default::default() };
        let c = AutoProfileConfig { epp: 65, ..default_auto_profile() };
        let s = new_auto_session(&c, original);
        assert_eq!(apply_profile(&mut m, s.count as usize, s.target), Ok(()));
        assert_eq!(m.v, s.target);
        assert_eq!(apply_profile(&mut m, s.count as usize, s.restore), Ok(()));
        assert_eq!(m.v, original);
    }

    #[test]
    fn profile_rollback_epp() {
        let original = [0, 0, 2, 20, 30];
        let c = AutoProfileConfig { epp: 65, ..default_auto_profile() };
        let s = new_auto_session(&c, original);
        let mut m = MockProfile { v: original, fail: Some(4), ..Default::default() };
        assert!(apply_profile(&mut m, s.count as usize, s.target).is_err());
        assert_eq!(m.v, original);
        let mut m = MockProfile { v: original, fail_activate: true, ..Default::default() };
        assert!(apply_profile(&mut m, s.count as usize, s.target).is_err());
        assert_eq!(m.v, original);
    }

    #[test]
    fn profile_untouched_epp() {
        let mut m = MockProfile { v: [0, 0, 2, 20, 30], ..Default::default() };
        let s = new_auto_session(&default_auto_profile(), [0, 0, 2, 0, 0]);
        assert_eq!(apply_profile(&mut m, s.count as usize, s.target), Ok(()));
        assert_eq!((m.v[3], m.v[4]), (20, 30));
        assert!(m.writes.iter().all(|&i| i < 3), "wrote EPP");
    }

    /// Go's settings files load as they are (field names, EPP spellings, the session journal).
    #[test]
    fn reads_the_go_programs_json() {
        let cfg: AutoProfileConfig = serde_json::from_str(r#"{ "Cap": 3500, "Boost": 2, "EPP": -1, "RestorePrevious": false, "DelaySeconds": 20,
            "Notifications": true, "Class1EPP": 0, "Class1Cap": 0, "Adaptive": true, "TargetTemp": 78, "Floor": 2800, "EPPAssist": 0 }"#).unwrap();
        assert_eq!(cfg, AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() });
        assert!(cfg.valid());
        let ses: AutoProfileSession = serde_json::from_str(r#"{ "Game": "rdr2.exe", "Before": [0,0,2,0,0], "Target": [2800,2800,2,0,0], "Restore": [0,0,2,0,0],
            "Count": 3, "DelaySeconds": 20, "Notifications": true, "Adaptive": true, "Upper": 3500, "Floor": 2800,
            "Class1Upper": 3500, "TargetTemp": 78, "Linked": true, "EPPAssist": 0, "EPPBase": 0, "EPPBase1": 0, "EPPClass1": false }"#).unwrap();
        assert!(ses.valid() && ses.game == "rdr2.exe" && ses.target[0] == 2800 && ses.linked);
        let back = serde_json::to_value(&ses).unwrap();
        for key in ["Game", "Before", "Target", "Restore", "Count", "Class1Upper", "EPPAssist", "EPPBase1", "EPPClass1"] {
            assert!(back.get(key).is_some(), "{key}");
        }
    }
}
