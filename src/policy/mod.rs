//! The program's rules, ported from the Go version's *_policy.go and related files. Nothing
//! here touches Windows, so every rule runs under `cargo test` on any OS, with the Go tests.

pub mod adaptive;
pub mod auto_cpu;
pub mod auto_profile;
pub mod builtin_sensors;
pub mod cpu_topology;
pub mod display_guard;
pub mod display_timeout;
pub mod game_finder;
pub mod game_tools;
pub mod omen;
pub mod omen_auto;
pub mod omen_tiles;
pub mod omen_fans;
pub mod omen_fan_pixels;
pub mod tray_start;
pub mod input_lock;
#[cfg(test)]
pub(crate) mod gorand;
pub mod gpu_lock;
pub mod guard_health;
pub mod hwinfo_check;
pub mod hwinfo_launch;
pub mod performance;
pub mod tuning;
pub mod governor;
pub mod activity;
pub mod limiter;
pub mod frame_stream;
pub mod power;
pub mod nvidia;
pub mod protected;
pub mod rest;
pub mod rtss;
pub mod sample;
pub mod selection;
pub mod health;
pub mod session_report;
pub mod suggest;
pub mod setup_check;
pub mod sensors;
pub mod thermal;

/// A point in time or a duration, in milliseconds. Where Go used the zero `time.Time` for
/// "not set", these modules use `Option<Ms>`.
pub type Ms = i64;
pub const SECOND: Ms = 1000;

/// Year, month, day, hour, minute, second of Unix time `ms` shifted by `offset_min` minutes
/// (the local UTC offset). Proleptic Gregorian calendar, as Go's time package uses.
pub fn civil(ms: Ms, offset_min: i32) -> (i64, u32, u32, u32, u32, u32) {
    let secs = ms.div_euclid(1000) + offset_min as i64 * 60;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32)
}

/// Go's Format("2006-01-02").
pub fn format_date(ms: Ms, offset_min: i32) -> String {
    let (y, m, d, ..) = civil(ms, offset_min);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Go's Format("15:04:05").
pub fn format_clock(ms: Ms, offset_min: i32) -> String {
    let (.., h, mi, s) = civil(ms, offset_min);
    format!("{h:02}:{mi:02}:{s:02}")
}

/// Go's Format("2006-01-02 15:04:05 -0700").
pub fn format_datetime(ms: Ms, offset_min: i32) -> String {
    let sign = if offset_min < 0 { '-' } else { '+' };
    let o = offset_min.unsigned_abs();
    format!("{} {} {sign}{:02}{:02}", format_date(ms, offset_min), format_clock(ms, offset_min), o / 60, o % 60)
}

#[cfg(test)]
mod time_tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(format_datetime(0, 0), "1970-01-01 00:00:00 +0000");
        assert_eq!(format_datetime(1_800_000_000_000, 0), "2027-01-15 08:00:00 +0000");
        assert_eq!(format_datetime(1_796_399_160_000, 180), "2026-12-04 18:46:00 +0300"); // Riyadh
        assert_eq!(format_date(951_782_400_000, 0), "2000-02-29");
        assert_eq!(format_clock(-1000, 0), "23:59:59");
        assert_eq!(format_datetime(1_800_000_000_000, -330), "2027-01-15 02:30:00 -0530");
    }
}

pub mod center;
