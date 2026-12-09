//! Revision-bound drafts for saved voice names, speed and gain.
#[cfg(any(test, feature = "qa-fixtures"))]
use danmakuvoice::preview_presets::DEMO_PRESET_ID;
use danmakuvoice::preview_presets::PresetEdit;
use eframe::egui;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Fields {
    pub name: String,
    pub speed: f32,
    pub volume: f32,
}
impl Fields {
    #[cfg(any(test, feature = "qa-fixtures"))]
    pub fn read(snapshot: &Value) -> Result<Option<Self>, String> {
        let Some(v) = snapshot["presets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["id"].as_str() == Some(DEMO_PRESET_ID))
        else {
            return Ok(None);
        };
        Self::from_row(v)
            .map(Some)
            .ok_or_else(|| "预设字段无效".into())
    }

    pub fn from_row(v: &Value) -> Option<Self> {
        Some(Self {
            name: v["name"].as_str()?.into(),
            speed: v["speed"].as_f64()? as f32,
            volume: v["volume"].as_f64()? as f32,
        })
    }

    fn same(&self, sent: &PresetEdit) -> bool {
        self.name == sent.name && self.speed == sent.speed && self.volume == sent.volume
    }
}

struct Draft {
    baseline: Fields,
    working: Fields,
    revision: u64,
}
impl Draft {
    fn new(source: &Fields, revision: u64) -> Self {
        Self {
            baseline: source.clone(),
            working: source.clone(),
            revision,
        }
    }
    fn command(&self) -> Option<PresetEdit> {
        let name = self.working.name.trim();
        if name.is_empty()
            || !(0.5..=2.0).contains(&self.working.speed)
            || !(0.0..=2.0).contains(&self.working.volume)
        {
            return None;
        }
        let edit = PresetEdit {
            name: name.into(),
            speed: self.working.speed,
            volume: self.working.volume,
            revision: self.revision,
        };
        (!self.baseline.same(&edit)).then_some(edit)
    }
}

#[derive(Default)]
pub struct Editor {
    inline: bool,
    save_after: f64,
    leave_after_save: Option<crate::Nav>,
    draft: Option<Draft>,
    submitted: Option<PresetEdit>,
    error: Option<String>,
    saved: bool,
    composing: bool,
    removal: Option<(String, u64)>,
}
impl Editor {
    pub fn inline() -> Self {
        Self {
            inline: true,
            ..Self::default()
        }
    }

    pub fn opening(&self) -> bool {
        self.inline && self.draft.is_none()
    }

    pub fn unsaved(&self) -> bool {
        self.inline && self.draft.as_ref().is_some_and(|d| d.working != d.baseline)
    }

    pub fn flush(&self, revision: u64) -> Option<PresetEdit> {
        if !self.inline || self.saving() || self.save_failed() || self.composing {
            return None;
        }
        self.draft
            .as_ref()
            .filter(|d| d.revision == revision)?
            .command()
    }

    pub fn leave_when_saved(&mut self, requested: Option<crate::Nav>) -> Option<crate::Nav> {
        if !self.inline {
            return requested.filter(|_| !self.saving());
        }
        if self.save_failed() || self.composing {
            self.leave_after_save = None;
            return None;
        }
        if self.saving() || self.unsaved() {
            if self.saving() || self.draft.as_ref().and_then(Draft::command).is_some() {
                if requested.is_some() {
                    self.leave_after_save = requested;
                    self.save_after = 0.;
                }
            } else {
                self.leave_after_save = None;
            }
            return None;
        }
        requested.or(self.leave_after_save.take())
    }

