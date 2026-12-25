//! The installer's and uninstaller's window (12.0.0) as drawing commands in a 640 × 400 logical space,
//! plus its clickable areas. Platform-neutral, so it is tested and previewed like the dashboard;
//! the Windows side (feature "setup") only draws it and maps clicks back.

use crate::draw::palette::*;
use crate::draw::{icon, rect, Align, Cmd, Color, Rect, ICON};

pub const WIDTH: f32 = 640.0;
pub const HEIGHT: f32 = 400.0;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Body text: lighter than MUTED, softer than TEXT.
const BODY: Color = Color::hex(0xB8C2CE);
/// Longest line of body text, in characters (fits 372 px at 12.5 px even in wide fonts).
const LINE: usize = 52;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Language,
    Primary,
    Secondary,
    ToggleStartup,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// Ready to install; `installed` is the version already installed, if any.
    Ready { installed: Option<String> },
    /// The program is running: setup offers to close it (as Exit completely does).
    CloseApp { uninstall: bool },
    Working { uninstall: bool },
    Installed,
    ConfirmUninstall,
    /// `reboot`: the uninstaller's own file is removed at the next restart.
    Removed { reboot: bool },
    Failed { uninstall: bool, message: String },
}

pub struct View<'a> {
    pub screen: &'a Screen,
    /// The install folder, as shown to the user.
    pub folder: &'a str,
    /// Start automatically when I sign in.
    pub startup: bool,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
}

pub struct Ui {
    pub cmds: Vec<Cmd>,
    /// Clickable areas, in logical coordinates.
    pub hot: Vec<(Rect, Action)>,
}

pub fn hit(hot: &[(Rect, Action)], x: f32, y: f32) -> Option<Action> {
    hot.iter().find(|(r, _)| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h).map(|&(_, a)| a)
}

/// Whether installing this version would replace a newer one.
pub fn downgrade(s: &Screen) -> bool {
    let parts = |v: &str| v.split('.').map(|n| n.trim().parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    match s {
        Screen::Ready { installed: Some(v) } => parts(v).zip(parts(VERSION)).is_some_and(|(old, new)| old > new),
        _ => false,
    }
}

/// What the primary button says on each screen (also what Enter does).
pub fn primary_label(s: &Screen) -> Option<&'static str> {
    match s {
        Screen::Ready { installed: None } => Some("Install"),
        Screen::Ready { installed: Some(v) } if v == VERSION => Some("Reinstall"),
        Screen::Ready { .. } if downgrade(s) => Some("Install older version"),
        Screen::Ready { installed: Some(_) } => Some("Update"),
        Screen::CloseApp { .. } => Some("Close and continue"),
        Screen::Working { .. } => None,
        Screen::Installed => Some("Open Control Center"),
        Screen::ConfirmUninstall => Some("Uninstall"),
        Screen::Removed { .. } => Some("Close"),
        Screen::Failed { .. } => Some("Try again"),
    }
}

/// The secondary button (also what Esc does); None where there is none.
pub fn secondary_label(s: &Screen) -> Option<&'static str> {
    match s {
        Screen::Ready { .. } | Screen::ConfirmUninstall | Screen::CloseApp { .. } => Some("Cancel"),
        Screen::Installed | Screen::Failed { .. } => Some("Close"),
        Screen::Working { .. } | Screen::Removed { .. } => None,
    }
}

/// Greedy word wrap at `width` characters; a word longer than a line is cut.
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let mut word = word.to_string();
        while word.chars().count() > width {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            let head: String = word.chars().take(width).collect();
            word = word.chars().skip(width).collect();
            lines.push(head);
        }
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Shortens a long path in the middle: "C:\Users\…\Programs\Victus Dashboard".
pub fn ellipsize_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    let chars: Vec<char> = s.chars().collect();
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[n - tail..]);
    out
}

fn text(c: &mut Vec<Cmd>, r: Rect, s: impl Into<String>, size: f32, bold: bool, color: Color, align: Align) {
    c.push(Cmd::Text { r, text: s.into(), size, bold, color, align });
}

/// The scene's icon moved to (x, y) and scaled by k.
fn placed_icon(x: f32, y: f32, k: f32) -> Vec<Cmd> {
    let p = |(px, py): (f32, f32)| (x + px * k, y + py * k);
    icon()
        .into_iter()
        .map(|c| match c {
            Cmd::Fill { r, radius, color } => Cmd::Fill { r: rect(x + r.x * k, y + r.y * k, r.w * k, r.h * k), radius: radius * k, color },
            Cmd::Arc { center, radius, start, sweep, width, color } => {
                Cmd::Arc { center: p(center), radius: radius * k, start, sweep, width: width * k, color }
            }
            Cmd::Line { from, to, width, color, dashed } => Cmd::Line { from: p(from), to: p(to), width: width * k, color, dashed },
            Cmd::Circle { center, radius, color } => Cmd::Circle { center: p(center), radius: radius * k, color },
            other => other,
        })
        .collect()
}

