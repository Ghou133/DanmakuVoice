use danmakuvoice::native_fish::Request;
use eframe::egui;

#[derive(Default)]
pub struct Form {
    pub confirm_back: bool,
    pub preview: Option<(String, String)>,
    pub revision: u64,
    pub(crate) key: String,
    pub(crate) model: String,
    pub(crate) name: String,
    pub notice: String,
}

impl Form {
    pub fn back(&mut self) -> bool {
        if self.confirm_back
            || (self.key.is_empty() && self.model.is_empty() && self.name.is_empty())
        {
            return true;
        }
        self.confirm_back = true;
        false
    }
    pub fn settle(&mut self, revision: u64, title: Option<String>) {
        self.revision = revision;
        if let Some(title) = title {
            if self.name.trim().is_empty() {
                self.name = title.clone();
            }
            self.notice = title;
        } else {
            self.notice = "已保存 / Saved".into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        connection: Option<&str>,
        revision: u64,
        pending: bool,
    ) -> Option<Request> {
        ui.heading("Fish Audio");
        if revision != self.revision {
            ui.label("设置已变更，请返回后重开 / Settings changed");
        }
        let mut action = None;
        ui.add_enabled_ui(!pending && revision == self.revision, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.key)
                    .password(true)
                    .hint_text("API Key"),
            );
            if ui
                .add_enabled(
                    !self.key.is_empty(),
                    egui::Button::new("验证并保存 Key / Verify key"),
                )
                .clicked()
            {
                action = Some(Request::Verify(std::mem::take(&mut self.key).into()));
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.model)
                    .hint_text("模型 ID 或网址 / Model ID or URL"),
            );
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("声音名称 / Voice name"));
            if let Some(id) = connection {
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty(),
                        egui::Button::new("试听草稿 / Preview draft"),
                    )
                    .clicked()
                {
                    self.preview = Some((id.to_owned(), self.model.clone()));
                }
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty(),
                        egui::Button::new("查询模型 / Look up model"),
                    )
                    .clicked()
                {
                    action = Some(Request::Lookup(id.into(), self.model.clone()));
                }
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty() && !self.name.trim().is_empty(),
                        egui::Button::new("保存声音 / Save voice"),
                    )
                    .clicked()
                {
                    action = Some(Request::Save(
                        id.into(),
                        self.model.clone(),
                        self.name.clone(),
                    ));
                }
            } else {
                ui.label("请先验证 Key / Verify a key first");
            }
        });
        ui.label(&self.notice);
        action
    }
}
