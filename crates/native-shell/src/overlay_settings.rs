use crate::bridge::View;
use danmakuvoice::preview_obs::{OverlayAction, OverlayCorner, OverlayNames, OverlaySettings};
use eframe::egui;
use serde_json::Value;

#[derive(Default, Clone, Debug)]
pub struct OverlayView {
    pub(crate) settings: OverlaySettings,
    pub(crate) running: bool,
    pub(crate) url: String,
    status: String,
    canvas: [f32; 2],
}

impl OverlayView {
    pub fn read(snapshot: &Value) -> Result<Self, String> {
        let overlay = &snapshot["overlay"];
        let obs = &snapshot["obs"]["status"];
        let sync = &obs["overlay_sync"];
        let status = match sync["state"].as_str() {
            Some("missing") => "OBS 中没有托管来源，请使用「添加到 OBS」",
            Some("ready" | "updated") => "OBS 来源已同步",
            Some("error" | "paused") => sync["message"].as_str().unwrap_or("请重新同步"),
            _ => "",
        };
        Ok(Self {
            settings: serde_json::from_value(overlay["settings"].clone())
                .map_err(|e| e.to_string())?,
            running: overlay["running"].as_bool().unwrap_or(false),
            url: overlay["url"].as_str().unwrap_or_default().into(),
            status: overlay["error"].as_str().unwrap_or(status).into(),
            canvas: [
                obs["canvas_width"].as_u64().unwrap_or(1920) as f32,
                obs["canvas_height"].as_u64().unwrap_or(1080) as f32,
            ],
        })
    }
}

#[derive(Default)]
pub struct OverlayPane {
    draft: Option<(u64, OverlaySettings)>,
    pub error: Option<String>,
}

impl OverlayPane {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        enabled: bool,
    ) -> (bool, Option<OverlayAction>) {
        let saved = &view.overlay;
        let Some((rev, draft)) = &mut self.draft else {
            if ui.button("网页叠加层").clicked() {
                self.draft = Some((view.revision, saved.settings.clone()));
            }
            return (self.draft.is_some(), None);
        };
        if ui.button("返回设置").clicked() {
            self.draft = None;
            return (true, None);
        }
        if *rev != view.revision {
            *rev = view.revision;
            *draft = saved.settings.clone();
        }
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("overlay controls")
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.checkbox(&mut draft.enabled, "启用网页叠加层");
                    ui.label("主标题");
                    let heading = ui.text_edit_singleline(&mut draft.title);
                    ui.label("副标题");
                    ui.text_edit_singleline(&mut draft.tagline);
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 100.),
                        egui::Sense::click_and_drag(),
                    );
                    ui.painter()
                        .rect_filled(rect, 4., egui::Color32::from_gray(31));
                    let anchor = match draft.corner {
                        OverlayCorner::TopLeft => rect.left_top(),
                        OverlayCorner::TopRight => rect.right_top(),
                        OverlayCorner::BottomLeft => rect.left_bottom(),
                        OverlayCorner::BottomRight => rect.right_bottom(),
                    };
                    let align = match draft.corner {
                        OverlayCorner::TopLeft => egui::Align2::LEFT_TOP,
                        OverlayCorner::TopRight => egui::Align2::RIGHT_TOP,
                        OverlayCorner::BottomLeft => egui::Align2::LEFT_BOTTOM,
                        OverlayCorner::BottomRight => egui::Align2::RIGHT_BOTTOM,
                    };
                    let ratio = egui::vec2(
                        saved.canvas[0] / rect.width(),
                        saved.canvas[1] / rect.height(),
                    );
                    if response.dragged() {
                        let delta = response.drag_delta();
                        draft.offset_x = (draft.offset_x + (delta.x * ratio.x).round() as i32)
                            .clamp(-8192, 8192);
                        draft.offset_y = (draft.offset_y + (delta.y * ratio.y).round() as i32)
                            .clamp(-8192, 8192);
                    }
                    ui.painter().with_clip_rect(rect).text(
                        anchor
                            + egui::vec2(
                                draft.offset_x as f32 / ratio.x,
                                draft.offset_y as f32 / ratio.y,
                            ),
                        align,
                        &draft.title,
                        egui::FontId::proportional(14. * draft.scale),
                        egui::Color32::WHITE,
                    );
                    if response.double_clicked() {
                        heading.request_focus();
                    }
                    ui.label("拖动调整位置，双击编辑主标题");
                    ui.horizontal_wrapped(|ui| {
                        for (corner, name) in [
                            (OverlayCorner::TopLeft, "左上"),
                            (OverlayCorner::TopRight, "右上"),
                            (OverlayCorner::BottomLeft, "左下"),
                            (OverlayCorner::BottomRight, "右下"),
                        ] {
                            ui.selectable_value(&mut draft.corner, corner, name);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut draft.offset_x)
                                .range(-8192..=8192)
                                .prefix("X "),
                        );
                        ui.add(
                            egui::DragValue::new(&mut draft.offset_y)
                                .range(-8192..=8192)
                                .prefix("Y "),
                        );
                    });
                    ui.add(egui::Slider::new(&mut draft.scale, 0.5..=2.).text("缩放"));
                    ui.add(egui::Slider::new(&mut draft.vignette, 0.0..=1.).text("暗角"));
                    ui.add(
                        egui::Slider::new(&mut draft.history_opacity, 0.3..=1.).text("历史清晰度"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut draft.show_danmaku, "弹幕");
                        ui.checkbox(&mut draft.show_gift, "礼物");
                        ui.checkbox(&mut draft.show_super_chat, "醒目留言");
                        ui.checkbox(&mut draft.show_guard, "大航海");
                        ui.checkbox(&mut draft.merge_duplicates, "合并重复");
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("昵称");
                        for (mode, label) in [
                            (OverlayNames::None, "隐藏"),
                            (OverlayNames::Special, "仅特殊消息"),
                            (OverlayNames::All, "全部"),
                        ] {
                            ui.selectable_value(&mut draft.names, mode, label);
                        }
                    });
                    if ui
                        .add_enabled(
                            *draft != saved.settings || draft.enabled && !saved.running,
                            egui::Button::new("保存叠加层设置"),
                        )
                        .clicked()
                    {
                        action = Some(OverlayAction::Save(draft.clone()));
                    }
                    ui.add_enabled_ui(saved.running, |ui| {
                        if ui
                            .add_enabled(
                                draft.title != saved.settings.title && {
                                    let mut copy = draft.clone();
                                    copy.title = saved.settings.title.clone();
                                    copy == saved.settings
                                },
                                egui::Button::new("仅保存主标题"),
                            )
                            .clicked()
                        {
                            action = Some(OverlayAction::Title(draft.title.clone()));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("打开网页预览").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&saved.url));
                            }
                            if ui.button("复制来源地址").clicked() {
                                ui.ctx().copy_text(saved.url.clone());
                            }
                            for (label, op) in [
                                ("预览弹幕", OverlayAction::Sample(false)),
                                ("预览醒目留言", OverlayAction::Sample(true)),
                                ("添加到 OBS", OverlayAction::Add),
                                ("同步已有来源", OverlayAction::Sync),
                                ("重置来源地址", OverlayAction::ResetToken),
                            ] {
                                if ui
                                    .add_enabled(*draft == saved.settings, egui::Button::new(label))
                                    .clicked()
                                {
                                    action = Some(op);
                                }
                            }
                        });
                    });
                    ui.label(&saved.status);
                    if let Some(error) = &self.error {
                        ui.label(error);
                    }
                })
            });
        (true, action)
    }
}