fn title_and_lines(v: &View) -> (String, Vec<String>) {
    let lines = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match v.screen {
        Screen::Ready { installed } => {
            let title = match installed {
                None => "Install Victus Pointer Guard".to_string(),
                Some(i) if i == VERSION => "Reinstall Victus Pointer Guard".to_string(),
                Some(_) if downgrade(v.screen) => "A newer version is installed".to_string(),
                Some(_) => "Update Victus Pointer Guard".to_string(),
            };
            if let Some(i) = installed.as_ref().filter(|_| downgrade(v.screen)) {
                return (
                    title,
                    vec![
                        format!("Version {i} is installed. This setup is {VERSION}."),
                        "Its newer features and fixes would be removed.".into(),
                        "Select Cancel to keep the newer version.".into(),
                    ],
                );
            }
            let mut l = lines(&[
                "The USB mouse sleep guard with CPU profiles, the",
                "adaptive thermal engine and your game library, in",
                "the new Control Center.",
            ]);
            l.push(match installed {
                None => "Installs for all users; needs administrator rights.".to_string(),
                Some(i) if i == VERSION => format!("Version {i} is installed; its files are replaced."),
                Some(i) => format!("Version {i} is installed; it becomes {VERSION}."),
            });
            if installed.is_some() {
                l.push("Your settings, game library and logs stay.".into());
            }
            (title, l)
        }
        Screen::CloseApp { uninstall } => (
            "Close Victus Pointer Guard first".into(),
            lines(&[
                "It is running now. It can be closed for you, the",
                "way Exit completely does: it restores the CPU",
                "settings of a game session first and lets the",
                "mouse guard finish.",
                if *uninstall { "Then it is removed." } else { "Then the new version is installed." },
            ]),
        ),
        Screen::Working { uninstall: false } => (
            "Installing…".into(),
            lines(&["Copying the files, adding the shortcuts and the", "sign-in task, and registering with Windows."]),
        ),
        Screen::Working { uninstall: true } => ("Removing…".into(), lines(&["Removing the program, its shortcuts and its", "sign-in task."])),
        Screen::Installed => {
            let mut l = lines(&["Open it from Start (Victus Pointer Guard) or from", "the notification area."]);
            if v.startup {
                l.push("It starts by itself each time you sign in.".into());
            }
            l.push(String::new());
            l.extend(lines(&["Use Test 20 sec before turning the display off", "for longer periods."]));
            ("Victus Pointer Guard is installed".into(), l)
        }
        Screen::ConfirmUninstall => (
            "Uninstall Victus Pointer Guard?".into(),
            lines(&[
                "The app, its Start menu shortcuts and automatic",
                "startup are removed. Your settings and logs stay.",
                "",
                "If you used CPU profiles, select Default / Work",
                "first: CPU settings are not reset automatically.",
            ]),
        ),
        Screen::Removed { reboot } => {
            let mut l = lines(&["It was uninstalled successfully."]);
            if *reboot {
                l.extend(lines(&["Windows removes the last uninstaller file at the", "next restart. Restart before reinstalling."]));
            }
            ("Victus Pointer Guard was removed".into(), l)
        }
        Screen::Failed { uninstall, message } => {
            let title = if *uninstall { "Uninstall could not finish" } else { "Setup could not finish" };
            let mut l = Vec::new();
            for part in message.split('\n') {
                l.extend(wrap(part, LINE));
            }
            if l.len() > 6 {
                l.truncate(6);
                l[5].push('…');
            }
            (title.into(), l)
        }
    }
}

struct Button<'a> {
    r: Rect,
    label: &'a str,
    action: Action,
    fill: Color,
    ink: Color,
}

fn button(c: &mut Vec<Cmd>, hot: &mut Vec<(Rect, Action)>, v: &View, b: Button) {
    let Button { r, label, action, fill, ink } = b;
    c.push(Cmd::Fill { r, radius: 10.0, color: fill });
    if v.pressed == Some(action) {
        c.push(Cmd::Fill { r, radius: 10.0, color: Color(0, 0, 0, 60) });
    } else if v.hover == Some(action) {
        c.push(Cmd::Fill { r, radius: 10.0, color: Color(255, 255, 255, 28) });
    }
    text(c, r, label, 13.0, action == Action::Primary, ink, Align::Center);
    hot.push((r, action));
}

