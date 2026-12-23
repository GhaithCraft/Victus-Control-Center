//! Only the current user's registered HP package can be activated or addressed.
//! UWP can parent the real CoreWindow under ApplicationFrameHost.
use crate::policy::{
    omen::{Node, Role},
    omen_tiles::{Pixels, Tiles},
};
use crate::win::sys::{from_wide, wide, Handle};
use std::{
    mem::{size_of, zeroed},
    path::PathBuf,
    process::Command,
    ptr::null_mut,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::{Packaging::Appx::*, Xps::PrintWindow},
    System::{SystemInformation::GetSystemWindowsDirectoryW, Threading::*},
    UI::WindowsAndMessaging::*,
};

const FAMILY: &str = "AD2F1837.OMENCommandCenter_v10z8vjag6ke6";

fn ids() -> Vec<String> {
    let mut ids = Vec::new();
    unsafe {
        let (mut count, mut n) = (0, 0);
        let family = wide(FAMILY);
        GetPackagesByPackageFamily(family.as_ptr(), &mut count, null_mut(), &mut n, null_mut());
        if !(1..=64).contains(&count) || !(1..=65536).contains(&n) {
            return ids;
        }
        let mut names = vec![null_mut(); count as usize];
        let mut buf = vec![0u16; n as usize];
        if GetPackagesByPackageFamily(family.as_ptr(), &mut count, names.as_mut_ptr(), &mut n, buf.as_mut_ptr()) != 0 {
            return ids;
        }
        for pkg in names.into_iter().take(count as usize) {
            if pkg.is_null() {
                continue;
            }
            let mut info = null_mut();
            if OpenPackageInfoByFullName(pkg, 0, &mut info) != 0 || info.is_null() {
                continue;
            }
            let (mut bytes, mut apps) = (0, 0);
            GetPackageApplicationIds(info, &mut bytes, null_mut(), &mut apps);
            if (8..=262144).contains(&bytes) {
                // An array of pointers followed by the UTF-16 IDs in the same buffer.
                let mut raw = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
                if GetPackageApplicationIds(info, &mut bytes, raw.as_mut_ptr().cast(), &mut apps) == 0 {
                    let base = raw.as_ptr() as usize;
                    let end = base + raw.len() * size_of::<usize>();
                    for &p in raw.iter().take((apps as usize).min(128)) {
                        if p < base || p >= end || p % 2 != 0 {
                            continue;
                        }
                        let value = from_wide(std::slice::from_raw_parts(p as *const u16, (end - p) / 2));
                        let suffix = if let Some((prefix, s)) = value.split_once('!') {
                            if !prefix.eq_ignore_ascii_case(FAMILY) {
                                continue;
                            }
                            s
                        } else {
                            &value
                        };
                        if !suffix.is_empty()
                            && suffix.len() <= 96
                            && suffix.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                        {
                            ids.push(suffix.to_owned());
                        }
                    }
                }
            }
            ClosePackageInfo(info);
        }
    }
    ids.sort();
    ids.dedup();
    ids
}
pub(super) fn launch() -> bool {
    let ids = ids();
    let allowed = [
        "AD2F1837.OMENCommandCenter",
        "App",
        "OMENCommandCenter",
        "OMENGamingHub",
        "HP.Omen.OmenCommandCenter.App",
        "HP.Omen.OmenCommandCenter",
    ];
    let chosen = allowed
        .iter()
        .find_map(|a| ids.iter().find(|x| x.eq_ignore_ascii_case(a)))
        .or_else(|| {
            ids.first()
                .filter(|s| ids.len() == 1 && !s.to_ascii_lowercase().contains("background"))
        });
    let Some(suffix) = chosen else { return false };
    let mut path = [0u16; 1024];
    let len = unsafe { GetSystemWindowsDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if len == 0 || len >= path.len() {
        return false;
    }
    // Delegate packaged app activation to the Windows shell, without cmd.exe.
    Command::new(PathBuf::from(from_wide(&path)).join("explorer.exe"))
        .arg(format!(r"shell:AppsFolder\{FAMILY}!{suffix}"))
        .spawn()
        .is_ok()
}
fn pid(hwnd: HWND) -> u32 {
    let mut n = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut n);
    }
    n
}
fn verified(p: u32) -> bool {
    unsafe {
        let Some(h) = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, p)) else {
            return false;
        };
        let mut s = [0u16; 256];
        let mut n = s.len() as u32;
        GetPackageFamilyName(h.0, &mut n, s.as_mut_ptr()) == 0 && from_wide(&s).eq_ignore_ascii_case(FAMILY)
    }
}
unsafe extern "system" fn collect(w: HWND, l: LPARAM) -> BOOL {
    let windows = &mut *(l as *mut Vec<HWND>);
    if windows.len() < 4096 {
        windows.push(w);
    }
    1
}
fn window_rect(w: HWND) -> Option<RECT> {
    unsafe {
        let mut r: RECT = zeroed();
        (GetWindowRect(w, &mut r) != 0).then_some(r)
    }
}
pub(super) struct Hub {
    pub top: HWND,
    client: HWND,
    pub pid: u32,
    pub w: i32,
    pub h: i32,
    x: i32,
    y: i32,
}
impl Hub {
    pub fn find() -> Option<Self> {
        unsafe {
            let mut windows: Vec<HWND> = vec![];
            EnumWindows(Some(collect), &mut windows as *mut _ as isize);
            for top in windows {
                if IsWindowVisible(top) == 0 {
                    continue;
                }
                let mut title = [0; 256];
                GetWindowTextW(top, title.as_mut_ptr(), 256);
                let text = from_wide(&title).trim().to_ascii_lowercase();
                if !matches!(
                    text.as_str(),
                    "omen gaming hub" | "omen command center" | "omen gaming hub™" | "hp omen gaming hub"
                ) {
                    continue;
                }
                let mut client = top;
                if !verified(pid(top)) {
                    let mut class = [0; 120];
                    GetClassNameW(top, class.as_mut_ptr(), 120);
                    if from_wide(&class) != "ApplicationFrameWindow" {
                        continue;
                    }
                    let mut children: Vec<HWND> = vec![];
                    EnumChildWindows(top, Some(collect), &mut children as *mut _ as isize);
                    let Some(core) = children.into_iter().find(|&hwnd| verified(pid(hwnd))) else {
                        continue;
                    };
                    client = core;
                }
                let Some(r) = window_rect(top) else { continue };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                if IsIconic(top) == 0 && (!(520..=8192).contains(&w) || !(300..=5120).contains(&h)) {
                    continue;
                }
                let hub = Self {
                    top,
                    client,
                    pid: pid(client),
                    w,
                    h,
                    x: r.left,
                    y: r.top,
                };
                if hub.valid() {
                    return Some(hub);
                }
            }
            None
        }
    }
    pub fn valid(&self) -> bool {
        unsafe {
            !self.client.is_null()
                && pid(self.client) == self.pid
                && verified(self.pid)
                && GetAncestor(self.client, GA_ROOT) == self.top
                && IsWindowEnabled(self.top) != 0
        }
    }
    pub fn minimized(&self) -> bool {
        unsafe { IsIconic(self.top) != 0 }
    }
    pub fn restore(&self) {
        if self.valid() {
            unsafe {
                ShowWindowAsync(self.top, SW_SHOWNOACTIVATE);
            }
        }
    }
    pub fn minimize(&self) {
        if self.valid() {
            unsafe {
                ShowWindowAsync(self.top, SW_SHOWMINNOACTIVE);
            }
        }
    }
    pub fn rect_node(&self, r: RECT) -> Option<Node> {
        let n = Node {
            x: r.left.checked_sub(self.x)?,
            y: r.top.checked_sub(self.y)?,
            w: r.right.checked_sub(r.left)?,
            h: r.bottom.checked_sub(r.top)?,
            role: Role::Power,
        };
        (n.w > 1
            && n.w <= self.w
            && n.h > 1
            && n.h <= self.h
            && n.x >= 0
            && n.y >= 0
            && n.x <= self.w - n.w
            && n.y <= self.h - n.h)
            .then_some(n)
    }
    pub fn stable(&self) -> bool {
        self.valid()
            && !self.minimized()
            && window_rect(self.top).is_some_and(|r| {
                r.left == self.x && r.top == self.y && r.right == self.x + self.w && r.bottom == self.y + self.h
            })
    }
    /// Quiet operations may only use the already-open, unchanged HP window.
    /// A modal dialog, minimization or closure ends the attempt.
    pub(super) fn quiet_ready(&self) -> bool {
        self.stable()
            && unsafe {
                let popup = GetLastActivePopup(self.top);
                IsWindowVisible(self.top) != 0 && (popup.is_null() || popup == self.top || IsWindowVisible(popup) == 0)
            }
    }
    pub fn tiles(&self) -> Option<Tiles> {
        self.capture(false, |pixels| pixels.find())
            .or_else(|| self.capture(true, |pixels| pixels.find()))
    }

