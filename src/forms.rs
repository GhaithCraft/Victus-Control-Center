//! The settings forms and status texts of the Control Center, independent of Windows: option
//! lists with their labels, the profile editor's selections (Go: the combo boxes of panels 04
//! and 05 with displayAutoOptions / readAutoOptions / autoPreview), the CPU profile texts
//! (thermalDescribe) and the game library captions.

use crate::policy::auto_profile::{AutoProfileConfig, AUTO_BOOSTS, AUTO_CAPS, AUTO_DELAYS, AUTO_EPPS, CLASS_CAPS, EPP_ASSISTS};
use crate::policy::cpu_topology::{CoreTypes, I7_13700H};
use crate::policy::hwinfo_launch::HWINFO_START_LABELS;
use crate::policy::thermal::ThermalValues;
use std::collections::BTreeMap;

pub const CLASS_EPPS: [i32; 5] = [0, -1, 50, 65, 80];
pub const ADAPTIVE_TEMPS: [i32; 6] = [75, 78, 80, 82, 85, 88];
pub const ADAPTIVE_FLOORS: [u32; 5] = [2600, 2800, 3000, 3300, 3500];

/// "No frequency cap" or "3.5 GHz".
pub fn cap_name(n: u32) -> String {
    if n == 0 {
        "No frequency cap".into()
    } else {
        format!("{:.1} GHz", n as f64 / 1000.0)
    }
}

fn cap_labels(values: &[u32], secondary: bool) -> Vec<String> {
    values
        .iter()
        .map(|&v| match v {
            0 if secondary => "Same / linked".to_string(),
            1 if secondary => "Unlimited".to_string(),
            0 => "No cap".to_string(),
            _ => cap_name(v),
        })
        .collect()
}

fn index_of<T: PartialEq>(xs: &[T], v: T) -> usize {
    xs.iter().position(|x| *x == v).unwrap_or(0)
}

/// The drop-down lists of the Control Center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Cap,
    Boost,
    Epp,
    Restore,
    Delay,
    Class1Cap,
    Target,
    Floor,
    Assist,
    Class1Epp,
    HwinfoStart,
}

impl Field {
    pub fn options(self) -> Vec<String> {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        match self {
            Field::Cap => cap_labels(&AUTO_CAPS, false),
            Field::Boost => s(&["Aggressive", "Efficient enabled", "Disabled (test)"]),
            Field::Epp => s(&["Unchanged", "50 / Balanced", "65 / Efficient", "80 / Quiet"]),
            Field::Restore => s(&["Default / Work", "Previous settings"]),
            Field::Delay => s(&["5 seconds", "10 seconds", "20 seconds", "30 seconds", "60 seconds"]),
            Field::Class1Cap => cap_labels(&CLASS_CAPS, true),
            Field::Target => ADAPTIVE_TEMPS.iter().map(|t| format!("{t} °C")).collect(),
            Field::Floor => ADAPTIVE_FLOORS.iter().map(|f| format!("{f} MHz")).collect(),
            Field::Assist => s(&["Off", "Up to 65", "Up to 80"]),
            Field::Class1Epp => s(&["Inherit", "Unchanged", "50", "65", "80"]),
            Field::HwinfoStart => s(&HWINFO_START_LABELS),
        }
    }

    /// The label above the list; core-type names when Windows confirmed P/E classes.
    pub fn label(self, types: &CoreTypes) -> &'static str {
        let named = types.detected;
        match self {
            Field::Cap if named => "Frequency cap",
            Field::Cap => "Class 0 / game cap",
            Field::Boost => "Boost policy",
            Field::Epp if named => "EPP",
            Field::Epp => "Class 0 EPP / linked",
            Field::Restore => "On game exit",
            Field::Delay => "Restore delay",
            Field::Class1Cap if named => "P-cores cap",
            Field::Class1Cap => "Class 1 cap",
            Field::Target => "Target temperature",
            Field::Floor => "Minimum cap",
            Field::Assist => "EPP assist",
            Field::Class1Epp if named => "P-cores EPP",
            Field::Class1Epp => "Class 1 EPP",
            Field::HwinfoStart => "Start HWiNFO",
        }
    }
}

