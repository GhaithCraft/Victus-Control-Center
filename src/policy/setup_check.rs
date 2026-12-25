//! The setup check (12.1.0): read-only facts about this PC's setup, compared with the setup
//! you saved as yours. Nothing here changes a setting. A change is reported, never undone:
//! Windows updates and driver installs can switch things back (a 60 Hz screen, HAGS off), and
//! you decide what to do about it.
//!
//! Each fact has a stable key, what is shown, and what is compared with your saved setup.
//! Some facts are shown for information only, because they change by themselves (the battery
//! wears, the PCIe link slows down when the GPU idles).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::policy::Ms;

/// The first automatic check, after the program starts (Windows has settled after sign-in).
pub const FIRST_CHECK_MS: Ms = 60_000;
/// Automatic checks after that.
pub const CHECK_EVERY_MS: Ms = 6 * 60 * 60 * 1000;
/// A change seen once is looked at again this much later...
pub const LOOK_AGAIN_MS: Ms = 120_000;
/// ...and told about only if it is still there at least this long after it was first seen,
/// so a passing state (a service still starting after sign-in, a game's own display mode)
/// is never reported.
pub const CONFIRM_MS: Ms = 90_000;
/// Automatic checks wait this long while a game, a full-screen program or the sleep guard
/// runs, or the screen is off.
pub const DEFER_MS: Ms = 5 * 60 * 1000;

/// How a fact relates to your saved setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The same as in your saved setup.
    Same,
    /// Different from your saved setup, which had this.
    Changed(String),
    /// Not in your saved setup (nothing saved yet, or a fact added later).
    Unsaved,
    /// Shown for information, never compared.
    Info,
    /// Could not be read; why.
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    /// Stable id, the key in the saved setup.
    pub key: &'static str,
    pub label: &'static str,
    /// What is shown, or why it could not be read.
    pub shown: Result<String, String>,
    /// What is compared with your saved setup; None: information only.
    pub compared: Option<String>,
}

impl Fact {
    /// A fact compared with the saved setup as it is shown.
    pub fn same(key: &'static str, label: &'static str, shown: Result<String, String>) -> Fact {
        let compared = shown.as_ref().ok().cloned();
        Fact { key, label, shown, compared }
    }
    /// A fact shown one way and compared another (the part that should not change).
    pub fn with(key: &'static str, label: &'static str, shown: Result<(String, String), String>) -> Fact {
        match shown {
            Ok((s, c)) => Fact { key, label, shown: Ok(s), compared: Some(c) },
            Err(e) => Fact { key, label, shown: Err(e), compared: None },
        }
    }
    /// Information only.
    pub fn info(key: &'static str, label: &'static str, shown: Result<String, String>) -> Fact {
        Fact { key, label, shown, compared: None }
    }
}

/// The setup you saved as yours: what each compared fact was.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    /// Local time it was saved, as shown.
    #[serde(rename = "Saved", default)]
    pub saved: String,
    #[serde(rename = "Facts", default)]
    pub facts: BTreeMap<String, String>,
    /// The changes you were told about, one per line, so each is told once.
    #[serde(rename = "Told", default)]
    pub told: String,
}

