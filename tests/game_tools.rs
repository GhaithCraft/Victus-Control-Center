//! Scenarios for the real policy. No game, vendor application or GPU required.
use victus::policy::auto_cpu::parse_games;
use victus::policy::auto_profile::{choose_game, game_profile};
use victus::policy::game_tools::{
    Action::{Close, Launch},
    CloseStep::*,
    Closing, Flags, Session,
    Tool::{self, Afterburner, Hwinfo, Rtss},
    START, STOP,
};
use victus::settings::Settings;
use victus::ui::{self, Act, Btn, Page, Tog, Ui, View};

const ALL: Flags = [true; 3];
const NONE: Flags = [false; 3];

#[test]
fn ordered_start_and_last_game_stop() {
    let mut s = Session::default();
    assert!(s.reconcile(0, None, ALL, NONE, NONE).is_empty());
    assert_eq!(
        s.reconcile(5_000, Some(20), ALL, NONE, NONE),
        [Launch(Hwinfo), Launch(Rtss), Launch(Afterburner)]
    );
    for second in [10, 15, 20, 45] {
        // Another game with a different delay and a full-screen task switch.
        assert!(s.reconcile(second * 1000, Some(5), ALL, ALL, ALL).is_empty());
    }
    assert!(s.reconcile(50_000, None, ALL, ALL, ALL).is_empty());
    assert_eq!(s.remaining(64_900), Some(5100));
    assert!(s.reconcile(69_999, None, ALL, ALL, ALL).is_empty());
    assert_eq!(
        s.reconcile(70_000, None, ALL, ALL, ALL),
        [Close(Afterburner), Close(Rtss), Close(Hwinfo)]
    );
    assert!(!s.active());
    assert!(s.reconcile(80_000, None, ALL, ALL, ALL).is_empty());
    assert_eq!(s.reconcile(85_000, Some(5), ALL, NONE, NONE), START.map(Launch));
}

#[test]
fn a_relaunch_and_an_incomplete_scan_restart_the_wait() {
    let mut s = Session::default();
    s.reconcile(0, Some(20), ALL, NONE, NONE);
    s.reconcile(5_000, None, ALL, ALL, ALL);
    assert!(s.reconcile(23_000, Some(5), ALL, ALL, ALL).is_empty());
    assert!(s.playing());
    assert_eq!(s.remaining(23_000), None);
    assert!(s.reconcile(29_000, None, ALL, ALL, ALL).is_empty());
    s.scan_failed();
    assert!(s.reconcile(80_000, None, ALL, ALL, ALL).is_empty());
    assert!(s.reconcile(99_999, None, ALL, ALL, ALL).is_empty());
    assert_eq!(s.reconcile(100_000, None, ALL, ALL, ALL), STOP.map(Close));
}

#[test]
fn every_combination_of_preopened_missing_and_disabled_tools() {
    let mask = |n: usize| START.map(|t| (n & (1 << t.i())) != 0);
    for en in 0..8 {
        for pre in 0..8 {
            for installed in 0..8 {
                let enabled = mask(en);
                let user = mask(pre);
                let available = mask(installed);
                let mut s = Session::default();
                let started = s.reconcile(0, Some(5), enabled, user, NONE);
                let mut owned = NONE;
                for t in START {
                    let i = t.i();
                    assert_eq!(started.contains(&Launch(t)), enabled[i] && !user[i]);
                    owned[i] = started.contains(&Launch(t)) && available[i];
                }
                let live = START.map(|t| user[t.i()] || owned[t.i()]);
                for k in 1..9 {
                    assert!(s.reconcile(k * 5000, Some(5), enabled, live, owned).is_empty());
                }
                assert!(s.reconcile(50_000, None, enabled, live, owned).is_empty());
                let stopped = s.reconcile(55_000, None, enabled, live, owned);
                for t in START {
                    assert_eq!(stopped.contains(&Close(t)), owned[t.i()]);
                    assert!(!(user[t.i()] && stopped.contains(&Close(t))));
                }
            }
        }
    }
}

#[test]
fn a_closed_tool_is_not_restarted_and_a_replacement_is_never_adopted() {
    let mut s = Session::default();
    s.reconcile(0, Some(5), ALL, NONE, NONE);
    let two = [true, false, true];
    assert!(s.reconcile(5_000, Some(5), ALL, two, two).is_empty());
    assert!(s.reconcile(10_000, Some(5), ALL, ALL, two).is_empty());
    assert!(s.reconcile(15_000, None, ALL, ALL, two).is_empty());
    assert_eq!(s.reconcile(20_000, None, ALL, ALL, two), [Close(Afterburner), Close(Hwinfo)]);
}

#[test]
fn retry_and_individual_switches_apply_during_a_game() {
    let mut s = Session::default();
    let pair = [true, true, false];
    assert_eq!(s.reconcile(0, Some(20), pair, NONE, NONE), [Launch(Hwinfo), Launch(Rtss)]);
    assert_eq!(s.reconcile(5000, Some(20), ALL, pair, pair), [Launch(Afterburner)]);
    assert_eq!(s.reconcile(10_000, Some(20), pair, ALL, ALL), [Close(Afterburner)]);
    let one = [true, false, false];
    assert!(s.reconcile(15_000, Some(20), pair, one, one).is_empty());
    s.retry(Rtss);
    assert_eq!(s.reconcile(15_100, Some(20), pair, one, one), [Launch(Rtss)]);
}

