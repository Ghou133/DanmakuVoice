//! The five native event toggles reuse the ordinary rules save path. Callers
//! can neither supply a full rule set nor select a profile or device.
use super::OfflinePreview;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleToggle {
    Gift,
    FreeGift,
    SuperChat,
    Guard,
    Entry,
}

impl RuleToggle {
    pub const ALL: [Self; 5] = [
        Self::Gift,
        Self::FreeGift,
        Self::SuperChat,
        Self::Guard,
        Self::Entry,
    ];

    pub const fn key(self) -> &'static str {
        match self {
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

impl OfflinePreview {
    /// Save exactly one switch, at the same configuration revision shown to the
    /// caller. Preserve legacy validation, storage and compatibility handling.
    pub async fn edit_rule_toggle(&self, edit: RuleToggleEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let mut snapshot = self.app.snapshot()?;
        if snapshot["network_disabled"].as_bool() != Some(true) {
            return Err("修改预览播报规则需要隔离离线档案".into());
        }
        if snapshot["config_revision"].as_u64() != Some(edit.revision) {
            return Err("播报规则已更新，请核对当前设置后重试".into());
        }
        let key = edit.toggle.key();
        let current = snapshot["rules"]["events"][key]
            .as_bool()
            .ok_or("播报开关未就绪")?;
        if current == edit.enabled {
            return Ok(snapshot);
        }

        let mut rules = snapshot["rules"].take();
        rules["events"][key] = Value::Bool(edit.enabled);
        self.app
            .dispatch("rules.save", json!({ "rules": rules }))
            .await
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

    fn persisted_rules(preview: &OfflinePreview) -> Value {
        // Bypass the UI snapshot cache: v4 export reads DataStore's current
        // rules from the isolated SQLite settings row.
        let bytes = preview.app.configuration_export_bytes().unwrap();
        let mut export: Value = serde_json::from_slice(&bytes).unwrap();
        export["rules"].take()
    }

    #[tokio::test]
    async fn all_five_toggles_preserve_the_rest_of_legacy_rules_and_write_sqlite() {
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