/// The profile editor: one selected index per list plus the two check boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProfileForm {
    pub cap: usize,
    pub boost: usize,
    pub epp: usize,
    pub restore: usize,
    pub delay: usize,
    pub notifications: bool,
    pub adaptive: bool,
    pub class1_cap: usize,
    pub target: usize,
    pub floor: usize,
    pub assist: usize,
    pub class1_epp: usize,
}

impl ProfileForm {
    /// displayAutoOptions: a profile shown in the editor (target 0 shows 80 °C, floor 0 shows
    /// 3000 MHz).
    pub fn show(c: &AutoProfileConfig) -> ProfileForm {
        let t = if c.target_temp == 0 { 80 } else { c.target_temp };
        let f = if c.floor == 0 { 3000 } else { c.floor };
        ProfileForm {
            cap: index_of(&AUTO_CAPS, c.cap),
            boost: index_of(&AUTO_BOOSTS, c.boost),
            epp: index_of(&AUTO_EPPS, c.epp),
            restore: c.restore_previous as usize,
            delay: index_of(&AUTO_DELAYS, c.delay_seconds),
            notifications: c.notifications,
            adaptive: c.adaptive,
            class1_cap: index_of(&CLASS_CAPS, c.class1_cap),
            target: index_of(&ADAPTIVE_TEMPS, t),
            floor: index_of(&ADAPTIVE_FLOORS, f),
            assist: index_of(&EPP_ASSISTS, c.epp_assist),
            class1_epp: index_of(&CLASS_EPPS, c.class1_epp),
        }
    }

    pub fn get(&self, f: Field) -> usize {
        match f {
            Field::Cap => self.cap,
            Field::Boost => self.boost,
            Field::Epp => self.epp,
            Field::Restore => self.restore,
            Field::Delay => self.delay,
            Field::Class1Cap => self.class1_cap,
            Field::Target => self.target,
            Field::Floor => self.floor,
            Field::Assist => self.assist,
            Field::Class1Epp => self.class1_epp,
            Field::HwinfoStart => 0,
        }
    }

    /// Selects option `i` of a list (ignored when out of range).
    pub fn set(&mut self, f: Field, i: usize) {
        if i >= f.options().len() {
            return;
        }
        let slot = match f {
            Field::Cap => &mut self.cap,
            Field::Boost => &mut self.boost,
            Field::Epp => &mut self.epp,
            Field::Restore => &mut self.restore,
            Field::Delay => &mut self.delay,
            Field::Class1Cap => &mut self.class1_cap,
            Field::Target => &mut self.target,
            Field::Floor => &mut self.floor,
            Field::Assist => &mut self.assist,
            Field::Class1Epp => &mut self.class1_epp,
            Field::HwinfoStart => return,
        };
        *slot = i;
    }

    /// readAutoOptions: the profile the editor shows, or the message explaining why it cannot
    /// be saved.
    pub fn read(&self) -> Result<AutoProfileConfig, &'static str> {
        let ok = self.cap < AUTO_CAPS.len() && self.boost < AUTO_BOOSTS.len() && self.epp < AUTO_EPPS.len() && self.restore < 2 && self.delay < AUTO_DELAYS.len();
        if !ok {
            return Err("Choose valid options first.");
        }
        let ok = self.class1_cap < CLASS_CAPS.len() && self.target < ADAPTIVE_TEMPS.len() && self.floor < ADAPTIVE_FLOORS.len() && self.class1_epp < CLASS_EPPS.len() && self.assist < EPP_ASSISTS.len();
        if !ok {
            return Err("Choose valid advanced settings.");
        }
        let c = AutoProfileConfig {
            cap: AUTO_CAPS[self.cap],
            boost: AUTO_BOOSTS[self.boost],
            epp: AUTO_EPPS[self.epp],
            restore_previous: self.restore == 1,
            delay_seconds: AUTO_DELAYS[self.delay],
            notifications: self.notifications,
            class1_cap: CLASS_CAPS[self.class1_cap],
            class1_epp: CLASS_EPPS[self.class1_epp],
            adaptive: self.adaptive,
            target_temp: ADAPTIVE_TEMPS[self.target],
            floor: ADAPTIVE_FLOORS[self.floor],
            epp_assist: EPP_ASSISTS[self.assist],
        };
        if !c.valid() {
            return Err("Adaptive requires finite caps, class 0 >= floor, and Turbo enabled.");
        }
        Ok(c)
    }

    /// autoPreview: what the selected cap, P-cores cap and boost really allow on each core
    /// type, or None when core types are unknown.
    pub fn preview(&self, types: &CoreTypes) -> Option<String> {
        let class0 = *AUTO_CAPS.get(self.cap)?;
        let boost = *AUTO_BOOSTS.get(self.boost)?;
        let class1 = match *CLASS_CAPS.get(self.class1_cap)? {
            0 => class0, // Same / linked
            1 => 0,      // Unlimited
            v => v,
        };
        let lim = limits_text(types, class0, class1, boost);
        (!lim.is_empty()).then(|| format!("Selected: {lim}. Applies from the next game session."))
    }
}

