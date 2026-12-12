//! Small, resolution-independent marks for the voice drawer.
use super::Service;
use crate::settings_ui::Ink;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, vec2,
};

pub(super) fn preview(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let ink = Ink::new(ui);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(62., 62.), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let t = ui.ctx().animate_bool_with_time(
            r.id.with("sound"),
            r.hovered() || r.has_focus(),
            ui.style().animation_time,
        );
        let p = ui.painter();
        let c = rect.center();
        let radius = 22. + t
            - if r.is_pointer_button_down_on() {
                1.5
            } else {
                0.
            };
        p.circle_filled(c, radius, ink.accent.lerp_to_gamma(ink.rose, t * 0.45));
        p.circle_stroke(
            c,
            radius + 4.,
            Stroke::new(
                1.,
                ink.accent
                    .gamma_multiply(if r.has_focus() { 1. } else { 0.45 + 0.2 * t }),
            ),
        );
        let offset = (t - 0.5) * 0.55 - 0.9;
        p.circle_filled(
            c + vec2(offset.cos(), offset.sin()) * (radius + 4.),
            2.6,
            ink.rose,
        );
        p.add(Shape::convex_polygon(
            vec![c + vec2(-4., -7.8), c + vec2(9., 0.), c + vec2(-4., 7.8)],
            ink.on_accent,
            Stroke::NONE,
        ));
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
    })
    .inner
}

pub(super) fn tabs(ui: &mut Ui, english: bool, enabled: bool, provider: &mut Service) {
    let ink = Ink::new(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 41.), Sense::hover());
    let options = [
        Service::Doubao,
        Service::Fish,
        Service::Sovits,
        Service::Dots,
    ];
    let weights = [if english { 0.23 } else { 0.18 }, 0.27, 0.32];
    let mut x = row.left();
    let mut selected = None;
    for (i, service) in options.into_iter().enumerate() {
        let next = weights.get(i).map_or(row.right(), |w| x + row.width() * w);
        let rect = Rect::from_min_max(
            egui::pos2(x, row.top()),
            egui::pos2(next, row.bottom() - 4.),
        );
        x = next;
        let id = ui.id().with(("voice-tab", i));
        let label = service.label(english);
        let active = enabled || *provider == service;
        let r = ui.interact(
            rect,
            id,
            if active {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if r.clicked() && enabled {
            *provider = service;
        }
        let is_current = *provider == service;
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, active, is_current, label)
        });
        let p = ui.painter();
        if r.hovered() && active {
            p.rect_filled(rect, 10., ink.wash);
        }
        ink.focus(ui, rect, &r);
        let color = if is_current {
            ink.accent
        } else if active {
            ink.secondary
        } else {
            ink.quiet.gamma_multiply(0.62)
        };
        let hit = p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.5),
            color,
        );
        if is_current {
            selected = Some(hit);
        }
        if active {
            r.on_hover_cursor(egui::CursorIcon::PointingHand);
        } else {
            r.on_hover_text(if english {
                "Finish the current edit first"
            } else {
                "先完成正在编辑的内容"
            });
        }
    }
    let p = ui.painter();
    let y = row.bottom() - 1.;
    p.hline(row.x_range(), y, Stroke::new(1., ink.line));
    if let Some(hit) = selected {
        let id = ui.id().with("voice-tab-line");
        let duration = ui.style().animation_time;
        let center = ui
            .ctx()
            .animate_value_with_time(id, hit.center().x - row.left(), duration)
            + row.left();
        let half = ui.ctx().animate_value_with_time(
            id.with("width"),
            hit.width().mul_add(0.45, 3.),
            duration,
        );
        p.hline(
            center - half..=center + half,
            y,
            Stroke::new(2., ink.accent),
        );
        p.circle_filled(egui::pos2(center, y), 2.6, ink.rose);
    }
}

