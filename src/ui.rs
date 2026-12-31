//! The Control Center window as drawing commands in a 1160 × 720 logical space, plus its
//! clickable areas. Platform-neutral: tested and previewed on any system; Windows only draws
//! the commands, places one text box (the game name) and maps the mouse back.
//!
//! The five sections and their tabs share a single route table in ui/navigation.rs.

use crate::draw::palette::*;
use crate::draw::{cut, icon, rect, Align, Cmd, Color, Rect, GAUGE_MAX, GAUGE_MIN, GAUGE_START, GAUGE_SWEEP, ICON};
use crate::forms::{Field, ProfileForm, PRESETS};
use crate::policy::cpu_topology::CoreTypes;
use crate::policy::health::{Health, Mark};
use crate::policy::setup_check::{row, Baseline, Fact, Status};

mod center;
mod library;
mod navigation;
pub use library::VISIBLE_GAMES;
mod artwork;
use navigation::{header, sidebar};
pub use navigation::{next_tab, section_shortcut};
pub const WIDTH: f32 = 1160.0;
pub const HEIGHT: f32 = 720.0;

const SIDE: Color = Color::hex(0x0A0D18);
const CONTROL: Color = Color::hex(0x1A2138);
const CONTROL_HOVER: Color = Color::hex(0x263154);
const LINE: Color = Color::hex(0x2B3558);
const BODY: Color = Color::hex(0xC4CEE4);
const INK: Color = Color::hex(0x061222);

/// Left edge and width of the page area.
const X0: f32 = 236.0;
const CW: f32 = 904.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    Center,
    Guard,
    Games,
    Profile,
    Tuning,
    Omen,
    Review,
    Health,
    Cpu,
    Sensors,
    System,
    Events,
}

pub const PAGES: [Page; 13] = [
    Page::Overview,
    Page::Center,
    Page::Guard,
    Page::Games,
    Page::Profile,
    Page::Tuning,
    Page::Omen,
    Page::Review,
    Page::Health,
    Page::Cpu,
    Page::Sensors,
    Page::System,
    Page::Events,
];

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Center => "Activity",
            Page::Guard => "Sleep guard",
            Page::Games => "Library",
            Page::Profile => "Game profile",
            Page::Tuning => "Game tuning",
            Page::Omen => "OMEN Gaming Hub",
            Page::Review => "Session review",
            Page::Health => "Health",
            Page::Cpu => "CPU power",
            Page::Sensors => "Sensors",
            Page::System => "System",
            Page::Events => "Events",
        }
    }
}

/// Buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Btn {
    Center(crate::policy::center::Action),
    Language,
    Exit,
    RefreshDevices,
    AuthorizeGuard,
    Test,
    DisplayOff,
    /// The time before the screen goes off by itself: longer, or shorter.
    RestTime(bool),
    Wake,
    BrowseGame,
    RemoveGame,
    ResetGames,
    AddGame,
    EditGame,
    SaveGlobal,
    LoadGlobal,
    LoadGame,
    SaveGame,
    ClearGame,
    FarCryPreset,
    Suggest,
    Preset(u8),
    ThermalRefresh,
    ChooseHwinfo,
    TestHwinfo,
    CheckOmen,
    TestOmen,
    RescanTools,
    CheckSensors,
    CheckSetup,
    SaveSetup,
    ReloadEvents,
    OpenFolder,
}

/// Check boxes (drawn as switches).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tog {
    KeepAwake,
    WhatsApp,
    WakeShortcut,
    ScreenRest,
    AutoSleep,
    AutoCpu,
    Omen,
    OmenTap,
    OmenAuto,
    OmenGame,
    Afterburner,
    Rtss,
    EndHidden,
    QuietStart,
    Notifications,
    Adaptive,
}

/// Drop-down lists: the settings fields and the game selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Drop {
    Tuning(crate::policy::tuning::Key),
    Field(Field),
    Game,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum List {
    Devices = 0,
    Games = 1,
    Events = 2,
}

/// What a click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    Nav(Page),
    Btn(Btn),
    Toggle(Tog),
    Open(Drop),
    Pick(Drop, usize),
    Row(List, usize),
    /// A click outside an open drop-down list: closes it.
    Dismiss,
    /// A click on something that does nothing (the open list's frame).
    Inert,
}

/// How a status word is colored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Good,
    Busy,
    Warn,
    Bad,
}

fn tone_color(t: Tone) -> Color {
    match t {
        Tone::Neutral => MUTED,
        Tone::Good => COOL,
        Tone::Busy => ACCENT,
        Tone::Warn => WARM,
        Tone::Bad => HOT,
    }
}

/// Live readings for the Overview page (only collected while the window is open).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveView {
    /// Unix seconds of the latest refresh.
    pub now: i64,
    /// (time, CPU °C, throttling) over the last five minutes.
    pub points: Vec<(i64, f64, bool)>,
    /// 20-second average and latest reading.
    pub avg: Option<f64>,
    pub temp: Option<f64>,
    pub watts: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_load: Option<f64>,
    pub gpu_detail: String,
    pub fps: Option<f64>,
    pub fps_note: String,
    /// Where the readings come from ("HWiNFO", "Windows sensor"), or "" without data.
    pub source: String,
    /// Why there is no data, when there is none.
    pub note: String,
    /// The adaptive target in force or configured, °C.
    pub target: Option<i32>,
    pub cap: String,
    pub cap_note: String,
}

/// One fact on the System page: what it is, what it is now, and how it compares with your
/// saved setup (12.1.0).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupRow {
    pub label: String,
    pub value: String,
    /// "As saved", "Changed", "Not saved", "Info" or "Unknown".
    pub status: String,
    pub tone: Tone,
    /// The value is why it could not be read.
    pub dim: bool,
}

/// The System page's rows for the facts a check read.
pub fn setup_rows(facts: &[Fact], b: &Baseline) -> Vec<SetupRow> {
    facts
        .iter()
        .map(|f| {
            let (value, word, st) = row(f, b);
            let tone = match st {
                Status::Same => Tone::Good,
                Status::Changed(_) => Tone::Warn,
                _ => Tone::Neutral,
            };
            SetupRow { label: f.label.to_string(), value, status: word.to_string(), tone, dim: matches!(st, Status::Unknown(_)) }
        })
        .collect()
}

/// Everything the window shows, prepared by the program.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub center: crate::policy::center::Panel,
    pub version: String,
    // Sleep guard
    pub guard_word: String,
    pub guard_tone: Tone,
    pub guard_state: String,
    pub guard_active: bool,
    pub devices: Vec<String>,
    pub keep_awake: bool,
    pub whatsapp_fast: bool,
    pub wake_shortcut: bool,
    pub screen_rest: bool,
    pub rest_minutes: u32,
    pub auto_sleep: bool,
    pub standby_ready: bool,
    pub control_mode: crate::policy::center::Mode,
    pub profile_game: Option<String>,
    pub profile_dirty: bool,
    pub hotkeys_ok: bool,
    // Games and Auto
    pub auto_cpu: bool,
    pub omen_games: bool,
    /// The games chosen for OMEN switching, or None for every listed game.
    pub omen_only: Option<String>,
    /// OMEN switches for the game selected in Game tuning.
    pub omen_this: bool,
    pub omen_tap: bool,
    /// Performance only while the game needs it, and the reason for the present mode.
    pub omen_auto: bool,
    pub omen_why: String,
    pub omen_note: String,
    pub omen_last: String,
    pub omen_warning: bool,
    pub omen_sync: bool,
    pub omen_busy: bool,
    pub omen_game: String,
    pub auto_message: String,
    pub sensor_status: String,
    /// "rdr2.exe · 3.4 GHz" while a game session runs.
    pub session: String,
    /// (name, its own cap or "") sorted.
    pub games: Vec<(String, String)>,
    /// Game name to the executable whose icon it shows.
    pub game_icons: std::collections::BTreeMap<String, String>,
    pub game_count: String,
    pub selected_game: Option<usize>,
    /// What the selected game uses ("Its own profile: ..." / "The global profile").
    pub selected_note: String,
    /// The selected game's last session report: a heading and two lines (12.1.0).
    pub selected_report: [String; 3],
    // Profile editor
    pub form: ProfileForm,
    pub types: CoreTypes,
    pub profile_status: String,
    pub preview: String,
    // CPU power
    /// What is applied, in a few words: a profile's name or the cap of a game session.
    pub cpu_title: String,
    pub thermal_text: String,
    pub preset: Option<usize>,
    pub processor: String,
    // Sensors
    pub hwinfo_path: String,
    pub hwinfo_note: String,
    pub hwinfo_start: usize,
    pub tool_status: [String; 3],
    pub tool_note: String,
    /// Why a tool switched on in Sensors stays off for the game running now (its Companion policy).
    pub tool_off: [String; 3],
    pub afterburner_games: bool,
    pub rtss_games: bool,
    pub end_hidden_tools: bool,
    pub quiet_start: bool,
    pub check_note: String,
    pub calibration: String,
    // System (12.1.0)
    /// The setup check's facts, in order; empty before the first check.
    pub setup_rows: Vec<SetupRow>,
    /// When it was saved and checked, and what changed.
    pub setup_note: String,
    /// Whether a setup is saved (until it is, saving is the main button).
    pub setup_saved: bool,
    /// A change you were told about is still there (a dot by System in the navigation).
    pub setup_drift: bool,
    /// The program's own CPU and memory use, and how it was measured.
    pub own_use: String,
    pub own_note: String,
    // Health (12.2.0)
    pub health: Health,
    pub tuning: crate::policy::tuning::Preferences,
    pub tune_status: String,
    pub suggest: crate::policy::suggest::Verdict,
    /// What NVIDIA App sets for the selected game. None until it was read.
    pub nvidia: Option<crate::policy::nvidia::Nvidia>,
    pub fc5_backup: bool,
    pub review: crate::policy::tuning::Review,
    // Overview and events
    pub live: LiveView,
    pub events: Vec<String>,
}

/// The window's interaction state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ui {
    pub arabic: bool,
    pub page: Option<Page>,
    pub open: Option<Drop>,
    /// First visible option of the open list.
    pub drop_scroll: usize,
    pub hover: Option<Act>,
    pub pressed: Option<Act>,
    /// First visible row of each list.
    pub scroll: [usize; 3],
}

impl Ui {
    pub fn page(&self) -> Page {
        self.page.unwrap_or(Page::Overview)
    }
}

/// A scrollable area: its rectangle, what it lists, how many rows exist and fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scroller {
    pub r: Rect,
    pub list: Option<List>,
    pub rows: usize,
    pub visible: usize,
}

pub struct Frame {
    pub cmds: Vec<Cmd>,
    /// Clickable areas; the last one containing a point is the one hit.
    pub hits: Vec<(Rect, Act)>,
    /// Where the game-name text box goes (Games page only).
    pub input: Option<Rect>,
    /// Lists that scroll with the mouse wheel (`list` None: the open drop-down list).
    pub scrollers: Vec<Scroller>,
}

impl Frame {
    pub fn hit(&self, x: f32, y: f32) -> Option<Act> {
        self.hits.iter().rev().find(|(r, _)| contains(r, x, y)).map(|&(_, a)| a)
    }
    pub fn scroller(&self, x: f32, y: f32) -> Option<Scroller> {
        self.scrollers.iter().rev().find(|s| contains(&s.r, x, y)).copied()
    }
}

pub fn contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

/// The options a drop-down list offers.
pub fn drop_options(v: &View, d: Drop) -> Vec<String> {
    match d {
        Drop::Tuning(k) => k.items(),
        Drop::Field(f) => f.options(),
        Drop::Game => v.games.iter().map(|g| g.0.clone()).collect(),
    }
}

fn drop_value(v: &View, d: Drop) -> (String, bool) {
    let opts = drop_options(v, d);
    let i = match d {
        Drop::Field(Field::HwinfoStart) => Some(v.hwinfo_start),
        Drop::Field(f) => Some(v.form.get(f)),
        Drop::Game => v.selected_game,
        Drop::Tuning(k) => Some(v.tuning.index(k)),
    };
    match i.and_then(|i| opts.get(i)) {
        Some(s) => (s.clone(), true),
        None if d == Drop::Game && opts.is_empty() => ("No games listed".into(), false),
        None => ("Select a game".into(), false),
    }
}

const ROW: f32 = 30.0;
const DROP_ROW: f32 = 30.0;
const DROP_MAX: usize = 10;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Accent,
    Danger,
}

