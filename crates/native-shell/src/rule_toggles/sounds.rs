use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_sounds::{AssetAudition, SoundChange, SoundEdit, SoundRule};
use eframe::egui::{self, Ui};
use serde_json::Value;

pub enum Action {
    Audition(AssetAudition),
    Edit(SoundEdit),
    ChooseFile {
        revision: u64,
        replace: Option<String>,
    },
}

#[derive(Clone, Debug, Default)]
pub(super) struct SoundSettings {
    rules: Vec<SoundRule>,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug)]
struct Asset {
    id: String,
    name: String,
}

#[derive(Clone)]
struct Draft {
    revision: u64,
    row: Option<usize>,
    trigger: String,
    asset: String,
    composing: bool,
    submitted: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormControl {
    Keyword,
    Save,
}

fn empty_library(ui: &mut Ui, english: bool, enabled: bool) -> bool {
    use egui::{Stroke, vec2};
    let ink = Ink::new(ui);
    let tr = |zh, en| if english { en } else { zh };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.), egui::Sense::hover());
    let clip = ui.painter_at(rect);
    let c = rect.center();
    let wing = (rect.width() / 2. - 36.).clamp(26., 98.);
    for side in [-1., 1.] {
        for i in 0..17 {
            let t = i as f32 / 16.;
            let x = (25. + wing * t) * side;
            let h = 1.3 + ((t * 9. + side).cos().abs() * 10. + 4.) * (1. - t);
            let col = ink
                .rose
                .lerp_to_gamma(ink.accent, t)
                .gamma_multiply(1. - 0.8 * t);
            clip.line_segment([c + vec2(x, -h), c + vec2(x, h)], Stroke::new(1.65, col));
        }
    }
    super::index::mark(&clip, c, super::Section::Sounds, ink);
    let clicked = ui
        .vertical_centered(|ui| {
            ui.label(settings_ui::section_text(
                ui,
                tr("为关键词配上音效", "Give a keyword a sound"),
            ));
            settings_ui::hint(
                ui,
                tr(
                    "选一段音频，再填写触发它的弹幕关键词。",
                    "Choose audio, then enter a word to listen for in chat.",
                ),
            );
            ui.add_space(5.);
            ui.add_enabled(
                enabled,
                ink.primary(tr("从电脑选择音频", "Choose audio file")),
            )
            .clicked()
        })
        .inner;
    ui.add_space(14.);
    clicked
}

// Both rows keep the same height during save, play, cancel and completion.
// Long names never share the command row or push a removal into a new line.
fn sound_header(
    ui: &mut Ui,
    status: impl FnMut(&mut Ui),
    enabled: bool,
    action: Option<egui::Button<'_>>,
) -> bool {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2((ui.available_width() - 146.).max(64.), 34.),
            egui::Layout::left_to_right(egui::Align::Center),
            status,
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            action.is_some_and(|button| ui.add_enabled(enabled, button).clicked())
        })
        .inner
    })
    .inner
}

fn quiet_button(ink: Ink, text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).size(13.).color(ink.secondary))
        .frame_when_inactive(false)
}

impl SoundSettings {
    pub(super) fn summary(&self) -> String {
        match self.rules.as_slice() {
            [] => String::new(),
            [one] => one.trigger.chars().take(12).collect(),
            many => many.len().to_string(),
        }
    }

    pub(super) fn read(snapshot: &Value) -> Result<Self, String> {
        let rules = serde_json::from_value(snapshot["rules"]["sounds"].clone())
            .map_err(|_| "关键词音效规则未就绪")?;
        let assets = snapshot["assets"]
            .as_array()
            .ok_or("音效素材未就绪")?
            .iter()
            .map(|a| {
                Ok(Asset {
                    id: a["id"].as_str().ok_or("音效缺少标识")?.to_owned(),
                    name: a["name"].as_str().ok_or("音效缺少名称")?.to_owned(),
                })
            })
            .collect::<Result<_, &str>>()?;
        Ok(Self { rules, assets })
    }

    pub(super) fn show(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        status: impl FnMut(&mut Ui),
    ) -> Option<Action> {
        self.draw(ui, revision, english, enabled, status, |_, _| {})
    }

