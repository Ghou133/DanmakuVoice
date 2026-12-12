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
        if let Some(result) = self.report.take() {
            self.copied = Some(result.as_deref().is_ok_and(|text| write(text).is_ok()));
        }
        let ink = crate::settings_ui::Ink::new(ui);
        let clicked = ui
            .horizontal(|ui| {
                crate::settings_ui::section(
                    ui,
                    crate::settings_ui::Glyph::Health,
                    tr("故障排查", "Troubleshooting"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled(
                        ready && !self.requested,
                        egui::Button::new(
                            egui::RichText::new(tr("复制诊断信息", "Copy diagnostics"))
                                .size(13.)
                                .color(ink.accent),
                        )
                        .min_size(egui::vec2(104., 32.))
                        .corner_radius(16),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                })
                .inner
            })
            .inner;
        let (status, color) = if self.requested {
            (
                tr("正在准备诊断信息…", "Preparing diagnostics…"),
                ink.secondary,
            )
        } else if let Some(success) = self.copied {
            if success {
                (tr("诊断信息已复制。", "Diagnostics copied."), ink.live)
            } else {
                (failed(english), ink.rose)
            }
        } else {
            (
                tr(
                    "不含登录凭据和弹幕内容。",
                    "No credentials or chat messages.",
                ),
                ink.secondary,
            )
        };
        ui.label(egui::RichText::new(status).size(12.5).color(color));
        clicked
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
                    if page.show(ui, true, true, |s| {
                        writes.push(s.to_string());
                        if writes.len() == 1 { Err(()) } else { Ok(()) }
                    }) {
                        page.requested();
                    }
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
        assert!(!stale.iter().any(|(s, _)| s == "late report"));
        for feedback in ["Could not copy. Try again.", "Diagnostics copied."] {
            let labels = frame(&mut page, vec![]);
            let pos = labels
                .iter()
                .find(|(s, _)| s == "Copy diagnostics")
                .unwrap()
                .1;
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
            assert!(page.requested);
            page.receive(Ok("临时诊断 · 合成内容".into()));
            assert!(frame(&mut page, vec![]).iter().any(|(s, _)| s == feedback));
        }
        assert_eq!(writes, ["临时诊断 · 合成内容", "临时诊断 · 合成内容"]);
    }
}
