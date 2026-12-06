//! Display guard (display_guard.go, 11.10.0 and 11.11.3).
//!
//! Re-wakes: a display that comes back on with no input since it went off was turned on by
//! something else, so it is turned off again; re-offs are counted over REWAKE_WINDOW, so
//! occasional wakes over a long guard are each answered while a display that something keeps
//! turning on is given up on. Input means the user woke it, and the guard ends.
//!
//! Device changes while armed: a disabled mouse comes back enabled whenever Windows detects
//! it again (a USB device plugged in nearby, the mouse replugged, waking). Each external
//! USB mouse found working while armed is journaled when new and disabled as well, and the
//! guard continues, up to the limits below.
//!
//! 12.0.1: until it is switched off again, such a mouse works for a moment, and its input
//! wakes the display. Input is therefore told apart by its source: input from an external USB
//! mouse is not you coming back, so the display is turned off again and the guard continues;
//! a keyboard, the touchpad or any other device still ends the guard.
//!
//! 12.0.2: the same holds for every device. Connecting or removing any device, or plugging the
//! charger in or out, never ends the guard: a display it wakes is turned off again at once and
//! not counted against DISPLAY_RETRIES (`Wakes`), also when Windows reports the change after
//! the display came on. Input from a USB keyboard or mouse connected while the guard is armed
//! is part of connecting it for NEW_DEVICE_SETTLE (`input_source`). A mouse replugged again
//! and again is disabled each time.
//!
//! 12.0.3: the program stands in for a broken lid sensor, so nothing but you ends a display
//! guard. Every wake that is not your input is answered by turning the display off again,
//! however often and whatever the cause (`Wakes` only counts them for the log); 11.x gave up
//! after the third unexplained wake within two minutes. A display still on after that is
//! turned off again on a schedule (`reoff_retry_delay`) until it is off, and the display state
//! is asked for again every DISPLAY_STATE_CHECK in case a notification was missed. Input from
//! a USB keyboard or mouse within WAKE_CAUSE_WINDOW of a device or charger change is part of
//! that change. While armed, a mouse that cannot be switched off, or keeps coming back by
//! itself, is left on instead of ending the guard (`armed_mice_plan`); its input still does
//! not count.

use super::Ms;
use std::collections::{HashMap, HashSet};

/// Unexplained display wakes are counted over this window, for the log.
pub const REWAKE_WINDOW: Ms = 2 * 60 * 1000;
/// Mouse interfaces in one guard: the same limit as when arming.
pub const MAX_GUARD_MICE: usize = 8;
/// Disables of one mouse within REDISABLE_WINDOW after arming: past this something keeps
/// switching it back on (a person replugging it does not come close), so it is left on.
pub const MAX_REDISABLES: u32 = 30;
pub const REDISABLE_WINDOW: Ms = 60 * 1000;
/// Failed disables of one mouse within REDISABLE_WINDOW after arming: past this it is left on.
pub const MAX_DISABLE_FAILURES: usize = 5;
/// While a display guard has the display off, the display state is asked for this often, in
/// case Windows turned the display on without a notification reaching the program.
pub const DISPLAY_STATE_CHECK: Ms = 20 * 1000;

/// How long after turning the display off again (`tries` earlier attempts) it is turned off
/// once more if it is still on: 2, 2, 3 and 5 seconds, then every 10 seconds.
pub fn reoff_retry_delay(tries: u32) -> Ms {
    [2000, 2000, 3000, 5000].get(tries as usize).copied().unwrap_or(10_000)
}

/// Where input that arrived while the display was off came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputSource {
    Keyboard,
    /// An external USB mouse, the kind the guard switches off: plugged in again or newly
    /// connected, it works until the worker switches it off.
    UsbMouse,
    /// A device connected after the guard was armed (12.0.2): connecting a device never wakes
    /// the display, so its input does not mean you are back.
    NewDevice,
    /// The touchpad, a mouse or keyboard that was already connected, software input, or a
    /// device that could not be told.
    Other,
}

/// Whether input from `s` means you are back.
pub fn is_user_input(s: InputSource) -> bool {
    matches!(s, InputSource::Keyboard | InputSource::Other)
}

/// What a keyboard or mouse that sent input while the display was off is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ident {
    /// An external USB mouse, the kind the guard switches off.
    ExternalUsbMouse,
    /// Another keyboard or mouse connected over USB.
    Usb,
    /// Not connected over USB: the laptop's keyboard and touchpad, Bluetooth.
    NotUsb,
    /// No longer present by the time its input was read (switched off or unplugged).
    Gone,
}

