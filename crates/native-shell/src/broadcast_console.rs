use danmakuvoice::native_console::{ConsoleAction, ConsoleScope};
use danmakuvoice::native_console::{ConsoleOutcome, FaceTicket, StreamField};
use eframe::egui;
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Debug)]
pub struct ConsoleView {
    pub scope: ConsoleScope,
    title: String,
    area: u64,
    areas: Vec<(u64, String)>,
    live: bool,
    has_key: bool,
}
impl ConsoleView {
    pub fn read(view: &Value) -> Result<Self, String> {
        let v = &view["broadcast"];
        let Some(scope) = v.get("scope") else {
            return Ok(Self::default());
        };
        let mut areas = vec![];
        for parent in v["areas"].as_array().into_iter().flatten() {
            for child in parent["children"].as_array().into_iter().flatten() {
                if let (Some(id), Some(name)) = (child["id"].as_u64(), child["name"].as_str()) {
                    areas.push((
                        id,
                        format!("{} / {name}", parent["name"].as_str().unwrap_or("")),
                    ));
                }
            }
        }
        Ok(Self {
            scope: serde_json::from_value(scope.clone()).map_err(|e| e.to_string())?,
            title: v["room"]["title"].as_str().unwrap_or_default().into(),
            area: v["room"]["area_id"].as_u64().unwrap_or(0),
            live: v["room"]["live_status"] == 1,
            has_key: v["has_stream_key"] == true,
            areas,
        })
    }
}

