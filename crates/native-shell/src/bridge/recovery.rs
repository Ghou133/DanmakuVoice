use super::{Bridge, Command, LakeAudition};
use crate::voices::recovery::{Action, Goal, Recovery};
use danmakuvoice::preview_presets::DefaultPresetEdit;
use eframe::egui;
use std::path::PathBuf;

impl Bridge {
    pub(crate) fn begin_recovery(&mut self, id: String, goal: Goal) {
        if self.pending || self.lake_cancel.is_some() {
            return;
        }
        let Some(view) = &self.view else { return };
        self.recovery = Recovery::new(
            &view.voices,
            id,
            goal,
            view.console.scope,
            self.room.as_ref().map(|room| room.session),
        );
        self.doubao_scan.retire();
        self.lake_result = None;
        self.error = None;
    }

    pub(crate) fn cancel_recovery(&mut self) {
        if self.recovery.take().is_some() {
            self.doubao_scan.retire();
            self.error = None;
        }
    }

    pub(crate) fn recover_picker(
        &mut self,
        ui: &mut egui::Ui,
        sample: Option<&str>,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) {
        let Some(view) = &self.view else { return };
        let Some(mut target) = self.recovery.take() else {
            return;
        };
        let revision = view.revision;
        let english = view.english;
        let session = self.room.as_ref().map(|room| room.session);
        if !target.valid(&view.voices, view.console.scope, session) {
            self.doubao_scan.retire();
            self.error = Some(
                if english {
                    "The voice or room changed. Choose again."
                } else {
                    "声音或房间已变化，请重新选择。"
                }
                .into(),
            );
            ui.ctx().request_repaint();
            return;
        }
        let intent = egui::ScrollArea::vertical()
            .id_salt(("recover-voice", &target.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                target.show(
                    ui,
                    &view.voices,
                    &mut self.doubao_scan,
                    self.pending,
                    self.error.as_deref(),
                    english,
                )
            })
            .inner;
        let Some(intent) = intent else {
            self.recovery = Some(target);
            return;
        };
        ui.ctx().request_repaint();
        self.error = None;
        match intent {
            Action::Back => {
                self.doubao_scan.retire();
                return;
            }
            Action::Finish => {
                self.doubao_scan.retire();
                match target.goal {
                    Goal::Select => self.select_default_preset(DefaultPresetEdit {
                        id: target.id,
                        revision,
                    }),
                    Goal::Preview => self.audition_lake_with_text(
                        LakeAudition::Preset(target.id),
                        revision,
                        sample,
                    ),
                    Goal::Wake => {}
                }
                return;
            }
            Action::Directory(kind) => self.choose_local_directory(revision, kind, choose),
            Action::Local(kind, action) => {
                target.begin();
                self.control_local_service(revision, kind, target.connection.clone(), action);
            }
            Action::Resume => {
                target.begin();
                self.resume_doubao(revision);
            }
            Action::Login(web) => {
                target.begin();
                let req =
                    self.doubao_scan
                        .start_for(revision, web, Some(target.connection.clone()));
                if self
                    .tx
                    .as_ref()
                    .is_none_or(|tx| tx.try_send(Command::DoubaoQr(req)).is_err())
                {
                    self.doubao_scan.retire();
                    self.error = Some(
                        if english {
                            "Could not open sign-in."
                        } else {
                            "无法开始登录"
                        }
                        .into(),
                    );
                }
            }
            Action::Verify(req) => {
                target.begin();
                let (cancel, rx) = tokio::sync::oneshot::channel();
                target.cancel = Some(cancel);
                self.queue_change(Command::Fish(revision, req, rx, super::FishHost::Picker));
            }
        }
        self.recovery = Some(target);
    }
}
