//! The program's settings (ui.go: settings, loadSettings, saveSettings) in
//! %LOCALAPPDATA%\VictusPointerGuardV11\settings.json, with the Go field names, so 11.11.x and
//! 12.x read each other's files.

use crate::policy::auto_cpu::DEFAULT_GAMES;
use crate::policy::auto_profile::{default_auto_profile, AutoProfileConfig};
use crate::policy::builtin_sensors::SensorCalibration;
use crate::policy::hwinfo_launch::{valid_hwinfo_start, HWINFO_MANUAL, HWINFO_WITH_GAMES};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FC5: &str = "farcry5.exe";

/// Only two per-game entries are changed. Retain absence as distinct from
/// a copy of the global profile, so Undo also restores inheritance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FarCryBackup {
    profile: Option<AutoProfileConfig>,
    tuning: Option<crate::policy::tuning::Preferences>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "ControlCenter", skip_serializing_if = "crate::policy::center::Options::is_default")]
    pub center: crate::policy::center::Options,
    #[serde(rename = "FarCry5BeforeEfficiency", skip_serializing_if = "Option::is_none")]
    pub fc5_backup: Option<FarCryBackup>,
    /// Keep automatic companion launches and routine notices out of the way.
    #[serde(rename = "QuietStart")]
    pub quiet_start: bool,
    #[serde(rename = "OMENWithGames")]
    pub omen_games: bool,
    /// The games OMEN switches for. Absent: every listed game.
    #[serde(rename = "OMENOnlyGames", skip_serializing_if = "Option::is_none")]
    pub omen_only: Option<BTreeSet<String>>,
    /// Performance only while the game's readings call for it (omen_auto).
    #[serde(rename = "OMENAutomatic")]
    pub omen_auto: bool,
    #[serde(rename = "OMENMemory", skip_serializing_if = "BTreeMap::is_empty")]
    pub omen_memory: BTreeMap<String, crate::policy::omen_auto::Memory>,
    #[serde(rename = "OMENVisibleTap", skip_serializing_if = "std::ops::Not::not")]
    pub omen_tap: bool,
    #[serde(rename = "GameTuning", skip_serializing_if = "BTreeMap::is_empty")]
    pub tuning: BTreeMap<String, crate::policy::tuning::Preferences>,
    #[serde(rename = "KeepAwake")]
    pub keep_awake: bool,
    /// WhatsApp stays responsive while the PC is busy (win::whatsapp).
    #[serde(rename = "WhatsAppResponsive")]
    pub whatsapp_fast: bool,
    #[serde(rename = "AutoSleep")]
    pub auto_sleep: bool,
    #[serde(rename = "AutoCPU")]
    pub auto_cpu: bool,
    #[serde(rename = "GameNames")]
    pub game_names: String,
    #[serde(rename = "AutoProfile")]
    pub auto_profile: AutoProfileConfig,
    #[serde(rename = "GameProfiles")]
    pub game_profiles: BTreeMap<String, AutoProfileConfig>,
    /// Windows thermal zone calibrated against HWiNFO (11.7.0).
    #[serde(rename = "SensorCal")]
    pub sensor_cal: SensorCalibration,
    /// 0 manually, 1 with games, 2 with this app (11.8.0).
    #[serde(rename = "HWiNFOStart")]
    pub hwinfo_start: i32,
    /// The game tools are independent of Auto CPU. No GPU profile is selected.
    #[serde(rename = "AfterburnerWithGames")]
    pub afterburner_games: bool,
    #[serde(rename = "RTSSWithGames")]
    pub rtss_games: bool,
    /// Off by default. Applies only to hidden, handle-owned game processes.
    #[serde(rename = "EndHiddenGameTools")]
    pub end_hidden_tools: bool,
    /// The user's HWiNFO executable, found or remembered.
    #[serde(rename = "HWiNFOPath")]
    pub hwinfo_path: String,
    /// hwinfo_path was chosen with Choose HWiNFO... (11.11.0).
    #[serde(rename = "HWiNFOChosen")]
    pub hwinfo_chosen: bool,
    /// Only Ctrl+Alt+F9 / F12 wake the screen during a display guard (12.0.5); 11.x ignores it.
    #[serde(rename = "WakeShortcutOnly")]
    pub wake_shortcut_only: bool,
    /// The screen goes off by itself after this many minutes without mouse or keyboard (15.11.0).
    #[serde(rename = "ScreenRest")]
    pub screen_rest: bool,
    #[serde(rename = "ScreenRestMinutes")]
    pub rest_minutes: u32,
    /// Programs the app has named as possible games in a notification (12.8.0): each once.
    #[serde(rename = "SuggestedGames")]
    pub suggested_games: Vec<String>,
    /// Where each listed game's executable was last seen, for its icon.
    #[serde(rename = "GamePaths", skip_serializing_if = "BTreeMap::is_empty")]
    pub game_paths: BTreeMap<String, String>,
}

