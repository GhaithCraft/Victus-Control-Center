//! One table for the sidebar, contextual tabs, keyboard navigation and reachability tests.
use super::*;
use crate::policy::center::{Action as A, Mode};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Screen(Page),
    Monitor(A),
}
use Route::{Monitor, Screen};

impl Route {
    fn action(self) -> Act {
        match self {
            Screen(pg) => Act::Nav(pg),
            Monitor(a) => Act::Btn(Btn::Center(a)),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Screen(pg) => pg.title(),
            Monitor(A::Device) => "Device status",
            Monitor(A::Analysis) => "Session analysis",
            Monitor(A::Diagnostics) => "Diagnostics",
            Monitor(_) => "Activity",
        }
    }
}
const MONITOR: &[Route] = &[Monitor(A::Overview), Monitor(A::Device), Monitor(A::Analysis), Monitor(A::Diagnostics)];
struct Section {
    label: &'static str,
    icon: Page,
    tabs: &'static [Route],
}
const SECTIONS: [Section; 5] = [
    Section { label: "Dashboard", icon: Page::Overview, tabs: &[Screen(Page::Overview), Monitor(A::Overview), Monitor(A::Device)] },
    Section { label: "My games", icon: Page::Games, tabs: &[Screen(Page::Games), Screen(Page::Profile), Screen(Page::Tuning)] },
    Section { label: "Performance", icon: Page::Cpu, tabs: &[Screen(Page::Cpu), Screen(Page::Omen), Screen(Page::Sensors)] },
    Section { label: "Reports", icon: Page::Review, tabs: &[Screen(Page::Review), Monitor(A::Analysis), Screen(Page::Health)] },
    Section {
        label: "Device & protection",
        icon: Page::System,
        tabs: &[Screen(Page::Guard), Screen(Page::System), Monitor(A::Diagnostics), Screen(Page::Events)],
    },
];

fn current(page: Page, tab: u8) -> Route {
    if page == Page::Center {
        MONITOR.get(tab as usize).copied().unwrap_or(MONITOR[0])
    } else {
        Screen(page)
    }
}

fn section(route: Route) -> &'static Section {
    SECTIONS.iter().find(|s| s.tabs.contains(&route)).unwrap_or(&SECTIONS[0])
}

/// Ctrl+1..5, using the same destinations as the main navigation.
pub fn section_shortcut(number: usize) -> Option<Act> {
    SECTIONS.get(number.checked_sub(1)?).map(|s| s.tabs[0].action())
}
pub fn next_tab(page: Page, tab: u8, backwards: bool, readonly: bool) -> Act {
    let active = current(page, tab);
    let tabs = if readonly { MONITOR } else { section(active).tabs };
    let i = tabs.iter().position(|r| *r == active).unwrap_or_default();
    let delta = if backwards { tabs.len() - 1 } else { 1 };
    tabs[(i + delta) % tabs.len()].action()
}

