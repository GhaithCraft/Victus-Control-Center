//! Installing and removing Victus Pointer Guard 12 (feature "setup"), as the Go setup did
//! (setup.go, uninstall.go, common.go), with the same names so 12.0.0 replaces 11.x in place:
//! - %ProgramFiles%\Victus Pointer Guard: VictusPointerGuardV11.exe and Uninstall.exe,
//! - Start menu (all users)\Victus Pointer Guard: the program, Emergency Restore (--restore)
//!   and the uninstaller,
//! - the scheduled task VictusPointerGuardV11 (at sign-in, user privileges, --startup),
//! - HKLM\...\Uninstall\VictusPointerGuardV11 (Installed apps).
//!
//! The settings and logs in %LOCALAPPDATA%\VictusPointerGuardV11 are never touched.
//! Setup also removes the per-user Victus Dashboard preview (0.1.x), which 12 replaces.

use crate::setup_scene::VERSION;
use crate::win::sys::{errno, from_wide, io_text, last_error, wide, wide_path, Handle};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::core::{GUID, HRESULT, PWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DONT_VERIFY};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, SW_SHOWNORMAL, WM_CLOSE, WM_COMMAND};

pub const PRODUCT: &str = "Victus Pointer Guard";
pub const EXE_NAME: &str = "VictusPointerGuardV11.exe";
pub const UNINSTALL_EXE: &str = "Uninstall.exe";
pub const TASK_NAME: &str = "VictusPointerGuardV11";
const REG_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\VictusPointerGuardV11";
/// The program's window class (src/win/window.rs; also the Go program's).
const APP_CLASS: &str = "VictusPointerGuardV11Window";
/// The program's Exit completely command (Go's idExit), accepted from setup.
const ID_EXIT: usize = 104;
const LINKS: [&str; 5] = [
    "Victus Pointer Guard.lnk",
    "Emergency Restore.lnk",
    "Uninstall Victus Pointer Guard.lnk",
    "Victus Monitor.lnk",
    "Victus Safe Mode.lnk",
];

const FOLDERID_PROGRAM_FILES: GUID = GUID::from_u128(0x905e63b6_c1bf_494e_b29c_65b732d3d21a);
const FOLDERID_COMMON_PROGRAMS: GUID = GUID::from_u128(0x0139d44e_6afe_49f2_8690_3dafcae6ffb8);
const FOLDERID_LOCAL_APPDATA: GUID = GUID::from_u128(0xf1b32785_6fba_4fcf_9d55_7b8e7f157091);
const FOLDERID_PROGRAMS: GUID = GUID::from_u128(0xa77f5d77_2e2b_44c3_a6a2_aba601054a51);
const FOLDERID_DESKTOP: GUID = GUID::from_u128(0xb4bfcc3a_db2c_424c_b029_7fe99a87c641);
const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_ISHELLLINKW: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_IPERSISTFILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

/// The files setup carries.
#[derive(Clone, Copy)]
pub struct Payload {
    pub app: &'static [u8],
    pub uninstaller: &'static [u8],
}

/// Why the work stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// Victus Pointer Guard (11.x or 12.x) is running: the wizard offers to close it.
    Running,
    Failed(String),
}

impl From<String> for Stop {
    fn from(s: String) -> Stop {
        Stop::Failed(s)
    }
}

// ---------------------------------------------------------------- elevation (Go: elevate)

/// The current user's SID as text ("S-1-5-21-...").
pub fn sid() -> Result<String, String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(errno(last_error()));
        }
        let token = Handle(token);
        let mut buf = vec![0u64; 128];
        let mut n = 0u32;
        if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut n) == 0 {
            return Err(errno(last_error()));
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text: PWSTR = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(errno(last_error()));
        }
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        Ok(s)
    }
}

