//! One continuous editor. The canvas and clarity controls write through,
//! while the source configuration stays a draft until explicitly saved.
use super::{
    NativeOverlaySource, OverlayAction, OverlayCorner, OverlayNames, OverlaySettings, OverlayView,
    native_window,
};
use crate::settings_ui::{self as skin, Ink, Readout, hint, line, percent};
use eframe::egui::{
    self, Align, Align2, Button, FontId, Layout, Rect, Sense, Stroke, StrokeKind, Ui, vec2,
};

#[derive(Default)]
pub(super) struct Review {
    pub(super) discard: bool,
    reset_address: bool,
}

impl Review {
    pub(super) fn header(
        &mut self,
        ui: &mut Ui,
        english: bool,
        enabled: bool,
        changes: (bool, bool),
        action: &mut Option<OverlayAction>,
        draft: &OverlaySettings,
    ) -> bool {
        let ink = Ink::new(ui);
        let tr = |zh, en| if english { en } else { zh };
        let mut back = false;
        let (dirty, need_start) = changes;
        if !dirty {
            self.discard = false;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.spacing_mut().button_padding.x = 8.;
            if ui
                .add_enabled(
                    enabled,
                    Button::new(tr("返回设置", "Back to settings"))
                        .min_size(vec2(78., 34.))
                        .corner_radius(17),
                )
                .clicked()
            {
                if dirty {
                    self.discard = true;
                } else {
                    back = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if dirty || need_start {
                    if ui
                        .add_enabled(
                            enabled,
                            ink.primary(tr("保存叠加层设置", "Save overlay settings")),
                        )
                        .clicked()
                    {
                        *action = Some(OverlayAction::Save(draft.clone()));
                        self.discard = false;
                    }
                    if dirty && ui.available_width() > 52. {
                        ui.label(
                            egui::RichText::new(tr("未保存", "Draft"))
                                .color(ink.rose)
                                .size(12.),
                        );
                    }
                } else {
                    ui.label(
                        egui::RichText::new(if enabled {
                            tr("全部已保存", "All saved")
                        } else {
                            tr("处理中…", "Working…")
                        })
                        .color(ink.live)
                        .size(13.),
                    );
                }
            });
        });
        if self.discard {
            hint(
                ui,
                tr(
                    "还有未保存的更改。已经自动保存的画面不受影响。",
                    "Discard unsaved edits? Autosaved layout changes are kept.",
                ),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("继续编辑", "Keep editing")).clicked() {
                    self.discard = false;
                }
                if ui
                    .add_enabled(
                        enabled,
                        Button::new(
                            egui::RichText::new(tr("放弃修改并返回", "Discard and go back"))
                                .color(ink.rose),
                        ),
                    )
                    .clicked()
                {
                    back = true;
                }
            });
        }
        back
    }
}

pub(super) struct Details<'a> {
    pub(super) english: bool,
    pub(super) web: bool,
    pub(super) output: Option<&'a NativeOverlaySource>,
    pub(super) saved: &'a OverlayView,
    pub(super) review: &'a mut Review,
}