fn brand(p: &mut P) {
    p.c.extend(place(icon(), 19., 18., 44., ICON));
    p.text(rect(74., 15., 133., 29.), "VICTUS", 21., true, TEXT, Align::Left);
    p.text(rect(75., 43., 135., 19.), "CONTROL CENTER", 10.5, true, ACCENT, Align::Left);
    p.fill(rect(20., 77., 176., 1.), 0., LINE);
    p.fill(rect(20., 76., 46., 3.), 0., NEON);
    p.fill(rect(69., 76., 14., 3.), 0., ACCENT);
}
pub(super) fn sidebar(p: &mut P, v: &View) {
    p.fill(rect(0., 0., 216., HEIGHT), 0., SIDE);
    p.fill(rect(215., 0., 1., HEIGHT), 0., LINE.alpha(155));
    brand(p);
    let route = current(p.ui.page(), v.center.tab);
    if v.center.readonly {
        p.card(rect(14., 104., 188., 158.), "MONITOR");
        p.text(rect(32., 148., 158., 28.), "Read only", 17., true, ACCENT, Align::Left);
        p.para(rect(32., 189., 152., 62.), "Monitoring without device control.", 13., BODY);
    } else {
        for (i, s) in SECTIONS.iter().enumerate() {
            let r = rect(12., 100. + i as f32 * 55., 192., 47.);
            let on = s.tabs.contains(&route);
            let a = s.tabs[0].action();
            if on {
                p.glow(r, 12., ACCENT);
                p.plate(r, 12., Color::hex(0x0C2A3C), Some(ACCENT.alpha(170)));
                p.fill(rect(r.x, r.y, 4., r.h - 12.), 0., ACCENT);
            } else if p.hovered(a) {
                p.plate(r, 12., CONTROL, None);
            }
            let c = if on {
                ACCENT
            } else if p.hovered(a) {
                TEXT
            } else {
                MUTED
            };
            glyph(&mut p.c, s.icon, r.x + 15., r.y + 13.5, c);
            let flagged = s.icon == Page::System && v.setup_drift;
            p.text(
                rect(r.x + 47., r.y, if flagged { 125. } else { 139. }, r.h),
                s.label,
                14.,
                on,
                if on { TEXT } else { BODY },
                Align::Left,
            );
            if flagged {
                p.c.push(Cmd::Circle { center: (r.x + 179., r.y + 23.), radius: 4., color: WARM });
            }
            p.hit(r, a);
        }
        p.text(rect(15., 382., 186., 20.), "Ctrl+1–5   /   Ctrl+Tab", 11., false, MUTED, Align::Center);
        let r = rect(13., 430., 190., 192.);
        let guard = Act::Nav(Page::Guard);
        p.card(r, "");
        if p.hovered(guard) {
            p.glow(r, 14., ACCENT);
        }

        p.text(rect(57., 444., 132., 24.), "SLEEP GUARD", 11., true, BODY, Align::Left);
        let missing = v.auto_sleep && !v.standby_ready && !v.guard_active && v.guard_tone != Tone::Bad;
        let (word, tone) = if missing { ("Sleep guard off", WARM) } else { (v.guard_word.as_str(), tone_color(v.guard_tone)) };
        glyph(&mut p.c, Page::Guard, 28., 447., tone);
        p.text(rect(29., 473., 160., 28.), word, if missing { 14. } else { 17. }, true, tone, Align::Left);
        if v.hotkeys_ok {
            p.text(rect(29., 508., 160., 19.), "Ctrl+Alt+F9 toggle", 11.5, false, MUTED, Align::Left);
            p.text(rect(29., 530., 160., 19.), "Ctrl+Alt+F12 restore", 11.5, false, MUTED, Align::Left);
        } else {
            p.text(rect(29., 510., 160., 24.), "Hotkeys unavailable", 11.5, true, WARM, Align::Left);
        }
        p.hit(rect(r.x, r.y, r.w, 125.), guard);
        let restore = v.guard_active || v.guard_tone == Tone::Bad;
        let (text, style, btn) =
            if restore { ("Wake / restore", Kind::Accent, Btn::Wake) } else { ("Display off", Kind::Normal, Btn::DisplayOff) };
        p.button(rect(26., 567., 164., 40.), text, style, Act::Btn(btn));
    }
    p.button(rect(15., 642., 186., 38.), "Exit completely", Kind::Danger, Act::Btn(Btn::Exit));
    p.text(rect(18., 687., 180., 21.), format!("v{}", v.version), 11., false, MUTED, Align::Center);
}

