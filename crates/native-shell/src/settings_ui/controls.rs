//! Settings controls share the drawer palette, keyboard focus ring and
//! animated state transitions. Keep native accessibility semantics, even
//! for the small artwork drawn directly by the painter.
use super::{Ink, line, switch_track};
use eframe::egui::{self, Align, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};

pub(crate) fn check(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let ink = Ink::new(ui);
    let font = FontId::proportional(13.5);
    let width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), ink.text)
        .size()
        .x;
    let cap = ui.available_width().max(55.);
    let (rect, mut r) = ui.allocate_exact_size(vec2((width + 39.).min(cap), 32.), Sense::click());
    if r.clicked() {
        *checked = !*checked;
        r.mark_changed();
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *checked, label)
    });
    let t =
        ui.ctx()
            .animate_bool_with_time(r.id.with("check"), *checked, ui.style().animation_time);
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, 9., ink.wash);
    }
    ink.focus(ui, rect, &r);
    let c = rect.left_center() + vec2(15., 0.);
    let square = Rect::from_center_size(c, vec2(16., 16.));
    p.rect(
        square,
        5.,
        ink.wash.lerp_to_gamma(ink.accent, t),
        Stroke::new(1.1, ink.quiet.lerp_to_gamma(ink.accent, t)),
        StrokeKind::Inside,
    );
    if t > 0. {
        let k = t.sqrt();
        p.add(egui::Shape::line(
            vec![
                c + vec2(-4., 0.) * k,
                c + vec2(-1., 3.) * k,
                c + vec2(4., -3.) * k,
            ],
            Stroke::new(1.8, ink.on_accent.gamma_multiply(t)),
        ));
    }
    line(
        p,
        c + vec2(15., 0.),
        rect.width() - 35.,
        label,
        font,
        ink.text,
    );
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if width + 35. > rect.width() {
        r.on_hover_text(label)
    } else {
        r
    }
}

/// A full-row switch or half of a two-column pair. The track communicates
/// that the value can be toggled in place.
pub(crate) fn toggle(ui: &mut Ui, value: &mut bool, label: &str, width: f32) -> Response {
    let ink = Ink::new(ui);
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, 38.), Sense::click());
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, label)
    });
    if r.hovered() {
        ui.painter().rect_filled(rect, 10., ink.wash);
    }
    ink.focus(ui, rect, &r);
    line(
        ui.painter(),
        rect.left_center() + vec2(4., 0.),
        width - 52.,
        label,
        FontId::proportional(14.),
        ink.text,
    );
    switch_track(ui, &r, rect.right_center() - vec2(22., 0.), *value);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Stable geometry for one value. Unit is part of the accessible label and
