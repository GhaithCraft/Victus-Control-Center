//! Windows' own sensors (builtin_sensors_windows.go): thermal zones and energy meters through
//! performance counters, and the RTX 4060 through the NVIDIA driver's nvml.dll. Both libraries
//! are loaded by absolute path, never through the search order, because this program runs
//! elevated. Opened only during a game session on Windows sensors (or one check), so an idle
//! dGPU is not woken.

use crate::policy::builtin_sensors::{empty_windows_sensors, WindowsSensors, WindowsZone};
use crate::win::sys::{system32, wide_path};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_NO_DATA: u32 = 0x8000_07D5;
const PDH_ITEM_SIZE: usize = 24; // PDH_FMT_COUNTERVALUE_ITEM_W on x64: name pointer, status, padding, double

/// A library loaded from an absolute path, freed on drop.
pub(super) struct Library(HMODULE);

impl Library {
    pub(super) fn load(path: &Path) -> Option<Library> {
        let p = wide_path(path);
        let h = unsafe { LoadLibraryExW(p.as_ptr(), std::ptr::null_mut(), 0) };
        (!h.is_null()).then_some(Library(h))
    }
    pub(super) fn proc(&self, name: &str) -> Option<unsafe extern "system" fn() -> isize> {
        let n: Vec<u8> = name.bytes().chain(Some(0)).collect();
        unsafe { GetProcAddress(self.0, n.as_ptr()) }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

type PdhOpenQuery = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
type PdhAddEnglishCounter = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
type PdhCollect = unsafe extern "system" fn(isize) -> u32;
type PdhFormattedArray = unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut c_void) -> u32;
type PdhClose = unsafe extern "system" fn(isize) -> u32;

struct PdhFns {
    open: PdhOpenQuery,
    add: PdhAddEnglishCounter,
    collect: PdhCollect,
    array: PdhFormattedArray,
    close: PdhClose,
}

/// Windows performance counters held open for one game session (or one check). English counter
/// paths (PdhAddEnglishCounter) work on every Windows display language.
pub struct PdhQuery {
    lib: Option<(Library, PdhFns)>,
    h: isize,
    zones: isize,
    energy: isize,
    perf: isize,
    precise: bool,
    zone_err: Option<String>,
    energy_err: Option<String>,
}

fn load_pdh() -> Result<(Library, PdhFns), String> {
    let path = system32("pdh.dll");
    let lib = Library::load(&path).ok_or_else(|| format!("Failed to load {}: {}", path.display(), crate::win::sys::last_error_text()))?;
    unsafe {
        let get = |n: &str| lib.proc(n).ok_or_else(|| format!("Failed to find {n} procedure in {}", path.display()));
        let fns = PdhFns {
            open: std::mem::transmute::<unsafe extern "system" fn() -> isize, PdhOpenQuery>(get("PdhOpenQueryW")?),
            add: std::mem::transmute::<unsafe extern "system" fn() -> isize, PdhAddEnglishCounter>(get("PdhAddEnglishCounterW")?),
            collect: std::mem::transmute::<unsafe extern "system" fn() -> isize, PdhCollect>(get("PdhCollectQueryData")?),
            array: std::mem::transmute::<unsafe extern "system" fn() -> isize, PdhFormattedArray>(get("PdhGetFormattedCounterArrayW")?),
            close: std::mem::transmute::<unsafe extern "system" fn() -> isize, PdhClose>(get("PdhCloseQuery")?),
        };
        Ok((lib, fns))
    }
}

fn utf16_at(b: &[u8], off: usize) -> String {
    if off >= b.len() {
        return String::new();
    }
    let mut u = Vec::new();
    let mut i = off;
    while i + 1 < b.len() && u.len() < 256 {
        let c = u16::from_le_bytes([b[i], b[i + 1]]);
        if c == 0 {
            break;
        }
        u.push(c);
        i += 2;
    }
    String::from_utf16_lossy(&u)
}

/// Every instance of one counter, formatted as doubles.
fn pdh_array(fns: &PdhFns, c: isize) -> Result<Vec<(String, f64)>, String> {
    unsafe {
        let (mut size, mut count) = (0u32, 0u32);
        let r = (fns.array)(c, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
        if r == 0 {
            return Ok(Vec::new());
        }
        if r != PDH_MORE_DATA || size == 0 || size > 1 << 20 {
            return Err(format!("no reading (0x{r:08X})"));
        }
        // u64 storage keeps the buffer aligned for the doubles and pointers inside it.
        let mut store = vec![0u64; (size as usize).div_ceil(8)];
        let r = (fns.array)(c, PDH_FMT_DOUBLE, &mut size, &mut count, store.as_mut_ptr().cast());
        if r != 0 {
            return Err(format!("no reading (0x{r:08X})"));
        }
        let buf = std::slice::from_raw_parts(store.as_ptr().cast::<u8>(), store.len() * 8);
        let base = buf.as_ptr() as usize;
        let mut out = Vec::new();
        for i in 0..count as usize {
            if (i + 1) * PDH_ITEM_SIZE > buf.len() {
                break;
            }
            let item = &buf[i * PDH_ITEM_SIZE..];
            let status = u32::from_le_bytes(item[8..12].try_into().unwrap());
            if status != 0 && status != 1 {
                // PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA
                continue;
            }
            let name = u64::from_le_bytes(item[0..8].try_into().unwrap()) as usize;
            let value = f64::from_bits(u64::from_le_bytes(item[16..24].try_into().unwrap()));
            out.push((utf16_at(buf, name.wrapping_sub(base)), value));
        }
        Ok(out)
    }
}

impl PdhQuery {
    pub fn open() -> PdhQuery {
        let mut q = PdhQuery { lib: None, h: 0, zones: 0, energy: 0, perf: 0, precise: false, zone_err: None, energy_err: None };
        let (lib, fns) = match load_pdh() {
            Ok(v) => v,
            Err(e) => {
                q.zone_err = Some(e.clone());
                q.energy_err = Some(e);
                return q;
            }
        };
        unsafe {
            let r = (fns.open)(std::ptr::null(), 0, &mut q.h);
            if r != 0 {
                let e = format!("performance counters unavailable (0x{r:08X})");
                q.zone_err = Some(e.clone());
                q.energy_err = Some(e);
                q.h = 0;
                return q;
            }
            let add = |path: &str| -> Result<isize, String> {
                let mut c = 0isize;
                let p = crate::win::sys::wide(path);
                let r = (fns.add)(q.h, p.as_ptr(), 0, &mut c);
                if r != 0 {
                    return Err(format!("not provided by this PC (0x{r:08X})"));
                }
                Ok(c)
            };
            match add(r"\Thermal Zone Information(*)\High Precision Temperature") {
                Ok(c) => {
                    q.zones = c;
                    q.precise = true;
                }
                Err(_) => match add(r"\Thermal Zone Information(*)\Temperature") {
                    Ok(c) => q.zones = c,
                    Err(e) => q.zone_err = Some(e),
                },
            }
            match add(r"\Energy Meter(*)\Power") {
                Ok(c) => q.energy = c,
                Err(e) => q.energy_err = Some(e),
            }
            q.perf = add(r"\Processor Information(_Total)\% Performance Limit").unwrap_or(0);
            (fns.collect)(q.h); // rate counters need two collections; thermal zones need one
        }
        q.lib = Some((lib, fns));
        q
    }

    fn array(&self, c: isize) -> Result<Vec<(String, f64)>, String> {
        let Some((_, fns)) = &self.lib else { return Err("unavailable".into()) };
        if self.h == 0 || c == 0 {
            return Err("unavailable".into());
        }
        pdh_array(fns, c)
    }

    /// One sample of every available built-in counter.
    pub fn read(&self) -> WindowsSensors {
        let mut s = empty_windows_sensors();
        s.zone_err = self.zone_err.clone();
        s.energy_err = self.energy_err.clone();
        let Some((_, fns)) = &self.lib else { return s };
        if self.h == 0 {
            return s;
        }
        let r = unsafe { (fns.collect)(self.h) };
        if r != 0 && r != PDH_NO_DATA {
            let e = format!("performance counters did not update (0x{r:08X})");
            s.zone_err = Some(e.clone());
            s.energy_err = Some(e);
            return s;
        }
        if self.zones != 0 {
            let r = self.array(self.zones);
            for (name, value) in r.as_ref().map(|v| v.as_slice()).unwrap_or(&[]) {
                let c = if self.precise { value / 10.0 - 273.15 } else { value - 273.15 };
                s.zones.push(WindowsZone { name: name.clone(), celsius: (c * 10.0).round() / 10.0 });
            }
            match r {
                Err(e) => s.zone_err = Some(e),
                Ok(_) if s.zones.is_empty() => s.zone_err = Some("Windows lists no thermal zones on this PC".into()),
                Ok(_) => {}
            }
        }
        if self.energy != 0 {
            match self.array(self.energy) {
                Ok(items) => s.energy.extend(items.into_iter().map(|(name, celsius)| WindowsZone { name, celsius })),
                Err(e) => s.energy_err = Some(e),
            }
        }
        if self.perf != 0 {
            if let Ok(items) = self.array(self.perf) {
                if let Some(first) = items.first() {
                    s.perf_limit = first.1;
                }
            }
        }
        s
    }
}

impl Drop for PdhQuery {
    fn drop(&mut self) {
        if let Some((_, fns)) = &self.lib {
            if self.h != 0 {
                unsafe { (fns.close)(self.h) };
                self.h = 0;
            }
        }
    }
}

/// The GPU engines' use by process (12.8.0), held open only while another program fills the
/// screen and Auto waits for a listed game. A rate counter: each read compares with the last.
pub struct GpuEngines {
    lib: Option<(Library, PdhFns)>,
    h: isize,
    c: isize,
}

impl GpuEngines {
    pub fn open() -> GpuEngines {
        let mut g = GpuEngines { lib: None, h: 0, c: 0 };
        let Ok((lib, fns)) = load_pdh() else { return g };
        unsafe {
            if (fns.open)(std::ptr::null(), 0, &mut g.h) != 0 {
                g.h = 0;
                return g;
            }
            let p = crate::win::sys::wide(r"\GPU Engine(*)\Utilization Percentage");
            if (fns.add)(g.h, p.as_ptr(), 0, &mut g.c) != 0 {
                g.c = 0;
            }
            (fns.collect)(g.h);
        }
        g.lib = Some((lib, fns));
        g
    }

    /// Every engine instance's use since the last read, % ("pid_..._engtype_3D"). The test
    /// build (Wine has no GPU engine counters): C:\fakedev\gpu3d.txt holds one use for every
    /// process.
    pub fn read(&self, #[allow(unused_variables)] pid: u32) -> Vec<(String, f64)> {
        #[cfg(feature = "fakedev")]
        if let Some(v) = std::fs::read_to_string(r"C:\fakedev\gpu3d.txt").ok().and_then(|t| t.trim().parse::<f64>().ok()) {
            return vec![(format!("pid_{pid}_luid_0x0_0x1_phys_0_eng_0_engtype_3D"), v)];
        }
        let Some((_, fns)) = &self.lib else { return Vec::new() };
        if self.h == 0 || self.c == 0 || unsafe { (fns.collect)(self.h) } != 0 {
            return Vec::new();
        }
        pdh_array(fns, self.c).unwrap_or_default()
    }
}

impl Drop for GpuEngines {
    fn drop(&mut self) {
        if let Some((_, fns)) = &self.lib {
            if self.h != 0 {
                unsafe { (fns.close)(self.h) };
            }
        }
    }
}

/// "nvml.dll" from System32, else from the NVIDIA driver's NVSMI folder.
fn nvml_path() -> PathBuf {
    let p = system32("nvml.dll");
    if std::fs::metadata(&p).is_ok() {
        return p;
    }
    let pf = std::env::var_os("ProgramW6432").filter(|v| !v.is_empty()).or_else(|| std::env::var_os("ProgramFiles")).unwrap_or_default();
    PathBuf::from(pf).join("NVIDIA Corporation").join("NVSMI").join("nvml.dll")
}

/// NVIDIA GPU readings through nvml.dll, which the NVIDIA driver installs.
pub struct Nvml {
    lib: Option<Library>,
    h: usize,
    name: String,
    ok: bool,
    err: Option<String>,
}

impl Nvml {
    /// Calls an NVML function; 999 (NVML_ERROR_UNKNOWN) when it does not exist.
    unsafe fn call(&self, name: &str, args: &[usize]) -> u32 {
        let Some(lib) = &self.lib else { return 999 };
        let Some(f) = lib.proc(name) else { return 999 };
        match args.len() {
            0 => std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> u32>(f)(),
            1 => std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(usize) -> u32>(f)(args[0]),
            2 => std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(usize, usize) -> u32>(f)(args[0], args[1]),
            _ => std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(usize, usize, usize) -> u32>(f)(args[0], args[1], args[2]),
        }
    }

    pub fn open() -> Nvml {
        let mut n = Nvml { lib: Library::load(&nvml_path()), h: 0, name: String::new(), ok: false, err: None };
        if n.lib.is_none() {
            n.err = Some("NVIDIA driver library not found".into());
            return n;
        }
        unsafe {
            let r = n.call("nvmlInit_v2", &[]);
            if r != 0 {
                n.err = Some(format!("NVIDIA driver did not start its monitoring library ({})", r as i32));
                return n;
            }
            let mut count = 0u32;
            if n.call("nvmlDeviceGetCount_v2", &[&mut count as *mut u32 as usize]) == 0 {
                let mut i = 0u32;
                while i < count && i < 8 && !n.ok {
                    let mut h = 0usize;
                    let mut b = [0u8; 96];
                    if n.call("nvmlDeviceGetHandleByIndex_v2", &[i as usize, &mut h as *mut usize as usize]) == 0
                        && n.call("nvmlDeviceGetName", &[h, b.as_mut_ptr() as usize, b.len()]) == 0
                    {
                        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                        let name = String::from_utf8_lossy(&b[..end]).into_owned();
                        if name.to_lowercase().contains("rtx 4060") {
                            n.h = h;
                            n.name = name;
                            n.ok = true;
                        }
                    }
                    i += 1;
                }
            }
            if !n.ok {
                n.err = Some("the NVIDIA driver does not list an RTX 4060".into());
                n.call("nvmlShutdown", &[]);
            }
        }
        n
    }

    pub fn read(&self, s: &mut WindowsSensors) {
        if !self.ok {
            s.gpu_err = self.err.clone();
            return;
        }
        s.gpu_name = self.name.clone();
        unsafe {
            let (mut t, mut mw) = (0u32, 0u32);
            let mut util = [0u32; 2];
            if self.call("nvmlDeviceGetTemperature", &[self.h, 0, &mut t as *mut u32 as usize]) == 0 && t > 0 && t < 125 {
                s.gpu_temp = t as f64;
            }
            if self.call("nvmlDeviceGetPowerUsage", &[self.h, &mut mw as *mut u32 as usize]) == 0 && mw < 400_000 {
                s.gpu_power_w = mw as f64 / 1000.0;
            }
            if self.call("nvmlDeviceGetUtilizationRates", &[self.h, util.as_mut_ptr() as usize]) == 0 && util[0] <= 100 {
                s.gpu_load = util[0] as f64;
            }
        }
    }
}

/// The primary screen's scaling as it is now (dots per inch; 120 at 125 %), through shcore.dll,
/// loaded only for this (GetDpiForSystem keeps the value from sign-in).
pub fn primary_dpi() -> Option<u32> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    type GetDpiForMonitor = unsafe extern "system" fn(*mut c_void, i32, *mut u32, *mut u32) -> i32;
    let lib = Library::load(&system32("shcore.dll"))?;
    let f = lib.proc("GetDpiForMonitor")?;
    unsafe {
        let f: GetDpiForMonitor = std::mem::transmute::<unsafe extern "system" fn() -> isize, GetDpiForMonitor>(f);
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (0u32, 0u32);
        // 0: MDT_EFFECTIVE_DPI, what Settings shows as the scale.
        (f(m, 0, &mut x, &mut y) == 0 && x >= 48).then_some(x)
    }
}

/// Read-only facts about the GPU for the setup check (12.1.0).
#[derive(Debug, Clone, Default)]
pub struct NvFacts {
    pub driver: String,
    pub vram: u64,
    pub bar1: u64,
    pub max_gen: u32,
    pub max_width: u32,
    pub gen: u32,
    pub width: u32,
}

impl Nvml {
    /// The graphics clock, reported power and why the clock is held down. Reading only.
    pub fn clock_state(&self) -> Option<crate::policy::gpu_lock::Sample> {
        if !self.ok {
            return None;
        }
        let (mut clock, mut mw, mut reasons) = (0u32, 0u32, 0u64);
        let at = &mut reasons as *mut u64 as usize;
        unsafe {
            // Older drivers know the reasons only under their first name.
            let ok = self.call("nvmlDeviceGetClockInfo", &[self.h, 0, &mut clock as *mut u32 as usize]) == 0
                && self.call("nvmlDeviceGetPowerUsage", &[self.h, &mut mw as *mut u32 as usize]) == 0
                && (self.call("nvmlDeviceGetCurrentClocksEventReasons", &[self.h, at]) == 0
                    || self.call("nvmlDeviceGetCurrentClocksThrottleReasons", &[self.h, at]) == 0);
            ok.then_some(crate::policy::gpu_lock::Sample { clock_mhz: clock, watts: mw as f64 / 1000.0, reasons })
        }
    }