impl Details<'_> {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        draft: &mut OverlaySettings,
        action: &mut Option<OverlayAction>,
    ) {
        let tr = |zh, en| if self.english { en } else { zh };
        let saved = self.saved;
        let ink = Ink::new(ui);
        section(
            ui,
            tr("文字与位置", "Text & position"),
            tr("需手动保存", "Manual save"),
        );
        entry(ui, tr("主标题", "Title"), &mut draft.title);
        entry(ui, tr("副标题", "Subtitle"), &mut draft.tagline);
        corners(ui, &mut draft.corner, self.english);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("偏移", "Offset")).size(13.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (axis, v) in [("Y", &mut draft.offset_y), ("X", &mut draft.offset_x)] {
                    let r = ui.add_sized(
                        [91., 30.],
                        egui::DragValue::new(v).range(-8192..=8192).suffix(" px"),
                    );
                    let info = if self.english {
                        format!("{axis} offset (px)")
                    } else {
                        format!("{axis} 偏移（像素）")
                    };
                    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(info));
                    ui.label(egui::RichText::new(axis).size(12.5).color(ink.secondary));
                }
            });
        });
        percent(
            ui,
            tr("缩放", "Scale"),
            &mut draft.scale,
            0.5..=2.,
            Readout::Editable,
        );
        section(
            ui,
            tr("显示哪些消息", "Messages"),
            tr("需手动保存", "Manual save"),
        );
        let cell = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        for pair in [
            [
                (&mut draft.show_danmaku, tr("弹幕", "Chat")),
                (&mut draft.show_gift, tr("礼物", "Gifts")),
            ],
            [
                (&mut draft.show_super_chat, tr("醒目留言", "Super Chat")),
                (&mut draft.show_guard, tr("大航海", "Memberships")),
            ],
        ] {
            ui.horizontal(|ui| {
                for (on, label) in pair {
                    ui.vertical(|ui| {
                        ui.set_width(cell);
                        skin::check(ui, on, label);
                    });
                }
            });
        }
        skin::toggle(
            ui,
            &mut draft.merge_duplicates,
            tr("合并重复", "Merge duplicates"),
            ui.available_width(),
        );
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("昵称", "Names")).size(13.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding.x = 7.;
                for (mode, label) in [
                    (OverlayNames::All, tr("全部", "All")),
                    (OverlayNames::Special, tr("仅特殊消息", "Special only")),
                    (OverlayNames::None, tr("隐藏", "Hide")),
                ] {
                    let selected = draft.names == mode;
                    let r = ui.add(
                        Button::new(label)
                            .corner_radius(16)
                            .min_size(vec2(51., 31.))
                            .selected(selected)
                            .frame_when_inactive(selected),
                    );
                    if r.clicked() {
                        draft.names = mode;
                    }
                    if mode == OverlayNames::Special {
                        r.on_hover_text(tr(
                            "仅礼物、醒目留言和大航海显示昵称",
                            "Names on gifts, Super Chats and memberships",
                        ));
                    }
                }
            });
        });
        let clean = *draft == saved.settings;
        if let Some(source) = self.output {
            section(
                ui,
                tr("窗口采集", "Window Capture"),
                tr("仅本次", "This session"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(native_window::TITLE)
                        .size(13.)
                        .color(ink.secondary),
                );
                native_window::toggle(ui, Some(source), self.english);
            });
        }
        if self.web {
            section(
                ui,
                tr("网页来源", "Browser source"),
                if saved.running {
                    tr("已开启", "On")
                } else {
                    tr("未开启", "Off")
                },
            );
            skin::toggle(
                ui,
                &mut draft.enabled,
                tr("启用网页叠加层", "Enable web overlay"),
                ui.available_width(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(clean, Button::new(tr("添加到 OBS", "Add to OBS")))
                    .clicked()
                {
                    *action = Some(OverlayAction::Add);
                }
                if saved.running {
                    let mut rest = draft.clone();
                    rest.title.clone_from(&saved.settings.title);
                    if ui
                        .add_enabled(
                            !clean && rest == saved.settings,
                            Button::new(tr("仅保存主标题", "Save title only")),
                        )
                        .clicked()
                    {
                        *action = Some(OverlayAction::Title(draft.title.clone()));
                    }
                }
            });
            if saved.running {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("打开网页预览", "Open web preview")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&saved.url));
                    }
                    if ui.button(tr("复制来源地址", "Copy source URL")).clicked() {
                        ui.ctx().copy_text(saved.url.clone());
                    }
                    if ui
                        .add_enabled(
                            clean,
                            Button::new(tr("同步已有来源", "Sync existing source")),
                        )
                        .clicked()
                    {
                        *action = Some(OverlayAction::Sync);
                    }
                    if ui
                        .add_enabled(
                            clean,
                            Button::new(
                                egui::RichText::new(tr("重置来源地址", "Reset source URL"))
                                    .color(ink.rose),
                            )
                            .frame_when_inactive(false),
                        )
                        .clicked()
                    {
                        self.review.reset_address = true;
                    }
                });
                if self.review.reset_address {
                    hint(
                        ui,
                        tr(
                            "旧地址会立即失效，请在 OBS 中更新网页来源。",
                            "The old URL will stop working. Update the browser source in OBS.",
                        ),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("取消", "Cancel")).clicked() {
                            self.review.reset_address = false;
                        }
                        if ui
                            .add_enabled(
                                clean,
                                Button::new(
                                    egui::RichText::new(tr("确认重置地址", "Reset URL now"))
                                        .color(ink.rose),
                                ),
                            )
                            .clicked()
                        {
                            self.review.reset_address = false;
                            *action = Some(OverlayAction::ResetToken);
                        }
                    });
                }
            } else {
                hint(
                    ui,
                    tr(
                        "添加时会开启网页来源。只用窗口采集时可保持关闭。",
                        "Adding turns this on. Leave it off for Window Capture alone.",
                    ),
                );
            }
        }
        if saved.running || self.output.is_some_and(NativeOverlaySource::is_open) {
            section(
                ui,
                tr("发送测试消息", "Send test messages"),
                tr("仅叠加层", "Overlay only"),
            );
            ui.horizontal_wrapped(|ui| {
                for (paid, label) in [
                    (false, tr("预览弹幕", "Preview chat")),
                    (true, tr("预览醒目留言", "Preview Super Chat")),
                ] {
                    if ui
                        .add_enabled(
                            clean,
                            Button::new(label)
                                .corner_radius(16)
                                .min_size(vec2(110., 32.)),
                        )
                        .on_disabled_hover_text(tr("先保存修改", "Save your changes first"))
                        .clicked()
                    {
                        *action = Some(OverlayAction::Sample(paid));
                    }
                }
            });
        }
        ui.add_space(5.);
    }
}

