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
    english_status: Option<&'static str>,
    canvas: [f32; 2],
}

impl OverlayView {
    pub fn read(snapshot: &Value) -> Result<Self, String> {
        let overlay = &snapshot["overlay"];
        let obs = &snapshot["obs"]["status"];
        let sync = &obs["overlay_sync"];
        let (status, english_status) = match sync["state"].as_str() {
            Some("missing") => (
                "OBS 中没有托管来源，请使用「添加到 OBS」",
                Some("No managed source in OBS. Use Add to OBS."),
            ),
            Some("ready" | "updated") => ("OBS 来源已同步", Some("OBS source synchronized")),
            Some("error" | "paused") => sync["message"]
                .as_str()
                .map_or(("请重新同步", Some("Please sync again")), |message| {
                    (message, None)
                }),
            _ => ("", None),
        };
        Ok(Self {
            settings: serde_json::from_value(overlay["settings"].clone())
                .map_err(|e| e.to_string())?,
            running: overlay["running"].as_bool().unwrap_or(false),
            url: overlay["url"].as_str().unwrap_or_default().into(),
            status: overlay["error"].as_str().unwrap_or(status).into(),
            english_status: english_status.filter(|_| overlay["error"].as_str().is_none()),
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
        let tr = |zh, en| if view.english { en } else { zh };
        let saved = &view.overlay;
        let Some((rev, draft)) = &mut self.draft else {
            if ui.button(tr("网页叠加层", "Web overlay")).clicked() {
                self.draft = Some((view.revision, saved.settings.clone()));
            }
            return (self.draft.is_some(), None);
        };
        if ui.button(tr("返回设置", "Back to settings")).clicked() {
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
                    ui.checkbox(&mut draft.enabled, tr("启用网页叠加层", "Enable web overlay"));
                    ui.label(tr("主标题", "Title"));
                    let heading = ui.text_edit_singleline(&mut draft.title);
                    ui.label(tr("副标题", "Subtitle"));
                    let subheading = ui.text_edit_singleline(&mut draft.tagline);
                    placement_editor(ui, draft, saved.canvas, heading.id, subheading.id);
                    ui.label(tr("拖动标题调整位置，拖动右下角缩放，双击标题或副标题编辑", "Drag the title to move it, drag the lower-right corner to resize, or double-click the title or subtitle to edit."));
                    ui.horizontal_wrapped(|ui| {
                        for (corner, name) in [
                            (OverlayCorner::TopLeft, tr("左上", "Top left")),
                            (OverlayCorner::TopRight, tr("右上", "Top right")),
                            (OverlayCorner::BottomLeft, tr("左下", "Bottom left")),
                            (OverlayCorner::BottomRight, tr("右下", "Bottom right")),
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
                    ui.add(egui::Slider::new(&mut draft.scale, 0.5..=2.).text(tr("缩放", "Scale")));
                    ui.add(egui::Slider::new(&mut draft.vignette, 0.0..=1.).text(tr("暗角", "Vignette")));
                    ui.add(
                        egui::Slider::new(&mut draft.history_opacity, 0.3..=1.).text(tr("历史清晰度", "History clarity")),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut draft.show_danmaku, tr("弹幕", "Chat"));
                        ui.checkbox(&mut draft.show_gift, tr("礼物", "Gifts"));
                        ui.checkbox(&mut draft.show_super_chat, tr("醒目留言", "Super Chat"));
                        ui.checkbox(&mut draft.show_guard, tr("大航海", "Memberships"));
                        ui.checkbox(&mut draft.merge_duplicates, tr("合并重复", "Merge duplicates"));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("昵称", "Nicknames"));
                        for (mode, label) in [
                            (OverlayNames::None, tr("隐藏", "Hide")),
                            (OverlayNames::Special, tr("仅特殊消息", "Special messages only")),
                            (OverlayNames::All, tr("全部", "All")),
                        ] {
                            ui.selectable_value(&mut draft.names, mode, label);
                        }
                    });
                    if ui
                        .add_enabled(
                            *draft != saved.settings || draft.enabled && !saved.running,
                            egui::Button::new(tr("保存叠加层设置", "Save overlay settings")),
                        )
                        .clicked()
                    {
                        action = Some(OverlayAction::Save(draft.clone()));
                    }
                    if ui
                        .add_enabled(*draft == saved.settings, egui::Button::new(tr("添加到 OBS", "Add to OBS")))
                        .clicked()
                    {
                        action = Some(OverlayAction::Add);
                    }
                    ui.add_enabled_ui(saved.running, |ui| {
                        if ui
                            .add_enabled(
                                draft.title != saved.settings.title && {
                                    let mut copy = draft.clone();
                                    copy.title = saved.settings.title.clone();
                                    copy == saved.settings
                                },
                                egui::Button::new(tr("仅保存主标题", "Save title only")),
                            )
                            .clicked()
                        {
                            action = Some(OverlayAction::Title(draft.title.clone()));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("打开网页预览", "Open web preview")).clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&saved.url));
                            }
                            if ui.button(tr("复制来源地址", "Copy source URL")).clicked() {
                                ui.ctx().copy_text(saved.url.clone());
                            }
                            for (label, op) in [
                                (tr("预览弹幕", "Preview chat"), OverlayAction::Sample(false)),
                                (tr("预览醒目留言", "Preview Super Chat"), OverlayAction::Sample(true)),
                                (tr("同步已有来源", "Sync existing source"), OverlayAction::Sync),
                                (tr("重置来源地址", "Reset source URL"), OverlayAction::ResetToken),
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
                    ui.label(tr(saved.status.as_str(), saved.english_status.unwrap_or(&saved.status)));
                    if let Some(error) = &self.error {
                        ui.label(error);
                    }
                })
            });
        (true, action)
    }
}

