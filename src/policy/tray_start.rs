//! Rules for the short startup interval of a companion that Victus launched.
//! No dependency on Windows. The adapter verifies the retained process handle.
use super::{game_tools::Tool, Ms, SECOND};

pub const WATCH_MS: Ms = 30 * SECOND;
const MINIMIZE_MS: Ms = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel {
    Auxiliary,
    Main,
    Sensors,
}

/// Test the window's identity in addition to its PID. Skinned GPU utilities can use
/// an uncaptioned dialog as their main panel. Keep standard message boxes, settings,
/// setup prompts, owned popups, overlay windows and disabled parents out of this path.
#[derive(Default, Clone, Copy)]
pub struct Window<'a> {
    pub title: &'a str,
    pub class: &'a str,
    pub can_minimize: bool,
    pub caption: bool,
    pub popup_owner: bool,
    pub modal: bool,
    pub excluded: bool,
}

// The version and architecture can vary. Require the whole title to match:
// a translated dialog such as "HWiNFO64 - ..." is not the main panel.
fn hwinfo_title(title: &str) -> bool {
    let Some(rest) = title.strip_prefix("hwinfo") else { return false };
    let rest = rest.trim_start_matches(['®', ' ']);
    let suffix = ["64a", "64", "32"].iter()
        .find_map(|arch| rest.strip_prefix(*arch))
        .unwrap_or(rest)
        .trim_start();
    if suffix.is_empty() {
        return true;
    }
    let version = suffix.strip_prefix('v').unwrap_or(suffix);
    version.starts_with(|c: char| c.is_ascii_digit()) && version.chars().all(|c| c.is_ascii_digit() || ". -()+".contains(c))
}

