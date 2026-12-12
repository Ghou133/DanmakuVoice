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
    max_width: f32,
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
    let service = ui.painter().layout_no_wrap(
        view.voices
            .current_service(view.english)
            .unwrap_or("")
            .to_owned(),
        FontId::new(15., FontFamily::Name(crate::fonts::ITALIC.into())),
        ink,
    );
    job.wrap.max_width = (max_width - 68. - service.size().x).clamp(24., 190.);
    job.wrap.max_rows = 1;
    let title = ui.painter().layout_job(job);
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

/// The lake menu is anchored to the existing waterline. A live room reserves
/// one line for the current message, even during pauses between jobs.
pub(crate) fn picker_rect(
    window: egui::Rect,
    rows: usize,
    feedback: bool,
    live: bool,
) -> egui::Rect {
    let mut panel = danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Voice);
    panel.max.y = window.bottom() - 138.;
    let height = 122.
        + 62. * rows.clamp(1, 9) as f32
        + if feedback { 48. } else { 0. }
        + if live { 42. } else { 0. };
    panel.min.y = panel.bottom() - height.min(520.).min((window.height() - 186.).max(1.));
    panel
}

use crate::settings_ui::{Ink, line, switch_track};
use egui::{
    Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, WidgetInfo,
    WidgetType, vec2,
};

fn hover_amount(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool_with_time(
        r.id.with("heat"),
        r.hovered() || r.has_focus(),
        ui.style().animation_time,
    )
}

fn tab(ui: &Ui, rect: Rect, label: &str, id: &'static str, selected: bool) -> Response {
    let ink = Ink::new(ui);
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), selected, label));
    let heat = hover_amount(ui, &r);
    let amount =
        ui.ctx()
            .animate_bool_with_time(r.id.with("active"), selected, ui.style().animation_time);
    let p = ui.painter();
    let color = ink.secondary.lerp_to_gamma(ink.accent, amount.max(heat));
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.),
        color,
    );
    if amount > 0. {
        let center = rect.center_bottom() - vec2(0., 1.);
        p.rect_filled(
            Rect::from_center_size(center, vec2(28. * amount, 2.)),
            1.,
            color,
        );
    }
    ink.focus(ui, rect, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn header(
    ui: &mut Ui,
    state: VoiceListState,
    room: Option<&danmakuvoice::NativeRoomFrame>,
    queue: &mut bool,
) -> Option<VoiceAction> {
    let ink = Ink::new(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    if let Some(room) = room {
        let label = if state.english { "Voices" } else { "声音" };
        let first = Rect::from_min_size(row.min, vec2(75., row.height()));
        if tab(ui, first, label, "voices", !*queue).clicked() {
            *queue = false;
        }
        let pending = if state.english { "Up next" } else { "待播" };
        let count = format!("{pending} {}", room.pending_live.len());
        let second = Rect::from_min_size(first.right_top(), vec2(102., row.height()));
        if tab(ui, second, &count, "queue", *queue).clicked() {
            *queue = true;
        }
    } else {
        *queue = false;
        let mut text = egui::text::LayoutJob::default();
        text.append(
            "NOW READING",
            0.,
            egui::TextFormat {
                font_id: FontId::new(12., egui::FontFamily::Name(crate::fonts::NUMERAL.into())),
                extra_letter_spacing: 2.5,
                color: ink.secondary,
                ..Default::default()
            },
        );
        let galley = ui.painter().layout_job(text);
        ui.painter().galley(
            row.left_center() + vec2(5., -galley.size().y / 2.),
            galley,
            ink.secondary,
        );
    }
    let label = if state.english { "Speech" } else { "播报" };
    let rect = Rect::from_center_size(row.right_center() - vec2(53., 0.), vec2(106., row.height()));
    let r = ui.interact(rect, ui.id().with("speak"), Sense::click());
    r.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Checkbox,
            state.enabled && ui.is_enabled(),
            state.speech,
            label,
        )
    });
    let heat = hover_amount(ui, &r);
    let p = ui.painter();
    p.rect_filled(rect, 12., ink.wash.gamma_multiply(heat));
    p.text(
        rect.right_center() - vec2(48., 0.),
        Align2::RIGHT_CENTER,
        label,
        FontId::proportional(13.),
        ink.text,
    );
    switch_track(ui, &r, rect.right_center() - vec2(22., 0.), state.speech);
    ink.focus(ui, rect, &r);
    (state.enabled && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked())
        .then_some(VoiceAction::Speech(!state.speech))
}