impl Baseline {
    /// Before 15.5.0 a page file list kept as plain text was saved as "None". Takes over what
    /// Windows reports now; true if it changed something.
    pub fn correct_page_file(&mut self, facts: &[Fact]) -> bool {
        const KEY: &str = "windows.pagefile";
        let now = facts.iter().find(|f| f.key == KEY).and_then(|f| f.compared.as_ref());
        match (self.facts.get_mut(KEY), now) {
            (Some(old), Some(now)) if old == "None" && now != "None" => {
                *old = now.clone();
                true
            }
            _ => false,
        }
    }
    /// Your setup as it is now: every compared fact that could be read.
    pub fn from_facts(facts: &[Fact], saved: &str) -> Baseline {
        let facts = facts.iter().filter(|f| f.shown.is_ok()).filter_map(|f| f.compared.clone().map(|c| (f.key.to_string(), c))).collect();
        Baseline { saved: saved.to_string(), facts, told: String::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
    }
}

pub fn status(f: &Fact, b: &Baseline) -> Status {
    if let Err(e) = &f.shown {
        return Status::Unknown(e.clone());
    }
    let Some(now) = &f.compared else { return Status::Info };
    match b.facts.get(f.key) {
        Some(was) if was == now => Status::Same,
        Some(was) => Status::Changed(was.clone()),
        None => Status::Unsaved,
    }
}

/// What changed since your saved setup, one line each ("Refresh rate: 144 Hz -> 60 Hz").
pub fn changes(facts: &[Fact], b: &Baseline) -> Vec<String> {
    facts
        .iter()
        .filter_map(|f| match status(f, b) {
            Status::Changed(was) => Some(format!("{}: {} -> {}", f.label, was, f.compared.clone().unwrap_or_default())),
            _ => None,
        })
        .collect()
}

/// How a fact reads on the System page: its value (with what you saved, when it changed), a
/// status word, and the status.
pub fn row(f: &Fact, b: &Baseline) -> (String, &'static str, Status) {
    let st = status(f, b);
    let value = match (&st, &f.shown) {
        (Status::Changed(was), Ok(s)) => format!("{s}  ·  saved: {was}"),
        (_, Ok(s)) => s.clone(),
        (_, Err(e)) => {
            let mut c = e.chars();
            c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    };
    let word = match st {
        Status::Same => "As saved",
        Status::Changed(_) => "Changed",
        Status::Unsaved => "Not saved",
        Status::Info => "Info",
        Status::Unknown(_) => "Unknown",
    };
    (value, word, st)
}

/// The sentence under your setup: when it was checked, and how it compares with the one you
/// saved. `note` (just saved, or a problem with the file) comes instead when there is one.
pub fn summary(facts: &[Fact], b: &Baseline, checked: &str, note: &str) -> String {
    if !note.is_empty() {
        return note.to_string();
    }
    if facts.is_empty() {
        return "Reading your setup...".into();
    }
    if b.is_empty() {
        return format!("Checked {checked}. Nothing saved yet: when everything is as you like it, press Save as my setup. From then on, a Windows update or a driver that changes any of it is reported, never undone.");
    }
    match changes(facts, b).len() {
        0 => format!("Checked {checked}: everything is as you saved it on {}.", b.saved),
        n => format!(
            "Checked {checked}: {n} change{} since you saved your setup on {}. Nothing is changed back; if you made the change yourself, save your setup again.",
            if n == 1 { "" } else { "s" },
            b.saved
        ),
    }
}

/// The changes to watch: what changed, plus the changes told about already for facts that
/// could not be read this time (a fact that cannot be read has not gone back).
pub fn watched(facts: &[Fact], b: &Baseline) -> Vec<String> {
    let mut out = changes(facts, b);
    for f in facts.iter().filter(|f| f.shown.is_err()) {
        let head = format!("{}: ", f.label);
        out.extend(b.told.lines().filter(|t| t.starts_with(&head)).map(str::to_string));
    }
    out
}

/// What to do after a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing new.
    Quiet,
    /// New changes, seen once: look again after LOOK_AGAIN_MS.
    LookAgain,
    /// New changes, seen twice: tell you about these (a log line and a notification).
    Tell(Vec<String>),
    /// Everything is as you saved it again, after changes you were told about.
    Back,
}

/// New changes seen once, waiting for a second look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Watch {
    pending: Option<(Vec<String>, Ms)>,
}

impl Watch {
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub fn clear(&mut self) {
        self.pending = None;
    }

    /// After a check: `now` the changes to watch (`watched`), `told` the changes told about
    /// already (updated here: each change is told once, and told again only if it goes away
    /// and comes back), `at` a monotonic time in ms.
    pub fn after_check(&mut self, now: &[String], told: &mut String, at: Ms) -> Verdict {
        if now.is_empty() {
            self.pending = None;
            if told.is_empty() {
                return Verdict::Quiet;
            }
            told.clear();
            return Verdict::Back;
        }
        let fresh: Vec<String> = now.iter().filter(|c| !told.lines().any(|t| t == c.as_str())).cloned().collect();
        if fresh.is_empty() {
            // Only changes you know about (some may have gone back meanwhile).
            self.pending = None;
            *told = now.join("\n");
            return Verdict::Quiet;
        }
        match &self.pending {
            Some((p, since)) if *p == fresh && at - since >= CONFIRM_MS => {
                self.pending = None;
                *told = now.join("\n");
                Verdict::Tell(fresh)
            }
            Some((p, _)) if *p == fresh => Verdict::LookAgain,
            _ => {
                self.pending = Some((fresh, at));
                Verdict::LookAgain
            }
        }
    }
}

// ---------------------------------------------------------------- how each fact reads

