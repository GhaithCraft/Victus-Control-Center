//! The program's settings (ui.go: settings, loadSettings, saveSettings) in
//! %LOCALAPPDATA%\VictusPointerGuardV11\settings.json, with the Go field names, so 11.11.x and
//! 12.x read each other's files.

use crate::policy::auto_cpu::DEFAULT_GAMES;
use crate::policy::auto_profile::{default_auto_profile, AutoProfileConfig};
use crate::policy::builtin_sensors::SensorCalibration;
use crate::policy::hwinfo_launch::{valid_hwinfo_start, HWINFO_MANUAL, HWINFO_WITH_GAMES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "KeepAwake")]
    pub keep_awake: bool,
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
    /// Programs the app has named as possible games in a notification (12.8.0): each once.
    #[serde(rename = "SuggestedGames")]
    pub suggested_games: Vec<String>,
}

impl Default for Settings {
    /// What loadSettings starts from before reading the file.
    fn default() -> Self {
        Settings {
            keep_awake: true,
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
            suggested_games: Vec::new(),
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
        s.game_profiles.retain(|_, c| c.valid());
        if !valid_hwinfo_start(s.hwinfo_start) {
            s.hwinfo_start = HWINFO_MANUAL;
        }
        s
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
        assert_eq!(s.auto_profile, AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() });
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
        // An invalid global profile is reset, invalid game profiles dropped, odd start modes fixed.
        let s = Settings::load(Some(r#"{ "AutoProfile": { "Cap": 1234 }, "GameProfiles": { "a.exe": { "Cap": 1 }, "b.exe": { "Cap": 3300 } }, "HWiNFOStart": 7 }"#));
        assert_eq!(s.auto_profile, default_auto_profile());
        assert_eq!(s.game_profiles.keys().collect::<Vec<_>>(), ["b.exe"]);
        assert_eq!(s.hwinfo_start, HWINFO_MANUAL);
    }
}