/// Input from a USB keyboard or mouse connected while the guard is armed is part of connecting
/// it (its first reports, a receiver finding its keyboard) for this long after it arrived.
pub const NEW_DEVICE_SETTLE: Ms = 10 * 1000;

/// Where input from a device came from. `known`: it was present when the guard was armed;
/// `arrived`: when it was connected (first seen, when the arrival was not reported);
/// `changed`: a device was connected or removed, or the charger plugged in or out, within
/// WAKE_CAUSE_WINDOW. Input from a USB keyboard or mouse then is part of that change (a device
/// reset by it, a hub's devices coming back); the laptop's keyboard and touchpad still count.
pub fn input_source(keyboard: bool, ident: Ident, known: bool, arrived: Ms, changed: bool, now: Ms) -> InputSource {
    match ident {
        Ident::ExternalUsbMouse => InputSource::UsbMouse,
        Ident::Gone if !known || changed => InputSource::NewDevice,
        Ident::Usb if changed || (!known && now - arrived <= NEW_DEVICE_SETTLE) => InputSource::NewDevice,
        _ if keyboard => InputSource::Keyboard,
        _ => InputSource::Other,
    }
}

/// A display wake this long after a device change, a power-source change or input from a
/// device the guard ignores is put down to it.
pub const WAKE_CAUSE_WINDOW: Ms = 5 * 1000;
/// A device or power change this soon after a wake explains it too (the notifications do not
/// always arrive in order).
pub const LATE_CAUSE: Ms = 5 * 1000;

/// Whether an event at `at` explains a display wake at `now`.
pub fn explains_wake(at: Option<Ms>, now: Ms) -> bool {
    at.is_some_and(|t| (0..=WAKE_CAUSE_WINDOW).contains(&(now - t)))
}

/// What to do when the display comes back on while a display guard is armed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayOn {
    /// You woke it (a key, the touchpad, a device that was already connected): end the guard.
    End,
    /// Turn it off again and go on. `counted`: no cause known (yet), so it counts for the log.
    ReOff { counted: bool },
}

/// The display wakes of one guard. Your input ends the guard; every other wake is answered by
/// turning the display off again (12.0.3: however often). Wakes with no known cause are
/// counted over REWAKE_WINDOW for the log; a device or charger change reported up to
/// LATE_CAUSE after a wake explains it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wakes {
    unexplained: Vec<Ms>,
}

impl Wakes {
    pub fn display_on(&mut self, now: Ms, user_input: bool, explained: bool) -> DisplayOn {
        if user_input {
            return DisplayOn::End;
        }
        if !explained {
            self.unexplained.retain(|&t| now - t < REWAKE_WINDOW);
            self.unexplained.push(now);
        }
        DisplayOn::ReOff { counted: !explained }
    }

    /// A device or charger change at `now` explains the wakes up to LATE_CAUSE before it;
    /// returns whether it explained any.
    pub fn change(&mut self, now: Ms) -> bool {
        let before = self.unexplained.len();
        self.unexplained.retain(|&t| !(0..=LATE_CAUSE).contains(&(now - t)));
        self.unexplained.len() < before
    }

    /// Unexplained wakes within REWAKE_WINDOW.
    pub fn count(&self, now: Ms) -> usize {
        recent_rewakes(&self.unexplained, now)
    }
}

/// The re-offs made within REWAKE_WINDOW before `now`.
pub fn recent_rewakes(times: &[Ms], now: Ms) -> usize {
    times.iter().filter(|&&t| (0..REWAKE_WINDOW).contains(&(now - t))).count()
}

