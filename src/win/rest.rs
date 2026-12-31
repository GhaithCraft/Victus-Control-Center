//! Screen off by itself while you are away (15.11.0); the rules are in `policy::rest`. It has its
//! own state, timer and power request, apart from the display guard. Both use Windows' display
//! timeout (display_off), so only one of them runs at a time: the guard ends this first.

use crate::logf;
use crate::policy::display_guard::InputSource;
use crate::policy::rest::{next, wakes, Next};
use crate::win::app::{App, TIMER_SIGN_IN};
use crate::win::sys::{last_error_text, mono_ms, wide, Handle};
use crate::win::{display_off, input_lock, sign_in};
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
    SystemExecutionState,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{REASON_CONTEXT, REASON_CONTEXT_0};

pub const TIMER: usize = 18;
const EVERY: u32 = 250;
/// Windows needs a second or two; then the programs that keep the screen on are overruled where
/// Windows allows it, and at last it is left on until the next time.
const OVERRULE: i64 = 6_000;
const GIVE_UP: i64 = 20_000;
/// The screen lit by a device or the charger goes off by itself; the timeout is set again then.
const AGAIN: i64 = 3_000;

#[derive(Default)]
pub struct Rest {
    /// When the screen was turned off for you being away; None: waiting, or switched off.
    pub since: Option<i64>,
    seen_off: bool,
    overruled: bool,
    lit_at: Option<i64>,
    /// The last time the screen came back, or the program started.
    base: i64,
    input: u32,
    /// The program's own request: the PC stays awake, and while waiting the screen too, so that
    /// Windows' shorter times do not put the PC to sleep first.
    request: Option<Handle>,
    /// (system, display) as asked now.
    asked: (bool, bool),
}

impl Rest {
    fn ask(&mut self, system: bool, display: bool) {
        if self.asked == (system, display) {
            return;
        }
        if self.request.is_none() {
            let mut text = wide("Screen off while you are away; your work goes on");
            // POWER_REQUEST_CONTEXT_VERSION 0, POWER_REQUEST_CONTEXT_SIMPLE_STRING 1.
            let context = REASON_CONTEXT { Version: 0, Flags: 1, Reason: REASON_CONTEXT_0 { SimpleReasonString: text.as_mut_ptr() } };
            self.request = Handle::new(unsafe { PowerCreateRequest(&context) });
        }
        let Some(h) = &self.request else {
            logf!("Screen rest: no power request ({})", last_error_text());
            return;
        };
        for (kind, was, want) in [(PowerRequestSystemRequired, self.asked.0, system), (PowerRequestDisplayRequired, self.asked.1, display)] {
            if was != want && unsafe { if want { PowerSetRequest(h.0, kind) } else { PowerClearRequest(h.0, kind) } } == 0 {
                logf!("Screen rest: the power request could not be changed ({})", last_error_text());
            }
        }
        self.asked = (system, display);
    }
}

/// Whether a program asks Windows to keep the screen on, such as a video player.
fn screen_wanted() -> bool {
    const ES_DISPLAY_REQUIRED: u32 = 2;
    let mut v = 0u32;
    unsafe { CallNtPowerInformation(SystemExecutionState, std::ptr::null(), 0, (&mut v as *mut u32).cast(), 4) == 0 && v & ES_DISPLAY_REQUIRED != 0 }
}

impl App {
    fn rest_wanted(&self) -> bool {
        self.saved.screen_rest && self.saved.center.mode != crate::policy::center::Mode::Safe && !self.center.readonly
    }

    /// At the start, after a change of the switch or the time, and when the guard has ended.
    pub fn rest_configure(&mut self) {
        if !self.rest_wanted() || self.active {
            self.rest_end("switched off", false);
            self.rest.ask(false, false);
            self.kill_timer(TIMER);
        } else if self.rest.since.is_none() {
            self.rest.base = mono_ms();
            self.rest.ask(true, true);
            self.set_timer(TIMER, 1000);
        }
    }

