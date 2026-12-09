use danmakuvoice::preview_obs::{
    OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS, ObsAction, ObsControl, ObsObservation, ObsPassword,
    ObsSettings, ObsSettingsEdit,
};
use eframe::egui;

#[derive(Default)]
pub struct ObsPane {
    draft: Option<Draft>,
}

struct Draft {
    revision: u64,
    original: ObsSettings,
    values: ObsSettings,
    password: ObsPassword,
    bitrate: Option<u32>,
    target: String,
    pending: Option<ObsAction>,
    feedback: String,
}

impl Draft {
    fn new(settings: &ObsSettings, revision: u64) -> Self {
        Self {
            revision,
            original: settings.clone(),
            values: settings.clone(),
            password: ObsPassword::default(),
            bitrate: None,
            target: String::new(),
            pending: None,
            feedback: String::new(),
        }
    }

    fn matching(&self, saved: &ObsSettings, revision: u64) -> bool {
        self.revision == revision && &self.original == saved
    }
}

pub enum PaneAction {
    Save(ObsSettingsEdit),
    Control(ObsControl),
}

pub struct Receipt {
    pub revision: u64,
    pub result: Result<ObsObservation, String>,
}

impl Draft {
    fn accept(&mut self, receipt: Receipt, english: bool) {
        if receipt.revision != self.revision {
            return;
        }
        let Some(action) = self.pending.take() else {
            return;
        };
        self.feedback = match receipt.result {
            Ok(ObsObservation::PasswordStored) => {
                self.password = ObsPassword::default();
                if english {
                    "Saved OBS password updated."
                } else {
                    "已更新联动使用的 OBS 密码。"
                }
                .into()
            }
            Ok(ObsObservation::Launched(started, probe)) => {
                let message = match (started, english) {
                    (true, true) => "OBS launched and connected",
                    (false, true) => "OBS already running and connected",
                    (true, false) => "OBS 已启动并连接",
                    (false, false) => "OBS 已在运行并连接",
                };
                format!("{message} · {}", probe.obs_version)
            }
            Ok(ObsObservation::Connection(probe)) => {
                let state = match (probe.streaming, english) {
                    (true, true) => "Streaming",
                    (false, true) => "Stream idle",
                    (true, false) => "推流中",
                    (false, false) => "未推流",
                };
                format!(
                    "OBS {} · WebSocket {} · {state}",
                    probe.obs_version, probe.websocket_version
                )
            }
            Ok(ObsObservation::Bitrate(found)) => {
                self.bitrate = found.bitrate_kbps.filter(|_| found.editable);
                self.target = self
                    .bitrate
                    .map(|value| value.to_string())
                    .unwrap_or_default();
                if let Some(value) = self.bitrate {
                    let label = match (action, english) {
                        (ObsAction::SaveBitrate(_), true) => "Saved and verified",
                        (ObsAction::SaveBitrate(_), false) => "已保存并回读",
                        (_, true) => "Configured bitrate",
                        (_, false) => "配置码率",
                    };
                    let timing = match (found.outputs_active, english) {
                        (true, true) => "Output active. Changes apply to the next stream.",
                        (true, false) => "当前输出正在运行，更改在下次开播时生效。",
                        (false, true) => "Applies to the next stream.",
                        (false, false) => "下次开播生效。",
                    };
                    format!("Simple · {label} {value} Kbps · {timing}")
                } else if english {
                    "Advanced mode. Set the bitrate in OBS Settings → Output → Streaming.".into()
                } else {
                    "高级输出模式，请在 OBS 的「设置 → 输出 → 推流」中配置码率。".into()
                }
            }
            Err(error) => {
                self.bitrate = None;
                self.target.clear();
                let hint = match (action, english) {
                    (ObsAction::SaveBitrate(_), true) => {
                        "Read the current bitrate before trying another change."
                    }
                    (ObsAction::SaveBitrate(_), false) => "请先重新读取当前码率，再决定是否修改。",
                    (_, true) => "Check the WebSocket settings and password, then try again.",
                    (_, false) => "请核对 WebSocket 设置和密码后重试。",
                };
                format!("{error} · {hint}")
            }
        };
    }
}

