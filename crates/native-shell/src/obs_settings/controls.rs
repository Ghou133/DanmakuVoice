//! Explicit actions against the saved endpoint. Typing a password does not
//! store it, and changing an endpoint invalidates the previous observation.
use super::{Draft, Ink, ObsAction, ObsControl, ObsPassword, PaneAction, connection::entry, skin};
use danmakuvoice::preview_obs::{OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS};
use eframe::egui::{self, Button, RichText, Sense, Stroke, Ui, vec2};

impl Draft {
    pub(super) fn clear_connection(&mut self) {
        self.password = ObsPassword::default();
        self.reset_editor = true;
        self.show_password = false;
        self.clear_observation();
    }

    fn clear_observation(&mut self) {
        self.forget = false;
        self.tested_input = false;
        self.bitrate = None;
        self.target.clear();
        self.feedback.clear();
        self.failed = false;
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        english: bool,
        enabled: bool,
        clean: bool,
        advanced: bool,
        has_password: bool,
    ) -> Option<PaneAction> {
        let tr = |en, zh| if english { en } else { zh };
        let ink = Ink::new(ui);
        ui.add_space(2.);
        ui.separator();
        ui.add_space(2.);
        if !clean {
            skin::hint(
                ui,
                tr(
                    "Save or discard your settings before connecting.",
                    "请先保存或放弃设置更改，再连接 OBS。",
                ),
            );
        }

        if !advanced || !has_password {
            self.forget = false;
        }
        if !enabled || !ui.input(|i| i.focused) {
            self.show_password = false;
        }

        let action = ui
            .add_enabled_ui(enabled && clean, |ui| {
                self.password_field(ui, english, has_password);
                let mut action = if advanced && (has_password || !self.password.is_empty()) {
                    self.password_actions(ui, english)
                } else {
                    None
                };

                let local = self.original.is_local();
                let remote = tr(
                    "Start OBS on the remote computer.",
                    "请在远端电脑启动 OBS。",
                );
                ui.add_space(4.);
                let cell = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                ui.horizontal(|ui| {
                    let launch = Button::new(tr("Launch local OBS", "启动本机 OBS"))
                        .min_size(vec2(cell, 34.))
                        .corner_radius(17);
                    let button = ui.add_enabled(local, launch);
                    if !local {
                        button.clone().on_disabled_hover_text(remote);
                    }
                    if button.clicked() {
                        action = Some(ObsAction::Launch);
                    }
                    let label = if advanced {
                        tr("Test connection", "测试连接")
                    } else {
                        tr("Connect", "连接")
                    };
                    if ui.add_sized([cell, 34.], ink.primary(label)).clicked() {
                        action = Some(ObsAction::Probe);
                    }
                });
                if !local {
                    skin::hint(ui, remote);
                }
                if self.tested_input {
                    skin::hint(
                        ui,
                        tr(
                            "Test passed. Save this password and reconnect to link OBS.",
                            "测试通过。要联动 OBS，请保存密码后再连接。",
                        ),
                    );
                    if !advanced && let Some(store) = self.password_actions(ui, english) {
                        action = Some(store);
                    }
                }
                if advanced {
                    ui.add_space(3.);
                    if let Some(bitrate) = self.bitrate_actions(ui, english) {
                        action = Some(bitrate);
                    }
                }
                action
            })
            .inner;
        if let Some(action) = action {
            self.save = super::SaveState::Idle;
            self.pending = Some(action);
            self.open_preview = !advanced && action == ObsAction::Probe;
            self.show_password = false;
            self.forget = false;
            self.feedback.clear();
            return Some(PaneAction::Control(ObsControl {
                action,
                revision: self.revision,
                password: (!self.password.is_empty()).then(|| self.password.clone()),
            }));
        }
        if !self.feedback.is_empty() {
            ui.add_space(2.);
            let status = ui.label(
                RichText::new(&self.feedback)
                    .size(13.)
                    .color(if self.failed { ink.rose } else { ink.live }),
            );
            if std::mem::take(&mut self.reveal_feedback) {
                status.scroll_to_me(None);
            }
        }
        None
    }

    fn password_field(&mut self, ui: &mut Ui, english: bool, has_password: bool) {
        let tr = |en, zh| if english { en } else { zh };
        let caption = tr(
            "WebSocket password · not saved on connect",
            "WebSocket 密码 · 仅连接不会保存",
        );
        skin::hint(ui, caption);
        let width = (ui.available_width() - 38. - ui.spacing().item_spacing.x).max(48.);
        ui.horizontal(|ui| {
            let id = egui::Id::new("obs-websocket-password");
            if std::mem::take(&mut self.reset_editor) {
                // An earlier panel's undo stack must not follow a saved or
                // discarded password to a different server.
                ui.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
            }
            if entry(
                ui,
                width,
                tr("WebSocket password", "WebSocket 密码"),
                egui::TextEdit::singleline(&mut *self.password)
                    .id(id)
                    .password(!self.show_password)
                    .hint_text(if has_password {
                        tr("Leave blank to use saved password", "留空使用已保存的密码")
                    } else {
                        tr("Optional if OBS has no password", "OBS 未设置密码时可留空")
                    })
                    .char_limit(256),
            )
            .changed()
            {
                self.save = super::SaveState::Idle;
                self.clear_observation();
            }
            if self.password.is_empty() {
                self.show_password = false;
            }
            ui.add_enabled_ui(!self.password.is_empty(), |ui| {
                password_visibility(ui, english, &mut self.show_password);
            });
        });
    }

