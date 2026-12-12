use danmakuvoice::native_fish::Request;
use eframe::egui;

#[derive(Default)]
pub struct Form {
    pub binding: Option<(danmakuvoice::native_console::ConsoleScope, Option<String>)>,
    pub(crate) saving_voice: bool,
    pub preview: Option<(String, String)>,
    pub revision: u64,
    pub(crate) key: String,
    pub(crate) model: String,
    pub(crate) name: String,
    pub notice: String,
    pub saved: bool,
    pub request: Option<(
        tokio::sync::oneshot::Sender<()>,
        danmakuvoice::native_console::ConsoleScope,
        Option<String>,
        u64,
    )>,
    pub failed: bool,
}

impl Form {
    pub fn has_draft(&self) -> bool {
        !self.key.is_empty() || !self.model.is_empty() || !self.name.is_empty()
    }
    pub fn settle(&mut self, revision: u64, title: Option<String>) {
        self.revision = revision;
        if std::mem::take(&mut self.saving_voice) {
            self.name.clear();
            self.model.clear();
        }
        self.failed = false;
        self.saved = title.is_none();
        if let Some(title) = title {
            if self.name.trim().is_empty() {
                self.name = title.clone();
            }
            self.notice = title;
        } else {
            self.notice.clear();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        connection: Option<&str>,
        revision: u64,
        pending: bool,
        english: bool,
    ) -> Option<Request> {
        let tr = |zh, en| if english { en } else { zh };
        if connection.is_none() {
            crate::voices::art::illustration(ui, crate::voices::Service::Fish);
        }
        ui.add_space(5.);
        ui.heading(if connection.is_some() {
            "Fish Audio"
        } else {
            tr("连接 Fish Audio", "Connect to Fish Audio")
        });
        if self.request.is_some() && ui.button(tr("取消请求", "Cancel request")).clicked() {
            self.request.take();
        }
        if revision != self.revision {
            ui.label(tr("设置已变更，请返回后重开", "Settings changed"));
        }
        if connection.is_none() {
            ui.weak(tr(
                "在 Fish Audio 新建一个 API 密钥，复制到这里。",
                "Create an API key on Fish Audio and paste it here.",
            ));
            ui.hyperlink_to(
                tr("打开密钥页面", "Open API keys"),
                danmakuvoice::native_fish::API_KEYS_URL,
            );
            ui.add_space(8.);
        }
        let mut action = None;
        ui.add_enabled_ui(!pending && revision == self.revision, |ui| {
            crate::voices::line_field(
                ui,
                egui::TextEdit::singleline(&mut self.key)
                    .password(true)
                    .hint_text(tr("API 密钥", "API key")),
            );
            ui.weak(tr(
                "只存在这台电脑上，不会被导出。",
                "Stays on this computer and is never exported.",
            ));
            if ui
                .add_enabled(
                    !self.key.is_empty(),
                    crate::settings_ui::Ink::new(ui).primary(tr("验证并保存密钥", "Verify key")),
                )
                .clicked()
            {
                action = Some(Request::Verify(
                    connection.map(str::to_owned),
                    std::mem::take(&mut self.key).into(),
                ));
            }
            if let Some(id) = connection {
                ui.add(crate::pacing::text(
                    egui::TextEdit::singleline(&mut self.model)
                        .hint_text(tr("模型 ID 或网址", "Model ID or URL")),
                ));
                ui.add(crate::pacing::text(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(tr("声音名称", "Voice name")),
                ));
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty(),
                        egui::Button::new(tr("试听草稿", "Preview draft")),
                    )
                    .clicked()
                {
                    self.preview = Some((id.to_owned(), self.model.clone()));
                }
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty(),
                        egui::Button::new(tr("查询模型", "Look up model")),
                    )
                    .clicked()
                {
                    action = Some(Request::Lookup(id.into(), self.model.clone()));
                }
                if ui
                    .add_enabled(
                        !self.model.trim().is_empty() && !self.name.trim().is_empty(),
                        egui::Button::new(tr("保存声音", "Save voice")),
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
                ui.weak(tr(
                    "密钥验证成功后即可添加声音。",
                    "Verify the key to add a voice.",
                ));
            }
        });
        if self.saved {
            ui.label(tr("已保存", "Saved"));
        } else if self.failed && english {
            ui.label("Fish Audio request failed. Check the connection and try again.");
        } else if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        action
    }
}