/// Runs elevated as the same Windows account: when not elevated, starts itself with "runas"
/// and returns Ok(false) (this process then ends). The sign-in task is registered for that
/// account, so a different administrator account is refused.
pub fn elevate() -> Result<bool, String> {
    let id = sid()?;
    let admin = unsafe { IsUserAnAdmin() } != 0;
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && (args.len() != 3 || args[1] != "--elevated" || args[2] != id || !admin) {
        return Err("Please use the same administrator account to install or remove the app.".into());
    }
    if admin {
        return Ok(true);
    }
    let exe = std::env::current_exe().map_err(|e| io_text(&e))?;
    let (verb, file, params) = (wide("runas"), wide_path(&exe), wide(&format!("--elevated {id}")));
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL) };
    if (r as isize) <= 32 {
        return Err("Administrator permission was not granted.".into());
    }
    Ok(false)
}

// ---------------------------------------------------------------- folders

fn known_folder(id: &GUID) -> Result<PathBuf, String> {
    unsafe {
        let mut p: PWSTR = null_mut();
        let hr = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut p);
        let out = if hr >= 0 && !p.is_null() {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            Ok(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))))
        } else {
            Err(format!("Windows folder unavailable: 0x{:x}", hr as u32))
        };
        if !p.is_null() {
            CoTaskMemFree(p as *const c_void);
        }
        out
    }
}

/// The install folder and the Start menu folder (all users).
pub fn paths() -> Result<(PathBuf, PathBuf), String> {
    Ok((known_folder(&FOLDERID_PROGRAM_FILES)?.join(PRODUCT), known_folder(&FOLDERID_COMMON_PROGRAMS)?.join(PRODUCT)))
}

// ---------------------------------------------------------------- tools and processes

/// Runs a Windows tool from System32 without a window; Go's cmd().
fn cmd(name: &str, args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(crate::win::sys::system32(name))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{name}: {}", io_text(&e)))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        return Err(format!("{name}: exit status {}\n{}", out.status.code().unwrap_or(-1), text.trim()));
    }
    Ok(text)
}

fn running_processes() -> Result<Vec<String>, String> {
    unsafe {
        let Some(snap) = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else {
            return Err(errno(last_error()));
        };
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut out = Vec::new();
        let mut ok = Process32FirstW(snap.0, &mut pe);
        while ok != 0 {
            out.push(from_wide(&pe.szExeFile).to_lowercase());
            ok = Process32NextW(snap.0, &mut pe);
        }
        let e = last_error();
        if e != ERROR_NO_MORE_FILES {
            return Err(errno(e));
        }
        Ok(out)
    }
}

