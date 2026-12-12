use super::*;
use crate::native_login_trial_host::{NativeLoginTrialHost, Phase};
use egui::{Context, Event, Pos2, RawInput, Rect, vec2};
use serde_json::json;

struct Account {
    view: OnboardingView,
    panel: VoicePanel,
    revision: u64,
}

impl Account {
    fn new(connected: bool, saved: bool, default: Option<&str>, revision: u64) -> Self {
        let mut data = json!({
            "network_disabled":true, "native_doubao_sign_in":true, "onboarding_done":false,
            "account":{"user_id":11}, "setup":{"mode":"account","uid":11,"room_id":77},
            "rules":{"default_preset_id":default},
            "connections":[{"id":"c","name":"Test","has_credential":connected,
                "settings":{"provider":"doubao","timeout_secs":15}}],
            "presets":[], "doubao_voices":[{"id":"v1","name":"Rain"}]
        });
        if saved {
            data["presets"] = json!([
                {"id":"a","provider":"doubao","name":"Rain","voice_id":"v1","connection_id":"c"},
                {"id":"b","provider":"doubao","name":"Snow","voice_id":"v2","connection_id":"c"}
            ]);
        }
        let panel = VoicePanel::read(&data).unwrap();
        let view = OnboardingView::read(&data, panel.current_name()).unwrap();
        Self {
            view,
            panel,
            revision,
        }
    }

    // Locate the painted control and click its actual text. Never construct a
    // bridge: this test stops at the explicit intent, before any I/O.
    fn press(&self, guide: &mut Guide, english: bool, label: &str) -> Option<VoiceAction> {
        let ctx = Context::default();
        let (host, _worker) = NativeLoginTrialHost::saved();
        let mut position = Pos2::ZERO;
        let mut action = None;
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(316., 490.));
        for pressed in [None, Some(true), Some(false)] {
            let events = pressed.map_or_else(Vec::new, |pressed| {
                vec![
                    Event::PointerMoved(position),
                    Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            });
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::drawer::style(ui, !english);
                    settings_ui::apply(ui);
                    guide.check_doubao(&self.panel);
                    let before = guide.step();
                    super::super::step_rail(ui, before, english);
                    let entry = guide.show_account(ui, &self.view, english, &host, self.revision);
                    assert!(entry.is_none(), "voice setup must not enter the room");
                    if before == Step::Doubao
                        && guide.step() == before
                        && let Some(next) = guide.choose_doubao(
                            ui,
                            &self.view,
                            &self.panel,
                            english,
                            self.revision,
                            true,
                        )
                    {
                        assert_eq!(pressed, Some(false));
                        assert!(action.replace(next).is_none());
                    }
                },
            );
            output.textures_delta.clear();
            if pressed.is_none() {
                position = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            let center = t.pos + t.galley.size() * 0.5;
                            assert!(bounds.intersect(s.clip_rect).contains(center), "{label}");
                            Some(center)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"));
            }
        }
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        action
    }
}

#[test]
fn ordinary_doubao_requires_explicit_scan_or_web_and_keeps_the_silent_choice() {
    for english in [false, true] {
        let tr = |zh, en| if english { en } else { zh };
        let account = Account::new(false, false, None, 9);
        let mut guide = Guide::resume(&account.view);
        assert!(
            account
                .press(
                    &mut guide,
                    english,
                    tr("用豆包播报", "Read aloud with Doubao")
                )
                .is_none()
        );
        assert_eq!(guide.step(), Step::Doubao);
        assert!(matches!(
            account.press(&mut guide, english, tr("豆包扫码登录", "Sign in to Doubao")),
            Some(VoiceAction::BeginDoubao(9))
        ));
        assert!(matches!(
            account.press(
                &mut guide,
                english,
                tr("官方网页登录", "Official web sign-in")
            ),
            Some(VoiceAction::WebDoubao(9))
        ));
        assert_eq!(guide.step(), Step::Doubao);
        assert!(
            account
                .press(
                    &mut guide,
                    english,
                    tr("暂时只看弹幕", "View messages for now")
                )
                .is_none()
        );
        assert_eq!(guide.step(), Step::Summary);
        assert!(!guide.speech && guide.reviewed_preset.is_none());
    }
}

#[test]
fn ordinary_doubao_catalog_addition_and_stale_room_do_not_start_reception() {
    let catalog = Account::new(true, false, None, 8);
    let mut guide = Guide::resume(&catalog.view);
    assert!(catalog.press(&mut guide, false, "用豆包播报").is_none());
    assert!(matches!(catalog.press(&mut guide, false, "试听 · Rain"),
        Some(VoiceAction::Audition(LakeAudition::Catalog {connection, voice}))
        if connection == "c" && voice == "v1"));
    assert!(matches!(catalog.press(&mut guide, false, "添加"),
        Some(VoiceAction::AddCatalog(8, connection, voice))
        if connection == "c" && voice == "v1"));
    assert_eq!(guide.step(), Step::Doubao);
    let mut current = Account::new(true, true, Some("a"), 9);
    assert!(current.press(&mut guide, false, "使用声音：Rain").is_none());
    assert_eq!(guide.step(), Step::Summary);
    current.view.room = Some(78);
    guide.guard_room(&current.view);
    assert_eq!(guide.step(), Step::Room);
    assert!(!guide.speech && guide.reviewed_preset.is_none());
}

#[test]
fn ordinary_doubao_waits_for_the_selected_default_and_rechecks_authorization() {
    let saved = Account::new(true, true, None, 10);
    let mut guide = Guide::resume(&saved.view);
    assert!(
        saved
            .press(&mut guide, true, "Read aloud with Doubao")
            .is_none()
    );
    assert!(
        matches!(saved.press(&mut guide, true, "Preview"), Some(VoiceAction::Audition(LakeAudition::Preset(id))) if id == "a")
    );
    assert!(
        matches!(saved.press(&mut guide, true, "Use voice: Snow"), Some(VoiceAction::Default(edit)) if edit.revision == 10 && edit.id == "b")
    );
    assert_eq!(guide.step(), Step::Doubao);
    let current = Account::new(true, true, Some("b"), 11);
    let ctx = Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        assert!(
            guide
                .choose_doubao(ui, &saved.view, &saved.panel, true, 10, false)
                .is_none()
        );
        assert_eq!(guide.step(), Step::Doubao);
        assert!(
            guide
                .choose_doubao(ui, &current.view, &current.panel, true, 11, true)
                .is_none()
        );
    });
    out.textures_delta.clear();
    assert_eq!(guide.step(), Step::Summary);
    assert!(guide.speech);
    assert_eq!(guide.reviewed_preset, Some(("b".to_owned(), false)));
    assert!(current.press(&mut guide, true, "Back").is_none());
    assert_eq!(guide.step(), Step::Doubao);
    assert!(current.press(&mut guide, true, "Use voice: Snow").is_none());
    assert_eq!(guide.step(), Step::Summary);
    guide.check_doubao(&Account::new(false, true, Some("b"), 12).panel);
    assert!(!guide.speech && guide.reviewed_preset.is_none());
    assert_eq!(guide.step(), Step::Doubao);
}
