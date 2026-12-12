//! Exit is authorized only by the active request on the GUI thread. Workers
//! deliver save results, never an instruction to close a window.
use super::{App, Nav};
use eframe::egui::{self, ViewportCommand as V};
use std::time::{Duration, Instant};

impl App {
    pub(super) fn needs_exit_flush(&self) -> bool {
        self.bridge.as_ref().is_some_and(|b| b.pending)
            || self
                .bridge
                .as_ref()
                .and_then(|b| b.view.as_ref().map(|v| (b, v)))
                .is_some_and(|(b, v)| {
                    b.overlay_pane.has_draft(v) || self.obs_pane.has_draft(&v.obs_settings)
                })
            || self.readings.is_some()
            || self.voice_editor.unsaved()
            || self.voice_editor.saving()
            || self.voice_editor.save_failed()
            || self.aliases.has_drafts()
    }

    fn finish_exit(&mut self, ctx: &egui::Context) {
        self.leave = Default::default();
        self.exit_authorized = true;
        ctx.send_viewport_cmd(V::Close);
    }

    fn review_exit(&mut self, ctx: &egui::Context) {
        self.leave.review = true;
        restore_for_exit(ctx);
        ctx.request_repaint();
    }

    pub(super) fn drive_exit(&mut self, ctx: &egui::Context) {
        if self.leave.dest != Some(Nav::Exit) || self.leave.review {
            return;
        }
        let Some(b) = &mut self.bridge else {
            self.finish_exit(ctx);
            return;
        };
        let receipt_failed = b.pending && b.receive_for_exit();
        if b.pending {
            if self.leave.timed_out(Instant::now()) && !self.leave.wait_shown {
                self.leave.wait_shown = true;
                restore_for_exit(ctx);
            }
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }

        if let Some(result) = b.preset_reply.take() {
            let id = self
                .editing_preset
                .as_deref()
                .unwrap_or(danmakuvoice::preview_presets::DEMO_PRESET_ID);
            let after = b
                .view
                .as_ref()
                .and_then(|v| v.voices.fields(id).map(|fields| (fields, v.revision)));
            self.voice_editor.settle(result, after);
        }
        if let Some(result) = b.alias_reply.take()
            && let Some(v) = &b.view
        {
            self.aliases.settle(result, v.revision);
        }
        if !receipt_failed
            && let Some(id) = &self.editing_preset
            && let Some(edit) = b
                .view
                .as_ref()
                .and_then(|v| self.voice_editor.flush(v.revision))
        {
            if b.edit_saved_preset(id, edit.clone()) {
                self.voice_editor.submitted(edit);
                ctx.request_repaint();
                return;
            }
            self.voice_editor.failed_queue();
        }
        if receipt_failed || self.voice_editor.save_failed() || self.voice_editor.unsaved() {
            if let (Some(p), Some(v)) = (&mut self.readings, &b.view) {
                p.confirm_leave(&v.readings);
            }
            self.review_exit(ctx);
            return;
        }
        if let Some(v) = &b.view {
            if b.overlay_pane.has_draft(v) || self.obs_pane.has_draft(&v.obs_settings) {
                self.review_exit(ctx);
                return;
            }
            if self.aliases.has_drafts() {
                if let Some(edit) = self.aliases.flush(ctx, v) {
                    let revision = v.revision;
                    if b.edit_viewer_alias(edit) {
                        ctx.request_repaint();
                        return;
                    }
                    self.aliases.settle(Err("保存请求未送达".into()), revision);
                }
                if !self.aliases.has_drafts() {
                    ctx.request_repaint();
                    return;
                }
                self.review_exit(ctx);
                return;
            }
            if let Some(page) = &mut self.readings {
                if self.leave.sent {
                    if !page.confirm_leave(&v.readings) {
                        self.review_exit(ctx);
                        return;
                    }
                } else {
                    match page.leave(&v.readings) {
                        crate::readings::Leave::Save(edit) => {
                            self.leave.sent = true;
                            b.edit_reading(edit);
                            ctx.request_repaint();
                            return;
                        }
                        crate::readings::Leave::Stay => {
                            page.confirm_leave(&v.readings);
                            self.review_exit(ctx);
                            return;
                        }
                        crate::readings::Leave::Close => {}
                    }
                }
            }
        }
        self.finish_exit(ctx);
    }

    pub(super) fn exit_controls(&mut self, ui: &mut egui::Ui) {
        let en = self
            .bridge
            .as_ref()
            .and_then(|b| b.view.as_ref())
            .is_some_and(|v| v.english);
        let tr = |zh, en_text| if en { en_text } else { zh };
        ui.heading(tr("退出", "Exit"));
        if self.leave.review {
            ui.label(tr(
                "保存未确认。可以返回编辑器重试，或放弃草稿后退出。",
                "Save not confirmed. Return to the editor to retry, or discard the draft and exit.",
            ));
        } else if self.leave.timed_out(Instant::now()) {
            ui.label(tr(
                "仍在等待保存回执…",
                "Still waiting for the save receipt…",
            ));
        } else {
            ui.label(tr("正在保存…", "Saving…"));
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let cancel = ui.button(tr("取消退出", "Cancel exit"));
            if std::mem::take(&mut self.leave.focus_cancel) {
                cancel.request_focus();
            }
            if cancel.clicked()
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                if let Some(page) = &mut self.readings {
                    page.focus_draft();
                }
                self.leave = Default::default();
                ui.ctx().request_repaint();
            } else if self.leave.review && ui.button(tr("放弃并退出", "Discard and exit")).clicked()
            {
                self.finish_exit(ui.ctx());
            }
        });
    }
}

pub(super) fn restore_for_exit(ctx: &egui::Context) {
    ctx.send_viewport_cmd(V::Visible(true));
    ctx.send_viewport_cmd(V::Minimized(false));
    ctx.send_viewport_cmd(V::Focus);
}
