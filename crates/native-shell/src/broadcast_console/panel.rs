//! Compact room status and the broadcast console's short power-on animation.
use crate::settings_ui::Ink;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Shape, Stroke, Ui, vec2};

pub(super) fn intro(
    ui: &mut Ui,
    first: &mut Option<f64>,
    english: bool,
    account: bool,
    pending: bool,
    failed: bool,
) {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let (now, active) = ui.input(|i| (i.time, i.focused));
    let age = (now - *first.get_or_insert(now)).max(0.) as f32;
    let t = if !active || ui.style().animation_time <= 0. {
        1.
    } else {
        (age / 0.83).min(1.)
    };
    if t < 1. {
        crate::pacing::animate(ui.ctx());
    }
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, 140.), Sense::hover());
    let p = ui.painter();
    let c = area.center() + vec2(0., 4.);
    let at = |x, y| c + vec2(x, y);
    let edge = Stroke::new(1.5, ink.accent);
    let shimmer = 1. - (1. - t).powi(3);
    let top = at(0., -6. - 4. * shimmer);
    p.circle_filled(top, 44., ink.wash);
    let screen = Rect::from_center_size(top, vec2(62., 41.));
    p.rect_filled(screen, 9., ink.wash);
    p.rect_stroke(screen, 9., edge, egui::StrokeKind::Middle);
    p.line_segment(
        [
            screen.center_bottom(),
            screen.center_bottom() + vec2(0., 7.),
        ],
        edge,
    );
    p.line_segment(
        [
            screen.center_bottom() + vec2(-11., 7.),
            screen.center_bottom() + vec2(11., 7.),
        ],
        edge,
    );
    let play = top - vec2(1., 0.);
    p.add(Shape::convex_polygon(
        vec![
            play + vec2(-4., -7.),
            play + vec2(8., 0.),
            play + vec2(-4., 7.),
        ],
        ink.rose,
        Stroke::NONE,
    ));
    for sign in [-1., 1.] {
        for j in 0..3 {
            let k = j as f32;
            let f = ((t - k * 0.13) / 0.7).clamp(0., 1.);
            let alpha = (1. - (1. - f).powi(3)) * (0.9 - k * 0.24);
            let radius = 53. + k * 8. - 4. * (1. - f);
            let range = 0.38 + k * 0.03;
            let points = (0..=26)
                .map(|i| {
                    let a = (i as f32 / 13. - 1.) * range;
                    top + vec2(sign * radius * a.cos(), radius * a.sin())
                })
                .collect();
            p.add(Shape::line(
                points,
                Stroke::new(1.3, ink.accent.gamma_multiply(alpha)),
            ));
        }
        for (i, y) in [0., -4., -2.5, 1.5, 0.].into_iter().enumerate() {
            let x = (84. + i as f32 * 10.) * sign;
            if x.abs() + 5. > width * 0.5 {
                break;
            }
            let v = ((t - i as f32 * 0.065) * 1.5).clamp(0., 1.);
            let color = if i == 1 { ink.rose } else { ink.quiet };
            let h = 1. + v * [3., 8., 5., 2., 0.][i];
            let start = top + vec2(x, y);
            p.line_segment(
                [start - vec2(0., h), start + vec2(0., h)],
                Stroke::new(1.65, color.gamma_multiply(v)),
            );
        }
    }
    for (w, y, a) in [(33., 34., 0.65), (22., 38., 0.39), (8., 42., 0.25)] {
        let center = top + vec2(0., y);
        let dx = vec2(w * shimmer, 0.);
        p.line_segment(
            [center - dx, center + dx],
            Stroke::new(1., ink.accent.gamma_multiply(a)),
        );
    }
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new(tr("开播台", "Broadcast console"))
                .size(21.)
                .color(ink.text),
        );
        ui.add_space(3.);
        let msg = if pending {
            tr("正在读取本人直播间…", "Loading your room…")
        } else if failed {
            tr("读取开播状态失败", "Could not load your broadcast status.")
        } else if account {
            tr(
                "读取标题和分区，确认后再开播。",
                "Load your title and category before going live.",
            )
        } else {
            tr(
                "先登录哔哩哔哩，再管理自己的直播间。",
                "Sign in to Bilibili to manage your own room.",
            )
        };
        ui.label(egui::RichText::new(msg).size(13.5).color(ink.secondary));
        ui.add_space(13.);
    });
}

