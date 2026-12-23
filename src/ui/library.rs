use super::*;
use crate::policy::center::{Action, Mode};

pub(super) fn overview(p: &mut P, v: &View) {
    let r = rect(X0, 88., 583., 192.);
    artwork::horizon(p, r);
    let x = r.x + 22.;
    let (eyebrow, title) = if v.session.is_empty() {
        (
            "GAME LIBRARY",
            if v.games.is_empty() { "Add your first game".to_owned() } else { format!("Games in library  ·  {}", v.games.len()) },
        )
    } else {
        ("GAME SESSION", v.session.rsplit_once(" · ").map(|(name, _)| name).unwrap_or(&v.session).to_string())
    };
    p.text(rect(x, r.y + 16., 290., 20.), eyebrow, 11.5, true, ACCENT, Align::Left);
    p.text(rect(x, r.y + 38., 310., 39.), title, 24., true, TEXT, Align::Left);
    let desc = if v.control_mode == Mode::Safe {
        "Safe mode pauses automatic profiles."
    } else if v.games.is_empty() {
        "Browse for the game executable to set up its profile."
    } else if !v.auto_cpu && v.auto_message == "Auto is off. Manual profiles available." {
        "Auto CPU is off. Tools can still run."
    } else if !v.auto_message.is_empty() {
        &v.auto_message
    } else if v.auto_cpu {
        "Choose a profile for each game."
    } else {
        "Auto CPU is off. Tools can still run."
    };
    p.para(rect(x, r.y + 81., 291., 48.), desc, 12., BODY);
    p.button(rect(x, r.y + 134., 141., 38.), "Manage games", Kind::Accent, Act::Nav(Page::Games));
    if !v.games.is_empty() {
        p.button(rect(x + 151., r.y + 134., 131., 38.), "Session review", Kind::Normal, Act::Nav(Page::Review));
    }

    let c = rect(X0 + 599., 88., 305., 192.);
    p.card(c, "CPU POWER");
    let name = match (v.cpu_title.is_empty(), v.preset.and_then(|i| PRESETS.get(i))) {
        (false, _) => v.cpu_title.as_str(),
        (_, Some((title, _))) => *title,
        _ => "Custom values",
    };
    p.text(rect(c.x + 20., c.y + 35., 265., 26.), name, 17., true, TEXT, Align::Left);
    p.para(rect(c.x + 20., c.y + 65., 265., 46.), &v.thermal_text, 11.5, BODY);
    if v.control_mode == Mode::Safe {
        p.button(rect(c.x + 20., c.y + 113., 265., 31.), "Safe mode", Kind::Normal, Act::Btn(Btn::Center(Action::Overview)));
    } else {
        p.toggle(rect(c.x + 20., c.y + 110., 265., 32.), "Auto game profiles", v.auto_cpu, Act::Toggle(Tog::AutoCpu));
    }
    p.button(rect(c.x + 20., c.y + 148., 265., 32.), "CPU profiles", Kind::Normal, Act::Nav(Page::Cpu));
    live(p, v);
}

pub const VISIBLE_GAMES: usize = 6;

/// Scroll in whole rows. The scroll position is independent of the selected game.
fn game_rows(p: &mut P, v: &View, r: Rect) {
    let len = v.games.len();
    let max = len.saturating_sub(VISIBLE_GAMES);
    let start = p.ui.scroll[List::Games as usize].min(max);
    p.scrollers.push(Scroller { r, list: Some(List::Games), rows: len, visible: VISIBLE_GAMES });
    if len == 0 {
        p.fill(r, 11., BG);
        glyph(&mut p.c, Page::Games, r.x + r.w / 2. - 10., r.y + 86., ACCENT);
        p.text(rect(r.x, r.y + 118., r.w, 34.), "No games listed", 18., true, TEXT, Align::Center);
        p.text(
            rect(r.x + 3., r.y + 158., r.w - 6., 27.),
            "Browse for a file or type its name below.",
            13.,
            false,
            BODY,
            Align::Center,
        );
        return;
    }
    let h = r.h / VISIBLE_GAMES as f32;
    for (i, (name, cap)) in v.games.iter().enumerate().skip(start).take(VISIBLE_GAMES) {
        let y = r.y + h * (i - start) as f32;
        let row = rect(r.x, y, r.w - if max > 0 { 11. } else { 0. }, h - 5.);
        let action = Act::Row(List::Games, i);
        let selected = v.selected_game == Some(i);
        let playing = v.session.rsplit_once(" · ").map_or(v.session.as_str(), |(exe, _)| exe) == name;
        p.plate(
            row,
            10.,
            if selected {
                ACCENT.alpha(30)
            } else if p.hovered(action) {
                CONTROL_HOVER
            } else {
                BG.alpha(145)
            },
            selected.then_some(ACCENT),
        );
        let (ix, iy) = (row.x + 9., row.y + (row.h - 35.) / 2.);
        match v.game_icons.get(name) {
            Some(path) => p.c.push(Cmd::Icon { r: rect(ix, iy, 35., 35.), path: path.clone() }),
            None => artwork::emblem(p, ix, iy, name),
        }
        p.text(rect(row.x + 56., y + 3., row.w - 168., 24.), name, 14., true, TEXT, Align::Left);
        let desc = if cap.is_empty() { "Global profile" } else { "Custom profile" };
        p.text(rect(row.x + 56., y + 26., row.w - 168., 19.), desc, 11.5, false, if selected { ACCENT } else { MUTED }, Align::Left);
        if !cap.is_empty() {
            p.text(
                rect(row.x + row.w - 112., y + 2., 98., if playing { 23. } else { row.h - 4. }),
                cap,
                12.5,
                true,
                CAP,
                Align::Right,
            );
        }
        if playing {
            p.text(
                rect(row.x + row.w - 112., y + if cap.is_empty() { 0. } else { 24. }, 98., if cap.is_empty() { row.h } else { 21. }),
                "In session",
                11.,
                true,
                COOL,
                Align::Right,
            );
        }
        p.hit(row, action);
    }
    if max > 0 {
        let h = (r.h * VISIBLE_GAMES as f32 / len as f32).max(22.);
        let y = r.y + (r.h - h) * start as f32 / max as f32;
        p.fill(rect(r.x + r.w - 5., r.y, 4., r.h), 2., TRACK);
        p.fill(rect(r.x + r.w - 5., y, 4., h), 2., MUTED);
    }
}