    pub fn reviewing_removal(&self, id: &str, revision: u64) -> bool {
        self.removal
            .as_ref()
            .is_some_and(|(prior, r)| prior == id && *r == revision)
    }
    pub fn cancel_removal(&mut self) {
        self.removal = None;
    }
    pub fn confirm_removal(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        name: &str,
        revision: u64,
        english: bool,
        ready: bool,
    ) -> bool {
        let enabled = ready
            && !self.saving()
            && !self.composing
            && !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))));
        if self
            .removal
            .as_ref()
            .is_some_and(|(prior, r)| prior != id || *r != revision)
        {
            self.removal = None;
        }
        if self.removal.is_none() {
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(if self.inline {
                        if english {
                            "Delete this voice"
                        } else {
                            "删除这个声音"
                        }
                    } else if english {
                        "Remove voice"
                    } else {
                        "移除音色"
                    }),
                )
                .clicked()
            {
                self.removal = Some((id.into(), revision));
            }
            return false;
        }
        ui.add(egui::Label::new(name).truncate())
            .on_hover_text(name);
        ui.label(if english {
            "Remove this voice? Unbind any viewers using it first."
        } else {
            "移除这个音色？有观众绑定时须先解除绑定。"
        });
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button(if english { "Cancel" } else { "取消" }).clicked() {
                self.removal = None;
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(if english {
                        "Confirm removal"
                    } else {
                        "确认移除"
                    }),
                )
                .clicked()
            {
                self.removal = None;
                remove = true;
            }
        });
        remove
    }

    pub fn save_failed(&self) -> bool {
        self.error.is_some()
    }

    pub fn saving(&self) -> bool {
        self.submitted.is_some()
    }
    pub fn submitted(&mut self, edit: PresetEdit) {
        self.submitted = Some(edit);
        self.error = None;
        self.saved = false;
    }

    pub fn failed_queue(&mut self) {
        self.error = Some(
            "离线保存未开始，请保留当前草稿再重试。 / Save did not start; your draft was kept."
                .into(),
        );
        self.saved = false;
    }

    pub fn settle(&mut self, receipt: Result<(), String>, after: Option<(&Fields, u64)>) {
        let Some(sent) = self.submitted.take() else {
            return;
        };

        let verified = after.filter(|(preset, rev)| *rev > sent.revision && preset.same(&sent));
        match (receipt, verified) {
            (Ok(()), Some((source, revision))) => {
                // Preserve keystrokes received while the worker was committing.
                if self.inline
                    && let Some(draft) = &mut self.draft
                {
                    if draft.working.name.trim() == sent.name
                        && draft.working.speed == sent.speed
                        && draft.working.volume == sent.volume
                    {
                        draft.working = source.clone();
                    }
                    draft.baseline = source.clone();
                    draft.revision = revision;
                } else {
                    self.draft = Some(Draft::new(source, revision));
                }
                self.error = None;
                self.saved = true;
            }
            (Ok(()), _) => {
                self.error = Some(
                    "未确认音色已保存，草稿仍保留。 / Save was not confirmed; draft retained."
                        .into(),
                );
            }
            (Err(error), _) => self.error = Some(error),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &Fields,
        revision: u64,
        english: bool,
        ready: bool,
    ) -> Option<PresetEdit> {
        self.draw(ui, source, revision, english, ready, |_, _| {})
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        source: &Fields,
        revision: u64,
        english: bool,
        ready: bool,
        mut widget: impl FnMut(&'static str, &egui::Response),
    ) -> Option<PresetEdit> {
        let t = |zh, en| if english { en } else { zh };
        if !self.inline {
            ui.heading(t("编辑声音预设", "Edit voice preset"));
            ui.separator();
        }
        let enabled = ready && self.submitted.is_none();
        let draft = self
            .draft
            .get_or_insert_with(|| Draft::new(source, revision));
        let mut ime_event = false;
        ui.input(|i| {
            for event in &i.events {
                if let egui::Event::Ime(event) = event {
                    ime_event = true;
                    match event {
                        egui::ImeEvent::Preedit { text, .. } => self.composing = !text.is_empty(),
                        egui::ImeEvent::Commit(_) => self.composing = false,
                        _ => {}
                    }
                }
            }
        });
        // An untouched editor can follow the saved source before new input
        // arrives, e.g. when reopened after a change to the lake's appearance.
        // Never discard a draft, active composition, or unacknowledged write.
        if enabled
            && !ime_event
            && !self.composing
            && self.error.is_none()
            && draft.revision != revision
            && draft.working == draft.baseline
        {
            *draft = Draft::new(source, revision);
            self.saved = false;
        }
        let stale = draft.revision != revision;
        // Backend validation remains authoritative. The visual slider bounds
        // match the existing editor (these are gain multipliers, not global volume).
        let mut changed = false;
        ui.add_enabled_ui(enabled || (self.inline && self.submitted.is_some()), |ui| {
            ui.label(t("名称", "Name"));
            let name = ui.add(
                egui::TextEdit::singleline(&mut draft.working.name)
                    .char_limit(100)
                    .frame(egui::Frame::NONE)
                    .desired_width(ui.available_width()),
            );
            let stroke = if name.has_focus() {
                ui.visuals().selection.stroke
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke
            };
            ui.painter()
                .line_segment([name.rect.left_bottom(), name.rect.right_bottom()], stroke);
            changed |= name.changed();
            widget("name", &name);
            if self.inline {
                for (label, value, min, speed) in [
                    (
                        t("语速", "Speech speed"),
                        &mut draft.working.speed,
                        0.5,
                        true,
                    ),
                    (t("音量", "Volume"), &mut draft.working.volume, 0., false),
                ] {
                    ui.horizontal(|ui| {
                        let caption = ui.label(label);
                        let width = (ui.available_width() - 45.).max(60.);
                        let response = ui
                            .scope(|ui| {
                                ui.spacing_mut().slider_width = width;
                                ui.set_opacity(0.);
                                ui.add(
                                    egui::Slider::new(value, min..=2.)
                                        .step_by(0.05)
                                        .show_value(false),
                                )
                            })
                            .inner
                            .labelled_by(caption.id);
                        changed |= response.changed();
                        let r = response.rect.shrink2(egui::vec2(5., 0.));
                        let fill = egui::lerp(r.x_range(), (*value - min) / (2. - min));
                        let y = r.center().y;
                        ui.painter().hline(
                            r.x_range(),
                            y,
                            ui.visuals().widgets.noninteractive.bg_stroke,
                        );
                        ui.painter().hline(
                            r.left()..=fill,
                            y,
                            egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
                        );
                        if response.hovered() || response.has_focus() {
                            ui.painter().circle_filled(
                                egui::pos2(fill, y),
                                3.5,
                                ui.visuals().text_color(),
                            );
                        }
                        ui.weak(if speed {
                            format!("{value:.1}×")
                        } else {
                            format!("{:.0}", *value * 100.)
                        });
                    });
                }
                return;
            }
            let speed = ui.add(
                egui::Slider::new(&mut draft.working.speed, 0.5..=2.0)
                    .max_decimals(2)
                    .suffix("×")
                    .text(t("语速", "Speed")),
            );
            changed |= speed.changed();
            let gain = ui.add(
                egui::Slider::new(&mut draft.working.volume, 0.0..=2.0)
                    .max_decimals(2)
                    .suffix("×")
                    .text(t("音量", "Voice gain")),
            );
            changed |= gain.changed();
        });
        if changed {
            self.saved = false;
        }
        if self.inline {
            let now = ui.input(|i| i.time);
            if changed {
                self.save_after = now + 0.6;
            }
            let dirty = draft.working != draft.baseline;
            let candidate = draft.command();
            if !dirty && enabled {
                self.error = None;
            }
            if enabled && !ime_event && !self.composing {
                if !stale && self.error.is_none() && candidate.is_some() {
                    if now >= self.save_after {
                        return candidate;
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(
                            self.save_after - now,
                        ));
                }
                if dirty && (stale || self.error.is_some() || candidate.is_none()) {
                    ui.label(if let Some(error) = &self.error {
                        if english {
                            "Could not save the preset. Review and retry."
                        } else {
                            error
                        }
                    } else if stale {
                        t(
                            "配置已更新，请核对后重试。",
                            "Settings changed. Review and retry.",
                        )
                    } else {
                        t("请输入声音名称。", "Enter a voice name.")
                    });
                    if candidate.is_some() && ui.button(t("重试", "Retry")).clicked() {
                        // Rebase only the fields the user actually edited.
                        if draft.working.name == draft.baseline.name {
                            draft.working.name = source.name.clone();
                        }
                        if draft.working.speed == draft.baseline.speed {
                            draft.working.speed = source.speed;
                        }
                        if draft.working.volume == draft.baseline.volume {
                            draft.working.volume = source.volume;
                        }
                        draft.baseline = source.clone();
                        draft.revision = revision;
                        self.error = None;
                        return draft.command();
                    }
                    if ui.button(t("丢弃草稿", "Discard draft")).clicked() {
                        *draft = Draft::new(source, revision);
                        self.error = None;
                    }
                }
            }
            return None;
        }
        if let Some(error) = &self.error {
            ui.label(error);
        }
        if stale {
            ui.weak(t("配置已更新。草稿仍保留；重读已保存值会替换草稿。",
                "The saved configuration changed. Your draft remains; reloading replaces it with saved values."));
        } else if self.saved {
            ui.weak(t("已保存。", "Saved."));
        }
        let candidate = draft.command();
        // An empty name cannot be saved, but its edit must still be discardable.
        let dirty = draft.working != draft.baseline;
        let mut save = false;
        ui.horizontal(|ui| {
            let response = ui.add_enabled(
                enabled && !stale && !ime_event && !self.composing && candidate.is_some(),
                egui::Button::new(t("保存此音色", "Save voice preset")),
            );
            widget("save", &response);
            save = response.clicked();
            let reload = ui.add_enabled(
                enabled && (stale || dirty || self.error.is_some()),
                egui::Button::new(t("重读已保存值", "Reload saved values")),
            );
            widget("reload", &reload);
            if reload.clicked() {
                self.draft = Some(Draft::new(source, revision));
                self.saved = false;
                self.error = None;
                self.composing = false;
            }
        });
        save.then_some(candidate).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
    fn original() -> Fields {
        Fields {
            name: "QA voice".into(),
            speed: 1.0,
            volume: 1.0,
        }
    }
    fn click(editor: &mut Editor, v: &Fields, revision: u64, ready: bool) -> Option<PresetEdit> {
        click_control(editor, v, revision, ready, "save")
    }
    fn click_control(
        editor: &mut Editor,
        v: &Fields,
        revision: u64,
        ready: bool,
        control: &str,
    ) -> Option<PresetEdit> {
        let ctx = egui::Context::default();
        let mut target = pos2(0., 0.);
        let mut chosen = None;
        for frame in 0..3 {
            let events = if frame == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(target),
                    Event::PointerButton {
                        pos: target,
                        button: PointerButton::Primary,
                        pressed: frame == 1,
                        modifiers: Modifiers::default(),
                    },
                ]
            };
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(420., 420.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let action = editor.draw(ui, v, revision, true, ready, |id, r| {
                        if id == control {
                            target = r.rect.center()
                        }
                    });
                    if action.is_some() {
                        chosen = action;
                    }
                },
            );
            output.textures_delta.clear(); // no backing renderer in this input test
        }
        chosen
    }
    #[test]
    fn receipt_preserves_a_later_inline_edit() {
        let source = original();
        let mut draft = Draft::new(&source, 12);
        draft.working.name = "First".into();
        let first = draft.command().unwrap();
        let confirmed = draft.working.clone();
        draft.working.name = "Second".into();
        let mut editor = Editor {
            draft: Some(draft),
            ..Editor::inline()
        };
        editor.submitted(first);
        editor.settle(Ok(()), Some((&confirmed, 13)));
        let next = editor.flush(13).unwrap();
        assert_eq!(next.name, "Second");
        assert_eq!(next.revision, 13);
        assert!(editor.flush(12).is_none());
    }

    #[test]
    fn reload_discards_invalid_or_whitespace_only_edits_without_saving() {
        let source = original();
        for edited_name in ["", "  ", "  QA voice  "] {
            let mut draft = Draft::new(&source, 3);
            draft.working.name = edited_name.into();
            let mut editor = Editor {
                draft: Some(draft),
                ..Default::default()
            };
            assert!(click(&mut editor, &source, 3, true).is_none());
            assert_eq!(editor.draft.as_ref().unwrap().working.name, edited_name);
            assert!(click_control(&mut editor, &source, 3, true, "reload").is_none());
            assert_eq!(editor.draft.as_ref().unwrap().working, source);
            assert!(!editor.saving());
        }
    }
    #[test]
    fn reopening_pristine_editor_after_appearance_change_can_save_without_reload() {
        use danmakuvoice::{AppearancePreference, OfflinePreview, PreviewAction};

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let profile = OfflinePreview::open().unwrap();
            let first = profile.ensure_demo_preset().await.unwrap();
            let revision = first["config_revision"].as_u64().unwrap();
            let fields = Fields::read(&first).unwrap().unwrap();
            let mut editor = Editor::default();
            assert!(click(&mut editor, &fields, revision, true).is_none());

            // The settings drawer is closed while the lake appearance changes.
            let changed = profile
                .apply(PreviewAction::Appearance(AppearancePreference::Dark))
                .await
                .unwrap();
            let next_revision = changed["config_revision"].as_u64().unwrap();
            let next_fields = Fields::read(&changed).unwrap().unwrap();
            assert!(next_revision > revision);
            assert_eq!(fields, next_fields);

            // The retained editor is reopened; there are no prior changes to undo.
            assert!(click(&mut editor, &next_fields, next_revision, true).is_none());
            editor.draft.as_mut().unwrap().working.name = "新的合成音色".into();
            let edit = click(&mut editor, &next_fields, next_revision, true)
                .expect("a fresh edit should save without reloading an untouched draft");
            assert_eq!(edit.revision, next_revision);
            let saved = profile.edit_demo_preset(edit).await.unwrap();
            assert_eq!(Fields::read(&saved).unwrap().unwrap().name, "新的合成音色");
            assert_eq!(saved["preferences"]["appearance"], "dark");
        });
    }
    #[test]
    fn ordinary_restored_voice_edits_by_id_without_replacing_its_service_settings() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let profile = danmakuvoice::OfflinePreview::open().unwrap();
            let backup = profile.export_configuration_preview().await.unwrap();
            let mut fixture: Value = serde_json::from_slice(&std::fs::read(backup.path()).unwrap()).unwrap();
            fixture["connections"] = serde_json::json!([{"id":"local","name":"Test local","has_credential":false,
                "settings":{"provider":"dots","endpoint":"http://127.0.0.1:9881","timeout_secs":20}}]);
            fixture["presets"] = serde_json::json!([
                {"id":"voice-A","name":"同名","provider":"dots","connection_id":"local","voice_id":"alpha","speed":1.0,"volume":1.0},
                {"id":"voice-B","name":"同名","provider":"dots","connection_id":"local","voice_id":"beta","speed":1.0,"volume":1.0}
            ]);
            std::fs::write(backup.path(), serde_json::to_vec(&fixture).unwrap()).unwrap();
            let first = profile.snapshot_since(None).unwrap()["config_revision"].as_u64().unwrap();
            let review = profile.prepare_restore(first, backup.path()).await.unwrap();
            let restored = profile.restore_prepared(review).await.unwrap();
            let model = crate::voices::VoicePanel::read(&restored).unwrap();
            let revision = restored["config_revision"].as_u64().unwrap();
            // Both labels are identical. Select the second row through its actual edit button.
            let ctx = egui::Context::default();
            let mut target = egui::Pos2::ZERO;
            let mut selected = None;
            for pressed in [None, Some(true), Some(false)] {
                let events = pressed.map_or_else(Vec::new, |pressed| vec![
                    Event::PointerMoved(target),
                    Event::PointerButton { pos:target, button:PointerButton::Primary, pressed, modifiers:Modifiers::NONE }
                ]);
                let mut frame = ctx.run_ui(RawInput {events, ..Default::default()}, |ui| {
                    if let Some(crate::voices::VoiceAction::Edit(id)) = model.ui(ui, true, true, false, revision) {
                        selected = Some(id);
                    }
                });
                if pressed.is_none() {
                    let positions:Vec<_> = frame.shapes.iter().filter_map(|s| match &s.shape {
                        egui::Shape::Text(text) if text.galley.text() == "同名" => Some(text.pos + text.galley.size()*0.5),
                        _ => None,
                    }).collect();
                    assert_eq!(positions.len(),2);
                    target = positions[1];
                }
                frame.textures_delta.clear();
            }
            let selected = selected.expect("clicked saved preset");
            assert_eq!(selected, "voice-B");
            let source = model.fields(&selected).unwrap();
            let mut editor = Editor::default();
            assert!(click(&mut editor, source, revision, true).is_none());
            let working = &mut editor.draft.as_mut().unwrap().working;
            working.name = "  新名称 ".into();
            working.speed = 1.25;
            working.volume = 0.5;
            let action = click(&mut editor, source, revision, true).unwrap();
            let after = profile.edit_saved_preset(&selected, action.clone()).await.unwrap();
            assert!(profile.edit_saved_preset("voice-A", action).await.is_err());
            assert_eq!(after["connections"], restored["connections"]);
            assert_eq!(after["queue"], restored["queue"]);
            let persisted = profile.export_configuration_preview().await.unwrap();
            let read: Value = serde_json::from_slice(&std::fs::read(persisted.path()).unwrap()).unwrap();
            let find = |id| read["presets"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap();
            assert_eq!(find("voice-A")["name"], "同名");
            let b = find("voice-B");
            assert_eq!(b["name"], "新名称");
            assert_eq!(b["voice_id"], "beta");
            assert_eq!(b["connection_id"], "local");
            assert_eq!(b["speed"], 1.25);
            assert_eq!(b["volume"], 0.5);
        });
    }
    #[test]
    fn real_save_button_emits_complete_cas_once_and_preserves_rejected_draft() {
        let v = original();
        let mut e = Editor {
            draft: Some(Draft::new(&v, 3)),
            ..Default::default()
        };
        assert!(click(&mut e, &v, 3, true).is_none());
        e.draft.as_mut().unwrap().working.name = "  水月合成测试  ".into();
        e.draft.as_mut().unwrap().working.speed = 1.15;
        assert!(click(&mut e, &v, 4, true).is_none()); // stale instead of an implicit rebase
        assert!(click(&mut e, &v, 3, false).is_none());
        let req = click(&mut e, &v, 3, true).unwrap();
        assert_eq!(req.revision, 3);
        assert_eq!(req.name, "水月合成测试");
        assert_eq!(req.speed, 1.15);
        e.submitted(req);
        assert!(click(&mut e, &v, 3, true).is_none());
        e.settle(Err("conflict".into()), None);
        assert_eq!(e.error.as_deref(), Some("conflict"));
        assert_eq!(e.draft.as_ref().unwrap().working.name, "  水月合成测试  ");
        assert!(click(&mut e, &v, 4, true).is_none());
    }
}