pub fn build(v: &View) -> Ui {
    let mut c = vec![Cmd::Fill { r: rect(0.0, 0.0, WIDTH, HEIGHT), radius: 0.0, color: BG }];
    let mut hot = Vec::new();

    // Brand panel.
    c.push(Cmd::Fill { r: rect(0.0, 0.0, 212.0, HEIGHT), radius: 0.0, color: CARD });
    c.extend(placed_icon(28.0, 34.0, 72.0 / ICON));
    text(&mut c, rect(32.0, 120.0, 170.0, 32.0), "VICTUS", 24.0, true, TEXT, Align::Left);
    text(&mut c, rect(33.0, 152.0, 170.0, 16.0), "CONTROL CENTER", 11.0, false, MUTED, Align::Left);
    text(&mut c, rect(33.0, 170.0, 170.0, 16.0), format!("VERSION {VERSION}"), 10.0, false, MUTED, Align::Left);
    for (i, s) in ["USB mouse sleep guard", "CPU profiles", "Adaptive thermal engine"].iter().enumerate() {
        let y = 306.0 + i as f32 * 20.0;
        c.push(Cmd::Circle { center: (37.0, y + 8.0), radius: 2.5, color: ACCENT });
        text(&mut c, rect(46.0, y, 160.0, 16.0), *s, 10.5, false, MUTED, Align::Left);
    }

    // Title and text.
    let (title, lines) = title_and_lines(v);
    text(&mut c, rect(244.0, 34.0, 372.0, 32.0), title, 20.0, true, TEXT, Align::Left);
    for (i, l) in lines.iter().enumerate() {
        text(&mut c, rect(244.0, 82.0 + i as f32 * 20.0, 372.0, 18.0), l.as_str(), 12.5, false, BODY, Align::Left);
    }

    // Install folder and the sign-in option, before installing.
    if let Screen::Ready { .. } = v.screen {
        text(&mut c, rect(244.0, 196.0, 372.0, 14.0), "INSTALL FOLDER", 10.0, false, MUTED, Align::Left);
        c.push(Cmd::Fill { r: rect(244.0, 214.0, 372.0, 32.0), radius: 8.0, color: CARD });
        text(&mut c, rect(256.0, 214.0, 348.0, 32.0), ellipsize_middle(v.folder, 54), 11.5, false, TEXT, Align::Left);
        let row = rect(244.0, 260.0, 372.0, 34.0);
        if v.hover == Some(Action::ToggleStartup) {
            c.push(Cmd::Fill { r: row, radius: 8.0, color: Color(255, 255, 255, 10) });
        }
        let (track, knob_x, knob) = if v.startup { (ACCENT, 273.0, TEXT) } else { (TRACK, 255.0, MUTED) };
        c.push(Cmd::Fill { r: rect(244.0, 266.0, 40.0, 22.0), radius: 11.0, color: track });
        c.push(Cmd::Circle { center: (knob_x, 277.0), radius: 8.0, color: knob });
        text(&mut c, rect(296.0, 260.0, 316.0, 34.0), "Start automatically when I sign in", 12.5, false, TEXT, Align::Left);
        hot.push((row, Action::ToggleStartup));
    }

    // Buttons: the primary on the right, the secondary to its left.
    let destructive = matches!(v.screen, Screen::ConfirmUninstall) || downgrade(v.screen);
    let primary = rect(456.0, 340.0, 160.0, 36.0);
    if let Some(label) = primary_label(v.screen) {
        let fill = if destructive { HOT } else { ACCENT };
        button(&mut c, &mut hot, v, Button { r: primary, label, action: Action::Primary, fill, ink: BG });
    }
    if let Some(label) = secondary_label(v.screen) {
        let r = rect(332.0, 340.0, 112.0, 36.0);
        button(&mut c, &mut hot, v, Button { r, label, action: Action::Secondary, fill: TRACK, ink: TEXT });
    }
    Ui { cmds: c, hot }
}

