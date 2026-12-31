//! "Wake only with the shortcut" (12.0.5): low-level keyboard and mouse hooks that swallow
//! hardware input while a display guard has the screen off, and post Ctrl+Alt+F9 / F12 to the
//! window (RegisterHotKey does not see keys a hook swallowed). The hooks run on a thread of
//! their own, since Windows waits for them on every key and mouse move; the decisions are in
//! `policy::input_lock`. Safety: software (injected) input always passes; if the window thread
//! stops answering (no beat for BEAT_LIMIT), nothing is swallowed; Ctrl+Alt+Del cannot be
//! hooked; and a hook that ends with the process is removed by Windows.
//!
//! 12.0.6, so the shortcut always works: modifiers pressed before the lock count (Windows
//! holds them), and so do extra Shift or Windows keys and any press order (see the policy);
//! Windows silently removes a hook that answers too slowly, so the hooks are set again every
//! REHOOK, and the window thread starts the lock again if its thread ended; RegisterHotKey
//! stays registered as a second path, which takes the shortcut whenever the hooks are gone;
//! and every shortcut the lock hears is logged by the window, with where its Ctrl and Alt
//! came from.
//!
//! 12.0.7: Windows lights the screen by itself for a key press, before any hook sees the key
//! (and for some devices and the charger), and only turns it off again a second later. So
//! while the lock is on, a black topmost layer covers every screen and hides the pointer, and
//! the brightness is 0 (display_off::dim): such a moment shows nothing. The layer has a thread
//! of its own, so a slow window operation can never hold up the hooks (Windows waits for them
//! on every key), and the same watchdog: if the window thread stops answering, it goes, so a
//! hung program never leaves the screen black.

use crate::logf;
use crate::policy::input_lock::{KeyAction, KeyLock, Mods, Shortcut};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS, UOI_NAME};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, KillTimer, PostMessageW, PostThreadMessageW, RegisterClassExW, SetCursor, SetTimer, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, HC_ACTION,
    HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, LLMHF_INJECTED, MA_NOACTIVATE, MSG, MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_MOUSEACTIVATE, WM_QUIT, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Posted to the window when the shortcut is pressed while locked: wParam is the hotkey id,
/// lParam HELD_CTRL / HELD_ALT for a modifier Windows held from before the lock.
pub const WM_GUARD_SHORTCUT: u32 = WM_APP + 0x31;
pub const HELD_CTRL: usize = 1;
pub const HELD_ALT: usize = 2;
/// After the lock ended, swallowed keys still held this long are forgotten and the hooks go
/// (a release the hook never saw cannot keep them).
const UNLOCK_GRACE: u64 = 10_000;
/// A thread message: show or hide the black layer now.
const WM_LOCK_SYNC: u32 = WM_APP + 1;
/// The black layer's title (and how the test finds it).
pub const BLACKOUT_TITLE: &str = "Victus Pointer Guard - screen off";
/// The window thread's last beat (GetTickCount64); older than this, nothing is swallowed.
const BEAT_LIMIT: u64 = 5000;
/// The hooks are set again this often, in case Windows removed them.
const REHOOK: u64 = 30_000;

static LOCKING: AtomicBool = AtomicBool::new(false);
/// The black layer alone, without the key lock (win::rest).
static COVER: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static BEAT: AtomicU64 = AtomicU64::new(0);
static IDS: Mutex<(i32, i32)> = Mutex::new((0, 0));
/// Held while starting the hook thread or deciding to end it, so a lock started as the old
/// thread winds down is not lost.
static GATE: Mutex<()> = Mutex::new(());
/// The black layer's thread, and its gate (as GATE).
static BL_THREAD: AtomicU32 = AtomicU32::new(0);
static BL_GATE: Mutex<()> = Mutex::new(());

thread_local! {
    static STATE: RefCell<KeyLock> = RefCell::new(KeyLock::default());
    /// The black layer, and whether it is shown (on its own thread).
    static BLACKOUT: Cell<(HWND, bool)> = const { Cell::new((std::ptr::null_mut(), false)) };
}

unsafe extern "system" fn blackout_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            SetCursor(std::ptr::null_mut());
            1
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_DISPLAYCHANGE => {
            if BLACKOUT.with(|b| b.get().1) {
                cover(h);
            }
            0
        }
        WM_CLOSE => 0,
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe fn blackout_create(module: windows_sys::Win32::Foundation::HMODULE) -> HWND {
    let class = crate::win::sys::wide("VictusPointerGuardV11Blackout");
    let title = crate::win::sys::wide(BLACKOUT_TITLE);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(blackout_proc),
        hInstance: module,
        hbrBackground: GetStockObject(BLACK_BRUSH),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassExW(&wc); // fails harmlessly when a previous layer thread registered it
    CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null())
}

