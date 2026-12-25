use victus::{
    arabic::{contains_arabic, tr},
    policy::{
        activity::Phase,
        adaptive::{ControlConfig, ThermalController},
        auto_profile::{new_auto_session, AutoProfileConfig},
        frame_stream::{Snapshot, SLOTS},
        governor::Mode,
        sample::SensorSample,
        session_report::Report,
        tuning::{self, Context, Key, Live, Preferences},
    },
    settings::{Settings, FC5},
    ui::{self, Act, Btn, Page, Ui, View},
};
fn live(strategy: usize) -> Live {
    Live::new(
        Context {
            prefs: Preferences {
                strategy,
                ..Default::default()
            },
            cpu: AutoProfileConfig {
                cap: 3100,
                floor: 2800,
                target_temp: 78,
                adaptive: true,
                ..Default::default()
            },
            driver: "test".into(),
            plan: "Balanced AC".into(),
            ..Default::default()
        },
        None,
    )
}
fn x(i: i64) -> SensorSample {
    SensorSample {
        poll: 5 * i,
        temp: 73.,
        watts: 25.,
        p_clock: 2990.,
        gpu_usage: 74.,
        gpu_watts: 73.,
        gpu: 65.,
        fps: 90.,
        fps_group: "presentmon [farcry5.exe]".into(),
        fps_low_window: Some(68.),
        ..Default::default()
    }
}
fn slow(i: i64) -> SensorSample {
    SensorSample {
        fps: if i % 2 == 0 { 74. } else { 80. },
        fps_low_window: Some(52.),
        ..x(i)
    }
}
fn step(l: &mut Live, t: &mut ThermalController, cap: u32, s: SensorSample) -> u32 {
    let cfg = ControlConfig {
        target: 78.,
        upper: 3100,
        floor: 2800,
    };
    l.observe(&s, FC5, cap);
    t.step_for_game(s.poll * 1000, &s, cap, &cfg, l).cap
}
fn report(l: &Live) -> Report {
    Report {
        game: FC5.into(),
        insights: Some(l.finish()),
        seconds: 220,
        samples: 44,
        ..Default::default()
    }
}
#[test]
fn preset_preserves_global_and_other_games_and_undo_survives_restart() {
    for raw in [
        r#"{"AutoCPU":true,"OMENWithGames":true,"GameTuning":{"farcry5.exe":{"Fps":100,"Quality":5,"Tools":2},"rdr2.exe":{"Fps":120}}}"#,
        r#"{"GameProfiles":{"farcry5.exe":{"Cap":3300,"Boost":0,"RestorePrevious":true,"EPP":65}}}"#,
        r#"{"GameTuning":{"farcry5.exe":{"Fps":85,"MonitorOnly":true,"Generation":3,"ThermalOnly":true}}}"#,
        "{}",
    ] {
        let orig = Settings::load(Some(raw));
        let mut s = orig.clone();
        s.toggle_fc5().unwrap();
        assert_eq!(s.auto_profile, orig.auto_profile);
        assert_eq!(s.prefs("rdr2.exe"), orig.prefs("rdr2.exe"));
        assert_eq!(s.use_omen_for("rdr2.exe"), orig.omen_games);
        assert!(!s.use_omen_for(FC5));
        let p = s.prefs(FC5);
        assert_eq!((p.fps, p.mode()), (90, Mode::Efficiency));
        assert_eq!(
            (p.quality, p.tools, p.monitor_only, p.generation),
            (
                orig.prefs(FC5).quality,
                orig.prefs(FC5).tools,
                orig.prefs(FC5).monitor_only,
                orig.prefs(FC5).generation
            )
        );
        let c = s.game_profiles[FC5];
        assert!(c.valid() && c.adaptive);
        assert_eq!((c.floor, c.cap, c.target_temp), (2800, 3100, 78));
        let mut s = Settings::load(Some(&s.to_json()));
        s.toggle_fc5().unwrap();
        assert_eq!(s, orig);
    }
}
#[test]
fn preset_button_is_scoped_and_clickable_in_both_languages() {
    for arabic in [false, true] {
        for (name, exists) in [(FC5, true), ("rdr2.exe", false)] {
            let v = View {
                games: vec![(name.into(), String::new())],
                selected_game: Some(0),
                ..Default::default()
            };
            let page = ui::build(
                &v,
                &Ui {
                    arabic,
                    page: Some(Page::Tuning),
                    ..Default::default()
                },
            );
            let act = Act::Btn(Btn::FarCryPreset);
            let hit = page.hits.iter().find(|(_, a)| *a == act);
            assert_eq!(hit.is_some(), exists);
            if let Some((r, _)) = hit {
                assert_eq!(page.hit(r.x + 5., r.y + 5.), Some(act));
            }
        }
    }
    for label in Key::Learn.items() {
        assert!(contains_arabic(&tr(&label)));
    }
    assert!(contains_arabic(&tr(
        "Possible 90 FPS limit. Check the game, driver and RTSS before lowering graphics."
    )));
}
#[test]
fn no_rise_in_steady_play_or_at_gpu_saturation_or_missing_cpu_evidence() {
    for kind in 0..6 {
        let mut l = live(1);
        let mut t = ThermalController::default();
        for k in 1..=20 {
            let s = match kind {
                0 => x(k),
                1 => SensorSample {
                    gpu_usage: 98.,
                    ..slow(k)
                },
                2 => SensorSample { p_clock: 0., ..slow(k) },
                3 => SensorSample {
                    gpu_watts: 11.,
                    ..slow(k)
                },
                4 => SensorSample {
                    fps_low_window: None,
                    ..slow(k)
                },
                _ => SensorSample {
                    temp: if k % 2 == 0 { 67. } else { 76. },
                    ..slow(k)
                },
            };
            assert_eq!(step(&mut l, &mut t, 2900, s), 2900, "kind {kind}, poll {k}");
        }
    }
}
#[test]
fn minute_of_headroom_then_100_mhz_and_rollback_if_no_gain() {
    let mut l = live(1);
    let mut t = ThermalController::default();
    for k in 1..=12 {
        assert_eq!(step(&mut l, &mut t, 2900, slow(k)), 2900);
    }
    assert_eq!(step(&mut l, &mut t, 2900, slow(13)), 3000);
    for k in 14..=18 {
        assert_eq!(step(&mut l, &mut t, 3000, slow(k)), 3000);
    }
    assert_eq!(step(&mut l, &mut t, 3000, slow(19)), 2900);
    assert_eq!(l.finish().tests.no_gain.get(&3000), Some(&1));
    for k in 20..79 {
        assert_eq!(step(&mut l, &mut t, 2900, slow(k)), 2900);
    }
    assert_eq!(step(&mut l, &mut t, 2900, slow(79)), 3000);
}
#[test]
fn useful_increase_is_retained_and_performance_never_tests_down() {
    let mut l = live(2);
    let mut t = ThermalController::default();
    let mut c = 2900;
    for k in 1..=65 {
        c = step(&mut l, &mut t, c, if k <= 13 { slow(k) } else { x(k) });
        if k >= 13 {
            assert_eq!(c, 3000);
        }
    }
    let a = l.finish();
    assert_eq!((a.tests.kept, a.tests.down_tests), (1, 0));
}
#[test]
fn warm_efficient_downstep_and_low_regression_restore_only_with_permission() {
    let mut l = live(1);
    for k in 1..=13 {
        l.observe(&SensorSample { temp: 81., ..x(k) }, FC5, 3100);
    }
    assert_eq!(l.guide(3100, 3100, 2800), 3000);
    for k in 14..=17 {
        l.observe(
            &SensorSample {
                fps_low_window: Some(38.),
                ..x(k)
            },
            FC5,
            3000,
        );
    }
    assert_eq!(l.guide(3000, 3000, 2800), 3000);
    l.observe(&x(18), FC5, 3000);
    assert_eq!(l.guide(3000, 3100, 2800), 3100);
    let tests = l.finish().tests;
    assert_eq!(tests.regression.get(&3000), Some(&1));
    let mut next = live(1);
    next.governor.remember(&tests);
    for k in 101..140 {
        next.observe(&x(k), FC5, 3100);
    }
    assert_eq!(next.guide(3100, 3100, 2800), 3100);
}
#[test]
fn throttling_is_immediate_and_retest_waits_five_minutes() {
    let mut l = live(1);
    let mut t = ThermalController::default();
    let cap = step(&mut l, &mut t, 3100, SensorSample { throttle: true, ..x(1) });
    assert_eq!(cap, 3000);
    for k in 2..61 {
        l.observe(&slow(k), FC5, cap);
        assert_eq!(l.guide(cap, 3100, 2800), cap);
    }
    l.observe(&slow(61), FC5, cap);
    assert_eq!(l.guide(cap, 3100, 2800), 3100);
}
#[test]
fn recovery_cannot_repeat_the_hot_far_cry_raise() {
    let mut l = live(1);
    let mut t = ThermalController::default();
    let mut recovering = false;
    for k in 1..=90 {
        let s = SensorSample { temp: 82., ..x(k) };
        l.observe(&s, FC5, 2800);
        let d = t.step_for_game(
            s.poll * 1000,
            &s,
            2800,
            &ControlConfig {
                floor: 2800,
                upper: 3100,
                target: 78.,
            },
            &mut l,
        );
        recovering |= d.recovering;
        assert_eq!(d.cap, 2800);
    }
    assert!(recovering && l.finish().guard_steps > 0);
    l.observe(&SensorSample { temp: 85., ..x(91) }, FC5, 3000);
    assert_eq!(l.guide(3000, 3100, 2800), 3000);
}
#[test]
fn duplicate_stale_gaps_and_loss_of_focus_cannot_earn_a_raise() {
    let mut l = live(1);
    let mut t = ThermalController::default();
    for i in 1..=12 {
        step(&mut l, &mut t, 2900, slow(i));
    }
    for _ in 0..20 {
        assert_eq!(step(&mut l, &mut t, 2900, slow(12)), 2900);
    }
    let s = slow(13);
    let d = t.step_for_game(
        200000,
        &s,
        2900,
        &ControlConfig {
            floor: 2800,
            upper: 3100,
            target: 78.,
        },
        &mut l,
    );
    assert!(!d.fresh && d.cap == 2900);
    for k in 21..=29 {
        assert_eq!(step(&mut l, &mut t, 2900, slow(k)), 2900);
    }
    l.note_focus(Some(false));
    for k in 30..38 {
        assert_eq!(step(&mut l, &mut t, 2900, slow(k)), 2900);
    }
}
#[test]
fn lower_limit_requires_clustering_and_headroom_and_no_fg_conflict() {
    for k in 0..6 {
        let mut l = live(1);
        l.ctx.cpu.cap = 3500;
        l.ctx.prefs.fps = 100;
        for i in 1..=40 {
            let s = match k {
                1 => SensorSample {
                    gpu_usage: 100.,
                    ..x(i)
                },
                2 => slow(i),
                3 => {
                    l.ctx.prefs.generation = 2;
                    x(i)
                }
                4 => {
                    l.ctx.mixed = true;
                    x(i)
                }
                5 => SensorSample { fps: 100., ..x(i) },
                _ => x(i),
            };
            l.observe(&s, FC5, 3100);
            if k == 0 {
                assert!(l.guide(3100, 3200, 2800) <= 3100);
            }
        }
        let reports = [report(&l)];
        let expected = if k == 0 { Some(90) } else { None };
        assert_eq!(tuning::suspected_limit(&reports, FC5), expected, "case {k}");
        if k == 0 {
            let review = tuning::review(&reports, FC5, 0);
            assert!(review.advice.contains("Possible 90") && !review.advice.contains("lower graphics preset"));
            assert_eq!(l.ctx.prefs.fps, 100);
        }
    }
}
#[test]
fn learned_cap_starts_both_linked_cores_without_changing_recovery() {
    let mut l = live(1);
    l.learned = Some(2900);
    let mut session = new_auto_session(&l.ctx.cpu, [0, 0, 2, 50, 50]);
    let restore = session.restore;
    session.target = session.plan(l.starting_cap());
    assert_eq!(session.target[..2], [2900, 2900]);
    assert_eq!(session.restore, restore);
    assert!(session.valid());
    l.ctx.mixed = true;
    assert_eq!(l.starting_cap(), 3100);
    l.ctx.mixed = false;
    l.learned = Some(2400);
    assert_eq!(l.starting_cap(), 3100);
}
fn push(s: &mut Snapshot, us: u32) {
    s.us[s.pos as usize % SLOTS] = us;
    s.pos += 1;
}
#[test]
fn phases_reconcile_lows_and_hitches_with_sensor_neighbors() {
    let mut l = live(1);
    let mut ring = Snapshot {
        pid: 42,
        pos: 0,
        us: [0; SLOTS],
    };
    l.stream.poll(0, Some(ring.clone()), 90);
    l.observe(&x(1), FC5, 3100);
    for i in 1..=50 {
        for j in 0..100 {
            let us = match (i, j) {
                (2, 30) => 50000,
                (2, 31) => 70000,
                (18, 34) => 340000,
                (28, 48) => 180000,
                (39, 67) => 390000,
                (42, 6) => 220000,
                _ => 10000,
            };
            push(&mut ring, us);
        }
        l.stream.poll(i * 1000, Some(ring.clone()), 90);
        if i % 5 == 0 {
            let mut s = x(i / 5 + 1);
            let mut focus = Some(true);
            if (15..=20).contains(&i) {
                s.gpu_watts = 12.;
            }
            if (25..=30).contains(&i) {
                s.gpu_watts = 10.;
                s.fps = 14.;
            }
            if (35..=40).contains(&i) {
                focus = Some(false);
            }
            l.observe_focus(&s, FC5, 3100, focus);
        }
    }
    let a = l.finish();
    let ph = a.phases.unwrap();
    assert_eq!(ph.play.frames, 1500);
    assert_eq!(ph.play.hitches, 1);
    assert_eq!(ph.menu_or_pause.hitches, 1);
    assert_eq!(ph.loading.hitches, 1);
    assert_eq!(ph.background.hitches, 1);
    assert_eq!(ph.unknown.hitches, 1);
    assert_eq!(ph.play.low01, Some(2e6 / 120000.));
    assert!(ph.play.low1.unwrap() > a.frames.low1.unwrap());
    let slices = [ph.play, ph.loading, ph.menu_or_pause, ph.background, ph.unknown];
    assert_eq!(slices.iter().map(|s| s.hitches).sum::<u64>(), a.frames.stalls);
    assert_eq!(slices.iter().map(|s| s.frames).sum::<u64>(), a.frames.n);
    assert_eq!(slices.iter().map(|s| s.duration_us).sum::<u64>(), a.frames.span_us);
    let events = l.stream.activity.events();
    assert_eq!(events.len(), 5);
    assert_eq!(
        (events[0].phase, events[0].span_us, events[0].worst_frame_us),
        (Phase::Play, 120000, 70000)
    );
    assert_eq!((events[0].before.unwrap().unix, events[0].after.unwrap().unix), (5, 10));
    assert!(events[0].offset_ms >= 1000 && events[0].offset_ms < 2000);
    assert_eq!(events[3].phase, Phase::Background);
}
#[test]
fn unsampled_tail_and_capture_gap_are_unknown() {
    let mut l = live(1);
    let mut ring = Snapshot {
        pid: 37,
        pos: 0,
        us: [0; SLOTS],
    };
    l.stream.poll(0, Some(ring.clone()), 90);
    for t in [1000, 2000, 3000] {
        for j in 0..100 {
            push(&mut ring, if j == 1 { 56000 } else { 10000 });
        }
        l.stream.poll(t, Some(ring.clone()), 90);
        if t == 1000 {
            l.stream.gap();
        }
    }
    let f = l.finish();
    let ph = f.phases.unwrap();
    assert_eq!(ph.unknown.hitches, f.frames.stalls);
    assert_eq!(ph.unknown.frames, f.frames.n);
    assert!(ph.play.low1.is_none() && ph.play.low01.is_none());
}