#[derive(Default)]
pub struct ConsolePane {
    open: bool,
    draft: Option<(ConsoleScope, String, u64)>,
    pub message: String,
    expired: bool,
    face: Option<FaceTicket>,
    next_poll: Option<Instant>,
    verified: bool,
    texture: Option<egui::TextureHandle>,
    revealed: Option<(ConsoleScope, StreamField, StreamField)>,
}
impl ConsolePane {
    pub fn is_open(&self) -> bool {
        self.open
    }
    fn clear_face(&mut self) {
        self.texture = None;
        self.face = None;
        self.verified = false;
        self.next_poll = None;
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn settle(
        &mut self,
        scope: ConsoleScope,
        next: &ConsoleView,
        result: Result<ConsoleOutcome, String>,
    ) {
        if matches!(result, Ok(ConsoleOutcome::Forgotten)) {
            self.clear_face();
            self.revealed = None;
            self.draft = None;
            if self.open && self.message.is_empty() {
                self.message = "已清理".into();
            }
            return;
        }
        if !self.open
            || !scope.same_account_room(next.scope)
            || scope.room.is_some() && scope.room != next.scope.room
        {
            self.close();
            return;
        }
        self.message = match result {
            Ok(ConsoleOutcome::Forgotten) => unreachable!(),
            Ok(ConsoleOutcome::Revealed(address, key)) => {
                self.revealed = Some((scope, address, key));
                String::new()
            }
            Ok(ConsoleOutcome::Face(ticket)) => {
                self.clear_face();
                self.next_poll = ticket.poll.then(|| Instant::now() + Duration::from_secs(5));
                self.face = Some(ticket);
                String::new()
            }
            Ok(ConsoleOutcome::Checked(_)) if self.expired => "验证等待已超时，请重新开播。".into(),
            Ok(ConsoleOutcome::Checked(verified)) => {
                self.verified = verified;
                self.next_poll = Some(Instant::now() + Duration::from_secs(5));
                String::new()
            }
            Ok(ConsoleOutcome::Updated(value)) => {
                self.clear_face();
                self.revealed = None;
                self.draft = None;
                if let Some(error) = value["obs"]["error"].as_str() {
                    format!(
                        "平台已{}播，OBS 联动失败：{error}",
                        if next.live { "开" } else { "下" }
                    )
                } else if let Some(outcome) = value["obs"]["outcome"].as_str() {
                    match outcome {
                        "already_streaming" => "已开播。OBS 正在推流，已保留原推流设置。",
                        "started" => "已开播，OBS 已开始推流。",
                        "starting" => "已开播，OBS 正在启动推流。",
                        "stopped" => "已下播，OBS 已停止推流。",
                        "stopping" => "已下播，OBS 正在停止推流。",
                        "not_streaming" => "已下播，OBS 未在推流。",
                        _ => "已更新开播台",
                    }
                    .into()
                } else {
                    "已更新开播台".into()
                }
            }
            Err(error) => {
                self.clear_face();
                self.revealed = None;
                error
            }
        };
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &ConsoleView,
        enabled: bool,
    ) -> (bool, Option<ConsoleAction>) {
        if !self.open {
            self.open = ui
                .add_enabled(enabled, egui::Button::new("开播台"))
                .clicked();
            return (self.open, None);
        }
        if ui.button("关闭开播台").clicked() {
            self.close();
            return (true, None);
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|(scope, _, _)| *scope != view.scope)
        {
            self.message.clear();
            self.draft = None;
        }
        if self
            .revealed
            .as_ref()
            .is_some_and(|(scope, _, _)| *scope != view.scope || !view.has_key)
        {
            self.revealed = None;
        }
        if self
            .face
            .as_ref()
            .is_some_and(|t| t.scope != view.scope || t.area != view.area || view.live)
        {
            self.clear_face();
        }
        if self.expired && enabled {
            self.expired = false;
            return (true, Some(ConsoleAction::Forget));
        }
        if let Some(ticket) = self.face.as_ref() {
            let now = Instant::now();
            if now >= ticket.expires {
                self.clear_face();
                self.message = "验证等待已超时，请重新开播。".into();
                self.expired = !enabled;
                return (true, enabled.then_some(ConsoleAction::Forget));
            }
            let texture = self.texture.get_or_insert_with(|| {
                let side = ticket.pixels.side();
                ui.ctx().load_texture(
                    "broadcast-face",
                    egui::ColorImage::from_gray([side, side], ticket.pixels.as_gray8()),
                    egui::TextureOptions::NEAREST,
                )
            });
            ui.label("请使用哔哩哔哩完成本人验证");
            let size =
                (216. / ticket.pixels.side() as f32).floor().max(1.) * ticket.pixels.side() as f32;
            ui.image((texture.id(), egui::vec2(size, size)));
            if ui
                .add_enabled(enabled, egui::Button::new("取消验证"))
                .clicked()
            {
                self.clear_face();
                return (true, Some(ConsoleAction::Forget));
            }
            if !ticket.poll {
                if ui
                    .add_enabled(enabled, egui::Button::new("已完成验证，手动重试开播"))
                    .clicked()
                {
                    let area = ticket.area;
                    self.clear_face();
                    return (true, Some(ConsoleAction::Start(area)));
                }
            } else if enabled && self.verified {
                let id = ticket.id;
                self.clear_face();
                return (true, Some(ConsoleAction::Resume(id)));
            } else if enabled && self.next_poll.is_some_and(|due| now >= due) {
                self.next_poll = None;
                return (true, Some(ConsoleAction::Check(ticket.id)));
            }
            ui.ctx().request_repaint_after(
                self.next_poll
                    .unwrap_or(ticket.expires)
                    .min(ticket.expires)
                    .saturating_duration_since(now),
            );
            return (true, None);
        }
        let (_, title, area) = self
            .draft
            .get_or_insert_with(|| (view.scope, view.title.clone(), view.area));
        if view.scope.uid.is_none() {
            ui.label("请先扫码登录，再读取本人直播间。");
            return (true, None);
        }
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("broadcast console")
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    if ui.button("读取本人直播间").clicked() {
                        action = Some(ConsoleAction::Refresh);
                    }
                    if let Some(room) = view.scope.room {
                        ui.label(format!(
                            "本人直播间 {room} · {}",
                            if view.live { "直播中" } else { "未开播" }
                        ));
                        ui.label("直播标题");
                        ui.text_edit_singleline(title);
                        egui::ComboBox::from_label("分区")
                            .selected_text(
                                view.areas
                                    .iter()
                                    .find(|(id, _)| id == area)
                                    .map(|(_, n)| n.as_str())
                                    .unwrap_or("请选择"),
                            )
                            .show_ui(ui, |ui| {
                                for (id, name) in &view.areas {
                                    ui.selectable_value(area, *id, name);
                                }
                            });
                        let dirty = *title != view.title || *area != view.area;
                        if ui
                            .add_enabled(dirty, egui::Button::new("保存标题与分区"))
                            .clicked()
                        {
                            action = Some(ConsoleAction::Update {
                                title: title.clone(),
                                area: *area,
                            });
                        }
                        if view.live {
                            if ui.button("下播").clicked() {
                                action = Some(ConsoleAction::Stop);
                            }
                        } else if ui
                            .add_enabled(*area > 0, egui::Button::new("开播"))
                            .clicked()
                        {
                            action = Some(if dirty {
                                ConsoleAction::SaveAndStart {
                                    title: title.clone(),
                                    area: *area,
                                }
                            } else {
                                ConsoleAction::Start(*area)
                            });
                        }
                    }
                    if let Some((_, address, key)) = &self.revealed {
                        ui.label("推流地址");
                        ui.label(address.as_str());
                        ui.label("推流密钥");
                        ui.label(key.as_str());
                        if ui.button("清理推流信息").clicked() {
                            self.revealed = None;
                            action = Some(ConsoleAction::Forget);
                        }
                    } else if view.has_key && ui.button("临时显示推流信息").clicked() {
                        action = Some(ConsoleAction::Reveal);
                    }
                    ui.label(&self.message);
                })
            });
        (true, action)
    }
}