#[test]
fn closing_is_bounded_opt_in_and_only_for_a_hidden_owned_window() {
    let mut c = Closing::default();
    assert_eq!(c.step(0, true, true, false, true), Wait);
    assert_eq!(c.step(520, true, false, false, true), Request);
    assert_eq!(c.step(4519, true, false, true, true), Wait);
    assert_eq!(c.step(4520, true, false, false, true), LeftOpen);
    assert_eq!(c.step(4520, true, false, true, false), LeftOpen);
    assert_eq!(c.step(4520, true, false, true, true), EndHidden);
    assert_eq!(c.step(4521, false, false, true, true), Finished);
    assert_eq!(Closing::default().step(0, false, false, true, true), Finished);
}

#[test]
fn strict_tool_identity_and_absolute_paths() {
    for (t, p) in [
        (Afterburner, r"C:\Program Files (x86)\MSI Afterburner\MSIAfterburner.exe"),
        (Rtss, r"D:\My monitoring folder\RTSS.exe"),
        (Hwinfo, r"C:\Program Files\Victus Pointer Guard\HWiNFO64.EXE"),
        (Hwinfo, r"C:\Tools\HWiNFO32.exe"),
    ] {
        for other in START {
            assert_eq!(other.matches_path(p), t == other);
        }
    }
    for s in [
        r"rtss.exe",
        r"C:RTSS.exe",
        r"\\server\apps\RTSS.exe",
        r"C:\..\RTSS.exe",
        r"C:\apps\.\RTSS.exe",
        r"C:\apps\rtss.exe /q",
        r"C:\folder\RTSS.exe.bak",
        r"C:\fake\RTSS.exe:RTSS.exe",
        r"C:\Temp\MyRTSS.exe",
        r"C:\A\HWiNFOinstaller.exe",
        r"C:\t\msiafterburner.exe.cmd",
        "C:\\00\0\\RTSS.exe",
    ] {
        assert!(!START.into_iter().any(|t| t.matches_path(s)), "{s}");
    }
    assert_eq!(Tool::from_process("mSiAfterburner.EXE"), Some(Afterburner));
    assert_eq!(Tool::from_process("RTSSHooksLoader64.exe"), None);
}

#[test]
fn enabled_with_cpu_off_and_with_a_fixed_profile() {
    let mut cfg = Settings::default();
    let mut s = Session::default();
    assert!(!cfg.auto_cpu);
    cfg.auto_profile.adaptive = false;
    let library = parse_games(&cfg.game_names).unwrap();
    let scan = |names: &[&str]| {
        let games: Vec<_> = names
            .iter()
            .map(|n| n.to_ascii_lowercase())
            .filter(|n| library.contains(n))
            .collect();
        let g = choose_game(&games, &cfg.auto_profile, &cfg.game_profiles);
        (!g.is_empty()).then(|| game_profile(&g, &cfg.auto_profile, &cfg.game_profiles).delay_seconds)
    };
    let en = cfg.game_tools();
    assert!(s.reconcile(0, scan(&["dwm.exe", "editor.exe"]), en, NONE, NONE).is_empty());
    assert_eq!(s.reconcile(5000, scan(&["ACOdyssey.exe"]), en, NONE, NONE), START.map(Launch));
    assert!(s.reconcile(10_000, scan(&["RDR2.exe", "ACOdyssey.exe"]), en, ALL, ALL).is_empty());
    assert!(s.reconcile(15_000, scan(&["rdr2.exe", "RDR2.exe"]), en, ALL, ALL).is_empty());
    assert!(s.reconcile(20_000, scan(&["rdr2.exe"]), en, ALL, ALL).is_empty());
    assert!(s.reconcile(25_000, scan(&["MSIAfterburner.exe"]), en, ALL, ALL).is_empty());
    assert_eq!(s.reconcile(45_000, scan(&[]), en, ALL, ALL), STOP.map(Close));
}

#[test]
fn tool_controls_have_distinct_click_targets() {
    let v = View {
        tool_status: ["Ready", "Not found", "Already open"].map(str::to_string),
        ..Default::default()
    };
    let ui = Ui {
        page: Some(Page::Sensors),
        ..Default::default()
    };
    let frame = ui::build(&v, &ui);
    for action in [
        Act::Toggle(Tog::Rtss),
        Act::Toggle(Tog::Afterburner),
        Act::Toggle(Tog::EndHidden),
        Act::Btn(Btn::ChooseHwinfo),
        Act::Btn(Btn::RescanTools),
        Act::Btn(Btn::TestHwinfo),
    ] {
        let (r, _) = frame.hits.iter().find(|(_, a)| *a == action).unwrap();
        let other = frame
            .hits
            .iter()
            .any(|(q, a)| *a != action && q.x < r.x + r.w && q.x + q.w > r.x && q.y < r.y + r.h && q.y + q.h > r.y);
        assert!(!other, "{action:?} overlaps another control");
    }
}