#[test]
fn all_managed_strategies_hold_without_timing_but_obey_thermal_cuts() {
    for strategy in 0..=2 {
        let mut l = live(strategy);
        let mut t = ThermalController::default();
        for k in 1..=65 {
            let s = SensorSample {
                fps_low_window: None,
                ..slow(k)
            };
            assert_eq!(step(&mut l, &mut t, 3000, s), 3000);
        }
        let s = SensorSample {
            temp: 98.,
            fps_low_window: None,
            ..x(66)
        };
        assert!(step(&mut l, &mut t, 3000, s) < 3000);
        let a = l.finish();
        assert_eq!((a.tests.up_tests, a.tests.down_tests), (0, 0));
    }
}

#[test]
fn interrupted_test_undoes_only_the_outstanding_raise() {
    for mode in 0..4 {
        let mut l = live(1);
        let mut t = ThermalController::default();
        let mut cap = 2900;
        for k in 1..=13 {
            cap = step(&mut l, &mut t, cap, slow(k));
        }
        assert_eq!(cap, 3000);
        let s = slow(14);
        match mode {
            0 => l.observe_focus(&s, FC5, cap, Some(false)),
            1 => l.observe_focus(&s, FC5, cap, None),
            2 => l.observe(
                &SensorSample {
                    fps: f64::NAN,
                    ..s.clone()
                },
                FC5,
                cap,
            ),
            _ => {
                cap = 2800;
                l.observe(&s, FC5, cap);
            }
        }
        let d = t.step_for_game(
            70000,
            &s,
            cap,
            &ControlConfig {
                target: 78.,
                upper: 3100,
                floor: 2800,
            },
            &mut l,
        );
        assert_eq!(d.cap, cap.min(2900));
        if mode != 3 {
            assert_eq!(d.reason, "fps-test-inconclusive");
        }
        let a = l.finish();
        assert_eq!((a.tests.inconclusive, a.tests.kept), (1, 0));
        assert!(a.tests.no_gain.is_empty());
    }
}

