//! Native event switches, thresholds and announcement templates reuse the rules save path. Callers
//! can neither supply a full rule set nor select a profile or device.
use super::OfflinePreview;
pub mod gift_group;
pub mod sample;
pub use danmakuvoice_engine::rules::{
    MAX_TEMPLATE_BYTES, RuleError as TemplateError, validate_template,
};
pub use gift_group::{GiftGroupEdit, GiftMergeSettings, RulePanelAction};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleToggle {
    Danmaku,
    Gift,
    FreeGift,
    SuperChat,
    Guard,
    Entry,
}

impl RuleToggle {
    pub const ALL: [Self; 6] = [
        Self::Danmaku,
        Self::Gift,
        Self::FreeGift,
        Self::SuperChat,
        Self::Guard,
        Self::Entry,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Danmaku => "danmaku_on",
            Self::Gift => "gift_on",
            Self::FreeGift => "free_gift_on",
            Self::SuperChat => "super_chat_on",
            Self::Guard => "guard_on",
            Self::Entry => "entry_on",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuleToggleEdit {
    pub revision: u64,
    pub toggle: RuleToggle,
    pub enabled: bool,
}

/// A single native frame can blur a threshold editor while toggling an event.
/// Commit both under one revision; neither command may overwrite the other.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RulePanelEdit {
    pub revision: u64,
    pub toggle: Option<(RuleToggle, bool)>,
    pub gift_minimum: Option<f64>,
    pub super_chat_minimum: Option<f64>,
    pub danmaku_template: Option<String>,
    pub gift_template: Option<String>,
    pub super_chat_template: Option<String>,
    pub guard_template: Option<String>,
    pub entry_template: Option<String>,
}

/// Native-editable templates are an explicit allowlist, never a free-form JSON path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleTemplate {
    #[default]
    Chat,
    Gift,
    SuperChat,
    Guard,
    Entry,
}
impl RuleTemplate {
    pub const ALL: [Self; 5] = [
        Self::Chat,
        Self::Gift,
        Self::SuperChat,
        Self::Guard,
        Self::Entry,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Chat => "danmaku",
            Self::Gift => "gift",
            Self::SuperChat => "super_chat",
            Self::Guard => "guard",
            Self::Entry => "entry",
        }
    }

    pub fn default_text(self) -> String {
        let defaults = danmakuvoice_engine::rules::EventTemplates::default();
        match self {
            Self::Chat => defaults.danmaku,
            Self::Gift => defaults.gift,
            Self::SuperChat => defaults.super_chat,
            Self::Guard => defaults.guard,
            Self::Entry => defaults.entry,
        }
    }
}

impl RulePanelEdit {
    pub fn template_mut(&mut self, kind: RuleTemplate) -> &mut Option<String> {
        match kind {
            RuleTemplate::Chat => &mut self.danmaku_template,
            RuleTemplate::Gift => &mut self.gift_template,
            RuleTemplate::SuperChat => &mut self.super_chat_template,
            RuleTemplate::Guard => &mut self.guard_template,
            RuleTemplate::Entry => &mut self.entry_template,
        }
    }
}

/// Validate drafts with the live grammar, without opening a service or device.
pub fn check_rule_template(text: &str) -> Result<(), String> {
    validate_template(text).map_err(|e| e.to_string())
}

// Compatibility entry points for clients of the original chat-only preview.
pub fn default_danmaku_template() -> String {
    RuleTemplate::Chat.default_text()
}
pub use check_rule_template as check_danmaku_template;

impl OfflinePreview {
    /// Save exactly one switch, at the same configuration revision shown to the
    /// caller. Preserve legacy validation, storage and compatibility handling.
    pub async fn edit_rule_toggle(&self, edit: RuleToggleEdit) -> Result<Value, String> {
        self.edit_event_rules(RulePanelEdit {
            revision: edit.revision,
            toggle: Some((edit.toggle, edit.enabled)),
            ..Default::default()
        })
        .await
    }

    /// Whitelisted fields only. All proposed values must validate before
    /// dispatch, so malformed amounts cannot partially commit a switch.
    pub async fn edit_event_rules(&self, edit: RulePanelEdit) -> Result<Value, String> {
        self.save_event_edit(edit, false).await
    }

