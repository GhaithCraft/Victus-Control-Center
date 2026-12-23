//! Local recognition of the three dark Victus tiles in the English Gaming Hub.
//! Used only inside a package-validated window if UI Automation lacks a selected
//! state. No screen coordinates, logo, image file or device-specific resolution.
use super::omen::Mode;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tiles {
    pub mode: Mode,
    pub centers: [(i32, i32); 3],
    pub step: i32,
}

pub struct Pixels<'a> {
    pub w: i32,
    pub h: i32,
    pub bgra: &'a [u8],
}
impl Pixels<'_> {
    pub(super) fn at(&self, x: i32, y: i32) -> (u8, u8, u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return (0, 0, 0);
        }
        let i = (y as usize * self.w as usize + x as usize) * 4;
        (self.bgra[i + 2], self.bgra[i + 1], self.bgra[i])
    }
    fn edge(&self, x: i32, y: i32) -> bool {
        let (r, g, b) = self.at(x, y);
        r >= 85 && r.saturating_sub(g) >= 7 && r.saturating_sub(b) >= 12
    }
    fn ink(&self, x: i32, y: i32, scale: f32, icon: bool) -> Option<(f32, f32, u8)> {
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        let mut peak = 0;
        let mut n = 0;
        let (rx, y0, y1) = if icon { (30., 22., 59.) } else { (76., 61., 88.) };
        let dx = (rx * scale) as i32;
        for yy in y + (y0 * scale) as i32..y + (y1 * scale) as i32 {
            for xx in x - dx..=x + dx {
                let (r, g, b) = self.at(xx, yy);
                let p = r.min(g).min(b);
                if p > 64 {
                    lo = lo.min(xx);
                    hi = hi.max(xx);
                    peak = peak.max(p);
                    n += 1;
                }
            }
        }
        if n < ((if icon { 90. } else { 45. }) * scale * scale) as i32 || ((hi + lo) / 2 - x).abs() as f32 > 7. * scale {
            return None;
        }
        Some(((hi - lo + 1) as f32 / scale, n as f32 / (scale * scale), peak))
    }
    fn candidate(&self, x: i32, y: i32, w: i32, h: i32) -> Option<Tiles> {
        let scale = h as f32 / 110.;
        if !(0.55..=4.5).contains(&scale) || !(1.55..=2.32).contains(&(w as f32 / h as f32)) {
            return None;
        }
        let step = w + (29. * scale).round() as i32;
        let cx = x + w / 2;
        let mut result = None;
        for active in 0..3 {
            let left = cx - active * step;
            if left - w / 2 < 0 || left + 2 * step + w / 2 >= self.w {
                continue;
            }
            let centers = std::array::from_fn(|i| (left + i as i32 * step, y + h / 2));
            let good = centers.iter().enumerate().all(|(i, &(xx, yy))| {
                let margins = [xx - w * 2 / 5, xx + w * 2 / 5];
                if !margins.iter().all(|&x| {
                    let (r, g, b) = self.at(x, yy);
                    (14..=52).contains(&r) && r.abs_diff(g) < 12 && r.abs_diff(b) < 12
                }) {
                    return false;
                }
                let Some((iw, area, bright)) = self.ink(xx, y, scale, true) else {
                    return false;
                };
                let Some((tw, _, text)) = self.ink(xx, y, scale, false) else {
                    return false;
                };
                // Three different label lengths, three central icons and exactly one
                // bright selection. A generic red rectangle can never be enough.
                let widths = [(25., 47.), (58., 91.), (92., 131.)];
                let (min, max) = widths[i];
                (19.0..=43.0).contains(&iw)
                    && (130.0..=600.0).contains(&area)
                    && tw >= min
                    && tw <= max
                    && if i as i32 == active {
                        bright >= 172 && text >= 172
                    } else {
                        bright < 184 && text < 184
                    }
            });
            if good {
                if result.is_some() {
                    return None;
                }
                result = Some(Tiles {
                    mode: [Mode::Eco, Mode::Balanced, Mode::Performance][active as usize],
                    centers,
                    step,
                });
            }
        }
        result
    }
    pub fn find(&self) -> Option<Tiles> {
        if !(550..=8192).contains(&self.w)
            || !(320..=5120).contains(&self.h)
            || self.bgra.len() != self.w as usize * self.h as usize * 4
        {
            return None;
        }
        let mut found: Option<Tiles> = None;
        for y in 20..self.h - 60 {
            let mut x = self.w / 6;
            while x < self.w {
                if !self.edge(x, y) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < self.w && self.edge(x, y) {
                    x += 1
                }
                let w = x - start;
                if !(98..=1050).contains(&w) {
                    continue;
                }
                let radius = (w / 40).max(3);
                let edge_near = |a, b| (-radius..=radius).any(|d| self.edge(a + d, b));
                // Require the two vertical edges and an uninterrupted lower edge.
                if !(1..=4).all(|i| edge_near(start, y + i * w / 11) && edge_near(x - 1, y + i * w / 11)) {
                    continue;
                }
                for h in w * 43 / 100..=w * 65 / 100 {
                    if y + h >= self.h {
                        break;
                    }
                    if !self.edge(start + w / 2, y + h) || !(1..=9).all(|i| self.edge(start + w * i / 10, y + h)) {
                        continue;
                    }
                    if let Some(t) = self.candidate(start, y, w, h) {
                        if found.is_some_and(|f| {
                            f.mode != t.mode
                                || f.centers[0].0.abs_diff(t.centers[0].0) > 16
                                || f.centers[0].1.abs_diff(t.centers[0].1) > 16
                        }) {
                            return None;
                        }
                        found = Some(t);
                        break;
                    }
                }
            }
        }
        found
    }
}
