//! Windows power settings (thermal_windows.go, auto_profile_windows.go, cpu_topology_windows.go):
//! the AC values of the processor settings in the Balanced plan, the active plan, AC power and
//! the processor's core classes.

use crate::policy::auto_profile::ProfileStore;
use crate::policy::cpu_topology::{parse_cpu_sets, CpuSetEntry};
use crate::policy::thermal::{ThermalStore, ThermalValues};
use crate::win::sys::errno;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::SystemInformation::GetSystemCpuSetInformation;

pub const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> GUID {
    GUID { data1, data2, data3, data4 }
}

pub fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

/// Processor power management subgroup.
pub const GROUP: GUID = guid(0x54533251, 0x82be, 0x4824, [0x96, 0xc1, 0x47, 0xb6, 0x0b, 0x74, 0x0d, 0x00]);
/// The Windows Balanced plan.
pub const BALANCED: GUID = guid(0x381b4222, 0xf694, 0x41f0, [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e]);
/// Class 0 (E-cores) max frequency, class 1 (P-cores) max frequency, boost mode,
/// class 0 EPP, class 1 EPP.
pub const PROFILE_KEYS: [GUID; 5] = [
    guid(0x75b0ae3f, 0xbce0, 0x45a7, [0x8c, 0x89, 0xc9, 0x61, 0x1c, 0x25, 0xe1, 0x00]),
    guid(0x75b0ae3f, 0xbce0, 0x45a7, [0x8c, 0x89, 0xc9, 0x61, 0x1c, 0x25, 0xe1, 0x01]),
    guid(0xbe337238, 0x0d82, 0x4146, [0xa9, 0x60, 0x4f, 0x37, 0x49, 0xd4, 0x70, 0xc7]),
    guid(0x36687f9e, 0xe3a5, 0x4dbf, [0xb1, 0xdc, 0x15, 0xeb, 0x38, 0x1c, 0x68, 0x63]),
    guid(0x36687f9e, 0xe3a5, 0x4dbf, [0xb1, 0xdc, 0x15, 0xeb, 0x38, 0x1c, 0x68, 0x64]),
];

/// The active power plan.
pub fn active_scheme() -> Result<GUID, String> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        let r = PowerGetActiveScheme(std::ptr::null_mut(), &mut p);
        if r != 0 {
            return Err(format!("read active plan: {}", errno(r)));
        }
        if p.is_null() {
            return Err("no active power plan".into());
        }
        let v = *p;
        LocalFree(p.cast());
        Ok(v)
    }
}

/// Whether Balanced is the active plan (errors: the reason it could not be read).
pub fn balanced_active() -> Result<bool, String> {
    active_scheme().map(|g| guid_eq(&g, &BALANCED))
}

fn read_ac(key: &GUID) -> Result<u32, u32> {
    let mut v = 0u32;
    let r = unsafe { PowerReadACValueIndex(std::ptr::null_mut(), &BALANCED, &GROUP, key, &mut v) };
    if r != 0 {
        Err(r)
    } else {
        Ok(v)
    }
}

fn write_ac(key: &GUID, v: u32) -> Result<(), u32> {
    let r = unsafe { PowerWriteACValueIndex(std::ptr::null_mut(), &BALANCED, &GROUP, key, v) };
    if r != 0 {
        Err(r)
    } else {
        Ok(())
    }
}

/// Makes written values take effect: only while Balanced is still the active plan.
pub fn activate() -> Result<(), String> {
    if !balanced_active()? {
        return Err("active plan changed; select Balanced in Windows".into());
    }
    let r = unsafe { PowerSetActiveScheme(std::ptr::null_mut(), &BALANCED) };
    if r != 0 {
        return Err(format!("apply Balanced: {}", errno(r)));
    }
    Ok(())
}

/// The three CPU profile values (manual profiles).
pub struct WindowsThermal;

impl ThermalStore for WindowsThermal {
    fn read(&mut self) -> Result<ThermalValues, String> {
        let mut v = [0u32; 3];
        for (i, slot) in v.iter_mut().enumerate() {
            *slot = read_ac(&PROFILE_KEYS[i]).map_err(|r| format!("read CPU setting {i}: {}", errno(r)))?;
        }
        Ok(v)
    }
    fn write(&mut self, i: usize, v: u32) -> Result<(), String> {
        write_ac(&PROFILE_KEYS[i], v).map_err(|r| format!("write CPU setting {i}: {}", errno(r)))
    }
    fn activate(&mut self) -> Result<(), String> {
        activate()
    }
}

/// The five keys a game profile uses (cap, P-core cap, boost, EPP, P-core EPP).
pub struct WindowsProfile;

impl ProfileStore for WindowsProfile {
    fn read_profile(&mut self, count: usize) -> Result<[u32; 5], String> {
        let mut v = [0u32; 5];
        for (i, slot) in v.iter_mut().enumerate().take(count) {
            *slot = read_ac(&PROFILE_KEYS[i]).map_err(|r| format!("read AC profile key {i}: {}", errno(r)))?;
        }
        Ok(v)
    }
    fn write_profile(&mut self, i: usize, v: u32) -> Result<(), String> {
        write_ac(&PROFILE_KEYS[i], v).map_err(|r| format!("write AC profile key {i}: {}", errno(r)))
    }
    fn activate(&mut self) -> Result<(), String> {
        activate()
    }
}

/// Plugged in (AC line status online).
pub fn on_ac() -> bool {
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 1
    }
}

/// Logical processors with their efficiency class (SYSTEM_CPU_SET_INFORMATION).
pub fn read_cpu_sets() -> Result<Vec<CpuSetEntry>, String> { #[cfg(feature = "fakedev")] if let Some(v) = fake_cpu_sets() { return Ok(v); }
    unsafe {
        let mut n = 0u32;
        GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut n, std::ptr::null_mut(), 0);
        if !(20..=1 << 20).contains(&n) {
            return Err("no CPU set information".into());
        }
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        if GetSystemCpuSetInformation(b.as_mut_ptr().cast(), n, &mut n, std::ptr::null_mut(), 0) == 0 {
            return Err(crate::win::sys::last_error_text());
        }
        let bytes = std::slice::from_raw_parts(b.as_ptr().cast::<u8>(), (n as usize).min(b.len() * 8));
        Ok(parse_cpu_sets(bytes))
    }
}

/// Test build only: with C:\fakedev\cpu.txt, the Victus 16's i7-13700H (6 performance cores
/// with two threads each, 8 efficient cores), for screenshots under Wine, which reports a
/// single efficiency class. (Kept at the end of the file, and its call on the line above, so
/// the release build is unchanged to the byte.)
#[cfg(feature = "fakedev")]
fn fake_cpu_sets() -> Option<Vec<CpuSetEntry>> {
    std::fs::metadata(r"C:\fakedev\cpu.txt").ok()?;
    let mut v = Vec::new();
    for core in 0..6u8 {
        v.push(CpuSetEntry { group: 0, core, class: 1 });
        v.push(CpuSetEntry { group: 0, core, class: 1 });
    }
    for core in 6..14u8 {
        v.push(CpuSetEntry { group: 0, core, class: 0 });
    }
    Some(v)
}
