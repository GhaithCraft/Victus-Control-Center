//! Automatic OMEN Performance and the Afterburner check, on simulated readings and files.
use victus::{
    policy::{
        game_tools::afterburner_useful,
        omen_auto::{Base, Memory, Need, Reading, Why},
    },
    settings::Settings,
};

const GAME: &str = "game.exe";
/// The GPU at its limit in Balanced, below a goal of 120.
const LIMITED: Reading = Reading { usage: 97., watts: 80., limited: Some(true), gpu: 74., cpu: 80., fps: 85., clock: Some(2450.), throttle: false, hitches: 0 };
/// The same scene in Performance, clearly faster.
const MORE: Reading = Reading { watts: 100., gpu: 77., fps: 95., clock: Some(2580.), ..LIMITED };
/// The goal is met with room to spare.
const EASY: Reading = Reading { usage: 65., watts: 60., limited: Some(false), gpu: 66., cpu: 74., fps: 119., clock: Some(2100.), throttle: false, hitches: 0 };

fn need(memory: Option<Memory>) -> Need {
    let mut n = Need::default();
    n.begin(GAME, 120, memory, 1000);
    n
}
/// Plays `n` readings with OMEN following every answer at once.
fn play(need: &mut Need, r: Reading, n: usize) -> Vec<Why> {
    (0..n).filter_map(|_| need.add(r, Some(need.on())).then(|| need.why())).collect()
}

