//! The setup check's readings (12.1.0): read-only facts about this PC, read the way Windows
//! Settings and the NVIDIA driver report them. Nothing here changes a setting. The facts are
//! compared with the setup you saved (policy::setup_check), and a change is reported, never
//! undone.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW, DISPLAY_DEVICE_PRIMARY_DEVICE, ENUM_CURRENT_SETTINGS};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Power::PowerGetActiveScheme;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::logf;
use crate::policy::nvidia::Nvidia;
use crate::policy::session_report::stamp;
use crate::policy::setup_check::{
    battery, game_mode, hags, memory_compression, page_file, pcie, refresh, resizable_bar, resolution, scaling, trim, watched, windowed_games, Baseline, Fact, Verdict, Watch, CHECK_EVERY_MS, DEFER_MS,
    FIRST_CHECK_MS,
    LOOK_AGAIN_MS,
};
use crate::policy::Ms;
use crate::store::write_atomic;
use crate::win::app::App;
use crate::win::builtin::Nvml;
use crate::win::sys::{from_wide, mono_ms, now_ms, utc_offset_min, wide};

/// The automatic checks' timer (one-shot, armed again after each check).
pub const TIMER_SETUP: usize = 8;
/// Sent by the check's thread when the facts are read.
pub const WM_SETUP_DONE: u32 = WM_APP + 0x32;
/// A check still running after this long is given up (a driver that does not answer).
const GIVE_UP_MS: Ms = 120_000;
/// Opening the System page checks again when the last check is older than this.
const FRESH_MS: Ms = 30_000;

type NvidiaRead = Result<BTreeMap<String, Nvidia>, String>;
/// The facts read by the last check's thread, waiting for the window, and NVIDIA App's settings
/// for the listed games when no game was running.
static DONE: Mutex<Option<(Vec<Fact>, Option<NvidiaRead>)>> = Mutex::new(None);

/// The setup check's state in the program.
#[derive(Debug, Default)]
pub struct SetupState {
    /// The setup you saved as yours (empty: nothing saved yet).
    pub baseline: Baseline,
    /// What the last check read, and when (as shown, and on the monotonic clock).
    pub facts: Vec<Fact>,
    pub checked: String,
    pub checked_at: Option<Ms>,
    /// A check is running, since then.
    pub running: Option<Ms>,
    /// Save what the running check reads as your setup.
    pub save_when_done: bool,
    pub watch: Watch,
    /// The last thing to report on the page (saved, or a problem with the file).
    pub note: String,
    /// What NVIDIA App sets for each listed game, and the last problem reading it.
    pub nvidia: BTreeMap<String, Nvidia>,
    pub nvidia_error: String,
}

impl App {
    /// Your saved setup, read once at start.
    pub fn load_setup(&mut self) {
        let Ok(b) = std::fs::read(baseline_path()) else { return };
        match serde_json::from_slice::<Baseline>(&b) {
            Ok(b) => self.setup.baseline = b,
            Err(e) => {
                logf!("Setup check: your saved setup could not be read ({e}); save it again on the System page");
                self.setup.note = "Your saved setup could not be read; save it again.".into();
            }
        }
    }

    /// The first automatic check, a minute after the window exists.
    pub fn start_setup_checks(&self) {
        self.set_timer(TIMER_SETUP, FIRST_CHECK_MS as u32);
    }

    /// TIMER_SETUP: an automatic check, unless now is not a good moment for one.
    pub fn setup_tick(&mut self) {
        self.kill_timer(TIMER_SETUP);
        if self.setup_busy() {
            #[cfg(feature = "fakedev")]
            logf!("Test: setup check waits (busy)");
            self.set_timer(TIMER_SETUP, DEFER_MS as u32);
            return;
        }
        self.check_setup();
        // Until the check reports back (it arms the next one): a check that never does is
        // given up and started again.
        self.set_timer(TIMER_SETUP, GIVE_UP_MS as u32);
    }

