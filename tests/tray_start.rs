use victus::policy::game_tools::Tool::{Afterburner, Hwinfo, Rtss};
use victus::policy::tray_start::{
    Panel, Startup,
    Step::{Hide, Minimize},
    Window, WATCH_MS,
};

fn normal(title: &str) -> Window<'_> {
    Window {
        title,
        class: "#32770",
        caption: true,
        can_minimize: true,
        ..Default::default()
    }
}

#[test]
fn all_companions_and_secondary_sensors_are_covered() {
    for (tool, name, want) in [
        (Hwinfo, "HWiNFO® 64 v8.42-5900 - Sensor Status", Panel::Sensors),
        (Hwinfo, "Sensor Status", Panel::Sensors),
        (Hwinfo, "HWiNFO64 v8.40", Panel::Main),
        (Hwinfo, "HWiNFO64 - System Summary", Panel::Auxiliary),
        (Afterburner, "MSI Afterburner", Panel::Main),
        (Afterburner, "MSI Afterburner v4.6.6", Panel::Main),
        (Afterburner, "MSI Afterburner hardware monitor", Panel::Auxiliary),
        (Rtss, "RivaTuner Statistics Server 7.3.7", Panel::Main),
        (Rtss, "RTSS", Panel::Main),
    ] {
        assert_eq!(normal(name).panel(tool), Some(want), "{name}");
        assert_eq!(normal(name).startup_panel(tool, true), Some(want), "{name}");
    }
    let sensors = Window {
        popup_owner: true,
        ..normal("HWiNFO64 - Sensor Status")
    };
    assert_eq!(sensors.panel(Hwinfo), Some(Panel::Sensors));
    assert_eq!(sensors.startup_panel(Hwinfo, true), Some(Panel::Sensors));
}

#[test]
fn skinned_panels_without_a_windows_minimize_button() {
    for (t, title) in [(Afterburner, "MSI Afterburner"), (Rtss, "RivaTuner Statistics Server")] {
        let panel = Window {
            title,
            class: "#32770",
            ..Default::default()
        };
        assert_eq!(panel.panel(t), Some(Panel::Main));
        assert_eq!(panel.startup_panel(t, true), Some(Panel::Main));
        assert_eq!(Window { modal: true, ..panel }.panel(t), None);
        assert_eq!(Window { caption: true, ..panel }.panel(t), None);
        assert_eq!(Window { excluded: true, ..panel }.panel(t), None);
    }
}

#[test]
fn prompts_settings_menus_and_overlays_are_left_alone() {
    for (tool, title) in [
        (Hwinfo, "HWiNFO64 License Agreement"),
        (Hwinfo, "HWiNFO64 - Sensor Settings"),
        (Hwinfo, "HWiNFO Warning"),
        (Hwinfo, "HWiNFO64 Welcome"),
        (Afterburner, "MSI Afterburner properties"),
        (Afterburner, "MSI Afterburner update"),
        (Rtss, "RTSS setup"),
        (Rtss, "RTSS error"),
    ] {
        assert_eq!(normal(title).panel(tool), None);
        assert_eq!(normal(title).startup_panel(tool, true), None);
    }
    let w = normal("MSI Afterburner");
    for panel in [
        Window { class: "", ..w },
        Window { modal: true, ..w },
        Window { popup_owner: true, ..w },
        Window { can_minimize: false, ..w },
        Window { excluded: true, ..w },
    ] {
        assert_eq!(panel.panel(Afterburner), None);
    }
}

#[test]
fn never_act_on_another_instance_a_dead_handle_or_an_expired_watch() {
    let mut s = Startup::new(123, 1000);
    for (tm, pid, hwnd) in [
        (1001, Some(0), 1),
        (1001, None, 1),
        (999, Some(123), 1),
        (1001, Some(124), 1),
        (1002, Some(123), 0),
        (1000 + WATCH_MS, Some(123), 1),
    ] {
        assert_eq!(s.step(tm, pid, hwnd, true, false, true), None);
    }
    assert!(!Startup::new(0, 0).active(0, Some(0)));
    assert_eq!(s.step(1200, Some(123), 1, true, false, true), Some(Minimize));
}

#[test]
fn native_minimize_then_manual_restore_is_left_open() {
    let mut s = Startup::new(7, 0);
    assert_eq!(s.step(50, Some(7), 9, true, false, true), Some(Minimize));
    s.hidden(9);
    for now in [100, 500, 1000, 4500, 9000] {
        assert_eq!(s.step(now, Some(7), 9, true, false, true), None);
    }
    // A different sensor window is still covered during startup.
    assert_eq!(s.step(9900, Some(7), 10, true, false, true), Some(Minimize));
    assert_eq!(s.step(9999, Some(7), 10, false, false, true), None);
    assert_eq!(s.step(11000, Some(7), 10, true, false, true), None);
}

