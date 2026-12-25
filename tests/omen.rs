use victus::{
    policy::{omen::*, omen_tiles::Pixels, tuning::Context},
    settings::Settings,
    ui::{self, Act, Btn, Page, Tog, Ui, View},
};

fn start(s: &mut Schedule) {
    s.update(true, Some(true), true);
    assert_eq!(s.next(0), Some(Task::Performance));
    s.start(Task::Performance);
    assert_eq!(s.next(5000), None);
    s.finish(6700, Some(Mode::Performance), true);
}
#[test]
fn upgrade_defaults_off_and_keeps_profiles() {
    let mut settings = Settings::load(Some(
        r#"{"GameTuning":{"rdr2.exe":{"Fps":120}},"AutoCPU":false,"RTSSWithGames":false}"#,
    ));
    assert!(!settings.omen_games);
    settings.omen_games = true;
    let again = Settings::load(Some(&settings.to_json()));
    assert!(again.omen_games && !again.auto_cpu && !again.rtss_games);
    assert_eq!(again.prefs("rdr2.exe").fps, 120);
}
#[test]
fn each_game_chooses_its_own_omen_switch() {
    let listed: Vec<String> = ["farcry5.exe", "ghostoftsushima.exe", "rdr2.exe"].map(String::from).into();
    let on = |s: &Settings| listed.iter().map(|g| s.use_omen_for(g)).collect::<Vec<_>>();
    // From off, the first choice turns switching on for that game alone.
    let mut s = Settings::default();
    s.toggle_omen_for("ghostoftsushima.exe", &listed);
    assert_eq!(on(&s), [false, true, false]);
    let mut s = Settings::load(Some(&s.to_json()));
    assert!(!s.use_omen_for("added-later.exe"));
    s.toggle_omen_for("rdr2.exe", &listed);
    assert_eq!(on(&s), [false, true, true]);
    // The main switch off keeps the choice for the next time.
    s.omen_games = false;
    assert_eq!(on(&s), [false; 3]);
    s.omen_games = true;
    assert_eq!(on(&s), [false, true, true]);
    s.toggle_omen_for("rdr2.exe", &listed);
    s.toggle_omen_for("ghostoftsushima.exe", &listed);
    assert!(!s.omen_games && s.omen_only.is_none());
    // Settings of earlier versions: every listed game, until one is taken out.
    let mut s = Settings::load(Some(r#"{"OMENWithGames":true}"#));
    assert_eq!(on(&s), [true; 3]);
    s.toggle_omen_for("rdr2.exe", &listed);
    assert_eq!(on(&s), [true, true, false]);
}
#[test]
fn never_controls_an_idle_unowned_hub() {
    for (enabled, playing, ac) in [
        (false, true, true),
        (false, false, true),
        (true, false, true),
        (true, true, false),
        (true, false, false),
    ] {
        let mut s = Schedule::default();
        s.update(enabled, Some(playing), ac);
        assert_eq!(s.next(10), None);
    }
}
#[test]
fn shared_game_boundary_and_failed_scans() {
    let mut s = Schedule::default();
    start(&mut s);
    for playing in [Some(true), Some(true), None, Some(true), None] {
        s.update(true, playing, true);
        assert_eq!(s.next(10_000), None);
        assert_eq!(s.verified, Some(Mode::Performance))
    }
    s.update(true, Some(false), true);
    assert_eq!(s.next(15_000), Some(Task::Balanced));
    s.start(Task::Balanced);
    s.finish(17000, Some(Mode::Balanced), false);
    assert_eq!(s.next(20000), None);
    start(&mut s);
}
#[test]
fn disable_or_unplug_even_during_bad_scan() {
    for (enabled, ac) in [(false, true), (true, false)] {
        let mut s = Schedule::default();
        start(&mut s);
        s.update(enabled, None, ac);
        assert_eq!(s.next(6800), Some(Task::Balanced));
        s.start(Task::Balanced);
        s.finish(7000, Some(Mode::Balanced), false);
        s.update(enabled, Some(true), ac);
        assert_eq!(s.next(8000), None);
        s.update(true, Some(true), true);
        assert_eq!(s.next(9000), Some(Task::Performance));
    }
}
#[test]
fn startup_resume_or_restore_only_after_snapshot() {
    for game in [true, false] {
        let mut s = Schedule::default();
        s.pending = true;
        s.update(true, None, true);
        assert_eq!(s.next(5), None);
        s.update(true, Some(game), true);
        assert_eq!(s.next(10), Some(if game { Task::Performance } else { Task::Balanced }));
    }
    let mut s = Schedule::default();
    s.pending = true;
    s.update(false, None, true);
    assert_eq!(s.next(100), Some(Task::Balanced));
}
#[test]
fn balanced_failure_keeps_obligation_and_bounds_retries() {
    let mut s = Schedule::default();
    start(&mut s);
    s.stop();
    for i in [10000, 25000] {
        assert_eq!(s.next(i), Some(Task::Balanced));
        s.start(Task::Balanced);
        s.finish(i, None, true);
        assert_eq!(s.next(i + 14999), None);
    }
    assert!(s.pending);
    assert_eq!(s.next(100000), None);
    s.retry();
    assert_eq!(s.next(100001), Some(Task::Balanced));
}
#[test]
fn performance_failure_cannot_claim_success_or_loop() {
    for touched in [false, true] {
        let mut s = Schedule::default();
        s.update(true, Some(true), true);
        s.start(Task::Performance);
        s.finish(50, None, touched);
        assert_eq!(s.verified, None);
        assert_eq!(s.next(500000), None);
        s.update(true, Some(false), true);
        assert_eq!(s.next(500001), touched.then_some(Task::Balanced));
    }
}
#[test]
fn exit_while_performance_is_being_requested() {
    let mut s = Schedule::default();
    s.update(true, Some(true), true);
    s.start(Task::Performance);
    s.update(true, Some(false), true);
    assert!(!s.requested());
    s.finish(300, None, true);
    assert_eq!(s.next(300), Some(Task::Balanced));
    s.start(Task::Balanced);
    s.update(true, Some(true), true);
    s.finish(600, None, true);
    assert_eq!(s.next(600), Some(Task::Performance));
}
#[test]
fn read_only_check_does_not_take_ownership() {
    let mut s = Schedule::default();
    s.update(false, Some(false), true);
    s.start(Task::Check);
    assert!(!s.test());
    s.finish(10, Some(Mode::Performance), false);
    s.stop();
    assert_eq!(s.next(100), None);
    assert!(!s.pending);
}
#[test]
fn explicit_test_ends_balanced_even_if_first_readback_failed() {
    for state in [Some(Mode::Performance), None] {
        let mut s = Schedule::default();
        assert!(s.test());
        assert_eq!(s.next(0), Some(Task::Performance));
        s.start(Task::Performance);
        s.finish(100, state, true);
        assert_eq!(s.next(300), None);
        assert_eq!(s.next(900), Some(Task::Balanced));
        assert_eq!(s.tested_performance, state.is_some());
        s.start(Task::Balanced);
        s.finish(1200, Some(Mode::Balanced), false);
        assert!(!s.testing && !s.pending);
        assert_eq!(s.next(1300), None)
    }
}
#[test]
fn auto_test_blocked_during_play_and_interrupted_by_a_game() {
    let mut s = Schedule::default();
    start(&mut s);
    assert!(!s.test());
    let mut s = Schedule::default();
    assert!(s.test());
    s.start(Task::Performance);
    s.finish(30, Some(Mode::Performance), true);
    s.update(true, Some(true), true);
    assert!(!s.testing && s.requested());
    assert_ne!(s.next(900), Some(Task::Balanced));
}
#[test]
fn identify_only_the_omen_row_not_global_performance() {
    use Role::*;
    let n = |name, x, y, w, h| Node {
        role: role(name, "").unwrap(),
        x,
        y,
        w,
        h,
    };
    let mut nodes = vec![
        n("PERFORMANCE", 13, 93, 140, 34),
        n("Power Mode", 496, 157, 120, 18),
        n("ECO", 883, 268, 34, 14),
        n("Balanced", 1096, 268, 76, 14),
        n("Performance", 1317, 268, 106, 14),
        n("Performance Control", 67, 567, 160, 34),
        n("VICTUS Laptop", 56, 491, 156, 32),
    ];
    assert_eq!(nodes[6].role, Device);
    assert_eq!(nodes[5].role, Page);
    assert_eq!(row(&nodes), Some([2, 3, 4]));
    nodes.push(n("Performance", 1267, 201, 207, 110));
    assert_eq!(row(&nodes), Some([2, 3, 7]));
    nodes.remove(1);
    assert_eq!(row(&nodes), None);
    assert_eq!(role("Auto Power Mode Settings", ""), None);
    assert_eq!(role("Performance Control", ""), Some(Page));
    assert_eq!(role("Advanced Settings", ""), None);
    assert_eq!(role("Balanced, selected", ""), Some(Tile(Mode::Balanced)));
}
#[test]
fn duplicate_missing_or_misaligned_tiles_fail_closed() {
    let mut v = vec![Node {
        role: Role::Thermal,
        x: 0,
        y: 300,
        w: 150,
        h: 25,
    }];
    for i in 0..2 {
        for (j, m) in [Mode::Eco, Mode::Balanced, Mode::Performance].into_iter().enumerate() {
            v.push(Node {
                role: Role::Tile(m),
                x: 350 + 200 * j as i32,
                y: 140 + 140 * i,
                w: 160,
                h: 100,
            });
        }
    }
    assert_eq!(row(&v), None);
    v.truncate(4);
    assert!(row(&v).is_some());
    v[3].y += 75;
    assert_eq!(row(&v), None);
    v.pop();
    assert_eq!(row(&v), None);
    assert_eq!(selection([None, None, None]), None);
    assert_eq!(selection([None, Some(true), Some(true)]), None);
    assert_eq!(selection([Some(false), Some(true), Some(false)]), Some(Mode::Balanced));
}
fn fake(active: usize) -> Vec<u8> {
    let mut b = vec![10; 1200 * 620 * 4];
    let mut fill = |x: usize, y: usize, w: usize, h: usize, r: u8, g: u8, blue: u8| {
        for yy in y..y + h {
            for xx in x..x + w {
                let j = (yy * 1200 + xx) * 4;
                b[j..j + 4].copy_from_slice(&[blue, g, r, 255])
            }
        }
    };
    for i in 0..3 {
        let x = 350 + 235 * i;
        if i == active {
            fill(x, 162, 206, 110, 230, 90, 62)
        }
        fill(x + 2, 164, 202, 106, 25, 25, 25);
        let c = if i == active { 220 } else { 110 };
        fill(x + 91, 193, 24, 18, c, c, c);
        let w = [36, 74, 102][i];
        fill(x + 103 - w / 2, 231, w, 11, c, c, c);
    }
    b
}
#[test]
fn visual_readback_all_three_modes_and_incomplete_frame() {
    let find = |bgra: &[u8]| Pixels { w: 1200, h: 620, bgra }.find();
    for (i, m) in [Mode::Eco, Mode::Balanced, Mode::Performance].into_iter().enumerate() {
        let b = fake(i);
        assert_eq!(find(&b).unwrap().mode, m);
        assert_eq!(find(&b[2..]), None)
    }
    let mut b = fake(2);
    b[(230 * 1200 * 4)..(250 * 1200 * 4)].fill(25);
    assert_eq!(find(&b), None);
    assert_eq!(find(&vec![0; 1200 * 620 * 4]), None)
}
#[test]
fn automation_has_real_controls_in_its_own_page() {
    let frame = ui::build(
        &View::default(),
        &Ui {
            page: Some(Page::Omen),
            ..Default::default()
        },
    );
    for act in [
        Act::Toggle(Tog::Omen),
        Act::Btn(Btn::TestOmen),
        Act::Btn(Btn::CheckOmen),
        Act::Nav(Page::Games),
    ] {
        let (r, _) = frame.hits.iter().find(|(r, a)| *a == act && r.x >= 236.).unwrap();
        assert!(r.y >= 84. && r.x >= 236. && r.w >= 100.);
    }
}
#[test]
fn unverified_omen_never_matches_a_known_session() {
    let old = Context::default();
    let mut c = old.clone();
    c.omen = "Unconfirmed".into();
    assert!(!c.matches(&c) && !c.matches(&old));
    c.omen = "Performance".into();
    assert!(c.matches(&c) && !c.matches(&old));
    assert!(c.name().contains("OMEN Performance"));
}

#[test]
fn charger_reconnect_unblocks_a_battery_locked_restore() {
    let mut s = Schedule::default();
    start(&mut s);
    s.update(true, Some(false), false);
    for t in [10_000, 30_000] {
        assert_eq!(s.next(t), Some(Task::Balanced));
        s.start(Task::Balanced);
        s.finish(t, None, true);
    }
    assert_eq!(s.next(55_000), None);
    s.update(true, Some(false), true);
    assert_eq!(s.next(55_000), Some(Task::Balanced));
}

#[test]
fn visual_balanced_precedes_the_real_hp_controls() {
    // A fresh Performance Control page can paint before the provider is ready.
    let mut p = Probe::default();
    let b = Some(Mode::Balanced);
    let high = Some(Mode::Performance);
    assert_eq!(p.observe(Task::Performance, None, false, 0, false), Step::Wait);
    assert_eq!(p.observe(Task::Performance, b, false, 5000, false), Step::Wait);
    assert_eq!(p.observe(Task::Performance, b, false, 5550, false), Step::Wait);
    assert_eq!(p.observe(Task::Performance, agree(b, b), true, 6000, false), Step::Background);
    assert!(p.tried.is_empty());
    p.sent_via(Route::Select, 6010);
    assert_eq!(p.observe(Task::Performance, high, true, 6600, false), Step::Wait);
    assert_eq!(
        p.observe(Task::Performance, high, true, 7150, false),
        Step::Confirm(Mode::Performance)
    );
    assert_eq!(p.tried, [Route::Select]);
}
#[test]
fn ignored_window_request_can_still_use_a_late_provider() {
    let mut p = Probe::default();
    let b = Some(Mode::Balanced);
    let high = Some(Mode::Performance);
    for time in [0, 550, 1100, 1650, 2200] {
        assert_eq!(p.observe(Task::Performance, b, false, time, false), Step::Wait);
    }
    assert_eq!(p.observe(Task::Performance, b, false, 2750, false), Step::Background);
    p.sent_via(Route::Window, 2750);
    assert_eq!(p.observe(Task::Performance, b, true, 3400, false), Step::Wait);
    assert_eq!(p.observe(Task::Performance, b, true, 3950, false), Step::Wait);
    assert_eq!(p.observe(Task::Performance, b, true, 5050, false), Step::Background);
    p.sent_via(Route::Select, 5050);
    assert_eq!(p.observe(Task::Performance, high, true, 5700, false), Step::Wait);
    assert_eq!(
        p.observe(Task::Performance, high, true, 6250, false),
        Step::Confirm(Mode::Performance)
    );
    assert_eq!(p.tried, [Route::Window, Route::Select]);
}
#[test]
fn accepted_but_ignored_control_gets_an_alternate_attempt() {
    for (task, m, target) in [
        (Task::Balanced, Mode::Performance, Mode::Balanced),
        (Task::Performance, Mode::Balanced, Mode::Performance),
    ] {
        let mut p = Probe::default();
        p.sent_via(Route::Invoke, 1000);
        assert_eq!(p.observe(task, Some(m), true, 1650, false), Step::Wait);
        assert_eq!(p.observe(task, Some(m), true, 2200, false), Step::Wait);
        assert_eq!(p.observe(task, Some(m), true, 2750, false), Step::Background);
        p.sent_via(Route::Select, 2800);
        assert_eq!(p.observe(task, Some(target), true, 3450, false), Step::Wait);
        assert_eq!(p.observe(task, Some(target), true, 4000, false), Step::Confirm(target));
    }
}
#[test]
fn visual_action_is_opt_in_and_never_repeated() {
    for allow in [false, true] {
        let mut p = Probe::default();
        p.sent_via(Route::Window, 0);
        let b = Some(Mode::Balanced);
        assert_eq!(p.observe(Task::Performance, b, false, 650, allow), Step::Wait);
        assert_eq!(
            p.observe(Task::Performance, b, false, 2300, allow),
            if allow { Step::Background } else { Step::Wait }
        );
        if allow {
            p.sent_via(Route::Mouse, 2300);
            assert_eq!(p.observe(Task::Performance, b, true, 3000, allow), Step::Wait);
            assert_eq!(p.observe(Task::Performance, b, true, 5400, allow), Step::Wait);
        }
        assert_eq!(p.observe(Task::Performance, b, false, 8000, allow), Step::Unchanged);
    }
}
#[test]
fn interrupted_or_conflicting_readback_is_not_a_pass() {
    let mut p = Probe::default();
    let b = Some(Mode::Balanced);
    let high = Some(Mode::Performance);
    assert_eq!(agree(b, high), None);
    assert_eq!(agree(high, b), None);
    assert_eq!(agree(high, None), high);
    assert_eq!(agree(None, b), b);
    for (i, read) in [high, agree(high, b), high, None, high].into_iter().enumerate() {
        assert_eq!(p.observe(Task::Performance, read, true, i as u64 * 550, true), Step::Wait);
    }
    assert_eq!(
        p.observe(Task::Performance, high, true, 2750, true),
        Step::Confirm(Mode::Performance)
    );
}
#[test]
fn no_second_click_if_the_mode_changed_and_reverted() {
    let mut p = Probe::default();
    p.sent_via(Route::Select, 0);
    assert_eq!(
        p.observe(Task::Performance, Some(Mode::Performance), true, 650, true),
        Step::Wait
    );
    assert_eq!(
        p.observe(Task::Performance, Some(Mode::Balanced), true, 1250, true),
        Step::Wait
    );
    assert_eq!(
        p.observe(Task::Performance, Some(Mode::Balanced), true, 2550, true),
        Step::Reverted
    );
}
#[test]
fn read_only_and_already_selected_modes_do_not_dispatch() {
    for task in [Task::Check, Task::Performance, Task::Balanced] {
        let mut p = Probe::default();
        let mode = Mode::target(task).unwrap_or(Mode::Eco);
        assert_eq!(p.observe(task, Some(mode), false, 0, true), Step::Wait);
        assert_eq!(p.observe(task, Some(mode), false, 550, true), Step::Confirm(mode));
        assert!(p.sent.is_none() && p.tried.is_empty());
    }
}
#[test]
fn recovery_keeps_the_actual_cause_and_does_not_claim_a_change() {
    let reason = "OMEN did not switch.";
    let msg = after_restore(reason);
    assert!(msg.contains(reason) && msg.ends_with("Balanced and Auto confirmed."));
    assert!(!msg.contains("restored") && !msg.contains("passed"));
}
#[test]
fn optional_tap_preserves_both_120_fps_profiles() {
    let mut s = Settings::load(Some(
        r#"{"GameTuning":{"rdr2.exe":{"Fps":120},"acodyssey.exe":{"Fps":120}},"OMENWithGames":true}"#,
    ));
    assert!(!s.omen_tap && s.omen_games);
    s.omen_tap = true;
    let s = Settings::load(Some(&s.to_json()));
    assert!(s.omen_tap && s.omen_games);
    for game in ["rdr2.exe", "acodyssey.exe"] {
        assert_eq!(s.prefs(game).fps, 120)
    }
}
#[test]
fn visible_tap_switch_has_its_own_hit_box() {
    let frame = ui::build(
        &View::default(),
        &Ui {
            page: Some(Page::Omen),
            ..Default::default()
        },
    );
    let rect = |toggle| frame.hits.iter().find(|(_, a)| *a == Act::Toggle(toggle)).unwrap().0;
    let (first, second) = (rect(Tog::Omen), rect(Tog::OmenTap));
    assert!(first.x + first.w < second.x && second.x + second.w < 1160.);
}

#[test]
fn slow_launch_still_gets_two_samples_before_request_and_after_switch() {
    // Replay the cold launch in both directions. In 13.2.0 the 25-second
    // loop expired between the two initial reads. The switch is simulated.
    for (task, from, to) in [
        (Task::Performance, Mode::Balanced, Mode::Performance),
        (Task::Balanced, Mode::Performance, Mode::Balanced),
    ] {
        let mut clock = HubDeadline::default();
        let mut p = Probe::default();
        for now in [1_500, 8_000, 10_000, 24_000] {
            assert!(clock.open(now));
            assert_eq!(p.observe(task, None, false, now, true), Step::Wait);
        }
        assert!(clock.first_read(24_900));
        assert_eq!(p.observe(task, Some(from), true, 24_900, true), Step::Wait);
        assert!(p.tried.is_empty());
        assert!(clock.open(25_450));
        assert_eq!(p.observe(task, Some(from), true, 25_450, true), Step::Background);
        p.sent_via(Route::Select, 25_500);
        assert_eq!(p.observe(task, Some(to), true, 26_150, true), Step::Wait);
        assert!(clock.open(26_700));
        assert_eq!(p.observe(task, Some(to), true, 26_700, true), Step::Confirm(to));
        assert_eq!(p.tried, [Route::Select]);
    }
}

#[test]
fn late_reading_does_not_reopen_an_expired_window_or_extend_it_forever() {
    let mut slow = HubDeadline::default();
    assert!(!slow.first_read(40_000));
    assert!(!slow.open(40_100));
    let mut flicker = HubDeadline::default();
    assert!(flicker.first_read(39_950));
    let end = flicker.limit_ms();
    assert!(flicker.open(54_900));
    for now in [40_100, 50_000, end, end + 350] {
        assert!(!flicker.first_read(now));
    }
    assert!(!flicker.open(end));
    assert!(end < WORKER_TIMEOUT_MS && (WORKER_TIMEOUT_MS as i64) < PARENT_TIMEOUT_MS);
}

#[test]
fn fast_hub_still_responds_without_waiting_for_the_load_budget() {
    let mut clock = HubDeadline::default();
    let mut p = Probe::default();
    assert!(clock.first_read(100));
    assert_eq!(
        p.observe(Task::Performance, Some(Mode::Performance), true, 100, false),
        Step::Wait
    );
    assert_eq!(
        p.observe(Task::Performance, Some(Mode::Performance), true, 650, false),
        Step::Confirm(Mode::Performance)
    );
    assert!(clock.open(24_900) && !clock.open(25_000));
    assert!(p.tried.is_empty());
}

#[test]
fn navigate_device_then_page_and_switch_only_inside_the_three_mode_row() {
    let control = |role, x| Node {
        role,
        x,
        y: 165,
        w: 150,
        h: 70,
    };
    let mut nodes = vec![
        control(Role::Tile(Mode::Performance), 20), // global shortcut
        control(Role::Device, 20),
    ];
    assert_eq!(navigation(&nodes), Some(1));
    assert!(row(&nodes).is_none());
    let task = Task::Performance;
    let mut device = NavAttempt::default();
    assert_eq!(device.next(5000, true), NavAction::Mouse);
    device.record(NavAction::Mouse, true, 5000);
    assert_eq!(device.next(5900, true), NavAction::Wait);
    // The first click was delivered but did not open the submenu yet.
    assert_eq!(device.next(8100, true), NavAction::Control);
    device.record(NavAction::Control, true, 8100);
    assert_eq!(device.next(14500, true), NavAction::Wait);
    nodes.push(control(Role::Page, 20));
    assert_eq!(navigation(&nodes), Some(2));
    assert!(can_click(true, task, Role::Page, None));
    nodes.push(control(Role::Power, 420));
    assert_eq!(navigation(&nodes), None);
    assert!(row(&nodes).is_none());
    for (i, m) in [Mode::Eco, Mode::Balanced, Mode::Performance].into_iter().enumerate() {
        nodes.push(control(Role::Tile(m), 540 + 200 * i as i32));
    }
    assert_eq!(row(&nodes), Some([4, 5, 6]));
    assert_eq!(navigation(&nodes), None);
    let mut probe = Probe::default();
    let mut budget = HubDeadline::default();
    assert!(budget.first_read(26523));
    assert_eq!(probe.observe(task, Some(Mode::Balanced), true, 26523, true), Step::Wait);
    assert_eq!(probe.observe(task, Some(Mode::Balanced), true, 27100, true), Step::Background);
    assert!(can_click(
        true,
        task,
        nodes[row(&nodes).unwrap()[2]].role,
        Some(Mode::Balanced)
    ));
    probe.sent_via(Route::Mouse, 27120);
    assert_eq!(probe.observe(task, Some(Mode::Balanced), true, 27800, true), Step::Wait);
    assert_eq!(probe.observe(task, Some(Mode::Performance), true, 28500, true), Step::Wait);
    assert_eq!(
        probe.observe(task, Some(Mode::Performance), true, 29100, true),
        Step::Confirm(Mode::Performance)
    );
    assert!(budget.open(29100));
}

#[test]
fn no_desktop_mouse_for_check_or_disabled_permission_or_unrelated_controls() {
    use Mode::*;
    for role in [
        Role::Device,
        Role::Page,
        Role::Power,
        Role::Thermal,
        Role::Tile(Eco),
        Role::Tile(Balanced),
        Role::Tile(Performance),
    ] {
        for mode in [None, Some(Balanced), Some(Eco), Some(Performance)] {
            assert!(!can_click(true, Task::Check, role, mode));
            assert!(!can_click(false, Task::Performance, role, mode));
            assert!(!can_click(false, Task::Balanced, role, mode));
        }
    }
    assert!(!can_click(true, Task::Performance, Role::Tile(Performance), None));
    assert!(!can_click(
        true,
        Task::Performance,
        Role::Tile(Performance),
        Some(Performance)
    ));
    assert!(!can_click(true, Task::Balanced, Role::Tile(Eco), Some(Performance)));
    assert!(!can_click(true, Task::Balanced, Role::Page, Some(Performance)));
    assert!(can_click(true, Task::Balanced, Role::Tile(Balanced), Some(Performance)));
}

#[test]
fn blocked_navigation_can_recover_if_focus_becomes_available() {
    let mut nav = NavAttempt::default();
    nav.record(NavAction::Mouse, false, 100);
    assert_eq!(nav.next(900, true), NavAction::Mouse);
    assert_eq!(nav.next(3400, true), NavAction::Control);
    nav.record(NavAction::Control, true, 3500);
    assert_eq!(nav.next(4500, true), NavAction::Wait);
    assert_eq!(nav.next(9000, false), NavAction::Wait);
    assert_eq!(nav.next(9000, true), NavAction::Mouse);
    nav.record(NavAction::Mouse, true, 9100);
    assert_eq!(nav.next(18000, true), NavAction::Wait);
    let mut blocked = MouseWait::default();
    assert!(blocked.waiting(26_523));
    assert!(!blocked.waiting(30_000));
}

/// The controls of Gaming Hub 1101.2612.3.0, as read on a Victus 16 on 2026-12-24.
#[test]
fn unnamed_fan_curve_checkbox_is_found_by_its_id() {
    use victus::policy::omen_fans::{Anchor, Fan, Group};
    let mut nodes: Vec<Node> = Vec::new();
    for (name, id, x, y, w, h) in [
        ("Power Mode", "PerformancecontrolPower", 494, 153, 115, 28),
        ("ECO", "PerformancecontrolPowerEcoButton", 796, 201, 206, 110),
        ("Balanced", "PerformancecontrolPowerBalancedButton", 1032, 201, 206, 110),
        ("Performance", "PerformancecontrolPowerPerformanceButton", 1267, 201, 206, 110),
        ("MAX", "PerformancecontrolThermalMaxButton", 1051, 471, 51, 17),
        ("AUTO", "PerformancecontrolThermalAutoButton", 1104, 471, 51, 17),
        ("MANUAL", "PerformancecontrolThermalManualButton", 1158, 471, 61, 17),
        ("", "PerformancecontrolThermalFancurveCheckbox", 842, 613, 14, 15),
        ("Reset to default", "PerformancecontrolThermalFancurveResetButton", 885, 738, 149, 37),
    ] {
        if let Some(role) = role(name, id) {
            nodes.push(Node { role, x, y, w, h });
        }
    }
    let row = row(&nodes).unwrap();
    let group = Group::find(Anchor::from_row(&nodes, row), &nodes).unwrap();
    assert_eq!(nodes[group.buttons[2]].role, Role::Fan(Fan::Manual));
    assert_eq!(nodes[group.curve.unwrap()].x, 842);
}
