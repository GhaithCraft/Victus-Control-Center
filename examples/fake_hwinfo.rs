//! Test tool, Windows only (used under Wine): publishes a synthetic HWiNFO shared memory, the
//! way HWiNFO does (Global\HWiNFO_SENS_SM2 plus its mutex), replaying readings from a samples
//! CSV (see examples/preview.rs) one row every 2 seconds. Lets the program's whole Windows
//! path run without HWiNFO. Not part of the program.
//!
//! fake_hwinfo <samples.csv> [process name for the PresentMon group] [freeze]
//! The CSV's columns: t,temp,watts,throttle,gpu_temp,gpu_load,fps,fps_process,p_clock,e_clock,
//! and optionally gpu_watts (published as the GPU's "GPU Power", 12.1.0), gpu_hotspot ("GPU Hot
//! Spot Temperature", 12.2.0), then gpu_limit_power and gpu_limit_thermal (0 or 1, "Performance
//! Limit - Power" and "- Thermal"), vram_mb ("GPU Memory Allocated") and vram_pct ("GPU Memory
//! Usage"), 12.3.1. Optional columns from 12.9: clock MHz, core mV, effective MHz, memory MHz,
//! memory junction C, presented window 1% low FPS, presented average frame time ms.
//! fake_hwinfo idle        runs without sharing anything (name the exe HWiNFO64.exe to test that)
//! "freeze" publishes the first row once and never updates it (stale data).

#[cfg(not(windows))]
fn main() {
    eprintln!("fake_hwinfo runs on Windows (or Wine) only");
}

#[cfg(windows)]
fn main() {
    use std::ptr::null;
    use std::time::{SystemTime, UNIX_EPOCH};
    use victus::policy::sensors::synth::{layout, Reading, DEG_C};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject, INFINITE};

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("idle") {
        println!("idle: running without shared memory");
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    let freeze = args.get(3).map(String::as_str) == Some("freeze");
    let csv = std::fs::read_to_string(args.get(1).expect("usage: fake_hwinfo <samples.csv> [process]")).expect("samples file");
    let process = args.get(2).cloned().unwrap_or_else(|| "rdr2.exe".into());
    let rows: Vec<Vec<f64>> = csv.lines().skip(1).map(|l| l.split(',').map(|v| v.parse().unwrap_or(f64::NAN)).collect()).collect();
    let presentmon = format!("PresentMon [{process}]");
    let groups = ["CPU [#0]: Intel Core i7-13700H: DTS", "dGPU [#1]: NVIDIA GeForce RTX 4060 Laptop",
        "CPU [#0]: Intel Core i7-13700H: Enhanced", presentmon.as_str(), "CPU [#0]: Intel Core i7-13700H"];
    const SIZE: usize = 1 << 20;
    unsafe {
        let map = CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, SIZE as u32, wide("Global\\HWiNFO_SENS_SM2").as_ptr());
        let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SIZE);
        let mutex = CreateMutexW(null(), 0, wide("Global\\HWiNFO_SM2_MUTEX").as_ptr());
        assert!(!map.is_null() && !view.Value.is_null() && !mutex.is_null(), "could not create the shared memory");
        println!("publishing {} rows as HWiNFO (FPS from {process})", rows.len());
        for r in rows.iter().cycle() {
            // t,temp,watts,throttle,gpu_temp,gpu_load,fps,fps_process,p_clock,e_clock
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
            let mut readings = vec![
                Reading(0, "CPU Package", DEG_C, r[1] - 1.0),
                Reading(0, "Core Max", DEG_C, r[1]),
                Reading(0, "Core Thermal Throttling", b"Yes/No", r[3]),
                Reading(2, "CPU Package Power", b"W", r[2]),
                Reading(1, "GPU Temperature", DEG_C, r[4]),
                Reading(1, "GPU Core Load", b"%", r[5]),
                Reading(3, "Framerate Presented (avg)", b"FPS", r[6]),
                Reading(4, "P-core 0 Clock", b"MHz", r[8]),
                Reading(4, "E-core 6 Clock", b"MHz", r[9]),
            ];
            if let Some(&w) = r.get(10).filter(|w| w.is_finite()) {
                readings.push(Reading(1, "GPU Power", b"W", w));
            }
            if let Some(&t) = r.get(11).filter(|t| t.is_finite()) {
                readings.push(Reading(1, "GPU Hot Spot Temperature", DEG_C, t));
            }
            for (i, label, unit) in [
                (12, "Performance Limit - Power", &b"Yes/No"[..]),
                (13, "Performance Limit - Thermal", &b"Yes/No"[..]),
                (14, "GPU Memory Allocated", &b"MB"[..]),
                (15, "GPU Memory Usage", &b"%"[..]),
                (16, "GPU Clock", &b"MHz"[..]),
                (17, "GPU Core Voltage", &b"mV"[..]),
                (18, "GPU Effective Clock", &b"MHz"[..]),
                (19, "GPU Memory Clock", &b"MHz"[..]),
                (20, "GPU Memory Junction Temperature", DEG_C),
                (21, "Framerate Presented (1% low)", &b"FPS"[..]),
                (22, "Frame Time Presented (avg)", &b"ms"[..]),
            ] {
                if let Some(&v) = r.get(i).filter(|v| v.is_finite()) {
                    readings.push(Reading(if i >= 21 { 3 } else { 1 }, label, unit, v));
                }
            }
            let image = layout(now, b"HWiS", 2, 392, 460, &groups, &readings);
            WaitForSingleObject(mutex, INFINITE);
            std::ptr::copy_nonoverlapping(image.as_ptr(), view.Value as *mut u8, image.len().min(SIZE));
            ReleaseMutex(mutex);
            if freeze {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
}
