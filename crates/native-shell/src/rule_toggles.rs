//! Typed, revision-bound controls for the isolated preview only.
use danmakuvoice::preview_rule_toggles::{RuleToggle, RuleToggleEdit};
use eframe::egui::{Response, Ui};

#[derive(Clone, Debug, Default)]
pub struct RuleToggles([bool; 5]);

impl RuleToggles {
    pub fn read(snapshot: &serde_json::Value) -> Result<Self, String> {
        let mut flags = Self::default();
        for (i, toggle) in RuleToggle::ALL.into_iter().enumerate() {
            flags.0[i] = snapshot["rules"]["events"][toggle.key()]
                .as_bool()
                .ok_or("播报规则未就绪")?;
        }
        Ok(flags)
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
    ) -> Option<RuleToggleEdit> {
        self.draw(ui, revision, english, enabled, |_, _| {})
    }

    fn draw(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        mut witness: impl FnMut(RuleToggle, &Response),
    ) -> Option<RuleToggleEdit> {
        let tr = |zh, en| if english { en } else { zh };
        let mut edit = None;
        ui.heading(tr("播报事件", "Announcement events"));
        ui.label(tr(
            "仅修改本次离线预览；不会连接直播或发出声音。",
            "Changes only this offline preview. It will not connect to a stream or play audio.",
        ));
        ui.weak(tr(
            "免费礼物须同时开启礼物播报。",
            "Free gifts also require gift announcements to be enabled.",
        ));
        ui.add_enabled_ui(enabled, |ui| {
            for (i, toggle) in RuleToggle::ALL.into_iter().enumerate() {
                let label = match toggle {
                    RuleToggle::Gift => tr("礼物", "Gifts"),
                    RuleToggle::FreeGift => tr("免费礼物", "Free gifts"),
                    RuleToggle::SuperChat => tr("醒目留言", "Super Chat"),
                    RuleToggle::Guard => tr("上舰", "Membership"),
                    RuleToggle::Entry => tr("进入直播间", "Room entries"),
                };
                let mut value = self.0[i];
                let response = ui.checkbox(&mut value, label);
                witness(toggle, &response);
                if enabled && edit.is_none() && response.changed() {
                    edit = Some(RuleToggleEdit {
                        revision,
                        toggle,
                        enabled: value,
                    });
                }
            }
        });
        edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::OfflinePreview;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    fn click(flags: &RuleToggles, revision: u64, enabled: bool) -> Option<RuleToggleEdit> {
        let ctx = Context::default();
        let mut point = pos2(0., 0.);
        let mut output = None;
        for frame in 0..3 {
            let events = if frame == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(point),
                    Event::PointerButton {
                        pos: point,
                        button: PointerButton::Primary,
                        pressed: frame == 1,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let mut frame_output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(450., 420.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = flags.draw(ui, revision, true, enabled, |toggle, r| {
                        if frame == 0 && toggle == RuleToggle::Entry {
                            point = r.rect.center();
                        }
                    });
                    if response.is_some() {
                        assert!(output.is_none(), "one click must issue only one edit");
                        output = response;
                    }
                },
            );
            frame_output.textures_delta.clear();
        }
        output
    }

    #[tokio::test]
    async fn entry_widget_writes_only_one_authoritative_rule_and_busy_blocks_it() {
        let controller = OfflinePreview::open().unwrap();
        let before = controller.snapshot_since(None).unwrap();
        let revision = before["config_revision"].as_u64().unwrap();
        let flags = RuleToggles::read(&before).unwrap();
        assert!(click(&flags, revision, false).is_none());
        let edit = click(&flags, revision, true).unwrap();
        assert_eq!(edit.toggle, RuleToggle::Entry);
        assert_eq!(edit.revision, revision);
        assert!(edit.enabled);
        let after = controller.edit_rule_toggle(edit).await.unwrap();
        let mut expected = before["rules"].clone();
        expected["events"]["entry_on"] = true.into();
        assert_eq!(after["rules"], expected);
        assert_eq!(after["network_disabled"], true);
    }
}
