//! Silk-like contours in the header share the lake's horizon. All color
//! falls away into the underlying glass before the first interaction.
use super::Pose;
use eframe::egui::{self, Color32 as C, Mesh, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};

pub(super) fn extra(height: f32) -> f32 {
    ((height - 400.) * 0.12 + 29.).clamp(26., 60.)
}

fn rgb(v: u32) -> C {
    C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn fade(c: C, t: f32) -> C {
    c.gamma_multiply(t.clamp(0., 1.))
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn bell(t: f32) -> f32 {
    1. / (1. + t * t * 2.)
}

pub(super) fn paint(ui: &Ui, pose: Pose) {
    let inner = ui.max_rect();
    let inset = if ui.ctx().content_rect().height() <= 600. {
        13.
    } else {
        21.
    };
    let depth = inset + 52. + extra(inner.height() - 52.);
    let region = Rect::from_min_size(
        inner.min - vec2(24., inset - 1.),
        vec2(inner.width() + 48., depth + 30.),
    );
    let mut p = ui.painter().clone();
    p.set_clip_rect(region);
    p.multiply_opacity(pose.page_alpha);
    let dark = ui.visuals().dark_mode;
    let (violet, blue, pink, pearl) = if dark {
        (rgb(0x9688eb), rgb(0x8cdbf2), rgb(0xf3a7cb), rgb(0xffebd6))
    } else {
        (rgb(0x6859bf), rgb(0x4c9fbe), rgb(0xcb6892), rgb(0xfffcf2))
    };
    let left = region.left();
    let w = region.width();
    let span = depth / 130.;
    let top = region.top();
    let at = |x: f32, y: f32| pos2(left + w * x, top + y * span);
    let age = pose.wind_age;
    let wind = (1. - smooth(age / 1.16)) * 0.65;
    if age < 1.16 {
        crate::pacing::animate(ui.ctx());
    }
    let hi = 0.708 + 0.12 * wind;
    // A soft pool of light spans the sheet up to its real rounded border.
    let mut mesh = Mesh::default();
    let n = 36_u32;
    for j in 0..=n {
        let y = (depth + 27.) * j as f32 / n as f32;
        let inset = 21. - (441. - (21. - y).max(0.).powi(2)).sqrt();
        for i in 0..=n {
            let x = i as f32 / n as f32;
            let k = bell((x - hi) / 0.42) * bell((y / span - 76.) / 53.);
            let glow = bell((x - hi) / 0.154) * bell((y / span - 78.) / 32.);
            let shade = if dark {
                violet.lerp_to_gamma(pink, glow * 0.73)
            } else {
                rgb(0xaca2dc).lerp_to_gamma(rgb(0xffd3c9), glow)
            };
            let power = if dark {
                0.25 * k + 0.26 * glow
            } else {
                0.42 * k + 0.56 * glow
            };
            mesh.colored_vertex(
                pos2(left + inset + (w - 2. * inset) * x, top + y),
                fade(shade, power * smooth((depth + 25. - y) / 40.)),
            );
            if i > 0 && j > 0 {
                let a = j * (n + 1) + i;
                mesh.add_triangle(a - n - 2, a - n - 1, a - 1);
                mesh.add_triangle(a - 1, a - n - 1, a);
            }
        }
    }
    p.add(Shape::mesh(mesh));
    // The highlights travel once on entry and then settle. Drawing the glass
    // again does not advance or schedule a second animation.
    let light = at(hi, 59. + wind * 13.);
    for i in 0..13 {
        let t = i as f32 / 13.;
        p.circle_filled(light, span * (17. + t * 28.), fade(pearl, 0.027 * (1. - t)));
    }
    p.circle_filled(light, span * 14., fade(pearl, if dark { 0.92 } else { 1. }));
    let flow = |x: f32, f: f32| {
        let a = wind * (0.74 + 0.16 * f);
        let rise = bell((x - 0.72) / 0.46);
        98. + rise
            * (f * 8.5
                + 11. * (x * 8.8 + f * 1.95 - a).sin()
                + 8. * (x * 14.5 + f * 0.85 + a * 2.).sin())
            + 7. * (x * 6.8 - a).cos()
    };
    for j in 0..=17 {
        let f = j as f32 / 8.5 - 1.;
        let mut mesh = Mesh::default();
        let mut points = Vec::with_capacity(97);
        for i in 0..=96 {
            let x = i as f32 / 96.;
            let v = flow(x, f);
            let here = at(x, v);
            let tone = violet
                .lerp_to_gamma(blue, (0.5 + 0.48 * (x * 8. - f * 0.9).sin()).clamp(0., 1.))
                .lerp_to_gamma(pink, bell((x - hi) / 0.26));
            let energy = (0.3 + 0.7 * smooth(x * 2.3))
                * (0.8 + 0.25 * (i as f32 * 0.20 + j as f32 * 0.65).sin());
            let alpha = if j == 3 || j == 15 { 0.56 } else { 0.18 };
            let tone = tone.lerp_to_gamma(pearl, (0.5 * wind + 0.15) * bell((x - hi) / 0.27));
            mesh.colored_vertex(here, fade(tone, energy * alpha));
            mesh.colored_vertex(here + vec2(0., 1.03), C::TRANSPARENT);
            if i > 0 {
                let b = i * 2;
                mesh.add_triangle(b - 2, b - 1, b);
                mesh.add_triangle(b - 1, b + 1, b);
            }
            if j == 1 || j == 13 {
                points.push(here);
            }
        }
        p.add(Shape::mesh(mesh));
        if !points.is_empty() {
            p.add(Shape::line(
                points,
                Stroke::new(0.85, fade(if j == 1 { blue } else { pink }, 0.46)),
            ));
        }
    }
    let glint = if dark { pearl } else { rgb(0x9766a6) };
    for (x, y, r) in [
        (0.47, 34., 0.75),
        (0.54, 58., 1.9),
        (0.6, 39., 1.),
        (0.74, 27., 0.85),
        (0.78, 29., 1.8),
        (0.815, 58., 1.1),
        (0.89, 76., 0.7),
        (0.57, 30., 0.72),
        (0.39, 68., 0.74),
        (0.51, 77., 0.72),
    ] {
        let c = at(x, y + 7. * wind * (x * 17.).sin());
        if r > 1.5 {
            star(&p, c, r * 1.85, fade(glint, 0.8));
        } else {
            p.circle_filled(c, r, fade(glint, 0.56));
        }
    }
}

fn star(p: &egui::Painter, c: Pos2, size: f32, color: C) {
    let d = size;
    for (a, b) in [
        (vec2(0., d), vec2(d * 0.18, 0.)),
        (vec2(d * 0.77, 0.), vec2(0., d * 0.18)),
    ] {
        p.add(Shape::convex_polygon(
            vec![c + a, c + b, c - a, c - b],
            color,
            Stroke::NONE,
        ));
    }
}
