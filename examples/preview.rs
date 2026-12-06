//! Renders the Control Center's pages and the installer's screens to PNG on any system, so the
//! layout can be checked without Windows. Not part of the Windows program.
//!
//! cargo run --example preview -- cc:PAGE[:open=FIELD] <out.png> <regular font> <bold font> [scale] [samples.csv]
//! cargo run --example preview -- setup:SCREEN <out.png> <regular font> <bold font> [scale]
//!   SCREEN: ready, update, closeapp, working, installed, uninstall, removed, failed
//! cargo run --example preview -- icon <out.png>
//! cargo run --example preview -- ico <out.ico>      (the icon file used by the installer; no fonts)
//! PAGE: overview, guard, games, profile, cpu, sensors, events. FIELD opens a drop-down list
//! (cap, class1cap, target, game, start). The samples CSV (t,temp,watts,throttle,gpu_temp,
//! gpu_load,fps,...) fills the Overview's live readings; without it they show no data.

use fontdue::{Font, FontSettings};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};
use victus::draw::{icon, palette, Align, Cmd, Color, Rect, ICON};
use victus::forms::{game_captions, game_count, preset_index, thermal_describe, Field, ProfileForm};
use victus::policy::auto_profile::{default_auto_profile, AutoProfileConfig};
use victus::policy::cpu_topology::{classify_cores, CpuSetEntry};
use victus::setup_scene::{self, Screen, View};
use victus::ui::{self, Act, Btn, Drop, LiveView, Page, Tone, Ui};

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.0, c.1, c.2, c.3);
    p.anti_alias = true;
    p
}

fn rounded(r: Rect, radius: f32) -> tiny_skia::Path {
    let k = 0.552_284_8 * radius;
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + radius, y0);
    pb.line_to(x1 - radius, y0);
    pb.cubic_to(x1 - radius + k, y0, x1, y0 + radius - k, x1, y0 + radius);
    pb.line_to(x1, y1 - radius);
    pb.cubic_to(x1, y1 - radius + k, x1 - radius + k, y1, x1 - radius, y1);
    pb.line_to(x0 + radius, y1);
    pb.cubic_to(x0 + radius - k, y1, x0, y1 - radius + k, x0, y1 - radius);
    pb.line_to(x0, y0 + radius);
    pb.cubic_to(x0, y0 + radius - k, x0 + radius - k, y0, x0 + radius, y0);
    pb.close();
    pb.finish().unwrap()
}

