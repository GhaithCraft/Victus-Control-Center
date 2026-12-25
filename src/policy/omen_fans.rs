//! Thermal stage of a single OMEN transition. No process, mouse or hardware access.
//! Do not assume that a selected power tile implies a specific fan setting.
use super::omen::{Mode, Node, Role, Task};
pub const FAN_TIMEOUT_MS: u64 = 16_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fan {
    Max,
    Auto,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Manual,
    EnableCurve,
    Auto,
}
impl Action {
    pub fn role(self) -> Role {
        match self {
            Self::Manual => Role::Fan(Fan::Manual),
            Self::EnableCurve => Role::Curve,
            Self::Auto => Role::Fan(Fan::Auto),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Auto => "Auto",
            Self::EnableCurve => "Dynamic fan curve",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub fan: Option<Fan>,
    pub curve: Option<bool>,
}
impl Reading {
    /// Never turn an inaccessible or indeterminate checkbox into 'unchecked'.
    /// Ignore a remembered curve while Auto/Max is the active fan selection.
    pub fn merge(self, other: Self) -> Option<Self> {
        let fan = agree(self.fan, other.fan)?;
        let curve = if fan == Some(Fan::Manual) {
            agree(self.curve, other.curve)?
        } else {
            None
        };
        Some(Self { fan, curve })
    }
}
fn agree<T: Copy + PartialEq>(a: Option<T>, b: Option<T>) -> Option<Option<T>> {
    if a.is_some() && b.is_some() && a != b {
        None
    } else {
        Some(a.or(b))
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Decision {
    Wait,
    Press(Action),
    Done,
    Reverted,
}
pub fn decide(task: Task, power: Option<Mode>, read: Reading) -> Decision {
    use Decision::*;
    if task == Task::Check || power != Mode::target(task) {
        return Wait;
    }
    match (task, read.fan, read.curve) {
        (Task::Performance, Some(Fan::Manual), Some(true)) => Done,
        (Task::Performance, Some(Fan::Manual), Some(false)) => Press(Action::EnableCurve),
        (Task::Performance, Some(Fan::Auto | Fan::Max), _) => Press(Action::Manual),
        (Task::Balanced, Some(Fan::Auto), _) => Done,
        (Task::Balanced, Some(Fan::Manual | Fan::Max), _) => Press(Action::Auto),
        _ => Wait,
    }
}

/// Two matching, time-separated samples per step. Once dispatched a request
/// only advances by observation. A delayed checkbox update cannot toggle twice.
#[derive(Debug)]
pub struct FanProbe {
    task: Task,
    prev: Option<(Reading, u64)>,
    sent: Option<Action>,
}
impl FanProbe {
    pub fn new(task: Task) -> Self {
        Self {
            task,
            prev: None,
            sent: None,
        }
    }
    pub fn reset_read(&mut self) {
        self.prev = None
    }
    pub fn sent(&mut self, action: Action) {
        self.sent = Some(action);
        self.reset_read();
    }
    pub fn observe(&mut self, power: Option<Mode>, sample: Option<Reading>, ms: u64) -> Decision {
        use Decision::*;
        if self.task == Task::Check || power.is_none() || sample.is_none() {
            self.reset_read();
            return Wait;
        }
        if power != Mode::target(self.task) {
            self.reset_read();
            return Reverted;
        }
        let r = sample.unwrap();
        let result = decide(self.task, power, r);
        if result == Wait {
            self.reset_read();
            return Wait;
        }
        if let Some((previous, since)) = self.prev {
            if previous == r {
                if ms.saturating_sub(since) < 400 {
                    return Wait;
                }
                if let Press(a) = result {
                    if let Some(last) = self.sent {
                        if a == last {
                            return Wait;
                        }
                        if !(last == Action::Manual && a == Action::EnableCurve) {
                            return Reverted;
                        }
                    }
                }
                return result;
            }
        }
        self.prev = Some((r, ms));
        Wait
    }
}

/// Frame of reference derived independently for each HP power row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    pub step: i32,
}
impl Anchor {
    pub fn from_row(nodes: &[Node], row: [usize; 3]) -> Self {
        let n = nodes[row[1]];
        Self {
            x: n.cx(),
            y: n.cy(),
            step: (nodes[row[2]].cx() - nodes[row[0]].cx()) / 2,
        }
    }
    pub fn fits(&self, n: Node) -> bool {
        let d = self.step;
        let x = (n.cx() - self.x) * 100;
        let y = (n.cy() - self.y) * 100;
        if d < 50 || d > 1500 || n.h > d / 2 || n.w > d * 3 / 2 || n.h < 3 || n.w < 3 {
            return false;
        }
        match n.role {
            Role::Fan(fan) => {
                let (lo, hi) = match fan {
                    Fan::Max => (-43, -10),
                    Fan::Auto => (-10, 10),
                    Fan::Manual => (10, 43),
                };
                (lo * d..hi * d).contains(&x) && (40 * d..147 * d).contains(&y) && n.w < d / 2
            }
            Role::Curve => (-180 * d..-40 * d).contains(&x) && (96 * d..245 * d).contains(&y),
            _ => false,
        }
    }
}
/// Reduce nested labels and buttons to a unique group. Ignore unrelated Auto
/// toggles (including power-mode rules), sliders and the Reference Temp list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    pub buttons: [usize; 3],
    pub curve: Option<usize>,
}
impl Group {
    pub fn find(anchor: Anchor, nodes: &[Node]) -> Option<Self> {
        let mut ids: [Option<usize>; 4] = [None; 4];
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| anchor.fits(**n)) {
            let j = match n.role {
                Role::Fan(Fan::Max) => 0,
                Role::Fan(Fan::Auto) => 1,
                Role::Fan(Fan::Manual) => 2,
                Role::Curve => 3,
                _ => continue,
            };
            if let Some(idx) = ids[j] {
                let old = nodes[idx];
                let limit = if j == 3 { (old.w + n.w) / 2 + 4 } else { anchor.step / 11 };
                if (old.cx() - n.cx()).abs() > limit || (old.cy() - n.cy()).abs() > anchor.step / 6 {
                    return None;
                }
                if old.w * old.h >= n.w * n.h {
                    continue;
                }
            }
            ids[j] = Some(i)
        }
        let [Some(a), Some(b), Some(c), curve] = ids else {
            return None;
        };
        let (l, m, r) = (nodes[a], nodes[b], nodes[c]);
        let d = anchor.step;
        let fits = |n: Node| (n.cy() - m.cy()).abs() <= d / 6 && (d / 9..=d * 2 / 5).contains(&(m.cx() - n.cx()).abs());
        if !fits(l) || !fits(r) || (l.cx() + r.cx() - m.cx() * 2).abs() > d / 6 {
            return None;
        }
        let curve = curve.filter(|&i| (d / 3..=d * 6 / 5).contains(&(nodes[i].cy() - m.cy())));
        Some(Self {
            buttons: [a, b, c],
            curve,
        })
    }
    pub fn target(self, action: Action) -> Option<usize> {
        match action {
            Action::Manual => Some(self.buttons[2]),
            Action::Auto => Some(self.buttons[1]),
            Action::EnableCurve => self.curve,
        }
    }
}

/// Some XAML versions only publish the checkbox, leaving the three-way
/// selector custom drawn. It still needs its own unambiguous target.
pub fn checkbox_index(a: Anchor, nodes: &[Node]) -> Option<usize> {
    let mut found = None;
    for (idx, node) in nodes.iter().enumerate().filter(|(_, n)| n.role == Role::Curve && a.fits(**n)) {
        if let Some(old) = found {
            let prev: Node = nodes[old];
            if (prev.cy() - node.cy()).abs() > a.step / 12 || (prev.cx() - node.cx()).abs() > (prev.w + node.w) / 2 + 4 {
                return None;
            }
            if prev.w * prev.h >= node.w * node.h {
                continue;
            }
        }
        found = Some(idx);
    }
    found
}