pub(super) fn preview_button(ui: &Ui, rect: Rect, label: &str, enabled: bool) -> Response {
    let ink = Ink::new(ui);
    let r = ui.interact(rect, ui.id().with("preview"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled() && enabled, label));
    let heat = hover_amount(ui, &r);
    let c = rect.center();
    let p = ui.painter();
    let radius = 16. + 1.5 * heat - u8::from(r.is_pointer_button_down_on()) as f32 * 2.;
    let color = ink.accent.lerp_to_gamma(ink.rose, heat * 0.56);
    p.circle_filled(c, radius, color.gamma_multiply(0.12 + heat * 0.10));
    p.circle_stroke(
        c,
        radius,
        Stroke::new(1., color.gamma_multiply(0.32 + heat * 0.42)),
    );
    p.add(Shape::convex_polygon(
        vec![c + vec2(-3.5, -6.), c + vec2(6.5, 0.), c + vec2(-3.5, 6.)],
        color,
        Stroke::NONE,
    ));
    ink.focus(ui, rect, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub(super) fn equalizer(ui: &Ui, c: Pos2, color: Color32, selected: bool, animate: bool) {
    let time = if animate && selected {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(60));
        ui.input(|i| i.time) as f32
    } else {
        0.
    };
    let p = ui.painter();
    for (i, base) in [3., 6., 9., 5., 2.5].into_iter().enumerate() {
        let height = base * (0.8 + 0.32 * (time * 3.5 + i as f32 * 0.96).sin());
        let center = c + vec2((i as f32 - 2.) * 4., 0.);
        p.rect_filled(
            Rect::from_center_size(center, vec2(2.2, 2. * height)),
            1.,
            color,
        );
    }
}

fn voice_row(ui: &mut Ui, row: &Row, state: VoiceListState, animate: bool) -> Option<VoiceAction> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
    let ink = Ink::new(ui);
    let right = rect.right() - 54.;
    let target = Rect::from_min_max(rect.min, egui::pos2(right, rect.bottom()));
    let choice = ui.interact(target, ui.id().with("select"), Sense::click());
    choice.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Button,
            ui.is_enabled() && state.enabled,
            row.selected,
            &row.name,
        )
    });
    let service = row.service.label(state.english);
    let recovery = row.recoverable();
    let badge = if recovery {
        row.recovery_label(state.english)
    } else if row.selected {
        if state.english {
            "Default"
        } else {
            "当前默认"
        }
    } else if state.english {
        "Set as default"
    } else {
        "设为默认"
    };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let selected = ui.ctx().animate_bool_with_time(
            choice.id.with("selected"),
            row.selected,
            ui.style().animation_time,
        );
        let heat = hover_amount(ui, &choice);
        p.rect_filled(
            rect,
            13.,
            ink.accent.gamma_multiply(0.105 * selected + 0.055 * heat),
        );
        let color = ink.secondary.lerp_to_gamma(ink.rose, selected.max(heat));
        equalizer(
            ui,
            rect.left_center() + vec2(23., 0.),
            color,
            row.selected,
            animate,
        );
        let start = rect.left_center() + vec2(45., 0.);
        line(
            p,
            start - vec2(0., 10.),
            right - start.x - 4.,
            &row.name,
            FontId::new(16., egui::FontFamily::Name(crate::fonts::DISPLAY.into())),
            ink.text,
        );
        let service_box = line(
            p,
            start + vec2(0., 11.),
            right - start.x - 4.,
            service,
            FontId::proportional(12.),
            ink.secondary,
        );
        let note = service_box.right_center() + vec2(13., 0.);
        if recovery || row.selected || heat > 0. {
            let color = if recovery && row.status == Status::Unknown {
                if row.selected {
                    ink.accent
                } else {
                    ink.secondary
                }
            } else if recovery {
                ink.rose
            } else if row.selected {
                ink.accent
            } else {
                ink.accent.gamma_multiply(heat)
            };
            p.circle_filled(note - vec2(6.5, 0.), 1.25, color);
            line(
                p,
                note,
                right - note.x - 2.,
                badge,
                FontId::proportional(12.),
                color,
            );
        }
        ink.focus(ui, target, &choice);
    }
    let choice = choice
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{} · {service} · {badge}", row.name));
    let preview_rect = Rect::from_center_size(rect.right_center() - vec2(28., 0.), vec2(46., 46.));
    let preview = preview_button(
        ui,
        preview_rect,
        if state.english { "Preview" } else { "试听" },
        state.enabled,
    );
    if state.enabled && recovery && choice.clicked() {
        let goal = if row.selected {
            recovery::Goal::Wake
        } else {
            recovery::Goal::Select
        };
        Some(VoiceAction::Recover(row.id.clone(), goal))
    } else if state.enabled && preview.clicked() && recovery && row.status != Status::Unknown {
        Some(VoiceAction::Recover(
            row.id.clone(),
            recovery::Goal::Preview,
        ))
    } else if state.enabled && preview.clicked() {
        Some(VoiceAction::Audition(
            danmakuvoice::preview_sounds::LakeAudition::Preset(row.id.clone()),
        ))
    } else if state.enabled && choice.clicked() && !row.selected {
        Some(VoiceAction::Default(DefaultPresetEdit {
            revision: state.revision,
            id: row.id.clone(),
        }))
    } else {
        None
    }
}