#[test]
fn contiguous_raw_windows_survive_a_cap_change_and_a_new_counter_cannot_validate_it() {
    for drop in [false, true] {
        let mut l = live(1);
        let mut t = ThermalController::default();
        let mut cap = 2900;
        let mut ring = Snapshot {
            pid: 42,
            pos: 0,
            us: [0; SLOTS],
        };
        l.stream.poll(0, Some(ring.clone()), 90);
        l.observe(&slow(1), FC5, cap);
        for i in 1..=110 {
            let k = i / 5 + 1;
            let s = slow(k);
            let n = s.fps as usize;
            for _ in 0..n {
                push(&mut ring, 1_000_000 / n as u32);
            }
            if drop && k == 17 {
                l.stream.gap();
            } else {
                l.stream.poll(i * 1000, Some(ring.clone()), 90);
            }
            if i % 5 == 0 {
                cap = step(&mut l, &mut t, cap, s);
                let elevated = (14..if drop { 17 } else { 21 }).contains(&k);
                assert_eq!(cap, if elevated { 3000 } else { 2900 }, "window {k}, drop={drop}");
            }
        }
        let a = l.finish();
        assert_eq!(a.tests.up_tests, 1);
        assert_eq!(a.tests.inconclusive, u32::from(drop));
        assert_eq!(a.tests.no_gain.contains_key(&3000), !drop);
        assert!(a.phases.unwrap().play.low01.is_some());
    }
}