    /// The driver version, video memory and BAR1 sizes, and the PCIe link (the most it runs at
    /// and now). Reading only.
    pub fn setup_facts(&self) -> Result<NvFacts, String> {
        if !self.ok {
            return Err(self.err.clone().unwrap_or_else(|| "the NVIDIA driver did not answer".into()));
        }
        let mut f = NvFacts::default();
        unsafe {
            let mut b = [0u8; 96];
            if self.call("nvmlSystemGetDriverVersion", &[b.as_mut_ptr() as usize, b.len()]) == 0 {
                let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                f.driver = String::from_utf8_lossy(&b[..end]).into_owned();
            }
            let mut mem = [0u64; 3];
            if self.call("nvmlDeviceGetMemoryInfo", &[self.h, mem.as_mut_ptr() as usize]) == 0 {
                f.vram = mem[0];
            }
            let mut bar = [0u64; 3];
            if self.call("nvmlDeviceGetBAR1MemoryInfo", &[self.h, bar.as_mut_ptr() as usize]) == 0 {
                f.bar1 = bar[0];
            }
            for (name, slot) in [
                ("nvmlDeviceGetMaxPcieLinkGeneration", &mut f.max_gen),
                ("nvmlDeviceGetMaxPcieLinkWidth", &mut f.max_width),
                ("nvmlDeviceGetCurrPcieLinkGeneration", &mut f.gen),
                ("nvmlDeviceGetCurrPcieLinkWidth", &mut f.width),
            ] {
                if self.call(name, &[self.h, slot as *mut u32 as usize]) != 0 {
                    *slot = 0;
                }
            }
        }
        Ok(f)
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if self.ok {
            unsafe { self.call("nvmlShutdown", &[]) };
            self.ok = false;
        }
    }
}