pub fn same_id(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Whether `id` is in the recovery record.
pub fn journaled_id(ids: &[String], id: &str) -> bool {
    ids.iter().any(|x| same_id(x, id))
}

/// What an armed guard does with the external USB mice it finds working (12.0.3): switch
/// them off, or leave them on (`skip`, with why) and go on. No mouse ends an armed guard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArmedPlan {
    pub disable: Vec<String>,
    pub skip: Vec<(String, &'static str)>,
}

/// `redisabled` counts, by upper-case ID, the disables made within the last REDISABLE_WINDOW
/// after arming; `left_on` holds the upper-case IDs this guard already leaves on.
pub fn armed_mice_plan(working: &[String], journaled: &[String], redisabled: &HashMap<String, u32>, left_on: &HashSet<String>) -> ArmedPlan {
    let mut total = (0..journaled.len()).filter(|&i| !journaled_id(&journaled[..i], &journaled[i])).count();
    let mut plan = ArmedPlan::default();
    for (i, id) in working.iter().enumerate() {
        if journaled_id(&working[..i], id) || left_on.contains(&id.to_uppercase()) {
            continue;
        }
        let new = !journaled_id(journaled, id);
        if redisabled.get(&id.to_uppercase()).copied().unwrap_or(0) >= MAX_REDISABLES {
            plan.skip.push((id.clone(), "it keeps coming back by itself"));
        } else if new && total >= MAX_GUARD_MICE {
            plan.skip.push((id.clone(), "the recovery record holds no more mice"));
        } else {
            total += new as usize;
            plan.disable.push(id.clone());
        }
    }
    plan
}

/// Whether ending a guard turns the display on: only a display-off guard that you ended
/// (its button, Ctrl+Alt+F9, Wake / restore, closing the program) or the end of the
/// 20-second test. A guard that ends by itself leaves the display as it is.
/// A wake you asked for (the shortcut, F12, the end of a guard you ended) is checked this
/// often, and sent again while the screen still reports off, up to WAKE_TRIES times (12.0.6).
pub const WAKE_CHECK: Ms = 600;
pub const WAKE_TRIES: u32 = 6;
/// After the screen came on from off, or a guard ended, Ctrl+Alt+F9 wakes instead of starting
/// a new guard for this long.
pub const TOGGLE_SETTLE: Ms = 3 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Start,
    /// Wake the screen only, and why.
    WakeOnly(&'static str),
}

/// Ctrl+Alt+F9 with no guard running. It starts one only with the screen on and settled: in
/// the dark, or just after the screen came on or a guard ended, it is you waking the screen
/// (or pressing twice), and the shortcut must never turn the screen off instead (12.0.6).
pub fn toggle_without_guard(display_off: bool, on_since: Option<Ms>, guard_ended: Option<Ms>, now: Ms) -> Toggle {
    let recent = |t: Option<Ms>| t.is_some_and(|t| now - t < TOGGLE_SETTLE);
    if display_off {
        Toggle::WakeOnly("the screen is off")
    } else if recent(on_since) {
        Toggle::WakeOnly("the screen came on less than 3 s ago")
    } else if recent(guard_ended) {
        Toggle::WakeOnly("a guard ended less than 3 s ago")
    } else {
        Toggle::Start
    }
}

/// On the lock screen, the Ctrl+Alt+Del screen or a secure prompt no program hears keys, the
/// shortcut included: there, input this recent when the screen comes on is yours, and ends a
/// shortcut-only guard (12.0.6).
pub const FOREIGN_DESKTOP_INPUT: Ms = 5 * 1000;

pub fn end_wakes_display(protected: bool, test: bool, user_asked: bool) -> bool {
    !protected && (test || user_asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f9_in_the_dark_only_wakes() {
        let now = 100_000;
        assert_eq!(toggle_without_guard(false, None, None, now), Toggle::Start);
        assert_eq!(toggle_without_guard(false, Some(now - 60_000), Some(now - 60_000), now), Toggle::Start);
        assert!(matches!(toggle_without_guard(true, None, None, now), Toggle::WakeOnly(_)), "screen off");
        assert!(matches!(toggle_without_guard(true, Some(now - 60_000), None, now), Toggle::WakeOnly(_)));
        assert!(matches!(toggle_without_guard(false, Some(now - 2_999), None, now), Toggle::WakeOnly(_)), "just came on");
        assert!(matches!(toggle_without_guard(false, None, Some(now - 1_000), now), Toggle::WakeOnly(_)), "pressed twice");
        assert_eq!(toggle_without_guard(false, Some(now - TOGGLE_SETTLE), Some(now - TOGGLE_SETTLE), now), Toggle::Start);
        assert!(WAKE_CHECK * WAKE_TRIES as Ms >= 3_000, "a wake is tried for at least 3 s");
    }

    #[test]
    fn nothing_but_you_ends_the_guard() {
        use DisplayOn::*;
        let t = 1_000_000;
        let mut w = Wakes::default();
        // You pressed a key or touched the touchpad: the guard ends, whatever else happened.
        assert_eq!(w.display_on(t, true, true), End);
        assert_eq!(w.display_on(t, true, false), End);
        // A device connected or removed, the charger, a replugged mouse: off again, not counted.
        for k in 0..20 {
            assert_eq!(w.display_on(t + k * 1000, false, true), ReOff { counted: false });
        }
        assert_eq!(w.count(t + 20_000), 0);
        // No cause known: off again too, however often (11.x gave up at the third within two
        // minutes); they are only counted, for the log.
        let t = 2_000_000;
        for k in 0..50 {
            assert_eq!(w.display_on(t + k * 1000, false, false), ReOff { counted: true });
        }
        assert_eq!(w.count(t + 49_000), 50);
        // A device change reported after a wake explains the wakes up to LATE_CAUSE before it.
        let t = 3_000_000;
        let mut w = Wakes::default();
        w.display_on(t, false, false);
        w.display_on(t + 10_000, false, false);
        assert!(w.change(t + 10_000 + LATE_CAUSE));
        assert_eq!(w.count(t + 10_000 + LATE_CAUSE), 1);
        assert!(!w.change(t + 10_000 + LATE_CAUSE), "nothing left to explain");
        // Wakes older than REWAKE_WINDOW are forgotten.
        assert_eq!(w.count(t + REWAKE_WINDOW + 1), 0);
        // A display still on is turned off again 2, 2, 3 and 5 s later, then every 10 s.
        let waits: Vec<Ms> = (0..7).map(reoff_retry_delay).collect();
        assert_eq!(waits, [2000, 2000, 3000, 5000, 10_000, 10_000, 10_000]);
    }

    #[test]
    fn input_sources() {
        use InputSource::*;
        assert!(is_user_input(Keyboard) && is_user_input(Other));
        assert!(!is_user_input(UsbMouse) && !is_user_input(NewDevice));
        let now = 1_000_000;
        let (soon, later) = (now - NEW_DEVICE_SETTLE, now - NEW_DEVICE_SETTLE - 1);
        for (name, keyboard, ident, known, arrived, changed, want) in [
            ("the laptop keyboard", true, Ident::NotUsb, true, now, false, Keyboard),
            ("the touchpad", false, Ident::NotUsb, true, now, false, Other),
            ("a USB keyboard connected before the guard", true, Ident::Usb, true, now, false, Keyboard),
            ("a USB mouse the guard does not switch off, connected before", false, Ident::Usb, true, now, false, Other),
            ("a USB keyboard connected before, just after a device change: part of it", true, Ident::Usb, true, now, true, NewDevice),
            ("the laptop keyboard just after a device change: you", true, Ident::NotUsb, true, now, true, Keyboard),
            ("the touchpad just after a device change: you", false, Ident::NotUsb, true, now, true, Other),
            ("an external USB mouse plugged in again", false, Ident::ExternalUsbMouse, false, now, true, UsbMouse),
            ("an external USB mouse, even one present before", false, Ident::ExternalUsbMouse, true, now, false, UsbMouse),
            ("a USB keyboard just connected", true, Ident::Usb, false, now, true, NewDevice),
            ("a USB keyboard connected 10 s ago", true, Ident::Usb, false, soon, false, NewDevice),
            ("a USB keyboard connected over 10 s ago: you typing", true, Ident::Usb, false, later, false, Keyboard),
            ("a USB mouse connected over 10 s ago, not switched off", false, Ident::Usb, false, later, false, Other),
            ("a Bluetooth keyboard reconnecting as you type", true, Ident::NotUsb, false, now, true, Keyboard),
            ("a device gone that came during the guard", false, Ident::Gone, false, later, false, NewDevice),
            ("a device gone right after a device change", true, Ident::Gone, true, now, true, NewDevice),
            ("a device gone, no change seen: treated as you", false, Ident::Gone, true, now, false, Other),
        ] {
            assert_eq!(input_source(keyboard, ident, known, arrived, changed, now), want, "{name}");
        }
        let t = 1_000_000;
        assert!(explains_wake(Some(t), t) && explains_wake(Some(t), t + WAKE_CAUSE_WINDOW));
        assert!(!explains_wake(Some(t), t + WAKE_CAUSE_WINDOW + 1) && !explains_wake(None, t) && !explains_wake(Some(t + 1), t));
    }

    use crate::policy::SECOND;

    #[test]
    fn recent_rewakes_cases() {
        let t0: Ms = 1_800_000_000_000;
        let at = |d: Ms| t0 + d;
        let times = [at(0), at(30 * SECOND), at(3600 * SECOND)];
        for (now, want) in [
            (at(31 * SECOND), 2),
            (at(120 * SECOND - 1), 2),
            (at(121 * SECOND), 1),
            (at(600 * SECOND), 0), // hours apart: each later wake is answered again
            (at(3601 * SECOND), 1),
            (at(-SECOND), 0), // clock went back: nothing counts as recent
        ] {
            assert_eq!(recent_rewakes(&times, now), want, "at {}", now - t0);
        }
    }

    const MOUSE_A: &str = r"HID\VID_30FA&PID_1440&MI_00\7&A7DE4A6&0&0000";
    const MOUSE_B: &str = r"HID\VID_1A2C&PID_0043\6&3839AD66&0&0000";

    fn v(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn armed_mice_plan_cases() {
        let none = HashMap::new();
        let upper_a = MOUSE_A.to_uppercase();
        let at_limit = HashMap::from([(upper_a.clone(), MAX_REDISABLES)]);
        let below = HashMap::from([(upper_a.clone(), MAX_REDISABLES - 1)]);
        let lower_a = r"hid\vid_30fa&pid_1440&mi_00\7&a7de4a6&0&0000";
        let nobody = HashSet::new();
        let a_left_on = HashSet::from([upper_a]);
        let plan = |disable: Vec<String>, skip: Vec<(&str, &'static str)>| ArmedPlan { disable, skip: skip.into_iter().map(|(i, w)| (i.to_string(), w)).collect() };
        let eight: Vec<String> = (1..=8).map(|i| i.to_string()).collect();
        #[allow(clippy::type_complexity)]
        let cases: Vec<(&str, Vec<String>, Vec<String>, &HashMap<String, u32>, &HashSet<String>, ArmedPlan)> = vec![
            ("nothing working: nothing to do", vec![], v(&[MOUSE_A]), &none, &nobody, plan(vec![], vec![])),
            ("the disabled mouse re-detected after a plug or unplug: disable it again", v(&[MOUSE_A]), v(&[MOUSE_A]), &none, &nobody, plan(v(&[MOUSE_A]), vec![])),
            ("same mouse, different case", v(&[lower_a]), v(&[MOUSE_A]), &none, &nobody, plan(v(&[lower_a]), vec![])),
            ("a new mouse connected: disable it too", v(&[MOUSE_B]), v(&[MOUSE_A]), &none, &nobody, plan(v(&[MOUSE_B]), vec![])),
            ("listed twice: once", v(&[MOUSE_B, MOUSE_B]), v(&[MOUSE_A]), &none, &nobody, plan(v(&[MOUSE_B]), vec![])),
            ("keeps coming back by itself: left on, the guard goes on", v(&[MOUSE_A]), v(&[MOUSE_A]), &at_limit, &nobody, plan(vec![], vec![(MOUSE_A, "it keeps coming back by itself")])),
            ("one below the limit: still disabled", v(&[MOUSE_A]), v(&[MOUSE_A]), &below, &nobody, plan(v(&[MOUSE_A]), vec![])),
            ("already left on: nothing more", v(&[lower_a, MOUSE_B]), v(&[MOUSE_A]), &none, &a_left_on, plan(v(&[MOUSE_B]), vec![])),
            ("a ninth mouse interface: left on", v(&["N9"]), eight.clone(), &none, &nobody, plan(vec![], vec![("N9", "the recovery record holds no more mice")])),
            ("a journaled one still disabled with the record full", v(&["8"]), eight, &none, &nobody, plan(v(&["8"]), vec![])),
            ("an eighth mouse interface: allowed", v(&["N8", "N9"]), v(&["1", "2", "3", "4", "5", "6", "7"]), &none, &nobody, plan(v(&["N8"]), vec![("N9", "the recovery record holds no more mice")])),
        ];
        for (name, working, journaled, redisabled, left_on, want) in cases {
            assert_eq!(armed_mice_plan(&working, &journaled, redisabled, left_on), want, "{name}");
        }
        assert!(journaled_id(&v(&[MOUSE_A]), r"hid\VID_30FA&pid_1440&MI_00\7&A7DE4A6&0&0000"));
        assert!(!journaled_id(&v(&[MOUSE_A]), MOUSE_B));
    }

    #[test]
    fn end_wakes_display_cases() {
        for (name, protected, test, asked, want) in [
            ("display-off guard ended by a device change, failure or its time", false, false, false, false),
            ("display-off guard ended by you (button, F9, Wake / restore)", false, false, true, true),
            ("the 20-second test ends", false, true, false, true),
            ("sleep protection ends after waking", true, false, false, false),
            ("sleep protection ended by you: the display is on already", true, false, true, false),
        ] {
            assert_eq!(end_wakes_display(protected, test, asked), want, "{name}");
        }
    }
}
