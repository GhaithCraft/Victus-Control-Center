//! Original vector scenery. Everything here is decorative and independent of sensor data.
use super::*;

/// Twilight pass, in a local 600 × 196 space. Keep text on the dark half.
pub(super) fn horizon(p: &mut P, r: Rect) {
    let x = |a: f32| r.x + a * r.w / 600.;
    let y = |b: f32| r.y + b * r.h / 196.;
    let k = r.h / 196.;
    let ink = Color::hex(0x181B3A);
    p.fill(r, 13., ink);
    let poly = |p: &mut P, pts: &[(f32, f32)], color: u32| {
        p.c.push(Cmd::Polygon { points: pts.iter().map(|&(a, b)| (x(a), y(b))).collect(), color: Color::hex(color) })
    };
    let line = |p: &mut P, a: f32, b: f32, c: f32, d: f32, w: f32, color: Color| {
        p.c.push(Cmd::Line { from: (x(a), y(b)), to: (x(c), y(d)), width: w * k, color, dashed: false })
    };
    // Receding planes of sky, stars and a striped sunset.
    poly(p, &[(201., 0.), (582., 0.), (599., 19.), (599., 148.), (330., 148.)], 0x282658);
    poly(p, &[(275., 0.), (583., 0.), (599., 18.), (599., 124.), (384., 151.)], 0x342B70);
    poly(p, &[(350., 0.), (580., 0.), (599., 19.), (599., 125.), (434., 149.)], 0x433787);
    for (i, col) in [0x504294, 0x644DAA, 0x805EC0, 0xA674D0, 0xD98ACA, 0xFFABBD].into_iter().enumerate() {
        let t = i as f32;
        poly(p, &[(288. + t * 8., 101. + t * 5.), (486., 27. + t * 15.), (599., 39. + t * 12.), (599., 153.), (321., 153.)], col);
    }
    for i in 0..39 {
        let a = 252. + ((i * 131) % 323) as f32;
        let b = 8. + ((i * i * 17 + i * 13) % 75) as f32;
        p.c.push(Cmd::Circle {
            center: (x(a), y(b)),
            radius: if i % 8 == 0 { 1.25 * k } else { 0.72 * k },
            color: TEXT.alpha(if i % 3 == 0 { 225 } else { 125 }),
        });
    }
    for (a, b) in [(389., 29.), (536., 38.), (361., 61.)] {
        line(p, a - 2.5, b, a + 2.5, b, 1., ACCENT);
        line(p, a, b - 3., a, b + 3., 1., TEXT);
    }
    line(p, 403., 40., 454., 9., 1., TEXT.alpha(125));
    line(p, 403., 40., 416., 32., 1.6, TEXT);
    for (rad, col) in [(67., 0xFFA5DA), (55., 0xFFD0E1), (44., 0xFFBDD6)] {
        p.c.push(Cmd::Circle { center: (x(483.), y(81.)), radius: rad * k, color: Color::hex(col).alpha(36) });
    }
    p.c.push(Cmd::Circle { center: (x(483.), y(81.)), radius: 39. * k, color: Color::hex(0xFFE2C0) });
    for (j, w) in [37., 38., 38., 37., 34.].into_iter().enumerate() {
        let b = 76. + j as f32 * 7.;
        line(p, 483. - w, b, 483. + w, b, 1.1 + j as f32 * 0.75, Color::hex(0xFF91B8));
    }
    poly(
        p,
        &[
            (277., 140.),
            (365., 66.),
            (415., 106.),
            (444., 88.),
            (477., 113.),
            (527., 71.),
            (550., 87.),
            (599., 51.),
            (599., 171.),
            (281., 171.),
        ],
        0x6751A2,
    );
    poly(p, &[(365., 66.), (416., 106.), (398., 98.), (380., 91.), (387., 102.)], 0xC285D9);
    poly(p, &[(527., 71.), (477., 113.), (500., 105.), (511., 92.), (510., 98.)], 0xFAC2E6);
    poly(
        p,
        &[
            (258., 133.),
            (315., 81.),
            (375., 116.),
            (406., 91.),
            (466., 128.),
            (498., 116.),
            (571., 53.),
            (599., 72.),
            (599., 176.),
            (279., 176.),
        ],
        0x382F77,
    );
    poly(p, &[(571., 53.), (498., 116.), (531., 103.), (553., 77.), (548., 92.)], 0x9D7BE4);
    poly(p, &[(407., 91.), (466., 128.), (439., 120.), (421., 106.)], 0x9073D4);
    poly(
        p,
        &[
            (290., 167.),
            (351., 112.),
            (400., 128.),
            (432., 118.),
            (456., 130.),
            (509., 123.),
            (579., 91.),
            (599., 97.),
            (599., 173.),
            (290., 182.),
        ],
        0x252354,
    );
    // Converging ribbons and glowing lane markings.
    poly(p, &[(241., 196.), (407., 149.), (467., 129.), (496., 146.), (587., 196.)], 0x101730);
    for (a, b, col) in
        [(279., 164f32, 0x5C47B0), (340., 177., 0x7E65F1), (398., 134., 0x85E6FF), (533., 134., 0xFA91C4), (579., 162., 0xB05DBD)]
    {
        let end = if a < 467. { 463. } else { 470. };
        poly(p, &[(a, 196.), (a + (end - a) * 0.73, b.min(159.)), (end, 129.), (a + 6., 196.)], col);
    }
    poly(p, &[(457., 191.), (464., 159.), (467., 155.), (466., 191.)], 0xD8EFFF);
    poly(p, &[(465., 147.), (467., 137.), (468., 147.)], 0xD8EFFF);
    // Foreground ridges with conifer silhouettes.
    poly(p, &[(14., 196.), (175., 126.), (298., 113.), (363., 146.), (400., 148.), (307., 196.)], 0x161B36);
    poly(p, &[(496., 140.), (554., 127.), (599., 100.), (599., 177.), (582., 196.), (575., 196.)], 0x10162F);
    for (a, b, h) in [
        (296., 137., 47.),
        (327., 148., 29.),
        (341., 148., 52.),
        (354., 153., 36.),
        (363., 158., 40.),
        (377., 154., 23.),
        (546., 141., 22.),
        (557., 137., 40.),
        (576., 135., 62.),
        (584., 131., 30.),
    ] {
        let w = h * 0.22;
        poly(
            p,
            &[
                (a, b - h),
                (a + w * 0.67, b - h * 0.48),
                (a + w * 0.35, b - h * 0.5),
                (a + w, b),
                (a - w, b),
                (a - w * 0.35, b - h * 0.5),
                (a - w * 0.67, b - h * 0.48),
            ],
            0x10162F,
        );
    }
    for j in 0..16 {
        let a = 130. + j as f32 * 12.;
        p.fill(rect(x(a), y(0.), x(a + 12.5) - x(a), r.h), 0., ink.alpha(255 - j * 16));
    }
    p.stroke(r, 13., CAP.alpha(72));
}
/// Color and angular emblem are stable across sorting, selection and language changes.
pub(super) fn emblem(p: &mut P, x: f32, y: f32, name: &str) {
    let n = name.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    let tint = [ACCENT, CAP, COOL, Color::hex(0xFF99BB), Color::hex(0xFFAE75), Color::hex(0x8DA8FF)][n % 6];
    p.fill(rect(x, y, 35., 35.), 9., tint.alpha(31));
    let shape = |p: &mut P, pts: &[(f32, f32)], color| {
        p.c.push(Cmd::Polygon { points: pts.iter().map(|&(a, b)| (x + a, y + b)).collect(), color })
    };
    match (n / 7) % 4 {
        0 => {
            shape(p, &[(8., 8.), (16., 8.), (23., 26.), (17., 26.)], tint);
            shape(p, &[(20., 8.), (28., 8.), (23., 19.)], tint.alpha(180));
        }
        1 => {
            shape(p, &[(6., 23.), (15., 9.), (24., 23.)], tint);
            shape(p, &[(16., 25.), (23., 14.), (30., 25.)], tint.alpha(160));
        }
        2 => {
            shape(p, &[(9., 8.), (26., 8.), (26., 18.), (17., 28.), (9., 18.)], tint.alpha(130));
            shape(p, &[(12., 11.), (23., 11.), (17., 22.)], tint);
        }
        _ => {
            shape(p, &[(18., 5.), (10., 19.), (17., 19.), (14., 30.), (26., 14.), (19., 14.), (24., 5.)], tint);
        }
    }
}
