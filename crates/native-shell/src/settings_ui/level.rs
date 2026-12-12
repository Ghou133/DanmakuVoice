//! The painted track uses the same end stops as egui's circular slider.
//! egui still handles dragging, accessibility and keyboard increments.
use super::{Ink, line};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::ops::RangeInclusive;

#[derive(Clone, Copy)]
pub(crate) enum Readout {
    Editable,
    Master,
    Caption,
    SpeechSpeed,
    SpeechGain,
}

pub(crate) fn speed_text(value: f32) -> String {
    if (value * 100.).round() as i32 % 10 == 0 {
        format!("{value:.1}×")
    } else {
        format!("{value:.2}×")
    }
}

pub(crate) fn percent(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    readout: Readout,
) -> bool {
    draw_level(ui, label, value, range, readout, true).0
}

/// The main gain has a different persistence rule: the caller needs the
/// full gesture and its final position, not just an intermediate change.
pub(crate) fn master_gain(
    ui: &mut Ui,
    label: &str,
    volume: &mut u8,
    accept: bool,
) -> egui::Response {
    let mut gain = f32::from(*volume) / 100.;
    let (_, response) = draw_level(ui, label, &mut gain, 0.0..=1., Readout::Master, accept);
    *volume = (gain * 100.).round() as u8;
    response.expect("editable readout always has a numeric field")
}

fn draw_level(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    readout: Readout,
    accept: bool,
) -> (bool, Option<egui::Response>) {
    let ink = Ink::new(ui);
    let editable = !matches!(readout, Readout::Caption);
    let speech = matches!(readout, Readout::SpeechSpeed | Readout::SpeechGain);
    let speed = matches!(readout, Readout::SpeechSpeed);
    let (row, _) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if editable {
                34.
            } else {
                46. - ui.spacing().item_spacing.y
            },
        ),
        Sense::hover(),
    );
    let min = *range.start();
    let max = *range.end();
    let mut num = (*value * 100.).round() as i32;
    let bounds = (min * 100.).round() as i32..=(max * 100.).round() as i32;
    let field = Rect::from_center_size(row.right_center() - vec2(31., 0.), vec2(62., 30.));
    let end = if editable {
        field.left() - 5.
    } else {
        row.right() - 48.
    };
    let label_width = if speech {
        let w = ui
            .painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(13.5), ink.text)
            .size()
            .x;
        (w + 4.).clamp(48., 108.)
    } else if editable {
        88.
    } else {
        116.
    };
    let start = (end - 295.).max(row.left() + label_width);
    let text = line(
        ui.painter(),
        row.left_center(),
        start - row.left() - 2.,
        label,
        FontId::proportional(13.5),
        if editable { ink.text } else { ink.secondary },
    );
    let mut changed = false;
    let mut response = None;
    if end - start >= 44. {
        let track_area = Rect::from_min_max(
            pos2(start, row.center().y - 15.),
            pos2(end, row.center().y + 15.),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(track_area)
                .id_salt(("level", label)),
        );
        child.set_opacity(0.);
        if !accept {
            child.disable();
        }
        child.spacing_mut().slider_width = track_area.width();
        child.spacing_mut().interact_size.y = track_area.height();
        let initial = num;
        let r = child.add(
            egui::Slider::new(&mut num, bounds.clone())
                .handle_shape(egui::style::HandleShape::Circle)
                .show_value(false)
                .smart_aim(false)
                .clamping(egui::SliderClamping::Edits)
                .step_by(if speech { 5.0 } else { 1.0 }),
        );
        // egui's default drag-only slider misses a press and release that
        // arrive in the same input batch. Register click on the same id,
        // retaining the slider widget and its native focus and key handling.
        let r = r.union(r.interact(Sense::click()));
        if r.clicked() {
            r.request_focus();
        }
        r.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(num), label));
        let hit = ui.interact(text, r.id.with("caption"), Sense::click());
        if hit.clicked() {
            r.request_focus();
        }
        if !accept {
            num = initial;
        }
        changed |= accept && r.changed();
        let active = r.hovered() || r.has_focus() || r.dragged();
        let t =
            ui.ctx()
                .animate_bool_with_time(r.id.with("touch"), active, ui.style().animation_time);
        ink.focus(ui, track_area, &r);
        // The circular handle radius in egui is thickness / 2.5.
        let track = r.rect.x_range().shrink(r.rect.height() / 2.5);
        let fraction = egui::remap_clamp(
            num as f32,
            *bounds.start() as f32..=*bounds.end() as f32,
            0.0..=1.,
        );
        let y = r.rect.center().y;
        let knot = pos2(egui::lerp(track, fraction), y);
        rail(ui, ink, pos2(track.min, y), pos2(track.max, y), knot, t);
        response = Some(
            r.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label),
        );
    }
    if editable {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(field)
                .id_salt(("number", label)),
        );
        child.spacing_mut().button_padding.x = 4.;
        if !accept {
            child.disable();
        }
        let control = egui::DragValue::new(&mut num)
            .speed(0.5)
            .range(bounds)
            .update_while_editing(!matches!(readout, Readout::Master));
        let control = if speed {
            control
                .custom_formatter(|v, _| speed_text(v as f32 / 100.))
                .custom_parser(|s| {
                    s.trim()
                        .trim_end_matches(['×', 'x', 'X'])
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|v| v * 100.)
                })
        } else {
            control.suffix("%")
        };
        let r = child.place(field, control);
        let unit = if speed { "×" } else { "%" };
        r.ctx
            .accesskit_node_builder(r.id, |n| n.set_label(format!("{label} ({unit})")));
        changed |= accept && r.changed();
        response = Some(match response {
            Some(slider) => slider.union(r),
            None => r,
        });
    } else {
        let p = ui.painter();
        p.text(
            row.right_center(),
            Align2::RIGHT_CENTER,
            format!("{num}%"),
            FontId::new(15., egui::FontFamily::Name(crate::fonts::ITALIC.into())),
            ink.secondary,
        );
        p.hline(row.x_range(), row.bottom(), Stroke::new(1., ink.line));
    }
    if changed {
        *value = num as f32 / 100.;
    }
    (changed, response)
}

