use std::cell::Cell;
use victus::{
    policy::{
        activity::{Hitch, Phase},
        auto_profile::{new_auto_session, AutoProfileConfig},
        center::*,
        frame_stream::{Snapshot as Ring, SLOTS},
        limiter::{self, Limit, Profiles},
        sample::SensorSample,
        session_report::Report,
        tuning::{Context, Live, Preferences},
    },
    settings::{Settings, FC5},
    ui::{self, Act, Btn, Page, Ui, View},
};
fn proc(pid: u32, name: &str, cpu: f64) -> Process {
    Process { pid, name: name.into(), cpu: Some(cpu), born: 100 + pid as u64, ..Default::default() }
}
fn e(pid: u32, card: u32, index: u32, pct: f64) -> Engine {
    engine(&format!("pid_{pid}_luid_0x00000000_0x{card:08x}_phys_0_eng_{index}_engtype_Compute_0"), pct).unwrap()
}
fn snap(at: i64) -> Snapshot {
    let mut s = Snapshot { at, seq: 1, ac: Some(true), front: Some(7), ..Default::default() };
    attribute(&mut s, 7, &[proc(7, FC5, 25.), proc(8, "blender.exe", 1.)], &[e(7, 1, 1, 88.), e(8, 1, 2, 1.)]);
    s
}
fn managed() -> Options {
    Options { mode: Mode::Managed, ..Default::default() }
}
fn away(at: i64) -> Snapshot {
    Snapshot { task: Task::Away, front: Some(8), ..snap(at) }
}
#[test]
fn old_settings_roundtrip() {
    let s = Settings::load(Some(r#"{"AutoCPU":true,"GameTuning":{"farcry5.exe":{"Fps":120,"MonitorOnly":true}}}"#));
    assert_eq!(s.center.mode, Mode::Observe);
    assert!(s.auto_cpu);
    assert_eq!(s.prefs(FC5).fps, 120);
    let mut next = s.clone();
    next.center = managed();
    let out = Settings::load(Some(&next.to_json()));
    assert_eq!(out.center, managed());
    assert!(out.prefs(FC5).monitor_only);
}
#[test]
fn cpu_identity_and_logical_threads() {
    let mut t = CpuTimes::default();
    assert_eq!(t.measure(7, 812, 0, 0, 20), None);
    assert_eq!(t.measure(7, 812, 10000000, 1000, 20), Some(5.));
    assert_eq!(t.measure(7, 813, 100000000, 2000, 20), None);
    assert_eq!(t.measure(7, 813, 200000000, 42000, 20), None);
}
#[test]
fn no_cross_adapter_sums_or_invalid_instances() {
    let mut s = snap(1000);
    let ps = [proc(7, FC5, 28.), proc(8, "blender.exe", 0.1)];
    attribute(&mut s, 7, &ps, &[e(7, 1, 0, 96.), e(8, 1, 1, 31.), e(8, 1, 2, 41.), e(8, 2, 0, 99.)]);
    assert_eq!(s.gpu.as_ref().unwrap().gpu, Some(41.));
    assert!(s.valid_gpu);
    attribute(&mut s, 7, &ps, &[e(7, 1, 0, 91.), e(7, 2, 0, 8.)]);
    assert!(!s.valid_gpu);
    assert!(engine("pid_7_luid_invalid", 100.).is_none());
    assert!(engine("pid_7_luid_0x0_0x1_phys_0_eng_1_engtype_3D", f64::NAN).is_none());
}
#[test]
fn idle_blender_is_distinct_from_render() {
    let mut d = Detector::default();
    let mut s = snap(0);
    for _ in 0..6 {
        d.update(&mut s);
    }
    assert_eq!(s.load, Load::Clear);
    assert!(s.renderer.is_none());
    attribute(&mut s, 7, &[proc(7, FC5, 12.), proc(8, "blender.exe", 24.)], &[e(7, 1, 0, 60.), e(8, 1, 2, 30.)]);
    for _ in 0..2 {
        d.update(&mut s);
        assert_eq!(s.load, Load::Unknown);
    }
    d.update(&mut s);
    assert_eq!(s.load, Load::Both);
    assert!(s.renderer.is_some());
    let mut idle = snap(0);
    for _ in 0..4 {
        d.update(&mut idle);
        assert_ne!(idle.load, Load::Clear);
    }
    d.update(&mut idle);
    assert_eq!(idle.load, Load::Clear);
}
#[test]
fn no_guess_when_cpu_or_gpu_is_missing() {
    for i in 0..4 {
        let mut s = snap(0);
        match i {
            0 => s.valid_gpu = false,
            1 => s.valid_cpu = false,
            2 => s.gap = true,
            _ => s.ac = None,
        }
        let mut d = Detector::default();
        for _ in 0..12 {
            d.update(&mut s);
        }
        assert_eq!(s.load, Load::Unknown);
    }
}
#[test]
fn game_load_does_not_count_as_competition() {
    let mut d = Detector::default();
    let mut s = snap(0);
    attribute(&mut s, 7, &[proc(7, FC5, 91.), proc(8, "blender.exe", 0.)], &[e(7, 1, 1, 100.), e(8, 2, 1, 96.)]);
    for _ in 0..12 {
        d.update(&mut s);
    }
    assert_eq!(s.load, Load::Clear);
    assert!(s.renderer.is_none());
}
#[test]
fn separate_build_development_and_render() {
    let mut s = Snapshot { front: Some(9), ..Default::default() };
    for (name, cpu, expect) in [
        ("code.exe", 0., Task::Development),
        ("rustc.exe", 17., Task::Build),
        ("blender.exe", 7., Task::Render),
        ("explorer.exe", 0., Task::Desktop),
    ] {
        attribute(&mut s, 0, &[proc(9, name, cpu)], &[]);
        assert_eq!(s.task, expect);
    }
}
#[test]
fn window_requires_continuous_same_identity() {
    let mut f = Flight::default();
    for i in 0..=5 {
        let mut s = snap(i * 1000);
        s.load = Load::Clear;
        f.push(s);
    }
    assert_eq!(f.interval(5000, 5000, 7), Load::Clear);
    assert_eq!(f.interval(5000, 5000, 9), Load::Unknown);
    f.recent[3].game.as_mut().unwrap().born += 1;
    assert_eq!(f.interval(5000, 5000, 7), Load::Unknown);
    assert_eq!(f.interval(12000, 5000, 7), Load::Unknown);
}
#[test]
fn trace_is_bounded_and_merges_overlapping_windows() {
    let mut f = Flight::default();
    for i in 0..=70 {
        f.push(snap(i * 1000));
        if i == 45 || i == 50 {
            f.capture(i * 1000, i * 1000);
        }
    }
    assert_eq!(f.selected.len(), 26);
    assert_eq!(f.selected[0].at, 35000);
    assert_eq!(f.selected.last().unwrap().at, 60000);
    assert_eq!(f.recent.len(), 31);
}
fn hitch(t: i64, segment: u32, phase: Phase, us: u32) -> Hitch {
    Hitch { segment, phase, offset_ms: t, span_us: us.into(), worst_frame_us: us, before: None, after: None }
}
#[test]
fn group_by_end_time_phase_and_gap() {
    let h = [
        hitch(100, 0, Phase::Play, 100000),
        hitch(1700, 0, Phase::Play, 80000),
        hitch(2000, 1, Phase::Play, 502000),
        hitch(2100, 1, Phase::Background, 200000),
    ];
    let a = Tracker::default().finish(&h, 1);
    assert!(a.partial);
    assert_eq!(a.play, 2);
    assert_eq!(a.total_slow_us, 682000);
    assert_eq!(a.freeze.unwrap().worst_us, 502000);
    assert_eq!(episodes(&h, 1500)[0].bursts, 2);
}
#[test]
fn denominator_for_vram_is_time_not_count() {
    let mut a = Impact::default();
    a.vram_high.episodes = 6;
    a.vram_normal.episodes = 3;
    assert!(!a.vram_evidence());
    a.vram_high.observed_ms = 600000;
    a.vram_normal.observed_ms = 120000;
    assert!(!a.vram_evidence());
    a.vram_high.observed_ms = 120000;
    assert!(a.vram_evidence());
    a.partial = true;
    assert!(!a.vram_evidence());
}
#[test]
fn no_changes_in_observe_safe_or_legacy() {
    for mode in [Mode::Observe, Mode::Safe, Mode::Legacy] {
        let o = Options { mode, priority: Priority::Render, background_limit: true, ..Default::default() };
        let mut owner = Owner::default();
        let mut s = away(0);
        s.marked = true;
        for t in [0, 10_000, 300_000, 600_000] {
            s.at = t;
            assert_eq!(owner.decide(t, &s, o, 120, true), FpsAction::Keep);
            assert_eq!(owner.background_remaining_secs(t), None);
        }
    }
}
#[test]
fn background_delay_and_restoration() {
    let o = Options { background_limit: true, ..managed() };
    let mut owner = Owner::default();
    for (t, seconds) in [(0, 300), (15_000, 285), (60_000, 240), (299_999, 1)] {
        assert_eq!(owner.decide(t, &away(t), o, 120, true), FpsAction::Keep);
        assert_eq!(owner.background_remaining_secs(t), Some(seconds));
    }
    assert_eq!(owner.decide(300_000, &away(300_000), o, 120, true), FpsAction::Reduce(30));
    assert_eq!(owner.background_remaining_secs(300_000), Some(0));
    owner.active = Some(30);
    assert_eq!(owner.background_remaining_secs(300_000), None);
    assert_eq!(owner.decide(301_000, &away(301_000), o, 120, true), FpsAction::Keep);
    // The sampled state alone must be sufficient without the WinEvent hook.
    assert_eq!(owner.decide(302_000, &snap(302_000), o, 120, true), FpsAction::Return);
    assert_eq!(owner.away_since, None);
}
#[test]
fn focus_hook_cancels_short_return_and_keeps_desktop_switches() {
    let o = Options { background_limit: true, ..managed() };
    let mut owner = Owner::default();
    owner.decide(0, &away(0), o, 120, true);
    assert!(same_game_focus(7, Some(8), Some(9)));
    assert!(!same_game_focus(7, Some(8), Some(7)));
    assert!(!same_game_focus(7, Some(7), Some(8)));
    assert!(!same_game_focus(7, Some(8), None));
    assert!(!same_game_focus(0, Some(8), Some(9)));
    assert_eq!(owner.foreground(120_000, 7, Some(8), Some(9)), FpsAction::Keep);
    assert_eq!(owner.away_since, Some(0));
    // The player returned for 50 ms. By the time the event is dispatched
    // the desktop already has focus again.
    assert_eq!(owner.foreground(299_900, 7, Some(7), Some(8)), FpsAction::Keep);
    assert_eq!(owner.foreground(299_950, 7, Some(8), Some(8)), FpsAction::Keep);
    assert_eq!(owner.away_since, None);
    assert_eq!(owner.decide(300_000, &away(300_000), o, 120, true), FpsAction::Keep);
    assert_eq!(owner.decide(599_999, &away(599_999), o, 120, true), FpsAction::Keep);
    assert_eq!(owner.decide(600_000, &away(600_000), o, 120, true), FpsAction::Reduce(30));
    owner.active = Some(30);
    assert_eq!(owner.foreground(600_004, 7, Some(9), Some(9)), FpsAction::Keep);
    assert_eq!(owner.foreground(600_010, 7, Some(7), Some(9)), FpsAction::Return);
    assert_eq!(owner.away_since, None);
}
#[test]
fn background_requires_continuous_eligible_session() {
    let o = Options { background_limit: true, ..managed() };
    for i in 0..7 {
        let mut owner = Owner::default();
        owner.decide(0, &away(0), o, 120, true);
        let mut x = away(299_000);
        match i {
            0 => x.gap = true,
            1 => x.ac = Some(false),
            2 => x.game = None,
            3 => owner.refused = true,
            _ => {}
        }
        let opts = if i == 4 { managed() } else { o };
        let goal = if i == 5 { 30 } else { 120 };
        assert_eq!(owner.decide(299_000, &x, opts, goal, i != 6), FpsAction::Keep);
        assert_eq!(owner.away_since, None);
        assert_eq!(owner.decide(300_000, &away(300_000), o, 120, true), FpsAction::Keep);
    }
}
#[test]
fn foreground_keeps_render_priority_distinct_and_retries_restore() {
    let mut owner = Owner { active: Some(60), ..Default::default() };
    assert_eq!(owner.foreground(9_000, 7, Some(7), Some(7)), FpsAction::Keep);
    assert_eq!(owner.foreground(9_001, 7, Some(9), Some(9)), FpsAction::Return);
    owner.active = Some(30);
    assert_eq!(owner.foreground(9_002, 7, None, None), FpsAction::Return);
    owner.pause_until = 19_002;
    assert_eq!(owner.foreground(9_005, 7, None, Some(7)), FpsAction::Keep);
    assert_eq!(owner.decide(19_002, &away(19_002), managed(), 120, true), FpsAction::Return);
}
#[test]
fn stale_unplug_or_epoch_releases_control() {
    let s = away(0);
    let o = Options { background_limit: true, ..managed() };
    for i in 0..5 {
        let mut x = s.clone();
        x.at = 310_000;
        let mut owner = Owner { active: Some(30), away_since: Some(0), ..Default::default() };
        match i {
            0 => x.epoch = 1,
            1 => x.ac = Some(false),
            2 => x.gap = true,
            3 => x.at = 0,
            _ => {}
        }
        assert_eq!(owner.decide(310_000, &x, o, 120, i != 4), FpsAction::Return);
    }
}
#[test]
fn render_preference_respects_manual_and_lower_goals() {
    let mut owner = Owner::default();
    let mut s = snap(0);
    s.marked = true;
    let o = Options { priority: Priority::Render, ..managed() };
    assert_eq!(owner.decide(0, &s, o, 120, true), FpsAction::Keep);
    s.at = 6000;
    assert_eq!(owner.decide(6000, &s, o, 120, true), FpsAction::Reduce(60));
    assert_eq!(owner.decide(6000, &s, o, 50, true), FpsAction::Keep);
    owner.refused = true;
    assert_eq!(owner.decide(6000, &s, o, 120, true), FpsAction::Keep);
}
#[test]
fn mixed_cpu_recovery_keeps_unrelated_change() {
    let c = AutoProfileConfig { cap: 3100, boost: 2, restore_previous: true, epp: -1, ..Default::default() };
    let s = new_auto_session(&c, [0, 1000, 0, 0, 0]);
    let got = restore_owned(&s, [3100, 2800, 3, 0, 0], Some([2800, 2800, 2, 0, 0]));
    assert_eq!(got, ([0, 1000, 3, 0, 0], true));
}
struct Mock {
    value: Cell<u32>,
    fail: Cell<bool>,
}
impl Profiles for Mock {
    fn file(&self, _: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(Some(self.value.get().to_ne_bytes().to_vec()))
    }
    fn read(&self, _: &str) -> Result<Limit, String> {
        Ok(Limit { value: self.value.get(), denominator: None })
    }
    fn write(&self, _: &str, v: Limit) -> Result<(), String> {
        self.value.set(v.value);
        if self.fail.replace(false) {
            Err("simulated disconnect".into())
        } else {
            Ok(())
        }
    }
    fn remove_created(&self, _: &str) -> Result<(), String> {
        panic!("must not delete existing files")
    }
}
#[test]
fn two_journals_recover_in_reverse_and_keep_manual_changes() {
    let api = Mock { value: Cell::new(0), fail: Cell::new(false) };
    let root = std::env::temp_dir().join(format!("v15-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (a, b) = (root.join("first"), root.join("second"));
    for user in [false, true] {
        api.value.set(0);
        limiter::apply(&api, &a, FC5, 120).unwrap();
        api.fail.set(true);
        assert!(limiter::scoped(&api, &a, &b, FC5, 120, 30).is_err());
        assert_eq!(api.value.get(), 120);
        assert!(!b.exists());
        limiter::scoped(&api, &a, &b, FC5, 120, 30).unwrap();
        assert_eq!(api.value.get(), 30);
        let mut owner = Owner { active: Some(30), away_since: Some(0), ..Default::default() };
        assert_eq!(owner.foreground(300_000, 7, Some(10), Some(10)), FpsAction::Keep);
        if user {
            api.value.set(45);
        }
        assert_eq!(owner.foreground(300_010, 7, None, Some(7)), FpsAction::Return);
        limiter::restore(&api, &b).unwrap();
        assert!(a.exists() && !b.exists());
        assert_eq!(api.value.get(), if user { 45 } else { 120 });
        limiter::restore(&api, &a).unwrap();
        assert_eq!(api.value.get(), if user { 45 } else { 0 });
    }
    std::fs::remove_dir(root).unwrap();
}
fn ctx() -> Context {
    Context {
        prefs: Preferences::default(),
        cpu: AutoProfileConfig { cap: 3100, floor: 2800, adaptive: true, target_temp: 78, ..Default::default() },
        plan: "Balanced AC".into(),
        driver: "driver-a".into(),
        ..Default::default()
    }
}
fn sample(at: i64, cap: u32) -> Sample {
    let reduced = cap < 3100;
    Sample {
        at,
        cap,
        temp: if reduced { 70. } else { 73. },
        watts: if reduced { 21. } else { 26. },
        load: 65.,
        gpu_w: 70.,
        fps: 90.,
        low: 74.,
        slow_ms: 0.,
        raw: true,
        rtss: false,
        cpu_busy: false,
        duration: 5000,
    }
}
fn step(l: &mut Lab, x: Sample) -> u32 {
    l.sample(x, 78., 90.);
    l.choose(x.cap, 3100, x.cap, &ctx())
}
fn proven() -> Comparison {
    let mut l = Lab::new(managed(), ThermalFit::default(), None);
    let mut cap = 3100;
    for t in (0..=150).step_by(5) {
        cap = step(&mut l, sample(t, cap));
    }
    assert_eq!(cap, 3100);
    assert_eq!(l.summary.trials.len(), 1);
    l.summary.trials[0]
}
#[test]
fn aba_and_smoothness_veto() {
    let t = proven();
    assert!(t.qualifies(90.));
    for i in 0..5 {
        let mut q = t;
        match i {
            0 => q.lower.low *= 0.969,
            1 => q.lower.reached -= 0.021,
            2 => q.lower.slow_per_min += 1.,
            3 => q.lower.gpu_w += 14.,
            _ => q.lower = q.before,
        }
        assert!(!q.qualifies(90.));
    }
}
#[test]
fn proof_requires_three_comparisons_across_sessions_and_same_context() {
    let r = |n: usize| {
        let mut l = Live::new(ctx(), None);
        let mut b = Lab::new(managed(), Default::default(), None);
        b.summary.trials = vec![proven(); n];
        l.lab = Some(b);
        Report { game: FC5.into(), insights: Some(l.finish()), ..Default::default() }
    };
    let old = r(2);
    assert_eq!(prior(&[r(3)], FC5, &ctx(), Priority::Both).1, None);
    let mut h = vec![old, r(1)];
    assert_eq!(prior(&h, FC5, &ctx(), Priority::Both).1, Some(3000));
    let mut c = ctx();
    c.driver = "other".into();
    assert_eq!(prior(&h, FC5, &c, Priority::Both).1, None);
    assert_eq!(prior(&h, FC5, &ctx(), Priority::Game).1, None);
    h[0].insights.as_mut().unwrap().center.as_mut().unwrap().failed.push(3000);
    assert_eq!(prior(&h, FC5, &ctx(), Priority::Both).1, None);
}
#[test]
fn observe_suggests_without_applying() {
    let mut l = Lab::new(Options::default(), Default::default(), None);
    for t in (0..=60).step_by(5) {
        assert_eq!(step(&mut l, sample(t, 3100)), 3100);
    }
    assert_eq!(l.proposed, 3000);
    assert!(!l.in_trial());
}
#[test]
fn interrupted_trial_waits_for_heat_permission() {
    let mut l = Lab::new(managed(), Default::default(), None);
    for t in (0..=60).step_by(5) {
        step(&mut l, sample(t, 3100));
    }
    assert!(l.in_trial());
    l.reset();
    assert_eq!(l.summary.incomplete, 1);
    assert_eq!(l.choose(3000, 3100, 3000, &ctx()), 3000);
    l.sample(sample(70, 3000), 78., 90.);
    assert_eq!(l.choose(3000, 3000, 3000, &ctx()), 3000);
    assert_eq!(step(&mut l, sample(75, 3000)), 3100);
}
#[test]
fn thermal_cut_always_wins() {
    let mut l = Lab::new(managed(), Default::default(), None);
    for t in (0..=60).step_by(5) {
        step(&mut l, sample(t, 3100));
    }
    assert_eq!(l.choose(3000, 2800, 2800, &ctx()), 2800);
    assert!(!l.in_trial());
    assert_eq!(l.summary.incomplete, 1);
}
#[test]
fn predictor_uses_future_targets_and_cancels_on_break() {
    let mut p = Predictor::default();
    for i in (0..=20).step_by(5) {
        p.observe(sample(i, 3100), 83.);
    }
    assert_eq!(p.fit.seen, 0);
    p.observe(sample(25, 3100), 83.);
    assert_eq!(p.fit.seen, 1);
    p.observe(sample(30, 3000), 83.);
    assert!(p.current.is_none());
    let mut f = ThermalFit { seen: 60, mae: 1., trend_mae: 2., ..Default::default() };
    assert!(f.trusted());
    f.false_alarm = 0.1;
    assert!(!f.trusted());
}
#[test]
fn end_to_end_live_timing_and_changes_of_load() {
    let mut l = Live::new(ctx(), None);
    l.lab = Some(Lab::new(managed(), Default::default(), None));
    l.workload = Load::Clear;
    let mut ring = Ring { pid: 7, pos: 0, us: [0; SLOTS] };
    l.stream.poll(0, Some(ring.clone()), 90);
    let mut cap = 3100;
    for sec in 1..=180 {
        for _ in 0..90 {
            ring.us[ring.pos as usize % SLOTS] = 11111;
            ring.pos += 1;
        }
        l.stream.poll(sec * 1000, Some(ring.clone()), 90);
        if sec % 5 == 0 {
            let b = sample(sec, cap);
            let x = SensorSample {
                poll: sec,
                temp: b.temp,
                watts: b.watts,
                p_clock: cap as f64,
                gpu_usage: 70.,
                gpu_watts: 73.,
                gpu: 65.,
                fps: 90.,
                fps_group: "presentmon [farcry5.exe]".into(),
                fps_low_window: Some(74.),
                ..Default::default()
            };
            if sec > 160 {
                l.workload = Load::Gpu;
            }
            l.observe_focus(&x, FC5, cap, Some(true));
            cap = l.guide(cap, 3100, 2800);
        }
    }
    let a = l.finish().center.unwrap();
    assert_eq!(a.trials.len(), 1, "{a:?}");
    assert!(a.impact.competing.observed_ms > 10000);
    assert_eq!(cap, 3100);
}
#[test]
fn anonymous_diagnostics_strip_identifiers_and_freeform_text() {
    let mut r = Record {
        start_unix: 1407,
        game: FC5.into(),
        windows: vec![snap(0)],
        decisions: vec![Decision { reason: "private detail".into(), outcome: "private detail".into(), ..Default::default() }],
        ..Default::default()
    };
    r.sanitize(false);
    let serialized = serde_json::to_string(&r).unwrap();
    assert!(!serialized.contains(FC5));
    assert!(!serialized.contains("blender.exe"));
    assert!(!serialized.contains("private detail"));
    assert_eq!(r.windows[0].game.as_ref().unwrap().born, 0);
    assert_eq!(r.start_unix, 0);
}
#[test]
fn navigation_and_arabic_for_each_new_tab() {
    for k in 0..4 {
        let mut view = View::default();
        view.center.tab = k;
        let mut ui = Ui { page: Some(Page::Center), ..Default::default() };
        let en = ui::build(&view, &ui);
        ui.arabic = true;
        let ar = ui::build(&view, &ui);
        assert_eq!(en.hits.len(), ar.hits.len());
        // Each tab is grouped with its related screens. The stand-alone monitor
        // keeps all four monitor destinations without exposing write controls.
        let tabs = [Action::Overview, Action::Device, Action::Analysis, Action::Diagnostics];
        assert!(ar.hits.iter().any(|(_, b)| *b == Act::Btn(Btn::Center(tabs[k as usize]))));
        view.center.readonly = true;
        let monitor = ui::build(&view, &ui);
        for a in tabs {
            assert!(monitor.hits.iter().any(|(_, b)| *b == Act::Btn(Btn::Center(a))));
        }
        assert!(monitor.hits.iter().all(|(_, a)| matches!(
            a,
            Act::Btn(
                Btn::Exit | Btn::Language | Btn::Center(Action::Overview | Action::Device | Action::Analysis | Action::Diagnostics)
            )
        )));
    }
    for &s in REASONS {
        assert!(victus::arabic::contains_arabic(&victus::arabic::tr(s)), "{s}");
    }
}

struct Power {
    values: [u32; 5],
    writes: u8,
    fail: bool,
    foreign: bool,
}
impl victus::policy::auto_profile::ProfileStore for Power {
    fn read_profile(&mut self, _: usize) -> Result<[u32; 5], String> {
        Ok(self.values)
    }
    fn write_profile(&mut self, i: usize, n: u32) -> Result<(), String> {
        self.writes += 1;
        self.values[i] = n;
        if self.foreign && self.writes == 1 {
            self.values[1] = 3600;
        }
        if self.fail && self.writes == 2 {
            return Err("disconnected".into());
        }
        Ok(())
    }
    fn activate(&mut self) -> Result<(), String> {
        Ok(())
    }
}
#[test]
fn cpu_transaction_rolls_back_after_mid_write_failure() {
    let mut a = Power { values: [0; 5], writes: 0, fail: true, foreign: false };
    assert!(apply_if_owned(&mut a, 3, [0; 5], [3100, 3100, 2, 0, 0]).is_err());
    assert_eq!(a.values, [0; 5]);
    assert_eq!(a.writes, 4);
}
#[test]
fn external_cpu_write_survives_rollback() {
    let mut a = Power { values: [0; 5], writes: 0, fail: false, foreign: true };
    assert!(apply_if_owned(&mut a, 3, [0; 5], [3100, 3100, 2, 0, 0]).is_err());
    assert_eq!(a.values, [0, 3600, 0, 0, 0]);
    assert_eq!(a.writes, 2);
}
#[test]
fn invalid_or_stale_command_never_writes() {
    let mut a = Power { values: [0; 5], writes: 0, fail: false, foreign: false };
    for (count, expect, to) in
        [(4, [0; 5], [3100, 3100, 2, 50, 50]), (5, [0; 5], [3100, 3100, 2, 101, 50]), (3, [1; 5], [3100, 3100, 2, 0, 0])]
    {
        assert!(apply_if_owned(&mut a, count, expect, to).is_err());
    }
    assert_eq!(a.writes, 0);
}
#[test]
fn monitoring_and_legacy_have_identical_thermal_output() {
    use victus::policy::adaptive::{ControlConfig, ThermalController};
    let mut a = Live::new(ctx(), None);
    let mut b = a.clone();
    b.lab = Some(Lab::new(Options::default(), Default::default(), None));
    let (mut t, mut u) = (ThermalController::default(), ThermalController::default());
    let mut cap = 3100;
    for k in 1..=160 {
        let s = SensorSample {
            poll: k * 5,
            temp: if k % 51 <= 3 { 89. } else { 71. },
            gpu_watts: 76.,
            gpu_usage: 78.,
            watts: 30.,
            fps: 90.,
            fps_low_window: Some(74.),
            fps_group: "PresentMon [farcry5.exe]".into(),
            ..Default::default()
        };
        let cfg = ControlConfig { target: 78., floor: 2800, upper: 3100 };
        b.workload = match k % 4 {
            0 => Load::Unknown,
            1 => Load::Clear,
            2 => Load::Marked,
            _ => Load::Gpu,
        };
        let front = Some(k % 20 != 0);
        a.observe_focus(&s, FC5, cap, front);
        b.observe_focus(&s, FC5, cap, front);
        let old = t.step_for_game(k * 5000, &s, cap, &cfg, &mut a);
        let new = u.step_for_game(k * 5000, &s, cap, &cfg, &mut b);
        assert_eq!(old.cap, new.cap, "step {k}");
        cap = old.cap;
    }
}
#[test]
fn never_trial_a_coupled_epp_or_manual_limit() {
    for i in 0..7 {
        let mut c = ctx();
        match i {
            0 => c.cpu.epp_assist = 65,
            1 => c.prefs.monitor_only = true,
            2 => c.prefs.polls_only = true,
            _ => c.prefs.generation = i - 1,
        }
        let mut l = Lab::new(managed(), Default::default(), None);
        for k in 0..=20 {
            l.sample(sample(5 * k, 3100), 78., 90.);
            assert_eq!(l.choose(3100, 3100, 3100, &c), 3100);
        }
    }
}
#[test]
fn missing_data_cannot_poison_the_thermal_model() {
    let mut l = Lab::new(managed(), Default::default(), None);
    for k in 0..=20 {
        let mut x = sample(k * 5, 3100);
        x.gpu_w = f64::NAN;
        assert_eq!(step(&mut l, x), 3100);
    }
    assert_eq!(l.predictor.fit.seen, 0);
    assert!(!l.eligible);
}

#[test]
fn hitches_are_matched_to_the_program_that_was_busy() {
    let hitch = |s: i64| Hitch { segment: 1, offset_ms: s * 1000, phase: Phase::Play, span_us: 40000, worst_frame_us: 40000, before: None, after: None };
    let mut t = Tracker::default();
    let mut events = Vec::new();
    // Two minutes alone with one hitch, two with chrome.exe and six, two with a quiet program.
    for (k, (load, name, every)) in
        [(Load::Clear, None, 24), (Load::Gpu, Some("chrome.exe"), 4), (Load::Cpu, Some("steam.exe"), 24)].into_iter().enumerate()
    {
        t.program = name.map(String::from);
        for w in 0..24 {
            if w % every == 0 {
                events.push(hitch((k as i64 * 24 + w) * 5));
            }
            t.window(&events, load, None, 5000, 450, None, 90.);
        }
    }
    let mut a = t.finish(&events, 0);
    assert_eq!(a.programs.iter().map(|p| (p.name.as_str(), p.observed_ms, p.episodes)).collect::<Vec<_>>(), [("chrome.exe", 120000, 6), ("steam.exe", 120000, 1)]);
    let text = a.culprit_text().unwrap();
    assert_eq!(text, "Hitches came 6.0 times as often while chrome.exe was busy. Close it and compare.");
    let ar = victus::arabic::tr(&text);
    assert!(ar.contains("chrome.exe") && !ar.contains("Hitches"), "{ar}");
    // Exports hide the names unless you chose to include them.
    let record = Record { summary: Some(Study { impact: a.clone(), ..Default::default() }), ..Default::default() };
    for names in [false, true] {
        let mut r = record.clone();
        r.sanitize(names);
        assert_eq!(serde_json::to_string(&r).unwrap().contains("chrome.exe"), names);
    }
    // As many hitches alone: no program is named.
    a.alone.episodes = 6;
    assert_eq!(a.culprit(), None);
}
#[test]
fn the_program_behind_a_load_is_named() {
    let mut s = snap(0);
    attribute(&mut s, 7, &[proc(7, FC5, 25.), proc(8, "chrome.exe", 1.), proc(9, "steam.exe", 9.)], &[e(7, 1, 1, 80.), e(8, 1, 2, 18.)]);
    for (load, name) in [(Load::Gpu, Some("chrome.exe")), (Load::Both, Some("chrome.exe")), (Load::Cpu, Some("steam.exe")), (Load::Clear, None)] {
        s.load = load;
        assert_eq!(s.rival().as_deref(), name);
    }
}
#[test]
fn heavy_work_behind_your_window_is_cooled_whatever_its_name() {
    let p = |pid, parent, name: &str, recent| Process { pid, parent, name: name.into(), recent, ..Default::default() };
    // Your browser in front, and a hidden one started by node with its own children.
    let list = |own| [p(1, 0, "chrome.exe", own), p(2, 1, "chrome.exe", 1.), p(5, 0, "node.exe", 2.), p(6, 5, "chrome.exe", 9.), p(7, 6, "chrome.exe", 60.)];
    let chrome = Some("chrome.exe".to_string());
    let mut h = Heavy::default();
    assert_eq!(h.update(&list(1.), Some(2), 75.), None);
    assert_eq!(h.update(&list(1.), Some(2), 75.), None);
    assert_eq!(h.update(&list(1.), Some(2), 75.), chrome);
    // A short pause between two tests keeps it; the end does not.
    assert_eq!(h.update(&list(1.), Some(2), 10.), chrome);
    h.update(&list(1.), Some(2), 8.);
    assert_eq!(h.update(&list(1.), Some(2), 8.), None);
    // Back to a quiet PC's own 19%: the work is over.
    let mut h = Heavy::default();
    let quiet: Vec<bool> = [75., 75., 75., 19., 19., 19.].into_iter().map(|t| h.update(&list(1.), Some(2), t).is_some()).collect();
    assert_eq!(quiet, [false, false, true, true, true, false]);
    // The window you use does the work, such as a game that is not in the list.
    let mut h = Heavy::default();
    assert!((0..5).all(|_| h.update(&list(30.), Some(2), 90.).is_none()));
    // One burst is not steady work.
    let mut h = Heavy::default();
    assert!([5., 90., 5., 5.].into_iter().all(|t| h.update(&list(1.), Some(2), t).is_none()));
    let s = Snapshot { at: 9, seq: 1, heavy: chrome.clone(), ..Default::default() };
    assert_eq!(s.render_to_cool(9, 0, None), chrome);
    assert_eq!(Snapshot { game: Some(proc(7, FC5, 25.)), ..s }.render_to_cool(9, 0, None), None);
}
#[test]
fn a_steady_render_is_cooled_and_a_game_comes_first() {
    let at = 50_000;
    let look = |cpu, game: u32| {
        let mut s = Snapshot { at, seq: 9, ac: Some(true), front: Some(8), ..Default::default() };
        attribute(&mut s, game, &[proc(7, FC5, 25.), proc(8, "blender.exe", cpu)], &[e(7, 1, 1, 88.)]);
        s
    };
    let s = look(40., 0);
    let blender = Some("blender.exe".to_string());
    assert_eq!(s.render_to_cool(at, 40_000, None), blender);
    // Moving a scene around, or a reading that is too old.
    assert_eq!(s.render_to_cool(at, 45_000, None), None);
    assert_eq!(s.render_to_cool(at, 0, None), None);
    assert_eq!(s.render_to_cool(at + 13_000, 40_000, None), None);
    // Readings come 5 to 10 s late: a long render must stay cooled between two of them.
    assert_eq!(s.render_to_cool(at + 10_500, 0, Some("blender.exe")), blender);
    // A render behind the window you use is cooled at once; FFmpeg waits as before.
    let mut hidden = Snapshot { front: Some(3), ..s.clone() };
    assert_eq!(hidden.render_to_cool(at, at, None), blender);
    hidden.renderer.as_mut().unwrap().name = "ffmpeg.exe".into();
    assert_eq!(hidden.render_to_cool(at, at, None), None);
    // Two of twenty threads busy since it started 3 s ago.
    assert_eq!(CpuTimes::since_start(100, 60_000_000, 30_000_100, 20), Some(10.));
    assert_eq!(CpuTimes::since_start(0, 60_000_000, 30_000_100, 20), None);
    // Blender open without a render, and a render beside a game.
    assert_eq!(look(1., 0).render_to_cool(at, 40_000, None), None);
    assert_eq!(look(40., 7).render_to_cool(at, 40_000, None), None);
    // Blender hands over to FFmpeg: one session.
    assert_eq!(s.render_to_cool(at, 0, Some("ffmpeg.exe")).as_deref(), Some("ffmpeg.exe"));
    // One that only the user knows about, until it is unmarked.
    let marked = Snapshot { marked: true, ..look(1., 0) };
    assert_eq!(marked.render_to_cool(at, 0, None).as_deref(), Some("Render"));
}