struct P<'a> {
    c: Vec<Cmd>,
    hits: Vec<(Rect, Act)>,
    scrollers: Vec<Scroller>,
    anchors: Vec<(Drop, Rect)>,
    input: Option<Rect>,
    ui: &'a Ui,
}

impl P<'_> {
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.c.push(Cmd::Fill { r, radius, color });
    }
    fn stroke(&mut self, r: Rect, radius: f32, color: Color) {
        self.c.push(Cmd::Stroke { r, radius, width: 1.0, color });
    }
    fn text(&mut self, r: Rect, s: impl Into<String>, size: f32, bold: bool, color: Color, align: Align) {
        self.c.push(Cmd::Text { r, text: s.into(), size, bold, color, align });
    }
    fn para(&mut self, r: Rect, s: impl Into<String>, size: f32, color: Color) {
        self.c.push(Cmd::Para { r, text: s.into(), size, bold: false, color });
    }
    /// Filled HUD panel with an optional outline.
    fn plate(&mut self, r: Rect, k: f32, color: Color, edge: Option<Color>) {
        self.c.push(Cmd::Polygon { points: cut(r, k), color });
        if let Some(color) = edge {
            let mut points = cut(rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), k);
            points.push(points[0]);
            self.c.push(Cmd::Polyline { points, width: 1.0, color });
        }
    }
    /// Neon light around a panel: two soft outlines, brightest at the edge.
    fn glow(&mut self, r: Rect, k: f32, color: Color) {
        for (width, alpha) in [(6.0, 22), (3.0, 48)] {
            let mut points = cut(r, k);
            points.push(points[0]);
            self.c.push(Cmd::Polyline { points, width, color: color.alpha(alpha) });
        }
    }
    fn hit(&mut self, r: Rect, a: Act) {
        self.hits.push((r, a));
    }
    fn hovered(&self, a: Act) -> bool {
        self.ui.hover == Some(a)
    }
    fn pressed(&self, a: Act) -> bool {
        self.ui.pressed == Some(a) && self.ui.hover == Some(a)
    }

    fn card(&mut self, r: Rect, title: &str) {
        self.plate(r, 14.0, CARD, Some(LINE));
        // Lit edges on the two cut corners.
        let (right, bottom) = (r.x + r.w, r.y + r.h);
        self.c.push(Cmd::Polyline {
            points: vec![(right - 44.0, r.y + 0.5), (right - 14.0, r.y + 0.5), (right - 0.5, r.y + 14.0), (right - 0.5, r.y + 30.0)],
            width: 2.0,
            color: ACCENT.alpha(190),
        });
        self.c.push(Cmd::Polyline {
            points: vec![(r.x + 0.5, bottom - 30.0), (r.x + 0.5, bottom - 14.0), (r.x + 14.0, bottom - 0.5), (r.x + 44.0, bottom - 0.5)],
            width: 2.0,
            color: NEON.alpha(170),
        });
        if !title.is_empty() {
            self.fill(rect(r.x + 10.0, r.y + 16.0, 3.0, 14.0), 0.0, NEON);
            self.text(rect(r.x + 20.0, r.y + 14.0, r.w - 40.0, 18.0), title, 11.5, true, BODY, Align::Left);
        }
    }

    fn button(&mut self, r: Rect, label: &str, kind: Kind, a: Act) {
        let (hover, down) = (self.hovered(a), self.pressed(a));
        let (fill, text, edge) = match kind {
            Kind::Accent => (
                if down {
                    ACCENT.alpha(200)
                } else if hover {
                    Color::hex(0x99E8FF)
                } else {
                    ACCENT
                },
                INK,
                None,
            ),
            Kind::Danger => {
                (if hover { HOT.alpha(34) } else { SIDE }, if hover { HOT } else { BODY }, Some(if hover { HOT } else { LINE }))
            }
            Kind::Normal => (
                if down {
                    CONTROL
                } else if hover {
                    CONTROL_HOVER
                } else {
                    CONTROL
                },
                TEXT,
                Some(if hover { ACCENT } else { LINE }),
            ),
        };
        if kind == Kind::Accent || hover {
            self.glow(r, 9.0, if kind == Kind::Danger { HOT } else { ACCENT });
        }
        self.plate(r, 9.0, fill, edge);
        self.text(rect(r.x + 8.0, r.y, r.w - 16.0, r.h), label, 12.5, kind != Kind::Normal, text, Align::Center);
        self.hit(r, a);
    }

    /// A check box drawn as a switch, with its label; the whole row is clickable.
    fn toggle(&mut self, r: Rect, label: &str, on: bool, a: Act) {
        if self.hovered(a) {
            self.fill(rect(r.x - 8.0, r.y - 2.0, r.w + 16.0, r.h + 4.0), 8.0, CONTROL.alpha(160));
        }
        let (w, h) = (40.0, 22.0);
        let sw = rect(r.x, r.y + (r.h - h) / 2.0, w, h);
        if on {
            self.glow(sw, 6.0, ACCENT);
        }
        self.plate(sw, 6.0, if on { ACCENT.alpha(60) } else { BG }, Some(if on { ACCENT } else { TRACK }));
        let kx = if on { sw.x + w - 21.0 } else { sw.x + 4.0 };
        self.plate(rect(kx, sw.y + 4.0, 17.0, h - 8.0), 4.0, if on { ACCENT } else { MUTED }, None);
        self.text(rect(r.x + w + 14.0, r.y, r.w - w - 14.0, r.h), label, 13.0, false, TEXT, Align::Left);
        self.hit(r, a);
    }

    /// A drop-down list: label above, current value in the box, a chevron at the right.
    fn dropdown(&mut self, r: Rect, label: &str, value: (String, bool), d: Drop) {
        let a = Act::Open(d);
        if !label.is_empty() {
            self.text(rect(r.x, r.y - 22.0, r.w, 18.0), label, 11.0, false, MUTED, Align::Left);
        }
        if d == Drop::Game && !value.1 && value.0 == "No games listed" {
            self.fill(r, 9., BG);
            self.text(rect(r.x + 14., r.y, r.w - 28., r.h), value.0, 12.5, false, MUTED, Align::Left);
            return;
        }
        let open = self.ui.open == Some(d);
        self.plate(
            r,
            9.0,
            if self.hovered(a) || open { CONTROL_HOVER } else { CONTROL },
            Some(if open { ACCENT } else { LINE }),
        );
        self.text(rect(r.x + 14.0, r.y, r.w - 44.0, r.h), value.0, 12.5, false, if value.1 { TEXT } else { MUTED }, Align::Left);
        let (cx, cy) = (r.x + r.w - 20.0, r.y + r.h / 2.0);
        let pts = if open {
            vec![(cx - 5.0, cy + 3.0), (cx + 5.0, cy + 3.0), (cx, cy - 3.0)]
        } else {
            vec![(cx - 5.0, cy - 3.0), (cx + 5.0, cy - 3.0), (cx, cy + 3.0)]
        };
        self.c.push(Cmd::Polygon { points: pts, color: MUTED });
        self.hit(r, a);
        self.anchors.push((d, r));
    }

    /// A list with one selectable row; `tags` are drawn at the right of each row.
    fn list(&mut self, r: Rect, rows: &[(String, String)], sel: Option<usize>, id: List, empty: &str, small: bool) {
        self.plate(r, 10.0, BG, Some(LINE));
        let row_h = if small { 22.0 } else { ROW };
        let visible = ((r.h - 8.0) / row_h).floor().max(1.0) as usize;
        let first = self.ui.scroll[id as usize].min(rows.len().saturating_sub(visible));
        self.scrollers.push(Scroller { r, list: Some(id), rows: rows.len(), visible });
        if rows.is_empty() {
            self.text(rect(r.x + 14.0, r.y + 4.0, r.w - 28.0, row_h), empty, 12.0, false, MUTED, Align::Left);
        }
        for (k, (label, tag)) in rows.iter().enumerate().skip(first).take(visible) {
            let y = r.y + 4.0 + (k - first) as f32 * row_h;
            let rr = rect(r.x + 4.0, y, r.w - 8.0 - if rows.len() > visible { 8.0 } else { 0.0 }, row_h);
            let a = Act::Row(id, k);
            if sel == Some(k) {
                self.fill(rr, 7.0, ACCENT.alpha(44));
            } else if self.hovered(a) && id != List::Events {
                self.fill(rr, 7.0, CONTROL);
            }
            let size = if small { 11.0 } else { 12.5 };
            let tag_w = if tag.is_empty() { 0.0 } else { (tag.chars().count() as f32 * 7.2 + 16.0).min(160.0) };
            let color = if small { BODY } else { TEXT };
            self.text(rect(rr.x + 10.0, y, rr.w - 20.0 - tag_w, row_h), label.clone(), size, false, color, Align::Left);
            if !tag.is_empty() {
                let t = rect(rr.x + rr.w - tag_w - 6.0, y + 5.0, tag_w, row_h - 10.0);
                self.fill(t, (row_h - 10.0) / 2.0, CAP.alpha(40));
                self.text(t, tag.clone(), 10.5, false, CAP, Align::Center);
            }
            if id != List::Events {
                self.hit(rr, a);
            }
        }
        if rows.len() > visible {
            // Scroll position.
            let track = rect(r.x + r.w - 9.0, r.y + 6.0, 4.0, r.h - 12.0);
            self.fill(track, 2.0, TRACK);
            let h = (track.h * visible as f32 / rows.len() as f32).max(18.0);
            let y = track.y + (track.h - h) * first as f32 / (rows.len() - visible) as f32;
            self.fill(rect(track.x, y, 4.0, h), 2.0, MUTED);
        }
    }

    /// The open drop-down list, over everything else.
    fn overlay(&mut self, v: &View) {
        let Some(d) = self.ui.open else { return };
        let Some(&(_, anchor)) = self.anchors.iter().find(|(x, _)| *x == d) else { return };
        let opts = drop_options(v, d);
        self.hit(rect(0.0, 0.0, WIDTH, HEIGHT), Act::Dismiss);
        if opts.is_empty() {
            return;
        }
        let visible = opts.len().min(DROP_MAX);
        let h = visible as f32 * DROP_ROW + 8.0;
        let below = anchor.y + anchor.h + 4.0;
        let y = if below + h <= HEIGHT - 8.0 { below } else { (anchor.y - 4.0 - h).max(8.0) };
        let r = rect(anchor.x, y, anchor.w.max(180.0), h);
        self.fill(rect(r.x + 2.0, r.y + 4.0, r.w, r.h), 10.0, Color(0, 0, 0, 110));
        self.plate(r, 10.0, CONTROL, Some(ACCENT));
        self.hit(r, Act::Inert);
        self.scrollers.push(Scroller { r, list: None, rows: opts.len(), visible });
        let first = self.ui.drop_scroll.min(opts.len() - visible);
        let current = match d {
            Drop::Field(Field::HwinfoStart) => Some(v.hwinfo_start),
            Drop::Field(f) => Some(v.form.get(f)),
            Drop::Game => v.selected_game,
            Drop::Tuning(k) => Some(v.tuning.index(k)),
        };
        for (k, label) in opts.iter().enumerate().skip(first).take(visible) {
            let rr = rect(
                r.x + 4.0,
                r.y + 4.0 + (k - first) as f32 * DROP_ROW,
                r.w - 8.0 - if opts.len() > visible { 8.0 } else { 0.0 },
                DROP_ROW,
            );
            let a = Act::Pick(d, k);
            if self.hovered(a) {
                self.fill(rr, 7.0, CONTROL_HOVER);
            }
            let chosen = current == Some(k);
            if chosen {
                self.c.push(Cmd::Circle { center: (rr.x + 12.0, rr.y + DROP_ROW / 2.0), radius: 3.0, color: ACCENT });
            }
            self.text(
                rect(rr.x + 24.0, rr.y, rr.w - 30.0, DROP_ROW),
                label.clone(),
                12.5,
                chosen,
                if chosen { ACCENT } else { TEXT },
                Align::Left,
            );
            self.hit(rr, a);
        }
        if opts.len() > visible {
            let track = rect(r.x + r.w - 9.0, r.y + 6.0, 4.0, r.h - 12.0);
            self.fill(track, 2.0, TRACK);
            let hh = (track.h * visible as f32 / opts.len() as f32).max(18.0);
            let yy = track.y + (track.h - hh) * first as f32 / (opts.len() - visible) as f32;
            self.fill(rect(track.x, yy, 4.0, hh), 2.0, MUTED);
        }
    }
}