#[test]
fn taskbar_minimization_and_ignored_requests_get_a_tray_fallback() {
    let mut s = Startup::new(9, 0);
    assert_eq!(s.step(30, Some(9), 1, true, true, true), Some(Hide));
    assert_eq!(s.step(50, Some(9), 2, true, false, false), Some(Hide));
    assert_eq!(s.step(60, Some(9), 3, true, false, true), Some(Minimize));
    assert_eq!(s.step(120, Some(9), 3, true, false, true), None);
    assert_eq!(s.step(180, Some(9), 3, true, false, true), Some(Hide));
    assert_eq!(s.step(220, Some(9), 4, true, false, true), Some(Minimize));
    assert_eq!(s.step(260, Some(9), 4, true, true, true), Some(Hide));
    for id in 1..=4 {
        assert_eq!(s.step(450, Some(9), id, true, false, true), None);
    }
}

#[test]
fn quiet_start_is_independent_per_launcher_and_per_session() {
    let mut hwi = Startup::new(100, 0);
    let mut msi = Startup::new(101, 10);
    let mut rtss = Startup::new(102, 20);
    assert_eq!(hwi.step(25, Some(100), 1, true, true, true), Some(Hide));
    assert_eq!(msi.step(30, Some(101), 2, true, false, true), Some(Minimize));
    assert_eq!(rtss.step(40, Some(102), 3, true, false, true), Some(Minimize));
    assert_eq!(hwi.step(45, Some(101), 2, true, false, true), None);
    assert!(!hwi.active(WATCH_MS, Some(100)));
    assert!(rtss.active(WATCH_MS, Some(102)));
    let mut next = Startup::new(100, WATCH_MS + 8_000);
    assert_eq!(next.step(WATCH_MS + 8_010, Some(100), 1, true, false, true), Some(Minimize));
}

#[test]
fn a_native_icon_click_can_be_the_first_show_during_startup() {
    let mut s = Startup::new(5, 0);
    s.manual_show(100);
    assert_eq!(s.step(1300, Some(5), 100, true, false, true), None);
    assert_eq!(s.step(2600, Some(5), 101, true, false, true), Some(Minimize));
    s.manual_show(101);
    assert_eq!(s.step(2800, Some(5), 101, true, false, true), None);
}

#[test]
fn quiet_start_parks_each_panel_once_without_minimizing_or_rehiding() {
    for tool in [Afterburner, Hwinfo, Rtss] {
        let mut s = Startup::with_mode(123, 500, true);
        assert!(s.quiet());
        assert_eq!(s.step(501, None, 1, true, false, true), None);
        assert_eq!(s.step(502, Some(124), 1, true, false, true), None);
        assert_eq!(s.step(503, Some(123), 1, true, false, true), Some(Hide), "{tool:?}");
        // A later show is a restore. Even a delayed hide event must not re-arm it.
        assert_eq!(s.step(504, Some(123), 1, true, false, true), None);
        s.hidden(1);
        assert_eq!(s.step(505, Some(123), 1, true, false, true), None);
        assert_eq!(s.step(506, Some(123), 2, true, false, false), Some(Hide));
        assert_eq!(s.step(507, Some(123), 3, true, true, true), Some(Hide));
        assert_eq!(s.step(500 + WATCH_MS, Some(123), 4, true, false, true), None);
    }
}

#[test]
fn quiet_start_releases_the_entire_tool_after_a_native_tray_request() {
    let mut s = Startup::with_mode(10, 0, true);
    s.manual_show(1);
    assert!(!s.active(1, Some(10)));
    assert_eq!(s.step(2, Some(10), 1, true, false, true), None);
    assert_eq!(s.step(3, Some(10), 2, true, false, true), None);
    let mut next = Startup::with_mode(11, 0, true);
    assert_eq!(next.step(4, Some(11), 1, true, false, true), Some(Hide));
}

#[test]
fn quiet_start_does_not_guess_from_unrecognized_windows_or_translated_dialogs() {
    let independent = Window { class: "OtherFrame", ..normal("Other panel") };
    for tool in [Afterburner, Rtss, Hwinfo] {
        assert_eq!(independent.startup_panel(tool, false), Some(Panel::Main));
        assert_eq!(independent.startup_panel(tool, true), None);
        for title in [
            "HWiNFO64 - إعدادات",
            "HWiNFO64 - Sensor Status - تنبيه",
            "تنبيه - HWiNFO64",
            "MSI Afterburner - تأكيد",
            "RTSS - خيارات",
        ] {
            assert_eq!(Window { title, ..independent }.startup_panel(tool, true), None);
        }
    }
    assert_eq!(normal("Sensor Status - HWiNFO® 64 v8.42-5900").startup_panel(Hwinfo, true), Some(Panel::Sensors));
    assert_eq!(Window { modal: true, ..normal("RTSS") }.startup_panel(Rtss, true), None);
    assert_eq!(Window { excluded: true, ..normal("MSI Afterburner") }.startup_panel(Afterburner, true), None);
    assert_eq!(Window { popup_owner: true, ..normal("HWiNFO64") }.startup_panel(Hwinfo, true), None);
}

#[test]
fn quiet_start_knows_the_current_hwinfo_sensor_title() {
    let title = "HWiNFO® 64 v8.60-6120 Sensors Status";
    for name in [title.to_string(), format!("{title} {{4.4%}}")] {
        assert_eq!(normal(&name).startup_panel(Hwinfo, true), Some(Panel::Sensors), "{name}");
    }
    assert_eq!(normal("HWiNFO® 64 v8.60-6120 Sensors Status problem").startup_panel(Hwinfo, true), None);
}
