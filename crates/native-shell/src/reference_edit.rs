use danmakuvoice::preview_presets::DotsReference;
use eframe::egui;
use std::path::PathBuf;

pub struct Editor {
    pub id: String,
    source: Option<DotsReference>,
    path: Option<PathBuf>,
    text: String,
    composing: bool,
    error: Option<String>,
}
impl Editor {
    pub fn new(id: String) -> Self {
        Self {
            id,
            source: None,
            path: None,
            text: String::new(),
            composing: false,
            error: None,
        }
    }
    pub fn settle(&mut self, result: Result<DotsReference, String>) {
        match result {
            Ok(source) => {
                self.path = source.path().map(Into::into);
                self.text = source.text().into();
                self.source = Some(source);
                self.error = None;
                self.composing = false;
            }
            Err(error) => self.error = Some(error),
        }
    }
    pub fn has_draft(&self) -> bool {
        self.source.as_ref().is_some_and(|source| {
            self.path.as_deref() != source.path() || self.text != source.text()
        })
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) -> Option<(DotsReference, PathBuf, String)> {
        let tr = |zh, en| if english { en } else { zh };
        let Some(source) = &self.source else {
            ui.label(
                self.error
                    .as_deref()
                    .unwrap_or(tr("正在读取参考录音…", "Loading reference audio…")),
            );
            return None;
        };
        let current = source.revision() == revision;
        let height =
            (ui.available_height() - ui.spacing().interact_size.y - ui.spacing().item_spacing.y)
                .max(0.);
        let mut submit = false;
        egui::ScrollArea::vertical()
            .id_salt("dots-reference-editor")
            .max_height(height)
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled && current, |ui| {
                    if let Some(path) = &self.path {
                        ui.add(
                            egui::Label::new(
                                path.file_name().unwrap_or_default().to_string_lossy(),
                            )
                            .truncate(),
                        )
                        .on_hover_text(path.display().to_string());
                    }
                    let picker = ui.button(tr("更换参考录音", "Replace reference audio"));
                    ui.label(tr("参考文本（可选）", "Reference text (optional)"));
                    let field = crate::voices::line_field(
                        ui,
                        egui::TextEdit::singleline(&mut self.text)
                            .id(egui::Id::new(("dots-reference-text", &self.id)))
                            .char_limit(8192),
                    );
                    let ime = crate::rule_toggles::ime_state(ui, &field, &mut self.composing);
                    let can_save =
                        enabled && current && !ime && !self.composing && ui.input(|i| i.focused);
                    let dirty = self.path.as_deref() != source.path() || self.text != source.text();
                    let save = ui.add_enabled(
                        can_save && dirty && self.path.is_some(),
                        crate::settings_ui::Ink::new(ui).primary(tr("保存修改", "Save changes")),
                    );
                    if picker.clicked() {
                        match choose() {
                            Ok(Some(path)) => {
                                self.path = Some(path);
                                self.error = None;
                                submit = can_save;
                            }
                            Ok(None) => {}
                            Err(error) => self.error = Some(error),
                        }
                    } else if can_save && dirty && self.path.is_some() {
                        submit = save.clicked()
                            || (field.lost_focus()
                                && self.error.is_none()
                                && !picker.hovered()
                                && !save.hovered());
                    }
                });
                if !current {
                    ui.label(tr(
                        "声音设置已更新，请关闭后重新打开。",
                        "Voice settings changed. Close and reopen this editor.",
                    ));
                } else if let Some(error) = &self.error {
                    ui.label(error);
                }
            });
        if !submit {
            return None;
        }
        Some((source.clone(), self.path.clone()?, self.text.clone()))
    }
}
