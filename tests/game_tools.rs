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
fn only_hwinfo_is_asked_again_and_never_forced() {
    let mut c = Closing::new(Hwinfo);
    for t in [0, 4000, 8000, 12_000] {
        assert_eq!(c.step(t, true, false, true, true), Request);
        assert_eq!(c.step(t + 3999, true, false, true, true), Wait);
    }
    assert_eq!(c.step(16_000, true, false, false, true), LeftOpen);
    let mut c = Closing::new(Hwinfo);
    assert_eq!(c.step(0, true, false, false, true), Request);
    assert_eq!(c.step(4000, true, false, false, true), Request);
    assert_eq!(c.step(5000, false, false, false, true), Finished);
    for t in [Afterburner, Rtss] {
        let mut c = Closing::new(t);
        assert_eq!(c.step(0, true, false, false, true), Request);
        assert_eq!(c.step(4000, true, false, false, true), LeftOpen);
    }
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
    assert!(s
        .reconcile(10_000, scan(&["RDR2.exe", "ACOdyssey.exe"]), en, ALL, ALL)
        .is_empty());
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

#[test]
fn afterburner_early_exit_allows_one_retry_during_the_same_game() {
    use victus::policy::game_tools::MsiStart;
    let mut session = Session::default();
    let options = [false, false, true];
    assert_eq!(session.reconcile(0, Some(20), options, NONE, NONE), vec![Launch(Afterburner)]);
    let mut startup = MsiStart::Watching { second: false };
    startup.lost(800, true);
    assert!(!startup.poll(1000, true, false, None));
    assert!(startup.poll(5100, true, false, None));
    session.retry(Afterburner);
    assert_eq!(
        session.reconcile(5100, Some(20), options, NONE, NONE),
        vec![Launch(Afterburner)]
    );
    startup.lost(6000, true);
    for t in [6500, 11000, 20000, 650000] {
        assert!(!startup.poll(t, true, false, None));
        assert!(session.reconcile(t, Some(20), options, NONE, NONE).is_empty());
    }
    assert_eq!(startup, MsiStart::Failed);
}

#[test]
fn afterburner_handoff_game_exit_and_late_manual_close_cancel_retries() {
    use victus::policy::game_tools::MsiStart;
    for (eligible, other, time) in [(true, true, 1500), (false, false, 1400), (true, false, 90000)] {
        let mut startup = MsiStart::Watching { second: false };
        startup.lost(700, true);
        assert!(!startup.poll(time, eligible, other, None));
        assert!(!startup.poll(time + 4500, true, false, None));
    }
    let mut active = MsiStart::Watching { second: false };
    assert!(!active.poll(12000, true, true, Some(12)));
    assert_eq!(active, MsiStart::Running);
    active.lost(28000, false);
    assert!(!active.poll(33000, true, false, None));
}

#[test]
fn last_used_frame_limits_and_disabled_omen_switches_survive_upgrade() {
    let s = Settings::load(Some(
        r#"{"GameTuning":{"farcry5.exe":{"Fps":100},"rdr2.exe":{"Fps":120}},"OMENWithGames":false,"AfterburnerWithGames":true}"#,
    ));
    let again = Settings::load(Some(&s.to_json()));
    assert!(!again.omen_games && !again.omen_tap && again.afterburner_games);
    assert_eq!(again.prefs("farcry5.exe").fps, 100);
    assert_eq!(again.prefs("rdr2.exe").fps, 120);
}

/// 13.3.1: a switch never looks on while its tool stays closed, and a switched-off tool that
/// Victus did not start says why it is still open, in both languages.
#[test]
fn sensors_switches_explain_their_real_state() {
    use victus::arabic::{contains_arabic, tr};
    use victus::draw::{palette::WARM, Cmd};
    let text_of = |frame: &ui::Frame, wanted: &str| {
        frame.cmds.iter().find_map(|c| match c {
            Cmd::Text { text, color, .. } if text == wanted => Some(*color),
            _ => None,
        })
    };
    let policy = "Off for rdr2.exe: Companion policy is Eco · as needed.";
    let v = View {
        afterburner_games: true,
        rtss_games: false,
        tool_status: ["Managed", "Already open", "Ready"].map(str::to_string),
        tool_off: [String::new(), String::new(), policy.to_string()],
        ..Default::default()
    };
    let page = Ui { page: Some(Page::Sensors), ..Default::default() };
    let en = ui::build(&v, &page);
    assert_eq!(text_of(&en, policy), Some(WARM));
    assert_eq!(text_of(&en, "Off. Still open because Victus did not start it; close it yourself."), Some(WARM));
    assert!(text_of(&en, "Starts in the tray with your games. Keeps your GPU settings.").is_none());
    let ar = ui::build(&v, &Ui { arabic: true, ..page });
    let translated = tr(policy);
    assert!(contains_arabic(&translated) && translated.contains("rdr2.exe") && translated.contains(&tr("Eco · as needed")), "{translated}");
    assert_eq!(text_of(&ar, &translated), Some(WARM));
    // Without a policy or a leftover process, the switch keeps its usual help.
    let plain = View { afterburner_games: true, ..Default::default() };
    let en = ui::build(&plain, &page);
    assert!(text_of(&en, "Starts in the tray with your games. Keeps your GPU settings.").is_some());
    assert!(text_of(&en, "Manual start. Victus leaves this tool to you.").is_some());
}

#[test]
fn tuning_page_says_when_rtss_waits_for_missing_fps() {
    use victus::policy::tuning::Key;
    let mut prefs = victus::policy::tuning::Preferences::default();
    prefs.set(Key::Tools, 1);
    prefs.set(Key::Limit, 1);
    prefs.set(Key::Capture, 1);
    let game = || vec![("rdr2.exe".to_string(), String::new())];
    let v = View { rtss_games: true, tuning: prefs, games: game(), selected_game: Some(0), ..Default::default() };
    let frame = ui::build(&v, &Ui { page: Some(Page::Tuning), ..Default::default() });
    let wanted = "RTSS starts for this game only when sensor polls show no FPS (Measure only with Sensor polls only).";
    assert!(frame.cmds.iter().any(|c| matches!(c, victus::draw::Cmd::Para { text, .. } if text == wanted)));
    // The default policy keeps the usual waiting note.
    let v = View { rtss_games: true, games: game(), selected_game: Some(0), ..Default::default() };
    let frame = ui::build(&v, &Ui { page: Some(Page::Tuning), ..Default::default() });
    let waiting = "Waiting for this game. Existing RTSS settings return when the session ends.";
    assert!(frame.cmds.iter().any(|c| matches!(c, victus::draw::Cmd::Para { text, .. } if text == waiting)));
    let frame = ui::build(&v, &Ui { page: Some(Page::Tuning), ..Default::default() });
    assert!(!frame.cmds.iter().any(|c| matches!(c, victus::draw::Cmd::Para { text, .. } if text == wanted)));
}

#[test]
fn new_messages_are_translated() {
    use victus::arabic::{contains_arabic, tr};
    for s in [
        "Could not save this switch, so it is unchanged. Access is denied.",
        "Not saved yet. Press Save global or Save for selected game.",
        "Not saved yet. Press Save. The running game keeps its current profile until it closes.",
        "Global saved. Applies after the running game closes.",
        "Global saved. Applies next game session.",
        "Saved for rdr2.exe. Applies after the running game closes.",
        "Auto CPU off. Nothing else starts with games.",
        "Auto CPU off. These have their own switches and still start with games: RTSS, OMEN.",
        "Auto paused for this game: another program (OMEN or Windows) changed the CPU power settings. Turn Auto off and on to apply again; the next game starts normally.",
        "rdr2.exe: another program changed the CPU power settings. Turn Auto off and on to apply again.",
        "OMEN is busy. Change mouse clicks after the current operation finishes.",
        "OMEN is busy. Try again after the current operation finishes.",
    ] {
        assert!(contains_arabic(&tr(s)), "{s} -> {}", tr(s));
        assert!(!tr(s).contains("Press") && !tr(s).contains("another program"), "{s} -> {}", tr(s));
    }
    assert!(tr("Saved for rdr2.exe. Applies after the running game closes.").contains("rdr2.exe"));
}