/// Draws `cmds` laid out in an `size` × `size` space at (x, y), `px` wide.
fn place(cmds: Vec<Cmd>, x: f32, y: f32, px: f32, size: f32) -> Vec<Cmd> {
    let s = px / size;
    let pt = |(a, b): (f32, f32)| (x + a * s, y + b * s);
    let rr = |r: Rect| rect(x + r.x * s, y + r.y * s, r.w * s, r.h * s);
    cmds.into_iter()
        .map(|c| match c {
            Cmd::Fill { r, radius, color } => Cmd::Fill { r: rr(r), radius: radius * s, color },
            Cmd::Line { from, to, width, color, dashed } => Cmd::Line { from: pt(from), to: pt(to), width: width * s, color, dashed },
            Cmd::Arc { center, radius, start, sweep, width, color } => {
                Cmd::Arc { center: pt(center), radius: radius * s, start, sweep, width: width * s, color }
            }
            Cmd::Circle { center, radius, color } => Cmd::Circle { center: pt(center), radius: radius * s, color },
            other => other,
        })
        .collect()
}

/// A small line drawing for each page in the navigation.
fn glyph(c: &mut Vec<Cmd>, page: Page, x: f32, y: f32, color: Color) {
    let line = |c: &mut Vec<Cmd>, a: (f32, f32), b: (f32, f32)| {
        c.push(Cmd::Line { from: (x + a.0, y + a.1), to: (x + b.0, y + b.1), width: 1.8, color, dashed: false })
    };
    let stroke = |c: &mut Vec<Cmd>, r: Rect, radius: f32| {
        c.push(Cmd::Stroke { r: rect(x + r.x, y + r.y, r.w, r.h), radius, width: 1.8, color })
    };
    match page {
        Page::Center => {
            let pts = [(0., 10.), (4., 10.), (7., 2.), (12., 17.), (15., 9.), (19., 9.)];
            for pair in pts.windows(2) {
                line(c, pair[0], pair[1]);
            }
        }
        Page::Overview => {
            for (dx, dy) in [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)] {
                stroke(c, rect(dx + 1.0, dy + 1.0, 7.0, 7.0), 2.0);
            }
        }
        Page::Guard => {
            stroke(c, rect(4.0, 0.0, 12.0, 18.0), 6.0);
            line(c, (10.0, 3.0), (10.0, 7.0));
        }
        Page::Games => {
            stroke(c, rect(0.0, 4.0, 20.0, 12.0), 6.0);
            line(c, (5.0, 10.0), (9.0, 10.0));
            line(c, (7.0, 8.0), (7.0, 12.0));
            c.push(Cmd::Circle { center: (x + 14.5, y + 10.0), radius: 1.6, color });
        }
        Page::Profile => {
            for (k, kx) in [(0.0, 6.0), (6.0, 13.0), (12.0, 8.0)] {
                line(c, (0.0, 3.0 + k), (20.0, 3.0 + k));
                c.push(Cmd::Circle { center: (x + kx, y + 3.0 + k), radius: 2.6, color });
            }
        }
        Page::Tuning => {
            let pts = [(1., 16.), (7., 9.), (11., 13.), (19., 3.)];
            for pair in pts.windows(2) {
                line(c, pair[0], pair[1]);
            }
            line(c, (13., 3.), (19., 3.));
            line(c, (19., 3.), (19., 9.));
        }
        Page::Omen => {
            for pts in [[(1., 8.), (6., 3.), (11., 8.)], [(9., 12.), (14., 17.), (19., 12.)]] {
                line(c, pts[0], pts[1]);
                line(c, pts[1], pts[2]);
            }
            line(c, (6., 3.), (6., 16.));
            line(c, (14., 4.), (14., 17.));
        }
        Page::Review => {
            stroke(c, rect(1., 1., 18., 18.), 3.);
            for (i, h) in [6., 11., 8.].into_iter().enumerate() {
                let dx = 5. + i as f32 * 5.;
                line(c, (dx, 15.), (dx, 15. - h));
            }
        }
        Page::Cpu => {
            stroke(c, rect(4.0, 4.0, 12.0, 12.0), 2.0);
            for k in [7.0, 13.0] {
                line(c, (k, 0.0), (k, 3.0));
                line(c, (k, 17.0), (k, 20.0));
                line(c, (0.0, k), (3.0, k));
                line(c, (17.0, k), (20.0, k));
            }
        }
        Page::Sensors => {
            line(c, (10.0, 1.0), (10.0, 12.0));
            stroke(c, rect(7.0, 0.0, 6.0, 14.0), 3.0);
            c.push(Cmd::Circle { center: (x + 10.0, y + 15.5), radius: 4.0, color });
        }
        Page::Health => {
            let pts = [(0.0, 10.0), (5.0, 10.0), (8.0, 3.0), (12.0, 17.0), (15.0, 10.0), (20.0, 10.0)];
            for w in pts.windows(2) {
                line(c, w[0], w[1]);
            }
        }
        Page::System => {
            stroke(c, rect(0.0, 1.0, 20.0, 13.0), 2.5);
            line(c, (10.0, 14.0), (10.0, 18.0));
            line(c, (5.0, 18.5), (15.0, 18.5));
            line(c, (6.0, 7.5), (9.0, 10.5));
            line(c, (9.0, 10.5), (14.5, 4.5));
        }
        Page::Events => {
            for k in [2.0, 9.0, 16.0] {
                c.push(Cmd::Circle { center: (x + 2.0, y + k), radius: 1.6, color });
                line(c, (7.0, k), (20.0, k));
            }
        }
    }
}

pub fn build(v: &View, ui: &Ui) -> Frame {
    let mut p = P {
        c: vec![Cmd::Fill { r: rect(0.0, 0.0, WIDTH, HEIGHT), radius: 0.0, color: BG }],
        hits: Vec::new(),
        scrollers: Vec::new(),
        anchors: Vec::new(),
        input: None,
        ui,
    };
    for i in 0..24 {
        let x = 236.0 + i as f32 * 40.0;
        p.c.push(Cmd::Line { from: (x, 0.0), to: (x, HEIGHT), width: 1.0, color: LINE.alpha(38), dashed: false });
    }
    for i in 0..18 {
        let y = i as f32 * 40.0 + 20.0;
        p.c.push(Cmd::Line { from: (216.0, y), to: (WIDTH, y), width: 1.0, color: LINE.alpha(38), dashed: false });
    }
    sidebar(&mut p, v);
    header(&mut p, v);
    match ui.page() {
        Page::Overview => library::overview(&mut p, v),
        Page::Center => center::draw(&mut p, v),
        Page::Guard => guard(&mut p, v),
        Page::Games => library::games(&mut p, v),
        Page::Profile => profile(&mut p, v),
        Page::Tuning => tuning(&mut p, v),
        Page::Omen => omen_page(&mut p, v),
        Page::Review => review_page(&mut p, v),
        Page::Health => health(&mut p, v),
        Page::Cpu => cpu(&mut p, v),
        Page::Sensors => sensors(&mut p, v),
        Page::System => system(&mut p, v),
        Page::Events => events(&mut p, v),
    }
    p.overlay(v);
    if ui.arabic {
        use crate::arabic::{localize, mirror};
        let logs = if ui.page() == Page::Events { v.events.as_slice() } else { &[] };
        localize(&mut p.c, WIDTH, logs);
        for (r, _) in &mut p.hits {
            mirror(r, WIDTH)
        }
        for scroll in &mut p.scrollers {
            mirror(&mut scroll.r, WIDTH)
        }
        if let Some(r) = &mut p.input {
            mirror(r, WIDTH)
        }
    }
    Frame { cmds: p.c, hits: p.hits, input: p.input, scrollers: p.scrollers }
}

fn zone(temp: f64, target: f64) -> Color {
    if temp < target - 2.0 {
        COOL
    } else if temp <= target + 2.0 {
        ACCENT
    } else if temp <= target + 6.0 {
        WARM
    } else {
        HOT
    }
}

fn gauge_fraction(temp: f64) -> f32 {
    ((temp - GAUGE_MIN) / (GAUGE_MAX - GAUGE_MIN)).clamp(0.0, 1.0) as f32
}

fn metric(v: Option<f64>, f: impl Fn(f64) -> String) -> (String, Color) {
    match v {
        Some(x) if x.is_finite() => (f(x), TEXT),
        _ => ("--".into(), MUTED),
    }
}