    /// Automatic checks wait while a listed game, the sleep guard or a full-screen program
    /// runs (a game may set its own display mode), or the screen is off.
    fn setup_busy(&self) -> bool {
        // A game in a borderless window does not count as full screen for Windows' own test, so
        // any window covering a whole monitor waits too (12.3.0).
        if self.auto_session.is_some() || self.tools.active() || self.active || (self.display_known && self.display_off) || crate::win::window::full_screen_other(self.hwnd).is_some() {
            return true;
        }
        let mut q = 0;
        unsafe { SHQueryUserNotificationState(&mut q) == 0 && matches!(q, QUNS_NOT_PRESENT | QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) }
    }

    /// Opening Game tuning shows NVIDIA App's settings, unless a game is running.
    pub fn check_nvidia_if_stale(&mut self) {
        if !self.setup_busy() {
            self.check_setup_if_stale();
        }
    }

    /// Opening the System page: check again unless the last check is recent.
    pub fn check_setup_if_stale(&mut self) {
        if self.setup.checked_at.is_none_or(|t| mono_ms() - t > FRESH_MS) {
            self.check_setup();
        }
    }

    /// Reads the setup on its own thread (the NVIDIA driver and the display modes can take a
    /// moment); the result comes back as WM_SETUP_DONE.
    pub fn check_setup(&mut self) {
        let now = mono_ms();
        if self.setup.running.is_some_and(|t| now - t < GIVE_UP_MS) {
            return;
        }
        let hwnd = self.hwnd as usize;
        let games = (self.auto_session.is_none() && !self.tools.active()).then(|| self.sorted_games());
        let spawned = std::thread::Builder::new().name("setup check".into()).spawn(move || {
            let facts = gather();
            let nvidia = games.map(|g| crate::win::nvidia::read(&g));
            *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some((facts, nvidia));
            unsafe { PostMessageW(hwnd as _, WM_SETUP_DONE, 0, 0) };
        });
        match spawned {
            Ok(_) => self.setup.running = Some(now),
            Err(e) => {
                logf!("Setup check could not start: {e}");
                self.set_timer(TIMER_SETUP, DEFER_MS as u32);
            }
        }
    }

    /// "Save as my setup": what a fresh check reads becomes your setup.
    pub fn save_setup(&mut self) {
        self.setup.save_when_done = true;
        self.check_setup();
    }

    /// WM_SETUP_DONE: compares what was read with your setup, and tells you about a change
    /// once it has been seen twice. Nothing is changed back.
    pub fn setup_checked(&mut self) {
        let Some((facts, nvidia)) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let now = mono_ms();
        self.setup.running = None;
        match nvidia {
            Some(Ok(read)) => {
                if read != self.setup.nvidia {
                    let list: Vec<_> = read.iter().map(|(g, n)| format!("{g} {}", n.fps.map_or("no limit".into(), |f| format!("{f} FPS")))).collect();
                    logf!("NVIDIA App settings read: {}.", list.join(", "));
                }
                (self.setup.nvidia, self.setup.nvidia_error) = (read, String::new());
            }
            // Old values could be wrong by now, so they are dropped.
            Some(Err(e)) if e != self.setup.nvidia_error => {
                logf!("NVIDIA App settings could not be read: {e}.");
                self.setup.nvidia.clear();
                self.setup.nvidia_error = e;
            }
            _ => {}
        }
        self.setup.facts = facts;
        self.setup.checked = stamp(now_ms().div_euclid(1000), utc_offset_min());
        self.setup.checked_at = Some(now);
        self.save_capabilities();
        if let Some(live) = &mut self.tune.live {
            if self
                .setup
                .facts
                .iter()
                .find(|f| f.key == "gpu.driver")
                .and_then(|f| f.compared.as_ref())
                .is_some_and(|v| *v != live.ctx.driver)
            {
                if self.saved.center.managed() {
                    live.ctx.mixed = true;
                }
                if let Some(l) = &mut live.lab {
                    l.reset();
                    l.predictor.fit = Default::default();
                }
            }
        }
        // The last note (saved, a problem with the file) is replaced by what this check found.
        self.setup.note.clear();
        if std::mem::take(&mut self.setup.save_when_done) {
            let b = Baseline::from_facts(&self.setup.facts, &self.setup.checked);
            if b.is_empty() {
                self.setup.note = "Nothing could be read to save.".into();
            } else {
                let n = b.facts.len();
                self.setup.baseline = b;
                self.setup.watch.clear();
                self.setup.note = match self.save_baseline() {
                    Ok(()) => {
                        logf!("Setup check: saved as your setup ({n} settings)");
                        format!("Saved as your setup at {}.", self.setup.checked)
                    }
                    Err(e) => format!("Your setup could not be saved: {e}"),
                };
            }
        } else if !self.setup.baseline.is_empty() {
            if self.setup.baseline.correct_page_file(&self.setup.facts) {
                logf!("Setup check: the saved page file setting was read wrongly before 15.5.0 and is corrected");
                let _ = self.save_baseline();
            }
            let seen = watched(&self.setup.facts, &self.setup.baseline);
            let mut told = self.setup.baseline.told.clone();
            match self.setup.watch.after_check(&seen, &mut told, now) {
                Verdict::Tell(fresh) => {
                    logf!("Setup check: changed since you saved your setup ({}): {}. Nothing was changed back.", self.setup.baseline.saved, fresh.join("; "));
                    crate::win::window::setup_notice(self, "Your setup changed", &notice_body(&fresh));
                }
                Verdict::Back => logf!("Setup check: everything is as you saved it again"),
                Verdict::Quiet | Verdict::LookAgain => {}
            }
            if told != self.setup.baseline.told {
                self.setup.baseline.told = told;
                if let Err(e) = self.save_baseline() {
                    logf!("Setup check: {e}");
                }
            }
        }
        self.set_timer(TIMER_SETUP, if self.setup.watch.waiting() { LOOK_AGAIN_MS } else { CHECK_EVERY_MS } as u32);
    }

