//! Protected Sleep (protected_policy.go): power broadcasts are not proof of an interactive
//! return; S0 may report resume with the display still off. Only a confirmed dark → visible
//! display ends a protected sleep cycle.

use super::{Ms, SECOND};

/// PBT_APMRESUMESUSPEND (7), PBT_APMRESUMEAUTOMATIC (18) and PBT_APMSUSPEND (4) release a
/// display-off guard; a protected sleep waits for the display instead.
pub fn release_for_power_event(protected: bool, _requested: bool, event: u32) -> bool {
    !protected && matches!(event, 4 | 7 | 18)
}

/// Lock/unlock (7, 8) can happen during the transition: protected sleep waits for display
/// confirmation. A display-off guard goes on through a lock (7) when a key on the lock screen
/// can end it (`lock_screen_exit`), 12.5.2: Windows locks the session a while after the screen
/// goes off when it asks for sign-in after you have been away, 15 minutes later on the owner's
/// laptop, and that ended the guard. The mouse came back on and the display timeout went back
/// to never, so the next nudge lit the screen for hours. Other session changes stay fail-open.
pub fn release_for_session_event(protected: bool, lock_screen_exit: bool, event: u32) -> bool {
    if protected {
        return event != 7 && event != 8;
    }
    !(event == 7 && lock_screen_exit)
}

/// A session change (WM_WTSSESSION_CHANGE), in words for the log.
pub fn session_event_name(event: u32) -> &'static str {
    match event {
        1 => "console connected",
        2 => "console disconnected",
        3 => "remote connected",
        4 => "remote disconnected",
        5 => "signed in",
        6 => "signed out",
        7 => "locked",
        8 => "unlocked",
        9 => "remote control changed",
        10 => "created",
        11 => "ended",
        _ => "changed",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepPhase {
    AwaitOff,
    Dark,
    ReturnPending,
}

pub const RESUME_SETTLE: Ms = 350;
pub const CONFIRM_OFF_TIMEOUT: Ms = 8 * SECOND;

/// The protected-sleep state machine. A resume broadcast or input alone cannot advance it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SleepCycle {
    pub phase: SleepPhase,
    pub started: Ms,
    pub visible_since: Option<Ms>,
}

impl SleepCycle {
    pub fn new(now: Ms, already_off: bool) -> SleepCycle {
        SleepCycle { phase: if already_off { SleepPhase::Dark } else { SleepPhase::AwaitOff }, started: now, visible_since: None }
    }

    /// A GUID_CONSOLE_DISPLAY_STATE value: 0 off, 1 on, 2 dimmed.
    pub fn display(&mut self, value: u32, now: Ms) {
        match value {
            0 => {
                self.phase = SleepPhase::Dark;
                self.visible_since = None;
            }
            1 | 2 if self.phase == SleepPhase::Dark => {
                self.phase = SleepPhase::ReturnPending;
                self.visible_since = Some(now);
            }
            _ => {}
        }
    }

    pub fn release_reason(&self, now: Ms) -> Option<&'static str> {
        match self.phase {
            SleepPhase::AwaitOff if now - self.started >= CONFIRM_OFF_TIMEOUT => Some("sleep display-off confirmation timeout"),
            SleepPhase::ReturnPending if self.visible_since.is_some_and(|v| now - v >= RESUME_SETTLE) => Some("confirmed display return"),
            _ => None,
        }
    }
}

