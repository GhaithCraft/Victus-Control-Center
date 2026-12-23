use victus::arabic::tr;
use victus::policy::{
    omen::{can_click, role, Mode, Node, Role, Schedule, Task},
    omen_fans::{Decision::*, *},
    omen_tiles::Pixels,
};
fn r(f: Fan, c: Option<bool>) -> Reading {
    Reading { fan: Some(f), curve: c }
}
const PERF: Option<Mode> = Some(Mode::Performance);
const BAL: Option<Mode> = Some(Mode::Balanced);

#[test]
fn auto_then_manual_then_checkbox_then_two_positive_reads() {
    let mut p = FanProbe::new(Task::Performance);
    let auto = Some(r(Fan::Auto, None));
    let off = Some(r(Fan::Manual, Some(false)));
    let on = Some(r(Fan::Manual, Some(true)));
    assert_eq!(p.observe(PERF, auto, 0), Wait);
    assert_eq!(p.observe(PERF, auto, 510), Press(Action::Manual));
    p.sent(Action::Manual);
    for ms in [1100, 1650] {
        assert_eq!(p.observe(PERF, auto, ms), Wait)
    }
    assert_eq!(p.observe(PERF, Some(r(Fan::Manual, None)), 2250), Wait);
    assert_eq!(p.observe(PERF, off, 2750), Wait);
    assert_eq!(p.observe(PERF, off, 3260), Press(Action::EnableCurve));
    p.sent(Action::EnableCurve);
    for ms in [3990, 4510, 5010] {
        assert_eq!(p.observe(PERF, off, ms), Wait)
    }
    assert_eq!(p.observe(PERF, on, 5610), Wait);
    assert_eq!(p.observe(PERF, on, 6130), Done);
}
#[test]
fn saved_curve_already_active_and_turning_on_during_relayout() {
    for initial in [None, Some(false), Some(true)] {
        let mut p = FanProbe::new(Task::Performance);
        assert_eq!(p.observe(PERF, Some(r(Fan::Manual, initial)), 0), Wait);
        let on = Some(r(Fan::Manual, Some(true)));
        let d = p.observe(PERF, on, 510);
        assert_eq!(d, if initial == Some(true) { Done } else { Wait });
        assert_eq!(p.observe(PERF, on, 1020), Done);
    }
}
#[test]
fn remembered_checkbox_does_not_imply_manual() {
    for f in [Fan::Auto, Fan::Max] {
        let data = r(f, Some(true));
        assert_eq!(decide(Task::Performance, PERF, data), Press(Action::Manual));
        let mut p = FanProbe::new(Task::Performance);
        p.sent(Action::Manual);
        let manual = Some(r(Fan::Manual, Some(true)));
        assert_eq!(p.observe(PERF, manual, 680), Wait);
        assert_eq!(p.observe(PERF, manual, 1200), Done);
    }
}
#[test]
fn unknown_curve_is_not_off_and_cannot_complete() {
    let mut p = FanProbe::new(Task::Performance);
    for i in 0..30 {
        assert_eq!(p.observe(PERF, Some(r(Fan::Manual, None)), i * 510), Wait)
    }
    assert_eq!(p.observe(PERF, Some(r(Fan::Manual, Some(false))), 15500), Wait);
    assert_eq!(p.observe(PERF, None, 16000), Wait);
    assert_eq!(p.observe(PERF, Some(r(Fan::Manual, Some(false))), 16500), Wait);
}
#[test]
fn retained_manual_and_max_restore_only_auto() {
    for f in [Fan::Manual, Fan::Max, Fan::Auto] {
        for c in [None, Some(false), Some(true)] {
            let mut p = FanProbe::new(Task::Balanced);
            let state = Some(r(f, c));
            assert_eq!(p.observe(BAL, state, 0), Wait);
            assert_eq!(
                p.observe(BAL, state, 540),
                if f == Fan::Auto { Done } else { Press(Action::Auto) }
            );
            if f != Fan::Auto {
                p.sent(Action::Auto);
                assert_eq!(p.observe(BAL, state, 1150), Wait);
                assert_eq!(p.observe(BAL, state, 1660), Wait);
                assert_eq!(p.observe(BAL, Some(r(Fan::Auto, None)), 2200), Wait);
                assert_eq!(p.observe(BAL, Some(r(Fan::Auto, None)), 2750), Done);
            }
        }
    }
}
#[test]
fn a_new_power_mode_breaks_thermal_confirmation() {
    let mut p = FanProbe::new(Task::Performance);
    let m = Some(r(Fan::Manual, Some(true)));
    assert_eq!(p.observe(PERF, m, 0), Wait);
    assert_eq!(p.observe(BAL, m, 550), Reverted);
    assert_eq!(p.observe(PERF, m, 1150), Wait);
    assert_eq!(p.observe(None, m, 1750), Wait);
    assert_eq!(p.observe(PERF, m, 2290), Wait);
    assert_eq!(p.observe(PERF, m, 2390), Wait);
}
#[test]
fn never_disable_a_curve_even_on_delayed_or_stale_readback() {
    let mut p = FanProbe::new(Task::Performance);
    p.sent(Action::EnableCurve);
    for i in 1..30 {
        assert_eq!(p.observe(PERF, Some(r(Fan::Manual, Some(false))), 500 * i), Wait)
    }
    assert_eq!(p.observe(PERF, Some(r(Fan::Auto, None)), 15200), Wait);
    assert_eq!(p.observe(PERF, Some(r(Fan::Auto, None)), 15800), Reverted);
}
#[test]
fn disagreement_is_inconclusive_and_missing_state_does_not_enable_clicks() {
    let off = r(Fan::Manual, Some(false));
    let on = r(Fan::Manual, Some(true));
    assert_eq!(off.merge(on), None);
    assert_eq!(r(Fan::Auto, None).merge(on), None);
    assert_eq!(on.merge(Reading::default()), Some(on));
    assert_eq!(
        Reading {
            fan: None,
            curve: Some(true)
        }
        .merge(r(Fan::Manual, None)),
        Some(on)
    );
    assert_eq!(
        decide(
            Task::Performance,
            PERF,
            Reading {
                fan: None,
                curve: Some(false)
            }
        ),
        Wait
    );
}
#[test]
fn no_fan_clicks_when_read_only_not_allowed_or_on_wrong_tile() {
    for role in [Role::Curve, Role::Fan(Fan::Manual), Role::Fan(Fan::Auto), Role::Fan(Fan::Max)] {
        for m in [None, BAL, PERF, Some(Mode::Eco)] {
            assert!(!can_click(true, Task::Check, role, m));
            for task in [Task::Performance, Task::Balanced] {
                assert!(!can_click(false, task, role, m));
                let allowed =
                    (task == Task::Performance && m == PERF && matches!(role, Role::Curve | Role::Fan(Fan::Manual)))
                        || (task == Task::Balanced && m == BAL && role == Role::Fan(Fan::Auto));
                assert_eq!(can_click(true, task, role, m), allowed);
            }
            assert_eq!(decide(Task::Check, m, r(Fan::Manual, Some(false))), Wait);
        }
    }
    for name in [
        "Auto Power Mode Settings",
        "Auto-switch to ECO Mode",
        "Reset to default",
        "Reference Temp",
        "System fan",
        "CPU",
        "Max fan speed",
        "Dynamic fan curve settings",
    ] {
        assert_eq!(role(name, ""), None)
    }
}
#[test]
fn named_controls_belong_to_the_thermal_panel_and_a_single_group() {
    let a = Anchor {
        x: 1135,
        y: 256,
        step: 236,
    };
    let node = |s, x, y, w| Node {
        role: role(s, "").unwrap(),
        x,
        y,
        w,
        h: 18,
    };
    let mut nodes = vec![
        node("AUTO", 15, 330, 44),
        node("MAX", 1060, 470, 32),
        node("Auto", 1115, 470, 40),
        node("Manual", 1157, 470, 61),
        node("Dynamic fan curve", 841, 611, 146),
    ];
    let g = Group::find(a, &nodes).unwrap();
    assert_eq!(g.target(Action::Manual), Some(3));
    assert_eq!(g.target(Action::Auto), Some(2));
    assert_eq!(g.target(Action::EnableCurve), Some(4));
    assert_eq!(checkbox_index(a, &nodes), Some(4));
    nodes.push(node("Dynamic fan curve", 841, 727, 138));
    assert!(checkbox_index(a, &nodes).is_none());
    assert!(Group::find(a, &nodes).is_none());
    nodes.pop();
    nodes.remove(2);
    assert!(Group::find(a, &nodes).is_none());
    assert_eq!(role("Dynamic fan curve, selected", ""), Some(Role::Curve));
}
#[test]
fn failed_curve_has_one_recovery_cycle_and_requires_sync_or_next_game() {
    let mut s = Schedule::default();
    s.update(true, Some(true), true);
    s.start(Task::Performance);
    s.finish(2200, None, true);
    s.recover_fans();
    assert!(s.recovering());
    assert_eq!(s.next(2300), Some(Task::Balanced));
    s.start(Task::Balanced);
    s.update(true, Some(true), true);
    assert!(s.recovering());
    s.finish(4700, Some(Mode::Balanced), false);
    for active in [Some(true), None, Some(true)] {
        s.update(true, active, true);
        assert_eq!(s.next(60000), None)
    }
    s.retry();
    assert_eq!(s.next(60100), Some(Task::Performance));
    s.start(Task::Performance);
    s.finish(61100, None, true);
    s.recover_fans();
    s.start(Task::Balanced);
    s.finish(64500, Some(Mode::Balanced), false);
    s.update(true, Some(false), true);
    assert_eq!(s.next(65800), None);
    s.update(true, Some(true), true);
    assert_eq!(s.next(69000), Some(Task::Performance));
}
#[test]
fn unconfirmed_auto_keeps_restore_obligation_and_retry_limit() {
    let mut s = Schedule::default();
    s.update(true, Some(true), true);
    s.start(Task::Performance);
    s.finish(3000, None, true);
    s.recover_fans();
    s.start(Task::Balanced);
    s.finish(8000, None, true);
    assert_eq!(s.next(22999), None);
    assert_eq!(s.next(23000), Some(Task::Balanced));
    s.start(Task::Balanced);
    s.finish(30000, None, true);
    assert_eq!(s.next(62000), None);
    assert!(s.pending);
    s.update(true, Some(false), true);
    assert_eq!(s.next(64000), Some(Task::Balanced));
}
#[test]
fn thermal_test_messages_in_arabic() {
    for msg in [
        "Performance, Manual and Dynamic fan curve confirmed.",
        "Balanced and Auto fans confirmed.",
        "Test passed. Performance with the fan curve and Balanced with Auto fans confirmed.",
        "Mouse test passed. Performance with the fan curve and Balanced with Auto fans confirmed.",
    ] {
        let v = tr(msg);
        assert!(v.contains("المراوح") || v.contains("التبريد"), "{v}");
    }
    let msg = tr(&victus::policy::omen::after_restore(
        "Dynamic fan curve not confirmed. Check the box in OMEN and retry.",
    ));
    assert!(
        msg.contains("منحنى") && msg.contains("المتوازن") && !msg.contains("confirmed"),
        "{msg}"
    );
}