/// Go's ensureIdle: no guard version running (11.x and 12.x: Stop::Running, so the wizard
/// can offer to close it) and no recovery state left by any version.
pub fn ensure_idle() -> Result<(), Stop> {
    let running = running_processes()?;
    if running.iter().any(|n| n == "victuspointerguardv11.exe") {
        return Err(Stop::Running);
    }
    for v in 6..=10 {
        if running.iter().any(|n| *n == format!("victuspointerguardv{v}.exe")) {
            return Err(Stop::Failed(
                "Close all running guard versions first: Ctrl+Alt+F12, then Exit completely. Wait for recovery to finish.".into(),
            ));
        }
    }
    let local = known_folder(&FOLDERID_LOCAL_APPDATA)?;
    for v in 6..=11 {
        for name in ["pending.json", "active_guard.json"] {
            let p = local.join(format!("VictusPointerGuardV{v}")).join(name);
            match std::fs::metadata(&p) {
                Ok(_) => {
                    return Err(Stop::Failed(format!(
                        "Recovery state exists in V{v}. Restore the mouse in that version before continuing.\n{}",
                        p.display()
                    )))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(Stop::Failed(io_text(&e))),
            }
        }
    }
    Ok(())
}

/// Asks the running program to exit the way its Exit completely button does (it restores a
/// game session's CPU settings first and lets a guard finish), and waits for it to end.
pub fn close_app() -> Result<(), String> {
    let class = wide(APP_CLASS);
    for _ in 0..3 {
        unsafe {
            let h = FindWindowW(class.as_ptr(), null());
            if h.is_null() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            let process = Handle::new(OpenProcess(PROCESS_SYNCHRONIZE, 0, pid));
            PostMessageW(h, WM_COMMAND, ID_EXIT, 0);
            match process {
                Some(p) if WaitForSingleObject(p.0, 20_000) != WAIT_OBJECT_0 => {
                    return Err("Victus Pointer Guard did not close. Open it from the notification area, choose Exit completely and follow its message, then choose Try again.".into());
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_secs(3)),
            }
        }
    }
    // Its recovery worker (same file name, no window) may still be restoring a mouse: that
    // takes up to about 20 s. A program starting or ending without its window waits too.
    for _ in 0..80 {
        if !running_processes()?.iter().any(|n| n == "victuspointerguardv11.exe") {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("Victus Pointer Guard is still running. Open it from the notification area, choose Exit completely, then choose Try again.".into())
}

// ---------------------------------------------------------------- the sign-in task

fn task_exists(name: &str) -> bool {
    cmd("schtasks.exe", &["/Query", "/TN", name]).is_ok()
}

/// Disables the sign-in tasks of versions 6 to 10.
fn disable_old() -> Result<(), String> {
    for i in 6..=10 {
        let n = format!("VictusPointerGuardV{i}");
        if task_exists(&n) {
            cmd("schtasks.exe", &["/Change", "/TN", &n, "/DISABLE"])?;
        }
    }
    Ok(())
}

pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&#34;").replace('\'', "&#39;")
}

/// The task's definition, as the Go setup wrote it.
pub fn task_xml(sid: &str, base: &Path) -> String {
    let exe = base.join(EXE_NAME);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Starts Victus Pointer Guard idle at sign-in. Does not turn off the screen automatically.</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{id}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{id}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>false</StartWhenAvailable><AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>
<Actions Context="Author"><Exec><Command>{cmd}</Command><Arguments>--startup</Arguments><WorkingDirectory>{dir}</WorkingDirectory></Exec></Actions></Task>"#,
        id = xml_escape(sid),
        cmd = xml_escape(&exe.to_string_lossy()),
        dir = xml_escape(&base.to_string_lossy())
    )
}

fn register_task(base: &Path, startup: bool) -> Result<(), String> {
    if !startup {
        return remove_task();
    }
    let xml = task_xml(&sid()?, base);
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let file = std::env::temp_dir().join(format!("VPG-task-{}.xml", std::process::id()));
    std::fs::write(&file, bytes).map_err(|e| io_text(&e))?;
    let r = cmd("schtasks.exe", &["/Create", "/TN", TASK_NAME, "/XML", &file.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&file);
    r.map(|_| ())
}

fn remove_task() -> Result<(), String> {
    if !task_exists(TASK_NAME) {
        return Ok(());
    }
    cmd("schtasks.exe", &["/Delete", "/TN", TASK_NAME, "/F"]).map(|_| ())
}

// ---------------------------------------------------------------- Installed apps

enum RegValue<'a> {
    Text(&'a str),
    Number(u32),
}

fn open_key(root: HKEY, key: &str, access: u32) -> Option<HKEY> {
    let k = wide(key);
    let mut h: HKEY = null_mut();
    (unsafe { RegOpenKeyExW(root, k.as_ptr(), 0, access, &mut h) } == ERROR_SUCCESS).then_some(h)
}

fn reg_text(root: HKEY, key: &str, name: &str, view: u32) -> Option<String> {
    let h = open_key(root, key, KEY_QUERY_VALUE | view)?;
    let n = wide(name);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let mut typ = 0u32;
    let r = unsafe { RegQueryValueExW(h, n.as_ptr(), null(), &mut typ, buf.as_mut_ptr().cast(), &mut size) };
    unsafe { RegCloseKey(h) };
    (r == ERROR_SUCCESS && (typ == REG_SZ || typ == REG_EXPAND_SZ)).then(|| from_wide(&buf[..(size as usize / 2).min(buf.len())]))
}

/// The version recorded by a previous install (11.x or 12.x), if any.
pub fn installed_version() -> Option<String> {
    reg_text(HKEY_LOCAL_MACHINE, REG_KEY, "DisplayVersion", KEY_WOW64_64KEY)
}

fn register_app(base: &Path, size_kb: u32) -> Result<(), String> {
    let exe = base.join(EXE_NAME);
    let location = base.display().to_string();
    let icon = format!("{},0", exe.display());
    let uninstall = format!("\"{}\"", base.join(UNINSTALL_EXE).display());
    let values = [
        ("DisplayName", RegValue::Text(PRODUCT)),
        ("DisplayVersion", RegValue::Text(VERSION)),
        ("Publisher", RegValue::Text(PRODUCT)),
        ("InstallLocation", RegValue::Text(&location)),
        ("DisplayIcon", RegValue::Text(&icon)),
        ("UninstallString", RegValue::Text(&uninstall)),
        ("NoModify", RegValue::Number(1)),
        ("NoRepair", RegValue::Number(1)),
        ("EstimatedSize", RegValue::Number(size_kb)),
    ];
    unsafe {
        let k = wide(REG_KEY);
        let mut key: HKEY = null_mut();
        let r = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            k.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            null(),
            &mut key,
            null_mut(),
        );
        if r != ERROR_SUCCESS {
            return Err(format!("Windows refused the Installed apps entry: {}", errno(r)));
        }
        let mut result = Ok(());
        for (name, value) in values {
            let n = wide(name);
            let r = match value {
                RegValue::Text(s) => {
                    let w = wide(s);
                    RegSetValueExW(key, n.as_ptr(), 0, REG_SZ, w.as_ptr().cast(), (w.len() * 2) as u32)
                }
                RegValue::Number(v) => RegSetValueExW(key, n.as_ptr(), 0, REG_DWORD, (&v as *const u32).cast(), 4),
            };
            if r != ERROR_SUCCESS {
                result = Err(format!("Could not write {name} in the Installed apps entry: {}", errno(r)));
                break;
            }
        }
        RegCloseKey(key);
        result
    }
}

fn delete_key(root: HKEY, key: &str, view: u32) -> Result<(), String> {
    let k = wide(key);
    match unsafe { RegDeleteKeyExW(root, k.as_ptr(), view, 0) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        r => Err(format!("Could not remove {key}: {}", errno(r))),
    }
}

// ---------------------------------------------------------------- shortcuts

/// A COM interface pointer, released when dropped.
struct Com(*mut c_void);

impl Com {
    /// The function in slot `i` of the object's vtable.
    unsafe fn slot<F: Copy>(&self, i: usize) -> F {
        let vtable = *(self.0 as *const *const usize);
        std::mem::transmute_copy(&*vtable.add(i))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = self.slot(2);
            release(self.0);
        }
    }
}