    async fn save_event_edit(
        &self,
        mut edit: RulePanelEdit,
        advanced_drawer: bool,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let mut snapshot = self.app.snapshot()?;
        if snapshot["network_disabled"].as_bool() != Some(true) {
            return Err("修改预览播报规则需要隔离离线档案".into());
        }
        if snapshot["config_revision"].as_u64() != Some(edit.revision) {
            return Err("播报规则已更新，请核对当前设置后重试".into());
        }
        let mut changed = false;
        let events = &mut snapshot["rules"]["events"];
        if let Some((toggle, enabled)) = edit.toggle {
            let key = toggle.key();
            let current = events[key].as_bool().ok_or("播报开关未就绪")?;
            if current != enabled {
                events[key] = Value::Bool(enabled);
                changed = true;
            }
        }
        for (key, amount) in [
            ("gift_threshold_yuan", edit.gift_minimum),
            ("super_chat_threshold_yuan", edit.super_chat_minimum),
        ] {
            if let Some(amount) = amount {
                if !amount.is_finite() || amount < 0.0 {
                    return Err("播报最低金额必须为有限的非负数".into());
                }
                if events[key].as_f64().ok_or("播报金额未就绪")? != amount {
                    events[key] = json!(amount);
                    changed = true;
                }
            }
        }
        for kind in RuleTemplate::ALL {
            let Some(text) = edit.template_mut(kind).take() else {
                continue;
            };
            let target = &mut snapshot["rules"]["templates"][kind.key()];
            if text != target.as_str().ok_or("播报模板未就绪")? {
                // Invalid drafts must not update the database or the dispatch diagnostic stream.
                check_rule_template(&text)?;
                *target = Value::String(text);
                changed = true;
            }
        }
        if !changed {
            return Ok(snapshot);
        }
        // The Lake drawer has six switches. Its event/template autosave normalizes
        // this legacy field; older single-field API clients preserve its stored value.
        if advanced_drawer {
            snapshot["rules"]["events"]["filter_bilibili_emoticons"] = Value::Bool(true);
        }
        let events = serde_json::from_value(snapshot["rules"]["events"].take())
            .map_err(|_| "消息筛选设置不可用")?;
        let templates = serde_json::from_value(snapshot["rules"]["templates"].take())
            .map_err(|_| "播报文案不可用")?;
        self.commit_native_rule_edit(edit.revision, |store| {
            let mut rules = store.load_rules().map_err(|e| e.to_string())?;
            rules.events = events;
            rules.templates = templates;
            store.save_rules(&rules).map_err(|e| e.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{future::poll_fn, task::Poll};

    fn revision(snapshot: &Value) -> u64 {
        snapshot["config_revision"].as_u64().unwrap()
    }

    fn edit(snapshot: &Value, toggle: RuleToggle, enabled: bool) -> RuleToggleEdit {
        RuleToggleEdit {
            revision: revision(snapshot),
            toggle,
            enabled,
        }
    }

    #[tokio::test]
    async fn advanced_drawer_normalizes_legacy_emoticon_flag_on_message_and_template_saves() {
        let profile = OfflinePreview::open().unwrap();
        for template in [false, true] {
            let mut rules = profile.snapshot_since(None).unwrap()["rules"].clone();
            rules["events"]["filter_bilibili_emoticons"] = json!(false);
            let before = profile
                .app
                .dispatch("rules.save", json!({"rules":rules}))
                .await
                .unwrap();
            let mut edit = RulePanelEdit {
                revision: revision(&before),
                ..Default::default()
            };
            if template {
                edit.entry_template = Some("hi {user_name}".into());
            } else {
                edit.toggle = Some((RuleToggle::Entry, true));
            }
            profile
                .edit_rule_panel(RulePanelAction::Events(edit))
                .await
                .unwrap();
            assert_eq!(
                persisted_rules(&profile)["events"]["filter_bilibili_emoticons"],
                true
            );
        }
    }

    fn persisted_rules(preview: &OfflinePreview) -> Value {
        // Bypass the UI snapshot cache: v4 export reads DataStore's current
        // rules from the isolated SQLite settings row.
        let bytes = preview.app.configuration_export_bytes().unwrap();
        let mut export: Value = serde_json::from_slice(&bytes).unwrap();
        export["rules"].take()
    }

    #[tokio::test]
    async fn all_six_toggles_preserve_the_rest_of_legacy_rules_and_write_sqlite() {
        let preview = OfflinePreview::open().unwrap();
        let untouched = OfflinePreview::open().unwrap();
        let other = untouched.snapshot_since(None).unwrap();
        let mut rules = preview.snapshot_since(None).unwrap()["rules"].clone();
        rules["events"]["gift_threshold_yuan"] = json!(8.25);
        rules["events"]["super_chat_threshold_yuan"] = json!(47.5);
        rules["events"]["filter_bilibili_emoticons"] = json!(false);
        rules["events"]["danmaku_on"] = json!(false);
        rules["templates"]["entry"] = json!("离线欢迎{user_name}");
        rules["message_words"] = json!([{ "from": "fixture-only", "to": "测试读法" }]);
        let mut previous = preview
            .app
            .dispatch("rules.save", json!({ "rules": rules }))
            .await
            .unwrap();

        let mut expected = previous["rules"].clone();
        for toggle in RuleToggle::ALL {
            let key = toggle.key();
            let enabled = !expected["events"][key].as_bool().unwrap();
            let result = preview
                .edit_rule_toggle(edit(&previous, toggle, enabled))
                .await
                .unwrap();
            expected["events"][key] = json!(enabled);
            assert_eq!(result["rules"], expected, "{key}");
            assert_eq!(persisted_rules(&preview), expected, "{key}");
            assert_ne!(revision(&result), revision(&previous), "{key}");
            assert_eq!(result["preferences"], previous["preferences"]);
            assert_eq!(result["account"], previous["account"]);
            assert_eq!(result["network_disabled"], true);
            assert_eq!(result["live"]["running"], false);
            previous = result;
        }

        assert_eq!(persisted_rules(&untouched), other["rules"]);
        assert_eq!(untouched.snapshot_since(None).unwrap(), other);
    }

    #[tokio::test]
    async fn thresholds_and_event_switch_commit_atomically_without_resetting_hidden_rules() {
        let preview = OfflinePreview::open().unwrap();
        let untouched = OfflinePreview::open().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        let other = persisted_rules(&untouched);
        let mut seed = initial["rules"].clone();
        seed["events"]["super_chat_threshold_yuan"] = json!(37.25);
        seed["message_words"] = json!([{"from": "old", "to": "word"}]);
        let before = preview
            .app
            .dispatch("rules.save", json!({"rules":seed}))
            .await
            .unwrap();
        let change = RulePanelEdit {
            revision: revision(&before),
            toggle: Some((RuleToggle::Danmaku, false)),
            gift_minimum: Some(12.3),
            ..Default::default()
        };
        let after = preview.edit_event_rules(change.clone()).await.unwrap();
        let mut expected = before["rules"].clone();
        expected["events"]["danmaku_on"] = json!(false);
        expected["events"]["gift_threshold_yuan"] = json!(12.3);
        assert_eq!(after["rules"], expected);
        assert_eq!(persisted_rules(&preview), expected);
        assert_eq!(persisted_rules(&untouched), other);
        assert_eq!(after["preferences"], before["preferences"]);
        assert_eq!(after["live"]["running"], false);
        assert!(
            preview.edit_event_rules(change.clone()).await.is_err(),
            "stale threshold command must fail"
        );
        assert_eq!(
            preview
                .edit_event_rules(RulePanelEdit {
                    revision: revision(&after),
                    ..change
                })
                .await
                .unwrap(),
            after,
            "identical edit must not increase the revision"
        );
        let zero = preview
            .edit_event_rules(RulePanelEdit {
                revision: revision(&after),
                super_chat_minimum: Some(0.0),
                ..Default::default()
            })
            .await
            .unwrap();
        expected["events"]["super_chat_threshold_yuan"] = json!(0.0);
        assert_eq!(zero["rules"], expected);
        assert_eq!(persisted_rules(&preview), expected);
    }

    #[tokio::test]
    async fn template_updates_only_chat_text_and_invalid_templates_leave_sqlite_untouched() {
        let preview = OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let text = "欢迎 {user_name}：\n{message}，{{原样}}";
        let edit = |revision, template: &str| RulePanelEdit {
            revision,
            danmaku_template: Some(template.to_owned()),
            ..Default::default()
        };
        let after = preview
            .edit_event_rules(edit(revision(&before), text))
            .await
            .unwrap();
        let mut expected = before["rules"].clone();
        expected["templates"]["danmaku"] = json!(text);
        assert_eq!(persisted_rules(&preview), expected);
        assert_eq!(after["rules"], expected);
        // Prove the persisted rule is interpreted by the same offline engine, not just echoed by the form.
        let stored: danmakuvoice_engine::rules::RuleSet =
            serde_json::from_value(persisted_rules(&preview)).unwrap();
        let event = danmakuvoice_engine::model::LiveEvent::danmaku(1, None, "小青", "你好");
        assert_eq!(
            stored.preview(&event, &[], &[]).unwrap().final_text,
            "欢迎 小青：\n你好，{原样}"
        );
        assert_eq!(after["network_disabled"], true);
        assert_eq!(after["live"]["running"], false);
        assert!(
            preview
                .edit_event_rules(edit(revision(&before), "旧草稿"))
                .await
                .is_err()
        );
        for invalid in [
            "{unsupported}".to_string(),
            "{missing".to_string(),
            "x}".to_string(),
            "字".repeat(2731),
        ] {
            let mut change = edit(revision(&after), &invalid);
            change.gift_minimum = Some(99.0);
            assert!(preview.edit_event_rules(change).await.is_err());
            assert_eq!(preview.snapshot_since(None).unwrap(), after);
            assert_eq!(persisted_rules(&preview), expected);
        }
        // The existing renderer permits empty text; adding a stricter UI rule would change behavior.
        let silent = preview
            .edit_event_rules(edit(revision(&after), ""))
            .await
            .unwrap();
        assert_eq!(silent["rules"]["templates"]["danmaku"], "");
        let restored = preview
            .edit_event_rules(edit(revision(&silent), &RuleTemplate::Chat.default_text()))
            .await
            .unwrap();
        assert_eq!(restored["rules"], before["rules"]);
    }
    #[tokio::test]
    async fn gift_template_uses_its_own_fields_and_rolls_back_invalid_combined_changes() {
        use danmakuvoice_engine::{
            model::{EventKind, LiveEvent},
            rules::RuleSet,
        };
        let preview = OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let text = "{user_name}：{gift_name}×{gift_num}，共{price}元";
        let after = preview
            .edit_event_rules(RulePanelEdit {
                revision: revision(&before),
                gift_template: Some(text.into()),
                gift_minimum: Some(2.5),
                ..Default::default()
            })
            .await
            .unwrap();
        let mut expected = before["rules"].clone();
        expected["events"]["gift_threshold_yuan"] = json!(2.5);
        expected["templates"]["gift"] = json!(text);
        assert_eq!(persisted_rules(&preview), expected);
        assert_eq!(after["rules"], expected);
        let stored: RuleSet = serde_json::from_value(persisted_rules(&preview)).unwrap();
        let mut gift = LiveEvent::danmaku(1, None, "小青", "");
        gift.kind = EventKind::Gift;
        gift.gift_name = "小花".into();
        gift.quantity = 3;
        gift.price_yuan = 2.5;
        gift.coin_type = Some("gold".into());
        assert_eq!(
            stored.preview(&gift, &[], &[]).unwrap().final_text,
            "小青：小花×3，共2.5元"
        );
        assert!(
            preview
                .edit_event_rules(RulePanelEdit {
                    revision: revision(&after),
                    gift_template: Some("{not_a_token}".into()),
                    danmaku_template: Some("chat only".into()),
                    gift_minimum: Some(40.0),
                    ..Default::default()
                })
                .await
                .is_err()
        );
        assert_eq!(preview.snapshot_since(None).unwrap(), after);
        assert_eq!(persisted_rules(&preview), expected);
    }

    #[tokio::test]
    async fn remaining_legacy_templates_use_the_correct_event_and_reject_stale_edits() {
        use danmakuvoice_engine::{
            model::{EventKind, LiveEvent},
            rules::RuleSet,
        };
        let preview = OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let mut snapshot = before.clone();
        let mut expected = before["rules"].clone();
        for (kind, key, event_kind, text, spoken) in [
            (
                RuleTemplate::SuperChat,
                "super_chat",
                EventKind::SuperChat,
                "{user_name}花{price}元说：{message}",
                "小青花48元说：晚上好",
            ),
            (
                RuleTemplate::Guard,
                "guard",
                EventKind::Guard,
                "{user_name}成为{guard_name}",
                "小青成为提督",
            ),
            (
                RuleTemplate::Entry,
                "entry",
                EventKind::Entry,
                "欢迎{{{user_name}}}",
                "欢迎{小青}",
            ),
        ] {
            let old_revision = revision(&snapshot);
            let mut edit = RulePanelEdit {
                revision: old_revision,
                ..Default::default()
            };
            // Enabling entries remains separate from touching the entry template.
            if kind == RuleTemplate::Entry {
                edit.toggle = Some((RuleToggle::Entry, true));
                expected["events"]["entry_on"] = true.into();
            }
            *edit.template_mut(kind) = Some(text.into());
            snapshot = preview.edit_event_rules(edit.clone()).await.unwrap();
            expected["templates"][key] = text.into();
            assert_eq!(snapshot["rules"], expected);
            assert_eq!(persisted_rules(&preview), expected);
            let mut event = LiveEvent::danmaku(1, None, "小青", "晚上好");
            event.kind = event_kind;
            event.price_yuan = 48.0;
            event.guard_name = "提督".into();
            let rules: RuleSet = serde_json::from_value(persisted_rules(&preview)).unwrap();
            assert_eq!(rules.preview(&event, &[], &[]).unwrap().final_text, spoken);
            *edit.template_mut(kind) = Some("stale".into());
            assert!(preview.edit_event_rules(edit).await.is_err());
            assert_eq!(preview.snapshot_since(None).unwrap(), snapshot);
        }
        // One malformed late field rolls back even earlier valid template changes.
        let broken = RulePanelEdit {
            revision: revision(&snapshot),
            super_chat_template: Some("would replace".into()),
            guard_template: Some("would replace".into()),
            entry_template: Some("{bad}".into()),
            ..Default::default()
        };
        assert!(preview.edit_event_rules(broken).await.is_err());
        assert_eq!(preview.snapshot_since(None).unwrap(), snapshot);
        assert_eq!(persisted_rules(&preview), expected);
    }

    #[tokio::test]
    async fn invalid_threshold_cannot_partially_apply_other_fields() {
        let preview = OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        for value in [f64::NAN, -0.1, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(
                preview
                    .edit_event_rules(RulePanelEdit {
                        revision: revision(&before),
                        toggle: Some((RuleToggle::Entry, true)),
                        gift_minimum: Some(42.0),
                        super_chat_minimum: Some(value),
                        ..Default::default()
                    })
                    .await
                    .is_err()
            );
            assert_eq!(preview.snapshot_since(None).unwrap(), before);
            assert_eq!(persisted_rules(&preview), before["rules"]);
        }
    }

    #[tokio::test]
    async fn stale_and_idempotent_updates_leave_rules_and_revision_untouched() {
        let preview = OfflinePreview::open().unwrap();
        let original = preview.snapshot_since(None).unwrap();
        let after = preview
            .edit_rule_toggle(edit(&original, RuleToggle::Entry, true))
            .await
            .unwrap();
        assert!(
            preview
                .edit_rule_toggle(edit(&original, RuleToggle::Gift, false))
                .await
                .unwrap_err()
                .contains("播报规则已更新")
        );
        let same = preview
            .edit_rule_toggle(edit(&after, RuleToggle::Entry, true))
            .await
            .unwrap();
        assert_eq!(same, after);
        assert_eq!(persisted_rules(&preview), after["rules"]);
    }

    #[tokio::test]
    async fn racing_edits_at_the_same_revision_change_only_one_switch() {
        let preview = OfflinePreview::open().unwrap();
        let original = preview.snapshot_since(None).unwrap();
        let held = preview.changes.lock().await;
        let a = preview.edit_rule_toggle(edit(&original, RuleToggle::Gift, false));
        let b = preview.edit_rule_toggle(edit(&original, RuleToggle::SuperChat, false));
        tokio::pin!(a, b);
        // Have both same-revision writers wait at the gate before letting
        // either commit. A race cannot silently overwrite the other switch.
        poll_fn(|cx| {
            assert!(a.as_mut().poll(cx).is_pending());
            assert!(b.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(held);
        let (a, b) = tokio::join!(a, b);
        let key = match (a, b) {
            (Ok(_), Err(error)) if error.contains("播报规则已更新") => {
                RuleToggle::Gift.key()
            }
            (Err(error), Ok(_)) if error.contains("播报规则已更新") => {
                RuleToggle::SuperChat.key()
            }
            result => panic!("exactly one revision must win, got {result:?}"),
        };
        let mut expected = original["rules"].clone();
        expected["events"][key] = json!(false);
        assert_eq!(persisted_rules(&preview), expected);
    }
}
