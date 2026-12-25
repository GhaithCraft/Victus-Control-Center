use victus::{
    policy::{
        session_report::Report,
        nvidia::Nvidia,
        suggest::{suggest, Verdict},
        tuning::{Analysis, Bucket, Context, Key, Preferences},
    },
    ui::{self, Act, Btn, Page, Ui, View},
};
const GAME: &str = "game.exe";
fn goal(fps: u32) -> Preferences {
    Preferences { fps, ..Default::default() }
}
/// One session: (FPS, GPU load, readings).
fn session(groups: &[(f64, u32, u32)]) -> Report {
    Report {
        game: GAME.into(),
        insights: Some(Analysis {
            context: Context { prefs: goal(120), ..Default::default() },
            play: groups.iter().map(|g| g.2).sum(),
            groups: groups.iter().map(|g| Bucket { fps: g.0 * f64::from(g.2), load: g.1, n: g.2, ..Default::default() }).collect(),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn set(v: Verdict) -> u32 {
    match v {
        Verdict::Set { fps, .. } => fps,
        v => panic!("{v:?}"),
    }
}
#[test]
fn a_full_graphics_card_lowers_the_goal_to_what_it_holds() {
    let r = [session(&[(74., 90, 60), (85., 90, 40), (110., 60, 10)])];
    assert_eq!(set(suggest(&r, GAME, goal(90), None)), 75);
    // The advice settles once followed.
    assert!(matches!(suggest(&r, GAME, goal(75), None), Verdict::Fits(p) if p == 100));
}
#[test]
fn a_limit_inside_the_game_becomes_the_goal() {
    let r = [session(&[(88., 90, 20), (89., 70, 40), (90., 60, 40)])];
    assert_eq!(set(suggest(&r, GAME, goal(100), None)), 90);
    // A hair below the goal is no reason to change it.
    let r = [session(&[(116., 60, 100)])];
    assert!(matches!(suggest(&r, GAME, goal(120), None), Verdict::Fits(0)));
}
#[test]
fn nothing_is_suggested_without_a_clear_reason() {
    let slow = [(74., 90, 100)];
    assert!(matches!(suggest(&[session(&[(119., 80, 80), (90., 90, 30)])], GAME, goal(120), None), Verdict::Fits(72)));
    // Little play, another game, uneven play below a full card, or a generation factor.
    assert_eq!(suggest(&[session(&[(74., 90, 40)])], GAME, goal(90), None), Verdict::Unknown);
    assert_eq!(suggest(&[session(&slow)], "other.exe", goal(90), None), Verdict::Unknown);
    assert_eq!(suggest(&[session(&[(50., 60, 50), (80., 60, 50)])], GAME, goal(120), None), Verdict::Unknown);
    assert_eq!(suggest(&[session(&slow)], GAME, Preferences { generation: 3, ..goal(90) }, None), Verdict::Unknown);
    // Mixed sessions and other graphics labels say nothing about the present ones.
    let mut mixed = session(&slow);
    mixed.insights.as_mut().unwrap().context.mixed = true;
    assert_eq!(suggest(&[mixed], GAME, goal(90), None), Verdict::Unknown);
    assert_eq!(suggest(&[session(&slow)], GAME, Preferences { quality: 2, ..goal(90) }, None), Verdict::Unknown);
}
#[test]
fn the_page_offers_the_goal_with_its_reason() {
    let page = Ui { page: Some(Page::Tuning), ..Default::default() };
    let mut v = View {
        selected_game: Some(0),
        games: vec![(GAME.into(), String::new())],
        rtss_games: true,
        tuning: goal(90),
        suggest: suggest(&[session(&[(74., 90, 100)])], GAME, goal(90), None),
        ..Default::default()
    };
    let has = |v: &View| ui::build(v, &page).hits.iter().any(|h| h.1 == Act::Btn(Btn::Suggest));
    assert!(has(&v));
    v.suggest = Verdict::Fits(80);
    assert!(!has(&v));
    assert!(Preferences::default().index(Key::Goal) > 0);
}
#[test]
fn nvidia_limits_are_followed() {
    let limit = |f| Some(Nvidia::new(Some(f), None, None));
    let none: [Report; 0] = [];
    assert_eq!(set(suggest(&none, GAME, goal(120), limit(90))), 90);
    assert_eq!(set(suggest(&none, GAME, goal(120), limit(93))), 90);
    // The same limit, a higher one, or none changes nothing.
    for f in [0, 117, 120, 144] {
        assert_eq!(suggest(&none, GAME, goal(120), limit(f)), Verdict::Unknown);
    }
    // Play that holds even less decides.
    assert_eq!(set(suggest(&[session(&[(74., 90, 100)])], GAME, goal(120), limit(90))), 75);
    let note = |n: Nvidia, g| n.note(g).1;
    assert!(note(limit(60).unwrap(), 90) && !note(limit(120).unwrap(), 90) && !note(Nvidia::default(), 90));
    assert!(note(Nvidia::new(None, Some(0x47814940), None), 90) && !note(Nvidia::new(None, Some(0x08416747), Some(0)), 90));
    assert!(note(Nvidia::new(None, None, Some(1)), 90));
}
