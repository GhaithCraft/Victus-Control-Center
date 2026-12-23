//! Fallback for the custom-drawn dark HP Victus thermal panel. Locate the
//! three-way switch from its gradient, snowflake and matching caption. Never
//! derive a click from screen resolution or the position of the window alone.
use super::{
    omen_fans::{Action, Anchor, Fan, Reading},
    omen_tiles::Pixels,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub read: Reading,
    auto: (i32, i32),
    manual: (i32, i32),
    checkbox: Option<(i32, i32)>,
}
impl Panel {
    pub fn point(&self, action: Action) -> Option<(i32, i32)> {
        match (action, self.read.fan, self.read.curve) {
            (Action::Manual, Some(Fan::Max | Fan::Auto), _) => Some(self.manual),
            (Action::Auto, Some(Fan::Max | Fan::Manual), _) => Some(self.auto),
            (Action::EnableCurve, Some(Fan::Manual), Some(false)) => self.checkbox,
            _ => None,
        }
    }
}
#[derive(Clone, Copy)]
struct Switch {
    x: i32,
    y: i32,
    w: i32,
}
impl Switch {
    fn dx(self, x: f32) -> i32 {
        self.x + (self.w as f32 * x).round() as i32
    }
    fn dy(self, y: f32) -> i32 {
        self.y + (self.w as f32 * y).round() as i32
    }
}
impl Pixels<'_> {
    fn cyan(&self, x: i32, y: i32) -> bool {
        let (r, g, b) = self.at(x, y);
        g > 116 && b > 130 && g.min(b).saturating_sub(r) > 22
    }
    fn gray(&self, x: i32, y: i32) -> u8 {
        let (r, g, b) = self.at(x, y);
        r.min(g).min(b)
    }
    /// A normalized count lets both small and HiDPI switch glyphs use the same limits.
    fn ink_count(&self, s: Switch, region: [f32; 4], level: u8) -> i32 {
        let [l, t, r, b] = region;
        let mut n = 0;
        for y in s.dy(t)..s.dy(b) {
            for x in s.dx(l)..s.dx(r) {
                n += i32::from(self.gray(x, y) > level);
            }
        }
        n * 10000 / (s.w * s.w)
    }
    fn checkbox(&self, s: Switch) -> Option<((i32, i32), bool)> {
        // Look for a small, clearly outlined square left of the caption. The
        // graph also exists while unchecked, so its presence is never a signal.
        let (mut l, mut t, mut r, mut b) = (self.w, self.h, 0, 0);
        if s.dx(-2.34) < 0 || s.dy(1.77) >= self.h {
            return None;
        }
        for y in s.dy(1.205)..s.dy(1.48) {
            for x in s.dx(-2.32)..s.dx(-2.063) {
                if self.gray(x, y) > 53 {
                    l = l.min(x);
                    r = r.max(x);
                    t = t.min(y);
                    b = b.max(y)
                }
            }
        }
        let (w, h) = (r - l + 1, b - t + 1);
        if w < 8 || h < 8 || w.abs_diff(h) > (w / 5).max(2) as u32 || !(8 * s.w..=15 * s.w).contains(&(w * 100)) {
            return None;
        }
        let (mx, my) = ((r + l) / 2, (b + t) / 2);
        if mx.abs_diff(s.dx(-2.164)) > s.w as u32 / 12 || my.abs_diff(s.dy(1.34)) > s.w as u32 / 14 {
            return None;
        }
        let strip = (w / 6).clamp(1, 6);
        let mut edges = 0;
        for edge in 0..4 {
            let n = if edge < 2 { w } else { h };
            let count = (1..n - 1)
                .filter(|i| {
                    (0..=strip).any(|d| {
                        let (x, y) = match edge {
                            0 => (l + i, t + d),
                            1 => (l + i, b - d),
                            2 => (l + d, t + i),
                            _ => (r - d, t + i),
                        };
                        self.gray(x, y) > 58
                    })
                })
                .count() as i32;
            if count * 10 >= (n - 2) * 7 {
                edges += 1
            }
        }
        // Scaling down can remove one of the one-pixel borders. Still
        // require the independent caption, fan-knob and reference cues.
        if edges < (if w <= 14 { 3 } else { 4 }) {
            return None;
        }
        // The active System fan knob is white, while curve mode dims it
        // and reveals Reference Temp. Require independent evidence for Off.
        let label = self.ink_count(s, [-2.035, 1.25, -1.04, 1.43], 96);
        let reference = self.ink_count(s, [-2.24, 1.56, -1.40, 1.76], 95);
        let knob = self.ink_count(s, [-2.28, 0.677, -0.38, 0.852], 182);
        if !(78..=520).contains(&label) {
            return None;
        }
        let mut ink = 0;
        let mut peak = 0;
        let margin = (w / 5).max(2);
        for y in t + margin..=b - margin {
            for x in l + margin..=r - margin {
                let v = self.gray(x, y);
                peak = peak.max(v);
                if v > 101 {
                    ink += 1
                }
            }
        }
        let checked = if peak < 65 && reference < 8 && knob > 28 {
            false
        } else if peak > 129 && ink * 100 >= w * h * 3 && reference > 53 && knob < 8 {
            true
        } else {
            return None;
        };
        Some(((mx, my), checked))
    }

    fn switch(&self, s: Switch) -> Option<Panel> {
        let (_, gl, bl) = self.at(s.dx(-0.265), s.y);
        let (_, gr, br) = self.at(s.dx(0.265), s.y);
        if !self.cyan(s.dx(-0.265), s.y)
            || !self.cyan(s.dx(0.265), s.y)
            || bl.saturating_sub(gl) < 28
            || gr.saturating_sub(gl) < 9
            || bl.saturating_sub(br) < 9
        {
            return None;
        }
        let mut fan = None;
        for (kind, k, start, end) in [
            (Fan::Max, -0.39, -0.61, -0.286),
            (Fan::Auto, 0., -0.286, 0.125),
            (Fan::Manual, 0.39, 0.14, 0.67),
        ] {
            let bright = self.ink_count(s, [k - 0.087, -0.089, k + 0.087, 0.09], 175);
            let label = [start, 0.19, end, 0.35];
            let lit = self.ink_count(s, label, 154);
            if self.ink_count(s, label, 36) < 15 {
                return None;
            }
            if bright >= 27 && lit >= 20 {
                if fan.replace(kind).is_some() {
                    return None;
                }
            } else if bright > 6 || lit > 15 {
                return None;
            }
        }
        let f = fan?;
        let check = if f == Fan::Manual { self.checkbox(s) } else { None };
        Some(Panel {
            read: Reading {
                fan: Some(f),
                curve: check.map(|(_, on)| on),
            },
            auto: (s.x, s.y),
            manual: (s.dx(0.39), s.y),
            checkbox: check.map(|(pt, _)| pt),
        })
    }

    pub fn fans(&self, a: Anchor) -> Option<Panel> {
        if !(320..=8192).contains(&self.w)
            || !(180..=5120).contains(&self.h)
            || self.bgra.len() != self.w as usize * self.h as usize * 4
            || !(64..=1400).contains(&a.step)
            || !(0..self.w).contains(&a.x)
            || !(-self.h..self.h).contains(&a.y)
        {
            return None;
        }
        // Locate a single horizontal blue-to-teal capsule in the thermal
        // section underneath the independently validated HP power tiles.
        let d = a.step;
        let x0 = (a.x - d / 2).max(0);
        let x1 = (a.x + d / 2).min(self.w);
        let y0 = (a.y + d / 3).max(0);
        let y1 = (a.y + d * 139 / 100).min(self.h);
        let (mut left, mut right, mut top) = (x1, x0, None);
        let mut out = None;
        for y in y0..=y1 {
            let (mut l, mut r, mut count) = (x1, x0, 0);
            for x in x0..x1 {
                if self.cyan(x, y) {
                    l = l.min(x);
                    r = r.max(x);
                    count += 1
                }
            }
            if y < y1 && count >= d / 4 {
                top.get_or_insert(y);
                left = left.min(l);
                right = right.max(r);
                continue;
            }
            if let Some(t) = top.take() {
                let (w, h, x) = (right - left + 1, y - t, (left + right + 1) / 2);
                left = x1;
                right = x0;
                if !(64..=650).contains(&w)
                    || !(38 * d..=80 * d).contains(&(w * 100))
                    || !(17 * w..=26 * w).contains(&(h * 100))
                    || (x - a.x).abs() > d / 8
                {
                    continue;
                }
                let s = Switch { x, y: (y + t) / 2, w };
                if let Some(p) = self.switch(s) {
                    if out.replace(p).is_some() {
                        return None;
                    }
                }
            }
        }
        out
    }
}
