//! Display-only Arabic localization. Values used by controllers, log files,
//! saved profiles and process detection stay in their original language.
use crate::draw::{Align, Cmd, Rect};
use std::{collections::HashMap, sync::OnceLock};
pub const CATALOG: &str = include_str!("arabic.txt");

/// This edition opens in Arabic even on an English installation of Windows.
/// Only the user's own saved choice can select English.
pub fn preferred_arabic(stored: Option<&str>) -> bool {
    !matches!(stored.map(str::trim), Some("en"))
}

pub fn contains_arabic(s: &str) -> bool {
    s.chars().any(|c| matches!(c,'\u{0620}'..='\u{064a}'|'\u{066e}'..='\u{06d3}'|'\u{0750}'..='\u{077f}'|'\u{08a0}'..='\u{08c9}'|'\u{fb50}'..='\u{fdff}'|'\u{fe70}'..='\u{fefc}'))
}
/// An exact match takes priority over parameterized captions.
struct Catalog {
    exact: HashMap<&'static str, &'static str>,
    patterns: Vec<(Vec<&'static str>, &'static str)>,
}
fn catalog() -> &'static Catalog {
    static SET: OnceLock<Catalog> = OnceLock::new();
    SET.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut patterns = Vec::new();
        for line in CATALOG.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
            if let Some((key, value)) = line.split_once(" => ") {
                if key.contains("{}") {
                    patterns.push((key.split("{}").collect::<Vec<_>>(), value));
                } else {
                    exact.insert(key, value);
                }
            }
        }
        patterns.sort_by_key(|(seq, _)| std::cmp::Reverse(seq.iter().map(|s| s.len()).sum::<usize>()));
        Catalog { exact, patterns }
    })
}
fn interpolate(s: &str, seq: &[&str], value: &str, level: u8) -> Option<String> {
    let tail = s.strip_prefix(seq[0])?;
    let mut rest = tail.strip_suffix(seq.last()?)?;
    let mut fields = Vec::new();
    for part in &seq[1..seq.len() - 1] {
        let (field, remaining) = rest.split_once(part)?;
        fields.push(field);
        rest = remaining;
    }
    fields.push(rest);
    let mut res = String::new();
    let mut parts = value.split("{}");
    res.push_str(parts.next()?);
    for (field, part) in fields.into_iter().zip(parts) {
        if field.len() >= s.len() {
            return None;
        }
        res.push_str(&local(field, level + 1));
        res.push_str(part);
    }
    Some(res)
}
pub fn tr(s: &str) -> String {
    local(s, 0)
}
fn local(s: &str, level: u8) -> String {
    if s.is_empty() || level > 5 {
        return s.into();
    }
    let cat = catalog();
    if let Some(v) = cat.exact.get(s) {
        return (*v).into();
    }
    if s.as_bytes().get(1..3) == Some(b":\\") || s.starts_with("\\\\") || !s.bytes().any(|b| b.is_ascii_alphabetic()) {
        return s.into();
    }
    // A game name such as "Show Runner.exe" is not a tray command.
    if s.get(s.len().saturating_sub(4)..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe"))
        && !s.contains([':', '·', '|', '\n', '<', '>', '?', '/', '\\', '*', '"'])
    {
        return s.into();
    }
    if s.contains('\n') {
        return s.split('\n').map(|t| local(t, level + 1)).collect::<Vec<_>>().join("\n");
    }
    for (seq, template) in &cat.patterns {
        if let Some(v) = interpolate(s, seq, template, level) {
            return v;
        }
    }
    for delimiter in ["  |  ", " | ", "   ·   ", "  ·  ", " · ", "; "] {
        if s.contains(delimiter) {
            let sep = if delimiter == "; " { "، " } else { delimiter };
            return s.split(delimiter).map(|t| local(t, level + 1)).collect::<Vec<_>>().join(sep);
        }
    }
    s.into()
}
pub fn mirror(r: &mut Rect, width: f32) {
    r.x = width - r.x - r.w;
}
/// Transform drawing geometry and hit rectangles with the same coordinate map.
/// Text itself is always logical Unicode. GDI+ shapes it for its writing system.
pub fn localize(cmds: &mut [Cmd], width: f32, raw: &[String]) {
    for cmd in cmds {
        match cmd {
            Cmd::Fill { r, .. } | Cmd::Stroke { r, .. } | Cmd::Icon { r, .. } => mirror(r, width),
            Cmd::Circle { center, .. } => center.0 = width - center.0,
            Cmd::Arc {
                center, start, sweep, ..
            } => {
                center.0 = width - center.0;
                *start = 180.0 - *start;
                *sweep = -*sweep;
            }
            Cmd::Line { from, to, .. } => {
                from.0 = width - from.0;
                to.0 = width - to.0;
            }
            Cmd::Polyline { points, .. } | Cmd::Polygon { points, .. } => {
                for p in points {
                    p.0 = width - p.0
                }
            }
            Cmd::Text {
                r, text, align, size, ..
            } => {
                mirror(r, width);
                if raw.contains(text) {
                    continue;
                }
                *text = match (text.as_str(), r.w) {
                    ("OMEN Gaming Hub", w) if w < 150.0 => "وضع OMEN".into(),
                    ("GPU", w) if w < 90.0 => "GPU".into(),
                    ("CPU", w) if w < 65.0 => "CPU".into(),
                    _ => tr(text),
                };
                *align = match *align {
                    Align::Left => Align::Right,
                    Align::Center => Align::Center,
                    Align::Right => Align::Left,
                };
                // Small, all-caps English labels become ordinary Arabic text.
                if contains_arabic(text) && *size < 11.0 && r.h >= 14.0 {
                    *size = 10.8;
                }
            }
            Cmd::Para { r, text, .. } => {
                mirror(r, width);
                *text = tr(text);
            }
        }
    }
}
