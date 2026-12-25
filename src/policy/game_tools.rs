//! Lifecycle shared by the three game companions. The caller owns the actual process
//! handles. A matching name only suppresses a launch. It never grants ownership.
use super::{Ms, SECOND};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[repr(usize)]
pub enum Tool {
    Hwinfo,
    Rtss,
    Afterburner,
}

use Tool::*;

pub const START: [Tool; 3] = [Hwinfo, Rtss, Afterburner];
pub const STOP: [Tool; 3] = [Afterburner, Rtss, Hwinfo];
pub type Flags = [bool; 3];

/// Whether Afterburner would do anything by itself with these settings files: apply GPU values
/// at its start, switch profiles, run its fan curve, draw an overlay, log, or answer a hotkey.
/// Saved profiles that nothing loads do not count.
pub fn afterburner_useful<'a>(files: impl IntoIterator<Item = &'a str>) -> bool {
    files.into_iter().any(|text| {
        let mut startup = false;
        text.lines().any(|line| {
            let line = line.trim();
            if line.starts_with('[') {
                startup = line.eq_ignore_ascii_case("[Startup]");
                return false;
            }
            let Some((key, value)) = line.split_once('=') else { return false };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            let set = value.trim_end_matches(['h', 'H']).chars().any(|c| c != '0');
            if startup {
                return key != "format" && set;
            }
            match key.as_str() {
                "profile2d" | "profile3d" => value.parse::<i32>().is_ok_and(|n| n >= 0),
                "swautofancontrol" | "enablelog" | "showosdtime" | "showinosd" => set,
                _ => key.ends_with("hotkey") && set,
            }
        })
    })
}

