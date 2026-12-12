//! Public artwork only. A lit scan frame contains no code or credential.
//! A real QR challenge is still rendered by its original ticket owner.
use crate::settings_ui::Ink;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Shape, Stroke, Ui, vec2};

fn sparkle(p: &egui::Painter, center: Pos2, r: f32, color: egui::Color32) {
    let thin = r * 0.18;
    for d in [
        vec2(r * 0.78, 0.),
        vec2(-r * 0.78, 0.),
        vec2(0., r),
        vec2(0., -r),
    ] {
        let w = d.normalized().rot90() * thin;
        p.add(Shape::convex_polygon(
            vec![center - w, center + d, center + w],
            color,
            Stroke::NONE,
        ));
    }
}

/// Circular moon with a little sound wave, held in four viewfinder corners.
/// Light fades in with the sheet. There is no timer while awaiting a click.
pub(crate) fn ready(ui: &Ui, rect: Rect, label: &str) {
    let p = ui.painter_at(rect);
    let ink = Ink::new(ui);
    let k = (rect.height() / 165.).clamp(0.52, 1.15);
    let c = rect.center() - vec2(0., 12. * k);
    let at = |x, y| c + vec2(x, y) * k;
    for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
        let color = if x * y > 0. { ink.rose } else { ink.accent };
        let mut arc = vec![at(36. * x, 55. * y)];
        for i in 0..=8 {
            let t = std::f32::consts::FRAC_PI_2 * i as f32 / 8.;
            arc.push(at((45. + 10. * t.sin()) * x, (45. + 10. * t.cos()) * y));
        }
        arc.push(at(55. * x, 36. * y));
        p.add(Shape::line(arc, Stroke::new(1.8 * k, color)));
    }
    let warm = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(255, 222, 210)
    } else {
        egui::Color32::from_rgb(255, 250, 227)
    };
    for ring in (1..=14).rev() {
        let f = ring as f32 / 14.;
        p.circle_filled(
            at(0., -8.),
            (21. + 24. * f) * k,
            ink.rose.gamma_multiply((1. - f) * 0.038),
        );
    }
    p.circle_filled(at(0., -8.), 21. * k, warm);
    let wave = |n: f32| (n * 0.077).sin() * 2.9 + (n * 0.13).cos() * 1.2;
    for i in 0..9 {
        let y = 15. + i as f32 * 2.55;
        let width = (62. - i as f32 * 5.6) * k;
        let color = ink
            .accent
            .lerp_to_gamma(ink.rose, (i % 3) as f32 / 2.)
            .gamma_multiply(0.73 - i as f32 * 0.065);
        p.add(Shape::line(
            (0..=48)
                .map(|j| {
                    let x = (j as f32 / 24. - 1.) * width;
                    at(x, y + wave(x + i as f32 * 2.))
                })
                .collect(),
            Stroke::new(k * 0.92, color),
        ));
    }
    sparkle(&p, at(33., -28.), 5.6 * k, ink.rose);
    sparkle(&p, at(-34., -7.), 3.1 * k, ink.accent);
    p.circle_filled(at(-21., -36.), 1.2 * k, ink.accent);
    p.circle_filled(at(40., -13.), 1.3 * k, ink.accent);
    p.text(
        egui::pos2(rect.center().x, rect.bottom() - 10.),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        ink.quiet,
    );
}

pub(super) fn rail(ui: &mut Ui, current: usize, english: bool) {
    let labels = if english {
        ["Room", "Voice", "Done"]
    } else {
        ["连接直播间", "语音播报", "完成"]
    };
    let ink = Ink::new(ui);
    let font = FontId::proportional(if ui.available_width() < 300. {
        11.5
    } else {
        12.5
    });
    let widths = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), ink.text)
            .size()
            .x
            + 30.
    });
    let space = (ui.available_width() - widths.iter().sum::<f32>()).max(0.) * 0.5;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), egui::Sense::hover());
    let p = ui.painter();
    let mut start = row.left_center();
    for (i, label) in labels.iter().enumerate() {
        let origin = start + vec2(11., 0.);
        let color = if i == current {
            ink.text
        } else {
            ink.secondary
        };
        if i == current {
            p.circle_filled(origin, 11., ink.accent);
        } else {
            p.circle_stroke(
                origin,
                10.5,
                Stroke::new(
                    1.1,
                    if i < current {
                        ink.live
                    } else {
                        ink.quiet.gamma_multiply(0.6)
                    },
                ),
            );
        }
        if i < current {
            p.add(Shape::line(
                vec![
                    origin + vec2(-4., 0.),
                    origin + vec2(-1., 3.),
                    origin + vec2(4., -3.),
                ],
                Stroke::new(1.5, ink.live),
            ));
        } else {
            p.text(
                origin,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                FontId::proportional(12.5),
                if i == current {
                    ink.on_accent
                } else {
                    ink.secondary
                },
            );
        }
        let label_rect = p.text(
            start + vec2(30., 0.),
            Align2::LEFT_CENTER,
            *label,
            font.clone(),
            color,
        );
        let r = ui.interact(
            label_rect,
            ui.id().with(("guide-stage", i)),
            egui::Sense::hover(),
        );
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Label, true, i == current, *label)
        });
        if i < 2 && space > 14. {
            let y = start.y;
            p.hline(
                (label_rect.right() + 6.)..=(label_rect.right() + space - 6.),
                y,
                Stroke::new(1., ink.line),
            );
        }
        start.x += widths[i] + space;
    }
}