/// Refresh rate now and the highest the screen offers at this resolution. The current rate
/// is compared.
pub fn refresh(current: u32, highest: u32) -> Result<(String, String), String> {
    if current == 0 {
        return Err("Windows did not report it".into());
    }
    let shown = if highest > current { format!("{current} Hz (the screen offers up to {highest} Hz)") } else { format!("{current} Hz") };
    Ok((shown, format!("{current} Hz")))
}

pub fn resolution(w: u32, h: u32) -> Result<String, String> {
    if w == 0 || h == 0 {
        return Err("Windows did not report it".into());
    }
    Ok(format!("{w} x {h}"))
}

/// Display scaling from the system DPI (96 = 100 %).
pub fn scaling(dpi: u32) -> Result<String, String> {
    if dpi == 0 {
        return Err("Windows did not report it".into());
    }
    Ok(format!("{} %", (dpi as f64 * 100.0 / 96.0).round() as u32))
}

/// Resizable BAR from the GPU's BAR1 size: with it, the CPU sees the whole video memory
/// (BAR1 as large as the memory); without it, a 256 MB window.
pub fn resizable_bar(bar1: u64, vram: u64) -> Result<(String, String), String> {
    if bar1 == 0 {
        return Err("the NVIDIA driver did not report it".into());
    }
    let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
    let size = if bar1 >= 1 << 30 { format!("{:.0} GB", gib(bar1)) } else { format!("{} MB", bar1 >> 20) };
    if vram > 0 && bar1 * 2 >= vram {
        Ok((format!("On (the CPU sees {size} of video memory)"), "On".into()))
    } else {
        Ok((format!("Off (the CPU sees {size} of video memory at a time)"), "Off".into()))
    }
}

/// The GPU's PCIe link: the most it can run at is compared; the current one drops when the GPU
/// idles, to save power, and is shown only.
pub fn pcie(max_gen: u32, max_width: u32, gen: u32, width: u32) -> Result<(String, String), String> {
    if max_gen == 0 || max_width == 0 {
        return Err("the NVIDIA driver did not report it".into());
    }
    let most = format!("Gen{max_gen} x{max_width}");
    let shown = if gen > 0 && (gen, width) != (max_gen, max_width) { format!("{most} (now Gen{gen} x{width}: the GPU is saving power)") } else { most.clone() };
    Ok((shown, most))
}

/// Hardware-accelerated GPU scheduling (HwSchMode: 2 on, 1 off).
pub fn hags(v: Option<u32>) -> Result<String, String> {
    match v {
        Some(2) => Ok("On".into()),
        Some(1) => Ok("Off".into()),
        Some(n) => Ok(format!("Unusual value {n}")),
        None => Ok("Windows default (not set)".into()),
    }
}

/// Game Mode (AutoGameModeEnabled; Windows turns it on when the value is missing).
pub fn game_mode(v: Option<u32>) -> Result<String, String> {
    match v {
        Some(0) => Ok("Off".into()),
        _ => Ok("On".into()),
    }
}

/// Optimizations for windowed games (12.3.0): the flip model for DirectX 10 and 11 games in a
/// window or a borderless window, from SwapEffectUpgradeEnable in DirectXUserGlobalSettings
/// ("SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;"). Without it Windows decides, and that
/// differs between PCs.
pub fn windowed_games(settings: Option<&str>) -> Result<String, String> {
    let value = settings.and_then(|s| s.split(';').find_map(|kv| kv.trim().strip_prefix("SwapEffectUpgradeEnable=")).map(str::trim));
    match value {
        Some("1") => Ok("On".into()),
        Some("0") => Ok("Off".into()),
        Some(v) => Ok(format!("Unusual value {v}")),
        None => Ok("Windows default (not set)".into()),
    }
}

/// TRIM for NTFS (DisableDeleteNotification: 0 means TRIM is on).
pub fn trim(v: Option<u32>) -> Result<String, String> {
    match v {
        Some(0) | None => Ok("On".into()),
        Some(_) => Ok("Off".into()),
    }
}

/// Memory compression, from the process Windows runs for it.
pub fn memory_compression(process_seen: Option<bool>) -> Result<String, String> {
    match process_seen {
        Some(true) => Ok("On".into()),
        Some(false) => Ok("Off".into()),
        None => Err("Windows did not report it".into()),
    }
}