fn current(ui: &mut Ui, room: &danmakuvoice::NativeRoomFrame, english: bool) {
    let ink = Ink::new(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    let text = room
        .now_reading()
        .map(|(name, text)| format!("{name} · {text}"));
    let label = text.as_deref().unwrap_or(if english {
        "No speech in progress"
    } else {
        "暂时没有正在播报的弹幕"
    });
    let status = if english { "Now" } else { "当前" };
    let p = ui.painter();
    let color = if text.is_some() {
        ink.live
    } else {
        ink.secondary
    };
    p.circle_filled(rect.left_center() + vec2(10., 0.), 3., color);
    let left = rect.left_center() + vec2(21., 0.);
    let start =
        line(p, left, 45., status, FontId::proportional(12.), color).right_center() + vec2(10., 0.);
    line(
        p,
        start,
        rect.right() - start.x - 6.,
        label,
        FontId::proportional(12.5),
        ink.secondary,
    );
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{status} {label}")));
    response.on_hover_text(label);
}

fn pending(ui: &mut Ui, room: &danmakuvoice::NativeRoomFrame, english: bool) {
    let ink = Ink::new(ui);
    if room.pending_live.is_empty() {
        let label = if english {
            "Nothing waiting to play"
        } else {
            "没有排队中的播报"
        };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.5),
            ink.secondary,
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 1.;
    for (index, job) in room.pending_live.iter().enumerate() {
        let (rect, r) = ui.allocate_exact_size(
            vec2(ui.available_width(), 32.),
            Sense::focusable_noninteractive(),
        );
        let name = &job.viewer;
        let text = if job.message.is_empty() {
            &job.spoken
        } else {
            &job.message
        };
        r.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                ui.is_enabled(),
                format!("{} · {name} · {text}", index + 1),
            )
        });
        if !ui.is_rect_visible(rect) && !r.has_focus() {
            continue;
        }
        let p = ui.painter();
        if r.hovered() || r.has_focus() {
            p.rect_filled(rect, 9., ink.wash);
        }
        ink.focus(ui, rect, &r);
        let start = rect.left_center();
        p.text(
            start + vec2(13., 0.),
            Align2::CENTER_CENTER,
            (index + 1).to_string(),
            FontId::proportional(12.),
            ink.quiet,
        );
        line(
            p,
            start + vec2(31., 0.),
            78.,
            name,
            FontId::proportional(13.),
            ink.accent,
        );
        line(
            p,
            start + vec2(118., 0.),
            rect.width() - 126.,
            text,
            FontId::proportional(13.),
            ink.text,
        );
        r.on_hover_text(if job.spoken.is_empty() {
            text
        } else {
            &job.spoken
        });
    }
}

