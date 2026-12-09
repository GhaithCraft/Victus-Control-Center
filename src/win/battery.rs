//! The battery, read only (12.2.0): its charge and whether it is plugged in (Windows' power
//! status), and from the battery driver its capacity, cycles and, where the battery reports
//! it, its temperature. Used by the System page (wear) and game sessions (Health page).

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_NO_MORE_ITEMS, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::IO::DeviceIoControl;

// GUID_DEVICE_BATTERY, and the battery driver's requests (batclass.h).
const GUID_DEVICE_BATTERY: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
const IOCTL_BATTERY_QUERY_TAG: u32 = 0x0029_4040;
const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x0029_4044;
const BATTERY_CAPACITY_RELATIVE: u32 = 0x4000_0000;
/// BATTERY_QUERY_INFORMATION_LEVEL.
const LEVEL_INFORMATION: u32 = 0;
const LEVEL_TEMPERATURE: u32 = 2;

#[repr(C)]
struct QueryInformation {
    tag: u32,
    level: u32,
    at_rate: i32,
}

#[repr(C)]
#[derive(Default)]
struct BatteryInformation {
    capabilities: u32,
    technology: u8,
    reserved: [u8; 3],
    chemistry: [u8; 4],
    designed: u32,
    full: u32,
    alert1: u32,
    alert2: u32,
    critical_bias: u32,
    cycles: u32,
}

/// Capacity in mWh: design, full charge now, and the charge cycles (0: not reported).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub designed: u32,
    pub full: u32,
    pub cycles: u32,
}

/// The first battery, opened for queries.
pub struct Battery {
    h: HANDLE,
    tag: u32,
}

impl Drop for Battery {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.h) };
    }
}

impl Battery {
    /// The first battery Windows lists; Ok(None) when there is none.
    pub fn open() -> Result<Option<Battery>, String> {
        unsafe {
            let set = SetupDiGetClassDevsW(&GUID_DEVICE_BATTERY, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if set == -1 {
                return Err("the battery list could not be read".into());
            }
            let mut out = Err("the battery driver did not answer".to_string());
            let mut ifd: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            ifd.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &GUID_DEVICE_BATTERY, 0, &mut ifd) != 0 {
                let mut buf = vec![0u64; 128];
                let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &ifd, detail, (buf.len() * 8) as u32, std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                    let path = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                    let h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
                    if h != INVALID_HANDLE_VALUE {
                        let (wait, mut tag, mut got) = (0u32, 0u32, 0u32);
                        if DeviceIoControl(h, IOCTL_BATTERY_QUERY_TAG, &wait as *const u32 as *const _, 4, &mut tag as *mut u32 as *mut _, 4, &mut got, std::ptr::null_mut()) != 0 && tag != 0 {
                            out = Ok(Some(Battery { h, tag }));
                        } else {
                            CloseHandle(h);
                        }
                    }
                }
            } else if GetLastError() == ERROR_NO_MORE_ITEMS {
                out = Ok(None);
            }
            SetupDiDestroyDeviceInfoList(set);
            out
        }
    }

    fn query<T>(&self, level: u32, out: &mut T) -> bool {
        let q = QueryInformation { tag: self.tag, level, at_rate: 0 };
        let mut got = 0u32;
        unsafe {
            DeviceIoControl(
                self.h,
                IOCTL_BATTERY_QUERY_INFORMATION,
                &q as *const QueryInformation as *const _,
                std::mem::size_of::<QueryInformation>() as u32,
                out as *mut T as *mut _,
                std::mem::size_of::<T>() as u32,
                &mut got,
                std::ptr::null_mut(),
            ) != 0
        }
    }

    pub fn capacity(&self) -> Result<Capacity, String> {
        let mut info = BatteryInformation::default();
        if !self.query(LEVEL_INFORMATION, &mut info) {
            return Err("the battery driver did not answer".into());
        }
        if info.capabilities & BATTERY_CAPACITY_RELATIVE != 0 {
            return Err("the battery reports only relative capacity".into());
        }
        Ok(Capacity { designed: info.designed, full: info.full, cycles: info.cycles })
    }

    /// °C, where the battery reports it (many do not).
    pub fn temperature(&self) -> Option<f64> {
        let mut tenths_k = 0u32;
        (self.query(LEVEL_TEMPERATURE, &mut tenths_k) && tenths_k > 0).then(|| tenths_k as f64 / 10.0 - 273.15).filter(|t| (-20.0..=90.0).contains(t))
    }
}

