//! Draws the scene's commands with GDI+ (the flat API that ships with every Windows), scaled
//! to fit the window and centred. Fonts: Segoe UI, or the system's sans serif if it is missing.

use crate::draw::{self, Align, Cmd, Color, Rect};
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, PrivateExtractIconsW, DI_NORMAL, HICON};

/// GDI+ PixelFormat32bppARGB (not defined by windows-sys).
const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

pub struct Gdip {
    token: usize,
    family: *mut GpFontFamily,
    /// The family came from GdipCreateFontFamilyFromName and is ours to delete.
    family_owned: bool,
    format: *mut GpStringFormat,
    line_flags: i32,
    para_flags: i32,
    /// Wrapped text: top left, whole lines only.
    para: *mut GpStringFormat,
    /// Fonts by (pixel size bits, bold); cleared when it grows (window resized often).
    fonts: HashMap<(u32, bool), *mut GpFont>,
    /// Program icons by (file, pixel size); null when the file has none.
    icons: HashMap<(String, i32), HICON>,
}

fn argb(c: Color) -> u32 {
    (c.3 as u32) << 24 | (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32
}

impl Gdip {
    pub fn start() -> Option<Gdip> {
        unsafe {
            let input = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
            let mut token = 0usize;
            if GdiplusStartup(&mut token, &input, null_mut()) != Ok {
                return None;
            }
            let name = crate::win::sys::wide("Segoe UI");
            let mut family = null_mut();
            let mut family_owned = true;
            if GdipCreateFontFamilyFromName(name.as_ptr(), null_mut(), &mut family) != Ok || family.is_null() {
                family_owned = false;
                if GdipGetGenericFontFamilySansSerif(&mut family) != Ok || family.is_null() {
                    GdiplusShutdown(token);
                    return None;
                }
            }
            // Typographic format: no extra padding around the text; one line, never wrapped.
            let mut generic = null_mut();
            let mut format = null_mut();
            if GdipStringFormatGetGenericTypographic(&mut generic) != Ok || GdipCloneStringFormat(generic, &mut format) != Ok {
                GdiplusShutdown(token);
                return None;
            }
            let mut flags = 0i32;
            GdipGetStringFormatFlags(format, &mut flags);
            GdipSetStringFormatFlags(format, flags | StringFormatFlagsNoWrap);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            let mut para = null_mut();
            if GdipCloneStringFormat(generic, &mut para) != Ok {
                GdipDeleteStringFormat(format);
                GdiplusShutdown(token);
                return None;
            }
            let mut pflags = 0i32;
            GdipGetStringFormatFlags(para, &mut pflags);
            GdipSetStringFormatFlags(para, pflags | StringFormatFlagsLineLimit);
            GdipSetStringFormatLineAlign(para, StringAlignmentNear);
            GdipSetStringFormatAlign(para, StringAlignmentNear);
            GdipSetStringFormatTrimming(para, StringTrimmingWord);
            Some(Gdip { token, family, family_owned, format, para, line_flags:flags|StringFormatFlagsNoWrap, para_flags:pflags|StringFormatFlagsLineLimit, fonts: HashMap::new(), icons: HashMap::new() })
        }
    }

    unsafe fn font(&mut self, px: f32, bold: bool) -> *mut GpFont {
        let key = (px.to_bits(), bold);
        if let Some(&f) = self.fonts.get(&key) {
            return f;
        }
        if self.fonts.len() > 64 {
            self.clear_fonts();
        }
        let mut f = null_mut();
        let style = if bold { FontStyleBold } else { FontStyleRegular };
        if GdipCreateFont(self.family, px, style, UnitPixel, &mut f) != Ok {
            return null_mut();
        }
        self.fonts.insert(key, f);
        f
    }

    unsafe fn program_icon(&mut self, path: &str, px: i32) -> HICON {
        let key = (path.to_string(), px);
        if let Some(&icon) = self.icons.get(&key) {
            return icon;
        }
        if self.icons.len() > 128 {
            self.clear_icons();
        }
        let mut icon = null_mut();
        let mut file = [0u16; 260];
        let name = crate::win::sys::wide(path);
        if name.len() <= file.len() {
            file[..name.len()].copy_from_slice(&name);
            PrivateExtractIconsW(file.as_ptr(), 0, px, px, &mut icon, null_mut(), 1, 0);
        }
        self.icons.insert(key, icon);
        icon
    }

    unsafe fn clear_icons(&mut self) {
        for (_, icon) in self.icons.drain() {
            if !icon.is_null() {
                DestroyIcon(icon);
            }
        }
    }

    unsafe fn clear_fonts(&mut self) {
        for (_, f) in self.fonts.drain() {
            GdipDeleteFont(f);
        }
    }

    unsafe fn setup(g: *mut GpGraphics) {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetCompositingQuality(g, CompositingQualityHighQuality);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
    }

    /// Draws commands laid out in a `size` logical space (any window, such as the installer's),
    /// scaled to fit `w` × `h` and centred. Returns (scale, x offset, y offset) for mapping
    /// mouse positions back to logical coordinates.
    pub fn draw_fit(&mut self, hdc: HDC, w: i32, h: i32, size: (f32, f32), cmds: &[Cmd]) -> (f32, f32, f32) {
        let s = (w as f32 / size.0).min(h as f32 / size.1);
        let (ox, oy) = ((w as f32 - size.0 * s) / 2.0, (h as f32 - size.1 * s) / 2.0);
        unsafe {
            let mut g = null_mut();
            if GdipCreateFromHDC(hdc, &mut g) != Ok {
                return (s, ox, oy);
            }
            Self::setup(g);
            GdipGraphicsClear(g, argb(draw::palette::BG));
            for c in cmds {
                self.draw(g, c, s, ox, oy);
            }
            GdipDeleteGraphics(g);
        }
        (s, ox, oy)
    }

    /// Renders the scene's icon at `px` × `px` with transparency.
    pub fn icon(&mut self, px: i32) -> HICON {
        unsafe {
            let mut bmp = null_mut();
            if GdipCreateBitmapFromScan0(px, px, 0, PIXEL_FORMAT_32BPP_ARGB, null(), &mut bmp) != Ok {
                return null_mut();
            }
            let mut g = null_mut();
            if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g) == Ok {
                Self::setup(g);
                GdipGraphicsClear(g, 0);
                let s = px as f32 / draw::ICON;
                for c in draw::icon() {
                    self.draw(g, &c, s, 0.0, 0.0);
                }
                GdipDeleteGraphics(g);
            }
            let mut icon = null_mut();
            if GdipCreateHICONFromBitmap(bmp, &mut icon) != Ok {
                icon = null_mut();
            }
            GdipDisposeImage(bmp as *mut GpImage);
            icon
        }
    }

    unsafe fn draw(&mut self, g: *mut GpGraphics, c: &Cmd, s: f32, ox: f32, oy: f32) {
        let pt = |(x, y): (f32, f32)| PointF { X: ox + x * s, Y: oy + y * s };
        let sr = |r: &Rect| RectF { X: ox + r.x * s, Y: oy + r.y * s, Width: r.w * s, Height: r.h * s };
        match c {
            Cmd::Fill { r, radius, color } => {
                let b = brush(*color);
                let r = sr(r);
                if *radius > 0.0 {
                    let path = rounded(r, radius * s);
                    if !path.is_null() {
                        GdipFillPath(g, b, path);
                        GdipDeletePath(path);
                    }
                } else {
                    GdipFillRectangle(g, b, r.X, r.Y, r.Width, r.Height);
                }
                GdipDeleteBrush(b);
            }
            Cmd::Line { from, to, width, color, dashed } => {
                let p = pen(*color, width * s, *dashed);
                let (a, b) = (pt(*from), pt(*to));
                GdipDrawLine(g, p, a.X, a.Y, b.X, b.Y);
                GdipDeletePen(p);
            }
            Cmd::Polyline { points, width, color } if points.len() >= 2 => {
                let p = pen(*color, width * s, false);
                let v: Vec<PointF> = points.iter().map(|&q| pt(q)).collect();
                GdipDrawLines(g, p, v.as_ptr(), v.len() as i32);
                GdipDeletePen(p);
            }
            Cmd::Polygon { points, color } if points.len() >= 3 => {
                let b = brush(*color);
                let v: Vec<PointF> = points.iter().map(|&q| pt(q)).collect();
                GdipFillPolygon(g, b, v.as_ptr(), v.len() as i32, FillModeAlternate);
                GdipDeleteBrush(b);
            }
            Cmd::Arc { center, radius, start, sweep, width, color } => {
                let p = pen(*color, width * s, false);
                let c = pt(*center);
                let r = radius * s;
                GdipDrawArc(g, p, c.X - r, c.Y - r, 2.0 * r, 2.0 * r, *start, *sweep);
                GdipDeletePen(p);
            }
            Cmd::Circle { center, radius, color } => {
                let b = brush(*color);
                let c = pt(*center);
                let r = radius * s;
                GdipFillEllipse(g, b, c.X - r, c.Y - r, 2.0 * r, 2.0 * r);
                GdipDeleteBrush(b);
            }
            Cmd::Text { r, text, size, bold, color, align } => {
                let font = self.font(size * s, *bold);
                if font.is_null() {
                    return;
                }
                let rtl = crate::arabic::contains_arabic(text);
                let flags = if rtl {
                    (self.line_flags | StringFormatFlagsDirectionRightToLeft) & !StringFormatFlagsNoFontFallback
                } else {self.line_flags};
                GdipSetStringFormatFlags(self.format,flags);
                // Near is the physical right edge in RTL. Keep the logical
                // string intact for shaping, including embedded Latin units.
                let a = match (align,rtl) {
                    (Align::Center,_)=>StringAlignmentCenter,
                    (Align::Left,false)|(Align::Right,true)=>StringAlignmentNear,
                    _=>StringAlignmentFar
                };
                GdipSetStringFormatAlign(self.format, a);
                let w: Vec<u16> = text.encode_utf16().collect();
                let b = brush(*color);
                let rect = sr(r);
                GdipDrawString(g, w.as_ptr(), w.len() as i32, font, &rect, self.format, b);
                GdipDeleteBrush(b);
            }
            Cmd::Para { r, text, size, bold, color } => {
                let flags=if crate::arabic::contains_arabic(text){
                    (self.para_flags | StringFormatFlagsDirectionRightToLeft) & !StringFormatFlagsNoFontFallback
                } else {self.para_flags};
                GdipSetStringFormatFlags(self.para,flags);
                let font = self.font(size * s, *bold);
                if font.is_null() {
                    return;
                }
                let w: Vec<u16> = text.encode_utf16().collect();
                let b = brush(*color);
                let rect = sr(r);
                GdipDrawString(g, w.as_ptr(), w.len() as i32, font, &rect, self.para, b);
                GdipDeleteBrush(b);
            }
            Cmd::Stroke { r, radius, width, color } => {
                let p = pen(*color, width * s, false);
                let half = width * s / 2.0;
                let mut q = sr(r);
                q = RectF { X: q.X + half, Y: q.Y + half, Width: q.Width - 2.0 * half, Height: q.Height - 2.0 * half };
                let path = rounded(q, (radius * s - half).max(0.5));
                if !path.is_null() {
                    GdipDrawPath(g, p, path);
                    GdipDeletePath(path);
                }
                GdipDeletePen(p);
            }
            Cmd::Icon { r, path } => {
                let q = sr(r);
                let px = q.Width.round() as i32;
                let icon = self.program_icon(path, px);
                let mut hdc = null_mut();
                if !icon.is_null() && GdipGetDC(g, &mut hdc) == Ok {
                    DrawIconEx(hdc, q.X.round() as i32, q.Y.round() as i32, icon, px, px, 0, null_mut(), DI_NORMAL);
                    GdipReleaseDC(g, hdc);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Gdip {
    fn drop(&mut self) {
        unsafe {
            self.clear_fonts();
            self.clear_icons();
            GdipDeleteStringFormat(self.format);
            GdipDeleteStringFormat(self.para);
            if self.family_owned {
                GdipDeleteFontFamily(self.family);
            }
            GdiplusShutdown(self.token);
        }
    }
}

unsafe fn brush(c: Color) -> *mut GpBrush {
    let mut b = null_mut();
    GdipCreateSolidFill(argb(c), &mut b);
    b as *mut GpBrush
}

unsafe fn pen(c: Color, width: f32, dashed: bool) -> *mut GpPen {
    let mut p = null_mut();
    GdipCreatePen1(argb(c), width, UnitPixel, &mut p);
    if dashed {
        // Dash lengths are in pen widths: 6 on, 4 off at 1.5 px.
        let dash = [4.0f32, 2.67];
        GdipSetPenDashArray(p, dash.as_ptr(), 2);
    } else {
        GdipSetPenStartCap(p, LineCapRound);
        GdipSetPenEndCap(p, LineCapRound);
    }
    GdipSetPenLineJoin(p, LineJoinRound);
    p
}

unsafe fn rounded(r: RectF, radius: f32) -> *mut GpPath {
    let mut path = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != Ok {
        return null_mut();
    }
    let d = (2.0 * radius).min(r.Width).min(r.Height);
    GdipAddPathArc(path, r.X, r.Y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, r.X + r.Width - d, r.Y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, r.X + r.Width - d, r.Y + r.Height - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, r.X, r.Y + r.Height - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}
