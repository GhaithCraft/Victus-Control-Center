//! Launch-only handling of companion windows. Runs on the Victus message thread.
//! Both WinEvents and the bounded fallback enumerate only candidates from a PID
//! which is still backed by the exact process handle returned at launch.
use crate::policy::game_tools::Tool;
use crate::policy::tray_start::{Panel, Startup, Step, Window};
use crate::win::hwinfo::Owned;
use crate::win::sys::{from_wide, mono_ms};
use crate::win::window::{dispatch, Event};
use std::cell::RefCell;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct Watch {
    hook: HWINEVENTHOOK,
    state: Startup,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if !self.hook.is_null() {
            unsafe { UnhookWinEvent(self.hook) };
        }
    }
}

thread_local! {
    /// Set only in the elevated helper process, which has no App.
    static HELPER: RefCell<Option<(Watch, Owned, Tool)>> = const { RefCell::new(None) };
}

/// The elevated helper: parks the startup windows of one companion, then exits.
pub(super) fn hide_startup(mut owned: Owned, tool: Tool) {
    let Some(watch) = owned.live_pid().and_then(|pid| Watch::start(pid, true)) else { return };
    HELPER.with(|h| *h.borrow_mut() = Some((watch, owned, tool)));
    // Window events arrive while messages are pumped. The sweep covers a missed event.
    while HELPER.with(|h| h.borrow_mut().as_mut().is_some_and(|(watch, owned, tool)| watch.sweep(owned, *tool))) {
        unsafe {
            MsgWaitForMultipleObjects(0, null_mut(), 0, 50, QS_ALLINPUT);
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
        }
    }
    HELPER.with(|h| h.borrow_mut().take());
}

unsafe extern "system" fn on_visibility(hook: HWINEVENTHOOK, event: u32, w: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if w.is_null() || obj != OBJID_WINDOW || child != 0 || GetAncestor(w, GA_ROOT) != w {
        return;
    }
    if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE) {
        let handled = HELPER.with(|h| {
            h.try_borrow_mut().ok().and_then(|mut h| {
                h.as_mut().map(|(watch, owned, tool)| watch.inspect(owned, *tool, w, event == EVENT_OBJECT_SHOW))
            })
        });
        if handled.is_some() {
            return;
        }
        dispatch(Event::ToolWindow(hook as usize, w as usize, event == EVENT_OBJECT_SHOW));
    }
}

fn belongs(w: HWND, pid: u32) -> bool {
    let mut actual = 0;
    !w.is_null() && pid != 0 && unsafe { GetWindowThreadProcessId(w, &mut actual) } != 0 && actual == pid
}

fn top_levels(pid: u32) -> Vec<HWND> {
    struct List {
        pid: u32,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn collect(w: HWND, arg: LPARAM) -> BOOL {
        let list = &mut *(arg as *mut List);
        if belongs(w, list.pid) {
            list.windows.push(w);
        }
        1
    }
    let mut list = List { pid, windows: Vec::new() };
    unsafe { EnumWindows(Some(collect), (&mut list as *mut List) as LPARAM) };
    list.windows
}

/// Read only top-level captions. Never send a synchronous message to a tool.
fn panel(w: HWND, tool: Tool, quiet: bool) -> Option<(Panel, bool)> {
    unsafe {
        if GetAncestor(w, GA_ROOT) != w {
            return None;
        }
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        let extended = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        if style == 0 || style & (WS_CHILD | WS_DISABLED) != 0 || extended & WS_EX_NOACTIVATE != 0 {
            return None;
        }
        let mut title = [0u16; 300];
        let mut class = [0u16; 128];
        if GetWindowTextW(w, title.as_mut_ptr(), title.len() as i32) <= 0
            || GetClassNameW(w, class.as_mut_ptr(), class.len() as i32) <= 0
        {
            return None;
        }
        let can_minimize = style & WS_MINIMIZEBOX != 0;
        let owner = GetWindow(w, GW_OWNER);
        if quiet && !owner.is_null() {
            // A dialog with a disabled parent may still have a minimize button.
            // Never act on it, or on a popup whose owner cannot be inspected.
            let parent_style = GetWindowLongPtrW(owner, GWL_STYLE) as u32;
            if parent_style == 0 || parent_style & WS_DISABLED != 0 {
                return None;
            }
        }
        let info = Window {
            title: &from_wide(&title),
            class: &from_wide(&class),
            can_minimize,
            caption: style & WS_CAPTION == WS_CAPTION,
            modal: extended & WS_EX_DLGMODALFRAME != 0 && !can_minimize,
            popup_owner: !owner.is_null(),
            excluded: extended & WS_EX_TOOLWINDOW != 0 && !can_minimize,
        };
        info.startup_panel(tool, quiet).map(|kind| (kind, can_minimize))
    }
}

/// A native tray click can precede the very first visible window. On the
/// immediate-hide path the show event may even predate foreground activation.
fn from_notification_area(w: HWND, quiet: bool) -> bool {
    unsafe {
        if !quiet && GetForegroundWindow() != w {
            return false;
        }
        let (tick, valid) = crate::win::app::App::last_input_tick();
        if !valid || GetTickCount().wrapping_sub(tick) > 600 {
            return false;
        }
        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) == 0 {
            return false;
        }
        let root = GetAncestor(WindowFromPoint(point), GA_ROOT);
        let mut class = [0u16; 100];
        if root.is_null() || GetClassNameW(root, class.as_mut_ptr(), class.len() as i32) == 0 {
            return false;
        }
        matches!(
            from_wide(&class).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland"
        )
    }
}