fn live(p: &mut P, v: &View) {
    let l = &v.live;
    let card = rect(X0, 296.0, CW, 404.0);
    p.card(card, "LIVE READINGS");
    if l.source.is_empty() {
        p.button(rect(card.x + CW - 158., card.y + 8., 135., 30.), "Sensors", Kind::Normal, Act::Nav(Page::Sensors));
    }
    let (dot, label) = if l.source.is_empty() { (WARM, l.note.as_str()) } else { (COOL, l.source.as_str()) };
    p.c.push(Cmd::Circle { center: (card.x + 160.0, card.y + 23.0), radius: 4.0, color: dot });
    p.text(
        rect(card.x + 172.0, card.y + 13.0, if l.source.is_empty() { CW - 341. } else { CW - 192. }, 20.0),
        label,
        11.0,
        false,
        BODY,
        Align::Left,
    );

    // Gauge: the 20-second average the engine regulates.
    let target = l.target.map(|t| t as f64).unwrap_or(85.0);
    let center = (card.x + 150.0, card.y + 150.0);
    let radius = 88.0;
    p.c.push(Cmd::Circle { center, radius: 76.0, color: BG });
    p.c.push(Cmd::Arc { center, radius: 76.0, start: GAUGE_START, sweep: GAUGE_SWEEP, width: 1.5, color: LINE });
    let lit = l.avg.map_or(-1.0, gauge_fraction);
    for i in 0..=40 {
        let f = i as f32 / 40.0;
        let a = (GAUGE_START + GAUGE_SWEEP * f).to_radians();
        let at = |r: f32| (center.0 + r * a.cos(), center.1 + r * a.sin());
        let color = if f <= lit { zone(GAUGE_MIN + (GAUGE_MAX - GAUGE_MIN) * f as f64, target) } else { TRACK };
        let outer = if i % 10 == 0 { 101.0 } else { 97.0 };
        if f <= lit {
            p.c.push(Cmd::Line { from: at(84.0), to: at(outer), width: 8.0, color: color.alpha(38), dashed: false });
        }
        p.c.push(Cmd::Line { from: at(84.0), to: at(outer), width: 3.6, color, dashed: false });
    }
    match l.avg {
        Some(a) => {
            p.text(rect(center.0 - 100.0, center.1 - 34.0, 200.0, 48.0), format!("{a:.0} °C"), 38.0, true, zone(a, target), Align::Center);
            p.text(rect(center.0 - 110.0, center.1 + 16.0, 220.0, 16.0), "CPU · 20-second average", 11.0, false, MUTED, Align::Center);
            if let Some(t) = l.temp {
                p.text(
                    rect(center.0 - 110.0, center.1 + 34.0, 220.0, 16.0),
                    format!("now {t:.0} °C"),
                    11.0,
                    false,
                    MUTED,
                    Align::Center,
                );
            }
        }
        None => {
            p.text(rect(center.0 - 100.0, center.1 - 34.0, 200.0, 48.0), "--", 40.0, true, MUTED, Align::Center);
            p.text(rect(center.0 - 110.0, center.1 + 16.0, 220.0, 16.0), "CPU · no reading", 11.0, false, MUTED, Align::Center);
        }
    }
    if let Some(t) = l.target {
        let a = (GAUGE_START + GAUGE_SWEEP * gauge_fraction(t as f64)).to_radians();
        let at = |r: f32| (center.0 + r * a.cos(), center.1 + r * a.sin());
        p.c.push(Cmd::Line { from: at(radius - 14.0), to: at(radius + 18.0), width: 3.0, color: TEXT, dashed: false });
        p.text(rect(card.x + 20.0, card.y + 232.0, 260.0, 16.0), format!("target {t} °C"), 11.0, false, MUTED, Align::Center);
    }

    // Tiles.
    let tiles: [(&str, (String, Color), String); 4] = [
        ("CPU PACKAGE POWER", metric(l.watts, |w| format!("{w:.1} W")), String::new()),
        (
            "GPU",
            match (l.gpu, l.gpu_load) {
                (Some(g), Some(u)) if g.is_finite() && u.is_finite() => (format!("{g:.0} °C  ·  {u:.0}%"), TEXT),
                (_, Some(u)) if u.is_finite() => (format!("{u:.0}% load"), TEXT),
                _ => metric(l.gpu, |g| format!("{g:.0} °C")),
            },
            l.gpu_detail.clone(),
        ),
        ("GAME FPS", metric(l.fps, |f| format!("{f:.0}")), l.fps_note.clone()),
        ("FREQUENCY CAP (AC)", (l.cap.clone(), if l.cap == "--" { MUTED } else { TEXT }), l.cap_note.clone()),
    ];
    for (k, (label, (value, vc), detail)) in tiles.into_iter().enumerate() {
        let (tw, th) = (283.0, 84.0);
        let x = card.x + 306.0 + (k % 2) as f32 * (tw + 14.0);
        let y = card.y + 44.0 + (k / 2) as f32 * (th + 14.0);
        let tint = [ACCENT, CAP, COOL, NEON][k];
        p.plate(rect(x, y, tw, th), 12.0, BG, Some(tint.alpha(70)));
        p.fill(rect(x, y, 3.0, th - 12.0), 0.0, tint);
        for i in 0..3 {
            let dx = x + tw - 44.0 + i as f32 * 8.0;
            p.c.push(Cmd::Line { from: (dx, y + 18.0), to: (dx + 5.0, y + 11.0), width: 2.0, color: tint.alpha(255 - i * 75), dashed: false });
        }
        p.text(rect(x + 16.0, y + 6.0, tw - 32.0, 19.0), label, 11.0, true, BODY, Align::Left);
        p.text(rect(x + 16.0, y + 25.0, tw - 32.0, 31.0), value, 21.0, true, if vc == TEXT { tint } else { vc }, Align::Left);
        p.text(rect(x + 16.0, y + 58.0, tw - 32.0, 16.0), detail, 10.5, false, MUTED, Align::Left);
    }

    // Chart: the last five minutes.
    let plot = rect(card.x + 56.0, card.y + 272.0, CW - 80.0, 96.0);
    let (lo, hi) = (50.0, 100.0);
    let cy = |t: f64| plot.y + plot.h * (1.0 - ((t.clamp(lo, hi) - lo) / (hi - lo)) as f32);
    let cx = |t: i64| plot.x + plot.w * ((t - (l.now - 300)) as f32 / 300.0).clamp(0.0, 1.0);
    for g in [60.0, 70.0, 80.0, 90.0] {
        let y = cy(g);
        p.c.push(Cmd::Line { from: (plot.x, y), to: (plot.x + plot.w, y), width: 1.0, color: GRID, dashed: false });
        p.text(rect(card.x + 16.0, y - 8.0, 32.0, 16.0), format!("{g:.0}"), 10.0, false, MUTED, Align::Right);
    }
    p.text(rect(plot.x, plot.y + plot.h + 4.0, 80.0, 20.0), "−5 min", 10.0, false, MUTED, Align::Left);
    p.text(rect(plot.x + plot.w - 80.0, plot.y + plot.h + 4.0, 80.0, 20.0), "now", 10.0, false, MUTED, Align::Right);
    if let Some(t) = l.target {
        let y = cy(t as f64);
        p.c.push(Cmd::Line { from: (plot.x, y), to: (plot.x + plot.w, y), width: 1.5, color: WARM.alpha(200), dashed: true });
    }
    let mut seg: Vec<(f32, f32)> = Vec::new();
    let mut prev: Option<i64> = None;
    let flush = |p: &mut P, seg: &mut Vec<(f32, f32)>| {
        if seg.len() >= 2 {
            let mut area = vec![(seg[0].0, plot.y + plot.h)];
            area.extend(seg.iter().copied());
            area.push((seg[seg.len() - 1].0, plot.y + plot.h));
            p.c.push(Cmd::Polygon { points: area, color: ACCENT.alpha(40) });
            p.c.push(Cmd::Polyline { points: seg.clone(), width: 7.0, color: ACCENT.alpha(45) });
            p.c.push(Cmd::Polyline { points: std::mem::take(seg), width: 2.0, color: ACCENT });
        }
        seg.clear();
    };
    for &(t, temp, _) in &l.points {
        if prev.is_some_and(|q| t - q > 12) {
            flush(p, &mut seg);
        }
        seg.push((cx(t), cy(temp)));
        prev = Some(t);
    }
    flush(p, &mut seg);
    for &(t, _, thr) in &l.points {
        if thr {
            p.fill(rect(cx(t) - 1.5, plot.y + plot.h - 8.0, 3.0, 8.0), 0.0, HOT);
        }
    }
    if l.points.is_empty() {
        let r = rect(plot.x + plot.w / 2.0 - 210.0, plot.y + plot.h / 2.0 - 16.0, 420.0, 32.0);
        p.fill(r, 10.0, CARD);
        p.text(r, "Readings appear here while this window is in view", 12.0, false, MUTED, Align::Center);
    }
}

fn guard(p: &mut P, v: &View) {
    let c = rect(X0, 84.0, 444.0, 316.0);
    p.card(c, "USB MOUSE INTERFACES");
    p.text(
        rect(c.x + 20.0, c.y + 36.0, c.w - 40.0, 18.0),
        "Detected automatically · no selection needed",
        11.0,
        false,
        MUTED,
        Align::Left,
    );
    let rows: Vec<(String, String)> = v.devices.iter().map(|d| (d.clone(), String::new())).collect();
    p.list(rect(c.x + 20.0, c.y + 62.0, c.w - 40.0, 170.0), &rows, None, List::Devices, "No external USB mouse detected", false);
    p.button(rect(c.x + 20.0, c.y + 252.0, 160.0, 38.0), "Refresh devices", Kind::Normal, Act::Btn(Btn::RefreshDevices));
    let (t, tc) = if v.hotkeys_ok {
        ("Ctrl+Alt+F9 toggle · Ctrl+Alt+F12 restore", MUTED)
    } else {
        ("Ctrl+Alt+F9 / F12 in use by another program; tried again before each guard.", WARM)
    };
    p.para(rect(c.x + 194.0, c.y + 250.0, c.w - 214.0, 42.0), t, 11.0, tc);

    let c = rect(X0 + 460.0, 84.0, 444.0, 316.0);
    p.card(c, "PROTECTION");
    p.toggle(
        rect(c.x + 20.0, c.y + 44.0, c.w - 40.0, 32.0),
        "Keep PC awake while display is off",
        v.keep_awake,
        Act::Toggle(Tog::KeepAwake),
    );
    p.para(
        rect(c.x + 74.0, c.y + 78.0, c.w - 94.0, 34.0),
        "Windows does not sleep or ask for sign-in while the guard has the screen off; your work goes on.",
        11.5,
        MUTED,
    );
    p.toggle(
        rect(c.x + 20.0, c.y + 120.0, c.w - 40.0, 32.0),
        "Wake only with Ctrl+Alt+F9 or F12",
        v.wake_shortcut,
        Act::Toggle(Tog::WakeShortcut),
    );
    p.para(
        rect(c.x + 74.0, c.y + 154.0, c.w - 94.0, 34.0),
        "Keys and the touchpad do nothing while the screen is off. If Windows lights it for a moment, it stays black.",
        11.5,
        MUTED,
    );
    p.toggle(
        rect(c.x + 20.0, c.y + 196.0, c.w - 40.0, 32.0),
        "Protect Windows Sleep automatically",
        v.auto_sleep,
        Act::Toggle(Tog::AutoSleep),
    );
    p.para(
        rect(c.x + 74.0, c.y + 230.0, c.w - 94.0, 48.0),
        "Experimental. When Windows goes to sleep, external USB mice are switched off so they cannot wake it, and restored after.",
        11.5,
        MUTED,
    );

    if v.auto_sleep {
        if !v.standby_ready && v.control_mode != crate::policy::center::Mode::Safe {
            p.text(rect(c.x + 20., c.y + 276., 197., 30.), "Sleep guard not ready", 11.5, true, WARM, Align::Left);
            p.button(rect(c.x + 222., c.y + 274., 202., 32.), "Authorize this session", Kind::Normal, Act::Btn(Btn::AuthorizeGuard));
        } else {
            let (label, tint) =
                if v.standby_ready { ("Sleep helper ready", COOL) } else { ("Automatic protection paused in Safe mode", WARM) };
            p.text(rect(c.x + 74., c.y + 279., c.w - 86., 24.), label, 11.5, true, tint, Align::Left);
        }
    }
    let c = rect(X0, 416.0, CW, 132.0);
    p.card(c, "ACTIONS");
    p.button(rect(c.x + 20.0, c.y + 42.0, 200.0, 44.0), "Test 20 sec", Kind::Normal, Act::Btn(Btn::Test));
    p.button(rect(c.x + 232.0, c.y + 42.0, 220.0, 44.0), "Turn display off", Kind::Normal, Act::Btn(Btn::DisplayOff));
    p.button(rect(c.x + 464.0, c.y + 42.0, 200.0, 44.0), "Wake / restore", Kind::Accent, Act::Btn(Btn::Wake));
    p.text(
        rect(c.x + 20.0, c.y + 96.0, c.w - 40.0, 22.0),
        "Use Windows Sleep as usual; wake using the power button.",
        11.5,
        false,
        MUTED,
        Align::Left,
    );

    let c = rect(X0, 564.0, 444.0, 136.0);
    p.card(c, "STATUS");
    p.para(rect(c.x + 20.0, c.y + 38.0, c.w - 40.0, 90.0), v.guard_state.clone(), 12.5, TEXT);

    let c = rect(X0 + 460.0, 564.0, 444.0, 136.0);
    p.card(c, "WHEN YOU ARE AWAY");
    p.toggle(rect(c.x + 20.0, c.y + 34.0, c.w - 40.0, 28.0), "Turn the screen off by itself", v.screen_rest, Act::Toggle(Tog::ScreenRest));
    p.para(
        rect(c.x + 74.0, c.y + 62.0, c.w - 94.0, 34.0),
        "Your work goes on. Only touching the mouse, touchpad or keyboard wakes it, not the charger or a device.",
        11.5,
        MUTED,
    );
    p.text(rect(c.x + 74.0, c.y + 101.0, 196.0, 28.0), format!("After {} min without touch", v.rest_minutes), 12.5, true, TEXT, Align::Left);
    p.button(rect(c.x + 280.0, c.y + 100.0, 68.0, 28.0), "Shorter", Kind::Normal, Act::Btn(Btn::RestTime(false)));
    p.button(rect(c.x + 356.0, c.y + 100.0, 68.0, 28.0), "Longer", Kind::Normal, Act::Btn(Btn::RestTime(true)));
}

fn field(p: &mut P, v: &View, f: Field, x: f32, y: f32, w: f32) {
    let d = Drop::Field(f);
    p.dropdown(rect(x, y, w, 38.0), f.label(&v.types), drop_value(v, d), d);
}