    fn save_baseline(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.setup.baseline).map_err(|e| e.to_string())?;
        write_atomic(&baseline_path(), text.as_bytes()).map_err(|e| format!("setup-baseline.json could not be written ({e})"))
    }
}

/// The notification: the new changes (at most two, shortened) and what to do.
fn notice_body(fresh: &[String]) -> String {
    let short = |s: &String| if s.chars().count() > 72 { format!("{}...", s.chars().take(69).collect::<String>()) } else { s.clone() };
    let mut lines: Vec<String> = fresh.iter().take(2).map(short).collect();
    if fresh.len() > 2 {
        lines.push(format!("and {} more", fresh.len() - 2));
    }
    lines.push("Nothing was changed back. See System in the Control Center.".into());
    lines.join("\n")
}

/// Every fact, in the order the System page shows them.
pub fn gather() -> Vec<Fact> {
    let (w, h, hz, top) = display_mode();
    let mut f = vec![
        Fact::same("display.resolution", "Resolution", resolution(w, h)),
        Fact::with("display.refresh", "Refresh rate", refresh(hz, top)),
        Fact::same("display.scaling", "Display scaling", scaling(crate::win::builtin::primary_dpi().unwrap_or_else(|| unsafe { GetDpiForSystem() }))),
        Fact::same("display.gpu", "Screen driven by", display_adapter()),
    ];
    let nv = Nvml::open().setup_facts();
    let driver = nv.as_ref().map_err(Clone::clone).and_then(|n| if n.driver.is_empty() { Err("the NVIDIA driver did not report it".to_string()) } else { Ok(n.driver.clone()) });
    f.push(Fact::same("gpu.driver", "NVIDIA driver", driver));
    f.push(Fact::with("gpu.rebar", "Resizable BAR", nv.as_ref().map_err(Clone::clone).and_then(|n| resizable_bar(n.bar1, n.vram))));
    f.push(Fact::with("gpu.pcie", "GPU link (PCIe)", nv.as_ref().map_err(Clone::clone).and_then(|n| pcie(n.max_gen, n.max_width, n.gen, n.width))));
    f.push(Fact::same("windows.hags", "Hardware-accelerated GPU scheduling", hags(reg_dword(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode"))));
    f.push(Fact::same("windows.gamemode", "Game Mode", game_mode(reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\GameBar", "AutoGameModeEnabled"))));
    f.push(Fact::same("windows.windowed", "Optimizations for windowed games", windowed_games(reg_sz(HKEY_CURRENT_USER, r"Software\Microsoft\DirectX\UserGpuPreferences", "DirectXUserGlobalSettings").as_deref())));
    f.push(Fact::same("windows.memory", "Memory compression", memory_compression(memory_compression_seen())));
    f.push(Fact::same("windows.pagefile", "Page file", reg_multi(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management", "PagingFiles").and_then(|e| page_file(&e))));
    f.push(Fact::same("windows.trim", "TRIM for the SSD", trim(reg_dword(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\FileSystem", "DisableDeleteNotification"))));
    f.push(Fact::same("windows.plan", "Power plan", power_plan()));
    f.push(Fact::info("battery", "Battery wear", battery_capacity()));
    #[cfg(feature = "fakedev")]
    fake_facts(&mut f);
    f
}

/// The primary screen's mode: width, height, refresh rate, and the highest refresh rate it
/// offers at that resolution.
fn display_mode() -> (u32, u32, u32, u32) {
    unsafe {
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 {
            return (0, 0, 0, 0);
        }
        let (w, h, hz) = (dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency);
        let mut top = hz;
        let mut i = 0u32;
        loop {
            let mut m: DEVMODEW = std::mem::zeroed();
            m.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(std::ptr::null(), i, &mut m) == 0 || i > 2000 {
                break;
            }
            if m.dmPelsWidth == w && m.dmPelsHeight == h {
                top = top.max(m.dmDisplayFrequency);
            }
            i += 1;
        }
        (w, h, hz, top)
    }
}

/// The graphics adapter that drives the primary screen: the NVIDIA GPU in Discrete GPU mode,
/// the Intel graphics in Hybrid mode.
fn display_adapter() -> Result<String, String> {
    unsafe {
        for i in 0..16u32 {
            let mut d: DISPLAY_DEVICEW = std::mem::zeroed();
            d.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) == 0 {
                break;
            }
            if d.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0 {
                let name = from_wide(&d.DeviceString).trim().to_string();
                return if name.is_empty() { Err("Windows did not name it".into()) } else { Ok(name) };
            }
        }
    }
    Err("Windows did not report a primary display adapter".into())
}

fn reg_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (p, n) = (wide(path), wide(name));
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as *mut _, &mut size) };
    (r == 0).then_some(v)
}

fn reg_sz(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (p, n) = (wide(path), wide(name));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r != 0 {
        return None;
    }
    buf.truncate((size as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&buf))
}

/// Windows keeps some of these lists as plain text (REG_SZ) too. A missing value is an empty list.
fn reg_multi(root: HKEY, path: &str, name: &str) -> Result<Vec<String>, String> {
    let (p, n) = (wide(path), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_MULTI_SZ | RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r == ERROR_FILE_NOT_FOUND {
        return Ok(Vec::new());
    }
    if r != 0 {
        return Err(format!("Windows did not report it (error {r})"));
    }
    buf.truncate(size as usize / 2);
    Ok(buf.split(|&c| c == 0).map(String::from_utf16_lossy).filter(|s| !s.is_empty()).collect())
}

/// Whether Windows runs its "Memory Compression" process. That process, like "Registry", is
/// a minimal process; if "Registry" is not listed either, the list cannot tell.
fn memory_compression_seen() -> Option<bool> {
    let names = process_names()?;
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    if has("Memory Compression") {
        Some(true)
    } else if has("Registry") {
        Some(false)
    } else {
        None
    }
}

fn process_names() -> Option<Vec<String>> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return None;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut out = Vec::new();
        let mut ok = Process32FirstW(snap, &mut pe) != 0;
        while ok {
            out.push(from_wide(&pe.szExeFile));
            ok = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
        Some(out)
    }
}

/// The active power plan, by its Windows name when it is one of Windows' own.
fn power_plan() -> Result<String, String> {
    let mut g: *mut windows_sys::core::GUID = std::ptr::null_mut();
    let r = unsafe { PowerGetActiveScheme(std::ptr::null_mut(), &mut g) };
    if r != 0 || g.is_null() {
        return Err(format!("Windows did not report it ({r})"));
    }
    let id = unsafe { *g };
    unsafe { windows_sys::Win32::Foundation::LocalFree(g as _) };
    let text = crate::policy::display_timeout::guid_text(id.data1, id.data2, id.data3, id.data4);
    Ok(match text.as_str() {
        "381b4222-f694-41f0-9685-ff5bb260df2e" => "Balanced".to_string(),
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c" => "High performance".to_string(),
        "a1841308-3541-4fab-bc81-f71556f20b4a" => "Power saver".to_string(),
        "e9a42b02-d5df-448d-aa00-03f14749eb61" => "Ultimate Performance".to_string(),
        _ => format!("Custom plan {text}"),
    })
}

/// Battery wear from the battery driver: full charge against design capacity (mWh).
fn battery_capacity() -> Result<String, String> {
    match crate::win::battery::capacity()? {
        Some(c) => battery(c.designed, c.full, c.cycles),
        None => Ok("No battery".into()),
    }
}

/// This program's own use since it started: CPU time, run time (ms), and private memory.
pub fn own_use() -> (u64, u64, u64) {
    unsafe {
        let p = GetCurrentProcess();
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        let ft = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        let (mut cpu, mut run) = (0, 0);
        if GetProcessTimes(p, &mut c, &mut e, &mut k, &mut u) != 0 {
            cpu = (ft(&k) + ft(&u)) / 10_000;
            let mut now: FILETIME = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now);
            run = ft(&now).saturating_sub(ft(&c)) / 10_000;
        }
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // Private memory; where it is not filled in (Wine), the commit charge or the working set.
        let private = if K32GetProcessMemoryInfo(p, &mut m as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS, m.cb) != 0 {
            [m.PrivateUsage, m.PagefileUsage, m.WorkingSetSize].into_iter().find(|&v| v > 0).unwrap_or(0) as u64
        } else {
            0
        };
        (cpu, run, private)
    }
}

/// The processor threads Windows runs (the test build: the stand-in i7-13700H's 20).
pub fn cpu_threads() -> u32 {
    #[cfg(feature = "fakedev")]
    if std::path::Path::new(r"C:\fakedev\cpu.txt").exists() {
        return 20;
    }
    unsafe { windows_sys::Win32::System::Threading::GetActiveProcessorCount(0xffff) }
}

/// Where your saved setup is kept.
pub fn baseline_path() -> PathBuf {
    crate::win::app::root().join("setup-baseline.json")
}

/// Test build only (feature "fakedev", for Wine, which has no NVIDIA driver or battery):
/// C:\fakedev\setup.txt replaces facts, one per line as "key|shown|compared" (compared
/// empty: as shown; "-": information only).
#[cfg(feature = "fakedev")]
fn fake_facts(f: &mut [Fact]) {
    let Ok(text) = std::fs::read_to_string(r"C:\fakedev\setup.txt") else { return };
    for line in text.lines() {
        let p: Vec<&str> = line.trim_end_matches('\r').split('|').collect();
        if p.len() != 3 {
            continue;
        }
        if let Some(x) = f.iter_mut().find(|x| x.key == p[0]) {
            x.shown = Ok(p[1].to_string());
            x.compared = match p[2] {
                "-" => None,
                "" => Some(p[1].to_string()),
                c => Some(c.to_string()),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_read_from_both_registry_text_types() {
        // ProductName is plain text (REG_SZ) on every Windows; BootExecute is a list (REG_MULTI_SZ).
        let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        assert_eq!(reg_multi(HKEY_LOCAL_MACHINE, nt, "ProductName").unwrap().len(), 1);
        assert!(reg_multi(HKEY_LOCAL_MACHINE, nt, "NoSuchValue").unwrap().is_empty());
        assert!(!reg_multi(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager", "BootExecute").unwrap().is_empty());
        let list = reg_multi(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management", "PagingFiles").unwrap();
        println!("page file: {:?}", page_file(&list));
    }
}
