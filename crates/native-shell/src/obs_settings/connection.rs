//! Endpoint and launch preferences are saved together. A successful save is
//! deliberately separate from testing the server or starting OBS.
use super::{Draft, Ink, PanelView, SaveState, skin};
use danmakuvoice::preview_obs::{ObsSettings, ObsSettingsEdit, normalize_obs_settings};
use eframe::egui::{self, Button, Response, RichText, Stroke, Ui, vec2};

pub(super) fn heading(ui: &mut Ui, view: &PanelView<'_>, same_address: bool) {
    let tr = |en, zh| if view.english { en } else { zh };
    let connected = view.connected && same_address && view.can_connect;
    let ink = Ink::new(ui);
    let compact = ui.ctx().content_rect().height() <= 600.;
    ui.add_space(if compact { 1. } else { 6. });
    ui.horizontal(|ui| {
        let title = if !view.can_connect {
            tr("OBS connection", "OBS 连接")
        } else if connected {
            tr("Connected to OBS", "已连接 OBS")
        } else {
            tr("Connect to OBS", "连接 OBS")
        };
        ui.heading(RichText::new(title).size(19.).color(ink.text));
        // Match the connected-preview motif. A broken line and a hollow
        // destination distinguish a disconnected server without relying on hue.
        let (strip, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 28.), egui::Sense::hover());
        if strip.width() < 76. {
            return;
        }
        let p = ui.painter();
        let link = if connected { ink.live } else { ink.accent };
        let b = strip.right_center() - vec2(13., 0.);
        let a = b - vec2((strip.width() - 26.).min(64.), 0.);
        let ends = [a + vec2(9., 0.), b - vec2(9., 0.)];
        let stroke = Stroke::new(1.2, link);
        if connected {
            p.line_segment(ends, stroke);
        } else {
            p.add(egui::Shape::dashed_line(&ends, stroke, 3., 4.));
        }
        for (center, active) in [(a, true), (b, connected)] {
            if active {
                p.circle_filled(center, 12., link.gamma_multiply(0.08));
                p.circle_filled(center, 3.2, link);
            }
            p.circle_stroke(center, 8.5, stroke);
        }
    });
    if !view.can_connect {
        skin::hint(
            ui,
            tr(
                "Offline mode. Window Capture still works without a connection.",
                "当前为离线模式。透明窗可直接采集，无需连接。",
            ),
        );
    } else if !view.connected {
        skin::hint(
            ui,
            tr(
                "Enable the WebSocket server in OBS › Tools, then enter its port and password.",
                "在 OBS「工具 › WebSocket 服务器设置」中启用服务器，再填入端口和密码。",
            ),
        );
    }
    ui.add_space(if compact { 1. } else { 8. });
}

pub(super) fn entry(ui: &mut Ui, width: f32, label: &str, edit: egui::TextEdit<'_>) -> Response {
    let r = ui.add_sized(
        [width, 34.],
        crate::pacing::text(
            edit.vertical_align(egui::Align::Center)
                .margin(egui::Margin::symmetric(9, 4))
                .desired_width((width - 18.).max(1.)),
        ),
    );
    r.ctx
        .accesskit_node_builder(r.id, |node| node.set_label(label));
    r
}

