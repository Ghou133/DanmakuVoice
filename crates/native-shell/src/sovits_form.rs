use danmakuvoice::preview_models::{ModelPair, ModelScan, ModelVoice};
use eframe::egui;
use std::path::PathBuf;
pub enum Action {
    Save(Box<ModelVoice>),
    Back,
    Pick(ModelPair),
    Refresh,
}
pub struct Form {
    edit: ModelVoice,
    dirty: bool,
    composing: bool,
    pub error: Option<String>,
}
impl Form {
    pub fn new(edit: ModelVoice) -> Self {
        Self {
            edit,
            dirty: false,
            composing: false,
            error: None,
        }
    }
    pub fn has_draft(&self) -> bool {
        self.dirty
    }

    pub fn saved_id(&self) -> Option<&str> {
        self.edit.saved_id()
    }
    pub fn catalog(
        &mut self,
        ui: &mut egui::Ui,
        scan: &ModelScan,
        revision: u64,
        english: bool,
        enabled: bool,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) -> Option<Action> {
        let selected = self.edit.model_pair()?.clone();
        let can_switch = enabled && !self.has_draft();
        let refresh = ui
            .horizontal_wrapped(|ui| {
                ui.heading(if english {
                    "Pick a model"
                } else {
                    "选一个角色模型"
                });
                ui.add_enabled(
                    can_switch,
                    egui::Button::new(if english {
                        "Look again"
                    } else {
                        "重新查找"
                    })
                    .frame(false),
                )
                .clicked()
            })
            .inner;
        if refresh {
            return Some(Action::Refresh);
        }
        let mut choose = Some(choose);
        let mut action = None;
        for pair in &scan.pairs {
            let active = pair == &selected;
            ui.push_id((&pair.gpt_path, &pair.sovits_path), |ui| {
                if ui
                    .add_enabled(
                        enabled && (active || can_switch),
                        egui::Button::new(pair.label()).frame(false),
                    )
                    .clicked()
                {
                    action = Some(if active {
                        Action::Back
                    } else {
                        Action::Pick(pair.clone())
                    });
                }
                if active && let Some(picker) = choose.take() {
                    ui.spacing_mut().indent = 46.;
                    action = ui
                        .indent("reference", |ui| {
                            self.fields(ui, revision, english, enabled, picker)
                        })
                        .inner
                        .or(action.take());
                }
                ui.separator();
            });
        }
        action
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
        if ui
            .add_enabled(
                enabled,
                crate::settings_ui::Ink::new(ui).primary(if self.edit.saved_id().is_some() {
                    tr("返回声音列表", "Back to voices")
                } else {
                    tr("返回模型", "Back to models")
                }),
            )
            .clicked()
        {
            return Some(Action::Back);
        }
        self.fields(ui, revision, english, enabled, choose)
    }

    fn fields(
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
        let height = (ui.available_height()
            - 2. * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y))
            .max(0.);
        egui::ScrollArea::vertical()
            .id_salt("sovits-form")
            .max_height(height)
            .show(ui, |ui| {
                let current = self.edit.revision() == revision;
                ui.add_enabled_ui(current && enabled, |ui| {
                    let picker = crate::voices::reference_file(
                        ui,
                        (!self.edit.audio.as_os_str().is_empty())
                            .then_some(self.edit.audio.as_path()),
                        english,
                    );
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
                                self.dirty |= self.edit.audio != path;
                                self.edit.audio = path;
                                self.error = None;
                            }
                            Ok(None) => {}
                            Err(error) => self.error = Some(error),
                        }
                    }
                    ui.label(tr("参考文本", "Reference text"));
                    let text = ui
                        .add_enabled_ui(!self.edit.text_free, |ui| {
                            crate::voices::line_field(
                                ui,
                                egui::TextEdit::singleline(&mut self.edit.text)
                                    .hint_text(tr("参考音频里说的话", "What the recording says"))
                                    .char_limit(8192),
                            )
                        })
                        .inner;
                    self.dirty |= crate::settings_ui::check(
                        ui,
                        &mut self.edit.text_free,
                        tr("不用参考文本", "No reference text"),
                    )
                    .changed();
                    ui.label(tr("名字", "Name"));
                    let name = ui
                        .add_enabled_ui(self.edit.saved_id().is_none(), |ui| {
                            crate::voices::line_field(
                                ui,
                                egui::TextEdit::singleline(&mut self.edit.name)
                                    .id(egui::Id::new("model-voice-name"))
                                    .char_limit(100),
                            )
                        })
                        .inner;
                    self.dirty |= name.changed() || text.changed();
                    let fold = ui.id().with("reference-languages");
                    let mut expanded = ui.data(|d| d.get_temp::<bool>(fold)).unwrap_or(false);
                    crate::settings_ui::disclosure(
                        ui,
                        &mut expanded,
                        tr("语言", "Languages"),
                        tr("参考录音与正文", "Reference and text"),
                        |ui| {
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
                                crate::settings_ui::combo(ui, egui::ComboBox::from_label(label))
                                    .selected_text(caption)
                                    .show_ui(ui, |ui| {
                                        for (code, caption) in languages {
                                            self.dirty |= ui
                                                .selectable_value(value, code.to_string(), caption)
                                                .changed();
                                        }
                                    });
                            }
                        },
                    );
                    ui.data_mut(|d| d.insert_temp(fold, expanded));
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
                crate::settings_ui::Ink::new(ui).primary(if self.edit.saved_id().is_some() {
                    tr("保存参考录音", "Save reference")
                } else {
                    tr("添加音色", "Add voice")
                }),
            )
            .clicked();
        (ready && (clicked || save_on_change)).then(|| Action::Save(Box::new(self.edit.clone())))
    }
}