#[test]
fn thermal_envelope_survives_long_mixed_sessions() {
    for strategy in 0..=2 {
        let mut l = live(strategy);
        let mut t = ThermalController::default();
        let mut cap = 3100;
        let cfg = ControlConfig {
            target: 78.,
            upper: 3100,
            floor: 2800,
        };
        for k in 1..=5000 {
            let mut s = match (k / 43) % 5 {
                0 => slow(k),
                1 => x(k),
                2 => SensorSample { temp: 84., ..x(k) },
                3 => SensorSample {
                    temp: if k % 7 == 0 { 90. } else { 76. },
                    gpu_usage: 99.,
                    ..slow(k)
                },
                _ => SensorSample {
                    throttle: k % 23 == 0,
                    temp: if k % 31 == 0 { 98. } else { 75. },
                    ..slow(k)
                },
            };
            if k % 101 == 0 {
                s.fps = f64::NAN;
            }
            let focus = Some(k % 107 != 0);
            l.observe_focus(&s, FC5, cap, focus);
            let d = t.step_for_game(s.poll * 1000, &s, cap, &cfg, &mut l);
            assert!(d.fresh && (2800..=3100).contains(&d.cap) && d.cap % 100 == 0);
            assert!(d.cap <= cap + 100);
            if d.cap > cap {
                assert!(s.temp < 87. && !s.throttle && focus == Some(true));
                assert!(matches!(d.reason, "fps-test-up" | "fps-restore" | "heat-passed"));
                if d.reason != "heat-passed" {
                    assert!(s.temp < 78. && s.fps.is_finite());
                }
                if d.reason == "fps-test-up" {
                    assert!(s.gpu_usage < 95.);
                }
            }
            cap = d.cap;
        }
    }
}

