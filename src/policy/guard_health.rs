//! Guard health (guard_health.go, 11.11.2): no condition may disable display or sleep
//! recognition until the program restarts. A leftover recovery record, hotkeys or display
//! notifications that failed to register, and a worker that never exits are each cleared by
//! the program itself, and logged.

use super::{Ms, SECOND};

/// What Windows reports for one device listed in a recovery record.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DevState {
    pub present: bool,
    pub started: bool,
    pub problem: u32,
}

/// A recovery record can be cleared when every device it lists is either working (present,
/// started, no problem code) or not present. 12.0.2: the guard's disable is not persistent,
/// so a device that was unplugged (or is still being re-detected) keeps nothing of it and
/// starts normally when it is back; 11.x kept the record until the mouse returned to the same
/// port, which blocked every later guard after the mouse was unplugged during one.
pub fn record_resolved(states: &[DevState]) -> bool {
    states.iter().all(|s| !s.present || (s.started && s.problem == 0))
}

/// A worker restores each mouse within about 18 s; a release running this long is stuck.
pub const RELEASE_DEADLINE: Ms = 90 * SECOND;

pub fn release_overdue(releasing: bool, since: Option<Ms>, now: Ms) -> bool {
    releasing && since.is_some_and(|s| now - s >= RELEASE_DEADLINE)
}

/// Display-off confirmation for Turn display off: Windows normally reports "display off"
/// within a second or two. After OFF_CONFIRM_WAIT the program asks Windows for the display
/// state once, then waits OFF_RECHECK_GRACE before concluding the display did not turn off.
pub const OFF_CONFIRM_WAIT: Ms = 8 * SECOND;
pub const OFF_RECHECK_GRACE: Ms = 3 * SECOND;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffCheck {
    Wait,
    Recheck,
    GiveUp,
}

pub fn off_confirmation(seen: bool, sent: bool, sent_at: Ms, rechecked_at: Option<Ms>, now: Ms) -> OffCheck {
    if seen || !sent {
        return OffCheck::Wait;
    }
    match rechecked_at {
        None if now - sent_at > OFF_CONFIRM_WAIT => OffCheck::Recheck,
        Some(r) if now - r > OFF_RECHECK_GRACE => OffCheck::GiveUp,
        _ => OffCheck::Wait,
    }
}

/// Why a sleep was not protected while a guard was already active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSleep {
    /// A protection for this sleep is already armed or arming.
    Protected,
    /// The previous protection is still restoring the mouse.
    Restoring,
}

pub fn active_sleep_state(protected: bool, releasing: bool) -> ActiveSleep {
    if protected && releasing {
        ActiveSleep::Restoring
    } else {
        ActiveSleep::Protected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_resolved_cases() {
        let ok = DevState { present: true, started: true, problem: 0 };
        let none = DevState::default();
        let cases: Vec<(&str, Vec<DevState>, bool)> = vec![
            ("empty record", vec![], true),
            ("mouse back and working", vec![ok], true),
            ("two mice back", vec![ok, ok], true),
            // 12.0.2: not present (unplugged, or still being re-detected): the disable did not
            // persist, so it starts normally when it is back; 11.x waited for it.
            ("mouse not present (unplugged or re-detecting)", vec![none], true),
            ("reported started but not present", vec![DevState { started: true, ..none }], true),
            ("one of two unplugged", vec![ok, none], true),
            ("still disabled by us (problem code 22)", vec![DevState { present: true, problem: 22, ..none }], false),
            ("present but not started", vec![DevState { present: true, ..none }], false),
            ("started with another problem", vec![DevState { present: true, started: true, problem: 10 }], false),
            ("one working, one still disabled", vec![ok, DevState { present: true, problem: 22, ..none }], false),
        ];
        for (name, states, want) in cases {
            assert_eq!(record_resolved(&states), want, "{name}");
        }
    }

    #[test]
    fn release_overdue_cases() {
        let t0: Ms = 1_800_000_000_000;
        for (releasing, since, after, want) in [
            (true, Some(t0), 89 * SECOND, false),
            (true, Some(t0), 90 * SECOND, true),
            (true, None, 3600 * SECOND, false), // release start unknown: never guess
            (false, Some(t0), 3600 * SECOND, false), // an armed guard may last for hours (sleep)
        ] {
            assert_eq!(release_overdue(releasing, since, t0 + after), want, "{releasing} {since:?} {after}");
        }
    }

    #[test]
    fn off_confirmation_cases() {
        let sent: Ms = 1_800_000_000_000;
        let at = |d: Ms| sent + d;
        let cases = [
            ("display-off command not sent yet", false, false, None, at(30 * SECOND), OffCheck::Wait),
            ("confirmed", true, true, None, at(30 * SECOND), OffCheck::Wait),
            ("waiting within 8 s", false, true, None, at(8 * SECOND), OffCheck::Wait),
            ("8 s without confirmation: ask Windows again", false, true, None, at(8 * SECOND + 1), OffCheck::Recheck),
            ("recheck answered: off", true, true, Some(at(9 * SECOND)), at(20 * SECOND), OffCheck::Wait),
            ("within the recheck grace", false, true, Some(at(9 * SECOND)), at(12 * SECOND), OffCheck::Wait),
            ("recheck unanswered: give up", false, true, Some(at(9 * SECOND)), at(12 * SECOND + 1), OffCheck::GiveUp),
        ];
        for (name, seen, is_sent, rechecked, now, want) in cases {
            assert_eq!(off_confirmation(seen, is_sent, sent, rechecked, now), want, "{name}");
        }
    }

    #[test]
    fn active_sleep_state_cases() {
        assert_eq!(active_sleep_state(true, true), ActiveSleep::Restoring, "a protection restoring the mouse cannot cover a new sleep");
        assert_eq!(active_sleep_state(true, false), ActiveSleep::Protected, "an armed protection covers a repeated suspend notification");
    }
}