// The provider discriminants describe storage, not distance on screen.
// One short transition for every switch, including a jump across three tabs.
pub(super) fn enter_tab(ui: &mut Ui, changed: bool) {
    if changed {
        let id = ui.id().with("service-entry");
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    let distance = entry_weight(ui);
    ui.multiply_opacity(1. - 0.55 * distance * distance);
}

fn entry_weight(ui: &Ui) -> f32 {
    let id = ui.id().with("service-entry");
    let Some(start) = ui.data(|d| d.get_temp::<f64>(id)) else {
        return 0.;
    };
    let length = ui.style().animation_time * 1.6;
    let (elapsed, focused) = ui.input(|i| ((i.time - start).max(0.) as f32, i.focused));
    if elapsed >= length || !focused {
        ui.data_mut(|d| d.remove::<f64>(id));
        return 0.;
    }
    ui.ctx().request_repaint();
    let left = 1. - elapsed / length;
    left * left
}

pub(crate) fn illustration(ui: &mut Ui, service: Service) {
    // Short entry animation only. The night sky and the tiny reflected waves
    // are shared. The silhouette identifies the kind of connection.
    let ink = Ink::new(ui);
    let small = ui.ctx().content_rect().height() <= 600.;
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if small { 83. } else { 140. }),
        Sense::hover(),
    );
    let distance = entry_weight(ui);
    let u = if small { 0.67 } else { 1. };
    let c = rect.center() + vec2(0., (distance * 5. - 8.) * u);
    let p = ui.painter();
    let edge = ink.accent;
    let color = ink.rose;
    let at = |x, y| c + vec2(x, y) * u;
    let stroke = Stroke::new(1.5 * u + 0.35, edge);
    for j in (1..=10).rev() {
        p.circle_filled(c, (25. + j as f32 * 2.8) * u, edge.gamma_multiply(0.012));
    }
    let curve = |points: [Pos2; 4], color: Color32, width: f32| {
        p.add(egui::epaint::CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width, color),
        ));
    };
    for (x, y, k) in [
        (-80., -6., 3.4),
        (60., -24., 3.),
        (103., 3., 1.7),
        (-115., 16., 1.6),
        (-35., -35., 1.8),
    ] {
        let t = k * (1. - distance * 0.4);
        p.line_segment([at(x - t, y), at(x + t, y)], Stroke::new(1., color));
        p.line_segment([at(x, y - t), at(x, y + t)], Stroke::new(1., color));
    }
    for j in 0..6 {
        let y = 26. + j as f32 * 3.2;
        let x = (119. - j as f32 * 14.) * (1. - distance * 0.12);
        curve(
            [
                at(-x, y - 2.),
                at(-x * 0.3, y - 11.),
                at(x * 0.26, y + 9.),
                at(x, y - 2.),
            ],
            edge.lerp_to_gamma(color, j as f32 / 6.)
                .gamma_multiply(0.78 - j as f32 * 0.08),
            1.,
        );
    }
    match service {
        Service::Doubao => {
            let bubble = Rect::from_center_size(c, vec2(56., 38.) * u);
            p.rect_stroke(bubble, 16. * u, stroke, StrokeKind::Inside);
            p.circle_filled(at(-20., 21.), 2.7 * u, color);
            for (i, height) in [3., 8., 5., 10., 4.].into_iter().enumerate() {
                let x = (i as f32 - 2.) * 6.;
                p.line_segment(
                    [at(x, -height), at(x, height)],
                    Stroke::new(2. * u, if i == 2 { color } else { edge }),
                );
            }
        }
        Service::Fish => {
            curve(
                [at(-39., 0.), at(-14., -25.), at(7., -16.), at(38., 11.)],
                edge,
                1.8 * u,
            );
            curve(
                [at(-39., 0.), at(-14., 25.), at(7., 16.), at(38., -11.)],
                edge,
                1.8 * u,
            );
            curve(
                [at(38., -11.), at(32., -3.), at(32., 3.), at(38., 11.)],
                edge,
                1.6 * u,
            );
            p.circle_filled(at(-24., -2.), 2.4 * u, color);
            p.circle_stroke(at(-42., -14.), 3. * u, stroke);
            p.circle_filled(at(-34., -22.), 1.6 * u, color);
        }
        Service::Sovits => {
            for i in 0..2 {
                let d = if i == 0 { 1. } else { -1. };
                let tint = if i == 0 { edge } else { color };
                curve(
                    [
                        at(-45., 0.),
                        at(-16., 35. * d),
                        at(16., -35. * d),
                        at(45., 0.),
                    ],
                    tint,
                    2. * u,
                );
            }
            p.circle_filled(at(0., 0.), 3.8 * u, edge);
            for x in [-45., 45.] {
                p.circle_stroke(at(x, 0.), 3. * u, stroke);
            }
        }
        Service::Dots => {
            for n in -5i32..=5 {
                let k = (n as f32 * 1.2).cos().abs();
                let h = if n == 0 { 3 } else { (k * 3.).round() as i32 };
                for y in -h..=h {
                    p.circle_filled(
                        at(n as f32 * 8., y as f32 * 6.),
                        1.9 * u,
                        if y == 0 { color } else { edge },
                    );
                }
            }
        }
        Service::Other => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_entry_starts_once_finishes_and_never_resumes_on_focus() {
        let ctx = egui::Context::default();
        let frame = |time, changed, focused, reduced| {
            let mut entry = -1.;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    focused,
                    ..Default::default()
                },
                |ui| {
                    ui.style_mut().animation_time = if reduced { 0. } else { 0.125 };
                    enter_tab(ui, changed);
                    entry = entry_weight(ui);
                },
            );
            output.textures_delta.clear();
            entry
        };
        assert_eq!(frame(0., false, true, false), 0.);
        assert_eq!(frame(1., true, true, false), 1.);
        assert!((frame(1.1, false, true, false) - 0.25).abs() < 0.001);
        assert_eq!(frame(1.12, true, true, false), 1.);
        assert_eq!(frame(1.14, false, false, false), 0.);
        assert_eq!(frame(1.15, false, true, false), 0.);
        assert_eq!(frame(1.16, true, true, true), 0.);
        assert_eq!(frame(1.17, false, true, false), 0.);
        assert_eq!(frame(2., true, true, false), 1.);
        assert_eq!(frame(2.21, false, true, false), 0.);
    }
}
