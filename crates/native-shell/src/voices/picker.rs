use super::*;
pub(crate) fn water_ink(night: bool) -> egui::Color32 {
    if night {
        egui::Color32::from_rgba_unmultiplied(245, 242, 248, 168)
    } else {
        egui::Color32::from_rgba_unmultiplied(248, 244, 252, 204)
    }
}

pub(crate) fn dock(
    ui: &egui::Ui,
    origin: egui::Pos2,
    view: &crate::bridge::View,
    night: bool,
) -> egui::Response {
    use egui::{FontFamily, FontId, Rect, Stroke, vec2};
    let ink = water_ink(night);
    let name = view.voices.current_name().unwrap_or(if view.english {
        "Choose a voice"
    } else {
        "选择声音"
    });
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        FontId::new(18., FontFamily::Name(crate::fonts::DISPLAY.into())),
        if view.muted || view.volume == 0 {
            ink.gamma_multiply(0.45)
        } else {
            ink
        },
    );
    job.wrap.max_width = 190.;
    job.wrap.max_rows = 1;
    let title = ui.painter().layout_job(job);
    let service = ui.painter().layout_no_wrap(
        view.voices
            .current_service(view.english)
            .unwrap_or("")
            .to_owned(),
        FontId::new(15., FontFamily::Name(crate::fonts::ITALIC.into())),
        ink,
    );
    let width = (title.size().x + service.size().x + 68.).max(145.);
    let rect = Rect::from_min_size(origin, vec2(width, 32.));
    let switch = ui.interact(rect, ui.id().with("voice-switch"), egui::Sense::click());
    switch.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let center = rect.left_center();
    let provider_x = center.x + 16. + title.size().x + 12.;
    ui.painter()
        .galley(center + vec2(16., -title.size().y / 2.), title, ink);
    let arrow = egui::pos2(provider_x + service.size().x + 16., center.y);
    ui.painter().galley(
        egui::pos2(provider_x, center.y - service.size().y / 2.),
        service,
        ink,
    );
    ui.painter().add(egui::Shape::line(
        vec![
            arrow + vec2(-3., 1.),
            arrow + vec2(0., -2.),
            arrow + vec2(3., 1.),
        ],
        Stroke::new(1., ink),
    ));
    if switch.has_focus() {
        ui.painter()
            .rect_stroke(rect, 8, Stroke::new(1., ink), egui::StrokeKind::Inside);
    }
    switch
}

/// The lake menu uses CSS pixels (egui points), including the 138-point bottom inset.
pub(crate) fn picker_rect(window: egui::Rect, rows: usize, feedback: bool) -> egui::Rect {
    let mut panel = danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Voice);
    panel.max.y = window.bottom() - 138.;
    let height = 104. + 54. * rows.clamp(1, 9) as f32 + if feedback { 36. } else { 0. };
    panel.min.y = panel.bottom() - height.min(520.).min((window.height() - 150.).max(1.));
    panel
}

#[derive(Default)]
pub(crate) struct PickerMotion {
    open: bool,
    start: f64,
}

impl PickerMotion {
    pub fn pose(&mut self, ui: &egui::Ui, open: bool, reduced: bool) -> f32 {
        let now = ui.input(|i| i.time);
        if open != self.open {
            self.start = now;
            self.open = open;
        }
        if reduced || !open && self.start == 0. {
            return u8::from(open) as f32;
        }
        let duration = if open { 0.30 } else { 0.18 };
        let t = ((now - self.start) / duration).clamp(0., 1.) as f32;
        if t < 1. {
            ui.ctx().request_repaint();
        }
        if open {
            crate::drawer_motion::ease(t, (0.3, 1.3), (0.5, 1.))
        } else {
            1. - crate::drawer_motion::ease(t, (0.4, 0.), (1., 1.))
        }
    }
}

