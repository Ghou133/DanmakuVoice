use super::{Ink, chevron, line};
use eframe::egui::{self, FontId, Painter, Pos2, Rect, Stroke, Ui, vec2};

#[derive(Clone, Copy, Hash, Debug)]
pub(crate) enum Mark {
    Console,
    Guide,
    Web,
    Link,
    Layout,
}

fn mark(p: &Painter, c: Pos2, kind: Mark, ink: Ink) {
    let s = Stroke::new(1.35, ink.accent);
    let at = |x, y| c + vec2(x, y);
    match kind {
        Mark::Link => {
            for side in [-1., 1.] {
                p.circle_stroke(
                    at(7. * side, 0.),
                    3.,
                    if side > 0. {
                        Stroke::new(1.4, ink.rose)
                    } else {
                        s
                    },
                );
            }
            p.line_segment([at(-4., 0.), at(4., 0.)], s);
            p.line_segment([at(0., -4.), at(0., -8.)], s);
            p.line_segment([at(0., 4.), at(0., 8.)], s);
        }
        Mark::Web => {
            p.circle_stroke(c, 9.5, s);
            p.line_segment([at(-9., 0.), at(9., 0.)], s);
            p.add(egui::Shape::closed_line(
                (0..40)
                    .map(|i| {
                        let t = std::f32::consts::TAU * i as f32 / 40.;
                        at(4.2 * t.cos(), 9. * t.sin())
                    })
                    .collect(),
                (1.1, ink.rose),
            ));
        }
        Mark::Layout => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(20., 16.)),
                3.,
                s,
                egui::StrokeKind::Middle,
            );
            p.line_segment([at(-5., -3.), at(1., -3.)], s);
            p.line_segment([at(-5., 1.), at(5., 1.)], (1.5, ink.rose));
        }
        Mark::Console => {
            p.rect_stroke(
                Rect::from_center_size(c - vec2(0., 1.5), vec2(20., 14.)),
                3.,
                s,
                egui::StrokeKind::Middle,
            );
            p.line_segment([at(-6., 9.), at(6., 9.)], s);
            p.line_segment([at(0., 6.), at(0., 9.)], s);
            p.add(egui::Shape::convex_polygon(
                vec![at(-1.8, -5.), at(4., -1.5), at(-1.8, 2.)],
                ink.rose,
                Stroke::NONE,
            ));
        }
        Mark::Guide => {
            p.circle_stroke(c, 10., s);
            for (sign, col) in [(1., ink.rose), (-1., ink.accent)] {
                p.add(egui::Shape::convex_polygon(
                    vec![at(-2.4, -2.4), at(sign * 5., -sign * 5.), at(2.4, 2.4)],
                    col,
                    Stroke::NONE,
                ));
            }
        }
    }
}

pub(crate) fn route(ui: &mut Ui, kind: Mark, label: &str, detail: &str, enabled: bool) -> bool {
    draw_route(ui, kind, label, detail, enabled, None)
}

/// The value of an output is short enough to align with its label.
/// The entire row is one keyboard and pointer target.
pub(crate) fn status_route(
    ui: &mut Ui,
    kind: Mark,
    label: &str,
    status: &str,
    active: bool,
    enabled: bool,
) -> bool {
    draw_route(ui, kind, label, status, enabled, Some(active))
}

fn draw_route(
    ui: &mut Ui,
    kind: Mark,
    label: &str,
    detail: &str,
    enabled: bool,
    status: Option<bool>,
) -> bool {
    let ink = Ink::new(ui);
    let height = if status.is_some() {
        if ui.ctx().content_rect().height() <= 600. {
            51.
        } else {
            56.
        }
    } else if detail.is_empty() {
        42.
    } else if ui.ctx().content_rect().height() <= 600. {
        52.
    } else {
        66.
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    let response = ui.interact(
        r,
        ui.id().with(("route", kind)),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if !detail.is_empty() {
        ui.ctx()
            .accesskit_node_builder(response.id, |n| n.set_description(detail));
    }
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("light"),
        enabled && (response.hovered() || response.has_focus()),
        ui.style().animation_time,
    );
    let mut p = ui.painter().clone();
    if !enabled {
        p.multiply_opacity(0.52);
    }
    if t > 0. {
        p.rect_filled(r.shrink2(vec2(0., 1.)), 11., ink.wash.gamma_multiply(t));
    }
    ink.focus(ui, r, &response);
    mark(&p, r.left_center() + vec2(16., 0.), kind, ink);
    let x = r.left_center() + vec2(40. + t * 2., 0.);
    let w = (r.right() - 24. - x.x).max(1.);
    let mut tooltip = false;
    if let Some(active) = status {
        let side = p.text(
            r.right_center() - vec2(27., 0.),
            egui::Align2::RIGHT_CENTER,
            detail,
            FontId::proportional(12.5),
            if active { ink.live } else { ink.secondary },
        );
        let space = side.left() - x.x - 9.;
        let title = line(&p, x, space, label, super::section_font(ui, 15.), ink.text);
        tooltip = title.width() + 4. > space;
    } else {
        let dy = if detail.is_empty() { 0. } else { 11. };
        line(
            &p,
            x - vec2(0., dy),
            w,
            label,
            super::section_font(ui, 16.),
            ink.text,
        );
        if !detail.is_empty() {
            let r = line(
                &p,
                x + vec2(0., 13.),
                w,
                detail,
                FontId::proportional(12.5),
                ink.secondary,
            );
            tooltip = r.width() + 4. > w;
        }
    }
    chevron(
        &p,
        r.right_center() - vec2(10. - 2. * t, 0.),
        ink.quiet.lerp_to_gamma(ink.accent, t),
    );
    let clicked = response.clicked() && enabled;
    if enabled {
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if tooltip {
        if status.is_some() {
            response.on_hover_text(format!("{label} · {detail}"));
        } else {
            response.on_hover_text(detail);
        }
    }
    clicked
}