    fn draw(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        status: impl FnMut(&mut Ui),
        mut witness: impl FnMut(FormControl, &egui::Response),
    ) -> Option<Action> {
        let tr = |zh, en| if english { en } else { zh };
        let edit = |change| Action::Edit(SoundEdit { revision, change });
        let draft_id = ui.make_persistent_id("keyword-sound-draft");
        let confirm_id = ui.make_persistent_id("keyword-sound-delete");
        let mut draft = ui.data(|d| d.get_temp::<Draft>(draft_id));
        let mut confirm = ui
            .data(|d| d.get_temp::<(u64, String)>(confirm_id))
            .filter(|(rev, _)| *rev == revision);
        if let Some(d) = &draft
            && d.submitted
            && d.revision != revision
            && self
                .rules
                .get(d.row.unwrap_or_else(|| self.rules.len().saturating_sub(1)))
                .is_some_and(|r| r.trigger == d.trigger.trim() && r.asset_id == d.asset)
        {
            draft = None;
        }
        // The drawer caption owns the save receipt and its scoped undo.
        let mut action = None;
        let ink = Ink::new(ui);
        let browse = enabled && draft.is_none() && confirm.is_none();
        if self.assets.is_empty() && self.rules.is_empty() && draft.is_none() {
            super::mark_draft(
                ui,
                super::DraftField::Sound,
                false,
                egui::Rect::NOTHING,
                None,
            );
            return empty_library(ui, english, enabled).then_some(Action::ChooseFile {
                revision,
                replace: None,
            });
        }
        let add = sound_header(
            ui,
            status,
            browse && !self.assets.is_empty(),
            draft
                .is_none()
                .then(|| ink.primary(tr("添加关键词", "Add keyword"))),
        );
        let audition = |ui: &mut Ui, asset: &Asset, allowed: bool| {
            ui.add_enabled(
                allowed,
                egui::Button::new(
                    egui::RichText::new(tr("试听音效", "Play sound")).color(ink.accent),
                )
                .corner_radius(16.)
                .min_size(egui::vec2(84., 31.)),
            )
            .clicked()
            .then(|| {
                Action::Audition(AssetAudition {
                    revision,
                    asset_id: asset.id.clone(),
                })
            })
        };
        if self.assets.is_empty() {
            ui.weak(tr(
                "先选择音频，再添加触发它的关键词。",
                "Choose an audio file, then add its keyword.",
            ));
        }
        let mut anchor = egui::Rect::NOTHING;
        let mut focus = None;
        let mut editor = |ui: &mut Ui, d: &mut Draft| {
            let mut intent_out = None;
            let current = d.revision == revision;
            let label = ui
                .horizontal(|ui| {
                    let label = ui.label(
                        egui::RichText::new(tr("关键词", "Keyword"))
                            .size(13.)
                            .color(ink.secondary),
                    );
                    if current && !d.composing && d.trigger.trim().is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(tr(
                                    "填写后即可保存",
                                    "Enter a keyword to save",
                                ))
                                .size(12.5)
                                .color(ink.quiet),
                            );
                        });
                    }
                    label
                })
                .inner;
            let text = ui
                .horizontal_wrapped(|ui| {
                    let width = ((ui.available_width() - 48.) / 2.).clamp(40., 180.);
                    let text = ui
                        .add_enabled(
                            enabled && current,
                            crate::pacing::text(
                                egui::TextEdit::singleline(&mut d.trigger)
                                    .desired_width(width)
                                    .margin(egui::Margin::symmetric(8, 6))
                                    .hint_text(tr("弹幕里出现…", "Chat contains…")),
                            ),
                        )
                        .labelled_by(label.id);
                    ui.weak("→");
                    let selected = self.assets.iter().find(|a| a.id == d.asset);
                    ui.add_enabled_ui(enabled && current, |ui| {
                        crate::settings_ui::combo(
                            ui,
                            egui::ComboBox::from_id_salt("keyword-sound-choice"),
                        )
                        .width(width)
                        .truncate()
                        .selected_text(selected.map_or(tr("选择音效", "Choose sound"), |a| &a.name))
                        .show_ui(ui, |ui| {
                            for asset in &self.assets {
                                ui.push_id(&asset.id, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut d.asset,
                                            asset.id.clone(),
                                            &asset.name,
                                        )
                                        .changed()
                                    {
                                        d.submitted = false;
                                    }
                                });
                            }
                        });
                    });
                    text
                })
                .inner;
            if text.changed() {
                d.submitted = false;
            }
            let ime_frame = super::ime_state(ui, &text, &mut d.composing);
            witness(FormControl::Keyword, &text);
            anchor = text.rect;
            focus = text.enabled().then_some(text.id);
            let discard = ui
                .horizontal_wrapped(|ui| {
                    if let Some(asset) = self.assets.iter().find(|a| a.id == d.asset)
                        && let Some(intent) =
                            audition(ui, asset, enabled && current && !d.composing && !ime_frame)
                    {
                        intent_out = Some(intent);
                    }
                    let save = ui.add_enabled(
                        enabled
                            && current
                            && !d.composing
                            && !ime_frame
                            && !d.trigger.trim().is_empty()
                            && self.assets.iter().any(|a| a.id == d.asset),
                        ink.primary(tr("保存规则", "Save rule")),
                    );
                    witness(FormControl::Save, &save);
                    if save.clicked() {
                        d.submitted = true;
                        intent_out = Some(edit(SoundChange::SaveRule {
                            row: d.row,
                            rule: SoundRule {
                                trigger: d.trigger.clone(),
                                asset_id: d.asset.clone(),
                            },
                        }));
                    }
                    ui.add(egui::Button::new(tr("放弃编辑", "Discard")).frame_when_inactive(false))
                        .clicked()
                })
                .inner;
            if !current {
                ui.label(tr(
                    "设置已更新，请放弃旧草稿后重试。",
                    "Settings changed. Discard this draft and reopen the rule.",
                ));
            }
            (intent_out, discard)
        };
        let mut discard = false;
        for (index, rule) in self.rules.iter().enumerate() {
            ui.push_id(index, |ui| {
                if let Some(d) = draft.as_mut().filter(|d| d.row == Some(index)) {
                    let (intent, cancel) = editor(ui, d);
                    if intent.is_some() {
                        action = intent;
                    }
                    discard |= cancel;
                    return;
                }
                let asset = self.assets.iter().find(|a| a.id == rule.asset_id);
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    let width = ui.available_width() * 0.4;
                    ui.allocate_ui(egui::vec2(width, 22.), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&rule.trigger)
                                    .font(settings_ui::section_font(ui, 15.))
                                    .color(ink.rose),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&rule.trigger);
                    });
                    if let Some(asset) = asset {
                        ui.weak("→");
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&asset.name)
                                    .size(13.)
                                    .color(ink.secondary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&asset.name);
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding.x = 8.;
                    if let Some(asset) = asset
                        && let Some(intent) = audition(ui, asset, browse)
                    {
                        action = Some(intent);
                    }
                    if ui
                        .add_enabled(browse, egui::Button::new(tr("编辑", "Edit")))
                        .clicked()
                    {
                        draft = Some(Draft {
                            revision,
                            row: Some(index),
                            trigger: rule.trigger.clone(),
                            asset: rule.asset_id.clone(),
                            composing: false,
                            submitted: false,
                        });
                    }
                    if ui
                        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled(
                                browse,
                                quiet_button(ink, tr("移除此规则", "Remove rule")),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        action = Some(edit(SoundChange::RemoveRule(index)));
                    }
                });
            });
        }
        if add {
            draft = Some(Draft {
                revision,
                row: None,
                trigger: String::new(),
                asset: self.assets[0].id.clone(),
                composing: false,
                submitted: false,
            });
        }
        if let Some(d) = draft
            .as_mut()
            .filter(|d| d.row.is_none_or(|row| row >= self.rules.len()))
        {
            let (intent, cancel) = ui.push_id("new-sound", |ui| editor(ui, d)).inner;
            if intent.is_some() {
                action = intent;
            }
            discard |= cancel;
        }
        if discard {
            draft = None;
        }

        // The draft already has its own chooser and preview. Don't show
        // a second bank of disabled actions underneath a short editor.
        if draft.is_none() {
            ui.add_space(4.);
            ui.separator();
            if sound_header(
                ui,
                |ui| {
                    ui.label(settings_ui::section_text(ui, tr("音效库", "Sound library")));
                },
                browse,
                Some(
                    egui::Button::new(
                        egui::RichText::new(tr("从电脑选择音频", "Choose audio file"))
                            .color(ink.accent),
                    )
                    .frame_when_inactive(false),
                ),
            ) {
                action = Some(Action::ChooseFile {
                    revision,
                    replace: None,
                });
            }
            for asset in &self.assets {
                ui.push_id(&asset.id, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&asset.name).size(13.5)).truncate(),
                    )
                    .on_hover_text(&asset.name);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().button_padding.x = 8.;
                        if confirm.as_ref().is_some_and(|(_, id)| id == &asset.id) {
                            if ui
                                .add_enabled(
                                    enabled,
                                    egui::Button::new(tr("确认移除素材", "Confirm removal")),
                                )
                                .clicked()
                            {
                                action = Some(edit(SoundChange::DeleteAsset(asset.id.clone())));
                                confirm = None;
                            }
                            if ui.button(tr("取消", "Cancel")).clicked() {
                                confirm = None;
                            }
                        } else {
                            if let Some(intent) = audition(ui, asset, browse) {
                                action = Some(intent);
                            }
                            if ui
                                .add_enabled(
                                    browse,
                                    egui::Button::new(tr("替换文件", "Replace file")),
                                )
                                .clicked()
                            {
                                action = Some(Action::ChooseFile {
                                    revision,
                                    replace: Some(asset.id.clone()),
                                });
                            }
                            let used = self.rules.iter().any(|r| r.asset_id == asset.id);
                            if ui
                                .with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let button = ui.add_enabled(
                                            browse && !used,
                                            quiet_button(ink, tr("移除素材", "Remove asset")),
                                        );
                                        if used {
                                            button.on_disabled_hover_text(tr(
                                                "先移除使用它的关键词规则",
                                                "Remove the linked rules first",
                                            ))
                                        } else {
                                            button
                                        }
                                    },
                                )
                                .inner
                                .clicked()
                            {
                                confirm = Some((revision, asset.id.clone()));
                            }
                        }
                    });
                    ui.add_space(4.);
                });
            }
        }
        super::mark_draft(ui, super::DraftField::Sound, draft.is_some(), anchor, focus);
        ui.data_mut(|d| {
            d.remove::<Draft>(draft_id);
            if let Some(draft) = draft {
                d.insert_temp(draft_id, draft);
            }
            d.remove::<(u64, String)>(confirm_id);
            if let Some(confirm) = confirm {
                d.insert_temp(confirm_id, confirm);
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, ImeEvent, Key, Modifiers, PointerButton};

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn native_audition_click_decodes_selected_asset_to_memory_and_rejects_stale_actions() {
        audition_fixture(false);
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn keyword_editor_pointer_decodes_bound_asset_to_memory() {
        audition_fixture(true);
    }

    #[cfg(feature = "qa-fixtures")]
    fn audition_fixture(editor: bool) {
        use crate::{
            bridge::{Bridge, Cleanup},
            rule_toggles::RulePaneAction,
        };
        use danmakuvoice::preview_sounds::AuditionOutput;
        use danmakuvoice_engine::audio::AudioWriter;
        use std::time::{Duration, Instant};
        let output = AudioWriter::memory_fixture(24_000, 128);
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open_with_output(
            ctx.clone(),
            cleanup.clone(),
            false,
            AuditionOutput::Memory(output.clone()),
        );
        let wait = |bridge: &mut Bridge| {
            let mut samples = Vec::new();
            let until = Instant::now() + Duration::from_secs(10);
            while bridge.pending {
                let n = output.queued_samples();
                if n > 0 {
                    let start = samples.len();
                    samples.resize(start + n, 0.0);
                    output.fill_fixture_output(&mut samples[start..]);
                }
                bridge.receive();
                assert!(Instant::now() < until, "native audio actor timed out");
                std::thread::sleep(Duration::from_millis(1));
            }
            samples
        };
        assert!(wait(&mut bridge).is_empty());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("fixture.wav");
        let pcm: Vec<i16> = (0..480).map(|i| (i % 7 - 3) * 2048).collect();
        let mut wave = b"RIFF".to_vec();
        wave.extend((36 + (pcm.len() * 2) as u32).to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(24_000u32.to_le_bytes());
        wave.extend(48_000u32.to_le_bytes());
        wave.extend(2u16.to_le_bytes());
        wave.extend(16u16.to_le_bytes());
        wave.extend(b"data");
        wave.extend(((pcm.len() * 2) as u32).to_le_bytes());
        for sample in &pcm {
            wave.extend(sample.to_le_bytes());
        }
        if editor {
            let decoy = temp.path().join("silence.wav");
            let mut silent = wave.clone();
            silent[44..].fill(0);
            std::fs::write(&decoy, silent).unwrap();
            bridge.edit_rule_toggle(
                RulePaneAction::Sound(Action::ChooseFile {
                    revision: bridge.view.as_ref().unwrap().revision,
                    replace: None,
                }),
                || Ok(Some(decoy)),
            );
            assert!(wait(&mut bridge).is_empty());
        }
        std::fs::write(&path, wave).unwrap();
        let before = bridge.view.as_ref().unwrap().revision;
        bridge.edit_rule_toggle(
            RulePaneAction::Sound(Action::ChooseFile {
                revision: before,
                replace: None,
            }),
            || Ok(Some(path)),
        );
        assert!(wait(&mut bridge).is_empty());
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let assets = &view.rule_toggles.sounds.assets;
        assert_eq!(assets.len(), 1 + usize::from(editor));
        let asset_id = assets
            .iter()
            .find(|asset| asset.name.contains("fixture"))
            .unwrap()
            .id
            .clone();
        if editor {
            bridge.edit_rule_toggle(
                RulePaneAction::Sound(Action::Edit(SoundEdit {
                    revision,
                    change: SoundChange::SaveRule {
                        row: None,
                        rule: SoundRule {
                            trigger: "splash".into(),
                            asset_id: asset_id.clone(),
                        },
                    },
                })),
                || panic!("unexpected picker"),
            );
            assert!(wait(&mut bridge).is_empty());
        }
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let model = view.rule_toggles.sounds.clone();

        let buttons: &[&str] = if editor {
            &["Edit", "Play sound"]
        } else {
            &["Play sound"]
        };
        for &button in buttons {
            let mut pos = egui::Pos2::ZERO;
            for pressed in [None, Some(true), Some(false)] {
                let events = pressed.map_or_else(Vec::new, |pressed| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                });
                let mut action = None;
                let mut frame = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        action = model.show(ui, revision, true, true, |_| {});
                    },
                );
                if pressed.is_none() {
                    let labels: Vec<_> = frame
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) => {
                                Some((t.galley.text(), t.pos + t.galley.size() * 0.5))
                            }
                            _ => None,
                        })
                        .collect();
                    let candidates = if editor && button == "Play sound" {
                        let start = labels
                            .iter()
                            .position(|(label, _)| *label == "Keyword")
                            .unwrap();
                        let end = labels
                            .iter()
                            .position(|(label, _)| *label == "Save rule")
                            .unwrap();
                        &labels[start..end]
                    } else {
                        &labels[..]
                    };
                    pos = candidates
                        .iter()
                        .find(|(label, _)| *label == button)
                        .unwrap()
                        .1;
                }
                frame.textures_delta.clear();
                if pressed == Some(false) && button == "Play sound" {
                    assert!(
                        matches!(&action, Some(Action::Audition(req)) if req.asset_id == asset_id && req.revision == revision)
                    );
                    bridge.edit_rule_toggle(RulePaneAction::Sound(action.expect("click")), || {
                        panic!("audition reopened picker")
                    });
                } else {
                    assert!(action.is_none());
                }
            }
        }
        let samples = wait(&mut bridge);
        assert_eq!(bridge.audition_result, Some(Ok(())));
        assert_eq!(
            samples,
            pcm.iter()
                .map(|v| f32::from(*v) / 32768.0)
                .collect::<Vec<_>>()
        );
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        if editor {
            drop(bridge);
            cleanup.finish(Duration::from_secs(4)).unwrap();
            return;
        }
        for (rev, id) in [
            (before, asset_id.clone()),
            (revision, "removed-id".to_owned()),
        ] {
            bridge.edit_rule_toggle(
                RulePaneAction::Sound(Action::Audition(AssetAudition {
                    revision: rev,
                    asset_id: id,
                })),
                || panic!("unexpected picker"),
            );
            assert!(wait(&mut bridge).is_empty());
            assert!(matches!(bridge.audition_result, Some(Err(_))));
        }
        bridge.edit_rule_toggle(
            RulePaneAction::Sound(Action::Audition(AssetAudition { revision, asset_id })),
            || panic!("unexpected picker"),
        );
        // Hold the callback until the producer is backpressured, then stop.
        let until = Instant::now() + Duration::from_secs(8);
        while output.queued_samples() == 0 {
            assert!(Instant::now() < until, "decoder never produced PCM");
            std::thread::sleep(Duration::from_millis(1));
        }
        bridge.audition_cancel.as_ref().unwrap().cancel();
        while bridge.pending {
            bridge.receive();
            assert!(
                Instant::now() < until,
                "cancel waited for the stopped callback"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(output.queued_samples(), 0);
        assert!(matches!(bridge.audition_result, Some(Err(_))));
        drop(bridge);
        cleanup.finish(Duration::from_secs(4)).unwrap();
    }

    #[test]
    fn keyword_form_sends_one_revision_bound_edit_and_blocks_ime_candidates() {
        let model = SoundSettings {
            assets: vec![Asset {
                id: "sound-1".into(),
                name: "水花".into(),
            }],
            ..Default::default()
        };
        let context = egui::Context::default();
        let mut field = None;
        let mut save_position = egui::Pos2::ZERO;
        let mut run = |revision, events: Vec<Event>, click: Option<bool>, focus| {
            let mut events = events;
            if focus {
                context.memory_mut(|memory| memory.request_focus(field.unwrap()));
            }
            if let Some(pressed) = click {
                events.extend([
                    Event::PointerMoved(save_position),
                    Event::PointerButton {
                        pos: save_position,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let mut action = None;
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520., 440.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let id = ui.make_persistent_id("keyword-sound-draft");
                    if field.is_none() {
                        ui.data_mut(|data| {
                            data.insert_temp(
                                id,
                                Draft {
                                    revision: 9,
                                    row: None,
                                    trigger: String::new(),
                                    asset: "sound-1".into(),
                                    composing: false,
                                    submitted: false,
                                },
                            )
                        });
                    }
                    action = model.draw(
                        ui,
                        revision,
                        true,
                        true,
                        |_| {},
                        |control, response| match control {
                            FormControl::Keyword => field = Some(response.id),
                            FormControl::Save => save_position = response.rect.center(),
                        },
                    );
                },
            );
            output.textures_delta.clear();
            action
        };
        assert!(run(9, vec![], None, false).is_none());
        assert!(run(9, vec![Event::Text("水花".into())], None, true).is_none());
        assert!(run(9, vec![], Some(true), false).is_none());
        assert!(matches!(
            run(9, vec![], Some(false), false),
            Some(Action::Edit(SoundEdit {
                revision: 9,
                change: SoundChange::SaveRule { row: None, rule },
            })) if rule.trigger == "水花" && rule.asset_id == "sound-1"
        ));
        assert!(run(10, vec![], Some(true), false).is_none());
        assert!(run(10, vec![], Some(false), false).is_none());
        assert!(
            run(
                9,
                vec![
                    Event::Ime(ImeEvent::Preedit {
                        text: "候".into(),
                        active_range_chars: None
                    }),
                    Event::Ime(ImeEvent::Commit("\n".into())),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE
                    }
                ],
                None,
                true,
            )
            .is_none()
        );
        assert!(run(9, vec![], Some(true), false).is_none());
        assert!(run(9, vec![], Some(false), false).is_none());
    }
}