    fn password_actions(&mut self, ui: &mut Ui, english: bool) -> Option<ObsAction> {
        let tr = |en, zh| if english { en } else { zh };
        let ink = Ink::new(ui);
        if !self.password.is_empty() {
            return ui
                .add(
                    Button::new(tr("Save password for OBS link", "为 OBS 联动保存密码"))
                        .corner_radius(16)
                        .min_size(vec2(0., 32.)),
                )
                .clicked()
                .then_some(ObsAction::StorePassword);
        }
        if !self.forget {
            let label = tr("Remove saved OBS password", "清除已保存的 OBS 密码");
            if ui
                .add(
                    Button::new(RichText::new(label).color(ink.secondary).size(12.5))
                        .min_size(vec2(0., 32.))
                        .frame_when_inactive(false),
                )
                .clicked()
            {
                self.forget = true;
            }
            return None;
        }
        skin::hint(
            ui,
            tr(
                "Remove the password saved here? OBS itself will keep its password.",
                "只清除这里保存的密码，OBS 端密码不会改变。",
            ),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Cancel", "取消")).clicked() {
                self.forget = false;
            }
            ui.add(Button::new(
                RichText::new(tr("Remove password", "确认清除密码")).color(ink.rose),
            ))
            .clicked()
            .then_some(ObsAction::StorePassword)
        })
        .inner
    }

    fn bitrate_actions(&mut self, ui: &mut Ui, english: bool) -> Option<ObsAction> {
        let tr = |en, zh| if english { en } else { zh };
        let ink = Ink::new(ui);
        if ui
            .add(
                Button::new(tr("Read bitrate", "读取码率"))
                    .min_size(vec2(96., 32.))
                    .corner_radius(16),
            )
            .clicked()
        {
            return Some(ObsAction::ReadBitrate);
        }
        let current = self.bitrate?;
        let label = tr("Next stream bitrate (Kbps)", "下次开播码率（Kbps）");
        skin::hint(ui, label);
        let field = (ui.available_width() * 0.35).clamp(78., 126.);
        let (save, value) = ui
            .horizontal(|ui| {
                entry(
                    ui,
                    field,
                    label,
                    egui::TextEdit::singleline(&mut self.target)
                        .horizontal_align(egui::Align::Center),
                );
                let value = self
                    .target
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (OBS_MIN_BITRATE_KBPS..=OBS_MAX_BITRATE_KBPS).contains(n));
                let save = ui.add_enabled(
                    value.is_some_and(|v| v != current),
                    Button::new(tr("Save bitrate and verify", "保存码率并回读"))
                        .min_size(vec2(ui.available_width(), 34.))
                        .corner_radius(17),
                );
                (save.clicked(), value)
            })
            .inner;
        if value.is_none() {
            ui.colored_label(
                ink.rose,
                tr(
                    "Enter an integer from 100 to 100000.",
                    "请输入 100 到 100000 之间的整数。",
                ),
            );
        }
        value.filter(|_| save).map(ObsAction::SaveBitrate)
    }
}

/// The eye keeps its place when empty, so typing never moves the primary
/// action under the pointer. Keep the original checkbox semantics for UIA.
fn password_visibility(ui: &mut Ui, english: bool, shown: &mut bool) {
    let tr = |en, zh| if english { en } else { zh };
    let ink = Ink::new(ui);
    let (rect, mut r) = ui.allocate_exact_size(vec2(38., 34.), Sense::click());
    if r.clicked() {
        *shown = !*shown;
        r.mark_changed();
    }
    let label = tr("Show password", "显示密码");
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *shown, label)
    });
    let t = ui
        .ctx()
        .animate_bool_with_time(r.id.with("reveal"), *shown, ui.style().animation_time);
    let p = ui.painter();
    if r.hovered() || *shown {
        p.rect_filled(rect, 11., ink.wash);
    }
    ink.focus(ui, rect, &r);
    let c = rect.center();
    let line = Stroke::new(1.45, ink.secondary.lerp_to_gamma(ink.accent, t));
    for y in [-1., 1.] {
        p.add(egui::Shape::line(
            vec![
                c - vec2(9., 0.),
                c + vec2(-5., 4. * y),
                c + vec2(0., 5.4 * y),
                c + vec2(5., 4. * y),
                c + vec2(9., 0.),
            ],
            line,
        ));
    }
    p.circle_stroke(c, 2.4, line);
    if t < 1. {
        let extent = vec2(7., 7.) * (1. - t);
        p.line_segment([c - extent, c + extent], line);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if *shown {
            tr("Hide password", "隐藏密码")
        } else {
            label
        });
}