impl Window<'_> {
    pub fn panel(&self, tool: Tool) -> Option<Panel> {
        self.startup_panel(tool, false)
    }

    /// Quiet startup can hide immediately, so only recognize positive matches.
    /// The legacy path also accepts localized independent main windows.
    pub fn startup_panel(&self, tool: Tool, quiet: bool) -> Option<Panel> {
        if self.excluded || self.modal || self.class.is_empty() {
            return None;
        }
        let s = self.title.trim().to_lowercase();
        if s.contains(['?', '!'])
            || [
                "error",
                "warning",
                "license",
                "update",
                "settings",
                "properties",
                "setup",
                "install",
                "welcome",
                "question",
                "eula",
                "alert",
                "options",
                "preferences",
                "confirmation",
                "about",
                "failed",
                "registration",
                "activation",
                "conflict",
            ]
            .iter()
            .any(|w| s.contains(w))
        {
            return None;
        }
        let ordinary = self.can_minimize && !self.popup_owner;
        let skin = !self.caption && !self.popup_owner;
        let versioned = |prefix: &str| {
            s.strip_prefix(prefix).is_some_and(|tail| {
                if tail.is_empty() {
                    return true;
                }
                let tail = tail.trim_start_matches([' ', '-', 'v', '®']);
                tail.starts_with(|c: char| c.is_ascii_digit()) && tail.chars().all(|c| c.is_ascii_digit() || ". -()+".contains(c))
            })
        };
        match tool {
            Tool::Hwinfo => {
                if quiet {
                    let named = |panel: &str| s.split_once(" - ").is_some_and(|(a, b)| {
                        (a == panel && hwinfo_title(b)) || (b == panel && hwinfo_title(a))
                    });
                    // 8.60: "HWiNFO® 64 v8.60-6120 Sensors Status {4.4%}"
                    let current = s.split_once(" sensors status").is_some_and(|(app, rest)| {
                        hwinfo_title(app) && (rest.is_empty() || (rest.starts_with(" {") && rest.ends_with('}')))
                    });
                    return if self.can_minimize && (s == "sensor status" || current || named("sensor status")) {
                        Some(Panel::Sensors)
                    } else if self.can_minimize && named("system summary") {
                        Some(Panel::Auxiliary)
                    } else if ordinary && hwinfo_title(&s) {
                        Some(Panel::Main)
                    } else {
                        None
                    };
                }
                let hwi = s.starts_with("hwinfo") || s.contains(" - hwinfo");
                if self.can_minimize && (s == "sensor status" || (hwi && s.contains("sensor status"))) {
                    return Some(Panel::Sensors);
                }
                if self.can_minimize && hwi && s.contains("system summary") {
                    return Some(Panel::Auxiliary);
                }
                if ordinary && hwi {
                    return Some(Panel::Main);
                }
            }
            Tool::Afterburner => {
                if (ordinary || skin) && versioned("msi afterburner") {
                    return Some(Panel::Main);
                }
                if self.can_minimize && matches!(s.as_str(), "msi afterburner hardware monitor" | "hardware monitor") {
                    return Some(Panel::Auxiliary);
                }
            }
            Tool::Rtss => {
                if (ordinary || skin) && (versioned("rivatuner statistics server") || versioned("rtss")) {
                    return Some(Panel::Main);
                }
            }
        }
        // Localized titles may not have any of the English strings. A normal
        // independently minimizable top-level frame also qualifies.
        if !quiet && ordinary && self.caption && !s.is_empty() && self.class != "#32770" {
            return Some(Panel::Main);
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Minimize,
    Hide,
}

#[derive(Debug, Clone, Copy)]
enum State {
    Minimizing(Ms),
    Parked,
}

/// Remember each individual window only during launch. Once parked, a subsequent
/// restore belongs to the user. A late, distinct sensor window gets its own turn.
pub struct Startup {
    started: Ms,
    pid: u32,
    quiet: bool,
    user_opened: bool,
    windows: Vec<(usize, State)>,
}

impl Startup {
    pub fn new(pid: u32, now: Ms) -> Self {
        Self::with_mode(pid, now, false)
    }

    pub fn with_mode(pid: u32, now: Ms, quiet: bool) -> Self {
        Self {
            started: now,
            pid,
            quiet,
            user_opened: false,
            windows: Vec::new(),
        }
    }

    pub fn quiet(&self) -> bool {
        self.quiet
    }

    pub fn active(&self, now: Ms, live_pid: Option<u32>) -> bool {
        !self.user_opened && self.pid != 0 && live_pid == Some(self.pid) && (0..WATCH_MS).contains(&now.saturating_sub(self.started))
    }

    /// A user can open a tool from its own notification icon before this watch
    /// has ever seen its window. Don't treat that request as a late startup panel.
    pub fn manual_show(&mut self, id: usize) {
        if self.quiet && id != 0 {
            // A tool's tray command may also open a distinct sensor window.
            // Stop the entire startup watch once the user takes control.
            self.user_opened = true;
            return;
        }
        if let Some((_, state)) = self.windows.iter_mut().find(|(key, _)| *key == id) {
            *state = State::Parked;
        } else if id != 0 && self.windows.len() < 16 {
            self.windows.push((id, State::Parked));
        }
    }

    pub fn hidden(&mut self, id: usize) {
        if let Some((_, state)) = self.windows.iter_mut().find(|(key, _)| *key == id) {
            *state = State::Parked;
        }
    }

    pub fn step(
        &mut self,
        now: Ms,
        live_pid: Option<u32>,
        id: usize,
        visible: bool,
        minimized: bool,
        can_minimize: bool,
    ) -> Option<Step> {
        if id == 0 || !self.active(now, live_pid) {
            return None;
        }
        if !visible {
            self.hidden(id);
            return None;
        }
        if let Some((_, state)) = self.windows.iter_mut().find(|(key, _)| *key == id) {
            if let State::Minimizing(t) = *state {
                if minimized || now.saturating_sub(t) >= MINIMIZE_MS {
                    *state = State::Parked;
                    return Some(Step::Hide);
                }
            }
            return None;
        }
        if self.windows.len() >= 16 {
            return None;
        }
        if self.quiet || minimized || !can_minimize {
            self.windows.push((id, State::Parked));
            Some(Step::Hide)
        } else {
            self.windows.push((id, State::Minimizing(now)));
            Some(Step::Minimize)
        }
    }
}