#[test]
fn an_easy_game_never_turns_performance_on() {
    let mut n = need(None);
    assert!(play(&mut n, EASY, 2000).is_empty());
    assert!(play(&mut n, Reading { fps: 115., ..LIMITED }, 500).is_empty());
    // Full power use at the goal is not a need either, nor is a GPU held by something else.
    assert!(play(&mut n, Reading { fps: 119., ..LIMITED }, 500).is_empty());
    assert!(play(&mut n, Reading { limited: Some(false), ..LIMITED }, 500).is_empty());
    assert!(!n.on() && n.memory(1).is_none());
}
#[test]
fn a_limited_gpu_gets_performance_and_keeps_it_when_it_uses_the_power() {
    let mut n = need(None);
    assert!(play(&mut n, LIMITED, 23).is_empty());
    assert_eq!(play(&mut n, LIMITED, 1), [Why::Limited]);
    // A trial is not a lesson yet.
    assert!(n.on() && n.memory(1).is_none());
    assert_eq!(play(&mut n, MORE, 800), [Why::Helps]);
    let m = n.memory(5000).unwrap();
    assert_eq!((m.helps, m.goal, m.base.watts, m.base.n), (true, 120, 80., 24));
    // The next session starts with it, and only at the same goal.
    assert!(need(Some(m)).on());
    let mut other = Need::default();
    other.begin(GAME, 60, Some(m), 6000);
    assert!(!other.on());
}
#[test]
fn performance_ends_when_it_adds_nothing_and_waits_a_week() {
    let mut n = need(None);
    assert_eq!(play(&mut n, LIMITED, 2000), [Why::Limited, Why::NoGain]);
    let m = n.memory(5000).unwrap();
    assert!(!m.helps && !n.on());
    let mut soon = Need::default();
    soon.begin(GAME, 120, Some(m), 5000 + 86_400);
    assert!(play(&mut soon, LIMITED, 500).is_empty());
    let mut later = Need::default();
    later.begin(GAME, 120, Some(m), 5000 + 8 * 86_400);
    assert_eq!(play(&mut later, LIMITED, 24), [Why::Limited]);
}
/// The reading `r` with one hitch in every `every`.
fn hitching(need: &mut Need, r: Reading, n: usize, every: usize) -> Vec<Why> {
    (0..n).flat_map(|i| play(need, Reading { hitches: u64::from(i % every == 0), ..r }, 1)).collect()
}
#[test]
fn more_power_without_more_frames_is_not_kept() {
    // Red Dead: about 8 W more, but the clock hardly moved. And a clock without frames.
    for r in [
        Reading { watts: 96., clock: Some(2490.), ..MORE },
        Reading { fps: 86., ..MORE },
        Reading { watts: 82., ..MORE },
    ] {
        let mut n = need(None);
        play(&mut n, LIMITED, 24);
        assert_eq!(play(&mut n, r, 500), [Why::NoGain]);
    }
    // Reaching the goal is enough, although the GPU then rests.
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    assert_eq!(play(&mut n, Reading { usage: 85., watts: 90., fps: 119., ..MORE }, 60), [Why::Helps]);
}
#[test]
fn new_throttling_ends_performance_even_after_it_was_kept() {
    let hot = |i: usize| Reading { throttle: i % 15 == 0, ..MORE };
    for before in [0, 100] {
        let mut n = need(None);
        play(&mut n, LIMITED, 24);
        play(&mut n, MORE, before);
        let seen: Vec<_> = (0..200).flat_map(|i| play(&mut n, hot(i), 1)).collect();
        assert_eq!(seen.last(), Some(&Why::Throttled));
        assert!(!n.on() && !n.memory(1).unwrap().helps);
    }
}
#[test]
fn more_hitches_end_performance_but_the_games_own_do_not() {
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    assert_eq!(hitching(&mut n, MORE, 200, 6), [Why::Rough]);
    assert!(!n.memory(1).unwrap().helps);
    // The same hitches in Balanced: Performance is not to blame.
    let mut n = need(None);
    hitching(&mut n, LIMITED, 24, 6);
    assert_eq!(hitching(&mut n, MORE, 400, 6), [Why::Helps]);
    // Slow menus after a start count neither way.
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    let menu = Reading { usage: 55., watts: 90., fps: 30., hitches: 40, ..MORE };
    assert!(play(&mut n, menu, 100).is_empty());
}
#[test]
fn a_remembered_start_is_judged_again() {
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    play(&mut n, MORE, 60);
    let m = n.memory(1).unwrap();
    // Another scene at a lower rate is fine; hitches are not.
    assert_eq!(play(&mut need(Some(m)), Reading { fps: 70., ..MORE }, 300), [Why::Helps]);
    assert_eq!(hitching(&mut need(Some(m)), MORE, 300, 5), [Why::Rough]);
    // The goal is met on less power than Balanced allows, so Performance ends at once.
    let mut easy = need(Some(m));
    assert_eq!(play(&mut easy, EASY, 60), [Why::Light]);
    assert!(!easy.on() && easy.memory(1).is_none());
    // A memory without a comparison is measured afresh.
    assert!(!need(Some(Memory { base: Base::default(), ..m })).on());
}
#[test]
fn heat_prevents_the_start_and_ends_performance() {
    for hot in [Reading { gpu: 80., ..LIMITED }, Reading { cpu: 87., ..LIMITED }] {
        assert!(play(&mut need(None), hot, 500).is_empty());
    }
    for hot in [Reading { gpu: 84., watts: 110., ..LIMITED }, Reading { cpu: 92., watts: 110., ..LIMITED }] {
        let mut n = need(None);
        play(&mut n, LIMITED, 24);
        assert_eq!(play(&mut n, hot, 500), [Why::Hot]);
        assert!(!n.on() && !n.memory(1).unwrap().helps);
    }
}
#[test]
fn a_lighter_part_returns_to_balanced_with_few_switches() {
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    play(&mut n, MORE, 60);
    let light = play(&mut n, EASY, 119);
    assert_eq!(light, [Why::Light]);
    assert!(!n.on() && n.memory(1).is_none());
    // Alternating scenes cannot switch OMEN again and again.
    let mut starts = 1;
    for _ in 0..50 {
        starts += play(&mut n, LIMITED, 150).iter().filter(|w| **w == Why::Limited).count();
        play(&mut n, MORE, 60);
        play(&mut n, EASY, 150);
    }
    assert!(starts <= 2, "{starts}");
}
#[test]
fn readings_during_a_switch_or_without_values_are_ignored() {
    let mut n = need(None);
    for _ in 0..200 {
        assert!(!n.add(LIMITED, None) && !n.add(LIMITED, Some(true)));
        assert!(!n.add(Reading { watts: f64::NAN, ..LIMITED }, Some(false)));
    }
    assert!(!n.on());
}
#[test]
fn lost_readings_end_performance_without_a_lesson() {
    let mut n = need(None);
    play(&mut n, LIMITED, 24);
    play(&mut n, MORE, 60);
    n.lose();
    assert!(!n.on() && n.why() == Why::Blind && n.memory(1).is_none());
    assert!(play(&mut n, LIMITED, 500).is_empty());
    // Nothing to end in Balanced.
    let mut n = need(None);
    n.lose();
    assert_eq!(n.why(), Why::Measuring);
}
#[test]
fn settings_keep_the_choice_and_what_was_learned() {
    // Automatic by default, also over settings of earlier versions.
    let mut s = Settings::load(Some(r#"{"OMENWithGames":true}"#));
    assert!(s.omen_auto && s.omen_memory.is_empty());
    s.omen_auto = false;
    s.omen_memory.insert(GAME.into(), Memory { helps: true, goal: 90, base: Base { n: 24, watts: 78.5, fps: 70., ..Default::default() }, at: 7 });
    assert_eq!(Settings::load(Some(&s.to_json())), s);
}
#[test]
fn afterburner_is_useful_only_when_it_would_do_something() {
    let general = "[Settings]\r\nStartWithWindows=0\r\nCaptureOSD=1\r\nProfile1Hotkey=00000000h\r\nProfile2D=-1\r\nProfile3D=-1\r\nSwAutoFanControl=0\r\nSwAutoFanControlFlags=00000000h\r\nEnableLog=0\r\n";
    let gpu = "[Startup]\r\nFormat=2\r\nCoreClkBoost=\r\nVFCurve=\r\nMemClkBoost=0\r\n[Profile1]\r\nFormat=2\r\nCoreClkBoost=-240000\r\nVFCurve=00AB\r\n";
    assert!(!afterburner_useful([general, gpu]));
    for (from, to) in [
        ("Profile3D=-1", "Profile3D=0"),
        ("SwAutoFanControl=0", "SwAutoFanControl=1"),
        ("EnableLog=0", "EnableLog=1"),
        ("Profile1Hotkey=00000000h", "Profile1Hotkey=00000070h"),
    ] {
        assert!(afterburner_useful([general.replace(from, to).as_str(), gpu]), "{to}");
    }
    let applied = gpu.replacen("CoreClkBoost=", "CoreClkBoost=-240000", 1);
    assert!(afterburner_useful([general, applied.as_str()]));
}
