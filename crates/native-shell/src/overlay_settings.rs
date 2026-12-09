use crate::bridge::View;
use danmakuvoice::preview_obs::{OverlayAction, OverlayCorner, OverlayNames, OverlaySettings};
use eframe::egui;
use serde_json::Value;

#[derive(Default, Clone, Debug)]
pub struct OverlayView {
    pub(crate) settings: OverlaySettings,
    pub(crate) running: bool,
    pub(crate) obs_connected: bool,
    needs_setup: bool,
    pub(crate) url: String,
    status: String,
    scene: Option<String>,
    english_status: Option<&'static str>,
    canvas: [f32; 2],
    feed: PreviewFeed,
}

#[derive(Default, Debug, Clone)]
struct PreviewFeed {
    rows: Vec<PreviewRow>,
    super_chat: Option<(i64, String)>,
}

#[derive(Debug, Clone)]
struct PreviewRow {
    text: String,
    reading: Option<f32>,
    special: bool,
}

impl PreviewFeed {
    fn read(preview: &Value) -> Self {
        let mut feed = Self::default();
        let reading = &preview["reading"];
        for item in preview["items"].as_array().into_iter().flatten().rev() {
            let message = item["message"].as_str().unwrap_or_default();
            let name = item["name"].as_str().unwrap_or_default();
            let mut text = if name.is_empty() {
                message.to_owned()
            } else {
                format!("{name}  {message}")
            };
            if let Some(count) = item["count"].as_u64().filter(|n| *n > 1) {
                text.push_str(&format!(" ×{count}"));
            }
            if item["kind"] == "super_chat" {
                if let Some(at) = item["at"].as_i64() {
                    feed.super_chat.get_or_insert((at, text));
                }
            } else if feed.rows.len() < 5 {
                let progress = reading["job_id"]
                    .as_u64()
                    .filter(|id| Some(*id) == item["job_id"].as_u64())
                    .map(|_| {
                        (reading["played_ms"].as_f64().unwrap_or(0.)
                            / reading["queued_ms"].as_f64().unwrap_or(0.).max(500.))
                        .clamp(0., 1.) as f32
                    });
                feed.rows.push(PreviewRow {
                    text,
                    reading: progress,
                    special: item["kind"] != "danmaku",
                });
            }
        }
        feed.rows.reverse();
        feed
    }
}

impl OverlayView {
    pub fn preview_on_entry(&self, obs_enabled: bool) -> bool {
        self.obs_connected || (!self.needs_setup && (obs_enabled || self.settings.enabled))
    }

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
            Some("syncing") => ("正在同步到 OBS…", Some("Syncing to OBS…")),
            _ => (
                "叠加层还没放进场景",
                Some("Overlay has not been added to a scene yet."),
            ),
        };
        Ok(Self {
            settings: serde_json::from_value(overlay["settings"].clone())
                .map_err(|e| e.to_string())?,
            obs_connected: obs["state"] == "ok" || obs["connected"] == true,
            needs_setup: obs["state"] == "error"
                && obs["message"].as_str().is_some_and(|message| {
                    ["DV-OB02", "DV-OB03", "DV-OB04"]
                        .iter()
                        .any(|code| message.contains(code))
                }),
            running: overlay["running"].as_bool().unwrap_or(false),
            url: overlay["url"].as_str().unwrap_or_default().into(),
            scene: sync["scene"]
                .as_str()
                .filter(|_| {
                    matches!(sync["state"].as_str(), Some("ready" | "updated"))
                        && overlay["error"].as_str().is_none()
                })
                .map(String::from),
            status: overlay["error"].as_str().unwrap_or(status).into(),
            english_status: english_status.filter(|_| overlay["error"].as_str().is_none()),
            canvas: [
                (obs, "canvas_width", "canvas_height"),
                (sync, "width", "height"),
                (&overlay["clients"][0], "width", "height"),
            ]
            .into_iter()
            .find_map(|(obj, w, h)| {
                let (w, h) = (obj[w].as_u64()?, obj[h].as_u64()?);
                (w > 0 && h > 0).then_some([w as f32, h as f32])
            })
            .unwrap_or([1920., 1080.]),
            feed: PreviewFeed::read(&overlay["preview"]),
        })
    }
}

#[derive(Default)]
pub struct OverlayPane {
    draft: Option<(u64, OverlaySettings)>,
    baseline: Option<OverlaySettings>,
    canvas_edit: CanvasEdit,
    advanced: bool,
    last_save: Option<(OverlaySettings, OverlaySettings)>,
    pub error: Option<String>,
}