/// Puts the layer over every screen, on top of the other topmost windows, without activating it.
unsafe fn cover(h: HWND) {
    let (x, y, w, ht) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    SetWindowPos(h, HWND_TOPMOST, x, y, w, ht, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

/// Shows the layer while locking (and the window thread answers), hides it otherwise; with
/// `refresh`, puts it back on top and over every screen.
unsafe fn sync_blackout(refresh: bool) {
    let (h, shown) = BLACKOUT.with(|b| b.get());
    if h.is_null() {
        return;
    }
    let want = dark() && answers();
    if want && (!shown || refresh) {
        cover(h);
    } else if !want && shown {
        ShowWindow(h, SW_HIDE);
    }
    BLACKOUT.with(|b| b.set((h, want)));
}

/// Starts the black layer's thread, or tells the running one to show the layer again.
fn blackout_start() {
    let _gate = BL_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let t = BL_THREAD.load(SeqCst);
    if t != 0 {
        unsafe { PostThreadMessageW(t, WM_LOCK_SYNC, 0, 0) };
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if std::thread::Builder::new().name("blackout".into()).spawn(move || blackout_run(tx)).is_ok() {
        BL_THREAD.store(rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(0), SeqCst);
    }
}

/// Tells the black layer's thread to hide the layer now (and end, with the lock off).
fn blackout_sync() {
    let t = BL_THREAD.load(SeqCst);
    if t != 0 {
        unsafe { PostThreadMessageW(t, WM_LOCK_SYNC, 0, 0) };
    }
}

fn blackout_run(tx: std::sync::mpsc::Sender<u32>) {
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let h = blackout_create(module);
        if h.is_null() {
            logf!("Black screen layer could not be created ({})", crate::win::sys::last_error_text());
            let _ = tx.send(0);
            return;
        }
        let me = GetCurrentThreadId();
        let _ = tx.send(me);
        BLACKOUT.with(|b| b.set((h, false)));
        sync_blackout(true);
        let timer = SetTimer(std::ptr::null_mut(), 0, 250, None);
        let mut ticks = 0u32;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if (msg.message == WM_TIMER || msg.message == WM_LOCK_SYNC) && msg.hwnd.is_null() {
                // Every 2 s back on top: a window that became topmost later would cover it.
                ticks = ticks.wrapping_add(1);
                sync_blackout(msg.message == WM_TIMER && ticks.is_multiple_of(8));
                if !dark() {
                    let _gate = BL_GATE.lock().unwrap_or_else(|e| e.into_inner());
                    if !dark() {
                        if BL_THREAD.load(SeqCst) == me {
                            BL_THREAD.store(0, SeqCst);
                        }
                        break;
                    }
                }
                continue;
            }
            if msg.message == WM_QUIT {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(std::ptr::null_mut(), timer);
        DestroyWindow(h);
        BLACKOUT.with(|b| b.set((std::ptr::null_mut(), false)));
        let _ = BL_THREAD.compare_exchange(me, 0, SeqCst, SeqCst);
    }
}

fn answers() -> bool {
    unsafe { GetTickCount64() }.saturating_sub(BEAT.load(SeqCst)) < BEAT_LIMIT
}

fn locking() -> bool {
    LOCKING.load(SeqCst) && answers()
}

fn dark() -> bool {
    LOCKING.load(SeqCst) || COVER.load(SeqCst)
}

/// Shows or hides the black layer alone: your keys and mouse keep working.
pub fn blacken(on: bool) {
    COVER.store(on, SeqCst);
    if on {
        beat();
        blackout_start();
    } else {
        blackout_sync();
    }
}

/// Called by the window thread while a guard runs (every poll): proves it still answers.
pub fn beat() {
    BEAT.store(unsafe { GetTickCount64() }, SeqCst);
}

/// Starts swallowing hardware input; the shortcut is posted to `hwnd` with these hotkey ids.
/// Returns whether the hooks are in place.
pub fn start(hwnd: HWND, toggle_id: i32, wake_id: i32) -> bool {
    let _gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
    *IDS.lock().unwrap_or_else(|e| e.into_inner()) = (toggle_id, wake_id);
    WINDOW.store(hwnd as isize, SeqCst);
    beat();
    LOCKING.store(true, SeqCst);
    if THREAD.load(SeqCst) != 0 {
        blackout_start();
        return true; // still running (releasing swallowed keys): it locks again
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("input-lock".into()).spawn(move || run(tx));
    if spawned.is_err() {
        LOCKING.store(false, SeqCst);
        return false;
    }
    let ok = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false);
    if ok {
        blackout_start();
    } else {
        LOCKING.store(false, SeqCst);
    }
    ok
}

/// False only when the lock is wanted but its thread is gone (the window starts it again).
pub fn alive() -> bool {
    !LOCKING.load(SeqCst) || THREAD.load(SeqCst) != 0
}

/// Whether the keyboard is on this program's desktop. On the lock screen, the Ctrl+Alt+Del
/// screen or a secure (UAC) prompt it is not, and no program hears keys there: not the hooks,
/// not RegisterHotKey.
pub fn keyboard_on_our_desktop() -> bool {
    #[cfg(feature = "fakedev")]
    if let Ok(name) = std::fs::read_to_string(r"C:\fakedev\desktop.txt") {
        return name.trim().eq_ignore_ascii_case("Default");
    }
    unsafe {
        let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desk.is_null() {
            return false; // Winlogon's desktops cannot be opened
        }
        let mut name = [0u16; 64];
        let mut need = 0u32;
        let ok = GetUserObjectInformationW(desk, UOI_NAME, name.as_mut_ptr().cast(), (name.len() * 2) as u32, &mut need) != 0;
        CloseDesktop(desk);
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        ok && String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
    }
}

/// Stops swallowing input; the hooks go once every swallowed key and button is released.
pub fn stop() {
    LOCKING.store(false, SeqCst);
    blackout_sync();
    let t = THREAD.load(SeqCst);
    if t != 0 {
        unsafe { PostThreadMessageW(t, WM_TIMER, 0, 0) };
    }
}

fn run(tx: std::sync::mpsc::Sender<bool>) {
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
        let mut ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
        if kb.is_null() || ms.is_null() {
            logf!("Input lock unavailable: the keyboard or mouse hook could not be set ({})", crate::win::sys::last_error_text());
            if !kb.is_null() {
                UnhookWindowsHookEx(kb);
            }
            if !ms.is_null() {
                UnhookWindowsHookEx(ms);
            }
            let _ = tx.send(false);
            return;
        }
        THREAD.store(GetCurrentThreadId(), SeqCst);
        let _ = tx.send(true);
        let timer = SetTimer(std::ptr::null_mut(), 0, 250, None);
        let mut hooked = GetTickCount64();
        let mut unlocked: Option<u64> = None;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.hwnd.is_null() {
                let _gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
                if LOCKING.load(SeqCst) {
                    unlocked = None;
                } else {
                    let since = *unlocked.get_or_insert(GetTickCount64());
                    if GetTickCount64().saturating_sub(since) >= UNLOCK_GRACE {
                        STATE.with(|s| *s.borrow_mut() = KeyLock::default());
                    }
                    if STATE.with(|s| s.borrow().idle()) {
                        THREAD.store(0, SeqCst);
                        break;
                    }
                }
                // Windows removes a hook without a word after it answered too slowly a few
                // times: set both again now and then (new ones first, so none is missing).
                if GetTickCount64().saturating_sub(hooked) >= REHOOK {
                    hooked = GetTickCount64();
                    let (k2, m2) = (SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0), SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0));
                    if !k2.is_null() {
                        UnhookWindowsHookEx(kb);
                        kb = k2;
                    }
                    if !m2.is_null() {
                        UnhookWindowsHookEx(ms);
                        ms = m2;
                    }
                }
                continue;
            }
            if msg.message == WM_QUIT {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(std::ptr::null_mut(), timer);
        UnhookWindowsHookEx(kb);
        UnhookWindowsHookEx(ms);
        THREAD.store(0, SeqCst);
    }
}

unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lp != 0 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        if k.flags & LLKHF_INJECTED == 0 {
            // Test build: Wine under Xvfb never delivers Ctrl+Alt+F-key presses, so K stands in
            // for F12 there.
            #[cfg(feature = "fakedev")]
            let vk = if k.vkCode == 0x4B { crate::policy::input_lock::VK_F12 } else { k.vkCode };
            #[cfg(not(feature = "fakedev"))]
            let vk = k.vkCode;
            let down = |v: u16| GetAsyncKeyState(v as i32) as u16 & 0x8000 != 0;
            let held = Mods { ctrl: down(0x11), alt: down(0x12), shift: down(0x10), win: down(0x5B) || down(0x5C) };
            let action = STATE.with(|s| s.borrow_mut().key(vk, k.flags & LLKHF_UP != 0, locking(), held));
            #[cfg(feature = "fakedev")]
            logf!("Input lock (test build): key {:#x} flags {:#x} locking {} -> {action:?}", k.vkCode, k.flags, locking());
            match action {
                KeyAction::Pass => {}
                KeyAction::Block => return 1,
                KeyAction::Wake(which) => {
                    // The lock ends at once, whatever the window thread is doing, and the black
                    // layer with it.
                    LOCKING.store(false, SeqCst);
                    blackout_sync();
                    let (toggle, wake) = *IDS.lock().unwrap_or_else(|e| e.into_inner());
                    let id = if which == Shortcut::Toggle { toggle } else { wake };
                    let from_before = if held.ctrl { HELD_CTRL } else { 0 } | if held.alt { HELD_ALT } else { 0 };
                    if PostMessageW(WINDOW.load(SeqCst) as HWND, WM_GUARD_SHORTCUT, id as WPARAM, from_before as LPARAM) == 0 {
                        logf!("Input lock: the shortcut could not be passed to the window ({})", crate::win::sys::last_error_text());
                    }
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}

unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lp != 0 {
        let m = &*(lp as *const MSLLHOOKSTRUCT);
        if m.flags & LLMHF_INJECTED == 0 && STATE.with(|s| s.borrow_mut().mouse(wp as u32, locking())) {
            return 1;
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}