/// Drag in source coordinates. The browser artwork uses 72/48 design-pixel margins.
fn placement_editor(
    ui: &mut egui::Ui,
    draft: &mut OverlaySettings,
    canvas: [f32; 2],
    heading: egui::Id,
    subheading: egui::Id,
) {
    let canvas = egui::vec2(canvas[0].max(1.), canvas[1].max(1.));
    let ratio = (ui.available_width() / canvas.x).min(170. / canvas.y);
    if ratio <= 0. {
        return;
    }
    let (stage, _) = ui.allocate_exact_size(canvas * ratio, egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(stage);
    painter.rect_filled(stage, 4., egui::Color32::from_gray(31));
    let design = (canvas.x / 1920.).min(canvas.y / 1080.) * ratio;
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(540., 188.) * design * draft.scale;
    let left = stage.left_top() + margin;
    let right = stage.right_bottom() - size - margin;
    let mut at_right = matches!(
        draft.corner,
        OverlayCorner::TopRight | OverlayCorner::BottomRight
    );
    let mut at_bottom = matches!(
        draft.corner,
        OverlayCorner::BottomLeft | OverlayCorner::BottomRight
    );
    let origin = egui::pos2(
        if at_right { right.x } else { left.x },
        if at_bottom { right.y } else { left.y },
    );
    let block = egui::Rect::from_min_size(
        origin + egui::vec2(draft.offset_x as f32, draft.offset_y as f32) * ratio,
        size,
    );
    let response = ui.interact(
        stage.intersect(block),
        ui.id().with("overlay-block"),
        egui::Sense::click_and_drag(),
    );
    let handle = egui::Rect::from_min_size(block.max - egui::vec2(12., 12.), egui::vec2(12., 12.));
    let resize = ui
        .interact(
            stage.intersect(handle),
            ui.id().with("overlay-scale"),
            egui::Sense::drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
    painter.rect_filled(block, 3., egui::Color32::from_gray(52));
    let unit = design * draft.scale;
    let shade = block.expand(60. * unit);
    for layer in 0..12 {
        let inset = layer as f32 / 12.;
        painter.rect_filled(
            shade.shrink2(shade.size() * (0.42 * inset)),
            10.,
            egui::Color32::from_black_alpha((25. * draft.vignette).round() as u8),
        );
    }
    let history = draft.history_opacity;
    for (index, opacity) in [history, 1. - (1. - history) * 3. / 7., 1.]
        .into_iter()
        .enumerate()
    {
        let start = block.left_bottom() + egui::vec2(0., (15. + index as f32 * 37.) * unit);
        painter.text(
            start,
            egui::Align2::LEFT_TOP,
            "●  ─────",
            egui::FontId::proportional((36. * unit).max(4.)),
            egui::Color32::from_white_alpha((opacity * 255.).round() as u8),
        );
    }
    for (at, text) in [
        (block.min, &draft.title),
        (block.left_center(), &draft.tagline),
    ] {
        painter.with_clip_rect(block.intersect(stage)).text(
            at,
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional((68. * design * draft.scale).clamp(6., 24.)),
            egui::Color32::WHITE,
        );
    }
    painter.line_segment(
        [handle.right_top(), handle.left_bottom()],
        egui::Stroke::new(2., egui::Color32::LIGHT_GRAY),
    );
    if response.double_clicked()
        && let Some(point) = response.interact_pointer_pos()
    {
        ui.memory_mut(|m| {
            m.request_focus(if point.y < block.center().y {
                heading
            } else {
                subheading
            })
        });
    }
    if !resize.dragged() && !response.dragged() {
        return;
    }
    let mut pos = block.min;
    if resize.dragged() {
        let factor = 1. + resize.drag_delta().dot(size) / size.length_sq();
        draft.scale = (draft.scale * factor).clamp(0.5, 2.);
    } else {
        pos += response.drag_delta();
    }
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(540., 188.) * design * draft.scale;
    let left = stage.left_top() + margin;
    let right = stage.right_bottom() - size - margin;
    pos.x = pos
        .x
        .clamp(stage.left(), (stage.right() - size.x).max(stage.left()));
    pos.y = pos
        .y
        .clamp(stage.top(), (stage.bottom() - size.y).max(stage.top()));
    if !resize.dragged() {
        if (pos.x - left.x).abs() <= 12. {
            pos.x = left.x;
            at_right = false;
        } else if (pos.x - right.x).abs() <= 12. {
            pos.x = right.x;
            at_right = true;
        }
        if (pos.y - left.y).abs() <= 12. {
            pos.y = left.y;
        } else if (pos.y - right.y).abs() <= 12. {
            pos.y = right.y;
        }
        at_bottom = pos.y + size.y / 2. > stage.center().y;
    }
    draft.corner = match (at_right, at_bottom) {
        (false, false) => OverlayCorner::TopLeft,
        (true, false) => OverlayCorner::TopRight,
        (false, true) => OverlayCorner::BottomLeft,
        (true, true) => OverlayCorner::BottomRight,
    };
    draft.offset_x = ((pos.x - if at_right { right.x } else { left.x }) / ratio)
        .round()
        .clamp(-8192., 8192.) as i32;
    draft.offset_y = ((pos.y - if at_bottom { right.y } else { left.y }) / ratio)
        .round()
        .clamp(-8192., 8192.) as i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(vignette: f32, history_opacity: f32) -> String {
        let context = egui::Context::default();
        let mut draft = OverlaySettings {
            vignette,
            history_opacity,
            ..Default::default()
        };
        let mut output = context.run_ui(Default::default(), |ui| {
            placement_editor(
                ui,
                &mut draft,
                [1920., 1080.],
                "title".into(),
                "subtitle".into(),
            );
        });
        output.textures_delta.clear();
        format!("{:?}", output.shapes)
    }

    #[test]
    fn vignette_changes_native_preview() {
        assert!(
            preview(0., 0.72) != preview(1., 0.72),
            "vignette off and full produced identical preview"
        );
    }

    #[test]
    fn history_clarity_changes_native_preview() {
        assert!(
            preview(0.6, 0.3) != preview(0.6, 1.),
            "history clarity endpoints produced identical preview"
        );
    }
}