#[derive(Default)]
struct CanvasEdit {
    gesture: Option<Gesture>,
    text: Option<(bool, String)>,
    composing: bool,
    placement_due: Option<f64>,
    save_title: bool,
    save_subtitle: bool,
    save_appearance: bool,
}

struct Gesture {
    origin: egui::Pos2,
    last: egui::Pos2,
    block: egui::Rect,
    scale: f32,
    right: bool,
    resizing: bool,
    moved: bool,
}

impl OverlayPane {
    /// The drawer invokes the OBS and overlay panes separately. Hand the successful
    /// connection to the following frame without dispatching any overlay action.
    pub(super) fn open_after_connection(ctx: &egui::Context, revision: u64) {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("obs-connected-preview"), (frame, revision)));
        ctx.request_repaint();
    }

    pub fn wide(&self) -> bool {
        self.is_open() && !self.advanced
    }

    pub fn open(&mut self, view: &View) {
        *self = Self {
            draft: Some((view.revision, view.overlay.settings.clone())),
            baseline: Some(view.overlay.settings.clone()),
            ..Default::default()
        };
    }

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
            let transition = ui
                .data_mut(|d| d.remove_temp::<(u64, u64)>(egui::Id::new("obs-connected-preview")));
            let connected = transition.is_some_and(|(frame, revision)| {
                revision == view.revision
                    && ui.ctx().cumulative_frame_nr().saturating_sub(frame) <= 1
            });
            if connected || ui.button(tr("网页叠加层", "Web overlay")).clicked() {
                self.open(view);
            }
            return (self.draft.is_some(), None);
        };
        let body_top = ui.next_widget_position().y;
        if ui
            .add_enabled(
                enabled
                    && self.canvas_edit.placement_due.is_none()
                    && !self.canvas_edit.save_title
                    && !self.canvas_edit.save_subtitle
                    && !self.canvas_edit.save_appearance,
                egui::Button::new(tr("返回设置", "Back to settings")),
            )
            .clicked()
            && self.canvas_edit.text.is_none()
        {
            self.draft = None;
            return (true, None);
        }
        if *rev != view.revision {
            *rev = view.revision;
            if let Some(previous) = self.baseline.replace(saved.settings.clone()) {
                let base = self
                    .last_save
                    .as_ref()
                    .filter(|(_, submitted)| *submitted == saved.settings)
                    .map_or(&previous, |(_, submitted)| submitted);

                macro_rules! refresh {
                    ($($field:ident),+) => { $(if draft.$field == base.$field {
                        draft.$field = saved.settings.$field.clone();
                    })+ };
                }
                refresh!(
                    enabled,
                    title,
                    tagline,
                    corner,
                    offset_x,
                    offset_y,
                    scale,
                    vignette,
                    history_opacity,
                    show_danmaku,
                    show_gift,
                    show_super_chat,
                    show_guard,
                    merge_duplicates,
                    names,
                    style,
                    port,
                    token,
                    linger_seconds
                );
            }
        }
        let mut action = None;
        let heading_space = if ui.ctx().content_rect().height() <= 600. {
            60.
        } else {
            68.
        };
        let binding_space = heading_space - (ui.next_widget_position().y - body_top);
        egui::ScrollArea::vertical()
            .id_salt("overlay controls")
            .show(ui, |ui| {
                let binding_top = ui.next_widget_position().y;
                if let Some(scene) = &saved.scene {
                    ui.label(if view.english {
                        format!("Added to scene “{scene}”")
                    } else {
                        format!("已放进场景「{scene}」")
                    });
                } else if !saved.status.is_empty() {
                    ui.label(tr(
                        saved.status.as_str(),
                        saved.english_status.unwrap_or(&saved.status),
                    ));
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    if let Some((original, attempt)) = &self.last_save
                        && *original == saved.settings
                        && *attempt != saved.settings
                        && ui
                            .add_enabled(enabled, egui::Button::new(tr("重试保存", "Retry save")))
                            .clicked()
                    {
                        action = Some(OverlayAction::Save(attempt.clone()));
                    }
                }
                // The binding row and its margins reserve 68 points above the canvas.
                ui.add_space((binding_top + binding_space - ui.next_widget_position().y).max(0.));
                placement_editor(ui, draft, saved.canvas, &saved.feed, &mut self.canvas_edit);
                ui.weak(format!("OBS  ·  {} × {}", saved.canvas[0], saved.canvas[1]));
                ui.small(tr(
                    "拖动摆放，拖右下角缩放，双击文字编辑",
                    "Drag to place, drag the corner to resize, or double-click text to edit.",
                ));
                ui.add_enabled_ui(enabled, |ui| {
                    let vignette = ui.add(
                        egui::Slider::new(&mut draft.vignette, 0.0..=1.)
                            .text(tr("暗角", "Vignette")),
                    );
                    let history = ui.add(
                        egui::Slider::new(&mut draft.history_opacity, 0.3..=1.)
                            .text(tr("历史清晰度", "History clarity")),
                    );
                    self.canvas_edit.save_appearance |= vignette.changed() || history.changed();
                    if ui
                        .add_enabled(
                            *draft == saved.settings,
                            egui::Button::new(tr("添加到 OBS", "Add to OBS")),
                        )
                        .clicked()
                    {
                        action = Some(OverlayAction::Add);
                    }
                });
                if ui
                    .selectable_label(self.advanced, tr("高级", "Advanced"))
                    .clicked()
                {
                    self.advanced = !self.advanced;
                }
                if self.advanced {
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.checkbox(
                            &mut draft.enabled,
                            tr("启用网页叠加层", "Enable web overlay"),
                        );
                        ui.label(tr("主标题", "Title"));
                        ui.text_edit_singleline(&mut draft.title);
                        ui.label(tr("副标题", "Subtitle"));
                        ui.text_edit_singleline(&mut draft.tagline);
                    });
                    ui.add_enabled_ui(enabled, |ui| {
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
                        ui.add(
                            egui::Slider::new(&mut draft.scale, 0.5..=2.).text(tr("缩放", "Scale")),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut draft.show_danmaku, tr("弹幕", "Chat"));
                            ui.checkbox(&mut draft.show_gift, tr("礼物", "Gifts"));
                            ui.checkbox(&mut draft.show_super_chat, tr("醒目留言", "Super Chat"));
                            ui.checkbox(&mut draft.show_guard, tr("大航海", "Memberships"));
                            ui.checkbox(
                                &mut draft.merge_duplicates,
                                tr("合并重复", "Merge duplicates"),
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("昵称", "Nicknames"));
                            for (mode, label) in [
                                (OverlayNames::None, tr("隐藏", "Hide")),
                                (
                                    OverlayNames::Special,
                                    tr("仅特殊消息", "Special messages only"),
                                ),
                                (OverlayNames::All, tr("全部", "All")),
                            ] {
                                ui.selectable_value(&mut draft.names, mode, label);
                            }
                        });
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
                                if ui.button(tr("打开网页预览", "Open web preview")).clicked()
                                {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(&saved.url));
                                }
                                if ui.button(tr("复制来源地址", "Copy source URL")).clicked()
                                {
                                    ui.ctx().copy_text(saved.url.clone());
                                }
                                for (label, op) in [
                                    (tr("预览弹幕", "Preview chat"), OverlayAction::Sample(false)),
                                    (
                                        tr("预览醒目留言", "Preview Super Chat"),
                                        OverlayAction::Sample(true),
                                    ),
                                    (
                                        tr("同步已有来源", "Sync existing source"),
                                        OverlayAction::Sync,
                                    ),
                                    (
                                        tr("重置来源地址", "Reset source URL"),
                                        OverlayAction::ResetToken,
                                    ),
                                ] {
                                    if ui
                                        .add_enabled(
                                            *draft == saved.settings,
                                            egui::Button::new(label),
                                        )
                                        .clicked()
                                    {
                                        action = Some(op);
                                    }
                                }
                            });
                        });
                    });
                }
                ui.add_enabled_ui(enabled, |ui| {
                    if ui
                        .add_enabled(
                            *draft != saved.settings || draft.enabled && !saved.running,
                            egui::Button::new(tr("保存叠加层设置", "Save overlay settings")),
                        )
                        .clicked()
                    {
                        action = Some(OverlayAction::Save(draft.clone()));
                    }
                });
            });
        let edit = &mut self.canvas_edit;
        let placement = edit
            .placement_due
            .is_some_and(|due| ui.input(|i| i.time >= due));
        let appearance = edit.save_appearance && !ui.input(|i| i.pointer.primary_down());
        if enabled
            && action.is_none()
            && (placement || appearance || edit.save_title || edit.save_subtitle)
        {
            let mut next = saved.settings.clone();
            if placement {
                edit.placement_due = None;
                next.corner = draft.corner;
                next.offset_x = draft.offset_x;
                next.offset_y = draft.offset_y;
                next.scale = draft.scale;
            }
            if appearance {
                edit.save_appearance = false;
                next.vignette = draft.vignette;
                next.history_opacity = draft.history_opacity;
            }
            if std::mem::take(&mut edit.save_title) {
                next.title.clone_from(&draft.title);
            }
            if std::mem::take(&mut edit.save_subtitle) {
                next.tagline.clone_from(&draft.tagline);
            }
            if next != saved.settings {
                action = Some(OverlayAction::Save(next));
            }
        }
        if let Some(OverlayAction::Save(next)) = &action {
            self.last_save = Some((saved.settings.clone(), next.clone()));
        } else if action.is_some() {
            self.last_save = None;
        }
        (true, action)
    }
}