/// What AC values really allow, or "" when core types are unknown.
pub fn limits_text(types: &CoreTypes, class0: u32, class1: u32, boost: u32) -> String {
    if !types.detected {
        return String::new();
    }
    I7_13700H.describe_limits(class0, class1, boost)
}

/// The manual CPU profiles: label and cap (MHz, 0 = none).
pub const PRESETS: [(&str, u32); 5] = [("Default / Work", 0), ("Gaming 4.2 GHz", 4200), ("Balanced 4.0 GHz", 4000), ("Cool 3.8 GHz", 3800), ("Quiet 3.5 GHz", 3500)];

/// The manual profile the applied values match, if any.
pub fn preset_index(v: ThermalValues) -> Option<usize> {
    PRESETS.iter().position(|&(_, m)| v == [m, m, 2])
}

/// thermalDescribe: the applied AC values in words.
pub fn thermal_describe(types: &CoreTypes, v: ThermalValues) -> String {
    let lim = limits_text(types, v[0], v[1], v[2]);
    if v == [0, 0, 2] && !lim.is_empty() {
        format!("Default / Work, no cap → {lim} | boost: Aggressive")
    } else if v == [0, 0, 2] {
        "Default / Work | no additional CPU frequency limit | boost: Aggressive".into()
    } else if v[0] == v[1] && v[0] != 0 && v[2] == 2 && !lim.is_empty() {
        format!("Cap {:.2} GHz → {lim} | boost: Aggressive", v[0] as f64 / 1000.0)
    } else if v[0] == v[1] && v[0] != 0 && v[2] == 2 {
        format!("AC: both CPU classes capped at {:.2} GHz | boost: Aggressive", v[0] as f64 / 1000.0)
    } else if !lim.is_empty() {
        format!("AC: E-cores {}, P-cores {} MHz (0 = none), boost {} → {lim}", v[0], v[1], v[2])
    } else {
        format!("AC: class 0 = {} MHz, class 1 = {} MHz (0 = unlimited), boost = {}", v[0], v[1], v[2])
    }
}

/// A profile in one sentence, for the Games page.
pub fn profile_summary(c: &AutoProfileConfig) -> String {
    let boost = match c.boost {
        2 => "Aggressive",
        3 => "Efficient enabled",
        0 => "Disabled",
        _ => "other",
    };
    let cap = if c.cap == 0 { "no frequency cap".to_string() } else { format!("{} cap", cap_name(c.cap)) };
    let mut s = format!("{cap}, boost {boost}");
    if c.epp >= 0 {
        s += &format!(", EPP {}", c.epp);
    }
    if c.adaptive {
        let t = if c.target_temp == 0 { 80 } else { c.target_temp };
        let f = if c.floor == 0 { 3000 } else { c.floor };
        s += &format!(", adaptive target {t} °C (minimum {f} MHz)");
    }
    s += if c.restore_previous { "; restores the previous settings" } else { "; restores Default / Work" };
    s += &format!(" {} s after the game closes.", c.delay_seconds);
    s
}