fn poly(points: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(points.first()?.0, points[0].1);
    for p in &points[1..] {
        pb.line_to(p.0, p.1);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

fn stroke(width: f32, dashed: bool) -> Stroke {
    Stroke {
        width,
        line_cap: if dashed { LineCap::Butt } else { LineCap::Round },
        line_join: LineJoin::Round,
        dash: if dashed { StrokeDash::new(vec![6.0, 4.0], 0.0) } else { None },
        ..Stroke::default()
    }
}

fn text_width(font: &Font, s: &str, size: f32) -> f32 {
    s.chars().map(|ch| font.metrics(ch, size).advance_width).sum()
}

/// Draws one line of text: horizontally aligned, vertically centered in `r`, alpha-blended,
/// cut with "…" when it does not fit (as GDI+ does in the program). Overflow is reported.
#[allow(clippy::too_many_arguments)] // mirrors Cmd::Text's fields
fn draw_text(px: &mut Pixmap, font: &Font, scale: f32, r: Rect, s: &str, size: f32, color: Color, align: Align) {
    let size = size * scale;
    let rw = r.w * scale;
    let mut s = s.to_string();
    if text_width(font, &s, size) > rw + 0.5 {
        eprintln!("text cut to fit its box ({:.0} px): {s:?}", r.w);
        while !s.is_empty() && text_width(font, &format!("{s}…"), size) > rw {
            s.pop();
        }
        s.push('…');
    }
    draw_line(px, font, scale, r.x * scale, r.y * scale, rw, r.h * scale, &s, size, color, align);
}

/// One line of text in a box given in pixels.
#[allow(clippy::too_many_arguments)]
fn draw_line(px: &mut Pixmap, font: &Font, _scale: f32, rx: f32, ry: f32, rw: f32, rh: f32, s: &str, size: f32, color: Color, align: Align) {
    let width = text_width(font, s, size);
    let lm = font.horizontal_line_metrics(size).unwrap();
    let mut x = match align {
        Align::Left => rx,
        Align::Center => rx + (rw - width) / 2.0,
        Align::Right => rx + rw - width,
    };
    let baseline = ry + (rh + lm.ascent + lm.descent) / 2.0;
    let (w, h) = (px.width() as i32, px.height() as i32);
    let data = px.data_mut();
    for ch in s.chars() {
        let (m, bitmap) = font.rasterize(ch, size);
        let gx = (x + m.xmin as f32).round() as i32;
        let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
        for yy in 0..m.height as i32 {
            for xx in 0..m.width as i32 {
                let (dx, dy) = (gx + xx, gy + yy);
                if dx < 0 || dy < 0 || dx >= w || dy >= h {
                    continue;
                }
                let a = bitmap[(yy * m.width as i32 + xx) as usize] as f32 / 255.0 * color.3 as f32 / 255.0;
                let i = ((dy * w + dx) * 4) as usize;
                for (k, c) in [color.0, color.1, color.2].into_iter().enumerate() {
                    data[i + k] = (c as f32 * a + data[i + k] as f32 * (1.0 - a)).round() as u8;
                }
                data[i + 3] = (255.0 * a + data[i + 3] as f32 * (1.0 - a)).round() as u8;
            }
        }
        x += m.advance_width;
    }
}

/// Wrapped text from the top left of `r`, as GDI+ lays it out; lines that do not fit are
/// dropped and reported.
#[allow(clippy::too_many_arguments)]
fn draw_para(px: &mut Pixmap, font: &Font, scale: f32, r: Rect, s: &str, size: f32, color: Color) {
    let size_px = size * scale;
    let line_h = size_px * 1.36;
    let max_w = r.w * scale;
    let mut lines: Vec<String> = Vec::new();
    for para in s.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if text_width(font, &trial, size_px) <= max_w || cur.is_empty() {
                cur = trial;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            }
        }
        lines.push(cur);
    }
    let fit = ((r.h * scale) / line_h).floor() as usize;
    if lines.len() > fit {
        eprintln!("paragraph needs {} lines, {} fit ({:.0} px high): {s:?}", lines.len(), fit, r.h);
    }
    for (k, l) in lines.iter().take(fit).enumerate() {
        draw_line(px, font, scale, r.x * scale, r.y * scale + k as f32 * line_h, max_w, line_h, l, size_px, color, Align::Left);
    }
}

fn render(cmds: &[Cmd], fonts: (&Font, &Font), scale: f32, size: (f32, f32)) -> Pixmap {
    let mut px = Pixmap::new((size.0 * scale) as u32, (size.1 * scale) as u32).unwrap();
    draw(&mut px, cmds, Some(fonts), scale, 0.0);
    px
}

/// Draws commands; text needs fonts (the icon has none).
fn draw(px: &mut Pixmap, cmds: &[Cmd], fonts: Option<(&Font, &Font)>, scale: f32, dx: f32) {
    let t = Transform::from_scale(scale, scale).post_translate(dx, 0.0);
    for c in cmds {
        match c {
            Cmd::Fill { r, radius, color } => {
                let path = if *radius > 0.0 { rounded(*r, *radius) } else { PathBuilder::from_rect(tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h).unwrap()) };
                px.fill_path(&path, &paint(*color), FillRule::Winding, t, None);
            }
            Cmd::Line { from, to, width, color, dashed } => {
                if let Some(p) = poly(&[*from, *to], false) {
                    px.stroke_path(&p, &paint(*color), &stroke(*width, *dashed), t, None);
                }
            }
            Cmd::Polyline { points, width, color } => {
                if let Some(p) = poly(points, false) {
                    px.stroke_path(&p, &paint(*color), &stroke(*width, false), t, None);
                }
            }
            Cmd::Polygon { points, color } => {
                if let Some(p) = poly(points, true) {
                    px.fill_path(&p, &paint(*color), FillRule::Winding, t, None);
                }
            }
            Cmd::Arc { center, radius, start, sweep, width, color } => {
                let n = (sweep.abs() / 2.0).ceil().max(2.0) as usize;
                let pts: Vec<(f32, f32)> = (0..=n)
                    .map(|i| {
                        let a = (start + sweep * i as f32 / n as f32).to_radians();
                        (center.0 + radius * a.cos(), center.1 + radius * a.sin())
                    })
                    .collect();
                if let Some(p) = poly(&pts, false) {
                    px.stroke_path(&p, &paint(*color), &stroke(*width, false), t, None);
                }
            }
            Cmd::Circle { center, radius, color } => {
                if let Some(p) = PathBuilder::from_circle(center.0, center.1, *radius) {
                    px.fill_path(&p, &paint(*color), FillRule::Winding, t, None);
                }
            }
            Cmd::Text { r, text, size, bold: b, color, align } => {
                let (regular, bold) = fonts.expect("text needs fonts");
                draw_text(px, if *b { bold } else { regular }, scale, *r, text, *size, *color, *align);
            }
            Cmd::Stroke { r, radius, width, color } => {
                let path = rounded(Rect { x: r.x + width / 2.0, y: r.y + width / 2.0, w: r.w - width, h: r.h - width }, radius - width / 2.0);
                px.stroke_path(&path, &paint(*color), &stroke(*width, false), t, None);
            }
            Cmd::Para { r, text, size, bold: b, color } => {
                let (regular, bold) = fonts.expect("text needs fonts");
                draw_para(px, if *b { bold } else { regular }, scale, *r, text, *size, *color);
            }
        }
    }
}