impl ObsPane {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        view: &crate::bridge::View,
        english: bool,
        enabled: bool,
        can_connect: bool,
        receipt: Option<Receipt>,
    ) -> Option<PaneAction> {
        if let Some(receipt) = receipt
            && let Some(draft) = &mut self.draft
            && draft.matching(&view.obs_settings, view.revision)
        {
            draft.accept(receipt, english);
        }
        let open = self.is_open();
        let mut render = |ui: &mut egui::Ui| {
            if let Some(edit) = self.show(ui, &view.obs_settings, view.revision, english, enabled) {
                return Some(PaneAction::Save(edit));
            }
            let draft = self.draft.as_mut()?;
            let clean =
                draft.values == draft.original && draft.matching(&view.obs_settings, view.revision);
            draft.controls(ui, english, enabled, can_connect, clean)
        };
        if open {
            egui::ScrollArea::vertical()
                .id_salt("obs-settings")
                .show(ui, render)
                .inner
        } else {
            render(ui)
        }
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

impl Draft {
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        can_connect: bool,
        clean: bool,
    ) -> Option<PaneAction> {
        let tr = |en, zh| if english { en } else { zh };
        ui.separator();
        if !can_connect {
            ui.label(tr(
                "Open OBS settings in the native account window to connect.",
                "请在原生账号配置窗口打开 OBS 设置以连接。",
            ));
            return None;
        }
        if !clean {
            // A previous endpoint's password and observations must not follow an edit.
            self.password = ObsPassword::default();
            self.bitrate = None;
            self.target.clear();
            self.feedback.clear();
            ui.label(tr(
                "Save or discard your settings before connecting.",
                "请先保存或放弃设置更改，再连接 OBS。",
            ));
        }
        let action = ui
            .add_enabled_ui(enabled && clean, |ui| {
                ui.label(tr(
                    "WebSocket password (save separately for linking)",
                    "WebSocket 密码（联动需单独保存）",
                ));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut *self.password)
                            .password(true)
                            .char_limit(256),
                    )
                    .changed()
                {
                    self.bitrate = None;
                    self.target.clear();
                    self.feedback.clear();
                }
                let mut action = None;
                if ui
                    .button(if self.password.is_empty() {
                        tr("Remove saved OBS password", "清除已保存的 OBS 密码")
                    } else {
                        tr("Save password for OBS link", "为 OBS 联动保存密码")
                    })
                    .clicked()
                {
                    action = Some(ObsAction::StorePassword);
                }
                if ui
                    .add_enabled(
                        self.original.is_local(),
                        egui::Button::new(tr("Launch local OBS", "启动本机 OBS")),
                    )
                    .clicked()
                {
                    action = Some(ObsAction::Launch);
                }
                if !self.original.is_local() {
                    ui.label(tr(
                        "Start OBS on the remote computer.",
                        "请在远端电脑启动 OBS。",
                    ));
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Test connection", "测试连接")).clicked() {
                        action = Some(ObsAction::Probe);
                    }
                    if ui.button(tr("Read bitrate", "读取码率")).clicked() {
                        action = Some(ObsAction::ReadBitrate);
                    }
                });
                if let Some(current) = self.bitrate {
                    ui.label(tr("Next stream bitrate (Kbps)", "下次开播码率（Kbps）"));
                    ui.text_edit_singleline(&mut self.target);
                    let value = self
                        .target
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (OBS_MIN_BITRATE_KBPS..=OBS_MAX_BITRATE_KBPS).contains(n));
                    if value.is_none() {
                        ui.label(tr(
                            "Enter an integer from 100 to 100000.",
                            "请输入 100 到 100000 之间的整数。",
                        ));
                    }
                    if let Some(value) = value
                        && ui
                            .add_enabled(
                                value != current,
                                egui::Button::new(tr("Save bitrate and verify", "保存码率并回读")),
                            )
                            .clicked()
                    {
                        action = Some(ObsAction::SaveBitrate(value));
                    }
                }
                action
            })
            .inner;
        if let Some(action) = action {
            self.pending = Some(action);
            self.feedback.clear();
            return Some(PaneAction::Control(ObsControl {
                action,
                revision: self.revision,
                password: (!self.password.is_empty()).then(|| self.password.clone()),
            }));
        }
        if self.pending.is_some() && !enabled {
            ui.label(tr("Waiting for OBS…", "正在等待 OBS 响应…"));
        } else if !self.feedback.is_empty() {
            ui.label(&self.feedback);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};

    // Use the actual painted label for each click, including disabled Save.
    pub(super) fn position(shape: &Shape, label: &str) -> Option<egui::Pos2> {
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

#[cfg(test)]
mod transport_tests;