/// The language control lives in the brand panel and never overlaps a
/// destructive action. The button always names the other available language.
pub fn localized(v:&View, arabic:bool) -> Ui {
    let mut frame=build(v);
    if !matches!(v.screen,Screen::Working{..}) {
        button(&mut frame.cmds,&mut frame.hot,v,Button {
            r:rect(32.,225.,140.,35.),label:if arabic {"English"} else {"العربية"},
            action:Action::Language,fill:TRACK,ink:ACCENT
        });
    }
    if arabic {
        crate::arabic::localize(&mut frame.cmds,WIDTH,&[]);
        for (r,_) in &mut frame.hot {crate::arabic::mirror(r,WIDTH);}
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(c: &[Cmd]) -> Vec<String> {
        c.iter().filter_map(|x| if let Cmd::Text { text, .. } = x { Some(text.clone()) } else { None }).collect()
    }

    const FOLDER: &str = r"C:\Program Files\Victus Pointer Guard";

    fn view(screen: &Screen) -> View<'_> {
        View { screen, folder: FOLDER, startup: true, hover: None, pressed: None }
    }

    fn all_screens() -> Vec<Screen> {
        vec![
            Screen::Ready { installed: None },
            Screen::Ready { installed: Some(VERSION.into()) },
            Screen::Ready { installed: Some("11.11.3".into()) },
            Screen::Ready { installed: Some("99.0.0".into()) },
            Screen::CloseApp { uninstall: false },
            Screen::CloseApp { uninstall: true },
            Screen::Working { uninstall: false },
            Screen::Working { uninstall: true },
            Screen::Installed,
            Screen::ConfirmUninstall,
            Screen::Removed { reboot: false },
            Screen::Removed { reboot: true },
            Screen::Failed { uninstall: false, message: "x ".repeat(400) },
        ]
    }

    #[test]
    fn wrap_and_ellipsis() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert!(wrap("", 10).is_empty());
        assert_eq!(ellipsize_middle("short", 10), "short");
        let e = ellipsize_middle(&"a".repeat(100), 58);
        assert_eq!(e.chars().count(), 58);
        assert!(e.contains('…'));
    }

    #[test]
    fn buttons_and_actions_per_screen() {
        let ready = Screen::Ready { installed: None };
        let ui = build(&view(&ready));
        let t = texts(&ui.cmds);
        for want in ["Install Victus Pointer Guard", "Install", "Cancel", "INSTALL FOLDER", FOLDER, "Start automatically when I sign in"] {
            assert!(t.iter().any(|x| x == want), "missing {want:?}");
        }
        assert_eq!(hit(&ui.hot, 540.0, 358.0), Some(Action::Primary));
        assert_eq!(hit(&ui.hot, 400.0, 358.0), Some(Action::Secondary));
        assert_eq!(hit(&ui.hot, 260.0, 277.0), Some(Action::ToggleStartup));
        assert_eq!(hit(&ui.hot, 100.0, 100.0), None);
        // No buttons while working; one on the last uninstall screen.
        assert!(build(&view(&Screen::Working { uninstall: false })).hot.is_empty());
        assert_eq!(build(&view(&Screen::Removed { reboot: true })).hot.len(), 1);
        // A long folder: the path is shortened in the middle, never cut at the end.
        let long = r"D:\Programs and Tools\Installed for everyone\Program Files\Victus Pointer Guard";
        let shown = texts(&build(&View { folder: long, ..view(&ready) }).cmds).into_iter().find(|x| x.contains('…')).unwrap();
        assert!(shown.starts_with(r"D:\Programs") && shown.ends_with(r"\Victus Pointer Guard"), "{shown}");
        assert_eq!(primary_label(&Screen::Ready { installed: Some(VERSION.into()) }), Some("Reinstall"));
        assert_eq!(primary_label(&Screen::Ready { installed: Some("11.11.3".into()) }), Some("Update"));
        assert_eq!(primary_label(&Screen::CloseApp { uninstall: false }), Some("Close and continue"));
        assert_eq!(primary_label(&Screen::Ready { installed: Some("99.0.0".into()) }), Some("Install older version"));
        for (v, older) in [("99.0.0", true), (VERSION, false), ("9.99.9", false), ("unknown", false)] {
            assert_eq!(downgrade(&Screen::Ready { installed: Some(v.into()) }), older, "{v}");
        }
    }

    #[test]
    fn texts_fit_their_lines_and_the_canvas() {
        for s in all_screens() {
            for startup in [false, true] {
                let ui = build(&View { screen: &s, folder: &"X".repeat(200), startup, hover: Some(Action::Primary), pressed: None });
                for c in &ui.cmds {
                    if let Cmd::Text { r, text, size, .. } = c {
                        assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= WIDTH && r.y + r.h <= HEIGHT, "{c:?}");
                        // 0.56 em: a wide font's average glyph (the PNG preview measures real ones).
                        assert!(text.chars().count() as f32 * size * 0.56 <= r.w + 1.0, "{text:?} may not fit {}", r.w);
                    }
                }
                // Body text stays above the buttons.
                let lowest = ui.cmds.iter().filter_map(|c| match c {
                    Cmd::Text { r, size, .. } if *size == 12.5 && r.x == 244.0 => Some(r.y + r.h),
                    _ => None,
                });
                assert!(lowest.fold(0.0f32, f32::max) <= 330.0, "{s:?}");
            }
        }
    }

    #[test]
    fn hover_and_press_are_drawn() {
        let s = Screen::Ready { installed: None };
        let base = build(&view(&s)).cmds.len();
        let hovered = build(&View { hover: Some(Action::Primary), ..view(&s) }).cmds.len();
        let pressed = build(&View { pressed: Some(Action::Primary), ..view(&s) }).cmds.len();
        assert_eq!((hovered, pressed), (base + 1, base + 1));
        let uninstall = build(&view(&Screen::ConfirmUninstall));
        assert!(uninstall.cmds.iter().any(|c| matches!(c, Cmd::Fill { color, .. } if *color == HOT)), "destructive button is red");
    }
}