impl Tool {
    pub const fn i(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Hwinfo => "HWiNFO",
            Rtss => "RTSS",
            Afterburner => "MSI Afterburner",
        }
    }

    pub fn exe(self) -> &'static str {
        match self {
            Hwinfo => "HWiNFO64.exe",
            Rtss => "RTSS.exe",
            Afterburner => "MSIAfterburner.exe",
        }
    }

    pub fn from_process(name: &str) -> Option<Self> {
        if ["HWiNFO64.exe", "HWiNFO32.exe", "HWiNFO64A.exe", "HWiNFO.exe"]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
        {
            Some(Hwinfo)
        } else {
            [Rtss, Afterburner].into_iter().find(|t| t.exe().eq_ignore_ascii_case(name))
        }
    }

    /// The Windows side also checks that the file exists in a discovered installation.
    /// Never run command lines, shell links, device paths or paths relative to the app.
    pub fn matches_path(self, path: &str) -> bool {
        let b = path.as_bytes();
        if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !matches!(b[2], b'\\' | b'/') {
            return false;
        }
        let rest = &path[3..];
        !rest.contains([':', '"', '<', '>', '*', '?', '|'])
            && !rest.chars().any(char::is_control)
            && rest.split(['/', '\\']).all(|p| !p.is_empty() && !p.ends_with(['.', ' ']))
            && Self::from_process(super::hwinfo_launch::win_base(path)) == Some(self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Launch(Tool),
    Close(Tool),
}

#[derive(Default, Debug)]
pub struct Session {
    delay: Option<Ms>,
    quiet: Option<Ms>,
    tried: Flags,
}

impl Session {
    pub fn active(&self) -> bool {
        self.delay.is_some()
    }
    pub fn playing(&self) -> bool {
        self.active() && self.quiet.is_none()
    }

    pub fn remaining(&self, now: Ms) -> Option<Ms> {
        Some((self.delay? - now.saturating_sub(self.quiet?)).max(0))
    }

    pub fn retry(&mut self, tool: Tool) {
        self.tried[tool.i()] = false;
    }

    /// An unreadable snapshot is neither a new game nor proof of a continuous absence.
    pub fn scan_failed(&mut self) {
        self.quiet = None;
    }

    /// Some(delay in seconds) means at least one listed process was present. Take
    /// the delay from the first game, even if another game runs at the same time.
    /// 'owned' excludes any test or app-lifetime HWiNFO. Only real handle owners
    /// may be supplied as true by the platform.
    pub fn reconcile(&mut self, now: Ms, game: Option<i32>, enabled: Flags, running: Flags, owned: Flags) -> Vec<Action> {
        let mut actions = Vec::new();
        if !enabled.contains(&true) {
            self.delay = None;
            self.quiet = None;
        } else if let Some(delay) = game {
            self.quiet = None;
            self.delay.get_or_insert(Ms::from(delay.clamp(0, 600)) * SECOND);
        } else if self.active() {
            self.quiet.get_or_insert(now);
            if self.remaining(now) == Some(0) {
                self.delay = None;
                self.quiet = None;
            }
        }
        for tool in STOP {
            let i = tool.i();
            if !enabled[i] || !self.active() {
                if self.tried[i] && owned[i] {
                    actions.push(Action::Close(tool));
                }
                self.tried[i] = false;
            }
        }
        if game.is_some() {
            for tool in START {
                let i = tool.i();
                if enabled[i] && !self.tried[i] {
                    self.tried[i] = true;
                    // No periodic restarts when a tool exits, fails to launch, or
                    // stops sharing data. Another session or an explicit retry can try again.
                    if !running[i] && !owned[i] {
                        actions.push(Action::Launch(tool));
                    }
                }
            }
        }
        actions
    }
}

/// A close request is asynchronous. Give MSI time to exit before closing RTSS,
/// since a still-running monitor can start its server again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseStep {
    Wait,
    Request,
    Finished,
    LeftOpen,
    EndHidden,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Closing {
    sent: Option<Ms>,
    asks_left: u8,
}

impl Closing {
    /// HWiNFO sometimes ignores a close request and is never ended by force, so ask it again.
    pub fn new(t: Tool) -> Self {
        Self { sent: None, asks_left: if t == Tool::Hwinfo { 3 } else { 0 } }
    }

    pub fn asked(&self) -> bool {
        self.sent.is_some()
    }

    pub fn deadline_reached(&self, now: Ms) -> bool {
        self.sent.is_some_and(|t| now.saturating_sub(t) >= 4 * SECOND)
    }

    pub fn step(&mut self, now: Ms, alive: bool, defer: bool, allow_end_hidden: bool, hidden: bool) -> CloseStep {
        if !alive {
            return CloseStep::Finished;
        }
        if self.sent.is_some() {
            if !self.deadline_reached(now) {
                return CloseStep::Wait;
            }
            if self.asks_left > 0 {
                self.asks_left -= 1;
                self.sent = Some(now);
                return CloseStep::Request;
            }
            if allow_end_hidden && hidden {
                CloseStep::EndHidden
            } else {
                CloseStep::LeftOpen
            }
        } else if defer {
            CloseStep::Wait
        } else {
            self.sent = Some(now);
            CloseStep::Request
        }
    }
}

/// Verify the original Afterburner process while the game is still live.
/// A single fresh snapshot after the backoff may authorize a shell retry.
/// Do not adopt a hand-off process or relaunch after a stable run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MsiStart {
    #[default]
    Idle,
    Watching {
        second: bool,
    },
    RetryAfter(Ms),
    Running,
    Failed,
}

impl MsiStart {
    pub fn lost(&mut self, now: Ms, early: bool) {
        *self = match *self {
            Self::Watching { second: false } if early => Self::RetryAfter(now + 2500),
            Self::Watching { .. } if early => Self::Failed,
            _ => Self::Idle,
        };
    }

    /// Called only on a complete game and companion process snapshot.
    pub fn poll(&mut self, now: Ms, eligible: bool, name_seen: bool, owned_age: Option<i64>) -> bool {
        if !eligible || (name_seen && owned_age.is_none()) {
            *self = Self::Idle;
            return false;
        }
        if let Some(age) = owned_age {
            if age >= 10 && matches!(self, Self::Watching { .. }) {
                *self = Self::Running;
            }
            return false;
        }
        if let Self::RetryAfter(due) = *self {
            if now >= due && now - due <= 15000 {
                *self = Self::Watching { second: true };
                return true;
            }
            if now > due {
                *self = Self::Failed;
            }
        }
        false
    }
}
