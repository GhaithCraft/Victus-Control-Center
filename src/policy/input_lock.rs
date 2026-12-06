//! "Wake only with the shortcut" (12.0.5): while a display guard has the screen off, keys and
//! the touchpad from the hardware neither end the guard nor reach programs; only Ctrl+Alt+F9
//! or Ctrl+Alt+F12 wakes. The decisions for each key and mouse event the low-level hooks see,
//! kept here so they can be tested without Windows. Software (injected) input is not judged
//! here: it always passes.

pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_F9: u32 = 0x78;
pub const VK_F12: u32 = 0x7B;
pub const VK_LSHIFT: u32 = 0xA0;
pub const VK_RSHIFT: u32 = 0xA1;
pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;
pub const VK_LMENU: u32 = 0xA4;
pub const VK_RMENU: u32 = 0xA5;
/// Ctrl and Alt, either side.
const MODIFIERS: [u32; 6] = [VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU];

/// Which shortcut was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// Ctrl+Alt+F9.
    Toggle,
    /// Ctrl+Alt+F12.
    Wake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Pass,
    Block,
    /// Swallow it and wake: the lock ends at once.
    Wake(Shortcut),
}

/// Modifier keys that Windows itself holds down: pressed before the lock, so the hook let
/// them through (GetAsyncKeyState). Together with the swallowed ones they make the shortcut.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// The keys and mouse buttons whose press was swallowed: their release is swallowed too, also
/// after the lock ended, so no program sees a release without its press.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeyLock {
    keys: Vec<u32>,
    buttons: Vec<u32>,
}

/// Mouse buttons by their down and up messages (WM_LBUTTONDOWN..WM_XBUTTONUP).
const BUTTONS: [(u32, u32); 4] = [(0x0201, 0x0202), (0x0204, 0x0205), (0x0207, 0x0208), (0x020B, 0x020C)];

impl KeyLock {
    /// A key from the hardware: `up` for a release; `locking` while the lock is on; `held`:
    /// the modifiers Windows holds down.
    ///
    /// The shortcut is Ctrl+Alt with F9 or F12, and nothing must make it look like a stray
    /// key (12.0.6): Ctrl and Alt count whether they were swallowed here or Windows holds them
    /// (pressed before the lock), extra Shift or Windows keys do not spoil it, and the order of
    /// the presses does not matter (F12 first, then Ctrl and Alt, wakes on the last press).
    pub fn key(&mut self, vk: u32, up: bool, locking: bool, held: Mods) -> KeyAction {
        let swallowed = self.keys.contains(&vk);
        if up {
            // A release passes unless its press was swallowed.
            if swallowed {
                self.keys.retain(|&k| k != vk);
                return KeyAction::Block;
            }
            return KeyAction::Pass;
        }
        if !locking {
            // Auto-repeat of a key swallowed while locked stays swallowed.
            return if swallowed { KeyAction::Block } else { KeyAction::Pass };
        }
        if !swallowed {
            self.keys.push(vk);
        }
        let any = |ks: &[u32]| self.keys.iter().any(|k| ks.contains(k));
        let ctrl = held.ctrl || any(&[VK_CONTROL, VK_LCONTROL, VK_RCONTROL]);
        let alt = held.alt || any(&[VK_MENU, VK_LMENU, VK_RMENU]);
        if !(ctrl && alt) {
            return KeyAction::Block;
        }
        // F12 before F9 if both are down: waking without a new guard is the safe one.
        if vk == VK_F12 || (MODIFIERS.contains(&vk) && self.keys.contains(&VK_F12)) {
            KeyAction::Wake(Shortcut::Wake)
        } else if vk == VK_F9 || (MODIFIERS.contains(&vk) && self.keys.contains(&VK_F9)) {
            KeyAction::Wake(Shortcut::Toggle)
        } else {
            KeyAction::Block
        }
    }

    /// A mouse or touchpad event (its window message); returns whether to swallow it.
    pub fn mouse(&mut self, msg: u32, locking: bool) -> bool {
        if let Some(&(down, _)) = BUTTONS.iter().find(|(_, up)| *up == msg) {
            // A release passes unless its press was swallowed.
            return match self.buttons.iter().position(|&b| b == down) {
                Some(i) => {
                    self.buttons.remove(i);
                    true
                }
                None => false,
            };
        }
        if locking && BUTTONS.iter().any(|(down, _)| *down == msg) {
            self.buttons.push(msg);
        }
        locking
    }