    /// Capture only the authenticated OMEN window. Some composited controls
    /// are omitted by PrintWindow. A second reading from the window DC is
    /// permitted only for a visible foreground HP window, never the desktop.
    pub(super) fn capture<T>(&self, surface: bool, read: impl FnOnce(Pixels<'_>) -> Option<T>) -> Option<T> {
        if !self.stable() || self.w < 550 || self.h < 320 || self.w * self.h > 20_000_000 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = self.w;
            info.bmiHeader.biHeight = -self.h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut data = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
            if bmp.is_null() || data.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            let mut result = None;
            let painted = if old.is_null() {
                false
            } else if surface {
                if GetForegroundWindow() != self.top || !self.stable() {
                    false
                } else {
                    let source = GetWindowDC(self.top);
                    if source.is_null() {
                        false
                    } else {
                        let ok = BitBlt(dc, 0, 0, self.w, self.h, source, 0, 0, SRCCOPY) != 0;
                        ReleaseDC(self.top, source);
                        ok && GetForegroundWindow() == self.top
                    }
                }
            } else {
                PrintWindow(self.top, dc, 2) != 0
            };
            if painted && GdiFlush() != 0 {
                let bgra = std::slice::from_raw_parts(data as *const u8, (self.w * self.h * 4) as usize);
                result = read(Pixels {
                    w: self.w,
                    h: self.h,
                    bgra,
                });
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            result.filter(|_| self.stable())
        }
    }
    /// An app-local request to a verified tile or a navigation label.
    /// This path leaves desktop focus and the cursor alone.
    pub fn click_in_hub(&self, x: i32, y: i32) -> bool {
        unsafe {
            if !self.stable() || x <= 0 || y <= 0 || x >= self.w || y >= self.h {
                return false;
            }
            let mut pt = POINT {
                x: x + self.x,
                y: y + self.y,
            };
            if ScreenToClient(self.client, &mut pt) == 0 {
                return false;
            }
            let mut client: RECT = zeroed();
            if GetClientRect(self.client, &mut client) == 0
                || pt.x < 0
                || pt.y < 0
                || pt.x >= client.right
                || pt.y >= client.bottom
            {
                return false;
            }
            let pos = (pt.x | (pt.y << 16)) as isize;
            self.valid()
                && PostMessageW(self.client, WM_LBUTTONDOWN, 1, pos) != 0
                && PostMessageW(self.client, WM_LBUTTONUP, 0, pos) != 0
        }
    }
}

/// All input in this section is gated by the separate, default-off OMENVisibleTap
/// setting. Disabled means no cursor movement or desktop mouse input.
use crate::policy::omen::{self, Mode, Task};
use windows_sys::Win32::{System::SystemInformation::GetTickCount, UI::Input::KeyboardAndMouse::*};

fn last_input() -> Option<u32> {
    unsafe {
        let mut last: LASTINPUTINFO = zeroed();
        last.cbSize = size_of::<LASTINPUTINFO>() as u32;
        (GetLastInputInfo(&mut last) != 0).then_some(last.dwTime)
    }
}
fn hands_off() -> bool {
    unsafe { last_input().is_some_and(|tick| GetTickCount().wrapping_sub(tick) >= 350) && buttons_up() }
}
impl Hub {
    /// The mouse path is desktop-routed. Check the actual hit window
    /// in addition to the UIA tree and the freshly recognized HP window image.
    fn hit(&self, pt: POINT) -> bool {
        unsafe {
            let h = WindowFromPoint(pt);
            if h.is_null() || GetAncestor(h, GA_ROOT) != self.top || IsWindowEnabled(h) == 0 {
                return false;
            }
            if pid(h) == self.pid {
                return true;
            }
            // Older UWP hosts use a frame-owned input sink above the CoreWindow.
            let mut class = [0u16; 96];
            GetClassNameW(h, class.as_mut_ptr(), class.len() as i32);
            pid(h) == pid(self.top)
                && from_wide(&class) == "ApplicationFrameInputSinkWindow"
                && IsWindowVisible(self.client) != 0
                && window_rect(self.client).is_some_and(|r| PtInRect(&r, pt) != 0)
        }
    }
    fn clear_target(&self, pt: POINT) -> bool {
        unsafe {
            let popup = GetLastActivePopup(self.top);
            let mut info: GUITHREADINFO = zeroed();
            info.cbSize = size_of::<GUITHREADINFO>() as u32;
            self.stable()
                && GetForegroundWindow() == self.top
                && (popup == self.top || popup.is_null() || IsWindowVisible(popup) == 0)
                && GetGUIThreadInfo(0, &mut info) != 0
                && info.hwndCapture.is_null()
                && info.hwndMenuOwner.is_null()
                && info.hwndMoveSize.is_null()
                && [(0, 0), (-3, -3), (3, 3), (-3, 3), (3, -3)].iter().all(|(dx, dy)| {
                    self.hit(POINT {
                        x: pt.x + dx,
                        y: pt.y + dy,
                    })
                })
                && GetForegroundWindow() == self.top
        }
    }
}

fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    unsafe { (GetCursorPos(&mut point) != 0).then_some((point.x, point.y)) }
}
fn buttons_up() -> bool {
    [
        VK_LBUTTON,
        VK_MBUTTON,
        VK_RBUTTON,
        VK_XBUTTON1,
        VK_XBUTTON2,
        VK_SHIFT,
        VK_CONTROL,
        VK_MENU,
        VK_LWIN,
        VK_RWIN,
    ]
    .iter()
    .all(|&k| unsafe { GetAsyncKeyState(k as i32) >= 0 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Block {
    Busy,
    Focus,
    Obscured,
    Changed,
    Pointer,
    Input,
    Partial,
}

/// Owns no window. Keep the pre-launch foreground only while the user has
/// not interacted with another program. A focus request must be honored by
/// Windows before a desktop click is possible.
pub(super) struct Mouse {
    pub allowed: bool,
    original: HWND,
    original_pid: u32,
    last: Option<u32>,
    requested: Option<HWND>,
    return_focus: bool,
}

impl Mouse {
    pub fn new(allowed: bool) -> Self {
        let wnd = unsafe { GetForegroundWindow() };
        Self {
            allowed,
            original: wnd,
            original_pid: pid(wnd),
            last: last_input(),
            requested: None,
            return_focus: allowed && !wnd.is_null(),
        }
    }

    pub fn finish(&self, hub: &Hub) {
        unsafe {
            if self.return_focus
                && self.original != hub.top
                && GetForegroundWindow() == hub.top
                && hub.valid()
                && self.last.is_some()
                && self.last == last_input()
                && self.original_pid != 0
                && pid(self.original) == self.original_pid
                && IsWindowVisible(self.original) != 0
                && IsIconic(self.original) == 0
            {
                SetForegroundWindow(self.original);
            }
        }
    }

    pub(super) fn show_for_read(&mut self, hub: &Hub) {
        // Reuse the foreground request budget. Never seize focus repeatedly.
        if !self.allowed || !hands_off() || !hub.stable() || self.requested == Some(hub.top) {
            return;
        }
        unsafe {
            if GetForegroundWindow() != hub.top {
                if self.last != last_input() {
                    self.return_focus = false
                }
                self.requested = Some(hub.top);
                SetForegroundWindow(hub.top);
            }
        }
    }

    pub fn click(
        &mut self,
        hub: &Hub,
        task: Task,
        role: Role,
        current: Option<Mode>,
        xy: (i32, i32),
        verify: impl FnOnce(POINT) -> bool,
    ) -> Result<(), Block> {
        if !omen::can_click(self.allowed, task, role, current)
            || !hub.stable()
            || xy.0 < 4
            || xy.1 < 4
            || xy.0 >= hub.w - 4
            || xy.1 >= hub.h - 4
        {
            return Err(Block::Changed);
        }
        let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        let pt = POINT {
            x: hub.x + xy.0,
            y: hub.y + xy.1,
        };
        if !hands_off() {
            return Err(Block::Busy);
        }
        let before = last_input().ok_or(Block::Busy)?;
        if Some(before) != self.last {
            self.return_focus = false;
        }
        unsafe {
            if GetForegroundWindow() != hub.top {
                if self.requested == Some(hub.top) {
                    return Err(Block::Focus);
                }
                self.requested = Some(hub.top);
                if SetForegroundWindow(hub.top) == 0 {
                    return Err(Block::Focus);
                }
                // Let any relayout finish. Rebuild the entire snapshot before
                // resolving the target again, including after a DPI change.
                return Err(Block::Changed);
            }
            if !hub.clear_target(pt) {
                return Err(Block::Obscured);
            }
            let mut clip: RECT = zeroed();
            if GetClipCursor(&mut clip) == 0 || PtInRect(&clip, pt) == 0 {
                return Err(Block::Pointer);
            }
            let original = cursor().ok_or(Block::Pointer)?;
            if !verify(pt) || !hub.clear_target(pt) {
                return Err(Block::Changed);
            }
            if last_input() != Some(before) || !hands_off() || cursor() != Some(original) {
                return Err(Block::Busy);
            }
            if task == Task::Performance && !crate::win::power::on_ac() {
                return Err(Block::Changed);
            }
            if SetCursorPos(pt.x, pt.y) == 0 {
                return Err(Block::Pointer);
            }
            let at_target = || cursor() == Some((pt.x, pt.y));
            let moved = last_input();
            pause(65);
            let result = (|| {
                if !at_target() || !buttons_up() || moved.is_none() || last_input() != moved {
                    return Err(Block::Busy);
                }
                if task == Task::Performance && !crate::win::power::on_ac() {
                    return Err(Block::Changed);
                }
                if !hub.clear_target(pt) {
                    return Err(Block::Obscured);
                }
                let mut input: [INPUT; 2] = zeroed();
                for (entry, flags) in input.iter_mut().zip([MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP]) {
                    entry.r#type = INPUT_MOUSE;
                    entry.Anonymous.mi.dwFlags = flags;
                }
                if !at_target() || last_input() != moved || !buttons_up() || GetForegroundWindow() != hub.top {
                    return Err(Block::Busy);
                }
                // One batch prevents a user event between press and release.
                let bytes = size_of::<INPUT>() as i32;
                match SendInput(2, input.as_ptr(), bytes) {
                    2 => Ok(()),
                    1 => {
                        // Never issue another down after a partial submission.
                        SendInput(1, &input[1], bytes);
                        Err(Block::Partial)
                    }
                    _ => {
                        crate::logf!("OMEN: Windows rejected the mouse click ({}).", GetLastError());
                        Err(Block::Input)
                    }
                }
            })();
            let after = if result.is_ok() || result == Err(Block::Partial) {
                last_input()
            } else {
                moved
            };
            if result.is_ok() {
                pause(95);
            }
            if at_target() && after.is_some() && last_input() == after && buttons_up() && GetForegroundWindow() == hub.top {
                SetCursorPos(original.0, original.1);
                self.last = last_input();
            } else {
                self.return_focus = false;
            }
            result
        }
    }
}
