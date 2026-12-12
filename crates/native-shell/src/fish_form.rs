use crate::settings_ui::{self, Ink};
use crate::voices::line_field;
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
    pub(crate) saved_key: bool,
    pub request: Option<(
        tokio::sync::oneshot::Sender<()>,
        danmakuvoice::native_console::ConsoleScope,
        Option<String>,
        u64,
    )>,
    pub failed: bool,
    pub(crate) key_expanded: bool,
    pub(crate) looking_up: bool,
}

impl Form {
    pub fn has_draft(&self) -> bool {
        !self.key.is_empty() || !self.model.is_empty() || !self.name.is_empty()
    }
    pub fn settle(&mut self, revision: u64, title: Option<String>) {
        self.revision = revision;
        let saved_voice = std::mem::take(&mut self.saving_voice);
        if saved_voice {
            self.name.clear();
            self.model.clear();
        }
        self.failed = false;
        self.saved = !std::mem::take(&mut self.looking_up) && title.is_none();
        self.saved_key = self.saved && !saved_voice;
        if self.saved {
            self.key_expanded = false;
        }
        if let Some(title) = title {
            if self.name.trim().is_empty() {
                self.name = title.clone();
            }
            self.notice = title;
        } else {
            self.notice.clear();
        }
    }

    fn clear_result(&mut self) {
        self.saved = false;
        self.saved_key = false;
        self.failed = false;
        self.notice.clear();
        self.looking_up = false;
    }

