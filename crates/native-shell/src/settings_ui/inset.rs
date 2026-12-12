//! Small actions used on secondary sheets. Keep destinations visually
//! separate from changes to a local value, with the entire row interactive.
use super::{Ink, line};
use eframe::egui::{self, FontId, Sense, Stroke, Ui, vec2};

pub(crate) fn back_link(ui: &mut Ui, label: &str) -> bool {
    back_response(ui, label).clicked()
}

pub(crate) fn back_response(ui: &mut Ui, label: &str) -> egui::Response {
    let ink = Ink::new(ui);
    let font = FontId::proportional(13.5);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), ink.secondary);
    let (rect, r) = ui.allocate_exact_size(
        vec2((text.size().x + 42.).min(ui.available_width()), 32.),
        Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
    let active = r.hovered() || r.has_focus();
    let t =
        ui.ctx()
            .animate_bool_with_time(r.id.with("back-hover"), active, ui.style().animation_time);
    let p = ui.painter();
    if t > 0. {
        p.rect_filled(rect, 16., ink.wash.gamma_multiply(t));
    }
    ink.focus(ui, rect, &r);
    let c = rect.left_center() + vec2(13. - 2. * t, 0.);
    let stroke = Stroke::new(1.4, ink.accent);
    p.line_segment([c - vec2(4., 0.), c + vec2(7., 0.)], stroke);
    p.add(egui::Shape::line(
        vec![c + vec2(1., -5.), c - vec2(4., 0.), c + vec2(1., 5.)],
        stroke,
    ));
    line(
        p,
        rect.left_center() + vec2(28., 0.),
        rect.width() - 33.,
        label,
        font,
        ink.secondary.lerp_to_gamma(ink.accent, t),
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn external(ui: &mut Ui, label: &str) -> bool {
    let ink = Ink::new(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
    let t = ui.ctx().animate_bool_with_time(
        r.id.with("visit"),
        r.hovered() || r.has_focus(),
        ui.style().animation_time,
    );
    let p = ui.painter();
    if t > 0. {
        p.rect_filled(rect, 10., ink.wash.gamma_multiply(t));
    }
    ink.focus(ui, rect, &r);
    line(
        p,
        rect.left_center() + vec2(6., 0.),
        rect.width() - 40.,
        label,
        FontId::proportional(14.),
        ink.text,
    );
    let c = rect.right_center() - vec2(17., 0.) + vec2(1.5, -1.5) * t;
    let stroke = Stroke::new(1.35, ink.accent);
    p.line_segment([c + vec2(-4., 4.), c + vec2(4., -4.)], stroke);
    p.add(egui::Shape::line(
        vec![c + vec2(-3., -4.), c + vec2(4., -4.), c + vec2(4., 3.)],
        stroke,
    ));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[derive(Copy, Clone)]
pub(crate) enum Glyph {
    Appearance,
    Archive,
    Health,
    Folder,
}

pub(crate) fn section(ui: &mut Ui, symbol: Glyph, label: &str) {
    let ink = Ink::new(ui);
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), super::section_font(ui, 16.5), ink.text);
    let (r, response) = ui.allocate_exact_size(
        vec2((text.size().x + 32.).min(ui.available_width()), 23.),
        Sense::hover(),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), label));
    let p = ui.painter();
    let c = r.left_center() + vec2(10., 0.);
    let v = |x, y| c + vec2(x, y);
    let normal = Stroke::new(1.3, ink.accent);
    let shine = Stroke::new(1.5, ink.rose);
    let draw = |points: &[(f32, f32)], stroke| {
        p.add(egui::Shape::line(
            points.iter().map(|&(x, y)| v(x, y)).collect(),
            stroke,
        ));
    };
    match symbol {
        Glyph::Appearance => {
            p.circle_stroke(c, 4., normal);
            for i in 0..8 {
                let dir = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment(
                    [c + dir * 6., c + dir * 8.],
                    if i == 7 { shine } else { normal },
                );
            }
        }
        Glyph::Archive => {
            p.rect_stroke(
                egui::Rect::from_center_size(v(0., -5.), vec2(17., 4.)),
                1.3,
                normal,
                egui::StrokeKind::Middle,
            );
            draw(
                &[
                    (-7., -3.),
                    (-7., 5.5),
                    (-5.5, 7.),
                    (5.5, 7.),
                    (7., 5.5),
                    (7., -3.),
                ],
                normal,
            );
            draw(&[(-2.5, 0.5), (2.5, 0.5)], shine);
        }
        Glyph::Health => {
            p.circle_stroke(c, 7.8, normal);
            draw(
                &[
                    (-8., 0.5),
                    (-4., 0.5),
                    (-1.7, -3.),
                    (1.2, 4.),
                    (3., 0.5),
                    (7.8, 0.5),
                ],
                Stroke::new(1.4, ink.live),
            );
        }
        Glyph::Folder => {
            draw(
                &[
                    (-8.5, -1.),
                    (-8.5, -5.5),
                    (-7., -7.),
                    (-2., -7.),
                    (0., -4.5),
                    (7., -4.5),
                    (8.5, -3.),
                    (8.5, 5.),
                    (7., 6.5),
                    (-7., 6.5),
                    (-8.5, 5.),
                    (-8.5, -1.),
                ],
                normal,
            );
            draw(&[(-8., -1.), (8., -1.)], shine);
        }
    }
    p.galley(
        r.left_center() + vec2(26., -text.size().y * 0.5),
        text,
        ink.text,
    );
}