/// The page file from Memory Management's PagingFiles entries ("?:\pagefile.sys" is "system
/// managed for all drives"; "C:\pagefile.sys 0 0" a system-managed size on C:).
pub fn page_file(entries: &[String]) -> Result<String, String> {
    let entries: Vec<&str> = entries.iter().map(|e| e.trim()).filter(|e| !e.is_empty()).collect();
    if entries.is_empty() {
        return Ok("None".into());
    }
    if entries.iter().any(|e| e.starts_with("?:")) {
        return Ok("System managed (all drives)".into());
    }
    let parts: Vec<String> = entries
        .iter()
        .map(|e| {
            let f: Vec<&str> = e.split_whitespace().collect();
            let drive = f.first().map(|p| p.chars().take(2).collect::<String>()).unwrap_or_default();
            match (f.get(1), f.get(2)) {
                (Some(&"0"), Some(&"0")) | (None, None) => format!("system managed on {drive}"),
                (Some(a), Some(b)) => format!("{a} to {b} MB on {drive}"),
                _ => format!("on {drive}"),
            }
        })
        .collect();
    let mut s = parts.join(", ");
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    Ok(s)
}

/// Battery wear: full charge against design capacity (mWh), and cycles if reported.
pub fn battery(design: u32, full: u32, cycles: u32) -> Result<String, String> {
    if design == 0 || full == 0 {
        return Err("Windows did not report the battery's capacity".into());
    }
    let pct = (full as f64 * 100.0 / design as f64).round() as u32;
    let mut s = format!("{:.1} Wh of {:.1} Wh design ({pct} %)", full as f64 / 1000.0, design as f64 / 1000.0);
    if cycles > 0 {
        s += &format!(", {cycles} cycles");
    }
    Ok(s)
}

/// This program's own use: CPU over its run time, and its private memory.
pub fn own_use(cpu_ms: u64, run_ms: u64, cpus: u32, private_bytes: u64) -> String {
    format!("{} of the CPU on average since it started, {:.1} MB of memory", cpu_share(cpu_share_of(cpu_ms, run_ms, cpus)), private_bytes as f64 / (1u64 << 20) as f64)
}

/// CPU time as a share of every processor thread over a span (0 to 1).
pub fn cpu_share_of(cpu_ms: u64, run_ms: u64, cpus: u32) -> f64 {
    if run_ms > 0 && cpus > 0 {
        cpu_ms as f64 / (run_ms as f64 * cpus as f64)
    } else {
        0.0
    }
}