fn section(ui: &mut Ui, title: &str, note: &str) {
    let ink = Ink::new(ui);
    ui.add_space(5.);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let p = ui.painter();
    let title = line(
        p,
        row.left_center(),
        row.width(),
        title,
        FontId::proportional(15.),
        ink.text,
    );
    let note = p.text(
        row.right_center(),
        Align2::RIGHT_CENTER,
        note,
        FontId::proportional(12.),
        ink.secondary,
    );
    if note.left() > title.right() + 32. {
        p.hline(
            title.right() + 13. ..=note.left() - 10.,
            row.center().y,
            Stroke::new(1., ink.line),
        );
        p.circle_filled(title.right_center() + vec2(10., 0.), 2., ink.accent);
    }
}

fn entry(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(60., 32.), Sense::hover());
        line(
            ui.painter(),
            rect.left_center(),
            60.,
            label,
            FontId::proportional(13.5),
            Ink::new(ui).text,
        );
        let r = ui.add_sized(
            [ui.available_width(), 32.],
            crate::pacing::text(
                egui::TextEdit::singleline(value).margin(egui::Margin::symmetric(9, 6)),
            ),
        );
        r.ctx.accesskit_node_builder(r.id, |n| n.set_label(label));
    });
}

fn corners(ui: &mut Ui, corner: &mut OverlayCorner, english: bool) {
    let ink = Ink::new(ui);
    let tr = |zh, en| if english { en } else { zh };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 59.), Sense::hover());
    let step = row.width() / 4.;
    for (i, (target, label)) in [
        (OverlayCorner::TopLeft, tr("左上", "Top left")),
        (OverlayCorner::TopRight, tr("右上", "Top right")),
        (OverlayCorner::BottomLeft, tr("左下", "Bottom left")),
        (OverlayCorner::BottomRight, tr("右下", "Bottom right")),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(
            row.min + vec2(step * i as f32 + 1., 0.),
            vec2(step - 2., row.height()),
        );
        let mut r = ui.interact(rect, ui.id().with(("anchor", target as u8)), Sense::click());
        if r.clicked() && *corner != target {
            *corner = target;
            r.mark_changed();
        }
        let on = *corner == target;
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, label)
        });
        let t = ui
            .ctx()
            .animate_bool_with_time(r.id.with("on"), on, ui.style().animation_time);
        let p = ui.painter();
        if r.hovered() || t > 0. {
            p.rect_filled(
                rect,
                10.,
                ink.wash.gamma_multiply(if r.hovered() { 1. } else { t }),
            );
        }
        ink.focus(ui, rect, &r);
        let color = ink.quiet.lerp_to_gamma(ink.accent, t);
        let icon = Rect::from_center_size(rect.center() - vec2(0., 9.), vec2(29., 18.));
        p.rect_stroke(icon, 4., Stroke::new(1.2, color), StrokeKind::Inside);
        let offset = vec2(
            if i % 2 == 0 { -6. } else { 6. },
            if i < 2 { -3. } else { 3. },
        );
        p.rect_filled(
            Rect::from_center_size(icon.center() + offset, vec2(9., 5.)),
            1.5,
            color,
        );
        p.text(
            rect.center() + vec2(0., 13.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(if english { 11.5 } else { 13. }),
            if on { ink.accent } else { ink.secondary },
        );
        r.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}