const FRAME: Anchor = Anchor {
    x: 600,
    y: 180,
    step: 236,
};
fn dark_panel(fan: Fan, checked: Option<bool>) -> Vec<u8> {
    let mut buf = vec![8u8; 1000 * 700 * 4];
    let mut rect = |x: usize, y: usize, w: usize, h: usize, c: [u8; 3]| {
        for j in y..y + h {
            for i in x..x + w {
                let k = 4 * (j * 1000 + i);
                buf[k..k + 3].copy_from_slice(&c)
            }
        }
    };
    // Simple BGRA fixtures. The two halves of the switch are different colors.
    rect(534, 354, 66, 29, [225, 152, 75]);
    rect(600, 354, 66, 29, [188, 183, 75]);
    for (state, x) in [(Fan::Max, 549), (Fan::Auto, 600), (Fan::Manual, 651)] {
        let active = state == fan;
        if active {
            rect(x - 5, 363, 10, 10, [238; 3]);
        }
        rect(x - 10, 401, 20, 5, if active { [229; 3] } else { [68; 3] });
    }
    if let Some(on) = checked {
        rect(307, 538, 15, 15, [167; 3]);
        rect(308, 539, 13, 13, [8; 3]);
        rect(341, 542, 88, 5, [170; 3]);
        if on {
            rect(312, 543, 5, 5, [199; 3]);
            rect(314, 583, 81, 6, [191; 3]);
        } else {
            rect(416, 464, 13, 13, [230; 3]);
        }
    }
    buf
}
fn panel(b: &[u8]) -> Option<victus::policy::omen_fan_pixels::Panel> {
    Pixels {
        w: 1000,
        h: 700,
        bgra: b,
    }
    .fans(FRAME)
}
fn erase(buf: &mut [u8], x: usize, y: usize, w: usize, h: usize) {
    for j in y..y + h {
        buf[4 * (j * 1000 + x)..4 * (j * 1000 + x + w)].fill(8);
    }
}
#[test]
fn visual_switch_selects_only_the_requested_controls() {
    for fan in [Fan::Auto, Fan::Manual, Fan::Max] {
        for checked in [None, Some(true), Some(false)] {
            let b = dark_panel(fan, checked);
            let p = panel(&b).unwrap();
            assert_eq!(p.read, r(fan, if fan == Fan::Manual { checked } else { None }));
            assert_eq!(p.point(Action::Manual), (fan != Fan::Manual).then_some((651, 368)));
            assert_eq!(p.point(Action::Auto), (fan != Fan::Auto).then_some((600, 368)));
            assert_eq!(
                p.point(Action::EnableCurve),
                (fan == Fan::Manual && checked == Some(false)).then_some((314, 545))
            );
        }
    }
}
#[test]
fn incomplete_checkbox_rendering_never_counts_as_off() {
    for (checked, area) in [
        (true, (312, 543, 5, 5)),
        (false, (416, 464, 13, 13)),
        (false, (341, 542, 88, 5)),
        (true, (314, 583, 81, 6)),
    ] {
        let mut b = dark_panel(Fan::Manual, Some(checked));
        let (x, y, w, h) = area;
        erase(&mut b, x, y, w, h);
        let p = panel(&b).unwrap();
        assert_eq!(p.read, r(Fan::Manual, None));
        assert_eq!(p.point(Action::EnableCurve), None);
    }
}
#[test]
fn visual_rejects_missing_caption_lost_anchor_and_truncated_capture() {
    let mut b = dark_panel(Fan::Manual, Some(false));
    assert!(panel(&b[4..]).is_none());
    assert!(Pixels {
        w: 1000,
        h: 700,
        bgra: &b
    }
    .fans(Anchor { x: 314, ..FRAME })
    .is_none());
    erase(&mut b, 641, 401, 20, 5);
    assert!(panel(&b).is_none());
    b.fill(0);
    assert!(panel(&b).is_none());
}