    pub fn rest_tick(&mut self) {
        let now = mono_ms();
        let (tick, known) = App::last_input_tick();
        let Some(since) = self.rest.since else {
            if !self.rest_wanted() || self.active {
                self.rest_configure();
                return;
            }
            let idle = if known { unsafe { GetTickCount() }.wrapping_sub(tick) as i64 } else { 0 };
            // Only what others ask counts, so this program's own request goes for the look.
            let due = next(idle, now - self.rest.base, self.saved.rest_minutes, false) == Next::Off;
            let held = due && {
                self.rest.ask(true, false);
                screen_wanted() || self.game_in_front()
            };
            match next(idle, now - self.rest.base, self.saved.rest_minutes, held) {
                Next::Off if self.display_known && !self.display_off && input_lock::keyboard_on_our_desktop() => self.rest_begin(now, tick),
                Next::Off => {
                    self.rest.ask(true, false);
                    self.set_timer(TIMER, 30_000);
                }
                Next::LookIn(ms) => {
                    self.rest.ask(true, true);
                    self.set_timer(TIMER, ms.min(i32::MAX as i64) as u32);
                }
            }
            return;
        };
        input_lock::beat();
        if !self.raw_input && known && tick != self.rest.input {
            self.rest_end("mouse or keyboard", true);
        } else if !input_lock::keyboard_on_our_desktop() {
            // No program sees your input on the lock screen or a secure prompt.
            self.rest_end("lock screen or a secure prompt", false);
        } else if !self.rest.seen_off {
            if now - since > GIVE_UP {
                self.rest_end("Windows kept the screen on; tried again later", false);
            } else if now - since > OVERRULE && !self.rest.overruled {
                self.rest.overruled = true;
                logf!("Screen rest: still on; {}", display_off::hold_display_requests());
            }
        } else if self.rest.lit_at.is_some_and(|t| now - t > AGAIN) {
            self.rest.lit_at = Some(now);
            display_off::reassert();
        }
    }

    fn rest_begin(&mut self, now: i64, input: u32) {
        match display_off::begin(true) {
            Ok(note) => logf!("Screen rest: no mouse or keyboard for {} min; {note}", self.saved.rest_minutes),
            Err(e) => {
                logf!("Screen rest: the display timeout could not be used: {e}");
                self.rest.base = now;
                self.set_timer(TIMER, 1000);
                return;
            }
        }
        self.kill_timer(TIMER_SIGN_IN);
        sign_in::hold();
        self.rest.ask(true, false);
        self.rest.since = Some(now);
        (self.rest.seen_off, self.rest.overruled, self.rest.lit_at, self.rest.input) = (false, false, None, input);
        self.changed_at = None;
        self.register_raw_input(true);
        self.know_raw_devices();
        self.set_timer(TIMER, EVERY);
    }

    /// Everything goes back as it was; with `wake` the screen is turned on for you.
    pub fn rest_end(&mut self, why: &str, wake: bool) {
        if self.rest.since.take().is_none() {
            return;
        }
        logf!("Screen rest ended: {why}");
        input_lock::blacken(false);
        display_off::restore("screen rest ended");
        self.register_raw_input(false);
        self.rest.base = mono_ms();
        self.guard_ended_at = Some(self.rest.base);
        if wake {
            self.wake_screen(why);
        }
        if !self.set_timer(TIMER_SIGN_IN, 5000) {
            sign_in::release("screen rest ended");
        }
        self.set_timer(TIMER, 1000);
    }

    /// Windows reports the screen's state: 0 off, 1 on, 2 dimmed.
    pub fn rest_display(&mut self, v: u32) {
        if self.rest.since.is_none() {
            return;
        }
        if v == 0 {
            if !self.rest.seen_off {
                self.rest.seen_off = true;
                // What a device or the charger lights up for a moment is black.
                input_lock::blacken(true);
            }
            self.rest.lit_at = None;
        } else if self.rest.seen_off && self.rest.lit_at.is_none() {
            logf!("Screen rest: lit without your mouse or keyboard; it goes off again");
            self.rest.lit_at = Some(mono_ms());
        }
    }

    pub fn rest_input(&mut self, source: InputSource, device_changed: bool) {
        if wakes(source, device_changed) {
            self.rest_end("mouse or keyboard", true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the real Windows: the display guard relies on the request being gone once it is taken back.
    #[test]
    fn its_own_request_is_seen_and_taken_back() {
        let before = screen_wanted();
        let mut r = Rest::default();
        r.ask(true, true);
        assert!(r.request.is_some() && screen_wanted());
        r.ask(true, false);
        assert_eq!(screen_wanted(), before);
        r.ask(false, false);
    }
}