    /// Nothing swallowed is still held down: once the lock is off, the hooks can go.
    pub fn idle(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;

    #[test]
    fn only_the_shortcut_wakes() {
        const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, win: false };
        let mut l = KeyLock::default();
        // Keys pressed by accident (a closed lid, a bag): swallowed, press and release.
        assert_eq!(l.key(0x41, false, true, NONE), Block);
        assert_eq!(l.key(0x41, false, true, NONE), Block, "auto-repeat");
        assert_eq!(l.key(0x41, true, true, NONE), Block);
        assert!(l.idle());
        // Ctrl+Alt+F12 (left or right modifiers) wakes; F12 alone or with only Ctrl does not.
        assert_eq!(l.key(VK_F12, false, true, NONE), Block);
        assert_eq!(l.key(VK_F12, true, true, NONE), Block);
        assert_eq!(l.key(VK_LCONTROL, false, true, NONE), Block);
        assert_eq!(l.key(VK_F12, false, true, NONE), Block, "Ctrl only");
        assert_eq!(l.key(VK_F12, true, true, NONE), Block);
        assert_eq!(l.key(VK_RMENU, false, true, NONE), Block);
        assert_eq!(l.key(VK_F12, false, true, NONE), Wake(Shortcut::Wake));
        // The lock is off now: the releases of the swallowed presses are still swallowed, and
        // a new key passes.
        assert_eq!(l.key(VK_F12, false, false, NONE), Block, "auto-repeat after waking");
        assert_eq!(l.key(VK_F12, true, false, NONE), Block);
        assert_eq!(l.key(0x42, false, false, NONE), Pass);
        assert_eq!(l.key(0x42, true, false, NONE), Pass);
        assert_eq!(l.key(VK_LCONTROL, true, false, NONE), Block);
        assert!(!l.idle());
        assert_eq!(l.key(VK_RMENU, true, false, NONE), Block);
        assert!(l.idle());
        // Ctrl+Alt+F9 ends the guard too.
        let mut l = KeyLock::default();
        for k in [VK_CONTROL, VK_MENU] {
            l.key(k, false, true, NONE);
        }
        assert_eq!(l.key(VK_F9, false, true, NONE), Wake(Shortcut::Toggle));
        // A release of a key pressed before the lock passes (the system saw the press).
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_LMENU, true, true, NONE), Pass);
        // A Shift or Windows key held as well (or stuck in the swallowed set): still wakes.
        let mut l = KeyLock::default();
        for k in [VK_LCONTROL, VK_LMENU, VK_LWIN, VK_LSHIFT] {
            assert_eq!(l.key(k, false, true, NONE), Block);
        }
        assert_eq!(l.key(VK_F12, false, true, NONE), Wake(Shortcut::Wake));
        // Pressed in another order: F12 first, the shortcut completes on the last modifier.
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_F12, false, true, NONE), Block);
        assert_eq!(l.key(VK_RCONTROL, false, true, NONE), Block);
        assert_eq!(l.key(VK_F12, false, true, NONE), Block, "auto-repeat, Alt not yet down");
        assert_eq!(l.key(VK_LMENU, false, true, NONE), Wake(Shortcut::Wake));
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_F9, false, true, Mods { alt: true, ..NONE }), Block);
        assert_eq!(l.key(VK_LCONTROL, false, true, Mods { alt: true, ..NONE }), Wake(Shortcut::Toggle));
        // Both F keys down: F12 (wake only) wins over F9 (which could start a guard).
        let mut l = KeyLock::default();
        for k in [VK_F9, VK_F12, VK_LCONTROL] {
            assert_eq!(l.key(k, false, true, NONE), Block);
        }
        assert_eq!(l.key(VK_LMENU, false, true, NONE), Wake(Shortcut::Wake));
        // Other keys with Ctrl+Alt: swallowed (Ctrl+Alt+Del is never seen by a hook).
        let mut l = KeyLock::default();
        for k in [VK_LCONTROL, VK_LMENU, 0x2E, 0x46] {
            assert_eq!(l.key(k, false, true, NONE), Block);
        }
        // Ctrl and Alt pressed before the lock came on: Windows holds them, the hook only
        // sees F12. Still the shortcut, with Shift and Windows held as well too.
        let mut l = KeyLock::default();
        let held = Mods { ctrl: true, alt: true, ..NONE };
        assert_eq!(l.key(VK_F12, false, true, held), Wake(Shortcut::Wake));
        let ctrl = Mods { ctrl: true, ..NONE };
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_F9, false, true, ctrl), Block, "Alt missing");
        assert_eq!(l.key(VK_LMENU, false, true, ctrl), Wake(Shortcut::Toggle), "F9 still down: Alt completes it");
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_F9, false, true, ctrl), Block, "Alt missing");
        assert_eq!(l.key(VK_F9, true, true, ctrl), Block);
        assert_eq!(l.key(VK_LMENU, false, true, ctrl), Block, "F9 already released");
        assert_eq!(l.key(VK_F9, false, true, ctrl), Wake(Shortcut::Toggle), "Ctrl held, Alt swallowed");
        let mut l = KeyLock::default();
        assert_eq!(l.key(VK_F12, false, true, Mods { shift: true, win: true, ..held }), Wake(Shortcut::Wake));
    }

    #[test]
    fn the_touchpad_is_swallowed_while_locked() {
        let (move_, l_down, l_up, wheel, x_down, x_up) = (0x0200, 0x0201, 0x0202, 0x020A, 0x020B, 0x020C);
        let mut l = KeyLock::default();
        assert!(l.mouse(move_, true) && l.mouse(wheel, true));
        assert!(l.mouse(l_down, true) && l.mouse(x_down, true));
        assert!(!l.idle());
        // Released after the lock ended: still swallowed, so no program sees a lone release.
        assert!(l.mouse(l_up, false) && l.mouse(x_up, false));
        assert!(l.idle());
        // Unlocked, or a release of a press the system saw: passes.
        assert!(!l.mouse(move_, false) && !l.mouse(l_down, false) && !l.mouse(l_up, true));
    }
}