fn check(hr: HRESULT) -> Result<(), String> {
    if hr < 0 {
        Err(format!("Windows Shell error 0x{:08x}", hr as u32))
    } else {
        Ok(())
    }
}

// IShellLinkW slots: 0-2 IUnknown, 7 SetDescription, 9 SetWorkingDirectory, 11 SetArguments,
// 17 SetIconLocation, 20 SetPath. IPersistFile: 6 Save. (Go 11.x used slot 10, GetArguments,
// for the arguments, so its Emergency Restore shortcut had no --restore.)
type SetText = unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT;
type QueryInterface = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Save = unsafe extern "system" fn(*mut c_void, *const u16, BOOL) -> HRESULT;

fn shortcut(link: &Path, target: &Path, args: &str, dir: &Path, about: &str) -> Result<(), String> {
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let result = (|| {
            let mut obj = null_mut();
            check(CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_ISHELLLINKW, &mut obj))?;
            let shell_link = Com(obj);
            let (t, d, a, about) = (wide_path(target), wide_path(dir), wide(args), wide(about));
            check(shell_link.slot::<SetText>(20)(obj, t.as_ptr()))?;
            check(shell_link.slot::<SetText>(9)(obj, d.as_ptr()))?;
            check(shell_link.slot::<SetText>(11)(obj, a.as_ptr()))?;
            check(shell_link.slot::<SetText>(7)(obj, about.as_ptr()))?;
            let mut pf = null_mut();
            check(shell_link.slot::<QueryInterface>(0)(obj, &IID_IPERSISTFILE, &mut pf))?;
            let persist = Com(pf);
            let l = wide_path(link);
            check(persist.slot::<Save>(6)(pf, l.as_ptr(), 1))
        })();
        if init >= 0 {
            CoUninitialize();
        }
        result
    }
}

// ---------------------------------------------------------------- files