fn profile(p: &mut P, v: &View) {
    let c = rect(X0, 84.0, CW, 112.0);
    let editing = match &v.profile_game {
        Some(name) => format!("Editing profile  ·  {name}"),
        None => "Global profile".to_owned(),
    };
    p.card(c, "");
    p.text(rect(c.x + 20., c.y + 10., 376., 21.), editing, 12.5, true, ACCENT, Align::Left);
    if v.profile_dirty {
        p.text(rect(c.x + 410., c.y + 10., 150., 21.), "Unsaved changes", 12., true, WARM, Align::Right);
    }
    p.text(rect(c.x + 20.0, c.y + 38.0, 540.0, 24.0), v.profile_status.clone(), 13.5, true, TEXT, Align::Left);
    p.para(rect(c.x + 20.0, c.y + 66.0, 540.0, 40.0), v.preview.clone(), 11.5, MUTED);
    p.dropdown(rect(c.x + 580.0, c.y + 52.0, c.w - 600.0, 38.0), "Selected game", drop_value(v, Drop::Game), Drop::Game);

    let c = rect(X0, 212.0, 444.0, 340.0);
    p.card(c, "PROFILE");
    let (x1, x2, w) = (c.x + 20.0, c.x + 232.0, 192.0);
    field(p, v, Field::Cap, x1, c.y + 62.0, w);
    field(p, v, Field::Boost, x2, c.y + 62.0, w);
    field(p, v, Field::Epp, x1, c.y + 136.0, w);
    field(p, v, Field::Restore, x2, c.y + 136.0, w);
    field(p, v, Field::Delay, x1, c.y + 210.0, w);
    if v.control_mode == crate::policy::center::Mode::Managed {
        p.para(
            rect(x2, c.y + 202., w, 64.),
            "Smart control restores the previous settings regardless of the saved choice.",
            11.5,
            WARM,
        );
    }
    p.toggle(
        rect(c.x + 20.0, c.y + 276.0, c.w - 40.0, 32.0),
        if v.quiet_start { "Notifications paused by Quiet start" } else { "Windows notifications" },
        v.form.notifications,
        Act::Toggle(Tog::Notifications),
    );

    let c = rect(X0 + 460.0, 212.0, 444.0, 340.0);
    p.card(c, "ADAPTIVE THERMAL ENGINE");
    let (x1, x2) = (c.x + 20.0, c.x + 232.0);
    p.toggle(rect(c.x + 20.0, c.y + 40.0, c.w - 40.0, 32.0), "Adaptive (opt-in)", v.form.adaptive, Act::Toggle(Tog::Adaptive));
    field(p, v, Field::Target, x1, c.y + 110.0, w);
    field(p, v, Field::Floor, x2, c.y + 110.0, w);
    field(p, v, Field::Assist, x1, c.y + 184.0, w);
    field(p, v, Field::Class1Cap, x2, c.y + 184.0, w);
    field(p, v, Field::Class1Epp, x1, c.y + 258.0, w);
    p.para(
        rect(x2, c.y + 244.0, w, 70.0),
        "Tracks a 3-minute average. Heat spikes and throttling can lower the cap. Set FPS goals in Game tuning.",
        10.5,
        MUTED,
    );

    let c = rect(X0, 568.0, CW, 132.0);
    p.card(c, "SAVE");
    p.button(
        rect(c.x + 20.0, c.y + 40.0, 200.0, 36.0),
        "Save global profile",
        if v.profile_game.is_none() { Kind::Accent } else { Kind::Normal },
        Act::Btn(Btn::SaveGlobal),
    );
    p.button(rect(c.x + 230.0, c.y + 40.0, 150.0, 36.0), "Load global", Kind::Normal, Act::Btn(Btn::LoadGlobal));
    p.text(
        rect(c.x + 396.0, c.y + 40.0, c.w - 416.0, 36.0),
        "Global: used by every game without its own profile",
        11.0,
        false,
        MUTED,
        Align::Left,
    );
    if v.selected_game.is_none() {
        p.button(rect(c.x + 20., c.y + 84., 200., 36.), "Manage games", Kind::Normal, Act::Nav(Page::Games));
        return;
    }
    p.button(rect(c.x + 20.0, c.y + 84.0, 200.0, 36.0), "Load selected game", Kind::Normal, Act::Btn(Btn::LoadGame));
    p.button(
        rect(c.x + 230.0, c.y + 84.0, 220.0, 36.0),
        "Save for selected game",
        if v.profile_game.is_some() { Kind::Accent } else { Kind::Normal },
        Act::Btn(Btn::SaveGame),
    );
    p.button(rect(c.x + 460.0, c.y + 84.0, 200.0, 36.0), "Clear game override", Kind::Normal, Act::Btn(Btn::ClearGame));
}