/// remains visible next to the field, including while it has focus.
pub(crate) fn seconds(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut String,
    label: &str,
    english: bool,
    step: usize,
) -> Response {
    let ink = Ink::new(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
    let p = ui.painter();
    let dot = row.left_center() + vec2(10., 0.);
    let up = if step == 0 { 0. } else { 20. };
    let down = if step == 2 { 0. } else { 20. };
    p.line_segment(
        [dot - vec2(0., up), dot + vec2(0., down)],
        Stroke::new(1., ink.line),
    );
    p.circle_filled(dot, 2.6, [ink.accent, ink.rose, ink.live][step]);
    let box_rect = Rect::from_center_size(row.right_center() - vec2(61., 0.), vec2(68., 31.));
    line(
        p,
        dot + vec2(14., 0.),
        row.width() - 126.,
        label,
        FontId::proportional(13.5),
        ink.text,
    );
    p.text(
        row.right_center() - vec2(13., 0.),
        egui::Align2::CENTER_CENTER,
        if english { "s" } else { "秒" },
        FontId::proportional(13.),
        ink.secondary,
    );
    let field = ui
        .new_child(egui::UiBuilder::new().id_salt(id).max_rect(box_rect))
        .place(
            box_rect,
            crate::pacing::text(
                egui::TextEdit::singleline(value)
                    .id(id)
                    .horizontal_align(Align::Center)
                    .vertical_align(Align::Center)
                    .margin(egui::Margin::symmetric(5, 4))
                    .desired_width(58.)
                    .char_limit(49),
            ),
        );
    field.ctx.accesskit_node_builder(field.id, |n| {
        n.set_label(format!(
            "{}{}",
            label,
            if english { " (seconds)" } else { "（秒）" }
        ));
    });
    field
}

pub(crate) fn hint(ui: &mut Ui, text: &str) -> Response {
    ui.label(
        egui::RichText::new(text)
            .size(12.5)
            .color(Ink::new(ui).secondary),
    )
}

pub(crate) fn disclosure(
    ui: &mut Ui,
    open: &mut bool,
    title: &str,
    summary: &str,
    body: impl FnOnce(&mut Ui),
) -> egui::Response {
    let ink = Ink::new(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
    if r.clicked() {
        *open = !*open;
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), *open, title)
    });
    r.ctx
        .accesskit_node_builder(r.id, |n| n.set_description(summary));
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, 10., ink.wash);
    }
    ink.focus(ui, rect, &r);
    let full = title;
    let title = line(
        p,
        rect.left_center() + vec2(4., 0.),
        rect.width() * 0.63,
        title,
        FontId::proportional(14.),
        ink.accent,
    );
    let start = title.right_center() + vec2(12., 0.);
    line(
        p,
        start,
        rect.right() - start.x - 26.,
        summary,
        FontId::proportional(12.),
        ink.secondary,
    );
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        r.id.with("fold"),
        *open,
    );
    state.set_open(*open);
    let t = state.openness(ui.ctx());
    let c = rect.right_center() - vec2(11., 0.);
    let rot = egui::emath::Rot2::from_angle(t * std::f32::consts::FRAC_PI_2);
    p.add(egui::Shape::line(
        vec![
            c + rot * vec2(-2., -4.),
            c + rot * vec2(2., 0.),
            c + rot * vec2(-2., 4.),
        ],
        Stroke::new(1.35, ink.accent),
    ));
    let mut hover = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if title.width() >= rect.width() * 0.62 {
        hover = hover.on_hover_text(full);
    }
    state.show_body_unindented(ui, |ui| {
        if !*open {
            ui.disable();
        }
        ui.multiply_opacity(t);
        body(ui);
    });
    hover
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput, pos2};

    #[test]
    fn switch_glide_stays_inside_the_track_and_respects_reduced_motion() {
        for reduced in [false, true] {
            let ctx = Context::default();
            let frame = |n, value| {
                let mut on = value;
                let mut full = ctx.run_ui(
                    RawInput {
                        time: Some(f64::from(n) * 0.01),
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(270., 300.))),
                        ..Default::default()
                    },
                    |ui| {
                        super::super::apply(ui);
                        ui.style_mut().animation_time = if reduced { 0. } else { 0.16 };
                        toggle(ui, &mut on, "Speech", 240.);
                    },
                );
                full.textures_delta.clear();
                let rect = |height| {
                    full.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r) if r.rect.height() == height => Some(r.rect),
                            _ => None,
                        })
                        .expect("visible switch")
                };
                let (track, thumb) = (rect(19.), rect(13.));
                assert!(track.shrink(2.95).contains_rect(thumb));
                (thumb.center().x - track.center().x, thumb.width())
            };
            let resting = frame(0, false);
            assert!(resting.0 < 0.);
            let mut previous = resting.0;
            let mut interpolated = false;
            for n in 1..=25 {
                let (x, width) = frame(n, true);
                assert!(x >= previous);
                previous = x;
                interpolated |= x.abs() < -resting.0 && width > resting.1;
                if reduced {
                    assert_eq!((x, width), (-resting.0, resting.1));
                }
            }
            assert_eq!(interpolated, !reduced);
            assert_eq!(frame(26, true), (-resting.0, resting.1));
            for n in 27..=52 {
                let x = frame(n, false).0;
                assert!(x <= previous);
                previous = x;
            }
            assert_eq!(frame(53, false), resting);
        }
    }

    #[test]
    fn check_and_toggle_keep_keyboard_and_both_edges_clickable_in_narrow_drawer() {
        for toggle_mode in [false, true] {
            let ctx = Context::default();
            let mut on = false;
            let mut frame = |events: Vec<Event>, enabled: bool| {
                let mut hit = None;
                let mut full = ctx.run_ui(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(270., 300.))),
                        ..Default::default()
                    },
                    |ui| {
                        super::super::apply(ui);
                        let long = "A deliberately long selectable name. ".repeat(32);
                        ui.add_enabled_ui(enabled, |ui| {
                            let bounds = ui.available_rect_before_wrap();
                            let r = if toggle_mode {
                                toggle(ui, &mut on, &long, bounds.width())
                            } else {
                                check(ui, &mut on, &long)
                            };
                            assert!(bounds.expand(0.5).contains_rect(r.rect));
                            assert!(r.interact_rect.height() >= 30.);
                            assert!(r.interact_rect.width() >= 253.);
                            hit = Some((r.id, r.interact_rect, on, r.changed()));
                        });
                    },
                );
                full.textures_delta.clear();
                hit.unwrap()
            };
            let (id, rect, _, _) = frame(vec![], true);
            for (point, enabled, expected) in [
                (rect.left_center() + vec2(3., 0.), true, true),
                (rect.right_center() - vec2(3., 0.), true, false),
                (rect.center(), false, false),
            ] {
                frame(vec![], enabled);
                for pressed in [true, false] {
                    let (_, _, on, changed) = frame(
                        vec![
                            Event::PointerMoved(point),
                            Event::PointerButton {
                                pos: point,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        enabled,
                    );
                    if !pressed {
                        assert_eq!((on, changed), (expected, enabled));
                    }
                }
            }
            frame(vec![], true);
            ctx.memory_mut(|m| m.request_focus(id));
            let (_, _, on, changed) = frame(
                vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                true,
            );
            assert!(on && changed);
        }
    }
}
