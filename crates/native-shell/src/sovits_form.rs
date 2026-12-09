use danmakuvoice::preview_models::ModelVoice;
use eframe::egui;
use std::path::PathBuf;
pub enum Action {
    Save(Box<ModelVoice>),
    Back,
}
pub struct Form {
    edit: ModelVoice,
    composing: bool,
    pub error: Option<String>,
}
impl Form {
    pub fn new(edit: ModelVoice) -> Self {
        Self {
            edit,
            composing: false,
            error: None,
        }
    }
    pub fn saved_id(&self) -> Option<&str> {
        self.edit.saved_id()
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) -> Option<Action> {
        let tr = |zh, en| if english { en } else { zh };
        let mut ready = false;
        let mut save_on_change = false;
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(if self.edit.saved_id().is_some() {
                    tr("返回声音列表", "Back to voices")
                } else {
                    tr("返回模型", "Back to models")
                }),
            )
            .clicked()
        {
            return Some(Action::Back);
        }
        let height = (ui.available_height()
            - 2. * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y))
            .max(0.);
        egui::ScrollArea::vertical()
            .id_salt("sovits-form")
            .max_height(height)
            .show(ui, |ui| {
                let current = self.edit.revision() == revision;
                ui.add_enabled_ui(current && enabled, |ui| {
                    let picker = ui.button(tr("选择参考录音", "Choose reference audio"));
                    if picker.clicked() {
                        match choose() {
                            Ok(Some(path)) => {
                                if self.edit.text.trim().is_empty() {
                                    self.edit.text = crate::dots_form::suggested_text(&path);
                                }
                                if self.edit.saved_id().is_some() {
                                    save_on_change = true;
                                    if !self.edit.text.trim().is_empty() {
                                        self.edit.text_free = false;
                                    }
                                }
                                self.edit.audio = path;
                                self.error = None;
                            }
                            Ok(None) => {}
                            Err(error) => self.error = Some(error),
                        }
                    }
                    if let Some(file) = self.edit.audio.file_name() {
                        ui.add(egui::Label::new(file.to_string_lossy()).truncate())
                            .on_hover_text(self.edit.audio.display().to_string());
                    }
                    ui.label(tr("名字", "Name"));
                    let name = ui.add_enabled(
                        self.edit.saved_id().is_none(),
                        egui::TextEdit::singleline(&mut self.edit.name)
                            .id(egui::Id::new("model-voice-name"))
                            .char_limit(100),
                    );
                    ui.checkbox(
                        &mut self.edit.text_free,
                        tr("不用参考文本", "No reference text"),
                    );
                    ui.label(tr("参考文本", "Reference text"));
                    let text = ui.add_enabled(
                        !self.edit.text_free,
                        egui::TextEdit::singleline(&mut self.edit.text).char_limit(8192),
                    );
                    for (label, value) in [
                        (
                            tr("参考语言", "Reference language"),
                            &mut self.edit.reference_language,
                        ),
                        (
                            tr("正文语言", "Text language"),
                            &mut self.edit.text_language,
                        ),
                    ] {
                        let languages = [
                            ("auto", tr("自动", "Auto")),
                            ("all_zh", tr("中文", "Chinese")),
                            ("en", tr("英语", "English")),
                            ("all_ja", tr("日语", "Japanese")),
                            ("all_ko", tr("韩语", "Korean")),
                            ("all_yue", tr("粤语", "Cantonese")),
                        ];
                        let caption = languages
                            .iter()
                            .find(|(code, _)| *code == value)
                            .map_or(value.as_str(), |(_, caption)| *caption);
                        egui::ComboBox::from_label(label)
                            .selected_text(caption)
                            .show_ui(ui, |ui| {
                                for (code, caption) in languages {
                                    ui.selectable_value(value, code.to_string(), caption);
                                }
                            });
                    }
                    let name_ime = crate::rule_toggles::ime_state(ui, &name, &mut self.composing);
                    let text_ime = crate::rule_toggles::ime_state(ui, &text, &mut self.composing);
                    if self.edit.saved_id().is_some()
                        && text.lost_focus()
                        && !picker.hovered()
                        && self.error.is_none()
                    {
                        save_on_change = true;
                    }
                    ready = (self.edit.saved_id().is_none() || self.edit.has_reference_changes())
                        && current
                        && enabled
                        && !self.composing
                        && !name_ime
                        && !text_ime
                        && ui.input(|i| i.focused)
                        && (self.edit.saved_id().is_some() || !self.edit.name.trim().is_empty())
                        && !self.edit.audio.as_os_str().is_empty()
                        && (self.edit.text_free || !self.edit.text.trim().is_empty());
                });
                if !current {
                    ui.label(tr(
                        "服务设置已更新，请重新选择模型。",
                        "Settings changed. Select the model again.",
                    ));
                } else if let Some(error) = &self.error {
                    ui.label(error);
                }
            });
        let clicked = ui
            .add_enabled(
                ready,
                egui::Button::new(if self.edit.saved_id().is_some() {
                    tr("保存参考录音", "Save reference")
                } else {
                    tr("添加音色", "Add voice")
                }),
            )
            .clicked();
        (ready && (clicked || save_on_change)).then(|| Action::Save(Box::new(self.edit.clone())))
    }
}