fn cpu(p: &mut P, v: &View) {
    let c = rect(X0, 84.0, CW, 268.0);
    p.card(c, "MANUAL CPU PROFILES");
    p.text(rect(c.x + 300.0, c.y + 14.0, c.w - 320.0, 18.0), "Balanced plan · plugged in only", 11.0, false, MUTED, Align::Right);
    let subs = ["no frequency cap", "4.2 GHz cap", "4.0 GHz cap", "3.8 GHz cap", "3.5 GHz cap"];
    let names = ["Default / Work", "Gaming", "Balanced", "Cool", "Quiet"];
    for k in 0..5 {
        let r = rect(c.x + 20.0 + k as f32 * 175.0, c.y + 46.0, 163.0, 72.0);
        let a = Act::Btn(Btn::Preset(k as u8));
        let sel = v.preset == Some(k);
        let hover = p.hovered(a);
        if sel || hover {
            p.glow(r, 12.0, ACCENT);
        }
        let fill = if sel {
            Color::hex(0x0C2A3C)
        } else if hover {
            CONTROL_HOVER
        } else {
            CONTROL
        };
        p.plate(r, 12.0, fill, Some(if sel { ACCENT } else { LINE }));
        p.text(rect(r.x + 14.0, r.y + 14.0, r.w - 28.0, 22.0), names[k], 14.0, true, TEXT, Align::Left);
        p.text(rect(r.x + 14.0, r.y + 40.0, r.w - 28.0, 18.0), subs[k], 11.0, false, if sel { ACCENT } else { MUTED }, Align::Left);
        p.hit(r, a);
    }
    p.para(rect(c.x + 20.0, c.y + 136.0, c.w - 180.0, 44.0), v.thermal_text.clone(), 12.5, TEXT);
    p.button(rect(c.x + c.w - 140.0, c.y + 136.0, 120.0, 36.0), "Refresh", Kind::Normal, Act::Btn(Btn::ThermalRefresh));
    p.para(
        rect(c.x + 20.0, c.y + 196.0, c.w - 40.0, 56.0),
        "Frequency policy, not a temperature ceiling. No changes to fans, BIOS or security. Choosing a profile here turns Auto off.",
        11.5,
        MUTED,
    );
    let c = rect(X0, 368.0, CW, 105.0);
    p.card(c, "PROCESSOR");
    p.para(rect(c.x + 20.0, c.y + 40.0, c.w - 40.0, 54.0), v.processor.clone(), 12.5, BODY);
    // A manual preset disables Auto. Surface the other two scopes next to it.
    let active = v.control_mode != crate::policy::center::Mode::Safe && v.auto_cpu;
    for (i, (title, value, note, link, act)) in [
        (
            "AUTOMATIC PROFILES",
            if active { "Auto on" } else { "Auto off" },
            "Game profiles take effect when a listed game starts. A manual preset switches them off.",
            "Manage games",
            Act::Nav(Page::Games),
        ),
        (
            "CONTROL MODE",
            v.control_mode.label(),
            "Check the control mode before changing workload priority or background frame limits.",
            "Activity",
            Act::Btn(Btn::Center(crate::policy::center::Action::Overview)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let panel = rect(X0 + 460. * i as f32, 489., 444., 211.);
        p.card(panel, title);
        p.text(rect(panel.x + 20., 529., 404., 32.), value, 19., true, if i == 0 { ACCENT } else { CAP }, Align::Left);
        p.para(rect(panel.x + 20., 571., 404., 55.), note, 13., BODY);
        p.button(rect(panel.x + 20., 642., 200., 38.), link, Kind::Normal, act);
    }
}

fn tool_tag(p: &mut P, x: f32, y: f32, label: &str) {
    let color = match label {
        "Managed" => COOL,
        "Ready" | "Already open" => ACCENT,
        "Not found" | "Start failed" | "Start manually" | "Retry pending" | "Stopped" | "Still open" => WARM,
        _ => MUTED,
    };
    p.plate(rect(x, y, 100.0, 24.0), 7.0, color.alpha(26), Some(color.alpha(120)));
    p.text(rect(x + 3.0, y, 94.0, 24.0), label, 11.0, true, color, Align::Center);
}

fn sensors(p: &mut P, v: &View) {
    use crate::policy::game_tools::Tool;
    let c = rect(X0, 84.0, CW, 302.0);
    let x = c.x + 20.0;
    p.card(c, "GAME TOOLS");
    p.text(rect(x + 146.0, c.y + 10.0, 580.0, 26.0), v.tool_note.clone(), 12.0, true, ACCENT, Align::Right);
    p.button(rect(x + 746.0, c.y + 9.0, 118.0, 28.0), "Rescan tools", Kind::Normal, Act::Btn(Btn::RescanTools));
    p.text(rect(x, c.y + 48.0, 94.0, 26.0), "HWiNFO", 14.0, true, TEXT, Align::Left);
    tool_tag(p, x + 94.0, c.y + 49.0, &v.tool_status[Tool::Hwinfo.i()]);
    let path = if v.hwinfo_path.is_empty() { v.hwinfo_note.clone() } else { v.hwinfo_path.clone() };
    p.text(rect(x, c.y + 77.0, 346.0, 22.0), path, 11.5, false, BODY, Align::Left);
    p.button(rect(x + 356.0, c.y + 61.0, 143.0, 36.0), "Choose HWiNFO", Kind::Normal, Act::Btn(Btn::ChooseHwinfo));
    p.button(rect(x + 511.0, c.y + 61.0, 103.0, 36.0), "Test start", Kind::Normal, Act::Btn(Btn::TestHwinfo));
    let d = Drop::Field(Field::HwinfoStart);
    p.dropdown(rect(x + 636.0, c.y + 61.0, 228.0, 36.0), "Start HWiNFO", drop_value(v, d), d);
    p.fill(rect(x, c.y + 113.0, 864.0, 1.0), 0.0, LINE);
    for (offset, title, enabled, act, tool, help) in [
        (
            0.0,
            "MSI Afterburner",
            v.afterburner_games,
            Tog::Afterburner,
            Tool::Afterburner,
            "Starts in the tray with your games. Keeps your GPU settings.",
        ),
        (446.0, "RivaTuner (RTSS)", v.rtss_games, Tog::Rtss, Tool::Rtss, "FPS, frame times and limits in Game tuning."),
    ] {
        let left = x + offset;
        p.toggle(rect(left, c.y + 126.0, 284.0, 30.0), title, enabled, Act::Toggle(act));
        tool_tag(p, left + 318.0, c.y + 129.0, &v.tool_status[tool.i()]);
        let off = v.tool_off[tool.i()].as_str();
        let (text, color) = if !enabled && v.tool_status[tool.i()] == "Already open" {
            ("Off. Still open because Victus did not start it; close it yourself.", WARM)
        } else if !enabled {
            ("Manual start. Victus leaves this tool to you.", BODY)
        } else if !off.is_empty() {
            (off, WARM)
        } else {
            (help, BODY)
        };
        p.text(rect(left, c.y + 159.0, 418.0, 20.0), text, 11.5, false, color, Align::Left);
    }
    p.fill(rect(x, c.y + 194.0, 864.0, 1.0), 0.0, LINE);
    p.toggle(rect(x, c.y + 201., 330., 32.), "Quiet start", v.quiet_start, Act::Toggle(Tog::QuietStart));
    p.para(
        rect(x + 350., c.y + 199., 514., 40.),
        if v.quiet_start {
            "Background tools, no routine alerts. Use the Victus tray menu to show a tool. Approve sleep protection in Sleep guard."
        } else {
            "Automatic launches may show windows or permission prompts. Right-click the Victus tray icon to show a tool."
        },
        11.5,
        BODY,
    );
    p.toggle(rect(x, c.y + 242.0, 330.0, 32.0), "Force-close hidden MSI and RTSS", v.end_hidden_tools, Act::Toggle(Tog::EndHidden));
    p.para(
        rect(x + 350.0, c.y + 241.0, 514.0, 45.0),
        "If a managed tool stays in the tray for 4 seconds after a close request, this can end it. Unsaved changes may be lost. HWiNFO is never forced to quit.",
        11.5,
        MUTED,
    );

    let c = rect(X0, 402.0, 444.0, 162.0);
    p.card(c, "CHECK SENSORS");
    p.para(
        rect(c.x + 20.0, c.y + 38.0, c.w - 40.0, 54.0),
        "Check HWiNFO, Windows sensors and CPU settings. The read-only report is saved as sensor-check.txt.",
        11.5,
        BODY,
    );
    p.button(rect(c.x + 20.0, c.y + 103.0, 162.0, 38.0), "Check sensors", Kind::Accent, Act::Btn(Btn::CheckSensors));
    p.para(rect(c.x + 200.0, c.y + 95.0, c.w - 220.0, 57.0), v.check_note.clone(), 11.0, MUTED);

    let c = rect(X0 + 460.0, 402.0, 444.0, 162.0);
    p.card(c, "WINDOWS SENSOR CALIBRATION");
    p.para(rect(c.x + 20.0, c.y + 38.0, c.w - 40.0, 110.0), v.calibration.clone(), 11.5, BODY);

    let c = rect(X0, 580.0, CW, 120.0);
    p.card(c, "ADAPTIVE ENGINE STATUS");
    p.para(rect(c.x + 20.0, c.y + 38.0, c.w - 40.0, 72.0), v.sensor_status.clone(), 12.5, TEXT);
}

fn mark_color(m: Mark) -> Color {
    match m {
        Mark::Neutral => TEXT,
        Mark::Good => COOL,
        Mark::Watch => WARM,
        Mark::Look => HOT,
    }
}

/// A Health card: heading, label/value rows from `y`, and the note below them.
fn health_card(p: &mut P, c: Rect, title: &str, card: &crate::policy::health::Card, y: f32) -> f32 {
    p.card(c, title);
    p.text(rect(c.x + 20.0, c.y + 36.0, c.w - 40.0, 22.0), card.head.clone(), 13.5, true, mark_color(card.mark), Align::Left);
    let mut y = y;
    let row_height = match card.rows.len() {
        0..=6 => 19.0,
        7 => 17.0,
        _ => 16.0,
    };
    for (label, value) in card.rows.iter().take(8) {
        p.text(rect(c.x + 20.0, y, 108.0, row_height), label.clone(), 11.0, false, MUTED, Align::Left);
        p.text(rect(c.x + 130.0, y, c.w - 150.0, row_height), value.clone(), 11.5, false, TEXT, Align::Left);
        y += row_height;
    }
    y
}

fn tuning_title(p: &mut P, v: &View, label: &str) {
    let c = rect(X0, 84., CW, 58.);
    p.card(c, "");
    p.text(rect(X0 + 20., 84., 539., 58.), label, 13., true, TEXT, Align::Left);
    p.dropdown(rect(X0 + 576., 95., 308., 36.), "", drop_value(v, Drop::Game), Drop::Game);
}
fn tuning(p: &mut P, v: &View) {
    use crate::policy::tuning::Key::*;
    use crate::policy::suggest::Verdict;
    let fits;
    tuning_title(
        p,
        v,
        match &v.suggest {
            _ if v.selected_game.is_none() => "Add a game in My games > Library to start.",
            Verdict::Fits(met) => {
                fits = format!("This goal suits the game. Met in {met}% of recent play.");
                &fits
            }
            _ => "Per game   ·   Saved automatically for the next session",
        },
    );
    if v.selected_game.is_none() {
        p.button(rect(X0, 164., 213., 40.), "Manage games", Kind::Accent, Act::Nav(Page::Games));
        return;
    }
    let fc5 = v.selected_game.and_then(|i| v.games.get(i)).is_some_and(|g| g.0 == crate::settings::FC5);
    let pref = v.tuning;
    for (i, (title, keys)) in
        [("FRAME RATE AND CPU", [Goal, Limit, Generation, Learn]), ("GRAPHICS FOR COMPARISONS", [Resolution, Quality, Scaling, Power])]
            .into_iter()
            .enumerate()
    {
        let x = X0 + i as f32 * 460.;
        let c = rect(x, 156., 444., 254.);
        p.card(c, title);
        for (j, k) in keys.into_iter().enumerate() {
            let d = Drop::Tuning(k);
            p.dropdown(rect(x + 20. + (j % 2) as f32 * 209., 220. + (j / 2) as f32 * 72., 195., 36.), k.title(), drop_value(v, d), d)
        }
        let note = if i == 0 {
            if pref.multiple() > 1 {
                format!(
                    "{} FPS base limit assumes ×{} generation. Verify the counting mode in your game.",
                    pref.target(),
                    pref.multiple()
                )
            } else if pref.monitor_only {
                "Track your goal without writing an RTSS limit.".into()
            } else {
                "Keeps stricter RTSS limits. Use base FPS only if RTSS counts frames before generation.".into()
            }
        } else {
            if fc5 && v.fc5_backup {
                "OMEN switching is skipped for Far Cry 5. Start in Balanced. Graphics labels are for comparisons only.".into()
            } else {
                if v.omen_auto {
                    "Automatic: on only while this game's readings need it."
                } else if v.quiet_start {
                    "Victus switches OMEN out of sight."
                } else {
                    "Balanced and Auto fans return after the game."
                }
                .into()
            }
        };
        if i == 1 && !(fc5 && v.fc5_backup) {
            p.toggle(rect(x + 20., 338., 404., 32.), "OMEN Performance and fan curve", v.omen_this, Act::Toggle(Tog::OmenGame));
            p.text(rect(x + 20., 374., 404., 22.), note, 11.5, false, BODY, Align::Left);
        } else {
            p.para(rect(x + 20., 344., 404., 56.), note, 12., BODY);
        }
    }
    let c = rect(X0, 424., CW, 137.);
    p.card(c, "GAME TOOLS");
    for (j, k) in [Tools, Capture].into_iter().enumerate() {
        let d = Drop::Tuning(k);
        p.dropdown(rect(X0 + 20. + j as f32 * 209., 490., 195., 36.), k.title(), drop_value(v, d), d)
    }
    let msg = match pref.tools {
        0 => "Start the tools enabled in Sensors, Afterburner only if it has settings to apply. Open tools stay yours.",
        1 => "Use HWiNFO. Add RTSS for limiting, raw frames or missing FPS. Leave Afterburner closed.",
        2 => "Also start RTSS for its overlay. Keep your current overlay settings.",
        _ => "Keep Afterburner for GPU profiles. RTSS starts on demand. Afterburner may also launch it.",
    };
    p.para(rect(X0 + 462., 466., 416., 68.), msg, 12.5, BODY);
    p.text(rect(X0 + 462., 527., 416., 22.), "Sensors switches have priority in every mode.", 11., false, MUTED, Align::Left);
    let c = rect(X0, 575., CW, 125.);
    // Without RTSS or with Measure only the goal limits nothing.
    if let (Verdict::Set { fps, why }, true, false) = (&v.suggest, v.rtss_games, pref.monitor_only) {
        p.card(c, "SUGGESTED FOR THIS GAME");
        p.para(rect(X0 + 20., 613., 611., 76.), why.clone(), 12.5, TEXT);
        p.button(rect(X0 + 645., 589., 239., 39.), &format!("Set {fps} FPS"), Kind::Accent, Act::Btn(Btn::Suggest));
        p.button(rect(X0 + 645., 643., 239., 39.), "Session review", Kind::Normal, Act::Nav(Page::Review));
        return;
    }
    p.card(c, "RTSS STATUS");
    let policy_rtss = v.tuning.flags([true; 3], false)[crate::policy::game_tools::Tool::Rtss.i()];
    let note = if !v.rtss_games {
        "RTSS is off in Sensors. FPS control is inactive."
    } else if !policy_rtss && v.tune_status.is_empty() {
        "RTSS starts for this game only when sensor polls show no FPS (Measure only with Sensor polls only)."
    } else if v.tune_status.is_empty() {
        "Waiting for this game. Existing RTSS settings return when the session ends."
    } else {
        v.tune_status.as_str()
    };
    let hint = if !v.auto_cpu {
        "Auto CPU is off. The CPU strategy needs Auto and an adaptive profile."
    } else if v.center.options.managed()
        && v.center.options.priority == crate::policy::center::Priority::Game
        && matches!(pref.mode(), crate::policy::governor::Mode::Efficiency | crate::policy::governor::Mode::Balanced)
    {
        "Activity gives the game priority, so lower caps are not tested. CPU only."
    } else {
        use crate::policy::governor::Mode;
        match pref.mode() {
            Mode::Efficiency => "Efficiency tests smaller caps when play is smooth. CPU only.",
            Mode::Balanced => "Balanced allows one exploratory reduction per session. CPU only.",
            Mode::Performance => "Performance skips savings tests. Thermal limits still apply.",
            Mode::HeatOnly => "Heat only follows the thermal controller without FPS tests.",
        }
    };
    let color = if v.rtss_games { BODY } else { WARM };
    if let Some(n) = v.nvidia {
        let (text, against) = n.note(pref.target());
        p.text(rect(X0 + 20., 611., 611., 20.), note, 12., false, color, Align::Left);
        p.text(rect(X0 + 20., 632., 611., 20.), text, 12., false, if against { WARM } else { BODY }, Align::Left);
    } else {
        p.para(rect(X0 + 20., 613., 611., 40.), note, 12., color);
    }
    p.para(rect(X0 + 20., 655., 611., 38.), hint, 11.5, MUTED);
    if fc5 {
        let label = if v.fc5_backup { "Undo Far Cry 5 preset" } else { "Apply 90 FPS · 2.8–3.1 GHz" };
        p.button(rect(X0 + 645., 589., 239., 39.), label, Kind::Accent, Act::Btn(Btn::FarCryPreset));
        p.button(rect(X0 + 645., 643., 239., 39.), "Session review", Kind::Normal, Act::Nav(Page::Review));
    } else {
        p.button(rect(X0 + 698., 619., 186., 40.), "Session review", Kind::Accent, Act::Nav(Page::Review));
    }
}
fn omen_page(p: &mut P, v: &View) {
    let a = rect(X0, 84., CW, 122.);
    p.card(a, if v.omen_only.is_some() { "AUTOMATION   /   SELECTED GAMES" } else { "AUTOMATION   /   ALL LISTED GAMES" });
    p.toggle(rect(X0 + 20., 122., 280., 36.), "Switch OMEN with games", v.omen_games, Act::Toggle(Tog::Omen));
    p.toggle(rect(X0 + 323., 122., 330., 36.), "Allow mouse clicks in OMEN", v.omen_tap, Act::Toggle(Tog::OmenTap));
    p.toggle(rect(X0 + 20., 160., 280., 36.), "Only when the game needs it", v.omen_auto, Act::Toggle(Tog::OmenAuto));
    p.text(
        rect(X0 + 323., 166., 561., 24.),
        if v.omen_auto && !v.auto_cpu {
            "Auto CPU is off, so Victus cannot measure the game. OMEN stays in Balanced."
        } else if v.quiet_start {
            "Victus switches OMEN out of sight. If its window is open, it closes first."
        } else {
            "When enabled, Victus can bring OMEN forward and move the pointer to click its controls."
        },
        12.,
        false,
        BODY,
        Align::Left,
    );
    p.button(rect(X0 + 700., 128., 184., 38.), "Manage games", Kind::Normal, Act::Nav(Page::Games));
    for (i, (head, label, note)) in [
        (
            "WHILE PLAYING ON AC",
            "Performance",
            if v.omen_auto {
                "On while the GPU needs more power than Balanced allows, with your fan curve. Off if it is not faster, hitches or runs hot."
            } else {
                "Start the first listed game to use Manual and your saved Dynamic fan curve. Points stay unchanged."
            },
        ),
        ("AFTER PLAYING", "Balanced", "Restore Auto fans when the last game closes, you unplug or you turn switching off."),
    ]
    .into_iter()
    .enumerate()
    {
        let x = X0 + i as f32 * 460.;
        p.card(rect(x, 220., 444., 150.), head);
        let color = if !v.omen_games {
            MUTED
        } else if i == 0 {
            WARM
        } else {
            COOL
        };
        p.fill(rect(x + 20., 270., 4., 24.), 2., color);
        p.text(rect(x + 36., 261., 390., 42.), label, 21., true, TEXT, Align::Left);
        p.para(rect(x + 20., 308., 402., 48.), note, 12.5, BODY);
    }
    p.card(rect(X0, 384., CW, 138.), "OMEN STATUS");
    let label = if v.omen_busy {
        "Working…"
    } else if v.omen_warning {
        "Needs attention"
    } else if !v.omen_last.is_empty() {
        &v.omen_last
    } else {
        "No reading yet"
    };
    let color = if v.omen_warning {
        WARM
    } else if v.omen_busy {
        ACCENT
    } else if !v.omen_last.is_empty() {
        COOL
    } else {
        BODY
    };
    p.text(rect(X0 + 20., 421., 245., 36.), label, 18., true, color, Align::Left);
    p.text(
        rect(X0 + 20., 460., 245., 22.),
        if v.omen_warning && !v.omen_last.is_empty() {
            format!("Last confirmed · {}", v.omen_last)
        } else if v.omen_warning {
            "See details or open Events".into()
        } else {
            "Last confirmed in Gaming Hub".into()
        },
        11.5,
        false,
        MUTED,
        Align::Left,
    );
    let msg = if !v.omen_note.is_empty() {
        &v.omen_note[..]
    } else if v.omen_games {
        "Waiting for a listed game on AC power."
    } else {
        "Switching is off. Use Check mode to read the selected tile."
    };
    p.para(rect(X0 + 271., 420., 596., 55.), msg, 13., TEXT);
    let status = if v.omen_games && !v.omen_game.is_empty() && !v.omen_why.is_empty() {
        format!("{}   ·   {}", v.omen_game, v.omen_why)
    } else if v.omen_games && !v.omen_game.is_empty() {
        format!("Game   ·   {}", v.omen_game)
    } else if let (true, Some(only)) = (v.omen_games, &v.omen_only) {
        format!("Only for   ·   {only}")
    } else if v.omen_games {
        "No listed game running".into()
    } else {
        "Automatic switching off".into()
    };
    p.text(rect(X0 + 271., 479., 590., 23.), status, 11.5, false, MUTED, Align::Left);
    p.card(rect(X0, 536., CW, 164.), "CONNECTION TEST");
    p.para(rect(X0+20.,577.,840.,48.),"Plug in and close all games. Start in Balanced and leave the mouse and keyboard idle during the test. Victus verifies Performance with the curve, then Balanced with Auto fans.",12.5,BODY);
    if !v.omen_busy {
        p.button(rect(X0 + 20., 639., 185., 39.), "Test both modes", Kind::Accent, Act::Btn(Btn::TestOmen));
        p.button(
            rect(X0 + 217., 639., 167., 39.),
            if v.omen_sync { "Sync now" } else { "Check mode" },
            Kind::Normal,
            Act::Btn(Btn::CheckOmen),
        );
    } else {
        p.text(rect(X0 + 20., 639., 380., 39.), "Waiting for Gaming Hub…", 13., false, ACCENT, Align::Left);
    }
    p.text(rect(X0 + 405., 639., 310., 39.), "Testing works with OMEN switching off.", 11.5, false, MUTED, Align::Left);
    p.button(rect(X0 + 730., 639., 154., 39.), "View events", Kind::Normal, Act::Nav(Page::Events));
}

fn review_page(p: &mut P, v: &View) {
    let r = &v.review;
    tuning_title(p, v, &r.headline);
    if r.workload.is_empty() {
        p.card(rect(X0, 156., CW, 230.), "SESSION REVIEW");
        p.text(rect(X0 + 20., 206., 850., 32.), "No session report yet", 19., true, TEXT, Align::Left);
        p.para(rect(X0+20.,250.,850.,55.),"Use an automatic CPU profile for at least one minute. A report needs at least ten samples. Check the sensor source if readings are missing.",13.,BODY);
        p.button(rect(X0 + 20., 326., 183., 38.), "Manage games", Kind::Accent, Act::Nav(Page::Games));
        p.button(rect(X0 + 215., 326., 165., 38.), "Sensors", Kind::Normal, Act::Nav(Page::Sensors));
        p.button(rect(X0 + 392., 326., 204., 38.), "Open data folder", Kind::Normal, Act::Btn(Btn::OpenFolder));
        return;
    }
    let c = rect(X0, 156., CW, 150.);
    p.card(c, "PERFORMANCE");
    p.text(rect(c.x + 20., c.y + 36., 860., 26.), &r.workload, 16., true, TEXT, Align::Left);
    p.text(rect(c.x + 20., c.y + 65., 860., 22.), &r.temps, 13., false, BODY, Align::Left);
    p.text(rect(c.x + 20., c.y + 91., 860., 20.), &r.limit, 12., false, ACCENT, Align::Left);
    p.text(rect(c.x + 20., c.y + 115., 860., 20.), &r.context, 11.5, false, MUTED, Align::Left);
    let c = rect(X0, 320., CW, 188.);
    p.card(c, "FRAME TIMES AND MEMORY");
    p.text(rect(c.x + 20., c.y + 34., 860., 25.), &r.frames, 15., true, TEXT, Align::Left);
    for (i, s) in [&r.hitches, &r.nearby, &r.memory, &r.trials].into_iter().enumerate() {
        let prefix = match i {
            2 if !s.is_empty() => "VRAM    ",
            3 if !s.is_empty() => "CPU throttled / sampled    ",
            _ => "",
        };
        p.text(
            rect(c.x + 20., c.y + 63. + i as f32 * 27., 860., 24.),
            format!("{prefix}{s}"),
            12.5,
            false,
            if i == 1 { MUTED } else { BODY },
            Align::Left,
        );
    }
    let c = rect(X0, 522., CW, 178.);
    p.card(c, "COMPARISON AND NEXT STEP");
    p.text(rect(c.x + 20., c.y + 36., 860., 24.), &r.vs, 13., true, ACCENT, Align::Left);
    p.para(rect(c.x + 20., c.y + 71., 642., 67.), &r.advice, 13.5, TEXT);
    p.text(
        rect(c.x + 20., c.y + 143., 624., 20.),
        "The latest files in the data folder may belong to another game.",
        11.5,
        false,
        MUTED,
        Align::Left,
    );
    p.button(rect(c.x + 682., c.y + 72., 202., 36.), "Game tuning", Kind::Accent, Act::Nav(Page::Tuning));
    p.button(rect(c.x + 682., c.y + 118., 202., 36.), "Open data folder", Kind::Normal, Act::Btn(Btn::OpenFolder));
}

fn health(p: &mut P, v: &View) {
    let h = &v.health;
    let bar = rect(X0, 84.0, CW, 52.0);
    p.card(bar, "");
    let name = if h.game.is_empty() { "No game chosen".to_string() } else { h.game.clone() };
    p.text(rect(bar.x + 20.0, bar.y, 300.0, bar.h), name, 15.0, true, TEXT, Align::Left);
    p.text(rect(bar.x + 330.0, bar.y, 290.0, bar.h), h.scope.clone(), 11.5, false, MUTED, Align::Left);
    let value = if v.selected_game.is_some() {
        drop_value(v, Drop::Game)
    } else if h.game.is_empty() {
        ("Choose a game".into(), false)
    } else {
        (h.game.clone(), true)
    };
    if v.games.is_empty() {
        p.button(rect(bar.x + bar.w - 280.0, bar.y + 8.0, 260.0, 36.0), "Manage games", Kind::Normal, Act::Nav(Page::Games));
    } else {
        p.dropdown(rect(bar.x + bar.w - 280.0, bar.y + 8.0, 260.0, 36.0), "", value, Drop::Game);
    }

    let (w, hh) = (444.0, 268.0);
    let (top, low) = (148.0, 148.0 + hh + 16.0);
    let c = rect(X0, top, w, hh);
    let y = health_card(p, c, "LAST SESSION", &h.last, c.y + 66.0);
    p.para(rect(c.x + 20.0, y + 6.0, c.w - 40.0, c.y + c.h - y - 14.0), h.last.note.clone(), 11.0, MUTED);

    let c = rect(X0 + w + 16.0, top, w, hh);
    health_card(p, c, "WHAT EACH CAP BUYS", &h.cost, c.y + 66.0);
    let cols = [20.0, 104.0, 160.0, 226.0, 300.0];
    let mut y = c.y + 64.0;
    if !h.cost_table.is_empty() {
        for (k, head) in ["Cap", "FPS", "CPU", "CPU °C", "GPU-bound"].iter().enumerate() {
            p.text(rect(c.x + cols[k], y, 100.0, 18.0), *head, 10.5, false, MUTED, Align::Left);
        }
        y += 18.0;
        for row in h.cost_table.iter().take(4) {
            for (k, cell) in row.iter().enumerate() {
                p.text(rect(c.x + cols[k], y, 100.0, 18.0), cell.clone(), 11.5, k == 0, TEXT, Align::Left);
            }
            y += 18.0;
        }
    }
    p.para(rect(c.x + 20.0, y + 6.0, c.w - 40.0, c.y + c.h - y - 14.0), h.cost.note.clone(), 11.0, MUTED);

    let c = rect(X0, low, w, hh);
    let mut y = health_card(p, c, "COOLING OVER TIME", &h.cooling, c.y + 66.0);
    if h.cooling_points.iter().any(|s| s.len() >= 2) {
        let g = rect(c.x + 20.0, y + 8.0, c.w - 40.0, 52.0);
        let to_y = |v: f64| g.y + g.h / 2.0 - (v as f32 / 0.3) * (g.h / 2.0);
        p.c.push(Cmd::Line { from: (g.x, to_y(0.0)), to: (g.x + g.w, to_y(0.0)), width: 1.0, color: GRID, dashed: false });
        p.c.push(Cmd::Line { from: (g.x, to_y(0.1)), to: (g.x + g.w, to_y(0.1)), width: 1.0, color: WARM.alpha(90), dashed: true });
        for (s, color) in h.cooling_points.iter().zip([ACCENT, CAP]) {
            let n = s.len();
            for k in 1..n {
                let x = |i: usize| g.x + g.w * i as f32 / (n - 1) as f32;
                p.c.push(Cmd::Line { from: (x(k - 1), to_y(s[k - 1])), to: (x(k), to_y(s[k])), width: 1.6, color, dashed: false });
            }
        }
        p.text(rect(g.x, to_y(0.1) - 14.0, 60.0, 12.0), "+10 %", 9.0, false, MUTED, Align::Left);
        p.text(rect(g.x + g.w - 96.0, g.y - 2.0, 40.0, 14.0), "CPU", 9.5, true, ACCENT, Align::Right);
        p.text(rect(g.x + g.w - 50.0, g.y - 2.0, 50.0, 14.0), "GPU", 9.5, true, CAP, Align::Right);
        y = g.y + g.h;
    }
    p.para(rect(c.x + 20.0, y + 6.0, c.w - 40.0, c.y + c.h - y - 14.0), h.cooling.note.clone(), 11.0, MUTED);

    let c = rect(X0 + w + 16.0, low, w, hh);
    let y = health_card(p, c, "BATTERY WHILE PLAYING", &h.battery, c.y + 66.0);
    p.para(rect(c.x + 20.0, y + 6.0, c.w - 40.0, c.y + c.h - y - 14.0), h.battery.note.clone(), 11.0, MUTED);
}

fn system(p: &mut P, v: &View) {
    let c = rect(X0, 84.0, CW, 478.0);
    p.card(c, "YOUR SETUP");
    let (vx, sx) = (c.x + 300.0, c.x + c.w - 128.0);
    if v.setup_rows.is_empty() {
        p.text(rect(c.x + 20.0, c.y + 44.0, c.w - 40.0, 26.0), "Reading your setup...", 12.5, false, MUTED, Align::Left);
    }
    for (k, r) in v.setup_rows.iter().take(15).enumerate() {
        let y = c.y + 40.0 + k as f32 * 24.0;
        if k % 2 == 0 {
            p.fill(rect(c.x + 12.0, y, c.w - 24.0, 24.0), 6.0, BG.alpha(110));
        }
        p.text(rect(c.x + 20.0, y, 272.0, 24.0), r.label.clone(), 12.0, false, BODY, Align::Left);
        p.text(
            rect(vx, y, sx - vx - 12.0, 24.0),
            r.value.clone(),
            12.0,
            r.tone == Tone::Warn,
            if r.dim { MUTED } else { TEXT },
            Align::Left,
        );
        let color = tone_color(r.tone);
        let pill = rect(sx, y + 3.0, 108.0, 18.0);
        p.plate(pill, 6.0, color.alpha(34), None);
        p.text(pill, r.status.clone(), 10.5, false, color, Align::Center);
    }
    let y = c.y + 420.0;
    let (check, save) = if v.setup_saved { (Kind::Accent, Kind::Normal) } else { (Kind::Normal, Kind::Accent) };
    p.button(rect(c.x + 20.0, y, 130.0, 38.0), "Check now", check, Act::Btn(Btn::CheckSetup));
    p.button(rect(c.x + 160.0, y, 180.0, 38.0), "Save as my setup", save, Act::Btn(Btn::SaveSetup));
    p.para(rect(c.x + 356.0, y - 4.0, c.w - 376.0, 48.0), v.setup_note.clone(), 11.5, BODY);

    let c = rect(X0, 578.0, 380.0, 122.0);
    p.card(c, "WHATSAPP");
    p.toggle(rect(c.x + 20.0, c.y + 36.0, c.w - 40.0, 32.0), "Keep WhatsApp fast", v.whatsapp_fast, Act::Toggle(Tog::WhatsApp));
    p.para(
        rect(c.x + 74.0, c.y + 70.0, c.w - 94.0, 40.0),
        "WhatsApp does not wait while the PC is busy. During a game, the game comes first.",
        11.5,
        MUTED,
    );

    let c = rect(X0 + 396.0, 578.0, CW - 396.0, 122.0);
    p.card(c, "THIS PROGRAM");
    p.text(rect(c.x + 20.0, c.y + 38.0, c.w - 40.0, 22.0), v.own_use.clone(), 13.0, true, TEXT, Align::Left);
    p.para(rect(c.x + 20.0, c.y + 62.0, c.w - 40.0, 54.0), v.own_note.clone(), 11.0, MUTED);
}

fn events(p: &mut P, v: &View) {
    let c = rect(X0, 84.0, CW, 616.0);
    p.card(c, "EVENTS.LOG");
    let rows: Vec<(String, String)> = v.events.iter().map(|l| (l.clone(), String::new())).collect();
    p.list(rect(c.x + 20.0, c.y + 40.0, c.w - 40.0, 512.0), &rows, None, List::Events, "No events yet", true);
    p.button(rect(c.x + 20.0, c.y + 564.0, 120.0, 36.0), "Reload", Kind::Normal, Act::Btn(Btn::ReloadEvents));
    p.button(rect(c.x + 150.0, c.y + 564.0, 190.0, 36.0), "Open data folder", Kind::Normal, Act::Btn(Btn::OpenFolder));
    p.text(rect(c.x + 356.0, c.y + 564.0, c.w - 376.0, 36.0), "Scroll with the mouse wheel", 11.0, false, MUTED, Align::Left);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::forms::ProfileForm;
    use crate::policy::auto_profile::default_auto_profile;

    pub fn sample_view() -> View {
        View {
            version: "12.0.0".into(),
            guard_word: "Ready".into(),
            guard_tone: Tone::Good,
            guard_state: "Ready: 1 external USB mouse interface(s) detected automatically. No selection needed.".into(),
            devices: vec![r"HID\VID_046D&PID_C077\7&2A3B4C5D&0&0000".into()],
            keep_awake: true,
            whatsapp_fast: true,
            wake_shortcut: true,
            screen_rest: true,
            rest_minutes: 15,
            auto_sleep: true,
            hotkeys_ok: true,
            auto_cpu: true,
            auto_message: "Auto ready: no listed game. No settings changed.".into(),
            sensor_status: "Idle | sensor polling off".into(),
            games: vec![("farcry5.exe".into(), String::new()), ("rdr2.exe".into(), "3.4 GHz".into())],
            game_count: "2 registered games  /  executable names".into(),
            selected_game: Some(1),
            form: ProfileForm::show(&default_auto_profile()),
            profile_status: "Editing global profile. Changes apply next game session.".into(),
            thermal_text: "Default / Work | no additional CPU frequency limit | boost: Aggressive".into(),
            preset: Some(0),
            hwinfo_start: 1,
            setup_rows: (0..14)
                .map(|k| SetupRow {
                    label: format!("Setting {k}"),
                    value: if k == 1 { "60 Hz (the screen offers up to 144 Hz)  ·  saved: 144 Hz".into() } else { "On".into() },
                    status: if k == 1 { "Changed".into() } else { "As saved".into() },
                    tone: if k == 1 { Tone::Warn } else { Tone::Good },
                    dim: false,
                })
                .collect(),
            setup_note: "Checked 08/12 15:31: 1 change since you saved your setup (08/12 15:30).".into(),
            setup_saved: true,
            setup_drift: true,
            own_use: "0.05 % of the CPU on average since it started, 9.0 MB of memory".into(),
            health: Health {
                game: "rdr2.exe".into(),
                scope: "7 sessions since 08/12".into(),
                last: crate::policy::health::Card {
                    head: "08/12 21:40 · 1 h 12 min · comfortable".into(),
                    mark: Mark::Good,
                    rows: vec![
                        ("CPU".into(), "72 °C (P95 76, max 78) · 41 W".into()),
                        ("GPU held by".into(), "its power limit 62 %, heat 0 %".into()),
                    ],
                    note: "No sign of strain: no heat slowdown, and the power limit is normal under full load.".into(),
                },
                cost: crate::policy::health::Card {
                    head: "Down to 3.1 GHz, no frames lost".into(),
                    mark: Mark::Good,
                    note: "A cap of 3.1 GHz for this game would likely keep the frames with less heat.".into(),
                    ..Default::default()
                },
                cost_table: vec![
                    ["3.4 GHz", "92", "44 W", "78 °C", "96 %"].map(String::from),
                    ["3.1 GHz", "91", "36 W", "73 °C", "94 %"].map(String::from),
                ],
                cooling: crate::policy::health::Card {
                    head: "Steady since 08/12".into(),
                    mark: Mark::Good,
                    rows: vec![("CPU".into(), "0.75 → 0.76 °C per W (+1 %)".into())],
                    note: "The cooling does as well as at first.".into(),
                },
                cooling_points: [vec![0.0, 0.02, -0.01, 0.01], vec![0.0, 0.0, 0.01, 0.0]],
                battery: crate::policy::health::Card {
                    head: "Full and plugged in while you play".into(),
                    mark: Mark::Watch,
                    rows: vec![("Charge".into(), "100 % on average, full in 95 % of readings".into())],
                    note: "Heat with a full charge wears a battery fastest.".into(),
                },
            },
            ..Default::default()
        }
    }

    fn texts(f: &Frame) -> Vec<String> {
        f.cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Text { text, .. } | Cmd::Para { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn inside(r: &Rect) -> bool {
        r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= WIDTH + 0.5 && r.y + r.h <= HEIGHT + 0.5
    }

    #[test]
    fn every_page_fits_and_offers_its_controls() {
        let v = sample_view();
        for page in PAGES {
            let ui = Ui { page: Some(page), ..Default::default() };
            let f = build(&v, &ui);
            for c in &f.cmds {
                if let Cmd::Fill { r, .. } | Cmd::Text { r, .. } | Cmd::Para { r, .. } | Cmd::Stroke { r, .. } = c {
                    assert!(inside(r), "{page:?}: {c:?} outside the window");
                }
            }
            // Every section stays accessible. The remaining destinations are local tabs.
            for number in 1..=5 {
                let route = section_shortcut(number).unwrap();
                assert!(f.hits.iter().any(|(_, a)| *a == route));
            }
            assert!(f.hits.iter().any(|(_, a)| *a == Act::Btn(Btn::Exit)));
            assert_eq!(f.input.is_some(), page == Page::Games);
        }
    }

    #[test]
    fn all_go_controls_are_reachable() {
        let v = sample_view();
        let mut acts = std::collections::HashSet::new();
        for page in PAGES {
            let f = build(&v, &Ui { page: Some(page), ..Default::default() });
            acts.extend(f.hits.iter().map(|(_, a)| *a));
        }
        let want = [
            Act::Btn(Btn::RefreshDevices),
            Act::Btn(Btn::Test),
            Act::Btn(Btn::DisplayOff),
            Act::Btn(Btn::Wake),
            Act::Toggle(Tog::KeepAwake),
            Act::Toggle(Tog::WhatsApp),
            Act::Toggle(Tog::WakeShortcut),
            Act::Toggle(Tog::ScreenRest),
            Act::Btn(Btn::RestTime(true)),
            Act::Btn(Btn::RestTime(false)),
            Act::Toggle(Tog::AutoSleep),
            Act::Toggle(Tog::AutoCpu),
            Act::Btn(Btn::BrowseGame),
            Act::Btn(Btn::RemoveGame),
            Act::Btn(Btn::ResetGames),
            Act::Btn(Btn::AddGame),
            Act::Btn(Btn::SaveGlobal),
            Act::Btn(Btn::LoadGlobal),
            Act::Btn(Btn::LoadGame),
            Act::Btn(Btn::SaveGame),
            Act::Btn(Btn::ClearGame),
            Act::Toggle(Tog::Notifications),
            Act::Toggle(Tog::Adaptive),
            Act::Btn(Btn::ThermalRefresh),
            Act::Btn(Btn::ChooseHwinfo),
            Act::Btn(Btn::TestHwinfo),
            Act::Btn(Btn::RescanTools),
            Act::Toggle(Tog::Afterburner),
            Act::Toggle(Tog::Rtss),
            Act::Toggle(Tog::EndHidden),
            Act::Toggle(Tog::Omen),
            Act::Toggle(Tog::OmenTap),
            Act::Toggle(Tog::OmenGame),
            Act::Btn(Btn::CheckOmen),
            Act::Btn(Btn::TestOmen),
            Act::Btn(Btn::CheckSensors),
            Act::Btn(Btn::CheckSetup),
            Act::Btn(Btn::SaveSetup),
            Act::Open(Drop::Game),
            Act::Row(List::Games, 0),
        ];
        for a in want {
            assert!(acts.contains(&a), "{a:?} missing");
        }
        for k in 0..5 {
            assert!(acts.contains(&Act::Btn(Btn::Preset(k))));
        }
        for f in [
            Field::Cap,
            Field::Boost,
            Field::Epp,
            Field::Restore,
            Field::Delay,
            Field::Class1Cap,
            Field::Target,
            Field::Floor,
            Field::Assist,
            Field::Class1Epp,
            Field::HwinfoStart,
        ] {
            assert!(acts.contains(&Act::Open(Drop::Field(f))), "{f:?} missing");
        }
    }

    #[test]
    fn open_list_takes_the_clicks() {
        let v = sample_view();
        let ui = Ui { page: Some(Page::Profile), open: Some(Drop::Field(Field::Class1Cap)), ..Default::default() };
        let f = build(&v, &ui);
        // 17 options, 10 visible, scrollable.
        let s = f.scrollers.iter().find(|s| s.list.is_none()).unwrap();
        assert_eq!((s.rows, s.visible), (17, 10));
        let (r, _) = f.hits.iter().find(|(_, a)| *a == Act::Pick(Drop::Field(Field::Class1Cap), 0)).unwrap();
        assert_eq!(f.hit(r.x + 5.0, r.y + 5.0), Some(Act::Pick(Drop::Field(Field::Class1Cap), 0)));
        // Elsewhere: the list closes, nothing underneath is pressed.
        assert_eq!(f.hit(100.0, 120.0), Some(Act::Dismiss));
        assert!(texts(&f).contains(&"Same / linked".to_string()));
    }

    #[test]
    fn texts_show_state() {
        let v = sample_view();
        let f = build(&v, &Ui { page: Some(Page::Games), ..Default::default() });
        let t = texts(&f);
        assert!(t.contains(&"rdr2.exe".to_string()) && t.contains(&"3.4 GHz".to_string()));
        assert!(t.contains(&"Auto on".to_string()));
        let f = build(&View { hotkeys_ok: false, ..v.clone() }, &Ui { page: Some(Page::Guard), ..Default::default() });
        assert!(texts(&f).iter().any(|s| s.contains("in use by another program")));
        // The System page: every fact with its status, what changed, and the program's own use.
        let f = build(&v, &Ui { page: Some(Page::System), ..Default::default() });
        let t = texts(&f);
        assert_eq!(t.iter().filter(|s| *s == "As saved").count(), 13);
        assert!(t.iter().any(|s| s.contains("saved: 144 Hz")) && t.contains(&"Changed".to_string()));
        assert!(t.iter().any(|s| s.starts_with("0.05 % of the CPU")));
        // A change you were told about marks System in the navigation; before the first
        // check the page says it is reading.
        let dot = |f: &Frame| f.cmds.iter().any(|c| matches!(c, Cmd::Circle { color, .. } if *color == WARM));
        assert!(dot(&f));
        let quiet = build(
            &View { setup_drift: false, setup_rows: Vec::new(), ..v.clone() },
            &Ui { page: Some(Page::System), ..Default::default() },
        );
        assert!(!dot(&quiet) && texts(&quiet).contains(&"Reading your setup...".to_string()));
        // The Health page: the game, its cards, the table of caps, and the game selector.
        let f = build(&v, &Ui { page: Some(Page::Health), ..Default::default() });
        let t = texts(&f);
        for s in [
            "rdr2.exe",
            "7 sessions since 08/12",
            "LAST SESSION",
            "Down to 3.1 GHz, no frames lost",
            "GPU-bound",
            "3.1 GHz",
            "Steady since 08/12",
            "Full and plugged in while you play",
        ] {
            assert!(t.contains(&s.to_string()), "{s} missing");
        }
        assert!(f.hits.iter().any(|(_, a)| *a == Act::Open(Drop::Game)));
        // The cooling chart is drawn from its points.
        assert!(f.cmds.iter().filter(|c| matches!(c, Cmd::Line { color, .. } if *color == ACCENT)).count() >= 3);
    }
}
