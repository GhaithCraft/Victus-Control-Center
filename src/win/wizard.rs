//! The installer's and uninstaller's window (feature "setup"). It draws setup_scene's screens
//! with GDI+, follows the mouse and keyboard, and runs the work on a background thread so the
//! window stays responsive while the program is being closed and files are copied.

use super::gdip::Gdip;
use super::language;
use super::install::{self, Payload, Stop};
use crate::win::sys::wide;
use crate::draw::{palette, Rect};
use crate::setup_scene::{self, Action, Screen, View};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_DONE: u32 = WM_APP + 1;
const STYLE: WINDOW_STYLE = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Setup,
    Uninstall,
}

struct Wizard {
    kind: Kind,
    payload: Option<Payload>,
    gdip: Gdip,
    screen: Screen,
    folder: String,
    startup: bool,
    hover: Option<Action>,
    pressed: Option<Action>,
    /// Clickable areas of the last frame, and the transform it was drawn with.
    hot: Vec<(Rect, Action)>,
    transform: (f32, f32, f32),
    tracking: bool,
    done: Option<mpsc::Receiver<Result<bool, Stop>>>,
}

impl Wizard {
    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        let (s, ox, oy) = self.transform;
        setup_scene::hit(&self.hot, (x - ox) / s, (y - oy) / s)
    }
}

thread_local! {
    static WIZ: RefCell<Option<Wizard>> = const { RefCell::new(None) };
}

/// Runs `f` on the wizard's state; skipped if the state is already in use up the stack.
fn with<R>(f: impl FnOnce(&mut Wizard) -> R) -> Option<R> {
    WIZ.with(|w| w.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn message_box(text: &str) {
    let (t, c) = (wide(&language::display(text)), wide(install::PRODUCT));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), language::flags(MB_ICONERROR)) };
}

fn colorref(c: crate::draw::Color) -> u32 {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}

/// Setup: elevated as the same account (Go: elevate), then the wizard.
pub fn run_setup(payload: Payload) {
    match install::elevate() {
        Err(e) => return message_box(&e),
        Ok(false) => return,
        Ok(true) => {}
    }
    let installed = install::installed_version();
    run(Kind::Setup, Some(payload), Screen::Ready { installed }, true);
}

pub fn run_uninstall() {
    match install::elevate() {
        Err(e) => return message_box(&e),
        Ok(false) => return,
        Ok(true) => {}
    }
    run(Kind::Uninstall, None, Screen::ConfirmUninstall, false);
}

fn run(kind: Kind, payload: Option<Payload>, screen: Screen, startup: bool) {
    unsafe {
        let (class_name, title) = match kind {
            Kind::Setup => ("VPGNativeSetup", "Victus Pointer Guard - Setup"),
            Kind::Uninstall => ("VPGNativeUninstall", "Uninstall Victus Pointer Guard"),
        };
        let class = wide(class_name);
        let open = FindWindowW(class.as_ptr(), null());
        if !open.is_null() {
            ShowWindow(open, SW_RESTORE);
            SetForegroundWindow(open);
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Some(gdip) = Gdip::start() else {
            return message_box("GDI+ could not be started.");
        };
        let folder = install::paths().map(|p| p.0.display().to_string()).unwrap_or_default();
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: CreateSolidBrush(colorref(palette::BG)),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }
        WIZ.with(|w| {
            *w.borrow_mut() = Some(Wizard {
                kind,
                payload,
                gdip,
                screen,
                folder,
                startup,
                hover: None,
                pressed: None,
                hot: Vec::new(),
                transform: (1.0, 0.0, 0.0),
                tracking: false,
                done: None,
            })
        });
        let t = wide(&language::display(title));
        let hwnd = CreateWindowExW(0, class.as_ptr(), t.as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 640, 400, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            return;
        }
        crate::win::window::dark_frame(hwnd);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut icons = [null_mut(); 2];
        for (i, (which, metric)) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)].into_iter().enumerate() {
            let px = GetSystemMetricsForDpi(metric, dpi).max(16);
            if let Some(icon) = with(|w| w.gdip.icon(px)).filter(|i| !i.is_null()) {
                SendMessageW(hwnd, WM_SETICON, which as WPARAM, icon as LPARAM);
                icons[i] = icon;
            }
        }
        place(hwnd);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for icon in icons.into_iter().filter(|i| !i.is_null()) {
            DestroyIcon(icon);
        }
        WIZ.with(|w| w.borrow_mut().take());
    }
}

