//! Lake dock volume. Raw wheel events are discrete five-point adjustments;
//! smoothed scroll tails must never produce a second preference write.
use danmakuvoice::PreviewAction;
use eframe::egui::{self, Align2, FontId, Key, Rect, Sense, Ui, pos2};

#[derive(Default)]
pub struct LakeVolume {
    queued: Option<u8>,
    sent: Option<u8>,
}

impl LakeVolume {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        wheel_bounds: Rect,
        view: &crate::bridge::View,
        busy: bool,
    ) -> Option<PreviewAction> {
        let saved = if view.muted { 0 } else { view.volume };
        if !busy {
            self.sent = None;
        }
        let value = self.queued.or(self.sent).unwrap_or(saved);
        let response = ui.interact(bounds, ui.id().with("lake-volume"), Sense::click());
        if response.clicked() {
            response.request_focus();
        }
        let hovered = ui.rect_contains_pointer(wheel_bounds);
        let mut next = value;
        let focused = response.has_focus();
        ui.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::MouseWheel { delta, .. } if hovered && delta.y != 0. => {
                        next = step(next, delta.y > 0.);
                    }
                    egui::Event::Key {
                        key, pressed: true, ..
                    } if focused => match key {
                        Key::Home => next = 0,
                        Key::End => next = 100,
                        Key::ArrowLeft | Key::ArrowDown => next = step(next, false),
                        Key::ArrowRight | Key::ArrowUp => next = step(next, true),
                        _ => {}
                    },
                    _ => {}
                }
            }
        });
        if next != value {
            self.queued = Some(next);
        }
        let muted = next == 0;
        let text = if muted && view.english {
            "Muted · 0%".to_string()
        } else if muted {
            "已静音 · 0%".to_string()
        } else {
            format!("{next}%")
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
        let visuals = ui.style().interact(&response);
        let line = Rect::from_min_max(pos2(bounds.left(), bounds.bottom() - 3.), bounds.max);
        ui.painter().text(
            bounds.center(),
            Align2::CENTER_CENTER,
            &text,
            FontId::proportional(13.),
            visuals.text_color(),
        );
        ui.painter()
            .rect_filled(line, 1., ui.visuals().weak_text_color());
        let fill = Rect::from_min_max(
            line.min,
            pos2(
                line.left() + line.width() * f32::from(next) / 100.,
                line.bottom(),
            ),
        );
        ui.painter().rect_filled(fill, 1., visuals.text_color());
        if busy {
            return None;
        }
        if let Some(value) = self.queued.take() {
            if value != saved {
                self.sent = Some(value);
                return Some(PreviewAction::VolumePercent(value));
            }
        } else if response.clicked() {
            return Some(PreviewAction::Muted(!muted));
        }
        None
    }
}
fn step(value: u8, up: bool) -> u8 {
    if up {
        value.saturating_add(5).min(100)
    } else {
        value.saturating_sub(5)
    }
}
