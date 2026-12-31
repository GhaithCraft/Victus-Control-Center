//! Reads the driver profiles that NVIDIA App edits, through nvapi64.dll. Nothing is saved back.
//! Only while no listed game runs: a driver call can stall a frame.

use crate::policy::nvidia::Nvidia;
use crate::win::builtin::Library;
use crate::win::sys::system32;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::null_mut;

type Ptr = *mut c_void;
type Query = unsafe extern "C" fn(u32) -> Ptr;

// NVAPI functions have no exported names, only these numbers (nvapi_interface.h).
const INITIALIZE: u32 = 0x0150_E828;
const UNLOAD: u32 = 0xD22B_DD7E;
const CREATE: u32 = 0x0694_D52E;
const DESTROY: u32 = 0xDAD9_CFF8;
const LOAD: u32 = 0x375D_BD6B;
const GLOBAL: u32 = 0x617B_FF9F;
const FIND_APP: u32 = 0xEEE5_66B2;
const GET: u32 = 0x73BF_8338;

const MAX_FPS: u32 = 0x1083_5002;
const VSYNC: u32 = 0x00A8_79CF;
const POWER: u32 = 0x1057_EB71;

const APP_NOT_FOUND: i32 = -166;
const SETTING_NOT_FOUND: i32 = -160;

/// NVDRS_SETTING_V1: version, name[2048], id, type, location, two flags, then the predefined and
/// the current value of 4100 bytes each.
const SETTING_BYTES: usize = 12_320;
const CURRENT_AT: usize = 8_220;
/// NVDRS_APPLICATION_V4: version, flag, four names[2048], flags, command line[2048].
const APP_BYTES: usize = 20_492;

struct Session {
    query: Query,
    h: Ptr,
    _lib: Library,
}
impl Session {
    unsafe fn call(query: Query, id: u32, args: &[Ptr]) -> Result<i32, String> {
        let f = query(id);
        if f.is_null() {
            return Err(format!("function {id:#x} is missing"));
        }
        use std::mem::transmute;
        Ok(match *args {
            [] => transmute::<Ptr, unsafe extern "C" fn() -> i32>(f)(),
            [a] => transmute::<Ptr, unsafe extern "C" fn(Ptr) -> i32>(f)(a),
            [a, b] => transmute::<Ptr, unsafe extern "C" fn(Ptr, Ptr) -> i32>(f)(a, b),
            [a, b, c, d] => transmute::<Ptr, unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr) -> i32>(f)(a, b, c, d),
            _ => return Err("unsupported call".into()),
        })
    }
    fn ok(what: &str, r: Result<i32, String>) -> Result<(), String> {
        match r? {
            0 => Ok(()),
            e => Err(format!("{what} failed ({e})")),
        }
    }
    fn open() -> Result<Self, String> {
        let lib = Library::load(&system32("nvapi64.dll")).ok_or("nvapi64.dll was not found")?;
        let f = lib.proc("nvapi_QueryInterface").ok_or("nvapi64.dll has no query function")?;
        let query = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(f) };
        unsafe {
            Self::ok("start", Self::call(query, INITIALIZE, &[]))?;
            // From here Drop ends what was started.
            let mut s = Session { query, h: null_mut(), _lib: lib };
            let mut h: Ptr = null_mut();
            Self::ok("session", Self::call(query, CREATE, &[&mut h as *mut Ptr as Ptr]))?;
            s.h = h;
            Self::ok("load", Self::call(query, LOAD, &[h]))?;
            Ok(s)
        }
    }
    unsafe fn value(&self, profile: Ptr, id: u32) -> Result<Option<u32>, String> {
        let mut b = vec![0u32; SETTING_BYTES / 4];
        b[0] = SETTING_BYTES as u32 | 1 << 16;
        match Self::call(self.query, GET, &[self.h, profile, id as usize as Ptr, b.as_mut_ptr() as Ptr])? {
            0 => Ok(Some(b[CURRENT_AT / 4])),
            SETTING_NOT_FOUND => Ok(None),
            e => Err(format!("setting {id:#x} failed ({e})")),
        }
    }
    fn game(&self, name: &str) -> Result<Nvidia, String> {
        // The driver reads a buffer of 2048 characters.
        let mut wide: Vec<u16> = name.encode_utf16().take(2047).collect();
        wide.resize(2048, 0);
        let mut app = vec![0u32; APP_BYTES / 4];
        app[0] = APP_BYTES as u32 | 4 << 16;
        let mut p: Ptr = null_mut();
        let to = &mut p as *mut Ptr as Ptr;
        unsafe {
            match Self::call(self.query, FIND_APP, &[self.h, wide.as_mut_ptr() as Ptr, to, app.as_mut_ptr() as Ptr])? {
                0 => {}
                // No profile of its own, so the game follows the global one.
                APP_NOT_FOUND => Self::ok("global profile", Self::call(self.query, GLOBAL, &[self.h, to]))?,
                e => return Err(format!("profile search failed ({e})")),
            }
            Ok(Nvidia::new(self.value(p, MAX_FPS)?, self.value(p, VSYNC)?, self.value(p, POWER)?))
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            if !self.h.is_null() {
                let _ = Self::call(self.query, DESTROY, &[self.h]);
            }
            let _ = Self::call(self.query, UNLOAD, &[]);
        }
    }
}

/// Stands for every game without a reading yet: no program has this name, so the driver answers
/// with the global profile.
pub const OTHERS: &str = "all other games";

pub fn read(games: &[String]) -> Result<BTreeMap<String, Nvidia>, String> {
    let s = Session::open()?;
    games.iter().chain([&OTHERS.to_string()]).map(|g| Ok((g.clone(), s.game(g)?))).collect()
}

#[cfg(test)]
mod tests {
    /// Reads this PC's driver: cargo test --lib -- --ignored nvidia --nocapture
    #[test]
    #[ignore]
    fn this_pc() {
        let games = ["ghostoftsushima.exe", "rdr2.exe", "farcry5.exe", "victus-unknown-game.exe"].map(String::from);
        let t = std::time::Instant::now();
        println!("{:?} in {:?}", super::read(&games), t.elapsed());
    }
}