#[test]
fn timeline_is_bounded_and_counts_still_include_omitted_events() {
    use victus::policy::activity::{Activity, Timeline};
    let mut a = Activity::default();
    a.begin(5000);
    for n in 0..17000 {
        a.frame(5000 + n * 80, 70000, true, true);
        a.frame(5070 + n * 80, 10000, false, false);
    }
    let phases = a.finish();
    assert_eq!(phases.unknown.hitches, 17000);
    assert_eq!(phases.omitted_events, 17000 - a.events().len() as u64);
    assert_eq!(a.events().len(), 16384);
    let t = Timeline {
        game: FC5,
        session_start_unix: 42,
        offset_unit: "ms",
        phases: Some(&phases),
        hitches: &a.events()[..2],
    };
    let trace = serde_json::to_value(t).unwrap();
    assert_eq!(trace["Game"], FC5);
    assert_eq!(trace["Phases"]["Unknown"]["Hitches"], 17000);
    assert_eq!(trace["Hitches"][1]["OffsetMs"], 80);
    assert!(trace["Hitches"][1]["Before"].is_null());
}

/// One session at 3.5 GHz with an unconfirmed OMEN mode; `temp` gives each 5-second reading.
/// Returns the cap after each reading.
fn heat_session(n: i64, managed: bool, temp: impl Fn(i64) -> f64) -> Vec<u32> {
    heat_play(n, managed, slow, temp)
}
fn heat_play(n: i64, managed: bool, play: impl Fn(i64) -> SensorSample, temp: impl Fn(i64) -> f64) -> Vec<u32> {
    use victus::policy::center::{Lab, Load, Mode as Center, Options};
    let cfg = ControlConfig { target: 78., upper: 3500, floor: 2800 };
    let mut l = live(0);
    l.ctx.cpu.cap = 3500;
    l.ctx.omen = "Unconfirmed".into();
    if managed {
        l.lab = Some(Lab::new(Options { mode: Center::Managed, ..Default::default() }, Default::default(), None));
        l.workload = Load::Gpu;
    }
    let (mut t, mut cap) = (ThermalController::default(), 3500);
    (1..=n)
        .map(|k| {
            let s = SensorSample { temp: temp(k), ..play(k) };
            l.observe(&s, FC5, cap);
            cap = t.step_for_game(s.poll * 1000, &s, cap, &cfg, &mut l).cap;
            cap
        })
        .collect()
}
#[test]
fn a_short_spike_no_longer_lowers_the_cap_for_the_whole_session() {
    for managed in [false, true] {
        // The four spikes of the 24/12 session, on its 74 °C average.
        let spikes = [(77, 91.), (169, 94.), (208, 96.), (322, 94.)];
        let caps = heat_session(356, managed, |k| spikes.iter().find(|s| s.0 == k).map_or(74., |s| s.1));
        assert_eq!(caps[76], 3400, "the cut itself is unchanged");
        assert_eq!(caps[76 + 23], 3400, "two calm minutes come first");
        assert_eq!(caps[76 + 26], 3500, "managed={managed}");
        assert!(caps.iter().all(|c| *c >= 3300) && *caps.last().unwrap() >= 3400, "{caps:?}");
    }
}
#[test]
fn speed_taken_by_heat_stays_off_while_it_would_not_help() {
    let spike = |k| if k == 50 { 92. } else { 72. };
    for managed in [false, true] {
        // The goal is met, or the GPU is what holds the game back.
        for play in [x as fn(i64) -> SensorSample, |k| SensorSample { gpu_usage: 98., ..slow(k) }] {
            let caps = heat_play(400, managed, play, spike);
            assert!(caps[50..].iter().all(|c| *c <= 3400), "{caps:?}");
        }
        // A harder part gets the speed back.
        let caps = heat_play(300, managed, |k| if k < 200 { x(k) } else { slow(k) }, spike);
        assert!(caps[50..199].iter().all(|c| *c <= 3400) && *caps.last().unwrap() == 3500, "{caps:?}");
    }
}
#[test]
fn heat_that_keeps_returning_waits_longer_each_time() {
    // Every return to 3.5 GHz brings a spike 30 s later.
    let cfg = ControlConfig { target: 78., upper: 3500, floor: 2800 };
    let (mut l, mut t, mut cap) = (live(0), ThermalController::default(), 3500);
    l.ctx.cpu.cap = 3500;
    l.ctx.omen = "Unconfirmed".into();
    let (mut at_top, mut returns) = (0, Vec::new());
    for k in 1..=800 {
        at_top = if cap == 3500 { at_top + 1 } else { 0 };
        let s = SensorSample { temp: if at_top == 6 { 92. } else { 74. }, ..slow(k) };
        l.observe(&s, FC5, cap);
        let d = t.step_for_game(s.poll * 1000, &s, cap, &cfg, &mut l);
        if d.cap > cap {
            returns.push(k * 5);
        }
        cap = d.cap;
    }
    let gaps: Vec<_> = returns.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() >= 3 && gaps[0] >= 240 && gaps[1] >= 480 && gaps[2] >= 900, "{gaps:?}");
}
#[test]
fn sustained_heat_and_lost_focus_keep_the_cut() {
    // At the target or above it nothing comes back.
    let caps = heat_session(400, false, |k| if k == 20 { 92. } else { 79. });
    assert!(caps[20..].iter().all(|c| *c <= 3400));
    let cfg = ControlConfig { target: 78., upper: 3500, floor: 2800 };
    let (mut l, mut t, mut cap) = (live(0), ThermalController::default(), 3500);
    l.ctx.cpu.cap = 3500;
    for k in 1..=200 {
        let s = SensorSample { temp: if k == 20 { 92. } else { 60. }, ..slow(k) };
        l.observe_focus(&s, FC5, cap, Some(k <= 20));
        cap = t.step_for_game(s.poll * 1000, &s, cap, &cfg, &mut l).cap;
    }
    assert_eq!(cap, 3400);
}