impl Watch {
    pub(super) fn start(pid: u32, quiet: bool) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        // Out-of-context, restricted to one new process. If unavailable, the
        // same short-lived timer still finds windows that ignored SW_HIDE.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_HIDE,
                null_mut(),
                Some(on_visibility),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        Some(Self {
            hook,
            state: Startup::with_mode(pid, mono_ms(), quiet),
        })
    }

    pub(super) fn matches(&self, hook: usize) -> bool {
        hook != 0 && self.hook as usize == hook
    }

    pub(super) fn inspect(&mut self, owned: &mut Owned, t: Tool, w: HWND, shown: bool) {
        let Some(pid) = owned.live_pid() else { return };
        if !self.state.active(mono_ms(), Some(pid)) || !belongs(w, pid) {
            return;
        }
        if !shown || unsafe { IsWindowVisible(w) } == 0 {
            self.state.hidden(w as usize);
            return;
        }
        let quiet = self.state.quiet();
        let Some((_, can_minimize)) = panel(w, t, quiet) else { return };
        let minimized = unsafe { IsIconic(w) } != 0;
        if !minimized && from_notification_area(w, quiet) {
            self.state.manual_show(w as usize);
            return;
        }
        let Some(action) = self
            .state
            .step(mono_ms(), owned.live_pid(), w as usize, true, minimized, can_minimize)
        else {
            return;
        };
        if !belongs(w, pid) || owned.live_pid() != Some(pid) || unsafe { IsWindowVisible(w) } == 0
            || (quiet && panel(w, t, true).is_none())
        {
            return;
        }
        unsafe {
            // Legacy mode prefers the native tray handler. Quiet mode directly
            // parks a known panel once, without a minimize animation or wait.
            if action == Step::Minimize && PostMessageW(w, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0) != 0 {
                return;
            }
            if ShowWindowAsync(w, SW_HIDE) == 0 {
                crate::logf!("Game tools: {} did not accept a tray request", t.name());
            }
        }
    }

    pub(super) fn sweep(&mut self, owned: &mut Owned, t: Tool) -> bool {
        let Some(pid) = owned.live_pid() else { return false };
        if !self.state.active(mono_ms(), Some(pid)) {
            return false;
        }
        for w in top_levels(pid) {
            self.inspect(owned, t, w, true);
        }
        true
    }
}

/// Explicit action from the Victus tray menu. Never start another copy.
pub(super) fn reveal(owned: &mut Owned, tool: Tool) -> bool {
    let Some(pid) = owned.live_pid() else { return false };
    let candidates = top_levels(pid);
    let best = candidates
        .iter()
        .copied()
        .filter_map(|w| {
            if !belongs(w, pid) {
                return None;
            }
            panel(w, tool, false).map(|(rank, _)| (rank, w))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, w)| w);
    // A first-run dialog can be the only window. Expose it only following an
    // explicit click, without answering it or changing any helper setting.
    let fallback = || {
        candidates.iter().copied().find(|&w| unsafe {
            if !belongs(w, pid) {
                return false;
            }
            let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            style & (WS_CAPTION | WS_CHILD | WS_DISABLED) == WS_CAPTION
                && ex & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) == 0
                && GetWindowTextLengthW(w) > 0
        })
    };
    let Some(w) = best.or_else(fallback) else { return false };
    if !belongs(w, pid) || owned.live_pid() != Some(pid) {
        return false;
    }
    unsafe {
        if ShowWindowAsync(w, SW_RESTORE) == 0 {
            return false;
        }
        SetForegroundWindow(w);
    }
    true
}