impl Default for Settings {
    /// What loadSettings starts from before reading the file.
    fn default() -> Self {
        Settings {
            center: Default::default(),
            fc5_backup: None,
            quiet_start: true,
            omen_games: false,
            omen_only: None,
            omen_auto: true,
            omen_memory: BTreeMap::new(),
            omen_tap: false,
            tuning: BTreeMap::new(),
            keep_awake: true,
            whatsapp_fast: true,
            auto_sleep: true,
            auto_cpu: false,
            game_names: DEFAULT_GAMES.into(),
            auto_profile: default_auto_profile(),
            game_profiles: BTreeMap::new(),
            sensor_cal: SensorCalibration::default(),
            hwinfo_start: HWINFO_WITH_GAMES,
            afterburner_games: true,
            rtss_games: true,
            end_hidden_tools: false,
            hwinfo_path: String::new(),
            hwinfo_chosen: false,
            wake_shortcut_only: true,
            screen_rest: false,
            rest_minutes: crate::policy::rest::DEFAULT_MINUTES,
            suggested_games: Vec::new(),
            game_paths: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// loadSettings: the file's values over the defaults (an unreadable or broken file leaves
    /// the defaults), then an invalid global profile is reset, invalid game profiles dropped,
    /// and an unknown HWiNFO start mode becomes Manually.
    pub fn load(json: Option<&str>) -> Settings {
        let mut s: Settings = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
        if !s.auto_profile.valid() {
            s.auto_profile = default_auto_profile();
        }
        s.tuning.retain(|_, p| p.valid());
        s.game_profiles.retain(|_, c| c.valid());
        if s.fc5_backup.as_ref().is_some_and(|b| {
            b.profile.is_some_and(|v| !v.valid())
                || b.tuning.is_some_and(|p| !p.valid())
                || !s.game_profiles.contains_key(FC5)
                || !s.tuning.contains_key(FC5)
        }) {
            s.fc5_backup = None;
        }
        if !valid_hwinfo_start(s.hwinfo_start) {
            s.hwinfo_start = HWINFO_MANUAL;
        }
        if !(1..=240).contains(&s.rest_minutes) {
            s.rest_minutes = crate::policy::rest::DEFAULT_MINUTES;
        }
        s
    }

    pub fn use_omen_for(&self, game: &str) -> bool {
        self.omen_games
            && !(game == FC5 && self.fc5_backup.is_some())
            && self.omen_only.as_ref().map_or(true, |only| only.contains(game))
    }

    /// Turns OMEN switching on or off for one game. The first choice made while switching is
    /// off selects that game alone; without any game left, switching itself goes off.
    pub fn toggle_omen_for(&mut self, game: &str, listed: &[String]) {
        let on = self.use_omen_for(game);
        let mut only = match (&self.omen_only, self.omen_games) {
            (Some(only), true) => only.clone(),
            (None, true) => listed.iter().cloned().collect(),
            (_, false) => BTreeSet::new(),
        };
        if on {
            only.remove(game);
        } else {
            only.insert(game.into());
        }
        self.omen_games = !only.is_empty();
        self.omen_only = self.omen_games.then_some(only);
    }

    /// This is an explicit, reversible action, never a settings migration.
    pub fn toggle_fc5(&mut self) -> Result<(), String> {
        use crate::policy::tuning::Key;
        if !crate::policy::auto_cpu::parse_games(&self.game_names)?.contains(FC5) {
            return Err("Add Far Cry 5 to the game library first.".into());
        }
        if let Some(old) = self.fc5_backup.take() {
            self.game_profiles.remove(FC5);
            self.tuning.remove(FC5);
            if let Some(c) = old.profile {
                self.game_profiles.insert(FC5.into(), c);
            }
            if let Some(p) = old.tuning {
                self.tuning.insert(FC5.into(), p);
            }
            return Ok(());
        }
        let old = FarCryBackup { profile: self.game_profiles.get(FC5).copied(), tuning: self.tuning.get(FC5).copied() };
        let mut cpu = old.profile.unwrap_or(self.auto_profile);
        cpu.adaptive = true;
        cpu.target_temp = 78;
        cpu.floor = 2800;
        cpu.cap = 3100;
        cpu.class1_cap = 0;
        if cpu.boost == 0 {
            cpu.boost = 2;
        }
        let mut p = old.tuning.unwrap_or_default();
        p.fps = 90;
        p.set(Key::Learn, 0);
        // Preserve the user's measure-only, FG, graphics and companion choices.
        // Clear an obsolete Performance comparison label without changing OMEN.
        p.power = 2;
        if !p.valid() || !cpu.valid() {
            return Err("Invalid Far Cry 5 profile.".into());
        }
        self.game_profiles.insert(FC5.into(), cpu);
        self.tuning.insert(FC5.into(), p);
        self.fc5_backup = Some(old);
        Ok(())
    }
    pub fn prefs(&self, name: &str) -> crate::policy::tuning::Preferences {
        // 120 only for a game without saved choices; a saved entry without a goal still means 90.
        self.tuning.get(name).copied().unwrap_or(crate::policy::tuning::Preferences { fps: 120, ..Default::default() })
    }
    pub fn game_tools(&self) -> crate::policy::game_tools::Flags {
        [self.hwinfo_start == HWINFO_WITH_GAMES, self.rtss_games, self.afterburner_games]
    }

    /// The file's text: indented with two spaces, as Go's json.MarshalIndent writes it.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings serialize")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user's settings.json as 11.11.x wrote it (uploaded 2026-12-03).
    const USER_FILE: &str = r#"{
  "KeepAwake": true,
  "AutoSleep": true,
  "AutoCPU": true,
  "GameNames": "farcry5.exe, ittakestwo.exe, rdr2.exe, re8.exe, thewolfamongus.exe",
  "AutoProfile": {
    "Cap": 3500, "Boost": 2, "EPP": -1, "RestorePrevious": false, "DelaySeconds": 20, "Notifications": true,
    "Class1EPP": 0, "Class1Cap": 0, "Adaptive": true, "TargetTemp": 78, "Floor": 2800, "EPPAssist": 0
  },
  "GameProfiles": {},
  "SensorCal": { "Zone": "", "Slope": 0, "Offset": 0, "R2": 0, "Resid": 0, "Samples": 0, "Date": "", "Failed": false, "Note": "" },
  "HWiNFOStart": 1,
  "HWiNFOPath": "C:\\Users\\Example\\Downloads\\hwi_860\\HWiNFO64.exe",
  "HWiNFOChosen": false
}"#;

    #[test]
    fn reads_the_users_file() {
        let s = Settings::load(Some(USER_FILE));
        assert!(s.auto_cpu && s.keep_awake && s.auto_sleep && s.hwinfo_start == 1);
        assert_eq!(
            s.auto_profile,
            AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() }
        );
        assert_eq!(s.hwinfo_path, r"C:\Users\Example\Downloads\hwi_860\HWiNFO64.exe");
        // What 12.x writes back reads the same, so 11.11.x can read it too.
        assert_eq!(Settings::load(Some(&s.to_json())), s);
        assert!(s.to_json().contains("\n  \"AutoProfile\": {\n    \"Cap\": 3500,"), "{}", s.to_json());
    }

