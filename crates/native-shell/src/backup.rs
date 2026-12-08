//! Native controls for the isolated v4 backup. This pane never accesses a
//! file, opens a picker, copies a path, or schedules work on its own.
use crate::bridge::BackupReceipt;
use eframe::egui;

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Saving,
    Available(BackupReceipt),
    Failed,
}

#[derive(Default)]
pub struct BackupPane {
    status: Status,
    location_visible: bool,
}

impl BackupPane {
    /// Call only after the bounded worker accepted the export request.
    pub fn submitted(&mut self) {
        self.hide_location();
        self.status = Status::Saving;
    }

    /// Use only the current in-flight worker reply. A previous successful
    /// receipt may still exist after failure; do not present it as a new one.
    pub fn finish(&mut self, reply: Result<BackupReceipt, String>) {
        if !matches!(self.status, Status::Saving) {
            return;
        }
        self.hide_location();
        self.status = match reply {
            Ok(receipt) => Status::Available(receipt),
            Err(_) => Status::Failed,
        };
    }

    pub fn hide_location(&mut self) {
        self.location_visible = false;
    }

    /// Returns true only on an explicit Export or Retry click. The caller
    /// handles queue acceptance separately; revealing a path is local UI only.
    pub fn show(&mut self, ui: &mut egui::Ui, english: bool, enabled: bool) -> bool {
        self.draw(ui, english, enabled, |_, _| {})
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        mut witness: impl FnMut(&str, &egui::Response),
    ) -> bool {
        let tr = |zh, en| if english { en } else { zh };
        ui.heading(tr("隔离配置备份", "Preview configuration backup"));
        ui.label(tr(
            "仅导出当前隔离预览的声音、读法与规则（v4 JSON）。不读取实际用户档案或登录信息。",
            "Exports voices, readings and rules from this isolated preview only (v4 JSON). No personal profile or sign-in data is read.",
        ));
        ui.weak(tr(
            "备份只保留到应用退出或下一次成功导出。不支持从备份恢复。",
            "The file is temporary and is removed on app exit or when a new export succeeds. Restore is unavailable.",
        ));

        let export = ui.add_enabled(
            enabled && !matches!(self.status, Status::Saving),
            egui::Button::new(match self.status {
                Status::Available(_) => tr("重新导出", "Export again"),
                Status::Failed => tr("重试导出", "Retry export"),
                _ => tr("导出隔离配置", "Export preview configuration"),
            }),
        );
        witness("export", &export);
        let export = export.clicked();
        if export {
            self.hide_location();
        }

        match &self.status {
            Status::Idle => {}
            Status::Saving => {
                ui.label(tr("正在导出临时备份…", "Exporting temporary backup…"));
            }
            Status::Failed => {
                ui.label(tr(
                    "没有生成新的备份，请重试。",
                    "No new backup was created. Please retry.",
                ));
            }
            Status::Available(receipt) => {
                if english {
                    ui.label(format!(
                        "Temporary backup ready: {} bytes",
                        receipt.size_bytes
                    ));
                } else {
                    ui.label(format!("临时备份已生成：{} 字节", receipt.size_bytes));
                }
                if !export {
                    let location = ui.button(if self.location_visible {
                        tr("隐藏临时位置", "Hide temporary location")
                    } else {
                        tr("显示临时位置", "Show temporary location")
                    });
                    witness("location", &location);
                    if location.clicked() {
                        self.location_visible = !self.location_visible;
                    }
                    if self.location_visible {
                        // Plain, unselectable text, not an actionable link.
                        ui.add(egui::Label::new(receipt.path.to_string_lossy()).selectable(false));
                    }
                }
            }
        }
        export
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, pos2, vec2};
    use std::path::PathBuf;

    const FIRST: &str = "synthetic-preview-export-location/first-backup.json";
    const SECOND: &str = "synthetic-preview-export-location/second-backup.json";

    fn receipt(path: &str) -> BackupReceipt {
        BackupReceipt {
            path: PathBuf::from(path),
            size_bytes: 245,
        }
    }

    #[derive(Default)]
    struct Frame {
        bounds: Option<Rect>,
        export: bool,
        text: String,
    }

    fn collect_text(shape: &Shape, output: &mut String) {
        match shape {
            Shape::Text(text) => {
                output.push_str(text.galley.text());
                output.push('\n');
            }
            Shape::Vec(shapes) => {
                for child in shapes {
                    collect_text(child, output);
                }
            }
            _ => {}
        }
    }

    fn frame(
        context: &Context,
        pane: &mut BackupPane,
        target: &str,
        enabled: bool,
        pointer: Option<(Pos2, bool)>,
    ) -> Frame {
        let mut result = Frame::default();
        let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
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
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(360., 500.))),
                events,
                ..Default::default()
            },
            |ui| {
                result.export = pane.draw(ui, true, enabled, |id, response| {
                    if id == target {
                        result.bounds = Some(response.rect);
                    }
                });
            },
        );
        for shape in &output.shapes {
            collect_text(&shape.shape, &mut result.text);
        }
        assert!(output.platform_output.commands.is_empty());
        output.textures_delta.clear();
        result
    }

    fn click(pane: &mut BackupPane, target: &str, enabled: bool) -> Frame {
        let context = Context::default();
        let pos = frame(&context, pane, target, enabled, None)
            .bounds
            .expect("target control is absent")
            .center();
        let down = frame(&context, pane, target, enabled, Some((pos, true)));
        assert!(!down.export);
        frame(&context, pane, target, enabled, Some((pos, false)))
    }

    fn render(pane: &mut BackupPane) -> Frame {
        frame(&Context::default(), pane, "", true, None)
    }

    #[test]
    fn export_click_is_opt_in_and_busy_state_cannot_send_twice() {
        let mut pane = BackupPane::default();
        assert!(!render(&mut pane).export);
        assert!(!click(&mut pane, "export", false).export);
        assert!(click(&mut pane, "export", true).export);
        pane.submitted();
        assert!(!click(&mut pane, "export", true).export);
        assert!(
            render(&mut pane)
                .text
                .contains("Exporting temporary backup")
        );
        pane.finish(Err(format!("synthetic failure containing {FIRST}")));
        let failed = render(&mut pane);
        assert!(failed.text.contains("No new backup"));
        assert!(!failed.text.contains(FIRST));
        assert!(click(&mut pane, "export", true).export);
    }

    #[test]
    fn location_requires_an_explicit_click_and_hides_on_close_or_replacement() {
        let mut pane = BackupPane::default();
        // An unsolicited reply does not update the visible state.
        pane.finish(Ok(receipt(FIRST)));
        assert!(!render(&mut pane).text.contains("Temporary backup ready"));
        pane.submitted();
        pane.finish(Ok(receipt(FIRST)));
        let available = render(&mut pane);
        assert!(available.text.contains("245 bytes"));
        assert!(available.text.contains("Restore is unavailable"));
        assert!(!available.text.contains(FIRST));
        let revealed = click(&mut pane, "location", true);
        assert!(revealed.text.contains(FIRST));
        assert!(!revealed.export);
        pane.hide_location();
        assert!(!render(&mut pane).text.contains(FIRST));

        click(&mut pane, "location", true);
        let reexport = click(&mut pane, "export", true);
        assert!(reexport.export);
        assert!(!reexport.text.contains(FIRST));
        pane.submitted();
        pane.finish(Ok(receipt(SECOND)));
        let replaced = render(&mut pane);
        assert!(!replaced.text.contains(FIRST));
        assert!(!replaced.text.contains(SECOND));
    }
}