pub(super) fn games(p: &mut P, v: &View) {
    let c = rect(X0, 88., 444., 612.);
    let x = c.x + 18.;
    p.card(c, "GAME LIBRARY");
    p.text(rect(x + 180., c.y + 12., 228., 23.), format!("{} / 100", v.games.len()), 12., true, MUTED, Align::Right);
    if v.control_mode == Mode::Safe {
        p.button(
            rect(x, 128., 408., 32.),
            "Safe mode pauses automatic profiles.",
            Kind::Normal,
            Act::Btn(Btn::Center(Action::Overview)),
        );
    } else {
        p.toggle(rect(x, 128., 408., 32.), "Auto game profiles", v.auto_cpu, Act::Toggle(Tog::AutoCpu));
    }
    game_rows(p, v, rect(x, 172., 408., 324.));
    p.button(rect(x, 505., 146., 37.), "+ Browse EXE", Kind::Accent, Act::Btn(Btn::BrowseGame));
    if v.selected_game.is_some() {
        p.button(rect(x + 154., 505., 133., 37.), "Remove selected", Kind::Danger, Act::Btn(Btn::RemoveGame));
    }
    p.button(rect(x + 295., 505., 113., 37.), "Reset list", Kind::Normal, Act::Btn(Btn::ResetGames));
    let input = rect(x, 555., 281., 38.);
    p.plate(input, 9., BG, Some(LINE));
    p.input = Some(input);
    p.button(rect(x + 291., 555., 117., 38.), "Add name", Kind::Normal, Act::Btn(Btn::AddGame));
    p.para(
        rect(x, 610., 408., 73.),
        if v.auto_message.is_empty() {
            "Use a file name such as game.exe. The library matches names, not installation paths."
        } else {
            &v.auto_message
        },
        12.,
        BODY,
    );

    let x = X0 + 460.;
    let cover = rect(x, 88., 444., 135.);
    artwork::horizon(p, cover);
    let selected = v.selected_game.and_then(|i| v.games.get(i));
    p.text(rect(x + 20., cover.y + 18., 225., 20.), "SELECTED GAME", 11., true, ACCENT, Align::Left);
    p.text(rect(x + 20., cover.y + 40., 238., 36.), selected.map_or("None selected", |g| g.0.as_str()), 21., true, TEXT, Align::Left);
    if let Some((_, cap)) = selected {
        p.text(
            rect(x + 20., cover.y + 85., 222., 25.),
            if cap.is_empty() { "Global profile" } else { "Custom profile" },
            13.,
            false,
            BODY,
            Align::Left,
        );
        p.card(rect(x, 235., 444., 301.), "PROFILE");
        p.para(rect(x + 20., 274., 404., 63.), &v.selected_note, 12.5, BODY);
        p.fill(rect(x + 20., 344., 404., 1.), 0., LINE);
        let [head, temps, perf] = &v.selected_report;
        if !head.is_empty() {
            p.text(rect(x + 20., 354., 404., 23.), head, 12., true, TEXT, Align::Left);
            p.text(rect(x + 20., 380., 404., 20.), temps, 12., false, BODY, Align::Left);
            p.para(rect(x + 20., 406., 404., 49.), perf, 12., BODY);
        } else {
            p.text(rect(x + 20., 362., 404., 24.), "No session report yet", 14., true, TEXT, Align::Left);
            p.para(
                rect(x + 20., 394., 404., 61.),
                "Reports appear after a game session with an automatic CPU profile and enough samples.",
                12.5,
                MUTED,
            );
        }
        for (i, (text, action)) in [
            ("Edit its profile", Act::Btn(Btn::EditGame)),
            ("Game tuning", Act::Nav(Page::Tuning)),
            ("Session review", Act::Nav(Page::Review)),
        ]
        .into_iter()
        .enumerate()
        {
            p.button(rect(x + 20. + 137. * i as f32, 477., 130., 39.), text, if i == 0 { Kind::Accent } else { Kind::Normal }, action);
        }
    } else {
        p.card(rect(x, 235., 444., 301.), "GAME PROFILE");
        p.text(
            rect(x + 20., 289., 404., 38.),
            if v.games.is_empty() { "Add your first game" } else { "Select a game" },
            20.,
            true,
            TEXT,
            Align::Left,
        );
        p.para(
            rect(x + 20., 342., 404., 88.),
            "Choose a game to edit its CPU profile, set a frame rate goal and review the last session.",
            14.,
            BODY,
        );
        p.button(rect(x + 20., 464., 210., 40.), "Game profile", Kind::Normal, Act::Nav(Page::Profile));
    }
    p.card(rect(x, 550., 444., 150.), "ADAPTIVE ENGINE");
    p.text(
        rect(x + 20., 587., 404., 25.),
        if v.session.is_empty() { "No CPU profile session" } else { &v.session },
        13.,
        true,
        if v.session.is_empty() { MUTED } else { COOL },
        Align::Left,
    );
    p.para(rect(x + 20., 620., 404., 69.), &v.sensor_status, 12., BODY);
}