fn footer(ui: &mut Ui, english: bool) -> Option<VoiceAction> {
    let ink = Ink::new(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let mut action = None;
    let p = ui.painter();
    p.hline(rect.x_range(), rect.top() - 2., Stroke::new(1., ink.line));
    for add in [false, true] {
        let label = match (add, english) {
            (false, false) => "管理声音",
            (false, true) => "Manage voices",
            (true, false) => "添加声音",
            (true, true) => "Add a voice",
        };
        let color = if add { ink.accent } else { ink.secondary };
        let galley = p.layout_no_wrap(label.into(), FontId::proportional(13.5), color);
        let size = vec2(galley.size().x + 38., 34.);
        let x = if add {
            rect.right() - size.x / 2.
        } else {
            rect.left() + size.x / 2.
        };
        let link = Rect::from_center_size(egui::pos2(x, rect.center().y + 2.), size);
        let r = ui.interact(link, ui.id().with(("link", add)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
        let heat = hover_amount(ui, &r);
        p.rect_filled(link, 12., ink.wash.gamma_multiply(heat));
        ink.focus(ui, link, &r);
        let text = link.left_center() + vec2(if add { 29. } else { 8. }, -galley.size().y / 2.);
        p.galley(text, galley, color);
        if add {
            let c = link.left_center() + vec2(16., 0.);
            p.hline(c.x - 5. ..=c.x + 5., c.y, Stroke::new(1.4, color));
            p.vline(c.x, c.y - 5. ..=c.y + 5., Stroke::new(1.4, color));
        } else {
            crate::settings_ui::chevron(p, link.right_center() - vec2(15. - heat * 2., 0.), color);
        }
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            action = Some(if add {
                VoiceAction::Add
            } else {
                VoiceAction::Manage
            });
        }
    }
    action
}

impl VoicePanel {
    pub fn picker(
        &self,
        ui: &mut Ui,
        state: VoiceListState,
        room: Option<&danmakuvoice::NativeRoomFrame>,
        queue: &mut bool,
        animate: bool,
    ) -> Option<VoiceAction> {
        let mut action = header(ui, state, room, queue);
        if let Some(room) = room {
            current(ui, room, state.english);
        }
        ui.add_space(2.);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 53.).max(30.);
        let mut body = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("picker-list", *queue))
                .max_rect(Rect::from_min_size(
                    ui.cursor().min,
                    vec2(ui.available_width(), height),
                )),
        );
        body.set_clip_rect(body.max_rect().intersect(ui.clip_rect()));
        let phase = ui.ctx().animate_bool_with_time(
            ui.id().with("next-tab"),
            *queue,
            ui.style().animation_time,
        );
        body.multiply_opacity(0.55 + 0.45 * if *queue { phase } else { 1. - phase });
        egui::ScrollArea::vertical()
            .id_salt("saved-picker")
            .max_height(height)
            .min_scrolled_height(1.)
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                if *queue && let Some(room) = room {
                    pending(ui, room, state.english);
                    return;
                }
                if self.rows.is_empty() {
                    let ink = Ink::new(ui);
                    let tr = |zh, en| if state.english { en } else { zh };
                    ui.horizontal(|ui| {
                        ui.set_height(56.);
                        ui.add_space(5.);
                        ui.label(
                            egui::RichText::new(tr("还没有声音", "No saved voices"))
                                .color(ink.secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = tr("播放测试音", "Play test tone");
                            if ui
                                .add_enabled(
                                    state.enabled,
                                    egui::Button::new(egui::RichText::new(label).color(ink.accent))
                                        .min_size(vec2(105., 34.))
                                        .corner_radius(17.),
                                )
                                .clicked()
                            {
                                action = Some(VoiceAction::Audition(
                                    danmakuvoice::preview_sounds::LakeAudition::Tone,
                                ));
                            }
                        });
                    });
                }
                for row in &self.rows {
                    let clicked = ui
                        .push_id(&row.id, |ui| voice_row(ui, row, state, animate))
                        .inner;
                    if clicked.is_some() {
                        action = clicked;
                    }
                }
            });
        ui.advance_cursor_after_rect(body.max_rect());
        ui.add_space(4.);
        footer(ui, state.english).or(action)
    }
}
