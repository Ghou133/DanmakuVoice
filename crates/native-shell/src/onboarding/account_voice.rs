//! Account setup borrows the authenticated catalog used by Add voice.
//! Visiting this step alone never starts sign-in, playback or reception.
use super::{Guide, OnboardingView, Step, back_button, card_heading};
use crate::settings_ui::{self, Ink};
use crate::voices::{Service, VoiceAction, VoicePanel};
use danmakuvoice::{preview_presets::DefaultPresetEdit, preview_sounds::LakeAudition};
use eframe::egui;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Choice {
    pub(super) reviewed: bool,
    choosing: Option<(u64, String)>,
    more: bool,
}

impl Guide {
    pub(crate) fn doubao_authorizing(ui: &mut egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        card_heading(ui, "voices", tr("连接豆包", "Connect to Doubao"));
        settings_ui::hint(
            ui,
            tr(
                "授权后再选择声音，不会自动进入直播间。",
                "Choose a voice after sign-in. You decide when to enter the room.",
            ),
        );
        ui.add_space(12.);
    }

    pub(crate) fn check_doubao(&mut self, voices: &VoicePanel) {
        if self.voice_choice.reviewed
            && let Some((id, _)) = &self.reviewed_preset
            && !voices.setup_doubao_voices().any(|(key, _)| key == id)
        {
            self.speech = false;
            self.page(Step::Doubao);
        }
    }

    pub(super) fn doubao_header(&mut self, ui: &mut egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        ui.horizontal(|ui| {
            if back_button(ui, tr("返回", "Back")) {
                self.page(Step::Voice);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let skip = egui::Button::new(tr("暂时只看弹幕", "View messages for now"))
                    .frame_when_inactive(false);
                if ui.add(skip).clicked() {
                    self.speech = false;
                    self.page(Step::Summary);
                }
            });
        });
    }

    fn review_voice(&mut self, v: &OnboardingView, id: &str) {
        self.page(Step::Summary);
        self.speech = true;
        self.reviewed_preset = Some((id.to_owned(), v.speech_enabled));
        self.voice_choice.reviewed = true;
    }

    pub(crate) fn choose_doubao(
        &mut self,
        ui: &mut egui::Ui,
        v: &OnboardingView,
        voices: &VoicePanel,
        english: bool,
        revision: u64,
        enabled: bool,
    ) -> Option<VoiceAction> {
        let tr = |zh, en| if english { en } else { zh };
        let chosen = |id: &str| {
            v.default_voice
                .as_ref()
                .is_some_and(|(current, _)| current == id)
        };
        let ink = Ink::new(ui);
        // A scan can supply a first default. Only an explicit choice advances
        // the guide. A change to the default must first reach the snapshot.
        if enabled
            && let Some((prior, id)) = self.voice_choice.choosing.take()
            && prior != revision
            && v.doubao
            && chosen(&id)
            && voices.setup_doubao_voices().any(|(key, _)| key == id)
        {
            self.review_voice(v, &id);
            ui.ctx().request_repaint();
            return None;
        }
        if !v.doubao || voices.setup_doubao_voices().next().is_none() {
            return voices.add(ui, english, enabled, revision, Service::Doubao);
        }
        let mut action = None;
        card_heading(ui, "voices", tr("选择豆包声音", "Choose a voice"));
        settings_ui::hint(
            ui,
            tr(
                "选中的声音将设为默认。试听不会更改选择。",
                "Your choice becomes the default. Previewing won’t change it.",
            ),
        );
        ui.add_space(5.);
        for (id, name) in voices.setup_doubao_voices() {
            ui.push_id(id, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal(|ui| {
                        let label = format!("{}{name}", tr("使用声音：", "Use voice: "));
                        let width = (ui.available_width() - 92.).max(72.);
                        let button =
                            egui::Button::new(egui::RichText::new(&label).color(if chosen(id) {
                                ink.on_accent
                            } else {
                                ink.text
                            }))
                            .truncate()
                            .corner_radius(16.);
                        let button = if chosen(id) {
                            button.fill(ink.accent)
                        } else {
                            button
                        };
                        if ui
                            .add_sized([width, 38.], button)
                            .on_hover_text(&label)
                            .clicked()
                        {
                            if chosen(id) {
                                self.review_voice(v, id);
                            } else {
                                self.voice_choice.choosing = Some((revision, id.to_owned()));
                                action = Some(VoiceAction::Default(DefaultPresetEdit {
                                    revision,
                                    id: id.to_owned(),
                                }));
                            }
                        }
                        if ui
                            .add_sized([78., 36.], egui::Button::new(tr("试听", "Preview")))
                            .clicked()
                        {
                            action =
                                Some(VoiceAction::Audition(LakeAudition::Preset(id.to_owned())));
                        }
                    });
                });
            });
        }
        ui.separator();
        settings_ui::disclosure(
            ui,
            &mut self.voice_choice.more,
            tr("添加其他声音", "Add another voice"),
            tr("搜索和试听", "Browse"),
            |ui| {
                if let Some(next) = voices.add(ui, english, enabled, revision, Service::Doubao) {
                    action = Some(next);
                }
            },
        );
        if matches!(action, Some(VoiceAction::AddCatalog(..))) {
            self.voice_choice.more = false;
        }
        action
    }
}
