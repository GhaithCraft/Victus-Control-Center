//! Drawing commands shared by the Control Center, the installer and their previews: a list
//! of shapes and text in a logical space. Windows draws them with GDI+ (scaled for the
//! screen's DPI); the preview tool renders them to PNG. Angles follow GDI+: degrees,
//! 0 = 3 o'clock, clockwise.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8); // r, g, b, alpha

impl Color {
    pub const fn hex(v: u32) -> Color {
        Color((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
    }
    pub const fn alpha(self, a: u8) -> Color {
        Color(self.0, self.1, self.2, a)
    }
}

/// Dark gaming palette.
pub mod palette {
    use super::Color;
    pub const BG: Color = Color::hex(0x0A0E13);
    pub const CARD: Color = Color::hex(0x121922);
    pub const TRACK: Color = Color::hex(0x1F2833);
    pub const GRID: Color = Color::hex(0x1B232D);
    pub const TEXT: Color = Color::hex(0xE8EDF2);
    pub const MUTED: Color = Color::hex(0x7D8A99);
    pub const ACCENT: Color = Color::hex(0x39C5F7);
    pub const COOL: Color = Color::hex(0x2BD9A8);
    pub const WARM: Color = Color::hex(0xF5B041);
    pub const HOT: Color = Color::hex(0xFF4D5E);
    pub const CAP: Color = Color::hex(0x9B8CFF);
}
use palette::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// Filled rectangle with rounded corners (radius 0: square).
    Fill { r: Rect, radius: f32, color: Color },
    Line { from: (f32, f32), to: (f32, f32), width: f32, color: Color, dashed: bool },
    Polyline { points: Vec<(f32, f32)>, width: f32, color: Color },
    /// Filled polygon, used for the area under the temperature line.
    Polygon { points: Vec<(f32, f32)>, color: Color },
    /// Stroked arc with round ends: start and sweep in degrees.
    Arc { center: (f32, f32), radius: f32, start: f32, sweep: f32, width: f32, color: Color },
    Circle { center: (f32, f32), radius: f32, color: Color },
    /// One line of text, vertically centered in `r` and aligned horizontally; cut with "…"
    /// when it does not fit.
    Text { r: Rect, text: String, size: f32, bold: bool, color: Color, align: Align },
    /// Rectangle outline with rounded corners.
    Stroke { r: Rect, radius: f32, width: f32, color: Color },
    /// Text wrapped at word boundaries inside `r`, from its top left; lines that do not fit
    /// are not drawn.
    Para { r: Rect, text: String, size: f32, bold: bool, color: Color },
}

pub fn text(c: &mut Vec<Cmd>, r: Rect, s: impl Into<String>, size: f32, bold: bool, color: Color, align: Align) {
    c.push(Cmd::Text { r, text: s.into(), size, bold, color, align });
}

/// The window icon: a small gauge, in a 64 × 64 space.
pub const ICON: f32 = 64.0;
pub fn icon() -> Vec<Cmd> {
    let center = (32.0, 37.0);
    let a: f32 = (GAUGE_START + 150.0).to_radians();
    vec![
        Cmd::Fill { r: rect(2.0, 2.0, 60.0, 60.0), radius: 14.0, color: CARD },
        Cmd::Arc { center, radius: 19.0, start: GAUGE_START, sweep: GAUGE_SWEEP, width: 7.0, color: TRACK },
        Cmd::Arc { center, radius: 19.0, start: GAUGE_START, sweep: 150.0, width: 7.0, color: ACCENT },
        Cmd::Line { from: center, to: (center.0 + 12.0 * a.cos(), center.1 + 12.0 * a.sin()), width: 3.5, color: TEXT, dashed: false },
        Cmd::Circle { center, radius: 4.5, color: TEXT },
    ]
}

pub const GAUGE_MIN: f64 = 40.0;
pub const GAUGE_MAX: f64 = 100.0;
pub const GAUGE_START: f32 = 150.0;
pub const GAUGE_SWEEP: f32 = 240.0;

