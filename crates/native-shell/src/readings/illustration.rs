//! The page edges follow the same contours as the horizon on the settings sheet.
use crate::settings_ui::{Ink, line};
use eframe::egui::{self, Align2, FontId, Mesh, Shape, Stroke, Ui, vec2};

pub(super) fn empty(ui: &mut Ui, english: bool, compact: bool) {
    let ink = Ink::new(ui);
    let dark = ui.visuals().dark_mode;
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 138. } else { 202. }),
        egui::Sense::hover(),
    );
    let p = ui.painter();
    let size = if compact { 0.82 } else { 1. };
    let c = area.center() + vec2(0., -21.);
    let at = |x, y| c + vec2(x, y) * size;
    let lilac = ink.accent;
    let peach = ink.rose;
    let blue = if dark {
        egui::Color32::from_rgb(137, 208, 243)
    } else {
        egui::Color32::from_rgb(54, 120, 176)
    };
    // A crescent highlight rising from two open pages.
    for i in 0..9 {
        let t = i as f32 / 9.;
        p.circle_filled(
            at(1., -15.),
            (18. + t * 38.) * size,
            lilac.gamma_multiply(0.022 * (1. - t)),
        );
    }
    for side in [-1., 1.] {
        let hue = if side < 0. { blue } else { peach };
        for j in 0..3 {
            let layer = j as f32;
            let mut mesh = Mesh::default();
            let mut edge = Vec::with_capacity(33);
            for i in 0..=32 {
                let t = i as f32 / 32.;
                let swell = (t * std::f32::consts::PI).sin();
                let x = side * t * (54. - layer * 5.);
                let y = 25. - t * (6. + layer * 4.) - swell * (1. + layer * 2.4);
                let bottom = at(x, y - 3. * layer);
                let top = at(x, y - 18. - layer * 9.);
                let tone = lilac.lerp_to_gamma(hue, t * (0.6 + layer * 0.2));
                mesh.colored_vertex(bottom, tone.gamma_multiply(0.05 + t * 0.11));
                mesh.colored_vertex(top, tone.gamma_multiply(0.12 + t * 0.18));
                if i != 0 {
                    let k = i * 2;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k - 1, k, k + 1);
                }
                if j == 2 {
                    edge.push(top)
                } else {
                    edge.push(bottom)
                }
            }
            p.add(Shape::mesh(mesh));
            p.add(Shape::line(
                edge,
                Stroke::new(1.2, hue.gamma_multiply(0.38 + layer * 0.21)),
            ));
        }
        for (x, y, r) in [
            (62., -11., 1.5),
            (85., 13., 1.),
            (33., -36., 0.9),
            (113., 15., 0.65),
        ] {
            p.circle_filled(at(x * side, y + side * 4.), r, hue.gamma_multiply(0.65));
        }
        for (x, w, y) in [
            (54., 44., 24.),
            (40., 39., 28.),
            (18., 20., 32.),
            (107., 15., 24.),
        ] {
            let a = at(x * side, y);
            let b = at((x + w) * side, y);
            p.line_segment([a, b], Stroke::new(1., hue.gamma_multiply(0.42)));
        }
    }
    p.add(Shape::convex_polygon(
        vec![at(26., -25.), at(33., -26.), at(33., -6.5), at(26., -11.)],
        peach.gamma_multiply(0.85),
        Stroke::NONE,
    ));
    for (x, y, r, tone) in [
        (0., -29., 9., peach),
        (-15., -41., 3., blue),
        (16., -35., 4., lilac),
        (-70., -12., 4., lilac),
    ] {
        for (a, b) in [
            (vec2(0., r), vec2(r * 0.2, 0.)),
            (vec2(r * 0.72, 0.), vec2(0., r * 0.25)),
        ] {
            let q = at(x, y);
            p.add(Shape::convex_polygon(
                vec![q + a, q + b, q - a, q - b],
                tone,
                Stroke::NONE,
            ));
        }
    }
    let y = c.y + if compact { 46. } else { 61. };
    p.text(
        egui::pos2(c.x, y),
        Align2::CENTER_CENTER,
        if english {
            "No saved readings yet"
        } else {
            "还没有记住的读法"
        },
        FontId::new(19., egui::FontFamily::Name(crate::fonts::DISPLAY.into())),
        ink.text,
    );
    p.text(
        egui::pos2(c.x, y + 24.),
        Align2::CENTER_CENTER,
        if english {
            "Teach it names, words and emoticons for next time."
        } else {
            "教它几个名字、词和表情，下次就会这样读。"
        },
        FontId::proportional(12.5),
        ink.secondary,
    );
}

pub(super) fn group(
    ui: &mut Ui,
    title: &str,
    add: &str,
    detail: Option<&str>,
    count: usize,
    enabled: bool,
    compact: bool,
) -> bool {
    let ink = Ink::new(ui);
    let height = if detail.is_none() {
        46.
    } else if compact {
        58.
    } else {
        77.
    };
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    let response = ui.interact(
        rect,
        ui.id().with(add),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, add));
    let p = ui.painter();
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("highlight"),
        enabled && (response.hovered() || response.has_focus()),
        ui.style().animation_time,
    );
    if t > 0. {
        p.rect_filled(rect.shrink2(vec2(0., 2.)), 11., ink.wash.gamma_multiply(t));
    }
    ink.focus(ui, rect, &response);
    let x = rect.left() + 7. + t * 2.;
    let y = rect.center().y - if detail.is_some() { 11. } else { 0. };
    let name = p.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(15.),
        ink.text,
    );
    if let Some(detail) = detail {
        line(
            p,
            egui::pos2(x, y + 23.),
            rect.width() - 59.,
            detail,
            FontId::proportional(12.5),
            ink.secondary,
        );
    } else {
        p.text(
            name.right_center() + vec2(10., 0.),
            Align2::LEFT_CENTER,
            count.to_string(),
            FontId::proportional(13.),
            ink.quiet,
        );
    }
    p.hline(rect.x_range(), rect.top(), Stroke::new(1., ink.line));
    let center = rect.right_center() - vec2(20., 0.);
    let tone = ink.accent.lerp_to_gamma(ink.rose, t);
    p.circle_filled(
        center,
        13. + t,
        tone.gamma_multiply(if enabled { 0.12 + t * 0.08 } else { 0.04 }),
    );
    for d in [vec2(5., 0.), vec2(0., 5.)] {
        p.line_segment(
            [center - d, center + d],
            (1.35, if enabled { tone } else { ink.quiet }),
        );
    }
    let clicked = enabled && response.clicked();
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}