impl Draft {
    pub(super) fn fields(&mut self, ui: &mut Ui, view: &PanelView<'_>, advanced: &mut bool) {
        let tr = |en, zh| if view.english { en } else { zh };
        let size = ui.available_width();
        ui.horizontal(|ui| {
            let port = 78.;
            let host = (size - port - ui.spacing().item_spacing.x).max(48.);
            ui.vertical(|ui| {
                ui.set_width(host);
                let label = tr("Host", "地址");
                skin::hint(ui, label);
                entry(
                    ui,
                    host,
                    label,
                    egui::TextEdit::singleline(&mut self.values.host)
                        .hint_text(tr("Host name or IPv4", "主机名或 IPv4 地址")),
                )
                .on_hover_text(tr(
                    "Host name or IPv4, without ws:// or a port.",
                    "只填主机名或 IPv4 地址，不含 ws:// 和端口。",
                ));
            });
            ui.vertical(|ui| {
                ui.set_width(port);
                let label = tr("Port", "端口");
                skin::hint(ui, label);
                let r = ui.add_sized(
                    [port, 34.],
                    egui::DragValue::new(&mut self.values.port).range(1..=65535),
                );
                let help = tr(
                    "Click to type or drag to adjust · 1–65535",
                    "点击输入或拖动调整 · 1–65535",
                );
                r.ctx.accesskit_node_builder(r.id, |node| {
                    node.set_label(label);
                    node.set_description(help);
                });
                r.on_hover_text(help);
            });
        });
        ui.add_space(2.);
        skin::disclosure(
            ui,
            advanced,
            tr("Advanced", "高级"),
            if view.can_connect {
                tr("Startup, sync & bitrate", "启动、联动与码率")
            } else {
                tr("Startup & sync", "启动与联动")
            },
            |ui| {
                let width = ui.available_width();
                let label = tr("OBS executable (optional)", "OBS 可执行文件路径（可选）");
                skin::hint(ui, label);
                let mut path = self.values.executable.clone().unwrap_or_default();
                if entry(
                    ui,
                    width,
                    label,
                    egui::TextEdit::singleline(&mut path)
                        .hint_text(tr("Auto-detect obs64.exe", "自动查找 obs64.exe")),
                )
                .on_hover_text(tr(
                    "Enter a full path to obs64.exe or leave blank to detect it.",
                    "填写 obs64.exe 的完整路径，留空则自动查找。",
                ))
                .changed()
                {
                    self.values.executable = (!path.is_empty()).then_some(path);
                }
                skin::toggle(
                    ui,
                    &mut self.values.enabled,
                    tr("Sync with broadcasts", "开播联动 OBS"),
                    width,
                )
                .on_hover_text(tr(
                    "Start and stop OBS streaming with your broadcast.",
                    "开播和下播时，同步开始和停止 OBS 推流。",
                ));
                skin::toggle(
                    ui,
                    &mut self.values.auto_launch,
                    tr("Automatically launch OBS", "自动启动 OBS"),
                    width,
                )
                .on_hover_text(tr(
                    "Launch local OBS if needed when going live with sync on.",
                    "启用开播联动后，开播时按需启动本机 OBS。",
                ));
                if !self.values.is_local() {
                    skin::hint(
                        ui,
                        tr(
                            "Launch settings apply to local OBS only.",
                            "启动路径和自动启动仅对本机 OBS 生效。",
                        ),
                    );
                }
            },
        );
    }

    fn validation_error(&self, candidate: &ObsSettings, english: bool) -> Option<&'static str> {
        let tr = |en, zh| if english { en } else { zh };
        // Reuse the controller's format rules. Do not probe the filesystem or
        // reinterpret a saved path on the machine running the editor.
        let endpoint = ObsSettings {
            host: candidate.host.clone(),
            port: candidate.port,
            ..Default::default()
        };
        if !endpoint.is_valid() {
            Some(tr(
                "Enter a host name or IPv4 without a port or ws://.",
                "请输入主机名或 IPv4 地址，不含端口和 ws://。",
            ))
        } else if candidate.executable != self.original.executable && !candidate.is_valid() {
            Some(tr(
                "Enter a full path to obs64.exe or leave it blank.",
                "请填写 obs64.exe 的完整路径，或留空自动查找。",
            ))
        } else {
            None
        }
    }

    pub(super) fn save_row(
        &mut self,
        ui: &mut Ui,
        english: bool,
        editable: bool,
    ) -> Option<ObsSettingsEdit> {
        let tr = |en, zh| if english { en } else { zh };
        let ink = Ink::new(ui);
        let candidate = normalize_obs_settings(self.values.clone());
        let error = self.validation_error(&candidate, english);
        if let Some(message) = error {
            ui.label(RichText::new(message).color(ink.rose).size(13.));
        }
        let save = ui
            .horizontal_wrapped(|ui| {
                let save = ui
                    .add_enabled(
                        editable && error.is_none(),
                        ink.primary(tr("Save OBS settings", "保存 OBS 设置")),
                    )
                    .clicked();
                if ui
                    .add_enabled(
                        editable,
                        Button::new(tr("Revert", "撤销更改"))
                            .min_size(vec2(72., 34.))
                            .corner_radius(17)
                            .frame_when_inactive(false),
                    )
                    .clicked()
                {
                    self.values.clone_from(&self.original);
                }
                save
            })
            .inner;
        if save {
            self.save = SaveState::Saving;
            self.values.clone_from(&candidate);
            return Some(ObsSettingsEdit {
                revision: self.revision,
                settings: candidate,
            });
        }
        None
    }
}
