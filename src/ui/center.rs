use super::*;
use crate::policy::center::{Action as A, Mode, Panel, Process};
fn label(p: &mut P, x: f32, y: f32, w: f32, s: impl Into<String>, size: f32, tint: Color) {
    p.text(rect(x, y, w, 23.), s, size, size >= 15., tint, Align::Left);
}
fn btn(p: &mut P, x: f32, y: f32, w: f32, s: &str, on: bool, a: A) {
    p.button(rect(x, y, w, 36.), s, if on { Kind::Accent } else { Kind::Normal }, Act::Btn(Btn::Center(a)));
}
fn data(p: &mut P, x: f32, y: f32, w: f32, k: &str, s: impl Into<String>, t: Color) {
    label(p, x, y, w, k, 11., MUTED);
    label(p, x, y + 23., w, s, 16., t);
}
fn percent(a: Option<&Process>, gpu: bool) -> String {
    let Some(a) = a else { return "—".into() };
    let n = if gpu { a.gpu } else { a.cpu };
    let name = if a.name.is_empty() { "?" } else { &a.name };
    n.map(|x| format!("{name}  ·  {x:.1}%")).unwrap_or_else(|| "—".into())
}
fn v(n: Option<f64>) -> String {
    n.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into())
}
fn mhz(n: u32) -> String {
    if n > 0 {
        format!("{n} MHz")
    } else {
        "—".into()
    }
}
pub(super) fn draw(p: &mut P, view: &View) {
    let c = &view.center;
    let context = match c.tab {
        1 => "Compare the requested limits with recent measurements and their sources.",
        2 if c.readonly => "LAST MONITORED SESSION",
        2 => "The last monitored session across all games. Choose Session review for a specific game.",
        3 => "Check compatibility and review the data included in a local report.",
        _ => "Current activity, control decisions and local learning",
    };
    label(p, X0 + 3., 94., CW - 6., context, 13., BODY);
    match c.tab {
        1 => device(p, c),
        2 => analysis(p, c),
        3 => diagnostics(p, view),
        _ => activity(p, c),
    }
    let foot = if !c.note.is_empty() {
        &c.note
    } else if c.readonly {
        "Read only"
    } else {
        match c.options.mode {
            Mode::Observe => "Recording only. Your game settings still apply.",
            Mode::Managed => "Smart control on AC. Manual changes take priority.",
            Mode::Legacy => "Recording is off. Your game settings still apply.",
            Mode::Safe => "Automatic profiles, workload controls and new monitoring are off.",
        }
    };
    // The modes explain themselves on the first tab.
    let y = match c.tab {
        1..=3 => 670.,
        _ if c.note.is_empty() && !c.readonly => return,
        _ => 693.,
    };
    label(p, X0 + 5., y, CW - 10., foot, 12., if c.note.is_empty() { MUTED } else { WARM });
}
fn activity(p: &mut P, c: &Panel) {
    let s = &c.latest;
    p.card(rect(X0, 126., CW, 100.), "NOW");
    let state = if !c.options.collecting() {
        "Monitoring off"
    } else if c.stale {
        "Waiting for activity"
    } else {
        s.task.label()
    };
    data(p, 256., 162., 237., "Main task", state, TEXT);
    data(
        p,
        499.,
        162.,
        267.,
        "Other activity",
        if c.stale || !c.options.collecting() {
            "—"
        } else if s.game.is_none() && s.renderer.is_some() {
            "Render workload"
        } else {
            s.load.label()
        },
        if s.load.external() { WARM } else { ACCENT },
    );
    data(
        p,
        776.,
        162.,
        168.,
        "Power supply",
        match s.ac {
            Some(true) => "Plugged in",
            Some(false) => "On battery",
            _ => "—",
        },
        TEXT,
    );
    data(p, 960., 162., 155., "In this state", format!("{:02}:{:02}", c.elapsed / 60, c.elapsed % 60), TEXT);
    p.card(rect(X0, 236., 443., 130.), "OTHER PROCESSES");
    label(p, 256., 276., 58., "CPU", 12., MUTED);
    label(p, 320., 276., 339., percent(s.cpu.as_ref(), false), 14., TEXT);
    label(p, 256., 304., 58., "GPU", 12., MUTED);
    label(p, 320., 304., 339., percent(s.gpu.as_ref(), true), 14., TEXT);
    if c.stale {
        label(p, 256., 334., 398., "Coverage incomplete", 11., MUTED);
    }
    p.card(rect(691., 236., 449., 130.), "LATEST CPU DECISION");
    if let Some(d) = &c.decision {
        label(p, 711., 270., 401., &d.reason, 15., ACCENT);
        for (i, (k, n)) in [("Proposed", d.proposed), ("Requested", d.requested), ("Last verified", d.verified.unwrap_or_default())]
            .into_iter()
            .enumerate()
        {
            data(p, 711. + i as f32 * 137., 306., 132., k, mhz(n), TEXT);
        }
    } else {
        p.para(rect(711., 274., 397., 77.), "Decisions appear during an adaptive game session.", 13., MUTED);
    }
    if c.readonly {
        p.card(rect(X0, 376., CW, 220.), "OBSERVED WORKLOADS");
        jobs(p, c, 421.);
        p.para(
            rect(256., 517., 850., 56.),
            "These durations describe detected activity. They do not measure render progress.",
            13.,
            MUTED,
        );
        return;
    }
    controls(p, c);
}
/// The mode first, each with what it does. Below it, the options that only Smart control has.
fn controls(p: &mut P, c: &Panel) {
    use crate::policy::center::{Priority, BACKGROUND_FPS};
    const LEFT: f32 = 256.;
    const RIGHT: f32 = 700.;
    let explain = |p: &mut P, x: f32, y: f32, s: &str, tint| p.para(rect(x, y, 420., 34.), s, 11.5, tint);
    p.card(rect(X0, 376., CW, 314.), "CONTROL MODE");
    for (i, (mode, a, does)) in [
        (Mode::Managed, A::Managed, "Applies your game settings and adds the options below. Works on AC power."),
        (Mode::Observe, A::Observe, "Applies your game settings. Only records what Smart control would do."),
        (Mode::Legacy, A::Legacy, "Applies your game settings without recording activity."),
        (Mode::Safe, A::Safe, "Turns off everything automatic, including sleep protection."),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, on) = (LEFT + i as f32 * 218., mode == c.options.mode);
        btn(p, x, 416., 210., mode.label(), on, a);
        p.para(rect(x + 2., 457., 206., 46.), does, 11.5, if on { TEXT } else { MUTED });
    }
    p.fill(rect(LEFT, 508., 864., 1.), 0., LINE);
    label(p, LEFT, 514., 420., "Smart control options", 12., ACCENT);
    if c.options.collecting() {
        let y = if c.options.managed() { 610. } else { 540. };
        p.toggle(rect(RIGHT, y, 420., 28.), "A render is running now", c.marked, Act::Btn(Btn::Center(A::Mark)));
        explain(p, RIGHT, y + 31., "Only if Victus did not notice it. A render is a video or 3D export, as in Blender.", MUTED);
    }
    if !c.options.managed() {
        explain(p, LEFT, 544., "Choose Smart control to limit the game in the background, look after renders and set a priority.", BODY);
        return;
    }
    p.toggle(rect(LEFT, 540., 420., 28.), "Lower FPS in the background", c.options.background_limit, Act::Btn(Btn::Center(A::Background)));
    let (msg, tone) = match (c.active, c.background_remaining_secs) {
        _ if c.note == "FPS recovery pending" => ("FPS recovery pending".into(), WARM),
        (Some(BACKGROUND_FPS), _) => ("Background limit active at 30 FPS. Returning to the game restores your session limit.".into(), COOL),
        (_, Some(0)) => ("Checking the game and RTSS before applying the background limit.".into(), BODY),
        (_, Some(left)) => (format!("Background limit in {:02}:{:02} · Return to the game to cancel.", left / 60, left % 60), ACCENT),
        _ => ("After 5 minutes away from the game, 30 FPS until you return. Needs Auto CPU and RTSS.".into(), MUTED),
    };
    let msg: String = msg;
    explain(p, LEFT, 571., &msg, tone);
    p.toggle(rect(RIGHT, 540., 420., 28.), "Keep a render cool and awake", c.options.keep_render_awake, Act::Btn(Btn::Center(A::Work)));
    explain(p, RIGHT, 571., "On AC power: no sleep, and the CPU at 3 GHz or less. A game keeps its own settings. Needs Auto CPU.", MUTED);
    label(p, LEFT, 606., 420., "Priority while playing", 13., TEXT);
    for (i, k) in [Priority::Game, Priority::Both, Priority::Render].into_iter().enumerate() {
        let kind = if k == c.options.priority { Kind::Accent } else { Kind::Normal };
        p.button(rect(LEFT + i as f32 * 142., 633., 136., 28.), k.label(), kind, Act::Btn(Btn::Center(A::Priority(k))));
    }
    let does = match c.options.priority {
        Priority::Game => "No tests of a lower CPU speed while you play.",
        Priority::Both => "Tests a lower CPU speed when play is smooth, to cut heat.",
        Priority::Render => "Like Balance, and caps play at 60 FPS while a render runs.",
    };
    label(p, LEFT, 664., 424., does, 11.5, MUTED);
}
fn device(p: &mut P, c: &Panel) {
    p.card(rect(X0, 136., CW, 523.), "CONTROL AND VERIFICATION");
    let cols = [256., 426., 581., 729., 932.];
    let widths = [159., 143., 139., 192., 184.];
    for (i, k) in ["Resource", "Provider", "Requested", "Observed", "Status"].iter().enumerate() {
        label(p, cols[i], 176., widths[i], *k, 11., MUTED);
    }
    for (i, r) in c.capabilities.iter().take(7).enumerate() {
        let y = 216. + i as f32 * 50.;
        p.fill(rect(256., y - 8., 864., 1.), 0., LINE);
        for (j, s) in [&r.resource, &r.source, &r.requested, &r.observed, &r.state].into_iter().enumerate() {
            label(
                p,
                cols[j],
                y,
                widths[j],
                if s.is_empty() { "—" } else { s.as_str() },
                13.,
                if j == 4 && r.verified { ACCENT } else { BODY },
            );
        }
        if let Some(age) = r.age_ms.filter(|_| !r.observed.is_empty()) {
            label(p, cols[3], y + 18., 180., format!("{:.1} s", age as f64 / 1000.), 10., MUTED);
        }
    }
    p.para(
        rect(256., 573., 842., 65.),
        "CPU limits and measured clocks are separate. RTSS confirms a profile. OMEN reports the visible selection only.",
        13.,
        MUTED,
    );
}
fn analysis(p: &mut P, c: &Panel) {
    let Some(a) = &c.summary else {
        p.card(rect(X0, 136., CW, 235.), "SESSION ANALYSIS");
        p.para(
            rect(256., 193., 839., 83.),
            "Finish a monitored session to see episodes and comparisons. Earlier reports are still available in Session review.",
            14.,
            BODY,
        );
        p.card(rect(X0, 383., CW, 276.), "OBSERVED WORKLOADS");
        jobs(p, c, 432.);
        return;
    };
    let m = &a.impact;
    p.card(rect(X0, 136., CW, 160.), "LAST MONITORED SESSION");
    label(p, 777., 147., 340., &c.label, 12., ACCENT);
    let valid = m.alone.frames + m.competing.frames + m.unknown.frames > 0 || m.play > 0;
    let slow = if valid { format!("{:.2} s", m.total_slow_us as f64 / 1e6) } else { "—".into() };
    data(p, 256., 179., 186., "Play episodes", if valid { m.play.to_string() } else { "—".into() }, TEXT);
    data(p, 449., 179., 197., "Slow frames", slow, WARM);
    data(
        p,
        650.,
        179.,
        204.,
        "Worst frame",
        m.freeze.as_ref().map(|e| format!("{:.1} ms", e.worst_us as f64 / 1000.)).unwrap_or_else(|| "—".into()),
        TEXT,
    );
    data(p, 855., 179., 255., "Usable / excluded polls", format!("{} / {}", m.eligible, m.excluded), TEXT);
    label(
        p,
        256.,
        250.,
        850.,
        if m.partial { "Partial trace" } else { "Hitches within 1.5 seconds count as one episode. Only active play is compared." },
        12.,
        MUTED,
    );
    p.card(rect(X0, 308., CW, 173.), "PLAY CONDITIONS");
    for (i, k) in ["Workload", "Seconds", "FPS", "1% low", "At goal", "Episodes / min", "Slow ms / min"].iter().enumerate() {
        label(p, [256., 443., 546., 630., 726., 819., 969.][i], 342., 145., *k, 11., MUTED);
    }
    for (i, (k, b)) in
        [("Playing alone", &m.alone), ("Competing activity", &m.competing), ("Unknown", &m.unknown)].into_iter().enumerate()
    {
        let y = 370. + i as f32 * 31.;
        label(p, 256., y, 182., k, 13., BODY);
        for (j, val) in [
            format!("{:.1}", b.observed_ms as f64 / 1000.),
            v(b.fps()),
            v(b.low()),
            b.goal_pct().map(|n| format!("{n:.0}%")).unwrap_or_else(|| "—".into()),
            v(b.rate()),
            v(b.slow_per_min()),
        ]
        .into_iter()
        .enumerate()
        {
            label(p, [443., 546., 630., 726., 819., 969.][j], y, 85., val, 13., TEXT);
        }
    }
    p.card(rect(X0, 493., CW, 166.), "LOCAL LEARNING");
    data(p, 256., 530., 202., "Complete / interrupted", format!("{} / {}", a.trials.len(), a.incomplete), TEXT);
    data(p, 471., 530., 213., "Verified CPU changes", a.applied.to_string(), TEXT);
    data(
        p,
        695.,
        530.,
        203.,
        "20 s forecast errors",
        if a.fit.seen > 0 { format!("{:.1} / {:.1} °C", a.fit.mae, a.fit.trend_mae) } else { "—".into() },
        TEXT,
    );
    data(p, 919., 530., 197., "App CPU / private MiB", format!("{}% / {}", v(a.budget_cpu), v(a.private_mb)), TEXT);
    label(
        p,
        256.,
        602.,
        850.,
        if a.fit.trusted() {
            "Forecast passed the error check. Thermal protection stays active."
        } else {
            "Model error is shown before trend error. More evidence is needed."
        },
        12.,
        MUTED,
    );
}
fn jobs(p: &mut P, c: &Panel, y: f32) {
    if c.work_history.is_empty() {
        label(p, 256., y, 843., "No completed workload detected", 13., MUTED);
    }
    for (i, j) in c.work_history.iter().take(2).enumerate() {
        let y = y + i as f32 * 33.;
        label(p, 256., y, 311., j.task.label(), 13., TEXT);
        label(p, 581., y, 184., format!("{} s", j.seconds), 13., BODY);
        label(p, 802., y, 290., format!("CPU   {:.1}%", j.peak_cpu), 13., ACCENT);
    }
}
fn diagnostics(p: &mut P, view: &View) {
    let c = &view.center;
    p.card(rect(X0, 136., CW, 158.), "COMPATIBILITY");
    label(
        p,
        256.,
        177.,
        522.,
        if view.setup_drift {
            "Setup changed"
        } else if c.setup.is_empty() {
            "No setup check yet"
        } else {
            "Last setup check"
        },
        14.,
        if view.setup_drift { WARM } else { TEXT },
    );
    label(p, 256., 209., 530., &c.setup, 13., MUTED);
    if !c.readonly {
        btn(p, 891., 179., 228., "Check compatibility", false, A::Recheck);
    }
    label(p, 256., 249., 853., &view.own_use, 12., BODY);
    p.card(rect(X0, 306., CW, 143.), "OBSERVED WORKLOADS");
    jobs(p, c, 351.);
    p.card(rect(X0, 461., CW, 198.), "LOCAL DIAGNOSTICS");
    if c.readonly {
        label(p, 256., 525., 856., "Read only", 15., MUTED);
        return;
    }
    let info = if c.preview {
        if c.options.private_export_names {
            "Includes executable names, episode offsets, sampled load, decisions and model scores. No paths, window titles or process IDs."
        } else {
            "Includes episode offsets, sampled load, decisions and model scores. No process names, IDs, window titles or paths."
        }
    } else {
        "Preview the last session before saving Victus-Diagnostics.json. The file stays on this computer."
    };
    p.para(rect(256., 500., 854., 52.), info, 13., BODY);
    if c.preview {
        let [e, w, d] = c.export_counts;
        label(p, 256., 550., 852., format!("{e} episodes · {w} samples · {d} decisions"), 12., ACCENT);
    }
    btn(
        p,
        256.,
        590.,
        268.,
        if c.options.private_export_names { "Include executable names" } else { "Hide executable names" },
        false,
        A::Privacy,
    );
    btn(
        p,
        534.,
        590.,
        275.,
        if c.preview { "Save local report" } else { "Preview export" },
        c.preview,
        if c.preview { A::Export } else { A::Preview },
    );
    p.button(rect(819., 590., 300., 36.), "Open data folder", Kind::Normal, Act::Btn(Btn::OpenFolder));
}
