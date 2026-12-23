//! RTSS SDK profile functions from the same, machine-installed copy as RTSS.exe.
//! Only load from canonical Program Files paths. No bundled DLL or global write.
//! The profiles are in Program Files, which Victus cannot write without administrator
//! rights: there a short elevated copy makes the one change. Journals stay with the caller.
use super::{
    app::root,
    guard_process::{elevates_silently, limit_request, privileged},
    sys::{last_error_text, now_ms, wide_path},
};
use crate::policy::limiter::{Edit, Limit, Profiles, EDIT_WAIT_MS};
use std::{
    ffi::{c_char, CString},
    fs,
    io::ErrorKind,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::*,
};
type Name = unsafe extern "system" fn(*const c_char);
type Prop = unsafe extern "system" fn(*const c_char, *mut u8, u32) -> i32;
type Update = unsafe extern "system" fn();
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Api {
    _module: Module,
    exe: PathBuf,
    dir: PathBuf,
    load: Name,
    save: Name,
    delete: Name,
    get: Prop,
    set: Prop,
    update: Update,
}
fn under(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = dir.join(name);
    let actual = fs::canonicalize(&p).map_err(|_| format!("{name} unavailable"))?;
    if !actual.as_os_str().eq_ignore_ascii_case(p.as_os_str()) {
        return Err(format!("Unexpected path for {name}"));
    }
    Ok(p)
}
impl Api {
    fn open(rtss: &str) -> Result<Self, String> {
        let exe = fs::canonicalize(rtss).map_err(|_| "RTSS unavailable")?;
        let dir = exe.parent().ok_or("RTSS folder missing")?;
        if !exe.as_os_str().eq_ignore_ascii_case(dir.join("RTSS.exe").as_os_str())
            || !super::game_tools::program_roots()
                .iter()
                .any(|p| dir.ancestors().any(|d| d.as_os_str().eq_ignore_ascii_case(p.as_os_str())))
        {
            return Err("RTSS outside a verified Program Files installation".into());
        }
        let profiles = under(dir, "Profiles")?;
        let dll = under(dir, "RTSSHooks64.dll")?;
        unsafe {
            let h = LoadLibraryExW(
                wide_path(&dll).as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if h.is_null() {
                return Err(format!("RTSS SDK unavailable ({})", last_error_text()));
            }
            let module = Module(h);
            macro_rules! sym {
                ($name:literal,$ty:ty) => {{
                    let p = GetProcAddress(h, concat!($name, "\0").as_ptr()).ok_or(concat!("RTSS lacks ", $name))?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(p)
                }};
            }
            Ok(Self {
                _module: module,
                exe: exe.clone(),
                dir: profiles,
                load: sym!("LoadProfile", Name),
                save: sym!("SaveProfile", Name),
                delete: sym!("DeleteProfile", Name),
                get: sym!("GetProfileProperty", Prop),
                set: sym!("SetProfileProperty", Prop),
                update: sym!("UpdateProfiles", Update),
            })
        }
    }
    fn get_number(&self, s: &[u8]) -> Option<u32> {
        let mut x = 0u32;
        (unsafe { (self.get)(s.as_ptr().cast(), (&mut x as *mut u32).cast(), 4) } != 0).then_some(x)
    }
    fn set_number(&self, s: &[u8], mut x: u32) -> Result<(), String> {
        if unsafe { (self.set)(s.as_ptr().cast(), (&mut x as *mut u32).cast(), 4) } == 0 {
            Err("RTSS rejected the limiter value".into())
        } else {
            Ok(())
        }
    }
}
impl Api {
    fn edit(&self, name: &str, edit: Edit) -> Result<(), String> {
        if privileged() {
            return self.edit_here(name, edit);
        }
        if !elevates_silently() {
            return Err("Windows asks for approval to change RTSS profiles".into());
        }
        let until = now_ms() + EDIT_WAIT_MS;
        match limit_request(&self.exe, name, &edit.text(), until) {
            Ok(true) => Ok(()),
            Ok(false) => Err("RTSS profile helper failed".into()),
            Err(e) => Err(format!("RTSS profile helper unavailable ({e})")),
        }
    }
    fn edit_here(&self, name: &str, edit: Edit) -> Result<(), String> {
        let game = CString::new(name).map_err(|_| "invalid profile")?;
        unsafe {
            match edit {
                Edit::Remove => (self.delete)(game.as_ptr()),
                Edit::Write(limit) => {
                    (self.load)(game.as_ptr());
                    if let Some(d) = limit.denominator {
                        self.set_number(DEN, d)?
                    }
                    self.set_number(FPS, limit.value)?;
                    (self.save)(game.as_ptr());
                }
            }
            (self.update)();
        }
        Ok(())
    }
}
/// The elevated side of `edit`: one change to one game's profile, then it exits.
pub(super) fn worker(rtss: &str, game: &str, edit: &str, until: &str) -> bool {
    if !privileged() {
        return false;
    }
    let result = Api::open(rtss).and_then(|api| {
        // Checked last, so a slow start cannot write after the caller gave up.
        let edit = Edit::parse(game, edit, until, now_ms()).ok_or("invalid or expired request")?;
        api.edit_here(game, edit)
    });
    if let Err(e) = &result {
        crate::logf!("RTSS profile helper: {e}");
    }
    result.is_ok()
}
const FPS: &[u8] = b"FramerateLimit\0";
const DEN: &[u8] = b"FramerateLimitDenominator\0";
impl Profiles for Api {
    fn file(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let p = self.dir.join(format!("{name}.cfg"));
        match fs::symlink_metadata(&p) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Ok(m) if m.is_file() && m.len() <= 128 * 1024 && m.file_attributes() & 0x400 == 0 => {
                fs::read(p).map(Some).map_err(|e| e.to_string())
            }
            _ => Err("RTSS profile path or size not supported".into()),
        }
    }
    fn read(&self, name: &str) -> Result<Limit, String> {
        let game = CString::new(name).map_err(|_| "invalid profile")?;
        unsafe {
            (self.load)(game.as_ptr());
        }
        Ok(Limit {
            value: self.get_number(FPS).ok_or("RTSS did not supply the old limit")?,
            denominator: self.get_number(DEN),
        })
    }
    fn write(&self, name: &str, value: Limit) -> Result<(), String> {
        self.edit(name, Edit::Write(value))
    }
    fn remove_created(&self, name: &str) -> Result<(), String> {
        self.edit(name, Edit::Remove)
    }
}
pub fn journal() -> PathBuf {
    root().join("rtss-session.json")
}
pub fn apply(rtss: &str, game: &str, fps: u32) -> Result<String, String> {
    crate::policy::limiter::apply(&Api::open(rtss)?, &journal(), game, fps)
}
pub fn restore(rtss: &str) -> Result<String, String> {
    if !journal().try_exists().map_err(|e| e.to_string())? {
        return Ok(String::new());
    }
    crate::policy::limiter::restore(&Api::open(rtss)?, &journal())
}

pub(super) fn temporary_path() -> PathBuf {
    root().join("rtss-temporary-v15.json")
}
pub fn temporary(rtss: &str, game: &str, base: u32, fps: u32) -> Result<String, String> {
    let api = Api::open(rtss)?;
    crate::policy::limiter::scoped(&api, &journal(), &temporary_path(), game, base, fps)
}
pub fn undo_temporary(rtss: &str) -> Result<String, String> {
    let p = temporary_path();
    if !p.try_exists().map_err(|e| e.to_string())? {
        return Ok(String::new());
    }
    crate::policy::limiter::restore(&Api::open(rtss)?, &p)
}