/// Sizes the window for 640 × 400 at the screen's scaling and centres it on the work area.
unsafe fn place(hwnd: HWND) {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (setup_scene::WIDTH * s) as i32, bottom: (setup_scene::HEIGHT * s) as i32 };
    AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
        let work = mi.rcWork;
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + (work.bottom - work.top - h) / 2;
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn xy(lp: LPARAM) -> (f32, f32) {
    ((lp & 0xFFFF) as u16 as i16 as f32, ((lp >> 16) & 0xFFFF) as u16 as i16 as f32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy(lp);
            let changed = with(|w| {
                if !w.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    w.tracking = TrackMouseEvent(&mut t) != 0;
                }
                let h = w.hit(x, y);
                std::mem::replace(&mut w.hover, h) != h
            });
            if changed == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            with(|w| {
                w.tracking = false;
                w.hover = None;
            });
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy(lp);
            if with(|w| {
                w.pressed = w.hit(x, y);
                w.pressed.is_some()
            }) == Some(true)
            {
                SetCapture(hwnd);
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let (x, y) = xy(lp);
            let clicked = with(|w| {
                let a = w.hit(x, y).filter(|a| w.pressed == Some(*a));
                w.pressed = None;
                a
            })
            .flatten();
            InvalidateRect(hwnd, null(), 0);
            if let Some(a) = clicked {
                act(hwnd, a);
            }
            0
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT && with(|w| w.hover.is_some()) == Some(true) => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            1
        }
        WM_KEYDOWN => {
            let key = wp as u16;
            let action = with(|w| match key {
                VK_RETURN if setup_scene::primary_label(&w.screen).is_some() && !setup_scene::downgrade(&w.screen) => Some(Action::Primary),
                VK_ESCAPE if setup_scene::secondary_label(&w.screen).is_some() => Some(Action::Secondary),
                VK_ESCAPE if matches!(w.screen, Screen::Removed { .. }) => Some(Action::Primary), // its only button: Close
                VK_SPACE if matches!(w.screen, Screen::Ready { .. }) => Some(Action::ToggleStartup),
                _ => None,
            })
            .flatten();
            if let Some(a) = action {
                act(hwnd, a);
            }
            0
        }
        WM_DONE => {
            with(|w| {
                if let Some(result) = w.done.as_ref().and_then(|rx| rx.try_recv().ok()) {
                    w.done = None;
                    let uninstall = w.kind == Kind::Uninstall;
                    w.screen = match result {
                        Ok(_) if !uninstall => Screen::Installed,
                        Ok(reboot) => Screen::Removed { reboot },
                        Err(Stop::Running) => Screen::CloseApp { uninstall },
                        Err(Stop::Failed(message)) => Screen::Failed { uninstall, message },
                    };
                }
            });
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CLOSE => {
            // Never close in the middle of the work.
            if with(|w| matches!(w.screen, Screen::Working { .. })) != Some(true) {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

enum Next {
    Nothing,
    Close,
    Start { uninstall: bool, close: bool },
    Open,
}

unsafe fn act(hwnd: HWND, a: Action) {
    if a==Action::Language {
        let saved=language::toggle();
        if let Some(k)=with(|w|{w.hover=None;w.kind}) {
            let name=match k {Kind::Setup=>"Victus Pointer Guard - Setup",Kind::Uninstall=>"Uninstall Victus Pointer Guard"};
            SetWindowTextW(hwnd,wide(&language::display(name)).as_ptr());
        }
        InvalidateRect(hwnd,null(),0);
        if saved.is_err(){message_box("The language changed for this session only. Unable to save the preference.")}
        return;
    }
    let next = with(|w| match (&w.screen, a) {
        (Screen::Working { .. }, _) => Next::Nothing,
        (Screen::Ready { .. }, Action::ToggleStartup) => {
            w.startup = !w.startup;
            Next::Nothing
        }
        (Screen::Ready { .. }, Action::Primary) => Next::Start { uninstall: false, close: false },
        // Back to the options (as the Go setup returned to its options page), so the sign-in
        // option can be changed before trying again.
        (Screen::Failed { uninstall: false, .. }, Action::Primary) => {
            w.screen = Screen::Ready { installed: install::installed_version() };
            Next::Nothing
        }
        (Screen::ConfirmUninstall, Action::Primary) | (Screen::Failed { uninstall: true, .. }, Action::Primary) => Next::Start { uninstall: true, close: false },
        (Screen::CloseApp { uninstall }, Action::Primary) => Next::Start { uninstall: *uninstall, close: true },
        (Screen::Installed, Action::Primary) => Next::Open,
        (Screen::Removed { .. }, Action::Primary) | (_, Action::Secondary) => Next::Close,
        _ => Next::Nothing,
    });
    match next {
        Some(Next::Start { uninstall, close }) => start(hwnd, uninstall, close),
        Some(Next::Close) => {
            DestroyWindow(hwnd);
        }
        Some(Next::Open) => {
            if let Err(e) = install::launch() {
                message_box(&e);
            }
            DestroyWindow(hwnd);
        }
        _ => {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

/// Shows the working screen and runs the install or uninstall on a background thread, which
/// posts WM_DONE when it is finished. `close`: the user agreed to close the running program.
unsafe fn start(hwnd: HWND, uninstall: bool, close: bool) {
    let (tx, rx) = mpsc::channel();
    let job = with(|w| {
        w.screen = Screen::Working { uninstall };
        w.done = Some(rx);
        (w.payload, w.startup)
    });
    let Some((payload, startup)) = job else { return };
    let target = hwnd as isize; // window handles may be used from any thread
    std::thread::spawn(move || {
        let result = match (uninstall, payload) {
            (true, _) => install::uninstall(close),
            (false, Some(p)) => install::install(&p, startup, close).map(|_| false),
            (false, None) => Err(Stop::Failed("This program has nothing to install.".into())),
        };
        let _ = tx.send(result);
        PostMessageW(target as HWND, WM_DONE, 0, 0);
    });
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    if w > 0 && h > 0 {
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp);
        with(|z| {
            let ui = setup_scene::localized(&View { screen: &z.screen, folder: &z.folder, startup: z.startup, hover: z.hover, pressed: z.pressed },language::arabic());
            z.transform = z.gdip.draw_fit(mem, w, h, (setup_scene::WIDTH, setup_scene::HEIGHT), &ui.cmds);
            z.hot = ui.hot;
        });
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }
    EndPaint(hwnd, &ps);
}
