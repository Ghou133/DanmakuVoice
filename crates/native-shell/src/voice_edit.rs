//! Editable fields of the opt-in, synthetic preset; no service controls or URLs.
use danmakuvoice::preview_presets::{DEMO_PRESET_ID, PresetEdit};
use eframe::egui;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Fields {
    pub name: String,
    pub speed: f32,
    pub volume: f32,
}
impl Fields {
    pub fn read(snapshot: &Value) -> Result<Option<Self>, String> {
        let Some(v) = snapshot["presets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["id"].as_str() == Some(DEMO_PRESET_ID))
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            name: v["name"].as_str().ok_or("缺少预览音色名称")?.into(),
            speed: v["speed"].as_f64().ok_or("缺少预览语速")? as f32,
            volume: v["volume"].as_f64().ok_or("缺少预览音量")? as f32,
        }))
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
    draft: Option<Draft>,
    submitted: Option<PresetEdit>,
    error: Option<String>,
    saved: bool,
    composing: bool,
}
impl Editor {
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

    pub fn settle(&mut self, receipt: Result<(), String>, view: Option<&crate::bridge::View>) {
        let Some(sent) = self.submitted.take() else {
            return;
        };
        let after = view.and_then(|v| v.demo_preset.as_ref().map(|preset| (preset, v.revision)));
        let verified = after.filter(|(preset, rev)| *rev > sent.revision && preset.same(&sent));
        match (receipt, verified) {
            (Ok(()), Some((source, revision))) => {
                self.draft = Some(Draft::new(source, revision));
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
        ui.heading(t("声音预设 · 离线测试", "Voice preset · Offline test"));
        ui.label(t("这是虚构预设。更改只保存在本次运行的临时配置中，不会启动或联系语音服务。",
            "This synthetic preset is saved only in this run’s temporary profile. No voice service is started or contacted."));
        ui.separator();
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
        ui.add_enabled_ui(enabled, |ui| {
            ui.label(t("名称", "Name"));
            let name = ui.text_edit_singleline(&mut draft.working.name);
            changed |= name.changed();
            widget("name", &name);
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
        if let Some(error) = &self.error {
            ui.label(error);
        }
        if stale {
            ui.weak(t("配置已更新。草稿仍保留；重读已保存值会替换草稿。",
                "The saved configuration changed. Your draft remains; reloading replaces it with saved values."));
        } else if self.saved {
            ui.weak(t("已保存到临时配置。", "Saved to the temporary profile."));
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