/// Writes next to the target and moves it over the target (Go's writeAtomic in common.go).
fn write_atomic(p: &Path, data: &[u8]) -> Result<(), String> {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = p.with_file_name(format!(".vpg-{}-{name}.tmp", std::process::id()));
    std::fs::write(&tmp, data).map_err(|e| format!("Could not write {name}: {}", io_text(&e)))?;
    let (from, to) = (wide_path(&tmp), wide_path(p));
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } == 0 {
        let e = errno(last_error());
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Could not replace {name}: {e}"));
    }
    Ok(())
}

fn remove(p: &Path) -> Result<(), String> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not remove {}: {}", p.display(), io_text(&e))),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------- the dashboard preview

/// Removes the per-user Victus Dashboard preview (0.1.x), which this version replaces: its
/// window is closed, then its files, shortcuts and Installed apps entry are removed. Problems
/// here never stop the install.
pub fn remove_dashboard() -> Vec<String> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\VictusDashboardRust";
    let mut notes = Vec::new();
    let class = wide("VictusDashboardRust");
    unsafe {
        let h = FindWindowW(class.as_ptr(), null());
        if !h.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            let process = Handle::new(OpenProcess(PROCESS_SYNCHRONIZE, 0, pid));
            PostMessageW(h, WM_CLOSE, 0, 0);
            if let Some(p) = process {
                WaitForSingleObject(p.0, 5000);
            }
        }
    }
    let folder = reg_text(HKEY_CURRENT_USER, KEY, "InstallLocation", 0)
        .map(PathBuf::from)
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == "Victus Dashboard"))
        .or_else(|| known_folder(&FOLDERID_LOCAL_APPDATA).ok().map(|l| l.join("Programs").join("Victus Dashboard")));
    let mut found = open_key(HKEY_CURRENT_USER, KEY, KEY_QUERY_VALUE).map(|h| unsafe { RegCloseKey(h) }).is_some();
    if let Some(f) = &folder {
        for name in ["VictusDashboard.exe", "Uninstall.exe", "VictusDashboard.ico"] {
            let p = f.join(name);
            if p.exists() {
                found = true;
                if let Err(e) = remove(&p) {
                    notes.push(e);
                }
            }
        }
        let _ = std::fs::remove_dir(f); // only if nothing else is in it
    }
    for id in [FOLDERID_PROGRAMS, FOLDERID_DESKTOP] {
        if let Ok(dir) = known_folder(&id) {
            let link = dir.join("Victus Dashboard.lnk");
            if link.exists() {
                found = true;
                if let Err(e) = remove(&link) {
                    notes.push(e);
                }
            }
        }
    }
    if let Err(e) = delete_key(HKEY_CURRENT_USER, KEY, 0) {
        notes.push(e);
    }
    if let Ok(dir) = std::fs::read_dir(std::env::temp_dir()) {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("VictusDashboard-uninstall-") && name.ends_with(".exe") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if found && notes.is_empty() {
        notes.push("The Victus Dashboard preview was removed.".into());
    }
    notes
}

// ---------------------------------------------------------------- install and uninstall

