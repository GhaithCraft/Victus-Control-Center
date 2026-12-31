use victus::{
    policy::{auto_profile::AutoProfileConfig, health, sample::SensorSample, session_report::Report, tuning::*},
    settings::Settings,
    ui::{self, Act, Drop, Page, Ui, View},
};
const GAME: &str = "rdr2.exe";
fn ctx() -> Context {
    Context {
        driver: "621.47".into(),
        display: "1920 × 1080".into(),
        plan: "Balanced".into(),
        cpu: AutoProfileConfig {
            cap: 3500,
            adaptive: true,
            floor: 2800,
            target_temp: 78,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn sample(n: i64) -> SensorSample {
    SensorSample {
        poll: 5 * n,
        temp: 73.,
        gpu: 65.,
        gpu_watts: 72.,
        gpu_usage: 95.,
        watts: 19.,
        fps_group: format!("presentmon [{GAME}]"),
        fps: 90.,
        fps_low_window: Some(62.),
        vram_pct: Some(80.),
        ..Default::default()
    }
}
fn report(a: Analysis, time: i64) -> Report {
    Report {
        game: GAME.into(),
        start: time,
        seconds: 500,
        samples: 100,
        insights: Some(a),
        ..Default::default()
    }
}
fn run(n: i64) -> Live {
    let mut l = Live::new(ctx(), None);
    for k in 1..=n {
        l.observe(&sample(k), GAME, 3100)
    }
    l
}
fn pair() -> Analysis {
    let mut l = run(40);
    for k in 41..=80 {
        l.observe(
            &SensorSample {
                watts: 20.,
                fps: 90.6,
                ..sample(k)
            },
            GAME,
            3200,
        )
    }
    l.finish()
}
#[test]
fn old_settings_migrate_without_changes() {
    let mut s = Settings::load(Some(
        r#"{"AutoCPU":true,"GameNames":"rdr2.exe","HWiNFOChosen":true,"RTSSWithGames":false,"EndHiddenGameTools":true}"#,
    ));
    assert!(s.auto_cpu && s.hwinfo_chosen && s.end_hidden_tools && !s.rtss_games);
    assert_eq!(s.prefs(GAME).fps, 120);
    assert!(!s.to_json().contains("GameTuning"));
    let mut p = s.prefs(GAME);
    p.set(Key::Generation, 3);
    p.tools = 2;
    s.tuning.insert(GAME.into(), p);
    assert_eq!(Settings::load(Some(&s.to_json())), s);
    assert_eq!(s.prefs("other.exe"), Preferences { fps: 120, ..Default::default() });
}
#[test]
fn per_game_validation_rejects_bad_choices() {
    let s = Settings::load(Some(
        r#"{"AutoCPU":true,"GameTuning":{"rdr2.exe":{"Fps":333,"Tools":999},"z.exe":{"Fps":60}}}"#,
    ));
    assert!(s.auto_cpu && !s.tuning.contains_key(GAME));
    assert_eq!(s.prefs("z.exe").fps, 60);
    let mut p = Preferences::default();
    for k in KEYS {
        for i in 0..k.items().len() {
            p.set(k, i);
            assert_eq!(p.index(k), i);
            assert!(p.valid())
        }
    }
}
#[test]
fn no_implicit_frame_generation() {
    let mut p = Preferences::default();
    for (i, n) in [90, 90, 90, 45, 30, 22].into_iter().enumerate() {
        p.set(Key::Generation, i);
        assert_eq!(p.target(), n)
    }
}
#[test]
fn eco_policies_respect_every_master_switch() {
    for mask in 0..8 {
        for t in 0..=3 {
            for m in [true, false] {
                for poll in [true, false] {
                    for fallback in [false, true] {
                        let global = [mask & 1 > 0, mask & 2 > 0, mask & 4 > 0];
                        let p = Preferences {
                            tools: t,
                            monitor_only: m,
                            polls_only: poll,
                            ..Default::default()
                        };
                        let f = p.flags(global, fallback);
                        assert_eq!(f[0], global[0]);
                        assert_eq!(f[1], global[1] && (!m || !poll || fallback || t == 0 || t == 2));
                        assert_eq!(f[2], global[2] && (t == 0 || t == 3));
                    }
                }
            }
        }
    }
}
#[test]
fn vram_alarms_reject_isolated_peaks() {
    let mut l = run(30);
    l.observe(
        &SensorSample {
            vram_pct: Some(96.),
            ..sample(31)
        },
        GAME,
        3100,
    );
    let r = report(l.finish(), 1);
    assert!(health::alerts(&[r.clone()], GAME, 0).is_empty());
    for n in 32..37 {
        l.observe(
            &SensorSample {
                vram_pct: Some(96.),
                ..sample(n)
            },
            GAME,
            3100,
        )
    }
    let mut a = l.finish();
    assert_eq!(a.vram.longest, 6);
    // Full memory alone needs no action. It does once hitches gather there: 6 of 36 readings
    // were full, so 1 hitch in 6 falls there by chance.
    let told = |a: &Analysis| health::alerts(&[report(a.clone(), 2)], GAME, 0).iter().any(|v| v.key.ends_with("|vram"));
    assert!(!told(&a));
    a.frames.matched = 40;
    for (near, linked) in [(7, false), (13, false), (14, true)] {
        a.vram.near_stalls = near;
        assert_eq!((told(&a), review(&[report(a.clone(), 2)], GAME, 0).advice.contains("Lower Textures")), (linked, linked), "{near}");
    }
}
#[test]
fn vram_rise_needs_four_increasing_windows() {
    let mut l = run(0);
    for n in 1..=120 {
        l.observe(
            &SensorSample {
                vram_pct: Some(73. + ((n - 1) / 30) as f64 * 4.),
                ..sample(n)
            },
            GAME,
            3100,
        )
    }
    assert!(l.finish().vram.rising);
    assert!(!run(120).finish().vram.rising);
}
#[test]
fn fps_alert_requires_sustained_active_play() {
    let mut l = run(0);
    for n in 1..=20 {
        l.observe(
            &SensorSample {
                fps: 200.,
                gpu_watts: 5.,
                ..sample(n)
            },
            GAME,
            3100,
        )
    }
    assert_eq!(l.finish().play, 0);
    for n in 21..=26 {
        l.observe(&SensorSample { fps: 104., ..sample(n) }, GAME, 3100)
    }
    assert!(l.finish().excess());
    assert!(health::alerts(&[report(l.finish(), 1)], GAME, 0)
        .iter()
        .any(|v| v.key.ends_with("|fps")));
}
#[test]
fn gap_missing_fps_and_duplicates_break_streaks() {
    let mut l = run(0);
    for n in [1, 2, 2, 2, 3, 7, 8, 9, 10] {
        let s = SensorSample {
            vram_pct: Some(96.),
            fps: 119.,
            ..sample(n)
        };
        l.observe(&s, GAME, 3100)
    }
    let a = l.finish();
    assert_eq!(a.play, 7);
    assert_eq!(a.vram.longest, 4);
    assert!(!a.excess() && !a.vram.warn());
    l.observe(
        &SensorSample {
            fps: 200.,
            fps_group: "presentmon [dwm.exe]".into(),
            ..sample(11)
        },
        GAME,
        3100,
    );
    assert_eq!(l.finish().play, 7);
}
#[test]
fn learning_requires_repeated_matched_workloads() {
    let a = pair();
    let r = report(a.clone(), 1000);
    assert_eq!(efficient(&[r.clone()], GAME, &ctx()), None);
    assert_eq!(efficient(&[r.clone(), report(a.clone(), 2000)], GAME, &ctx()), Some(3100));
    let mut b = a;
    b.groups[1].gpu_w += 10;
    assert_eq!(efficient(&[r.clone(), report(b, 2000)], GAME, &ctx()), None);
    assert_eq!(efficient(&[r.clone(), report(pair(), 2000)], "other.exe", &ctx()), None);
}
#[test]
fn refuses_a_cooler_but_slower_or_less_stable_cap() {
    for k in 0..8 {
        let mut a = pair();
        match k {
            0 => a.groups[0].lows *= 0.7,
            1 => a.groups[0].fps *= 0.9,
            2 => a.groups[0].throttled = 1,
            3 => a.groups[0].low_n = 0,
            4 => a.groups[0].stalls = 3,
            5 => a.groups[0].rtss = true,
            6 => a.groups[0].cpu_w *= 1.4,
            _ => a.groups[1].load = 50,
        }
        let r = [report(a.clone(), 1), report(a, 2)];
        assert_eq!(efficient(&r, GAME, &ctx()), None, "test {k}");
    }
}
#[test]
fn graphics_driver_power_target_and_mixed_are_isolated() {
    for k in 0..10 {
        let mut b = pair();
        let c = &mut b.context;
        match k {
            0 => c.driver = "other".into(),
            1 => c.prefs.scaling = 3,
            2 => c.prefs.generation = 3,
            3 => c.prefs.resolution = 2,
            4 => c.plan = "other".into(),
            5 => c.prefs.quality = 3,
            6 => c.prefs.fps = 60,
            7 => c.mixed = true,
            8 => c.prefs.power = 2,
            _ => c.limit = "unavailable".into(),
        }
        let reports = [report(pair(), 1), report(b, 2)];
        assert_eq!(efficient(&reports, GAME, &ctx()), None);
        let v = review(&reports, GAME, 0);
        assert!(!v.vs.contains("CPU °C"));
        assert!(health::health(&reports, GAME, 0).scope.starts_with("1 session "));
    }
}
#[test]
fn remembers_second_and_later_failed_trials_independently() {
    let mut l = run(30);
    l.burst(3300);
    l.burst(3400);
    l.burst(3400);
    let a = l.finish();
    let w = waits(&[report(a.clone(), 1)], GAME, &ctx());
    assert_eq!(w.get(&3200), None);
    assert_eq!(w[&3300], 7200000);
    assert_eq!(w[&3400], 14400000);
    let b = Analysis {
        context: ctx(),
        trials: vec![Trial {
            cap: 3300,
            n: 720,
            ..Default::default()
        }],
        ..Default::default()
    };
    let again = waits(&[report(a, 1), report(b, 2)], GAME, &ctx());
    assert_eq!(again.get(&3300), None);
    assert_eq!(again[&3400], 14400000);
}
#[test]
fn thermal_cut_is_always_final() {
    let mut l = run(50);
    for cap in [2800, 3000, 3200, 3500] {
        for next in (2800..=3500).step_by(100) {
            let result = l.guide(cap, next, 2800);
            assert!(result <= next && result >= 2800);
            if next < cap {
                assert_eq!(next, result)
            }
        }
    }
}
#[test]
fn conservative_downstep_and_release() {
    let mut l = run(12);
    assert_eq!(l.guide(3100, 3200, 2800), 3100);
    for k in 13..=36 {
        l.observe(&sample(k), GAME, 3100)
    }
    assert_eq!(l.guide(3100, 3100, 2800), 3000);
    for k in 37..=40 {
        l.observe(
            &SensorSample {
                fps: 74.,
                fps_low_window: Some(34.),
                ..sample(k)
            },
            GAME,
            3000,
        )
    }
    assert_eq!(l.guide(3000, 3100, 2800), 3100);
}
#[test]
fn thermal_only_and_unverified_fps_never_probe_down() {
    let mut l = run(60);
    l.ctx.prefs.thermal_only = true;
    assert_eq!(l.guide(3100, 3200, 2800), 3200);
    let mut k = run(0);
    for n in 1..=50 {
        k.observe(
            &SensorSample {
                fps_low_window: None,
                ..sample(n)
            },
            GAME,
            3100,
        )
    }
    assert_eq!(k.guide(3100, 3200, 2800), 3200);
}
#[test]
fn comparable_report_and_round_trip() {
    let mut r = vec![report(pair(), 1000), report(pair(), 2000)];
    r[0].insights.as_mut().unwrap().measured -= 240.;
    let saved = serde_json::to_vec(&r).unwrap();
    let restored: Vec<Report> = serde_json::from_slice(&saved).unwrap();
    let text = review(&restored, GAME, 180).text(GAME);
    assert!(
        text.contains("+3.0 FPS") && text.contains("3.1 GHz ceiling") && text.contains("No raw frames"),
        "{text}"
    );
}
#[test]
fn legacy_reports_remain_readable() {
    let r = Report {
        game: GAME.into(),
        ..Default::default()
    };
    let bytes = serde_json::to_vec(&r).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Insights"));
    let old: Report = serde_json::from_slice(&bytes).unwrap();
    assert!(review(&[old], GAME, 0).context.contains("Earlier version"));
}
#[test]
fn ten_tuning_controls_are_clickable_and_in_bounds() {
    let v = View {
        selected_game: Some(0),
        games: vec![(GAME.into(), "".into())],
        ..Default::default()
    };
    let ui = Ui {
        page: Some(Page::Tuning),
        ..Default::default()
    };
    let f = ui::build(&v, &ui);
    for k in KEYS {
        let d = Drop::Tuning(k);
        let &(_, a) = f.hits.iter().find(|(_, a)| *a == Act::Open(d)).unwrap();
        assert_eq!(a, Act::Open(d));
        for scroll in [0, 20] {
            let opened = ui::build(
                &v,
                &Ui {
                    open: Some(d),
                    drop_scroll: scroll,
                    ..ui.clone()
                },
            );
            let mut items = 0;
            for (r, a) in &opened.hits {
                if matches!(a,Act::Pick(x,_)if *x==d) {
                    assert!(r.x >= 0. && r.y >= 0. && r.x + r.w <= 1160. && r.y + r.h <= 720.);
                    assert_eq!(opened.hit(r.x + 5., r.y + 5.), Some(*a));
                    items += 1
                }
            }
            assert!(items > 0);
        }
    }
}

fn replay_rates(present:f64, from_rtss:bool, paused:bool)->Analysis{
    use victus::policy::frame_stream::{Snapshot,SLOTS};
    let mut s=Snapshot{pid:22,pos:0,us:[0;SLOTS]};
    let mut l=Live::new(ctx(),None);
    l.stream.poll(0,Some(s.clone()),90);
    for i in 1..=80{
        for _ in 0..60{
            s.us[s.pos as usize % SLOTS]=16_667;
            s.pos+=1
        }
        l.stream.poll(i*1000,Some(s.clone()),90);
        if i%5==0{
            let mut x=sample(i/5);
            x.fps=present;
            if from_rtss {x.fps_group=format!("rtss [{GAME}]")}
            if paused {x.gpu_watts=6.}
            l.observe(&x,GAME,3200);
        }
    }
    l.finish()
}
#[test]
fn conflicting_counters_are_reported_without_inferring_frame_generation(){
    let a=replay_rates(115.,false,false);
    assert_eq!((a.paired_windows,a.different_windows),(15,15));
    assert!(a.disagreement());
    assert_eq!(a.context.prefs.multiple(),1);
    let reports=[report(a,1)];
    let v=review(&reports,GAME,0);
    assert!(v.advice.contains("Actual cap unconfirmed") && v.limit.contains("RTSS 60.0 FPS"));
    assert!(health::alerts(&reports,GAME,0).iter().any(|v|v.key.ends_with("|fps-counters")));
}
#[test]
fn coinciding_windows_and_single_source_are_not_counter_conflicts(){
    let a=replay_rates(60.,false,false);
    assert_eq!(a.paired_windows,15);
    assert_eq!(a.different_windows,0);
    assert!(!a.disagreement());
    for (rtss,paused) in [(true,false),(false,true)] {
        let a=replay_rates(113.,rtss,paused);
        assert_eq!(a.paired_windows,0);
        assert!(!a.disagreement())
    }
}