/// renderGames: one caption per game, sorted, with the game's own cap when it has a profile.
pub fn game_captions(names: &[String], profiles: &BTreeMap<String, AutoProfileConfig>) -> Vec<(String, String)> {
    names.iter().map(|n| (n.clone(), profiles.get(n).map(|c| cap_name(c.cap)).unwrap_or_default())).collect()
}

pub fn game_count(n: usize) -> String {
    format!("{n} registered games  /  executable names")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::auto_profile::default_auto_profile;
    use crate::policy::cpu_topology::tests::i7_layout;
    use crate::policy::cpu_topology::{classify_cores, CoreTypes};

    fn detected() -> CoreTypes {
        classify_cores(&i7_layout())
    }

    #[test]
    fn form_round_trip() {
        // The user's global profile (settings.json of 2026-12-03).
        let user = AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() };
        let f = ProfileForm::show(&user);
        assert_eq!(f.read(), Ok(user));
        assert_eq!(ProfileForm::show(&default_auto_profile()).read(), Ok(AutoProfileConfig { target_temp: 80, floor: 3000, ..default_auto_profile() }));
        for field in [Field::Cap, Field::Boost, Field::Epp, Field::Restore, Field::Delay, Field::Class1Cap, Field::Target, Field::Floor, Field::Assist, Field::Class1Epp] {
            let mut g = f;
            let n = field.options().len();
            g.set(field, n); // out of range: ignored
            assert_eq!(g, f, "{field:?}");
            g.set(field, n - 1);
            assert_eq!(g.get(field), n - 1, "{field:?}");
        }
    }

    #[test]
    fn invalid_adaptive_is_refused() {
        let mut f = ProfileForm::show(&AutoProfileConfig { adaptive: true, ..default_auto_profile() });
        f.set(Field::Cap, AUTO_CAPS.iter().position(|&c| c == 0).unwrap()); // no cap
        assert_eq!(f.read(), Err("Adaptive requires finite caps, class 0 >= floor, and Turbo enabled."));
        f.adaptive = false;
        assert!(f.read().is_ok());
    }

    #[test]
    fn option_labels() {
        assert_eq!(Field::Cap.options()[0], "4.2 GHz");
        assert_eq!(Field::Cap.options().last().unwrap(), "No cap");
        assert_eq!(&Field::Class1Cap.options()[..3], ["Same / linked", "Unlimited", "4.2 GHz"]);
        assert_eq!(Field::Target.options()[1], "78 °C");
        assert_eq!(Field::Floor.options()[0], "2600 MHz");
        assert_eq!(Field::HwinfoStart.options(), ["Manually", "With games", "With this app"]);
        assert_eq!(Field::Cap.label(&detected()), "Frequency cap");
        assert_eq!(Field::Cap.label(&CoreTypes::default()), "Class 0 / game cap");
    }

    #[test]
    fn thermal_texts() {
        let t = detected();
        assert_eq!(preset_index([3500, 3500, 2]), Some(4));
        assert_eq!(preset_index([3500, 3500, 3]), None);
        assert!(thermal_describe(&t, [0, 0, 2]).starts_with("Default / Work, no cap → "));
        assert!(thermal_describe(&t, [3500, 3500, 2]).starts_with("Cap 3.50 GHz → "));
        assert_eq!(thermal_describe(&CoreTypes::default(), [3500, 3500, 2]), "AC: both CPU classes capped at 3.50 GHz | boost: Aggressive");
        assert_eq!(thermal_describe(&CoreTypes::default(), [3500, 0, 3]), "AC: class 0 = 3500 MHz, class 1 = 0 MHz (0 = unlimited), boost = 3");
        let f = ProfileForm::show(&default_auto_profile());
        assert!(f.preview(&t).unwrap().starts_with("Selected: "));
        assert_eq!(f.preview(&CoreTypes::default()), None);
        assert_eq!(cap_name(0), "No frequency cap");
        let user = AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() };
        assert_eq!(profile_summary(&user), "3.5 GHz cap, boost Aggressive, adaptive target 78 °C (minimum 2800 MHz); restores Default / Work 20 s after the game closes.");
        assert_eq!(cap_name(3800), "3.8 GHz");
    }
}
