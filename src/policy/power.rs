//! Power requests (power_policy.go): keeping the PC awake is opt-in and valid only during a
//! confirmed display-off guard cycle. Protected Sleep must never assert ES_SYSTEM_REQUIRED.

pub fn sleep_wanted(active: bool, requested: bool, confirmed_off: bool, releasing: bool, enabled: bool) -> bool {
    active && requested && confirmed_off && !releasing && enabled
}

pub fn sleep_wanted_for_mode(protected: bool, active: bool, requested: bool, confirmed_off: bool, releasing: bool, enabled: bool) -> bool {
    !protected && sleep_wanted(active, requested, confirmed_off, releasing, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(mask: u32) -> [bool; 5] {
        [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0, mask & 16 != 0]
    }

    #[test]
    fn sleep_policy_all_states() {
        for mask in 0..32 {
            let [a, r, c, l, e] = bits(mask);
            assert_eq!(sleep_wanted(a, r, c, l, e), mask == 23, "mask {mask}");
        }
    }

    #[test]
    fn protected_sleep_never_prevents_sleep() {
        for mask in 0..32 {
            let [a, r, c, l, e] = bits(mask);
            assert!(!sleep_wanted_for_mode(true, a, r, c, l, e), "protected sleep asserted request at {mask}");
            assert_eq!(sleep_wanted_for_mode(false, a, r, c, l, e), mask == 23, "display guard changed at {mask}");
        }
    }
}
