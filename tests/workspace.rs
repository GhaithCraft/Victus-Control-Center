//! Regression tests for the consolidated game and device screens.
use victus::{
    draw::Cmd,
    policy::center::Mode,
    ui::{self, Act, Btn, List, Page, Ui, View},
};
fn words(view: &View, page: Page, arabic: bool) -> Vec<String> {
    ui::build(view, &Ui { page: Some(page), arabic, ..Ui::default() })
        .cmds
        .into_iter()
        .filter_map(|c| match c {
            Cmd::Text { text, .. } | Cmd::Para { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}
#[test]
fn games_preserve_list_identity_through_scroll_and_rtl() {
    for count in [0usize, 1, 6, 7, 100] {
        for arabic in [false, true] {
            let v = View {
                games: (0..count).map(|i| (format!("game-{i:02}.exe"), String::new())).collect(),
                selected_game: count.checked_sub(1),
                ..View::default()
            };
            let f = ui::build(&v, &Ui { page: Some(Page::Games), arabic, scroll: [0, usize::MAX, 0], ..Ui::default() });
            let rows: Vec<_> = f
                .hits
                .iter()
                .filter_map(|(r, a)| {
                    if let Act::Row(List::Games, i) = a {
                        assert_eq!(f.hit(r.x + r.w / 2., r.y + r.h / 2.), Some(*a));
                        Some(*i)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(rows, (count.saturating_sub(ui::VISIBLE_GAMES)..count).collect::<Vec<_>>());
            assert!(f.hits.iter().any(|(_, a)| *a == Act::Btn(Btn::AddGame)));
            for b in [Btn::RemoveGame, Btn::EditGame] {
                assert_eq!(f.hits.iter().any(|(_, a)| *a == Act::Btn(b)), count > 0);
            }
        }
    }
}
#[test]
fn distinguish_saved_preference_from_worker_availability() {
    let mut v = View { auto_sleep: true, ..View::default() };
    assert!(words(&v, Page::Guard, true).iter().any(|t| t.contains("غير جاهزة")));
    v.control_mode = Mode::Safe;
    assert!(words(&v, Page::Guard, false).iter().any(|t| t.contains("paused in Safe mode")));
    v.control_mode = Mode::Observe;
    v.standby_ready = true;
    assert!(words(&v, Page::Guard, true).iter().any(|t| t.contains("حماية السكون جاهزة")));
}
#[test]
fn profile_and_mode_are_explicit() {
    let v = View { profile_game: Some("لعبة.exe".into()), profile_dirty: true, control_mode: Mode::Managed, ..View::default() };
    let ar = words(&v, Page::Profile, true);
    assert!(ar.iter().any(|s| s.contains("لعبة.exe")));
    assert!(ar.iter().any(|s| s.contains("غير محفوظة")));
    assert!(ar.iter().any(|s| s.contains("الإعدادات السابقة")));
}
#[cfg(windows)]
mod windows {
    use victus::{
        settings::Settings,
        win::app::{App, Effect, Then},
    };
    fn app() -> App {
        let mut settings = Settings { game_names: "a.exe,b.exe".into(), ..Default::default() };
        let mut config = settings.auto_profile;
        config.cap = 3400;
        settings.game_profiles.insert("b.exe".into(), config);
        let mut app = App::new(settings, Default::default());
        app.load_games();
        app
    }
    #[test]
    fn removal_requests_confirmation_for_the_named_game() {
        let mut a = app();
        a.selected_game = Some(1);
        let snapshot = a.saved.to_json();
        a.remove_game();
        let Some(Effect::Ask(_, _, _, Then::RemoveGame(n))) = a.effects.pop() else { panic!("missing confirmation") };
        assert_eq!(n, "b.exe");
        a.answered(Then::RemoveGame(n), false);
        assert_eq!(snapshot, a.saved.to_json());
    }
}

#[test]
fn dormant_smart_controls_stay_out_of_the_way() {
    use victus::policy::center::{Action, Priority};
    let mut view = View::default();
    for mode in [Mode::Observe, Mode::Safe, Mode::Legacy, Mode::Managed] {
        view.center.options.mode = mode;
        view.control_mode = mode;
        let f = ui::build(&view, &Ui { page: Some(Page::Center), ..Ui::default() });
        for a in [Action::Priority(Priority::Both), Action::Work, Action::Background] {
            assert_eq!(f.hits.iter().any(|(_, act)| *act == Act::Btn(Btn::Center(a))), mode == Mode::Managed);
        }
    }
}
