//! Synthetic readings for an RTX laptop with an iGPU. No local profile or game files needed.
use victus::policy::{
    health::health,
    sample::{matches_game, SensorSample},
    sensors::{
        read_for_game,
        synth::{layout, Reading, DEG_C, LIVE_GROUPS},
    },
    session_report::{Extras, Recorder, Report},
};

fn decode(rows: &[Reading<'_>], game: &str) -> SensorSample {
    let mut names = LIVE_GROUPS.to_vec();
    names.push("PresentMon [RDR2.EXE]");
    let mut values = vec![Reading(0, "CPU Package", DEG_C, 75.0)];
    values.extend(rows.iter().map(|r| Reading(r.0, r.1, r.2, r.3)));
    let b = layout(1000, b"HWiS", 2, 392, 460, &names, &values);
    let (s, err) = read_for_game(&b, 1000, None, game);
    assert_eq!(err, None);
    s
}

#[test]
fn exact_rtx_sensors_from_a_dual_gpu_machine() {
    let s = decode(
        &[
            Reading(1, "GPU Core Voltage", b"V", 0.950),
            Reading(1, "GPU Clock", b"MHz", 2610.0),
            Reading(1, "GPU Effective Clock", b"MHz", 2586.2),
            Reading(1, "GPU Memory Clock", b"MHz", 2000.2),
            Reading(1, "GPU Memory Junction Temperature", DEG_C, 80.0),
            Reading(1, "GPU Power", b"W", 84.167),
            Reading(1, "GPU Clock (measured)", b"MHz", 2595.7),
            Reading(1, "GPU FBVDD Output Voltage", b"V", 1.4),
            Reading(5, "GPU Clock", b"MHz", 300.0),
            Reading(5, "GPU Core Voltage", b"V", 0.7),
            Reading(5, "GPU Power", b"W", 7.5),
        ],
        "rdr2.exe",
    );
    assert_eq!(s.gpu_mv, Some(950.0));
    assert_eq!(s.gpu_clock_mhz, Some(2610.0));
    assert_eq!(s.gpu_effective_mhz, Some(2586.2));
    assert_eq!(s.gpu_memory_mhz, Some(2000.2));
    assert_eq!(s.gpu_memory_temp, Some(80.0));
    assert_eq!(s.gpu_detail(), "2610 MHz · 950 mV · 84.2 W");
}

#[test]
fn rejects_invalid_or_unrelated_values_and_handles_millivolts() {
    let s = decode(
        &[
            Reading(1, "GPU Core Voltage", b"V", 12.0),
            Reading(1, "GPU Core Voltage", b"mV", f64::NAN),
            Reading(1, "GPU Clock", b"GHz", 2.61),
            Reading(1, "GPU Core Clock", b"MHz", f64::INFINITY),
            Reading(1, "GPU Effective Clock", b"MHz", -1.0),
            Reading(1, "GPU Memory Clock", b"MHz", 0.0),
            Reading(1, "GPU Clock", b"MHz", 23000.0),
            Reading(5, "GPU Core Voltage", b"mV", 950.0),
        ],
        "",
    );
    assert_eq!(
        (s.gpu_mv, s.gpu_clock_mhz, s.gpu_effective_mhz, s.gpu_memory_mhz),
        (None, None, None, None)
    );
    assert_eq!(s.gpu_detail(), "");
    let valid = decode(
        &[
            Reading(1, "GPU Core Voltage", b"mV", 950.0),
            Reading(1, "GPU Core Clock", b"MHz", 2520.0),
        ],
        "",
    );
    assert_eq!(valid.gpu_detail(), "2520 MHz · 950 mV");
}

#[test]
fn chooses_the_game_not_the_last_group_or_the_highest_fps() {
    let mut rows = [
        Reading(6, "Framerate Presented (1% low)", b"FPS", 65.0),
        Reading(6, "Frame Time Presented (avg)", b"ms", 11.1),
        Reading(6, "Framerate Presented (avg)", b"FPS", 90.0),
        Reading(6, "Framerate Displayed (avg)", b"FPS", 179.0),
        Reading(3, "Framerate Presented (avg)", b"FPS", 622.5),
        Reading(3, "Framerate Presented (1% low)", b"FPS", 201.0),
        Reading(3, "Frame Time Presented (avg)", b"ms", 2.0),
        Reading(4, "FPS", b"FPS", 333.0),
    ];
    for _ in 0..2 {
        let mut s = decode(&rows, "rdr2.exe");
        assert_eq!(s.game_fps("RDR2.exe"), Some(90.0));
        assert_eq!((s.fps_low_window, s.frame_ms), (Some(65.0), Some(11.1)));
        s.use_rtss("rdr2.exe", 122.0);
        assert_eq!(s.game_fps("rdr2.exe"), Some(90.0));
        rows.reverse();
    }
}

#[test]
fn process_in_current_name_and_conflicting_aliases() {
    for (orig, expected) in [("PresentMon", Some(88.0)), ("PresentMon [dwm.exe]", None)] {
        for (v, ss, rs) in [(1, 264, 316), (2, 392, 460)] {
            let mut b = layout(
                1000,
                b"HWiS",
                v,
                ss,
                rs,
                &[LIVE_GROUPS[0], orig],
                &[
                    Reading(0, "CPU Package", DEG_C, 73.0),
                    Reading(1, "Framerate Presented (avg)", b"FPS", 88.0),
                ],
            );
            let i = 44 + ss as usize + 136;
            let name = b"PresentMon [ACOdyssey.exe]";
            b[i..i + name.len()].copy_from_slice(name);
            let s = read_for_game(&b, 1000, None, "acodyssey.exe").0;
            assert_eq!(s.game_fps("acodyssey.exe"), expected);
        }
    }
    for label in [
        "dwm [rdr2.exe]",
        "presentmon [dwm.exe] [rdr2.exe]",
        "presentmon [rdr2.exe]x",
        "presentmon [rdr2.exe.bak]",
    ] {
        assert!(!matches_game(label, "rdr2.exe"));
    }
    assert!(!matches_game("presentmon [dwm.exe]", "dwm.exe"));
}

fn sample(i: i64) -> SensorSample {
    SensorSample {
        poll: i * 5,
        temp: 74.0,
        watts: 20.0,
        gpu: 71.0,
        gpu_watts: 80.0,
        gpu_usage: 96.0,
        gpu_mv: Some(950.0),
        gpu_clock_mhz: Some(2610.0),
        gpu_effective_mhz: Some(2580.0),
        gpu_limit_power: Some(i % 2 == 0),
        gpu_limit_heat: Some(false),
        fps: 100.0,
        fps_group: "presentmon [rdr2.exe]".to_owned(),
        fps_low_window: Some(78.0),
        frame_ms: Some(10.0),
        ..Default::default()
    }
}

#[test]
fn dwm_cannot_leak_into_reports_or_an_rtss_fallback() {
    for fallback in [false, true] {
        let mut r = Recorder::new("rdr2.exe", 0);
        for i in 1..=20 {
            let mut x = sample(i);
            x.fps_group = "presentmon [dwm.exe]".into();
            assert!(x.game_fps("rdr2.exe").is_none());
            assert!(x.fps_label("rdr2.exe").contains("Ignored dwm.exe"));
            if fallback {
                x.use_rtss("rdr2.exe", 89.0);
            }
            r.add(&x, 3100, &Extras::default());
        }
        let rep = r.finish(100).unwrap();
        let p = rep.performance.as_ref().unwrap();
        assert!(p.window_1pct_low_fps.is_none() && p.window_mean_frame_ms.is_none());
        assert_eq!((p.present_mon_n, p.rtss_n), (0, if fallback { 20 } else { 0 }));
        if fallback {
            assert_eq!(rep.fps.unwrap().mean, 89.0);
            assert_eq!(rep.by_cap[0].fps(), Some(89.0));
            assert_eq!(rep.fps_per_watt(), Some(0.89));
            assert!(rep.fps_followed.is_empty());
        } else {
            assert_eq!(rep.fps_followed, "dwm.exe");
            assert!(rep.fps.is_none() && rep.fps_per_watt().is_none() && rep.by_cap[0].fps().is_none());
            assert!(rep.log_line().contains("followed dwm.exe"));
        }
    }
}

#[test]
fn high_load_and_voltage_use_the_right_samples() {
    let mut r = Recorder::new("rdr2.exe", 0);
    for i in 1..=40 {
        let mut x = sample(i);
        if i <= 20 {
            x.gpu_usage = if i == 1 { 89.99 } else { 4.0 };
            x.gpu_mv = Some(625.0);
            x.gpu_clock_mhz = Some(210.0);
            x.gpu_watts = 3.0;
            x.watts = 7.0;
            x.fps_group = "presentmon [dwm.exe]".into();
        } else {
            x.gpu_usage = 90.0;
            if i == 40 {
                x.gpu_mv = Some(1000.0);
                x.gpu_clock_mhz = Some(2640.0);
            }
        }
        r.add(&x, 3100, &Extras::default());
        r.add(&x, 3100, &Extras::default());
    }
    let rep = r.finish(200).unwrap();
    let p = rep.performance.as_ref().unwrap();
    assert_eq!(p.session.n, 40);
    assert_eq!((p.paired_power_n, rep.fps_per_watt()), (20, Some(1.0)));
    let h = p.high_load.as_ref().unwrap();
    assert_eq!((h.n, h.power_limit_share, h.thermal_limit_share), (20, Some(0.5), Some(0.0)));
    assert_eq!((h.clock_mhz.unwrap().mean, h.clock_mhz.unwrap().max), (2611.5, 2640.0));
    assert_eq!(h.core_mv.unwrap().mean, 952.5);
    let point = h.common_point.unwrap();
    assert_eq!((point.mv, point.n, point.mean_mhz), (950, 19, 2610.0));
    assert_eq!(p.window_1pct_low_fps.unwrap().mean, 78.0);
    assert_eq!(p.window_mean_frame_ms.unwrap().mean, 10.0);
    let row = p.gpu_row().unwrap();
    let card = health(std::slice::from_ref(&rep), "rdr2.exe", 180);
    assert!(card.last.rows.contains(&row));
    assert!(card.last.rows.iter().any(|(k, v)| k == "At 950 mV" && v.starts_with("2610 MHz avg")));
    let json = serde_json::to_string(&rep).unwrap();
    assert_eq!(serde_json::from_str::<Report>(&json).unwrap(), rep);
}

#[test]
fn unmatched_power_never_uses_a_whole_session_average() {
    let mut r = Recorder::new("rdr2.exe", 0);
    for i in 1..=30 {
        let mut s = sample(i);
        if i <= 15 {
            s.fps = f64::NAN;
        } else {
            s.gpu_watts = f64::NAN;
        }
        if i <= 21 {
            s.gpu_usage = f64::NAN;
        }
        s.gpu_limit_heat = None;
        r.add(&s, 3100, &Extras::default());
    }
    let rep = r.finish(150).unwrap();
    assert!(rep.fps.is_some() && rep.gpu_watts.is_some() && rep.fps_per_watt().is_none());
    let p = rep.performance.unwrap();
    assert!(p.high_load.is_none() && p.session.thermal_limit_share.is_none());
    assert_eq!(p.paired_power_n, 0);
}

#[test]
fn no_numeric_game_fps_without_a_game_or_with_zero_values() {
    let mut x = sample(1);
    assert_eq!(x.game_fps(""), None);
    assert_eq!(x.game_fps("acodyssey.exe"), None);
    for v in [0.0, f64::NAN, -1.0, f64::INFINITY, 1200.0] {
        x.fps = v;
        assert_eq!(x.game_fps("rdr2.exe"), None);
    }
}