    pub(crate) fn key_field(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        submit: impl FnOnce(String) -> Request,
    ) -> Option<Request> {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        let label = tr("API 密钥", "API key");
        let field = line_field(
            ui,
            egui::TextEdit::singleline(&mut self.key)
                .id_salt("fish-key")
                .password(true)
                .hint_text(label),
        );
        field
            .ctx
            .accesskit_node_builder(field.id, |node| node.set_label(label));
        if field.changed() {
            self.clear_result();
        }
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.key.trim().is_empty(),
                    ink.primary(tr("验证并保存密钥", "Verify key")),
                )
                .clicked()
            {
                action = Some(submit(std::mem::take(&mut self.key)));
            }
            ui.hyperlink_to(
                tr("打开密钥页面", "Open API keys"),
                danmakuvoice::native_fish::API_KEYS_URL,
            );
        });
        settings_ui::hint(
            ui,
            tr(
                "密钥保存在本机，不随设置导出。",
                "Saved on this computer and excluded from exports.",
            ),
        );
        action
    }

    fn model_fields(&mut self, ui: &mut egui::Ui, id: &str, english: bool) -> Option<Request> {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        if settings_ui::external(
            ui,
            tr("在 Fish Audio 浏览声音", "Browse voices on Fish Audio"),
        ) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(
                danmakuvoice::native_fish::DISCOVERY_URL,
            ));
        }
        let mut action = None;
        let model_label = tr("模型 ID 或网址", "Model ID or URL");
        ui.horizontal(|ui| {
            let width = if english { 112. } else { 90. };
            let available = (ui.available_width() - ui.spacing().item_spacing.x - width).max(64.);
            let had_model = !self.model.trim().is_empty();
            let field = ui.add(crate::pacing::text(
                egui::TextEdit::singleline(&mut self.model)
                    .id_salt("fish-model")
                    .hint_text(model_label)
                    .margin(egui::Margin::symmetric(9, 7))
                    .desired_width((available - 18.).max(40.)),
            ));
            field
                .ctx
                .accesskit_node_builder(field.id, |node| node.set_label(model_label));
            if field.changed() {
                // A title (including a renamed title) belongs to the previous
                // model. Preserve a name entered before the very first ID.
                if had_model {
                    self.name.clear();
                }
                self.preview = None;
                self.clear_result();
            }
            if ui
                .add_enabled(
                    !self.model.trim().is_empty(),
                    egui::Button::new(
                        egui::RichText::new(tr("查询模型", "Look up model"))
                            .size(13.)
                            .color(ink.accent),
                    )
                    .min_size(egui::vec2(width, 34.)),
                )
                .clicked()
            {
                action = Some(Request::Lookup(id.into(), self.model.clone()));
            }
        });
        let label = tr("声音名称", "Voice name");
        let field = line_field(
            ui,
            egui::TextEdit::singleline(&mut self.name)
                .id_salt("fish-name")
                .hint_text(label),
        );
        field
            .ctx
            .accesskit_node_builder(field.id, |node| node.set_label(label));
        if field.changed() && (self.failed || self.saved) {
            self.clear_result();
        }
        let ready = !self.model.trim().is_empty();
        ui.horizontal(|ui| {
            let size = egui::vec2(
                (ui.available_width() - ui.spacing().item_spacing.x) * 0.5,
                35.,
            );
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(tr("试听草稿", "Preview draft")).min_size(size),
                )
                .clicked()
            {
                self.preview = Some((id.to_owned(), self.model.clone()));
            }
            if ui
                .add_enabled(
                    ready && !self.name.trim().is_empty(),
                    ink.primary(tr("保存声音", "Save voice")).min_size(size),
                )
                .clicked()
            {
                action = Some(Request::Save(
                    id.into(),
                    self.model.clone(),
                    self.name.clone(),
                ));
            }
        });
        action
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
        let ink = Ink::new(ui);
        if connection.is_none() {
            crate::voices::art::illustration(ui, crate::voices::Service::Fish);
        }
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            ui.heading(if connection.is_some() {
                "Fish Audio"
            } else {
                tr("连接 Fish Audio", "Connect to Fish Audio")
            });
            if self.request.is_some() && ui.button(tr("取消请求", "Cancel request")).clicked() {
                self.request.take();
                self.clear_result();
            }
        });
        if revision != self.revision {
            ui.colored_label(
                ink.rose,
                tr(
                    "设置已变更，请返回后重开",
                    "Settings changed. Reopen this page.",
                ),
            );
        }
        let mut action = None;
        ui.add_enabled_ui(!pending && revision == self.revision, |ui| {
            if let Some(id) = connection {
                action = self.model_fields(ui, id, english);
            } else {
                settings_ui::hint(
                    ui,
                    tr(
                        "在 Fish Audio 创建密钥，验证后即可添加声音。",
                        "Create a Fish Audio key and verify it to add voices.",
                    ),
                );
                action = self.key_field(ui, english, |key| Request::Verify(None, key.into()));
            }
        });
        if self.request.is_none() && revision == self.revision && action.is_none() {
            if self.saved {
                let text = if self.saved_key {
                    tr("密钥已保存", "API key saved")
                } else {
                    tr("声音已保存", "Voice saved")
                };
                ui.colored_label(ink.live, text);
            } else if self.failed {
                ui.colored_label(
                    ink.rose,
                    if english {
                        "Fish Audio request failed. Check your connection and try again."
                    } else {
                        &self.notice
                    },
                );
            } else if !self.notice.is_empty() {
                let title = if english {
                    format!("Model · {}", self.notice)
                } else {
                    format!("模型 · {}", self.notice)
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(&title).color(ink.secondary)).truncate(),
                )
                .on_hover_text(title);
            }
        }
        if connection.is_some() {
            ui.separator();
            let mut open = self.key_expanded;
            ui.add_enabled_ui(!pending && revision == self.revision, |ui| {
                settings_ui::disclosure(
                    ui,
                    &mut open,
                    tr("更换 API 密钥", "Change API key"),
                    if self.key.is_empty() {
                        tr("已配置", "Configured")
                    } else {
                        tr("未保存", "Unsaved")
                    },
                    |ui| {
                        action = self
                            .key_field(ui, english, |key| {
                                Request::Verify(connection.map(str::to_owned), key.into())
                            })
                            .or(action.take());
                    },
                );
            });
            self.key_expanded = open;
        }
        if let Some(req) = &action {
            self.clear_result();
            self.looking_up = matches!(req, Request::Lookup(..));
        }
        action
    }
}