fn rail(ui: &Ui, ink: Ink, a: Pos2, b: Pos2, knot: Pos2, t: f32) {
    let p = ui.painter();
    p.line_segment([a, b], Stroke::new(3., ink.line));
    if knot.x > a.x {
        let mut mesh = egui::Mesh::default();
        for (pt, color) in [(a, ink.rose), (knot, ink.accent)] {
            mesh.colored_vertex(pt - vec2(0., 1.5), color);
            mesh.colored_vertex(pt + vec2(0., 1.5), color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        p.add(mesh);
    }
    if t > 0. {
        p.circle_filled(knot, 10. + t, ink.accent.gamma_multiply(t * 0.18));
    }
    p.circle_filled(knot, 4.8 + t, ink.accent);
    p.circle_filled(knot, 2.5 + t, ink.on_accent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput};
    #[test]
    fn track_endpoints_fast_click_and_keyboard_run_on_the_same_range() {
        let ctx = Context::default();
        let mut amount = 0.72;
        let mut run = |events: Vec<Event>, enabled: bool| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(306., 100.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        percent(ui, "Clarity", &mut amount, 0.3..=1., Readout::Editable);
                    });
                },
            );
            output.textures_delta.clear();
            let track = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::LineSegment { points, stroke } if stroke.width == 3. => {
                        Some(*points)
                    }
                    _ => None,
                })
                .expect("track");
            (amount, track)
        };
        let (_, track) = run(vec![], true);
        let click = |pos| {
            let pointer = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), pointer(true), pointer(false)]
        };
        let right = Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for (fraction, value) in [(0., 0.3), (1., 1.), (0.5, 0.65)] {
            let (result, _) = run(click(track[0].lerp(track[1], fraction)), true);
            assert_eq!(result, value, "click at {fraction}");
        }
        assert_eq!(run(vec![right], true).0, 0.66);
        run(vec![], false);
        assert_eq!(run(click(track[0]), false).0, 0.66);
    }
}