/// Go's install(): with `close` the running program is asked to exit first.
pub fn install(p: &Payload, startup: bool, close: bool) -> Result<(), Stop> {
    match ensure_idle() {
        Err(Stop::Running) if close => close_app()?,
        other => other?,
    }
    let (base, menu) = paths()?;
    disable_old()?;
    // Check again in case an older task was launched just before it was disabled.
    ensure_idle()?;
    for dir in [&base, &menu] {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {}", dir.display(), io_text(&e)))?;
    }
    write_atomic(&base.join(EXE_NAME), p.app)?;
    write_atomic(&base.join(UNINSTALL_EXE), p.uninstaller)?;
    let target = base.join(EXE_NAME);
    shortcut(&menu.join(LINKS[0]), &target, "", &base, "USB mouse sleep guard and CPU profiles")?;
    shortcut(
        &menu.join(LINKS[3]),
        &target,
        "--monitor",
        &base,
        "Read-only V15 activity and session dashboard",
    )?;
    shortcut(&menu.join(LINKS[4]), &target, "--safe", &base, "Start without game automation")?;
    shortcut(&menu.join(LINKS[1]), &target, "--restore", &base, "Restores a mouse the guard switched off")?;
    shortcut(&menu.join(LINKS[2]), &base.join(UNINSTALL_EXE), "", &base, "Uninstall Victus Pointer Guard")?;
    register_task(&base, startup)?;
    register_app(&base, ((p.app.len() + p.uninstaller.len()) / 1024) as u32)?;
    // Retire the legacy PowerShell remover only after the native entry is registered.
    for v in [9, 10] {
        let old = format!("VictusPointerGuardV{v}");
        remove(&base.join(format!("{old}.exe")))?;
        delete_key(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{old}"), KEY_WOW64_64KEY)?;
    }
    for obsolete in ["Uninstall.ps1", "README_AR.md"] {
        remove(&base.join(obsolete))?;
    }
    remove_dashboard();
    Ok(())
}

/// Ask the interactive desktop shell to open the installed Start menu link.
/// The Go setup ran the sign-in task instead, which started the program hidden.
pub fn launch() -> Result<(), String> {
    let (base, menu) = paths()?;
    let explorer = known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Windows)?.join("explorer.exe");
    let (verb, file, dir) = (wide("open"), wide_path(&explorer), wide_path(&base));
    let link = wide(&format!("\"{}\"", menu.join(LINKS[0]).display()));
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), link.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL) };
    if (r as isize) <= 32 {
        return Err("Could not launch the app; open it from Start.".into());
    }
    Ok(())
}

/// Go's uninstall(): returns whether the uninstaller's own file is removed at the next restart.
pub fn uninstall(close: bool) -> Result<bool, Stop> {
    match ensure_idle() {
        Err(Stop::Running) if close => close_app()?,
        other => other?,
    }
    let local = known_folder(&FOLDERID_LOCAL_APPDATA)?;
    if ["rtss-session.json", "rtss-temporary-v15.json"]
        .iter()
        .any(|p| local.join("VictusPointerGuardV11").join(p).exists())
    {
        return Err(Stop::Failed(
            "RTSS restore pending. Start Control Center with RTSS installed and exit again before uninstalling.".into(),
        ));
    }
    if local.join("VictusPointerGuardV11").join("auto-cpu-session.json").exists() {
        return Err(Stop::Failed(
            "CPU recovery is pending. Start Control Center, disable Auto, restore the saved profile, then exit before uninstalling.".into(),
        ));
    }
    let (base, menu) = paths()?;
    remove_task()?;
    ensure_idle()?;
    for n in [EXE_NAME, "README_AR.md", "Uninstall.ps1"] {
        remove(&base.join(n))?;
    }
    for n in LINKS {
        remove(&menu.join(n))?;
    }
    // Do not remove unrelated user files or folders.
    let _ = std::fs::remove_dir(&menu);
    delete_key(HKEY_LOCAL_MACHINE, REG_KEY, KEY_WOW64_64KEY)?;
    let me = base.join(UNINSTALL_EXE);
    if remove(&me).is_ok() {
        let _ = std::fs::remove_dir(&base);
        return Ok(false);
    }
    // Rename the running file first, so a later reinstall is not affected.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let cleanup = base.join(format!("Uninstall-cleanup-{nanos}.exe"));
    let target = if std::fs::rename(&me, &cleanup).is_ok() { cleanup } else { me };
    let t = wide_path(&target);
    if unsafe { MoveFileExW(t.as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) } == 0 {
        return Err(Stop::Failed(format!("App removed, but uninstaller could not be deleted: {}", errno(last_error()))));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_definition() {
        let x = task_xml("S-1-5-21-1", Path::new(r"C:\Program Files\Victus Pointer Guard"));
        assert!(x.contains(r"<Command>C:\Program Files\Victus Pointer Guard\VictusPointerGuardV11.exe</Command><Arguments>--startup</Arguments>"));
        assert!(x.contains("<UserId>S-1-5-21-1</UserId>") && x.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert_eq!(xml_escape(r#"a&b<c>"d'"#), "a&amp;b&lt;c&gt;&#34;d&#39;");
    }
}