pub(super) fn status(ui: &mut Ui, label: &str, live: bool, clock: Option<String>) {
    let ink = Ink::new(ui);
    let width = (ui.available_width() - 26.).max(1.);
    let text = ui
        .painter()
        .layout(label.to_owned(), FontId::proportional(15.), ink.text, width);
    let timer = clock.map(|time| {
        ui.painter()
            .layout_no_wrap(time, FontId::monospace(15.), ink.rose)
    });
    let stacked = timer
        .as_ref()
        .is_some_and(|t| t.size().x + 10. + text.size().x > width);
    let extra = timer
        .as_ref()
        .filter(|_| stacked)
        .map_or(0., |t| t.size().y + 2.);
    let height = (text.size().y + 10.).max(34.) + extra;
    let (area, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    response.widget_info(|| {
        let accessible = timer
            .as_ref()
            .map_or_else(|| label.to_owned(), |t| format!("{label} · {}", t.text()));
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, accessible)
    });
    let p = ui.painter();
    let pos = area.left_center() + vec2(10., -extra / 2.);
    let color = if live { ink.rose } else { ink.secondary };
    if live {
        p.circle_filled(pos, 9., ink.rose.gamma_multiply(0.12));
    }
    p.circle(
        pos,
        4.,
        if live { color } else { Color32::TRANSPARENT },
        Stroke::new(1.5, color),
    );
    let rect = Align2::LEFT_CENTER.anchor_size(pos + vec2(15., 0.), text.size());
    p.galley(rect.min, text, ink.text);
    if let Some(timer) = timer {
        let at = if stacked {
            rect.left_bottom() + vec2(0., 2.)
        } else {
            Align2::RIGHT_CENTER
                .anchor_size(area.right_center(), timer.size())
                .min
        };
        p.galley(at, timer, ink.rose);
        if ui.is_rect_visible(area) && ui.input(|input| input.focused) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
}

pub(super) fn area_picker(
    ui: &mut Ui,
    id: &'static str,
    label: &str,
    name: &str,
    compact: bool,
    choices: impl FnOnce(&mut Ui),
) {
    let combo = crate::settings_ui::combo(ui, egui::ComboBox::from_id_salt(id)).selected_text(name);
    if compact {
        combo.show_ui(ui, choices);
        return;
    }
    let ink = Ink::new(ui);
    ui.horizontal(|ui| {
        let width = if label.is_ascii() { 90. } else { 52. };
        let (rect, caption) = ui.allocate_exact_size(vec2(width, 33.), Sense::hover());
        caption.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
        crate::settings_ui::line(
            ui.painter(),
            rect.left_center(),
            width,
            label,
            FontId::proportional(13.5),
            ink.secondary,
        );
        let width = ui.available_width().max(80.);
        let item = combo.width(width).truncate().show_ui(ui, |ui| {
            // Use the field's edges as the menu anchor. Long category
            // names can wrap in the list without widening the popup over
            // the translated caption in the next row.
            ui.set_width((width - 12.).max(60.));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            choices(ui)
        });
        let response = item.response.labelled_by(caption.id);
        response.ctx.accesskit_node_builder(response.id, |n| {
            n.set_label(label);
            n.set_value(name);
        });
        if ui
            .painter()
            .layout_no_wrap(name.to_owned(), FontId::proportional(14.), ink.text)
            .size()
            .x
            > width - 38.
        {
            response.on_hover_text(name);
        }
    });
}