/// Windows' power status: charge %, plugged in, charging (None where Windows does not know).
pub fn status() -> (Option<f64>, Option<bool>, Option<bool>) {
    #[cfg(feature = "fakedev")]
    if let Some(f) = fake() {
        return (Some(f.pct), Some(f.plugged), Some(f.charging));
    }
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag == 128 || s.BatteryFlag == 255 {
        return (None, None, None);
    }
    let pct = (s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent as f64);
    let plugged = match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    (pct, plugged, Some(s.BatteryFlag & 8 != 0))
}

/// The battery's capacity, for the System page: Ok(None) when there is no battery.
pub fn capacity() -> Result<Option<Capacity>, String> {
    #[cfg(feature = "fakedev")]
    if let Some(f) = fake() {
        return Ok(Some(Capacity { designed: f.design, full: f.full, cycles: f.cycles }));
    }
    match Battery::open()? {
        Some(b) => b.capacity().map(Some),
        None => Ok(None),
    }
}

/// The battery during one game session (read every 30 s): opened at its first reading,
/// closed with the session.
#[derive(Default)]
pub struct SessionBattery {
    battery: Option<Battery>,
    opened: bool,
    no_temp: bool,
}

impl SessionBattery {
    /// Charge, plugged in, charging, and the temperature where the battery reports it.
    pub fn read(&mut self) -> (Option<f64>, Option<bool>, Option<bool>, Option<f64>) {
        let (pct, plugged, charging) = status();
        if pct.is_none() {
            return (None, None, None, None);
        }
        let mut temp = None;
        if !self.no_temp {
            temp = self.temperature();
            // Asked once and not reported: not asked again this session.
            self.no_temp = temp.is_none();
        }
        (pct, plugged, charging, temp)
    }

    fn battery(&mut self) -> Option<&Battery> {
        if !self.opened {
            self.opened = true;
            self.battery = Battery::open().ok().flatten();
        }
        self.battery.as_ref()
    }

    fn temperature(&mut self) -> Option<f64> {
        #[cfg(feature = "fakedev")]
        if let Some(f) = fake() {
            return f.temp;
        }
        self.battery()?.temperature()
    }

    /// The full-charge capacity now, Wh.
    pub fn full_wh(&mut self) -> Option<f64> {
        #[cfg(feature = "fakedev")]
        if let Some(f) = fake() {
            return Some(f.full as f64 / 1000.0);
        }
        self.battery()?.capacity().ok().filter(|c| c.full > 0).map(|c| c.full as f64 / 1000.0)
    }
}

/// Test build only (feature "fakedev", for Wine, which has no battery): C:\fakedev\battery.txt,
/// one line "pct plugged charging temp full design cycles" (temp "-": not reported), e.g.
/// "100 1 0 41.5 74600 83000 112".
#[cfg(feature = "fakedev")]
struct Fake {
    pct: f64,
    plugged: bool,
    charging: bool,
    temp: Option<f64>,
    full: u32,
    design: u32,
    cycles: u32,
}

#[cfg(feature = "fakedev")]
fn fake() -> Option<Fake> {
    let text = std::fs::read_to_string(r"C:\fakedev\battery.txt").ok()?;
    let v: Vec<&str> = text.split_whitespace().collect();
    if v.len() < 7 {
        return None;
    }
    Some(Fake {
        pct: v[0].parse().ok()?,
        plugged: v[1] == "1",
        charging: v[2] == "1",
        temp: v[3].parse().ok(),
        full: v[4].parse().ok()?,
        design: v[5].parse().ok()?,
        cycles: v[6].parse().ok()?,
    })
}