impl VoicePanel {
    pub fn picker(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
        revision: u64,
        animate: bool,
    ) -> Option<VoiceAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.weak(
                egui::RichText::new("NOW READING")
                    .font(egui::FontId::new(
                        12.,
                        egui::FontFamily::Name(crate::fonts::NUMERAL.into()),
                    ))
                    .extra_letter_spacing(2.5),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if english { "Speech" } else { "播报" };
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(83., 22.), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, speech, label)
                });
                let track = egui::Rect::from_center_size(
                    rect.right_center() - egui::vec2(18., 0.),
                    egui::vec2(36., 20.),
                );
                let paint = ui.painter();
                let dark = ui.visuals().dark_mode;
                let on_color = if dark {
                    egui::Color32::from_rgb(218, 175, 218)
                } else {
                    egui::Color32::from_rgb(146, 81, 149)
                };
                let off_color = if dark {
                    egui::Color32::from_white_alpha(41)
                } else {
                    egui::Color32::from_rgba_unmultiplied(42, 35, 64, 46)
                };
                let level = if animate {
                    ui.ctx()
                        .animate_bool_with_time(response.id.with("speech"), speech, 0.3)
                } else {
                    u8::from(speech) as f32
                };
                paint.rect_filled(track, 10, off_color.lerp_to_gamma(on_color, level));
                let x = track.left() + 10. + 16. * level;
                let on_thumb = if dark {
                    egui::Color32::from_rgb(22, 19, 29)
                } else {
                    egui::Color32::WHITE
                };
                paint.circle_filled(
                    egui::pos2(x, track.center().y),
                    7.,
                    ui.visuals()
                        .weak_text_color()
                        .lerp_to_gamma(on_thumb, level),
                );
                paint.text(
                    track.left_center() - egui::vec2(8., 0.),
                    egui::Align2::RIGHT_CENTER,
                    label,
                    egui::FontId::proportional(12.),
                    ui.visuals().text_color(),
                );
                if response.has_focus() {
                    paint.rect_stroke(
                        rect,
                        10,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                if enabled && response.clicked() {
                    action = Some(VoiceAction::Speech(!speech));
                }
            });
        });
        ui.add_space(8.);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 34.).max(30.);
        egui::ScrollArea::vertical()
            .id_salt("saved-picker")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.rows.is_empty() {
                    ui.label(if english {
                        "No saved voices"
                    } else {
                        "还没有声音"
                    });
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(if english {
                                "Play test tone"
                            } else {
                                "播放测试音"
                            })
                            .frame(false),
                        )
                        .clicked()
                    {
                        action = Some(VoiceAction::Audition(
                            danmakuvoice::preview_sounds::LakeAudition::Tone,
                        ));
                    }
                }
                for row in &self.rows {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 52.),
                        egui::Sense::hover(),
                    );
                    ui.push_id(&row.id, |ui| {
                        let choice =
                            ui.interact(rect, ui.id().with("select"), egui::Sense::click());
                        choice.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                enabled,
                                row.selected,
                                &row.name,
                            )
                        });
                        let preview_rect = egui::Rect::from_center_size(
                            rect.right_center() - egui::vec2(24., 0.),
                            egui::vec2(36., 32.),
                        );
                        // Always register the preview target so Tab can reach it before hover.
                        let preview = ui.interact(
                            preview_rect,
                            ui.id().with("preview"),
                            egui::Sense::click(),
                        );
                        let label = if english { "Preview" } else { "试听" };
                        preview.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                        });
                        let hot = ui.rect_contains_pointer(rect)
                            || choice.has_focus()
                            || preview.has_focus();
                        let paint = ui.painter();
                        let ink = ui.visuals().text_color();
                        let accent = if ui.visuals().dark_mode {
                            egui::Color32::from_rgb(242, 167, 195)
                        } else {
                            egui::Color32::from_rgb(157, 65, 105)
                        };
                        let wave = rect.left_center() + egui::vec2(23., 0.);
                        if row.selected {
                            let time = if animate {
                                ui.input(|i| i.time) as f32
                            } else {
                                0.
                            };
                            if animate && ui.is_rect_visible(rect) {
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_millis(60));
                            }
                            for n in 0..4 {
                                let height = 2. + 4. * (time * 3.5 + n as f32 * 0.9).sin().abs();
                                let x = wave.x - 6. + n as f32 * 4.;
                                paint.vline(
                                    x,
                                    wave.y - height..=wave.y + height,
                                    egui::Stroke::new(2., ink),
                                );
                            }
                        } else {
                            let points = (0..17)
                                .map(|n| {
                                    wave + egui::vec2(n as f32 - 8., (n as f32 * 0.6).sin() * 3.)
                                })
                                .collect();
                            paint.add(egui::Shape::line(points, egui::Stroke::new(1.5, ink)));
                        }
                        paint
                            .with_clip_rect(
                                rect.shrink2(egui::vec2(55., 0.)).intersect(ui.clip_rect()),
                            )
                            .text(
                                rect.left_center() + egui::vec2(55., 0.),
                                egui::Align2::LEFT_CENTER,
                                &row.name,
                                egui::FontId::new(
                                    16.,
                                    egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
                                ),
                                if row.selected { accent } else { ink },
                            );
                        if hot {
                            let c = preview_rect.center();
                            paint.circle_filled(c, 15., ui.visuals().faint_bg_color);
                            paint.add(egui::Shape::closed_line(
                                vec![
                                    c + egui::vec2(-4., -6.),
                                    c + egui::vec2(6., 0.),
                                    c + egui::vec2(-4., 6.),
                                ],
                                egui::Stroke::new(1.2, ink),
                            ));
                        } else {
                            paint.text(
                                preview_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                row.service.label(english),
                                egui::FontId::proportional(12.),
                                ui.visuals().weak_text_color(),
                            );
                        }
                        let progress = if animate {
                            ui.ctx()
                                .animate_bool_with_time(ui.id().with("underline"), hot, 0.45)
                        } else {
                            u8::from(hot) as f32
                        };
                        if progress > 0. {
                            let left = rect.left() + 12.;
                            paint.hline(
                                left..=left + (rect.width() - 24.) * progress,
                                rect.bottom() - 1.,
                                egui::Stroke::new(1., accent.gamma_multiply(0.7)),
                            );
                        }
                        if enabled && preview.clicked() {
                            action = Some(VoiceAction::Audition(
                                danmakuvoice::preview_sounds::LakeAudition::Preset(row.id.clone()),
                            ));
                        } else if enabled && choice.clicked() && !row.selected {
                            action = Some(VoiceAction::Default(DefaultPresetEdit {
                                revision,
                                id: row.id.clone(),
                            }));
                        }
                    });
                }
            });
        ui.add_space(6.);
        ui.separator();
        let link_ink = ui.visuals().weak_text_color();
        let link = |label| {
            egui::Button::new(egui::RichText::new(label).size(12.).color(link_ink)).frame(false)
        };
        ui.horizontal(|ui| {
            if ui
                .add(link(if english {
                    "Manage voices"
                } else {
                    "管理声音"
                }))
                .clicked()
            {
                action = Some(VoiceAction::Manage);
            }
            ui.weak("›");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(link(if english {
                        "Add a voice"
                    } else {
                        "添加声音"
                    }))
                    .clicked()
                {
                    action = Some(VoiceAction::Add);
                }
                ui.weak("+");
            });
        });
        action
    }
}
