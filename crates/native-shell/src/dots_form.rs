use danmakuvoice::preview_presets::NewDotsVoice;
use eframe::egui;
use std::path::PathBuf;

pub(crate) fn suggested_text(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let last = stem.rsplit('_').next().unwrap_or(stem);
    if last.chars().any(|ch| ('㐀'..='鿿').contains(&ch)) {
        last.trim().into()
    } else {
        String::new()
    }
}

pub struct Form {
    connection: String,
    revision: u64,
    path: Option<PathBuf>,
    name: String,
    text: String,
    composing: bool,
    pub error: Option<String>,
}

impl Form {
    pub fn new(connection: String, revision: u64) -> Self {
        Self {
            connection,
            revision,
            path: None,
            name: String::new(),
            text: String::new(),
            composing: false,
            error: None,
        }
    }

    pub fn has_draft(&self) -> bool {
        self.path.is_some() || !self.name.is_empty() || !self.text.is_empty()
    }

    fn picked(&mut self, path: PathBuf) {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if self.name.trim().is_empty() {
                self.name = stem.chars().take(100).collect();
            }
            if self.text.trim().is_empty() {
                self.text = suggested_text(&path);
            }
        }
        self.path = Some(path);
        self.error = None;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) -> Option<NewDotsVoice> {
        let tr = |zh, en| if english { en } else { zh };
        let current = self.revision == revision;

        crate::settings_ui::hint(
            ui,
            tr(
                "选一段几秒钟、只有一个人说话的录音。",
                "Choose a few seconds of one person speaking.",
            ),
        );
        ui.add_space(8.);
        let mut submit = false;
        let height =
            (ui.available_height() - ui.spacing().interact_size.y - ui.spacing().item_spacing.y)
                .max(0.);
        egui::ScrollArea::vertical()
            .id_salt("new-dots")
            .max_height(height)
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled && current, |ui| {
                    if crate::voices::reference_file(ui, self.path.as_deref(), english).clicked() {
                        match choose() {
                            Ok(Some(path)) => self.picked(path),
                            Ok(None) => {}
                            Err(error) => self.error = Some(error),
                        }
                    }
                    ui.add_space(4.);
                    let transcript =
                        ui.label(tr("参考文本（可选）", "Reference transcript (optional)"));
                    let text = crate::voices::line_field(
                        ui,
                        egui::TextEdit::singleline(&mut self.text)
                            .hint_text(tr("录音里说的话", "What the recording says"))
                            .char_limit(8192),
                    )
                    .labelled_by(transcript.id);
                    ui.add_space(3.);
                    let caption = ui.label(tr("名字", "Name"));
                    let name = crate::voices::line_field(
                        ui,
                        egui::TextEdit::singleline(&mut self.name)
                            .id(egui::Id::new("new-dots-name"))
                            .hint_text(tr("在声音列表里显示", "Shown in the voice list"))
                            .char_limit(100),
                    )
                    .labelled_by(caption.id);
                    let name_ime = crate::rule_toggles::ime_state(ui, &name, &mut self.composing);
                    let text_ime = crate::rule_toggles::ime_state(ui, &text, &mut self.composing);
                    let ready = ui.input(|i| i.focused)
                        && !name_ime
                        && !text_ime
                        && !self.composing
                        && !self.name.trim().is_empty()
                        && self.path.is_some();
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        submit = ui
                            .add_enabled(
                                ready,
                                crate::settings_ui::Ink::new(ui)
                                    .primary(tr("添加音色", "Add voice")),
                            )
                            .clicked();
                        if self.path.is_none() {
                            crate::settings_ui::hint(
                                ui,
                                tr("先选择参考录音", "Choose audio first"),
                            );
                        } else if self.name.trim().is_empty() {
                            crate::settings_ui::hint(ui, tr("还需要一个名字", "Enter a name"));
                        }
                    });
                });
                if !current {
                    ui.label(tr(
                        "服务设置已更新，请关闭后重新选择。",
                        "Settings changed. Close and select the connection again.",
                    ));
                } else if let Some(message) = &self.error {
                    ui.colored_label(crate::settings_ui::Ink::new(ui).rose, message);
                }
            });
        if !submit {
            return None;
        }
        Some(NewDotsVoice {
            revision: self.revision,
            connection_id: self.connection.clone(),
            name: self.name.clone(),
            reference_text: self.text.clone(),
            audio_path: self.path.clone()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_candidate_confirmation_preserves_the_unsaved_draft() {
        let ctx = egui::Context::default();
        let mut form = Form::new("dots".into(), 7);
        form.picked(PathBuf::from("角色_你好.wav"));
        let frame = |form: &mut Form, events| {
            let mut request = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    request = form.show(ui, 7, false, true, || unreachable!());
                },
            );
            output.textures_delta.clear();
            assert!(request.is_none());
        };
        frame(&mut form, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("new-dots-name")));
        frame(
            &mut form,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "xing".into(),
                active_range_chars: None,
            })],
        );
        assert!(form.composing);
        frame(
            &mut form,
            vec![
                egui::Event::Ime(egui::ImeEvent::Commit("星".into())),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(!form.composing);
        assert!(form.name.contains('星'));
        let old_name = form.name.clone();
        form.picked(PathBuf::from("另一段_晚安.wav"));
        assert_eq!(form.name, old_name);
        assert_eq!(form.text, "你好");
    }
}