/// Counts only continuously observed time without a heartbeat: a long gap between two
/// observations may be sleep or a suspended process, not proof that the UI died.
pub fn stale_heartbeat_elapsed(previous: Option<Ms>, now: Ms, changed: bool, stale: Ms) -> Ms {
    match previous {
        Some(p) if !changed && (0..=2 * SECOND).contains(&(now - p)) => stale + (now - p),
        _ => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspendAction {
    Ignore,
    StartAuto,
    ReleaseDisplay,
}

pub fn suspend_action(active: bool, protected: bool, enabled: bool) -> SuspendAction {
    match (active, protected, enabled) {
        (true, true, _) => SuspendAction::Ignore,
        (true, false, _) => SuspendAction::ReleaseDisplay,
        (false, _, true) => SuspendAction::StartAuto,
        (false, _, false) => SuspendAction::Ignore,
    }
}

/// Once fully armed, a completed cycle can survive a long sleep. A late worker that has not
/// armed yet must not disable a mouse after resume.
pub fn auto_arm_allowed(now: i64, deadline: i64, armed: bool) -> bool {
    armed || (deadline > 0 && now < deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_events() {
        for (protected, requested, event, want) in [
            (true, true, 4, false), (true, true, 18, false), (true, true, 7, false), (true, false, 7, false),
            (false, true, 4, true), (false, true, 18, true), (false, true, 7, true), (false, true, 0, false),
        ] {
            assert_eq!(release_for_power_event(protected, requested, event), want, "{protected} {requested} {event}");
        }
    }

    #[test]
    fn session_events() {
        assert!(!release_for_session_event(true, false, 7) && !release_for_session_event(true, false, 8) && release_for_session_event(false, false, 7));
    }

    #[test]
    fn a_lock_does_not_end_the_guard() {
        // Windows locking the session while the screen is off: the guard goes on when a key on
        // the lock screen can end it, and ends as before when it cannot (12.5.2).
        assert!(!release_for_session_event(false, true, 7) && release_for_session_event(false, false, 7));
        // Unlocking, signing out, a remote session: the guard ends, whatever the lock screen.
        for e in [1, 2, 3, 4, 5, 6, 8, 9, 10, 11] {
            assert!(release_for_session_event(false, true, e) && release_for_session_event(false, false, e), "{e}");
        }
        assert_eq!((session_event_name(7), session_event_name(8), session_event_name(42)), ("locked", "unlocked", "changed"));
    }

    #[test]
    fn watchdog_observation() {
        let start: Ms = 5_000_000;
        assert_eq!(stale_heartbeat_elapsed(Some(start), start + 3600 * SECOND, false, 11 * SECOND), 0, "sleep gap counted");
        assert_eq!(stale_heartbeat_elapsed(Some(start), start + SECOND, true, 11 * SECOND), 0, "fresh heartbeat counted");
        assert_eq!(stale_heartbeat_elapsed(Some(start), start + SECOND, false, 11 * SECOND), 12 * SECOND, "continuous stale heartbeat");
    }

    #[test]
    fn automatic_suspend_action() {
        use SuspendAction::*;
        for (active, protected, enabled, want) in [
            (false, false, true, StartAuto), (false, false, false, Ignore),
            (true, false, true, ReleaseDisplay), (true, false, false, ReleaseDisplay),
            (true, true, true, Ignore), (true, true, false, Ignore),
        ] {
            assert_eq!(suspend_action(active, protected, enabled), want, "{active} {protected} {enabled}");
        }
    }

    /// From guard_health_test.go: the suspend decision itself is unchanged by 11.11.2.
    #[test]
    fn suspend_action_unchanged() {
        use SuspendAction::*;
        for (active, protected, enabled, want) in [
            (false, false, true, StartAuto), (false, false, false, Ignore), (true, false, true, ReleaseDisplay), (true, true, true, Ignore),
        ] {
            assert_eq!(suspend_action(active, protected, enabled), want);
        }
    }

    #[test]
    fn auto_arm_deadline() {
        for (now, deadline, armed, want) in [(100, 200, false, true), (200, 200, false, false), (500, 200, false, false), (500, 200, true, true), (100, 0, false, false)] {
            assert_eq!(auto_arm_allowed(now, deadline, armed), want, "{now} {deadline} {armed}");
        }
    }

    /// Regression for 18:32:30 and 18:32:48 in the supplied events.log:
    /// suspend -> armed -> display off -> resume notification while dark.
    #[test]
    fn reported_sleep_trace() {
        let now: Ms = 0;
        let mut c = SleepCycle::new(now, false);
        c.display(0, now);
        for ev in [7, 18, 7, 4, 18] {
            assert!(!release_for_power_event(true, true, ev), "premature release on {ev}");
            assert_eq!(c.release_reason(now + 3600 * SECOND), None, "dark cycle released");
        }
        assert!(!release_for_session_event(true, true, 7) && !release_for_session_event(true, true, 8), "session event released dark cycle");
        let wake = now + 3600 * SECOND;
        c.display(1, wake);
        assert_eq!(c.release_reason(wake + 349), None, "released before settling");
        assert_eq!(c.release_reason(wake + 350), Some("confirmed display return"));
    }

    #[test]
    fn sleep_display_event_ordering() {
        let now: Ms = SECOND;
        let mut c = SleepCycle::new(now, false);
        c.display(1, now);
        assert_eq!(c.release_reason(now + SECOND), None, "initial visible event released");
        assert!(c.release_reason(now + 8 * SECOND).is_some(), "missing off event must fail open");
        let mut c = SleepCycle::new(now, true);
        c.display(1, now + SECOND);
        c.display(0, now + 1100);
        assert_eq!(c.release_reason(now + 3600 * SECOND), None, "transient on released dark cycle");
        c.display(2, now + 3600 * SECOND);
        c.display(1, now + 3600 * SECOND + 200);
        assert!(c.release_reason(now + 3600 * SECOND + 350).is_some(), "stable visible display did not release");
    }
}
