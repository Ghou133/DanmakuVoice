use danmakuvoice::native_console::{ConsoleAction, ConsoleScope};
use eframe::egui;
use serde_json::Value;

#[derive(Default, Clone, Debug)]
pub struct ConsoleView {
    pub scope: ConsoleScope,
    title: String,
    area: u64,
    areas: Vec<(u64, String)>,
    live: bool,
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
            areas,
        })
    }
}

#[derive(Default)]
pub struct ConsolePane {
    open: bool,
    draft: Option<(ConsoleScope, String, u64)>,
    pub message: String,
}
impl ConsolePane {
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn settle(
        &mut self,
        scope: ConsoleScope,
        next: &ConsoleView,
        result: Result<Value, String>,
    ) {
        if !self.open
            || !scope.same_account_room(next.scope)
            || scope.room.is_some() && scope.room != next.scope.room
        {
            self.close();
            return;
        }
        self.message = match result {
            Ok(value) => {
                self.draft = None;
                if let Some(error) = value["obs"]["error"].as_str() {
                    format!(
                        "平台已{}播，OBS 联动失败：{error}",
                        if next.live { "开" } else { "下" }
                    )
                } else if let Some(outcome) = value["obs"]["outcome"].as_str() {
                    format!("OBS · {outcome}")
                } else {
                    "已更新开播台".into()
                }
            }
            Err(error) => error,
        };
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &ConsoleView,
        enabled: bool,
    ) -> (bool, Option<ConsoleAction>) {
        if !self.open {
            self.open = ui.button("开播台").clicked();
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
                            .add_enabled(!dirty && *area > 0, egui::Button::new("开播"))
                            .clicked()
                        {
                            action = Some(ConsoleAction::Start(*area));
                        }
                    }
                    ui.label(&self.message);
                })
            });
        (true, action)
    }
}