    #[test]
    fn game_tool_upgrade_preserves_explicit_choices() {
        let mut s = Settings::load(Some(USER_FILE));
        assert_eq!(s.game_tools(), [true; 3]);
        assert!(!s.end_hidden_tools);
        assert_eq!(Settings::load(None).game_tools(), [true; 3]);
        s.hwinfo_start = 0;
        s.rtss_games = false;
        s.afterburner_games = false;
        assert_eq!(Settings::load(Some(&s.to_json())).game_tools(), [false; 3]);
        assert_eq!(Settings::load(Some(r#"{"HWiNFOStart":2}"#)).game_tools(), [false, true, true]);
    }

    #[test]
    fn defaults_and_repairs() {
        assert_eq!(Settings::load(None), Settings::default());
        assert_eq!(Settings::load(Some("{broken")), Settings::default());
        // Missing fields keep their defaults, as Go's json.Unmarshal over the defaults does.
        let s = Settings::load(Some(r#"{ "AutoCPU": true }"#));
        assert!(s.auto_cpu && s.keep_awake && s.game_names == DEFAULT_GAMES);
        // 12.0.5: a file without the field (11.x, 12.0.0 to 12.0.4) wakes only with the shortcut.
        assert!(s.wake_shortcut_only);
        assert_eq!((s.screen_rest, s.rest_minutes), (false, 15));
        assert_eq!(Settings::load(Some(r#"{"ScreenRestMinutes":0}"#)).rest_minutes, 15);
        // An invalid global profile is reset, invalid game profiles dropped, odd start modes fixed.
        let s = Settings::load(Some(
            r#"{ "AutoProfile": { "Cap": 1234 }, "GameProfiles": { "a.exe": { "Cap": 1 }, "b.exe": { "Cap": 3300 } }, "HWiNFOStart": 7 }"#,
        ));
        assert_eq!(s.auto_profile, default_auto_profile());
        assert_eq!(s.game_profiles.keys().collect::<Vec<_>>(), ["b.exe"]);
        assert_eq!(s.hwinfo_start, HWINFO_MANUAL);
    }
}
