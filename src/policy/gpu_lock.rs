//! Recognises the graphics card stuck at its lowest clock after the charger is plugged back in
//! (15.9.0). Measured on the laptop on 2026-12-28: 210 MHz at 100 % load, 88 to 94 W reported at
//! 46 °C, and the driver's software power cap active all the time. The card believes the wrong
//! power reading and slows itself down. Hibernating cleared it; a display driver reset did not.

/// nvmlClocksEventReasonSwPowerCap.
const POWER_CAP: u64 = 0x4;
/// Samples in a row before a change counts.
const FOUND: u8 = 4;
const CLEARED: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub clock_mhz: u32,
    pub watts: f64,
    pub reasons: u64,
}

impl Sample {
    /// At 300 MHz or less a healthy card draws a few watts, so 40 W there is a wrong reading.
    pub fn stuck(&self) -> bool {
        self.clock_mhz > 0 && self.clock_mhz <= 300 && self.watts >= 40.0 && self.reasons & POWER_CAP != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Found,
    Cleared,
}

#[derive(Debug, Default)]
pub struct Lock {
    pub stuck: bool,
    /// Samples in a row that disagree with `stuck`.
    against: u8,
}

impl Lock {
    pub fn add(&mut self, s: Sample) -> Option<Change> {
        if s.stuck() == self.stuck {
            self.against = 0;
            return None;
        }
        self.against += 1;
        if self.against < if self.stuck { CLEARED } else { FOUND } {
            return None;
        }
        *self = Lock { stuck: !self.stuck, against: 0 };
        Some(if self.stuck { Change::Found } else { Change::Cleared })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(clock_mhz: u32, watts: f64, reasons: u64) -> Sample {
        Sample { clock_mhz, watts, reasons }
    }

    #[test]
    fn the_recorded_fault_is_found_and_its_end_too() {
        let mut lock = Lock::default();
        let bad = [s(210, 88.52, 4), s(210, 85.08, 4), s(210, 93.25, 4), s(210, 92.63, 4)];
        assert_eq!(bad.map(|x| lock.add(x)), [None, None, None, Some(Change::Found)]);
        assert_eq!(lock.add(bad[0]), None);
        assert_eq!(lock.add(s(210, 2.65, 1)), None);
        assert_eq!(lock.add(s(780, 10.43, 1)), Some(Change::Cleared));
    }

    #[test]
    fn idle_and_loaded_cards_are_healthy() {
        // Idle, a game at its power limit, a heat limit, and a card that is off.
        for x in [s(210, 2.65, 1), s(2310, 83.0, 4), s(300, 20.0, 4), s(210, 88.0, 0x20), s(0, 88.0, 4)] {
            assert!(!x.stuck(), "{x:?}");
        }
        // One good sample in between starts the count again.
        let mut lock = Lock::default();
        for x in [s(210, 88.0, 4), s(210, 88.0, 4), s(210, 88.0, 4), s(900, 12.0, 1), s(210, 88.0, 4)] {
            assert_eq!(lock.add(x), None);
        }
    }
}
