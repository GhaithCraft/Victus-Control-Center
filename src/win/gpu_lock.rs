//! Checks the graphics card after the charger is plugged in, after a resume and at the start, and
//! offers to hibernate when it is stuck (see policy::gpu_lock). Reads only; the PC hibernates only
//! after a Yes.

use crate::logf;
use crate::policy::gpu_lock::{Change, Lock, Sample};
use crate::win::app::{App, Effect, Then};
use crate::win::builtin::Nvml;
use crate::win::sys::{mono_ms, system32};
use std::os::windows::process::CommandExt;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use windows_sys::Win32::System::Power::IsPwrHibernateAllowed;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO};

pub const TIMER: usize = 17;
const EVERY: u32 = 5000;
/// How long a healthy card is watched after each start of the check.
const WATCH_MS: i64 = 5 * 60_000;

const TITLE: &str = "Graphics card is slowed down";
const NOTICE: &str = "Games will be very slow. Fix it now by hibernating? Click here to answer.";
const HIBERNATE: &str = "The graphics card is held at its lowest speed, so games will be very slow. Hibernating fixes this and keeps your programs open. Save your work and keep the charger plugged in. Hibernate now? When the PC is off, press the power button.";
const RESTART: &str = "The graphics card is held at its lowest speed, so games will be very slow. Save your work and restart the PC with the charger plugged in.";

#[derive(Default)]
pub struct Watch {
    lock: Lock,
    until: i64,
    /// Hibernation was tried for this fault; if it comes back, advise a restart.
    tried: bool,
    reading: Option<Receiver<Option<Sample>>>,
}

fn can_hibernate() -> bool {
    unsafe { IsPwrHibernateAllowed() != 0 }
}

impl App {
    pub fn gpu_check(&mut self, why: &str) {
        if self.center.readonly {
            return;
        }
        // Judge again from the start: a hibernation may have cleared it.
        self.gpu_lock.lock = Lock::default();
        self.gpu_lock.reading = None;
        self.gpu_lock.until = mono_ms() + WATCH_MS;
        self.set_timer(TIMER, EVERY);
        logf!("Graphics card check started: {why}");
    }

    /// On battery the card is slow by design.
    pub fn gpu_check_stop(&mut self) {
        self.kill_timer(TIMER);
        self.gpu_lock = Watch::default();
    }

    pub fn gpu_tick(&mut self) {
        // The driver can take a moment to answer, so it is asked on a thread, one at a time.
        let got = match self.gpu_lock.reading.as_ref().map(|r| r.try_recv()) {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(s)) => s,
            _ => None,
        };
        self.gpu_lock.reading = None;
        if let Some(s) = got {
            let text = format!("{} MHz, {:.1} W, reasons 0x{:X}", s.clock_mhz, s.watts, s.reasons);
            match self.gpu_lock.lock.add(s) {
                Some(Change::Found) => {
                    logf!("Graphics card is stuck at its lowest clock: {text}; hibernation tried before: {}", self.gpu_lock.tried);
                    crate::win::window::guard_notice(self, TITLE, NOTICE);
                }
                Some(Change::Cleared) => {
                    logf!("Graphics card is back to normal: {text}");
                    self.gpu_lock.tried = false;
                }
                None => {}
            }
        }
        if !self.gpu_lock.lock.stuck && mono_ms() > self.gpu_lock.until {
            self.kill_timer(TIMER);
            self.gpu_lock.tried = false;
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Nvml::open().clock_state());
        });
        self.gpu_lock.reading = Some(rx);
    }

    /// Asked when the notice is clicked or Victus is opened while the card is stuck. False when
    /// there is nothing to ask.
    pub fn gpu_ask(&mut self) -> bool {
        if !self.gpu_lock.lock.stuck {
            return false;
        }
        self.effects.push(if self.gpu_lock.tried || !can_hibernate() {
            Effect::Message(RESTART.into(), TITLE.into(), MB_ICONWARNING | MB_SETFOREGROUND)
        } else {
            Effect::Ask(HIBERNATE.into(), TITLE.into(), MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND, Then::Hibernate)
        });
        true
    }

    pub fn gpu_hibernate(&mut self) {
        self.gpu_lock.tried = true;
        logf!("Hibernating to free the graphics card (you chose it)");
        std::thread::spawn(|| {
            let r = std::process::Command::new(system32("shutdown.exe"))
                .arg("/h")
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .output();
            match r {
                Ok(o) if o.status.success() => logf!("Hibernation command finished"),
                Ok(o) => logf!("Hibernation refused by Windows: {} {}", o.status, String::from_utf8_lossy(&o.stderr).trim()),
                Err(e) => logf!("Hibernation could not start: {e}"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_only_while_stuck_and_advises_a_restart_the_second_time() {
        let mut app = App::new(Default::default(), Default::default());
        assert!(!app.gpu_ask() && app.effects.is_empty());
        for _ in 0..4 {
            app.gpu_lock.lock.add(Sample { clock_mhz: 210, watts: 88.0, reasons: 4 });
        }
        assert!(app.gpu_ask());
        match app.effects.pop() {
            Some(Effect::Ask(_, _, _, Then::Hibernate)) => assert!(can_hibernate()),
            Some(Effect::Message(..)) => assert!(!can_hibernate()),
            e => panic!("{e:?}"),
        }
        // "No" does nothing.
        app.answered(Then::Hibernate, false);
        assert!(!app.gpu_lock.tried);
        app.gpu_lock.tried = true;
        assert!(app.gpu_ask());
        assert!(matches!(app.effects.pop(), Some(Effect::Message(t, ..)) if t == RESTART));
        app.gpu_check_stop();
        assert!(!app.gpu_ask() && app.effects.is_empty());
    }

    #[test]
    fn its_messages_are_in_arabic() {
        for s in [TITLE, NOTICE, HIBERNATE, RESTART] {
            let t = crate::arabic::tr(s);
            assert!(crate::arabic::contains_arabic(&t) && !t.contains("the "), "{t}");
        }
    }
}
