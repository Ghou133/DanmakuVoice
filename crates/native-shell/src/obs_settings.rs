mod connection;
mod controls;

use crate::settings_ui::{self as skin, Ink};
use danmakuvoice::preview_obs::{
    ObsAction, ObsControl, ObsObservation, ObsPassword, ObsSettings, ObsSettingsEdit,
};
use eframe::egui;

#[derive(Default)]
pub struct ObsPane {
    draft: Option<Draft>,
    advanced: bool,
    discard: bool,
}

#[derive(PartialEq, Eq)]
enum SaveState {
    Idle,
    Saving,
    Saved,
}

struct PanelView<'a> {
    saved: &'a ObsSettings,
    revision: u64,
    english: bool,
    enabled: bool,
    connected: bool,
    has_password: bool,
    can_connect: bool,
}

struct Draft {
    revision: u64,
    original: ObsSettings,
    values: ObsSettings,
    save: SaveState,
    password: ObsPassword,
    reset_editor: bool,
    show_password: bool,
    forget: bool,
    bitrate: Option<u32>,
    target: String,
    pending: Option<ObsAction>,
    open_preview: bool,
    tested_input: bool,
    feedback: String,
    failed: bool,
    reveal_feedback: bool,
}

impl Draft {
    fn new(settings: &ObsSettings, revision: u64) -> Self {
        Self {
            revision,
            original: settings.clone(),
            values: settings.clone(),
            save: SaveState::Idle,
            password: ObsPassword::default(),
            reset_editor: true,
            show_password: false,
            forget: false,
            bitrate: None,
            target: String::new(),
            pending: None,
            open_preview: false,
            tested_input: false,
            feedback: String::new(),
            failed: false,
            reveal_feedback: false,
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
        self.failed = receipt.result.is_err();
        self.tested_input = !self.password.is_empty()
            && matches!(
                receipt.result,
                Ok(ObsObservation::Connection(_) | ObsObservation::Launched(..))
            );
        self.reveal_feedback = true;
        self.feedback = match receipt.result {
            Ok(ObsObservation::PasswordStored) => {
                let removed = self.password.is_empty();
                self.password = ObsPassword::default();
                self.reset_editor = true;
                self.show_password = false;
                match (removed, english) {
                    (true, true) => "Saved OBS password removed.",
                    (true, false) => "已清除在这里保存的 OBS 密码。",
                    (false, true) => "Saved OBS password updated.",
                    (false, false) => "已更新联动使用的 OBS 密码。",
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
                match (action, english) {
                    (ObsAction::SaveBitrate(_), true) => {
                        format!("{error} · Read the bitrate again before retrying.")
                    }
                    (ObsAction::SaveBitrate(_), false) => {
                        format!("{error} · 请重新读取码率后再试。")
                    }
                    (_, true) => format!(
                        "{error} · Check the WebSocket settings and password, then try again."
                    ),
                    (_, false) => error,
                }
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
                && draft.password.is_empty()
                && view.overlay.obs_connected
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
        self.form(
            ui,
            PanelView {
                saved: &view.obs_settings,
                revision: view.revision,
                english,
                enabled,
                connected: view.overlay.obs_connected,
                has_password: view.obs_has_password,
                can_connect,
            },
        )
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
        match self.form(
            ui,
            PanelView {
                saved,
                revision,
                english,
                enabled,
                connected: false,
                has_password: false,
                can_connect: false,
            },
        ) {
            Some(PaneAction::Save(edit)) => Some(edit),
            _ => None,
        }
    }

    fn form(&mut self, ui: &mut egui::Ui, view: PanelView<'_>) -> Option<PaneAction> {
        let PanelView {
            saved,
            revision,
            english,
            enabled,
            connected,
            has_password,
            can_connect,
        } = view;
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
            if skin::route(
                ui,
                skin::Mark::Link,
                tr("OBS settings", "OBS 设置"),
                status,
                enabled,
            ) {
                self.open(saved, revision);
            }
            return None;
        };

        if !draft.matching(saved, revision)
            && (draft.values == draft.original || &draft.values == saved)
        {
            let confirmed = draft.save == SaveState::Saving && &draft.values == saved;
            *draft = Draft::new(saved, revision);
            if confirmed {
                draft.save = SaveState::Saved;
            }
        } else if enabled && draft.save == SaveState::Saving {
            // A completed command without a matching view is not evidence of a save.
            draft.save = SaveState::Idle;
        }

        // Keep navigation and the leave decision in reach even at the bottom
        // of the bitrate editor. Only the form beneath them scrolls.
        let dirty = draft.values != draft.original;
        if !dirty {
            self.discard = false;
        }
        let ink = Ink::new(ui);
        let back = ui
            .horizontal(|ui| {
                let back = ui
                    .add_enabled_ui(enabled, |ui| {
                        skin::back_link(ui, tr("Back to settings", "返回设置"))
                    })
                    .inner;
                let status = if !enabled {
                    Some((
                        ink.accent,
                        if draft.pending == Some(ObsAction::StorePassword) {
                            tr("Updating password…", "正在更新密码…")
                        } else if draft.pending.is_some() {
                            tr("Waiting for OBS…", "正在等待 OBS 响应…")
                        } else if draft.save == SaveState::Saving {
                            tr("Saving…", "正在保存…")
                        } else {
                            tr("Working…", "处理中…")
                        },
                    ))
                } else if dirty {
                    Some((ink.rose, tr("Unsaved changes", "未保存")))
                } else if draft.save == SaveState::Saved {
                    Some((ink.live, tr("Saved", "已保存")))
                } else {
                    None
                };
                if let Some((color, text)) = status {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(text).size(12.5).color(color));
                    });
                }
                back
            })
            .inner;
        if enabled && (back || skin::back_key(ui)) {
            if draft.forget {
                draft.forget = false;
            } else if !dirty {
                self.draft = None;
                return None;
            } else {
                self.discard = !self.discard;
            }
        }

        if self.discard {
            skin::hint(
                ui,
                tr(
                    "Connection changes have not been saved.",
                    "新的连接设置还没有保存。",
                ),
            );
            let mut leave = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x = 8.;
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(tr("Keep editing", "继续编辑"))
                            .corner_radius(16)
                            .min_size(egui::vec2(82., 32.)),
                    )
                    .clicked()
                {
                    self.discard = false;
                }
                leave = ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(
                            egui::RichText::new(tr(
                                "Discard changes and go back",
                                "放弃更改并返回",
                            ))
                            .color(ink.rose),
                        )
                        .corner_radius(16)
                        .min_size(egui::vec2(0., 32.)),
                    )
                    .clicked();
            });
            if leave {
                self.draft = None;
                return None;
            }
            ui.separator();
        }

        if !draft.matching(saved, revision) {
            ui.colored_label(
                ink.rose,
                tr("Saved settings have changed.", "已保存的设置有变更。"),
            );
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr("Discard draft and reload", "放弃草稿并重新载入")),
                )
                .clicked()
            {
                *draft = Draft::new(saved, revision);
                self.discard = false;
            }
        }
        let current = draft.matching(saved, revision);
        egui::ScrollArea::vertical()
            .id_salt("obs-settings")
            .show(ui, |ui| {
                let same_address =
                    draft.values.host == saved.host && draft.values.port == saved.port;
                connection::heading(ui, &view, same_address);
                ui.add_enabled_ui(enabled && current, |ui| {
                    draft.fields(ui, &view, &mut self.advanced);
                });
                let clean = current && draft.values == draft.original;
                if !clean || !can_connect {
                    // Passwords and observations belong to the saved endpoint only.
                    draft.clear_connection();
                }
                if !clean && let Some(edit) = draft.save_row(ui, english, enabled && current) {
                    self.discard = false;
                    return Some(PaneAction::Save(edit));
                }
                if !can_connect {
                    return None;
                }
                draft.controls(ui, english, enabled, clean, self.advanced, has_password)
            })
            .inner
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
    fn invalid_endpoint_cannot_save_and_leave_review_preserves_or_discards_the_draft() {
        let saved = ObsSettings::default();
        let mut pane = ObsPane::default();
        pane.open(&saved, 3);
        pane.draft.as_mut().unwrap().values.host = "ws://127.0.0.1:4455".into();
        assert!(click(&mut pane, &saved, 3, "Save OBS settings").is_none());
        assert!(click(&mut pane, &saved, 3, "Back to settings").is_none());
        assert!(pane.discard);
        assert!(click(&mut pane, &saved, 3, "Keep editing").is_none());
        assert!(!pane.discard && pane.has_draft(&saved));
        assert!(click(&mut pane, &saved, 3, "Revert").is_none());
        assert!(pane.is_open() && !pane.has_draft(&saved));
        pane.draft.as_mut().unwrap().values.executable = Some("relative/obs64.exe".into());
        assert!(click(&mut pane, &saved, 3, "Save OBS settings").is_none());
        pane.review_leave();
        assert!(click(&mut pane, &saved, 3, "Discard changes and go back").is_none());
        assert!(!pane.is_open());
    }

    #[test]
    fn offline_preferences_only_report_saved_after_the_matching_view_arrives() {
        let context = Context::default();
        let saved = ObsSettings::default();
        let mut pane = ObsPane::default();
        pane.open(&saved, 3);
        pane.draft.as_mut().unwrap().values.port = 4460;
        let edit = click(&mut pane, &saved, 3, "Save OBS settings").unwrap();
        for (settings, revision, enabled, status) in [
            (&saved, 3, false, "Saving…"),
            (&edit.settings, 4, true, "Saved"),
        ] {
            let mut output = context.run_ui(Default::default(), |ui| {
                assert!(pane.show(ui, settings, revision, true, enabled).is_none());
            });
            output.textures_delta.clear();
            let painted = |label| {
                output
                    .shapes
                    .iter()
                    .any(|s| position(&s.shape, label).is_some())
            };
            assert!(painted(status));
            assert!(painted(
                "Offline mode. Window Capture still works without a connection."
            ));
            assert!(!painted("Connect") && !painted("Launch local OBS"));
        }
        assert!(!pane.has_draft(&edit.settings));
    }

    #[test]
    fn password_eye_keeps_the_connect_button_still_and_remasks_on_focus_loss() {
        let context = Context::default();
        crate::overlay_settings::install_preview_test_fonts(&context);
        let saved = ObsSettings::default();
        for (english, size) in [
            (true, egui::vec2(780., 580.)),
            (false, egui::vec2(1040., 740.)),
        ] {
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let sheet =
                danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Settings);
            let top = if size.y <= 600. { 13. } else { 21. };
            let body = egui::Rect::from_min_max(
                sheet.min + egui::vec2(25., top + 52.),
                sheet.max - egui::vec2(25., 19.),
            );
            let mut pane = ObsPane::default();
            pane.open(&saved, 1);
            let draw = |pane: &mut ObsPane, events: Vec<Event>, focused: bool| {
                let mut output = context.run_ui(
                    RawInput {
                        screen_rect: Some(window),
                        events,
                        focused,
                        ..Default::default()
                    },
                    |parent| {
                        let mut ui = parent.new_child(egui::UiBuilder::new().max_rect(body));
                        ui.set_clip_rect(body);
                        *ui.visuals_mut() = if english {
                            egui::Visuals::light()
                        } else {
                            egui::Visuals::dark()
                        };
                        skin::apply(&mut ui);
                        ui.spacing_mut().scroll.floating_allocated_width = 12.;
                        assert!(
                            pane.form(
                                &mut ui,
                                PanelView {
                                    saved: &saved,
                                    revision: 1,
                                    english,
                                    enabled: true,
                                    connected: false,
                                    has_password: false,
                                    can_connect: true
                                }
                            )
                            .is_none()
                        );
                    },
                );
                output.textures_delta.clear();
                let visible = |label| {
                    output.shapes.iter().find_map(|s| {
                        let point = position(&s.shape, label)?;
                        (s.clip_rect.contains(point) && body.contains(point)).then_some(point)
                    })
                };
                let connect =
                    visible(if english { "Connect" } else { "连接" }).expect("visible action");
                (connect, visible("fixture-input").is_some())
            };
            let initial = draw(&mut pane, vec![], true);
            *pane.draft.as_mut().unwrap().password = "fixture-input".into();
            assert_eq!(draw(&mut pane, vec![], true), (initial.0, false));
            let field = context
                .read_response(egui::Id::new("obs-websocket-password"))
                .unwrap();
            let pos = field.rect.right_center() + egui::vec2(27., 0.);
            assert!(body.contains(pos));
            for pressed in [true, false] {
                draw(
                    &mut pane,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    true,
                );
            }
            assert_eq!(draw(&mut pane, vec![], true), (initial.0, true));
            assert_eq!(draw(&mut pane, vec![], false), (initial.0, false));
            assert!(!pane.draft.as_ref().unwrap().show_password);
        }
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