/// A share of the CPU as shown: "0.05 %", or "under 0.01 %".
pub fn cpu_share(share: f64) -> String {
    let pct = share * 100.0;
    if pct < 0.01 {
        "under 0.01 %".into()
    } else {
        format!("{pct:.2} %")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Vec<Fact> {
        vec![
            Fact::with("display.refresh", "Refresh rate", refresh(144, 144)),
            Fact::same("windows.hags", "Hardware-accelerated GPU scheduling", hags(Some(2))),
            Fact::info("battery", "Battery", battery(83_000, 58_200, 312)),
            Fact::same("gpu.driver", "NVIDIA driver", Err("the NVIDIA driver library was not found".into())),
        ]
    }

    #[test]
    fn a_page_file_saved_wrongly_is_corrected_once() {
        let fact = |v: &str| [Fact::same("windows.pagefile", "Page file", Ok(v.into()))];
        let mut b = Baseline::from_facts(&fact("None"), "23/12 20:09");
        assert!(!b.correct_page_file(&fact("None")) && !b.correct_page_file(&[]));
        assert!(b.correct_page_file(&fact("System managed (all drives)")));
        assert_eq!(status(&fact("System managed (all drives)")[0], &b), Status::Same);
        assert!(!b.correct_page_file(&fact("4096 to 8192 MB on C:")));
    }

    #[test]
    fn optimizations_for_windowed_games() {
        assert_eq!(windowed_games(Some("SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;")), Ok("On".into()));
        assert_eq!(windowed_games(Some("VRROptimizeEnable=0; SwapEffectUpgradeEnable=0;")), Ok("Off".into()));
        assert_eq!(windowed_games(Some("VRROptimizeEnable=0;")), Ok("Windows default (not set)".into()));
        assert_eq!(windowed_games(None), Ok("Windows default (not set)".into()));
        assert_eq!(windowed_games(Some("SwapEffectUpgradeEnable=7;")), Ok("Unusual value 7".into()));
    }

    #[test]
    fn your_setup_and_what_changed() {
        let f = facts();
        // Nothing saved yet: compared facts are unsaved, the rest info or unknown.
        let none = Baseline::default();
        assert_eq!(status(&f[0], &none), Status::Unsaved);
        assert_eq!(status(&f[2], &none), Status::Info);
        assert!(matches!(status(&f[3], &none), Status::Unknown(_)));
        // Saving keeps compared facts that could be read: not the battery, not the driver.
        let b = Baseline::from_facts(&f, "08/12 15:30");
        assert_eq!(b.facts.len(), 2);
        assert_eq!(b.facts["display.refresh"], "144 Hz");
        assert!(f.iter().all(|x| !matches!(status(x, &b), Status::Changed(_))));
        assert!(changes(&f, &b).is_empty());
        // A Windows update puts the screen back to 60 Hz and HAGS off.
        let later = vec![Fact::with("display.refresh", "Refresh rate", refresh(60, 144)), Fact::same("windows.hags", "Hardware-accelerated GPU scheduling", hags(Some(1)))];
        assert_eq!(status(&later[0], &b), Status::Changed("144 Hz".into()));
        let c = changes(&later, &b);
        assert_eq!(c, vec!["Refresh rate: 144 Hz -> 60 Hz".to_string(), "Hardware-accelerated GPU scheduling: On -> Off".to_string()]);
        // The saved setup survives a round trip through its file; an older file without
        // "Told" still reads.
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Baseline>(&json).unwrap(), b);
        let old: Baseline = serde_json::from_str(r#"{"Saved":"08/12 15:30","Facts":{"windows.hags":"On"}}"#).unwrap();
        assert!(old.told.is_empty() && old.facts.len() == 1);
    }

    #[test]
    fn a_change_is_told_once_after_a_second_look() {
        let (a, b) = ("Refresh rate: 144 Hz -> 60 Hz".to_string(), "Game Mode: On -> Off".to_string());
        let only_a = vec![a.clone()];
        let only_b = vec![b.clone()];
        let both = vec![a.clone(), b.clone()];
        let mut w = Watch::default();
        let mut told = String::new();
        // Nothing changed: nothing to do.
        assert_eq!(w.after_check(&[], &mut told, 0), Verdict::Quiet);
        // Seen once: look again; too soon after: still waiting.
        assert_eq!(w.after_check(&only_a, &mut told, 1_000), Verdict::LookAgain);
        assert!(w.waiting());
        assert_eq!(w.after_check(&only_a, &mut told, 30_000), Verdict::LookAgain);
        // Gone at the second look (a game's own display mode): never told.
        assert_eq!(w.after_check(&[], &mut told, 121_000), Verdict::Quiet);
        assert!(!w.waiting() && told.is_empty());
        // Seen twice, two minutes apart: told, once.
        assert_eq!(w.after_check(&only_a, &mut told, 200_000), Verdict::LookAgain);
        assert_eq!(w.after_check(&only_a, &mut told, 320_000), Verdict::Tell(only_a.clone()));
        assert_eq!(told, a);
        assert_eq!(w.after_check(&only_a, &mut told, 21_920_000), Verdict::Quiet);
        // A second change: only the new one is told.
        assert_eq!(w.after_check(&both, &mut told, 22_000_000), Verdict::LookAgain);
        assert_eq!(w.after_check(&both, &mut told, 22_120_000), Verdict::Tell(only_b.clone()));
        assert_eq!(told, format!("{a}\n{b}"));
        // One goes back: nothing to tell, and it is told again if it comes back.
        assert_eq!(w.after_check(&only_b, &mut told, 23_000_000), Verdict::Quiet);
        assert_eq!(told, b);
        // All back as saved: said once.
        assert_eq!(w.after_check(&[], &mut told, 24_000_000), Verdict::Back);
        assert_eq!(w.after_check(&[], &mut told, 25_000_000), Verdict::Quiet);
    }

    #[test]
    fn how_the_page_reads() {
        let f = facts();
        let none = Baseline::default();
        assert_eq!(row(&f[0], &none), ("144 Hz".to_string(), "Not saved", Status::Unsaved));
        assert_eq!(row(&f[3], &none).0, "The NVIDIA driver library was not found");
        assert_eq!(row(&f[3], &none).1, "Unknown");
        assert_eq!(row(&f[2], &none).1, "Info");
        assert!(summary(&f, &none, "08/12 15:31", "").starts_with("Checked 08/12 15:31. Nothing saved yet"));
        assert_eq!(summary(&[], &none, "", ""), "Reading your setup...");
        let b = Baseline::from_facts(&f, "08/12 15:30");
        assert_eq!(row(&f[0], &b).1, "As saved");
        assert_eq!(summary(&f, &b, "08/12 15:31", ""), "Checked 08/12 15:31: everything is as you saved it on 08/12 15:30.");
        let later = [Fact::with("display.refresh", "Refresh rate", refresh(60, 144))];
        assert_eq!(row(&later[0], &b).0, "60 Hz (the screen offers up to 144 Hz)  ·  saved: 144 Hz");
        assert!(summary(&later, &b, "08/12 21:00", "").starts_with("Checked 08/12 21:00: 1 change since you saved your setup on 08/12 15:30."));
        assert_eq!(summary(&later, &b, "08/12 21:00", "Saved as your setup at 08/12 21:01."), "Saved as your setup at 08/12 21:01.");
    }

    #[test]
    fn a_fact_that_cannot_be_read_has_not_gone_back() {
        let saved = Baseline::from_facts(&[Fact::same("gpu.driver", "NVIDIA driver", Ok("566.36".into()))], "08/12 15:30");
        let mut b = saved.clone();
        b.told = "NVIDIA driver: 566.36 -> 571.96".into();
        let unreadable = [Fact::same("gpu.driver", "NVIDIA driver", Err("the NVIDIA driver did not answer".into()))];
        assert_eq!(watched(&unreadable, &b), vec!["NVIDIA driver: 566.36 -> 571.96".to_string()]);
        let read = [Fact::same("gpu.driver", "NVIDIA driver", Ok("571.96".into()))];
        assert_eq!(watched(&read, &b), vec!["NVIDIA driver: 566.36 -> 571.96".to_string()]);
        assert!(watched(&unreadable, &saved).is_empty());
    }

    #[test]
    fn how_facts_read() {
        assert_eq!(refresh(144, 144).unwrap(), ("144 Hz".into(), "144 Hz".into()));
        assert_eq!(refresh(60, 144).unwrap().0, "60 Hz (the screen offers up to 144 Hz)");
        assert!(refresh(0, 0).is_err());
        assert_eq!(scaling(120).unwrap(), "125 %");
        assert_eq!(scaling(96).unwrap(), "100 %");
        assert_eq!(resolution(1920, 1080).unwrap(), "1920 x 1080");
        let gb = 1u64 << 30;
        assert_eq!(resizable_bar(8 * gb, 8 * gb).unwrap(), ("On (the CPU sees 8 GB of video memory)".into(), "On".into()));
        assert_eq!(resizable_bar(256 << 20, 8 * gb).unwrap(), ("Off (the CPU sees 256 MB of video memory at a time)".into(), "Off".into()));
        assert!(resizable_bar(0, 8 * gb).is_err());
        assert_eq!(pcie(4, 8, 4, 8).unwrap(), ("Gen4 x8".into(), "Gen4 x8".into()));
        assert_eq!(pcie(4, 8, 1, 8).unwrap(), ("Gen4 x8 (now Gen1 x8: the GPU is saving power)".into(), "Gen4 x8".into()));
        assert_eq!(hags(Some(2)).unwrap(), "On");
        assert_eq!(hags(None).unwrap(), "Windows default (not set)");
        assert_eq!(game_mode(None).unwrap(), "On");
        assert_eq!(game_mode(Some(0)).unwrap(), "Off");
        assert_eq!(trim(Some(0)).unwrap(), "On");
        assert_eq!(trim(Some(1)).unwrap(), "Off");
        assert_eq!(memory_compression(Some(true)).unwrap(), "On");
        assert!(memory_compression(None).is_err());
        let pf = |v: &[&str]| page_file(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        assert_eq!(pf(&["?:\\pagefile.sys"]), "System managed (all drives)");
        assert_eq!(pf(&["C:\\pagefile.sys 0 0"]), "System managed on C:");
        assert_eq!(pf(&["C:\\pagefile.sys 4096 8192"]), "4096 to 8192 MB on C:");
        assert_eq!(pf(&[]), "None");
        assert_eq!(battery(83_000, 58_200, 312).unwrap(), "58.2 Wh of 83.0 Wh design (70 %), 312 cycles");
        assert_eq!(battery(83_000, 58_200, 0).unwrap(), "58.2 Wh of 83.0 Wh design (70 %)");
        assert!(battery(0, 0, 0).is_err());
        assert_eq!(own_use(36_000, 3_600_000, 20, 9 << 20), "0.05 % of the CPU on average since it started, 9.0 MB of memory");
        assert_eq!(own_use(10, 3_600_000, 20, 9 << 20), "under 0.01 % of the CPU on average since it started, 9.0 MB of memory");
    }
}
