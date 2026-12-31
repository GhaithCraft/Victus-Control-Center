//! Screen off by itself while you are away (15.11.0): when it goes off, and what wakes it. It is
//! separate from the display guard: no mouse is switched off and no administrator is needed.

use super::display_guard::InputSource;
use super::{Ms, SECOND};

pub const MINUTES: [u32; 11] = [1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 120];
pub const DEFAULT_MINUTES: u32 = 15;
/// While something keeps the screen on (a video, a game in front), it is looked at this often.
const HELD_CHECK: Ms = 30 * SECOND;

/// The next longer or shorter time on offer.
pub fn step(now: u32, longer: bool) -> u32 {
    if longer {
        MINUTES.into_iter().find(|&m| m > now).unwrap_or(MINUTES[MINUTES.len() - 1])
    } else {
        MINUTES.into_iter().rev().find(|&m| m < now).unwrap_or(MINUTES[0])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Off,
    LookIn(Ms),
}

/// `idle`: time without mouse or keyboard; `since`: time since the screen last came back, so a
/// screen lit without you is not turned off at once.
pub fn next(idle: Ms, since: Ms, minutes: u32, held: bool) -> Next {
    let left = minutes as Ms * 60 * SECOND - idle.min(since);
    match (left <= 0, held) {
        (true, false) => Next::Off,
        (true, true) => Next::LookIn(HELD_CHECK),
        (false, _) => Next::LookIn(left.max(SECOND)),
    }
}

/// Only your mouse, touchpad or keyboard wakes the screen. A device that has just been connected,
/// or that a charger or hub change reset, sends input nobody made.
pub fn wakes(source: InputSource, device_changed: bool) -> bool {
    match source {
        InputSource::Keyboard | InputSource::Other => true,
        InputSource::UsbMouse => !device_changed,
        InputSource::NewDevice => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_goes_off_after_your_time() {
        let min = 60 * SECOND;
        assert_eq!(next(14 * min, 99 * min, 15, false), Next::LookIn(min));
        assert_eq!(next(15 * min, 99 * min, 15, false), Next::Off);
        // A video or a game in front keeps it on; then it goes off without a new wait.
        assert_eq!(next(20 * min, 99 * min, 15, true), Next::LookIn(HELD_CHECK));
        // Lit without you a minute ago.
        assert_eq!(next(99 * min, min, 15, false), Next::LookIn(14 * min));
    }

    #[test]
    fn only_touch_wakes_it() {
        assert!(wakes(InputSource::Keyboard, true) && wakes(InputSource::Other, true));
        assert!(wakes(InputSource::UsbMouse, false) && !wakes(InputSource::UsbMouse, true));
        assert!(!wakes(InputSource::NewDevice, false));
    }

    #[test]
    fn times_step_within_the_list() {
        assert_eq!((step(15, true), step(15, false)), (20, 10));
        assert_eq!((step(120, true), step(1, false)), (120, 1));
        assert_eq!((step(7, true), step(7, false)), (10, 5));
    }
}