/// A Windows .ico with the icon at the sizes Windows asks for: 32-bit BMP entries up to 64 px
/// (straight alpha, empty AND mask) and a PNG entry at 256 px. Deterministic output.
fn write_ico(path: &str) {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &n in &sizes {
        let mut px = Pixmap::new(n, n).unwrap();
        draw(&mut px, &icon(), None, n as f32 / ICON, 0.0);
        if n == 256 {
            images.push(px.encode_png().expect("png"));
            continue;
        }
        let mask_row = (n as usize).div_ceil(32) * 4;
        let mut b = Vec::new();
        for v in [40u32, n, n * 2] {
            b.extend_from_slice(&v.to_le_bytes()); // header size, width, height (XOR + AND)
        }
        b.extend_from_slice(&1u16.to_le_bytes()); // planes
        b.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        b.extend_from_slice(&[0u8; 24]); // BI_RGB, size and resolution left at 0, no palette
        for y in (0..n).rev() {
            for x in 0..n {
                let c = px.pixel(x, y).unwrap().demultiply();
                b.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
            }
        }
        b.extend(std::iter::repeat_n(0u8, mask_row * n as usize));
        images.push(b);
    }
    let mut ico = Vec::new();
    for v in [0u16, 1, sizes.len() as u16] {
        ico.extend_from_slice(&v.to_le_bytes());
    }
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&n, img) in sizes.iter().zip(&images) {
        let d = if n == 256 { 0 } else { n as u8 };
        ico.extend_from_slice(&[d, d, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend_from_slice(img);
    }
    std::fs::write(path, ico).expect("write ico");
}

fn setup_screen(name: &str) -> Screen {
    match name {
        "ready" => Screen::Ready { installed: None },
        "update" => Screen::Ready { installed: Some("11.11.3".into()) },
        "closeapp" => Screen::CloseApp { uninstall: false },
        "working" => Screen::Working { uninstall: false },
        "installed" => Screen::Installed,
        "uninstall" => Screen::ConfirmUninstall,
        "removed" => Screen::Removed { reboot: true },
        "failed" => Screen::Failed {
            uninstall: false,
            message: "Recovery state exists in V11. Restore the mouse in that version before continuing.\nC:\\Users\\Sam\\AppData\\Local\\VictusPointerGuardV11\\pending.json".into(),
        },
        other => panic!("unknown screen {other}"),
    }
}

/// The i7-13700H layout Windows reports: 6 P-cores with 2 threads, 8 E-cores with 1.
fn i7_cores() -> Vec<CpuSetEntry> {
    let mut v = Vec::new();
    for core in 0..6u8 {
        for _ in 0..2 {
            v.push(CpuSetEntry { group: 0, core, class: 1 });
        }
    }
    for core in 6..14u8 {
        v.push(CpuSetEntry { group: 0, core, class: 0 });
    }
    v
}

/// Realistic contents for the Control Center: the user's settings (2026-12-03), a gaming
/// session on the adaptive engine, and readings from a real session when a CSV is given.
fn demo_view(page: Page, csv: Option<&str>) -> ui::View {
    let types = classify_cores(&i7_cores());
    let global = AutoProfileConfig { cap: 3500, adaptive: true, target_temp: 78, floor: 2800, ..default_auto_profile() };
    let names: Vec<String> = ["farcry5.exe", "ittakestwo.exe", "rdr2.exe", "re8.exe", "thewolfamongus.exe"].iter().map(|s| s.to_string()).collect();
    let mut profiles = std::collections::BTreeMap::new();
    profiles.insert("rdr2.exe".to_string(), AutoProfileConfig { cap: 3400, ..global });
    let gaming = page != Page::Guard;
    let applied = if gaming { [3200, 3200, 2] } else { [0, 0, 2] };
    let mut live = LiveView { now: 1_795_868_820, target: Some(78), cap: "3.2 GHz".into(), cap_note: "P-cores ≤ 3.19 · E-cores ≤ 3.19 GHz".into(), ..Default::default() };
    match csv {
        Some(path) => {
            let text = std::fs::read_to_string(path).expect("samples file");
            let rows: Vec<Vec<String>> = text.lines().skip(1).map(|l| l.split(',').map(str::to_string).collect()).collect();
            let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
            for r in &rows {
                live.points.push((r[0].parse().unwrap(), num(&r[1]).unwrap_or(0.0), r[3] == "1"));
            }
            let last = rows.last().unwrap();
            live.now = last[0].parse().unwrap();
            let recent: Vec<f64> = live.points.iter().filter(|p| p.0 > live.now - 20).map(|p| p.1).collect();
            live.avg = Some(recent.iter().sum::<f64>() / recent.len() as f64);
            live.temp = num(&last[1]);
            live.watts = num(&last[2]);
            live.gpu = num(&last[4]);
            live.gpu_load = num(&last[5]);
            live.fps = num(&last[6]);
            live.fps_note = "PresentMon in HWiNFO".into();
            live.source = "HWiNFO · live, read every 2 s while this window is open".into();
        }
        None => live.note = "No live data: HWiNFO is not running (readings are taken only while this window is open)".into(),
    }
    let form = ProfileForm::show(&global);
    ui::View {
        version: env!("CARGO_PKG_VERSION").into(),
        guard_word: if page == Page::Guard { "Armed".into() } else { "Ready".into() },
        guard_tone: if page == Page::Guard { Tone::Busy } else { Tone::Good },
        guard_state: if page == Page::Guard {
            "Guard armed. Only Ctrl+Alt+F9 or Ctrl+Alt+F12 wakes the screen; keys and the touchpad do nothing while it is off.".into()
        } else {
            "Ready: 1 external USB mouse interface(s) detected automatically. No selection needed.".into()
        },
        guard_active: page == Page::Guard,
        devices: vec![r"HID\VID_046D&PID_C539&MI_01&COL01\8&2C8F3B1A&0&0000".into()],
        keep_awake: true,
        wake_shortcut: true,
        auto_sleep: true,
        hotkeys_ok: true,
        auto_cpu: true,
        auto_message: if gaming { "Auto: rdr2.exe -> 3.4 GHz / boost 2".into() } else { "Auto ready: no listed game. No settings changed.".into() },
        sensor_status: if gaming {
            "Cap 3.2 GHz | CPU 79 °C, average 78.4 | throttling 0% | 24.9 W | GPU 70 °C | FPS 87 (PresentMon follows rdr2.exe)".into()
        } else {
            "Idle | sensor polling off".into()
        },
        session: if gaming { "rdr2.exe · 3.2 GHz".into() } else { String::new() },
        game_count: game_count(names.len()),
        games: game_captions(&names, &profiles),
        selected_game: Some(2),
        selected_note: "Has its own profile: 3.4 GHz cap, boost Aggressive, adaptive target 78 °C (minimum 2800 MHz). Other games use the global profile.".into(),
        form,
        types: types.clone(),
        profile_status: "Editing global profile. Changes apply next game session.".into(),
        preview: form.preview(&types).unwrap_or_default(),
        cpu_title: if gaming { "Game session · 3.2 GHz".into() } else { String::new() },
        thermal_text: thermal_describe(&types, applied),
        preset: preset_index(applied),
        processor: format!("Processor: {}", types.describe()),
        hwinfo_path: r"C:\Users\Sam\Downloads\hwi_860\HWiNFO64.exe".into(),
        hwinfo_note: "Found automatically (the copy that was running). Start mode: With games.".into(),
        hwinfo_start: 1,
        check_note: "Last check 21:04: HWiNFO data usable; Windows sensor not calibrated yet.".into(),
        calibration: "Not calibrated yet. The program learns how a Windows thermal zone follows the CPU during adaptive sessions with HWiNFO running; afterwards the engine can work without HWiNFO.".into(),
        live,
        events: (0..40)
            .map(|k| format!("2026-12-04T21:{:02}:{:02}+03:00 Adaptive change: 3400 -> 3300 MHz (above target) | CPU 81 C, 20 s average 79.2 C, throttling 0% | package 26.1 W | source HWiNFO", k / 2, (k * 7) % 60))
            .collect(),
    }
}

fn page_by_name(name: &str) -> Page {
    match name {
        "overview" => Page::Overview,
        "guard" => Page::Guard,
        "games" => Page::Games,
        "profile" => Page::Profile,
        "cpu" => Page::Cpu,
        "sensors" => Page::Sensors,
        "events" => Page::Events,
        other => panic!("unknown page {other}"),
    }
}

fn drop_by_name(name: &str) -> Drop {
    match name {
        "cap" => Drop::Field(Field::Cap),
        "class1cap" => Drop::Field(Field::Class1Cap),
        "target" => Drop::Field(Field::Target),
        "start" => Drop::Field(Field::HwinfoStart),
        "game" => Drop::Game,
        other => panic!("unknown list {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "ico" {
        write_ico(&args[2]);
        println!("wrote {}", args[2]);
        return;
    }
    if args.len() == 3 && args[1] == "icon" {
        // 16, 24, 32 and 48 px side by side on the dark background, then the 256 px master.
        let mut px = Pixmap::new(16 + 24 + 32 + 48 + 256 + 6 * 12, 256 + 24).unwrap();
        px.fill(tiny_skia::Color::from_rgba8(palette::BG.0, palette::BG.1, palette::BG.2, 255));
        let mut x = 12.0;
        for size in [16.0, 24.0, 32.0, 48.0, 256.0] {
            draw(&mut px, &icon(), None, size / ICON, x);
            x += size + 12.0;
        }
        px.save_png(&args[2]).expect("write png");
        return;
    }
    if args.len() < 5 {
        eprintln!("usage: preview <cc:PAGE[:open=LIST]|setup:SCREEN> <out.png> <regular font> <bold font> [scale] [samples.csv]");
        std::process::exit(2);
    }
    let font = |p: &str| Font::from_bytes(std::fs::read(p).expect("font file"), FontSettings::default()).expect("font");
    let (regular, bold) = (font(&args[3]), font(&args[4]));
    let scale: f32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if let Some(name) = args[1].strip_prefix("setup:") {
        let screen = setup_screen(name);
        let folder = r"C:\Program Files\Victus Pointer Guard";
        let hover = (name == "ready").then_some(setup_scene::Action::Primary);
        let ui = setup_scene::build(&View { screen: &screen, folder, startup: true, hover, pressed: None });
        render(&ui.cmds, (&regular, &bold), scale, (setup_scene::WIDTH, setup_scene::HEIGHT)).save_png(&args[2]).expect("write png");
        println!("wrote {}", args[2]);
        return;
    }
    let Some(spec) = args[1].strip_prefix("cc:") else {
        eprintln!("unknown mode {}", args[1]);
        std::process::exit(2);
    };
    let mut parts = spec.split(':');
    let page = page_by_name(parts.next().unwrap());
    let open = parts.next().and_then(|o| o.strip_prefix("open=")).map(drop_by_name);
    let view = demo_view(page, args.get(6).map(String::as_str));
    let hover = match page {
        Page::Guard => Some(Act::Btn(Btn::Wake)),
        _ => None,
    };
    let state = Ui { page: Some(page), open, hover, ..Default::default() };
    let frame = ui::build(&view, &state);
    render(&frame.cmds, (&regular, &bold), scale, (ui::WIDTH, ui::HEIGHT)).save_png(&args[2]).expect("write png");
    println!("wrote {}", args[2]);
}
