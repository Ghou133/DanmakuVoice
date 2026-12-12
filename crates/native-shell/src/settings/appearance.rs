//! Three little windows onto the lake. The entire swatch and its caption
//! share one focus/hit target, including at the narrow drawer width.
use crate::settings_ui::Ink;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Response, Stroke, Ui, vec2};

fn sky(p: &Painter, c: Pos2, day: bool, dim: f32, offset: f32) {
    let rgb = Color32::from_rgb;
    let (water, light, sky, hill) = if day {
        (
            rgb(169, 185, 218),
            rgb(255, 251, 230),
            rgb(248, 212, 202),
            rgb(192, 165, 187),
        )
    } else {
        (
            rgb(69, 63, 109),
            rgb(255, 238, 214),
            rgb(39, 39, 77),
            rgb(101, 84, 132),
        )
    };
    let r = 19.;
    p.circle_filled(c, r, sky);
    let moon = c + vec2(offset, -5. - dim * 1.5);
    for (radius, amount) in [(10., 0.06), (7., 0.11), (5., 0.28)] {
        p.circle_filled(moon, radius + dim, light.gamma_multiply(amount));
    }
    p.circle_filled(moon, 4.8, light);
    if !day {
        p.circle_filled(moon + vec2(1.9, -1.8), 4.3, sky);
        for (x, y) in [(-10., -5.), (-5., -11.), (11., -7.), (12., -2.)] {
            p.circle_filled(c + vec2(x, y), 0.72, light);
        }
    }
    // Intersect both banks with the round bezel, keeping subpixel highlights.
    let mut mesh = egui::Mesh::default();
    for i in 0..=36 {
        let a = (i as f32 / 36.) * std::f32::consts::PI;
        let x = -a.cos() * r;
        let bottom = a.sin() * r;
        let peak = if x < 0. {
            -4. * (1. - ((x + 11.) / 8.).abs()).max(0.)
        } else {
            -2.8 * (1. - ((x - 12.) / 7.).abs()).max(0.)
        };
        let y = 2.0_f32.min(bottom);
        mesh.colored_vertex(
            c + vec2(x, (peak + y).clamp(-bottom.abs(), bottom.abs())),
            hill,
        );
        mesh.colored_vertex(c + vec2(x, y), hill);
        mesh.colored_vertex(c + vec2(x, y), water);
        mesh.colored_vertex(c + vec2(x, bottom), water);
        if i > 0 {
            for j in [0, 2] {
                let k = i * 4 + j;
                mesh.add_triangle(k - 4, k - 3, k);
                mesh.add_triangle(k, k - 3, k + 1);
            }
        }
    }
    p.add(mesh);
    for (i, width) in [6., 3., 5., 2.].into_iter().enumerate() {
        let pt = c + vec2(offset + (i % 2) as f32 * 1.5, 4. + i as f32 * 2.8);
        p.hline(
            pt.x - width..=pt.x + width,
            pt.y,
            Stroke::new(0.86, light.gamma_multiply(0.7 - i as f32 * 0.13)),
        );
    }
}

pub(super) fn swatch(
    ui: &mut Ui,
    width: f32,
    label: &str,
    day: Option<bool>,
    selected: bool,
) -> Response {
    let ink = Ink::new(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 77.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("focus"),
        response.hovered() || response.has_focus(),
        ui.style().animation_time,
    );
    let p = ui.painter();
    let c = rect.center_top() + vec2(0., 26.);
    if let Some(day) = day {
        sky(p, c, day, t, 2.);
    } else {
        for bright in [true, false] {
            let mut clip = rect;
            if bright {
                clip.max.x = c.x;
            } else {
                clip.min.x = c.x;
            }
            sky(
                &p.with_clip_rect(p.clip_rect().intersect(clip)),
                c,
                bright,
                t,
                if bright { -6. } else { 6. },
            );
        }
    }
    let ring = if selected {
        ink.accent
    } else {
        ink.line.lerp_to_gamma(ink.secondary, t)
    };
    p.circle_stroke(
        c,
        22. + 0.8 * t,
        Stroke::new(if selected { 1.6 } else { 1. }, ring),
    );
    let text = if selected { ink.accent } else { ink.secondary };
    p.text(
        rect.center_bottom() - vec2(0., 4.),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(13.),
        text,
    );
    if selected {
        let check = c + vec2(16., 14.);
        p.circle_filled(check, 7., ink.accent);
        p.add(egui::Shape::line(
            vec![
                check + vec2(-3., 0.),
                check + vec2(-0.8, 2.),
                check + vec2(3.4, -2.5),
            ],
            Stroke::new(1.4, ink.on_accent),
        ));
    }
    ink.focus(ui, rect, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
