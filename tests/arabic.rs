use std::collections::HashSet;
use victus::{
    arabic::{contains_arabic, tr, CATALOG},
    draw::Cmd,
    policy::{
        auto_cpu,
        tuning::{Key, KEYS},
    },
    settings::Settings,
    setup_scene as setup,
    ui::{self, Act, Btn, Drop, Page, Ui, View, PAGES},
};

fn has(commands: &[Cmd], expected: &str) -> bool {
    commands
        .iter()
        .any(|cmd| matches!(cmd,Cmd::Text{text,..}|Cmd::Para{text,..} if text==expected))
}

#[test]
fn translation_keys_are_unique_and_keep_all_arguments() {
    let mut seen = HashSet::new();
    for line in CATALOG.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
        let (key, value) = line.split_once(" => ").unwrap();
        assert!(seen.insert(key), "duplicate {key}");
        assert!(!key.is_empty() && !value.is_empty());
        assert_eq!(key.matches("{}").count(), value.matches("{}").count(), "{key}");
        assert_eq!(tr(key), value, "{key}");
    }
    for key in KEYS {
        assert!(contains_arabic(&tr(key.title())), "{key:?}");
    }
}

#[test]
fn mirrored_geometry_preserves_interaction_on_all_pages() {
    let mut v = View::default();
    v.games = vec![("rdr2.exe".into(), "".into()), ("لعبة.exe".into(), "".into())];
    v.selected_game = Some(0);
    v.events = vec![
        "Performance".to_owned(),
        "2026-12-16T11:51:47+03:00 OMEN: Balanced confirmed twice using UI Automation.".to_owned(),
    ];
    for page in PAGES {
        let ui = Ui {
            page: Some(page),
            ..Default::default()
        };
        let en = ui::build(&v, &ui);
        let ar = ui::build(&v, &Ui { arabic: true, ..ui });
        assert!(has(&en.cmds, "العربية") && has(&ar.cmds, "English"));
        assert!(has(&ar.cmds, &tr(page.title())), "{page:?}");
        assert_eq!(ar.hit(62., 41.), Some(Act::Btn(Btn::Language)));
        assert_eq!(en.hit(ui::WIDTH - 62., 41.), Some(Act::Btn(Btn::Language)));
        assert_eq!(ar.hits.len(), en.hits.len());
        for ((r, act), (t, other)) in en.hits.iter().zip(&ar.hits) {
            assert_eq!(act, other);
            assert!((r.x + t.x + r.w - ui::WIDTH).abs() < 0.01);
            assert_eq!((r.y, r.w, r.h), (t.y, t.w, t.h));
            assert_eq!(en.hit(r.x + r.w / 2., r.y + r.h / 2.), ar.hit(t.x + t.w / 2., t.y + t.h / 2.));
        }
        if page == Page::Games {
            let (r, t) = (en.input.unwrap(), ar.input.unwrap());
            assert_eq!(r.x + t.x + t.w, ui::WIDTH);
            assert!(has(&ar.cmds, "لعبة.exe"));
        }
        if page == Page::Events {
            for event in &v.events {
                assert!(has(&ar.cmds, event));
            }
        }
        assert_eq!(ar.scrollers.len(), en.scrollers.len());
        for (a, b) in en.scrollers.iter().zip(&ar.scrollers) {
            assert_eq!(a.list, b.list);
            assert_eq!(a.r.x + b.r.x + b.r.w, ui::WIDTH);
        }
    }
}