// Sample the legacy preview's sky gradient and two distant ridgelines in canvas space.
fn paint_landscape(p: &egui::Painter, stage: egui::Rect) {
    let mut mesh = egui::Mesh::default();
    for y in 0..=12 {
        for x in 0..=20 {
            let u = x as f32 / 20.;
            let v = y as f32 / 12.;
            let glow =
                (1. - (((u - 0.72) / 0.42).powi(2) + ((v - 0.56) / 0.52).powi(2)).sqrt()).max(0.);
            let color = egui::Color32::from_rgb(
                (28. + 10. * v + 48. * glow) as u8,
                (43. - 15. * v + 18. * glow) as u8,
                (61. - 6. * v + 8. * glow) as u8,
            );
            mesh.colored_vertex(stage.min + stage.size() * egui::vec2(u, v), color);
            if x > 0 && y > 0 {
                let i = (y * 21 + x) as u32;
                mesh.add_triangle(i - 22, i - 21, i);
                mesh.add_triangle(i - 22, i, i - 1);
            }
        }
    }
    for (heights, color) in [
        (
            [0.69, 0.62, 0.61, 0.55, 0.56, 0.62, 0.63, 0.60, 0.59],
            egui::Color32::from_rgb(21, 19, 38),
        ),
        (
            [0.81, 0.81, 0.82, 0.8, 0.75, 0.74, 0.78, 0.8, 0.79],
            egui::Color32::from_rgb(12, 11, 21),
        ),
    ] {
        for (i, &height) in heights.iter().enumerate() {
            let x = stage.left() + stage.width() * i as f32 / 8.;
            let index = mesh.vertices.len() as u32;
            mesh.colored_vertex(egui::pos2(x, stage.top() + height * stage.height()), color);
            mesh.colored_vertex(egui::pos2(x, stage.bottom()), color);
            if i > 0 {
                mesh.add_triangle(index - 2, index - 1, index);
                mesh.add_triangle(index, index - 1, index + 1);
            }
        }
    }
    p.add(mesh);
}