fn chip(p: &mut P, right: f32, text: &str, color: Color, width: f32) -> f32 {
    let r = rect(right - width, 13., width, 30.);
    p.plate(r, 8., color.alpha(24), Some(color.alpha(120)));
    p.c.push(Cmd::Circle { center: (r.x + 15., r.y + 15.), radius: 3.8, color });
    p.text(rect(r.x + 25., r.y, r.w - 33., r.h), text, 11.8, true, color, Align::Left);
    r.x - 10.
}
pub(super) fn header(p: &mut P, v: &View) {
    let route = current(p.ui.page(), v.center.tab);
    let s = section(route);
    let (title, tabs) = if v.center.readonly { ("Smart center", MONITOR) } else { (s.label, s.tabs) };
    p.text(rect(X0, 8., 320., 35.), title, 23., true, TEXT, Align::Left);
    let right = X0 + CW;
    p.button(rect(right - 83., 11., 83., 34.), if p.ui.arabic { "English" } else { "العربية" }, Kind::Normal, Act::Btn(Btn::Language));
    let mut edge = right - 94.;
    if v.center.readonly {
        chip(p, edge, "Read only", ACCENT, 125.);
    } else {
        if !v.session.is_empty() {
            edge = chip(p, edge, &v.session, COOL, 208.);
        }
        if v.control_mode == Mode::Safe {
            chip(p, edge, "Safe mode", WARM, 132.);
        } else {
            let (label, on) = if p.ui.page() == Page::Omen {
                (if v.omen_games { "OMEN on" } else { "OMEN off" }, v.omen_games)
            } else {
                (if v.auto_cpu { "Auto on" } else { "Auto off" }, v.auto_cpu)
            };
            edge = chip(p, edge, label, if on { ACCENT } else { BODY }, 122.);
            chip(p, edge, v.control_mode.label(), CAP, 142.);
        }
    }
    let mut x = X0;
    p.fill(rect(X0, 75., CW, 1.), 0., LINE);
    for &tab in tabs {
        let w = match tab {
            Screen(Page::Omen) => 165.,
            Screen(Page::Review) | Monitor(A::Analysis) => 143.,
            Screen(Page::Overview | Page::Games | Page::System | Page::Sensors | Page::Health | Page::Events)
            | Monitor(A::Overview) => 106.,
            _ => 125.,
        };
        let r = rect(x, 43., w, 33.);
        let on = tab == route;
        let a = tab.action();
        if p.hovered(a) {
            p.fill(rect(x, 45., w, 28.), 6., CONTROL);
        }
        p.text(r, tab.label(), 13., on, if on { ACCENT } else { BODY }, Align::Center);
        if on {
            p.fill(rect(x + 3., 71., w - 6., 7.), 0., ACCENT.alpha(45));
            p.fill(rect(x + 3., 73., w - 6., 3.), 0., ACCENT);
        }
        if tab == Screen(Page::System) && v.setup_drift {
            p.c.push(Cmd::Circle { center: (x + w - 8., 60.), radius: 3., color: WARM });
        }
        p.hit(r, a);
        x += w + 6.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destinations_have_one_home_and_are_reachable_in_two_clicks() {
        let all: Vec<_> = SECTIONS.iter().flat_map(|s| s.tabs.iter().copied()).collect();
        let mut expected: Vec<_> = PAGES.into_iter().filter(|p| *p != Page::Center).map(Screen).collect();
        expected.extend_from_slice(MONITOR);
        assert_eq!(expected.len(), all.len());
        for dest in expected {
            assert_eq!(all.iter().filter(|r| **r == dest).count(), 1);
            let routes = section(dest).tabs;
            let Screen(first) = routes[0] else { unreachable!() };
            for arabic in [false, true] {
                let frame = build(&View::default(), &Ui { page: Some(first), arabic, ..Default::default() });
                assert!(frame.hits.iter().any(|(r, a)| *a == dest.action() && frame.hit(r.x + r.w / 2., r.y + r.h / 2.) == Some(*a)));
            }
        }
    }
    #[test]
    fn keys_stay_in_the_current_section() {
        assert_eq!(section_shortcut(0), None);
        assert_eq!(section_shortcut(6), None);
        assert_eq!(next_tab(Page::Center, 2, false, false), Act::Nav(Page::Health));
        assert_eq!(next_tab(Page::Games, 0, true, false), Act::Nav(Page::Tuning));
        assert_eq!(next_tab(Page::Center, 3, false, true), MONITOR[0].action());
    }
}
