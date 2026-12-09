//! Lake dock volume. Raw wheel events are discrete five-point adjustments;
//! smoothed scroll tails must never produce a second preference write.
use danmakuvoice::PreviewAction;
use eframe::egui::{self, Align2, FontId, Key, Rect, Sense, Ui, pos2};

#[derive(Default)]
pub struct LakeVolume {
    queued: Option<u8>,
    sent: Option<u8>,
    hint_until: f64,
    mute_after_level: Option<bool>,
}

pub struct VolumeArea {
    pub slider: Rect,
    pub dock: Rect,
}

impl LakeVolume {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        area: VolumeArea,
        view: &crate::bridge::View,
        busy: bool,
        reduced: bool,
        night: bool,
    ) -> Option<PreviewAction> {
        let VolumeArea {
            slider: bounds,
            dock: wheel_bounds,
        } = area;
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
        let mut adjusted = false;
        ui.input(|i| {
            for event in &i.events {
                next = match event {
                    egui::Event::MouseWheel { delta, .. } if hovered && delta.y != 0. => {
                        step(next, delta.y > 0.)
                    }
                    egui::Event::Key {
                        key, pressed: true, ..
                    } if focused => match key {
                        Key::Home => 0,
                        Key::End => 100,
                        Key::ArrowLeft | Key::ArrowDown => step(next, false),
                        Key::ArrowRight | Key::ArrowUp => step(next, true),
                        _ => continue,
                    },
                    _ => continue,
                };
                adjusted = true;
            }
        });
        let now = ui.input(|i| i.time);
        if adjusted {
            self.hint_until = now + 1.2;
            self.mute_after_level = None;
        }
        if next != value || adjusted && view.muted {
            self.queued = Some(next);
        }
        let muted = next == 0;
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                true,
                f64::from(next),
                if view.english {
                    "Speech volume"
                } else {
                    "播报音量"
                },
            )
        });
        let adjusting = now < self.hint_until;
        let alpha = if reduced {
            u8::from(adjusting) as f32
        } else {
            ui.ctx()
                .animate_bool_with_time(response.id.with("hint"), adjusting, 0.2)
        };
        let paint = ui.painter();
        let y = bounds.bottom() - 4.;
        let track = egui::Color32::from_white_alpha(if night { 41 } else { 97 });
        let thickness = 1.5 + if focused { 1. } else { alpha };
        let mut toggle = response.clicked();
        if muted {
            let mut x = bounds.left();
            while x < bounds.right() {
                paint.hline(
                    x..=(x + 4.).min(bounds.right()),
                    y,
                    egui::Stroke::new(thickness, track),
                );
                x += 7.;
            }
            if !adjusting {
                let rect = Rect::from_min_size(
                    pos2(wheel_bounds.right() + 8., wheel_bounds.center().y - 13.),
                    egui::vec2(70., 26.),
                );
                let badge = ui.put(
                    rect,
                    egui::Button::new(
                        egui::RichText::new(if view.english { "Muted" } else { "已静音" })
                            .color(egui::Color32::from_rgb(255, 154, 176)),
                    )
                    .corner_radius(13)
                    .fill(egui::Color32::from_rgba_unmultiplied(20, 19, 34, 148)),
                );
                toggle |= badge.clicked();
                if badge.clicked() {
                    response.request_focus();
                }
            }
        } else {
            paint.hline(bounds.x_range(), y, egui::Stroke::new(thickness, track));
            let width = bounds.width() * f32::from(next) / 100.;
            let mut fill = egui::Mesh::default();
            for (x, color) in [
                (bounds.left(), egui::Color32::from_rgb(242, 167, 195)),
                (
                    bounds.left() + width,
                    egui::Color32::from_rgb(200, 182, 240),
                ),
            ] {
                fill.colored_vertex(pos2(x, y - thickness / 2.), color);
                fill.colored_vertex(pos2(x, y + thickness / 2.), color);
            }
            fill.add_triangle(0, 1, 2);
            fill.add_triangle(2, 1, 3);
            paint.add(fill);
        }
        if alpha > 0. {
            let track = crate::voices::water_ink(night).gamma_multiply(alpha);
            let at = wheel_bounds.right_top() + egui::vec2(12., 3.);
            let number = ui.painter().text(
                at,
                Align2::LEFT_TOP,
                next.to_string(),
                FontId::new(24., egui::FontFamily::Name(crate::fonts::ITALIC.into())),
                track,
            );
            if ui.ctx().content_rect().width() > 820. {
                ui.painter().text(
                    number.right_bottom() + egui::vec2(8., -2.),
                    Align2::LEFT_BOTTOM,
                    if view.english {
                        "Scroll to adjust"
                    } else {
                        "滚轮调节"
                    },
                    FontId::proportional(11.),
                    track,
                );
            }
            if adjusting {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        self.hint_until - now,
                    ));
            }
        }
        if toggle {
            self.mute_after_level = Some(!self.mute_after_level.unwrap_or(muted));
        }
        if busy {
            return None;
        }
        if let Some(value) = self.queued.take()
            && (value != saved || view.muted)
        {
            self.sent = Some(value);
            return Some(PreviewAction::VolumePercent(value));
        }
        if let Some(value) = self.mute_after_level.take() {
            self.sent = Some(if value {
                0
            } else if view.volume == 0 {
                100
            } else {
                view.volume
            });
            return Some(PreviewAction::Muted(value));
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