#[test]
fn both_120_fps_profiles_stay_intact_in_either_language() {
    let s = Settings::load(Some(r#"{"GameTuning":{"rdr2.exe":{"Fps":120},"acodyssey.exe":{"Fps":120}}}"#));
    let original = s.to_json();
    for name in ["rdr2.exe", "acodyssey.exe"] {
        let v = View {
            games: vec![(name.into(), String::new())],
            selected_game: Some(0),
            tuning: s.prefs(name),
            ..Default::default()
        };
        let d = Drop::Tuning(Key::Goal);
        let index = v.tuning.index(Key::Goal);
        assert_eq!(ui::drop_options(&v, d)[index], "120 FPS");
        for arabic in [true, false] {
            let frame = ui::build(
                &v,
                &Ui {
                    page: Some(Page::Tuning),
                    open: Some(d),
                    drop_scroll: index,
                    arabic,
                    ..Default::default()
                },
            );
            assert!(has(&frame.cmds, "120 FPS"));
            assert!(frame.scrollers.iter().any(|sc| sc.list.is_none()));
            assert_eq!(v.tuning.fps, 120);
        }
    }
    assert_eq!(original, s.to_json());
}

#[test]
fn filenames_and_identifiers_survive_translation() {
    let name = "لعبة المغامرة.exe";
    let list = auto_cpu::change_game("", name, false).unwrap();
    assert!(auto_cpu::parse_games(&list).unwrap().contains(name));
    assert_eq!(auto_cpu::change_game(&list, name, true).unwrap(), "");
    assert!(auto_cpu::parse_games(&format!("{}.exe", "ع".repeat(256))).is_err());
    assert!(auto_cpu::parse_games(r"C:\لعبة.exe").is_err());
    for s in [
        r"C:\Games\لعبة المغامرة.exe",
        "Show Runner.EXE",
        "rdr2.exe",
        "لعبة المغامرة.exe",
        "120 FPS",
    ] {
        assert_eq!(tr(s), s);
    }
    assert!(tr("Gaming · لعبة المغامرة.exe").contains(name));
}

#[test]
fn nested_omen_feedback_is_readable() {
    let s = tr("Performance unconfirmed. OMEN did not switch. Try Allow mouse clicks in OMEN. Balanced confirmed.");
    for term in ["الأداء", "بالنقر", "المتوازن"] {
        assert!(s.contains(term), "{s}");
    }
    assert!(!s.contains("unconfirmed"));
    assert!(tr("RTSS profile verified at 120 FPS").contains("120"));
}

#[test]
fn setup_button_is_separate_from_install_and_uninstall() {
    for screen in [
        setup::Screen::Ready {
            installed: Some("13.1.1".into()),
        },
        setup::Screen::ConfirmUninstall,
        setup::Screen::Installed,
    ] {
        let view = setup::View {
            screen: &screen,
            folder: r"C:\Program Files\Victus Pointer Guard",
            startup: true,
            hover: None,
            pressed: None,
        };
        let ar = setup::localized(&view, true);
        let en = setup::localized(&view, false);
        assert_eq!(setup::hit(&ar.hot, 538., 242.), Some(setup::Action::Language));
        assert_eq!(setup::hit(&en.hot, 102., 242.), Some(setup::Action::Language));
        assert_eq!(setup::hit(&ar.hot, 104., 358.), Some(setup::Action::Primary));
        assert!(has(&ar.cmds, "English") && has(&en.cmds, "العربية"));
        if matches!(screen, setup::Screen::Ready { .. }) {
            assert!(has(&ar.cmds, "تحديث") && has(&ar.cmds, view.folder));
        }
    }
}

#[test]
fn arabic_first_and_explicit_english_survives_restart() {
    use victus::arabic::preferred_arabic;
    for pref in [None, Some("ar"), Some("ar\r\n"), Some(""), Some("????")] {
        assert!(preferred_arabic(pref));
    }
    assert!(!preferred_arabic(Some("en")));
    assert!(!preferred_arabic(Some("en\r\n")));
}

#[test]
fn app_explains_which_english_controls_to_open() {
    let localized = tr("Power controls not found. Open VICTUS Laptop > Performance Control in English.");
    assert!(contains_arabic(&localized));
    assert!(localized.contains("VICTUS Laptop") && localized.contains("Performance Control"));
    assert_eq!(tr("Performance"), "الأداء");
    assert_eq!(tr("Balanced"), "متوازن");
}
