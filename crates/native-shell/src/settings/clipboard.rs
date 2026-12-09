use eframe::egui;

pub(super) fn write(text: &str) -> Result<(), ()> {
    #[cfg(windows)]
    {
        clipboard_win::set_clipboard_string(text).map_err(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err(())
    }
}

pub(super) fn failed(english: bool) -> &'static str {
    if english {
        "Could not copy. Try again."
    } else {
        "复制失败，请重试。"
    }
}

#[derive(Default)]
pub struct Diagnostics {
    // The bridge admits only one operation until its reply is consumed.
    requested: bool,
    report: Option<Result<String, String>>,
    copied: Option<bool>,
}

impl Diagnostics {
    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn requested(&mut self) {
        self.close();
        self.requested = true;
    }

    pub fn receive(&mut self, report: Result<String, String>) {
        if std::mem::take(&mut self.requested) {
            self.report = Some(report);
        }
    }

    #[cfg(test)]
    pub fn report(&self) -> Option<&Result<String, String>> {
        self.report.as_ref()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        ready: bool,
        write: impl FnOnce(&str) -> Result<(), ()>,
    ) -> bool {
        let tr = |zh, en| if english { en } else { zh };
        if ui
            .add_enabled(
                ready,
                egui::Button::new(tr("查看诊断报告", "View diagnostics")),
            )
            .clicked()
        {
            return true;
        }
        match &self.report {
            Some(Ok(report)) => {
                egui::ScrollArea::vertical()
                    .id_salt("diagnostics-report")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        ui.monospace(report);
                    });
                if ui.button(tr("复制报告", "Copy report")).clicked() {
                    self.copied = Some(write(report).is_ok());
                }
                if let Some(success) = self.copied {
                    ui.label(if success {
                        tr("已复制报告。", "Report copied.")
                    } else {
                        failed(english)
                    });
                }
            }
            Some(Err(e)) => {
                ui.label(e);
            }
            None => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_copy_click_uses_current_text_and_keeps_failure_retryable() {
        let ctx = egui::Context::default();
        let mut page = Diagnostics::default();
        page.requested();
        page.close();
        page.receive(Ok("late report".into()));
        let mut writes = Vec::new();
        let mut frame = |page: &mut Diagnostics, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    page.show(ui, true, true, |s| {
                        writes.push(s.to_string());
                        if writes.len() == 1 { Err(()) } else { Ok(()) }
                    });
                },
            );
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let stale = frame(&mut page, vec![]);
        assert!(
            !stale
                .iter()
                .any(|(s, _)| s == "Copy report" || s == "late report")
        );
        page.requested();
        page.receive(Ok("临时诊断 · 合成内容".into()));
        for feedback in ["Could not copy. Try again.", "Report copied."] {
            let labels = frame(&mut page, vec![]);
            let pos = labels.iter().find(|(s, _)| s == "Copy report").unwrap().1;
            for pressed in [true, false] {
                frame(
                    &mut page,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            assert!(frame(&mut page, vec![]).iter().any(|(s, _)| s == feedback));
        }
        assert_eq!(writes, ["临时诊断 · 合成内容", "临时诊断 · 合成内容"]);
    }
}
