use danmakuvoice::preview_obs::{
    OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS, ObsAction, ObsControl, ObsObservation, ObsPassword,
    ObsSettings, ObsSettingsEdit,
};
use eframe::egui;

#[derive(Default)]
pub struct ObsPane {
    draft: Option<Draft>,
    advanced: bool,
    discard: bool,
}

struct Draft {
    revision: u64,
    original: ObsSettings,
    values: ObsSettings,
    password: ObsPassword,
    show_password: bool,
    forget: bool,
    bitrate: Option<u32>,
    target: String,
    pending: Option<ObsAction>,
    open_preview: bool,
    feedback: String,
}

impl Draft {
    fn new(settings: &ObsSettings, revision: u64) -> Self {
        Self {
            revision,
            original: settings.clone(),
            values: settings.clone(),
            password: ObsPassword::default(),
            show_password: false,
            forget: false,
            bitrate: None,
            target: String::new(),
            pending: None,
            open_preview: false,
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
                self.show_password = false;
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
    pub fn open(&mut self, saved: &ObsSettings, revision: u64) {
        self.advanced = false;
        self.discard = false;
        self.draft = Some(Draft::new(saved, revision));
    }

    pub(crate) fn has_draft(&self, saved: &ObsSettings) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.values != d.original && &d.values != saved)
    }
    pub(crate) fn review_leave(&mut self) {
        self.discard = true;
    }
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
            let enter_preview = std::mem::take(&mut draft.open_preview)
                && draft.pending == Some(ObsAction::Probe)
                && receipt.revision == view.revision
                && matches!(receipt.result, Ok(ObsObservation::Connection(_)));
            draft.accept(receipt, english);
            if enter_preview {
                self.draft = None;
                crate::overlay_settings::OverlayPane::open_after_connection(
                    ui.ctx(),
                    view.revision,
                );
                return None;
            }
        }
        let open = self.is_open();
        let mut render = |ui: &mut egui::Ui| {
            if let Some(edit) = self.form(
                ui,
                &view.obs_settings,
                view.revision,
                english,
                enabled,
                view.overlay.obs_connected,
            ) {
                return Some(PaneAction::Save(edit));
            }
            let draft = self.draft.as_mut()?;
            let clean =
                draft.values == draft.original && draft.matching(&view.obs_settings, view.revision);
            draft.controls(ui, english, enabled, can_connect, clean, self.advanced)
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

    #[cfg(test)]
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        saved: &ObsSettings,
        revision: u64,
        english: bool,
        enabled: bool,
    ) -> Option<ObsSettingsEdit> {
        self.form(ui, saved, revision, english, enabled, false)
    }

    fn form(
        &mut self,
        ui: &mut egui::Ui,
        saved: &ObsSettings,
        revision: u64,
        english: bool,
        enabled: bool,
        connected: bool,
    ) -> Option<ObsSettingsEdit> {
        let tr = |en, zh| if english { en } else { zh };
        let Some(draft) = &mut self.draft else {
            let status = if connected {
                tr(
                    "Connected · Manage OBS connection",
                    "已连接 · 管理 OBS 连接",
                )
            } else if saved.enabled {
                tr("Disconnected · Check connection", "未连接 · 检查连接设置")
            } else {
                tr(
                    "Not connected · Optional control",
                    "未连接 · 可选的 OBS 联动",
                )
            };
            if crate::settings_ui::route(
                ui,
                crate::settings_ui::Mark::Link,
                tr("OBS settings", "OBS 设置"),
                status,
                true,
            ) {
                self.open(saved, revision);
            }
            return None;
        };

        if !draft.matching(saved, revision)
            && (draft.values == draft.original || &draft.values == saved)
        {
            *draft = Draft::new(saved, revision);
        }
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(tr("Back to settings", "返回设置"))
                    .corner_radius(16)
                    .min_size(egui::vec2(78., 32.)),
            )
            .clicked()
            || (enabled && crate::settings_ui::back_key(ui))
        {
            if draft.values == draft.original {
                self.draft = None;
                return None;
            }
            self.discard = !self.discard;
        }
        let ink = crate::settings_ui::Ink::new(ui);
        if draft.values == draft.original {
            self.discard = false;
        }
        if self.discard {
            let id = ui.id().with("show-discard");
            let pass = ui.ctx().cumulative_pass_nr();
            let seen = ui.data_mut(|d| {
                let last = d.get_temp::<u64>(id);
                d.insert_temp(id, pass);
                last == Some(pass.saturating_sub(1))
            });
            if !seen {
                ui.scroll_to_cursor(Some(egui::Align::TOP));
            }
            crate::settings_ui::hint(
                ui,
                tr(
                    "Connection changes have not been saved.",
                    "新的连接设置还没有保存。",
                ),
            );
            let mut back = false;
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Keep editing", "继续编辑")).clicked() {
                    self.discard = false;
                }
                if ui
                    .add(egui::Button::new(
                        egui::RichText::new(tr("Discard changes and go back", "放弃更改并返回"))
                            .color(ink.rose),
                    ))
                    .clicked()
                {
                    back = true;
                }
            });
            if back {
                self.draft = None;
                return None;
            }
        }
        let compact = ui.ctx().content_rect().height() <= 600.;
        ui.add_space(if compact { 1. } else { 7. });
        ui.horizontal(|ui| {
            ui.heading(
                egui::RichText::new(if connected {
                    tr("Connected to OBS", "已连接 OBS")
                } else {
                    tr("Connect to OBS", "连接 OBS")
                })
                .size(19.)
                .color(ink.text),
            );
            let (strip, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.), egui::Sense::hover());
            let p = ui.painter();
            let link = if connected { ink.live } else { ink.accent };
            let a = strip.right_center() - egui::vec2(78., 0.);
            let b = strip.right_center() - egui::vec2(14., 0.);
            let offset = egui::vec2(10., 0.);
            let stroke = egui::Stroke::new(1., link);
            p.circle_stroke(a, 9., stroke);
            p.circle_filled(a, 3., link);
            if connected {
                p.line_segment([a + offset, b - offset], stroke);
            } else {
                p.add(egui::Shape::dashed_line(
                    &[a + offset, b - offset],
                    stroke,
                    3.,
                    4.,
                ));
            }
            p.circle_stroke(b, 9., stroke);
            if connected {
                p.circle_filled(b, 3., link);
            }
        });
        if !connected {
            ui.label(
                egui::RichText::new(tr(
                    "Enable the WebSocket server in OBS › Tools, then enter its port and password.",
                    "打开 OBS 的「工具 › WebSocket 服务器设置」，启用服务器，填入端口和密码。",
                ))
                .color(ink.secondary)
                .size(13.),
            );
        }
        ui.add_space(if compact { 1. } else { 9. });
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
            let width = ui.available_width();
            ui.horizontal(|ui| {
                let port = 78.;
                let host = (width - port - ui.spacing().item_spacing.x).max(48.);
                ui.vertical(|ui| {
                    ui.set_width(host);
                    ui.label(tr("Host", "地址"));
                    ui.add_sized(
                        [host, 31.],
                        crate::pacing::text(egui::TextEdit::singleline(&mut draft.values.host)),
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width(port);
                    ui.label(tr("Port", "端口"));
                    ui.add_sized(
                        [port, 31.],
                        egui::DragValue::new(&mut draft.values.port).range(1..=65535),
                    );
                });
            });
            ui.add_space(2.);
            crate::settings_ui::disclosure(
                ui,
                &mut self.advanced,
                tr("Advanced", "高级"),
                tr("Startup & bitrate", "启动、联动与码率"),
                |ui| {
                    ui.weak(tr(
                        "OBS executable (optional)",
                        "OBS 可执行文件路径（可选）",
                    ));
                    let mut path = draft.values.executable.clone().unwrap_or_default();
                    if ui
                        .add_sized(
                            [width, 31.],
                            crate::pacing::text(egui::TextEdit::singleline(&mut path)),
                        )
                        .changed()
                    {
                        draft.values.executable = (!path.is_empty()).then_some(path);
                    }
                    crate::settings_ui::toggle(
                        ui,
                        &mut draft.values.enabled,
                        tr("Sync with broadcasts", "开播联动 OBS"),
                        width,
                    );
                    crate::settings_ui::toggle(
                        ui,
                        &mut draft.values.auto_launch,
                        tr("Automatically launch OBS", "自动启动 OBS"),
                        width,
                    );
                },
            );
        });
        if draft.values != draft.original
            && ui
                .add_enabled(
                    editable,
                    ink.primary(tr("Save OBS settings", "保存 OBS 设置")),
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
        advanced: bool,
    ) -> Option<PaneAction> {
        let tr = |en, zh| if english { en } else { zh };
        let ink = crate::settings_ui::Ink::new(ui);
        ui.add_space(3.);
        ui.separator();
        ui.add_space(3.);
        if !can_connect {
            ui.label(tr(
                "Offline mode. Window Capture still works without a connection.",
                "当前为离线模式。透明窗可直接采集，无需连接。",
            ));
            return None;
        }
        if !clean {
            // A previous endpoint's password and observations must not follow an edit.
            self.password = ObsPassword::default();
            self.show_password = false;
            self.forget = false;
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
                    "WebSocket password · not saved on connect",
                    "WebSocket 密码 · 仅连接不会保存",
                ));
                if ui
                    .add_sized(
                        [ui.available_width(), 31.],
                        crate::pacing::text(egui::TextEdit::singleline(&mut *self.password)
                            .password(!self.show_password)
                            .char_limit(256)),
                    )
                    .changed()
                {
                    self.bitrate = None;
                    self.target.clear();
                    self.forget=false;
                    self.feedback.clear();
                }
                if !self.password.is_empty() {
                    crate::settings_ui::check(
                        ui,
                        &mut self.show_password,
                        tr("Show password", "显示密码"),
                    );
                } else {
                    self.show_password = false;
                }
                let mut action = None;
                if advanced && self.password.is_empty(){
                    if ui.add(egui::Button::new(egui::RichText::new(tr("Remove saved OBS password","清除已保存的 OBS 密码")).color(ink.secondary).size(12.5)).frame_when_inactive(false)).clicked(){
                        self.forget=true;
                    }
                    if self.forget {
                        crate::settings_ui::hint(ui,tr("Remove the password saved here? OBS itself will keep its password.","只清除这里保存的密码，OBS 端密码不会改变。"));
                        ui.horizontal_wrapped(|ui|{
                            if ui.button(tr("Cancel","取消")).clicked(){self.forget=false;}
                            if ui.add(egui::Button::new(egui::RichText::new(tr("Remove password","确认清除密码")).color(ink.rose))).clicked(){
                                self.forget=false;
                                action=Some(ObsAction::StorePassword);
                            }
                        });
                    }
                } else if advanced && ui.button(tr("Save password for OBS link", "为 OBS 联动保存密码")).clicked(){
                    action=Some(ObsAction::StorePassword);
                }
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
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
                    if ui
                        .add(ink.primary(if advanced {
                            tr("Test connection", "测试连接")
                        } else {
                            tr("Connect", "连接")
                        }))
                        .clicked()
                    {
                        self.open_preview = !advanced;
                        action = Some(ObsAction::Probe);
                    }
                    if advanced && ui.button(tr("Read bitrate", "读取码率")).clicked() {
                        action = Some(ObsAction::ReadBitrate);
                    }
                });
                if advanced && let Some(current) = self.bitrate {
                    ui.label(tr("Next stream bitrate (Kbps)", "下次开播码率（Kbps）"));
                    ui.add(crate::pacing::text(egui::TextEdit::singleline(&mut self.target)));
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
        assert!(click(&mut pane, &saved, 7, "Advanced").is_none());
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
