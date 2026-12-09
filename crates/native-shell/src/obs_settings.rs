use danmakuvoice::preview_obs::{ObsSettings, ObsSettingsEdit};
use eframe::egui;

#[derive(Default)]
pub struct ObsPane {
    draft: Option<Draft>,
}

struct Draft {
    revision: u64,
    original: ObsSettings,
    values: ObsSettings,
}

impl Draft {
    fn new(settings: &ObsSettings, revision: u64) -> Self {
        Self {
            revision,
            original: settings.clone(),
            values: settings.clone(),
        }
    }

    fn matching(&self, saved: &ObsSettings, revision: u64) -> bool {
        self.revision == revision && &self.original == saved
    }
}

impl ObsPane {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        saved: &ObsSettings,
        revision: u64,
        english: bool,
        enabled: bool,
    ) -> Option<ObsSettingsEdit> {
        let tr = |en, zh| if english { en } else { zh };
        let Some(draft) = &mut self.draft else {
            if ui.button(tr("OBS settings", "OBS 设置")).clicked() {
                self.draft = Some(Draft::new(saved, revision));
            }
            return None;
        };

        if !draft.matching(saved, revision)
            && (draft.values == draft.original || &draft.values == saved)
        {
            *draft = Draft::new(saved, revision);
        }
        if ui
            .button(if draft.values == draft.original {
                tr("Back to settings", "返回设置")
            } else {
                tr("Discard changes and go back", "放弃更改并返回")
            })
            .clicked()
        {
            self.draft = None;
            return None;
        }
        ui.heading(tr("OBS settings", "OBS 设置"));
        if !draft.matching(saved, revision) {
            ui.label(tr("Saved settings have changed.", "已保存的设置有变更。"));
            if ui
                .button(tr("Discard draft and reload", "放弃草稿并重新载入"))
                .clicked()
            {
                *draft = Draft::new(saved, revision);
            }
        }
        let editable = enabled && draft.matching(saved, revision);
        ui.add_enabled_ui(editable, |ui| {
            ui.checkbox(
                &mut draft.values.enabled,
                tr("Sync with broadcasts", "开播联动 OBS"),
            );
            ui.checkbox(
                &mut draft.values.auto_launch,
                tr("Automatically launch OBS", "自动启动 OBS"),
            );
            ui.label(tr("WebSocket host", "WebSocket 主机"));
            ui.text_edit_singleline(&mut draft.values.host);
            ui.horizontal(|ui| {
                ui.label(tr("Port", "端口"));
                ui.add(egui::DragValue::new(&mut draft.values.port));
            });
            ui.label(tr(
                "OBS executable (optional)",
                "OBS 可执行文件路径（可选）",
            ));
            let mut path = draft.values.executable.clone().unwrap_or_default();
            if ui.text_edit_singleline(&mut path).changed() {
                draft.values.executable = (!path.is_empty()).then_some(path);
            }
        });
        if ui
            .add_enabled(
                editable && draft.values != draft.original,
                egui::Button::new(tr("Save OBS settings", "保存 OBS 设置")),
            )
            .clicked()
        {
            draft.values = danmakuvoice::preview_obs::normalize_obs_settings(draft.values.clone());
            return Some(ObsSettingsEdit {
                revision: draft.revision,
                settings: draft.values.clone(),
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};

    // Use the actual painted label for each click, including disabled Save.
    fn position(shape: &Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            Shape::Vec(shapes) => shapes.iter().find_map(|shape| position(shape, label)),
            _ => None,
        }
    }

    fn click(
        pane: &mut ObsPane,
        settings: &ObsSettings,
        revision: u64,
        label: &str,
    ) -> Option<ObsSettingsEdit> {
        let context = Context::default();
        let mut pos = None;
        for pressed in [None, Some(true), Some(false)] {
            let events = pressed.map_or_else(Vec::new, |pressed| {
                let pos = pos.expect("visible control");
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ]
            });
            let mut action = None;
            let mut output = context.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = pane.show(ui, settings, revision, true, true);
                },
            );
            output.textures_delta.clear();
            if pressed.is_none() {
                pos = output.shapes.iter().find_map(|s| position(&s.shape, label));
            }
            if action.is_some() {
                assert_eq!(pressed, Some(false));
                return action;
            }
        }
        None
    }

    #[test]
    fn editing_one_checkbox_preserves_the_rest_and_stale_drafts_cannot_save() {
        let saved = ObsSettings {
            enabled: true,
            auto_launch: false,
            host: "obs.example".into(),
            port: 4460,
            executable: Some(r"C:\fixture\obs64.exe".into()),
        };
        let mut pane = ObsPane::default();
        assert!(click(&mut pane, &saved, 7, "OBS settings").is_none());
        assert!(click(&mut pane, &saved, 7, "Sync with broadcasts").is_none());
        let edit = click(&mut pane, &saved, 7, "Save OBS settings").unwrap();
        assert_eq!(edit.revision, 7);
        assert_eq!(
            edit.settings,
            ObsSettings {
                enabled: false,
                ..saved.clone()
            }
        );
        let newer = ObsSettings {
            port: 4571,
            ..saved
        };
        assert!(click(&mut pane, &newer, 8, "Save OBS settings").is_none());
        assert!(click(&mut pane, &newer, 8, "Discard draft and reload").is_none());
        assert!(click(&mut pane, &newer, 8, "Automatically launch OBS").is_none());
        assert_eq!(
            click(&mut pane, &newer, 8, "Save OBS settings").unwrap(),
            ObsSettingsEdit {
                revision: 8,
                settings: ObsSettings {
                    auto_launch: true,
                    ..newer
                }
            }
        );
    }
}