/// Drag in source coordinates. The browser artwork uses 72/48 design-pixel margins.
fn placement_editor(
    ui: &mut egui::Ui,
    draft: &mut OverlaySettings,
    canvas: [f32; 2],
    feed: &PreviewFeed,
    edit: &mut CanvasEdit,
) {
    let canvas = egui::vec2(canvas[0].max(1.), canvas[1].max(1.));
    let window = ui.ctx().content_rect();
    // Sheet insets, heading, binding row, footer and readability controls.
    // The compact heading saves 8 points and the wrapped footer takes 24 more.
    let reserved = 362. - if window.height() <= 600. { 8. } else { 0. }
        + if window.width() <= 800. { 24. } else { 0. };
    let frame_height = (window.height() - reserved).max(1.);
    let ratio = (ui.available_width() / canvas.x).min(frame_height / canvas.y);
    if ratio <= 0. {
        return;
    }
    let size = canvas * ratio;
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), size.y),
        egui::Sense::hover(),
    );
    let stage = egui::Rect::from_center_size(row.center(), size);
    let painter = ui.painter().with_clip_rect(stage.intersect(ui.clip_rect()));
    paint_landscape(&painter, stage);
    let design = (canvas.x / 1920.).min(canvas.y / 1080.) * ratio;
    let unit = design * draft.scale;
    let label = |size: f32| egui::FontId::proportional((size * unit).max(4.));
    let lines: Vec<_> = feed
        .rows
        .iter()
        .map(|row| {
            painter.layout(
                row.text.clone(),
                label(30.),
                egui::Color32::WHITE,
                524. * unit,
            )
        })
        .collect();
    let block_height = 188.
        + lines
            .iter()
            .map(|line| line.size().y / unit + 6.)
            .sum::<f32>()
            .max(38.);
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(540., block_height) * design * draft.scale;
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
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
    if ui.input(|i| i.pointer.primary_pressed()) {
        if resize.is_pointer_button_down_on() {
            resize.request_focus();
        } else if response.is_pointer_button_down_on() {
            response.request_focus();
        }
    }
    let outline = if response.has_focus() || resize.has_focus() {
        egui::Color32::from_rgb(200, 182, 240)
    } else {
        egui::Color32::from_white_alpha(115)
    };
    painter.rect_stroke(
        block,
        3.,
        egui::Stroke::new(1., outline),
        egui::StrokeKind::Inside,
    );

    let shade = block.expand(60. * unit);
    for layer in 0..12 {
        let inset = layer as f32 / 12.;
        painter.rect_filled(
            shade.shrink2(shade.size() * (0.42 * inset)),
            10.,
            egui::Color32::from_black_alpha((25. * draft.vignette).round() as u8),
        );
    }
    let align = if at_right {
        egui::Align2::RIGHT_TOP
    } else {
        egui::Align2::LEFT_TOP
    };
    let x = if at_right {
        block.right() - 8. * unit
    } else {
        block.left() + 8. * unit
    };
    let at = |y: f32| egui::pos2(x, block.top() + y * unit);
    let ink = egui::Color32::WHITE;
    let clipped = painter.with_clip_rect(block.intersect(painter.clip_rect()));
    clipped.text(
        at(4.),
        align,
        "●  LIVE",
        label(19.),
        egui::Color32::from_rgb(242, 167, 195),
    );
    if feed.rows.is_empty() {
        clipped.text(
            at(168.),
            align,
            "waiting for the first word…",
            label(25.),
            egui::Color32::LIGHT_GRAY,
        );
    }
    let mut row_y = at(168.).y;
    for (i, (row, line)) in feed.rows.iter().zip(lines).enumerate() {
        let age = feed.rows.len() - 1 - i;
        let opacity = if row.reading.is_some() || age == 0 {
            1.
        } else if age == 1 {
            1. - (1. - draft.history_opacity) * 3. / 7.
        } else {
            draft.history_opacity
        };
        let color = if row.special {
            egui::Color32::from_rgb(235, 203, 147)
        } else {
            ink
        };
        let bounds = align.anchor_size(egui::pos2(x, row_y), line.size());
        row_y += line.size().y + 6. * unit;
        clipped.galley_with_override_text_color(
            bounds.min,
            line.clone(),
            color.gamma_multiply(if row.reading.is_some() { 0.4 } else { opacity }),
        );
        if let Some(progress) = row.reading {
            let mut lit = bounds;
            lit.max.x = lit.min.x + lit.width() * progress;
            clipped
                .with_clip_rect(lit.intersect(clipped.clip_rect()))
                .galley_with_override_text_color(bounds.min, line, color);
        }
    }
    if let Some((at, message)) = &feed.super_chat {
        let age = chrono::Utc::now().timestamp_millis().saturating_sub(*at);
        if (0..14000).contains(&age) {
            painter.text(
                stage.center_top() + egui::vec2(0., 8.),
                egui::Align2::CENTER_TOP,
                message,
                label(32.),
                egui::Color32::from_rgb(235, 203, 147),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis((14000 - age) as u64));
        }
    }
    let tagline = if draft.tagline.is_empty() {
        "say a word — it'll be read aloud."
    } else {
        &draft.tagline
    };
    let mut begin = None;
    for (title, at, text) in [
        (true, at(32.), draft.title.as_str()),
        (false, at(120.), tagline),
    ] {
        if edit
            .text
            .as_ref()
            .is_some_and(|(active, _)| *active == title)
        {
            continue;
        }
        let text_rect = clipped.text(
            at,
            align,
            text,
            label(if title { 62. } else { 22. }),
            egui::Color32::WHITE,
        );
        let target = ui.interact(
            text_rect.intersect(stage),
            response.id.with(title),
            egui::Sense::focusable_noninteractive(),
        );
        let double_click = response.double_clicked()
            && response
                .interact_pointer_pos()
                .is_some_and(|pos| text_rect.intersect(block).contains(pos));
        if double_click
            || target.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
        {
            begin = Some(title);
        }
    }
    painter.line_segment(
        [handle.right_top(), handle.left_bottom()],
        egui::Stroke::new(2., egui::Color32::LIGHT_GRAY),
    );
    if let Some(title) = begin {
        edit.text = Some((
            title,
            if title {
                draft.title.clone()
            } else {
                draft.tagline.clone()
            },
        ));
        edit.composing = false;
    }
    if let Some((title, value)) = &mut edit.text {
        let ime = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        ui.input(|input| {
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        edit.composing = !text.is_empty()
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => edit.composing = false,
                    _ => {}
                }
            }
        });
        let mut rect = block.intersect(stage);
        if *title {
            rect.max.y = block.top() + 108. * unit;
        } else {
            rect.min.y = block.top() + 108. * unit;
        }
        let field = ui.put(
            rect,
            egui::TextEdit::singleline(value)
                .return_key(None)
                .id(ui.id().with("canvas-text")),
        );
        if begin.is_some() {
            field.request_focus();
            return;
        }
        if field.lost_focus()
            || (field.has_focus()
                && !ime
                && !edit.composing
                && ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Escape)
                }))
        {
            if ime || edit.composing {
                field.request_focus();
            } else {
                let value = value.trim();
                if !ui.input(|i| i.key_pressed(egui::Key::Escape))
                    && !value.chars().any(char::is_control)
                    && value.chars().count() <= if *title { 24 } else { 64 }
                    && (!*title || !value.is_empty())
                {
                    if *title {
                        draft.title = value.into();
                        edit.save_title = true;
                    } else {
                        draft.tagline = value.into();
                        edit.save_subtitle = true;
                    }
                }
                field.surrender_focus();
                edit.text = None;
            }
        }
        return;
    }
    let resizing_with_keys = resize.has_focus();
    if response.has_focus() || resizing_with_keys {
        let focused = if resize.has_focus() {
            resize.id
        } else {
            response.id
        };
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                focused,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        ui.input_mut(|input| {
            use egui::Key::*;
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if modifiers.command || modifiers.ctrl || modifiers.alt {
                    return true;
                }
                let (dx, dy) = match key {
                    ArrowLeft => (-1, 0),
                    ArrowRight => (1, 0),
                    ArrowUp => (0, -1),
                    ArrowDown => (0, 1),
                    Plus | Equals | Minus => (0, 0),
                    _ => return true,
                };
                let step = if modifiers.shift { 10 } else { 1 };
                if resizing_with_keys || dx == 0 && dy == 0 {
                    let delta = if matches!(key, ArrowLeft | ArrowDown | Minus) {
                        -0.05
                    } else {
                        0.05
                    };
                    let next = ((draft.scale + delta) * 100.).round().clamp(50., 200.) / 100.;
                    // Keep the block origin fixed, including right/bottom anchored layouts.
                    let change = design / ratio * (next - draft.scale);
                    draft.offset_x = (draft.offset_x
                        + ((if at_right { 612. } else { -72. }) * change).round() as i32)
                        .clamp(-8192, 8192);
                    draft.offset_y = (draft.offset_y
                        + ((if at_bottom { block_height + 48. } else { -48. }) * change).round()
                            as i32)
                        .clamp(-8192, 8192);
                    draft.scale = next;
                } else {
                    draft.offset_x = (draft.offset_x + dx * step).clamp(-8192, 8192);
                    draft.offset_y = (draft.offset_y + dy * step).clamp(-8192, 8192);
                }
                edit.placement_due = Some(0.);
                false
            });
        });
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        if edit.gesture.take().is_some_and(|g| g.moved) {
            edit.placement_due = Some(0.);
        }
        return;
    }
    let Some(point) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    if ui.input(|i| i.pointer.primary_pressed())
        && (response.is_pointer_button_down_on() || resize.is_pointer_button_down_on())
    {
        edit.gesture = Some(Gesture {
            origin: point,
            last: point,
            block,
            scale: draft.scale,
            right: at_right,
            resizing: handle.contains(point),
            moved: false,
        });
    }
    let Some(gesture) = &mut edit.gesture else {
        return;
    };
    let delta = point - gesture.origin;
    if gesture.last == point {
        return;
    }
    gesture.last = point;
    if !gesture.moved && delta.length() < 3. {
        return;
    }
    gesture.moved = true;
    at_right = gesture.right;
    let mut pos = gesture.block.min;
    let start_size = gesture.block.size();
    edit.placement_due
        .get_or_insert_with(|| ui.input(|i| i.time) + 0.12);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(120));
    if gesture.resizing {
        let factor = 1. + delta.dot(start_size) / start_size.length_sq();
        draft.scale = ((gesture.scale * factor * 100.).round() / 100.).clamp(0.5, 2.);
    } else {
        pos += delta;
    }
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(540., block_height) * design * draft.scale;
    let left = stage.left_top() + margin;
    let right = stage.right_bottom() - size - margin;
    pos.x = pos
        .x
        .min(stage.right() - size.x - 18.)
        .max(stage.left() + 18.);
    pos.y = pos
        .y
        .min(stage.bottom() - size.y - 18.)
        .max(stage.top() + 18.);
    if !gesture.resizing {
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
    draft.offset_x = (((pos.x - if at_right { right.x } else { left.x }) / ratio) + 0.5)
        .floor()
        .clamp(-8192., 8192.) as i32;
    draft.offset_y = (((pos.y - if at_bottom { right.y } else { left.y }) / ratio) + 0.5)
        .floor()
        .clamp(-8192., 8192.) as i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_offline_preview_stays_narrow_on_setup_errors() {
        let view = |status| {
            OverlayView::read(&serde_json::json!({
                "overlay": {"settings": OverlaySettings::default()},
                "obs": {"status": status},
            }))
            .unwrap()
        };
        let idle = view(serde_json::json!({"state":"idle"}));
        assert!(!idle.preview_on_entry(false));
        assert!(idle.preview_on_entry(true));
        assert!(view(serde_json::json!({"state":"ok"})).preview_on_entry(false));
        for (code, preview) in [
            ("DV-OB01", true),
            ("DV-OB02", false),
            ("DV-OB03", false),
            ("DV-OB04", false),
        ] {
            assert_eq!(
                view(serde_json::json!({"state":"error","message":code})).preview_on_entry(true),
                preview
            );
        }
    }

    fn preview(vignette: f32, history_opacity: f32) -> String {
        let context = egui::Context::default();
        let mut draft = OverlaySettings {
            vignette,
            history_opacity,
            ..Default::default()
        };
        let mut output = context.run_ui(Default::default(), |ui| {
            let feed = PreviewFeed::read(&serde_json::json!({"items":[{"message":"first"},{"message":"second"},{"message":"third"}]}));
            placement_editor(ui, &mut draft, [1920., 1080.], &feed, &mut CanvasEdit::default());
        });
        output.textures_delta.clear();
        format!("{:?}", output.shapes)
    }

    #[test]
    fn preview_uses_one_complete_canvas_and_the_latest_five_ordinary_rows() {
        let mut snapshot = serde_json::json!({
            "overlay": {"settings":OverlaySettings::default(),"clients":[{"width":900,"height":1600}],
            "preview":{"reading":{"job_id":9,"played_ms":250,"queued_ms":1000},"items":[]}},
            "obs":{"status":{"canvas_width":3840,"overlay_sync":{"width":2560,"height":1080}}}
        });
        for i in 1..=6 {
            snapshot["overlay"]["preview"]["items"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!(
                    {"kind":"danmaku","message":i.to_string(),"job_id": if i==5 {9} else {0}}
                ));
        }
        snapshot["overlay"]["preview"]["items"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"kind":"super_chat","message":"SC","at":700}));
        let view = OverlayView::read(&snapshot).unwrap();
        assert_eq!(view.canvas, [2560., 1080.]);
        assert_eq!(
            view.feed
                .rows
                .iter()
                .map(|row| row.text.as_str())
                .collect::<Vec<_>>(),
            ["2", "3", "4", "5", "6"]
        );
        assert_eq!(view.feed.rows[3].reading, Some(0.25));
        assert_eq!(view.feed.super_chat, Some((700, "SC".into())));
        snapshot["obs"]["status"]["canvas_height"] = 2160.into();
        assert_eq!(OverlayView::read(&snapshot).unwrap().canvas, [3840., 2160.]);
        snapshot["obs"] = Value::Null;
        assert_eq!(OverlayView::read(&snapshot).unwrap().canvas, [900., 1600.]);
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
