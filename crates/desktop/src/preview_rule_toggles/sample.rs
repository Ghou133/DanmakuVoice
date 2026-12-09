//! Fixed illustrative events; users cannot supply a room, recipient or action.
use super::RuleTemplate;
use crate::{EventKind, LiveEvent, OfflinePreview};
use danmakuvoice_engine::rules::PlanPart;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleSampleRequest {
    pub revision: u64,
    pub kind: RuleTemplate,
}
impl RuleSampleRequest {
    pub fn event(self) -> LiveEvent {
        let mut e = LiveEvent::danmaku(1, None, "示例观众", "晚上好");
        e.kind = match self.kind {
            RuleTemplate::Chat => EventKind::Danmaku,
            RuleTemplate::Gift => {
                e.message.clear();
                e.gift_name = "小花".into();
                e.quantity = 3;
                e.price_yuan = 6.;
                e.coin_type = Some("gold".into());
                EventKind::Gift
            }
            RuleTemplate::SuperChat => {
                e.price_yuan = 30.;
                EventKind::SuperChat
            }
            RuleTemplate::Guard => {
                e.message.clear();
                e.guard_name = "舰长".into();
                EventKind::Guard
            }
            RuleTemplate::Entry => {
                e.message.clear();
                EventKind::Entry
            }
        };
        e
    }
}

/// Projection intentionally omits asset identifiers, preset configuration and file paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamplePart {
    Text(String),
    Sound(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleSampleResult {
    pub request: RuleSampleRequest,
    pub filtered: Option<String>,
    pub text: String,
    pub parts: Vec<SamplePart>,
    pub voice_name: Option<String>,
    pub pending_legacy_binding: bool,
}
impl OfflinePreview {
    pub async fn preview_saved_rule_sample(
        &self,
        request: RuleSampleRequest,
    ) -> Result<RuleSampleResult, String> {
        let _serialize = self.changes.lock().await;
        let p = self.app.preview_isolated_rule_sample(request)?;
        Ok(RuleSampleResult {
            request,
            filtered: p.filtered_reason,
            text: p.final_text,
            parts: p
                .parts
                .into_iter()
                .map(|part| match part {
                    PlanPart::Text(t) => SamplePart::Text(t),
                    PlanPart::Sound { trigger, .. } => SamplePart::Sound(trigger),
                })
                .collect(),
            voice_name: p.voice.map(|v| v.name),
            pending_legacy_binding: p.pending_legacy_binding,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_rule_toggles::RulePanelEdit;
    use serde_json::json;
    #[tokio::test]
    async fn preview_projects_a_sound_trigger_and_voice_label_without_auditioning() {
        let app = OfflinePreview::open().unwrap();
        let seeded = app.ensure_demo_preset().await.unwrap();
        let voice = seeded["presets"][0]["name"].as_str().unwrap().to_owned();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixed-sample.wav");
        // A real one-sample PCM8 WAV. No decoder, player or device is used.
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&38u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&1u32.to_le_bytes());
        wav.extend_from_slice(&[128, 0]);
        std::fs::write(&path, wav).unwrap();
        let imported = app
            .app
            .dispatch("assets.import", json!({"path":path,"name":"sample-only"}))
            .await
            .unwrap();
        let mut rules = imported["rules"].clone();
        rules["default_preset_id"] = seeded["presets"][0]["id"].clone();
        rules["templates"]["danmaku"] = json!("{message}");
        rules["sounds"] = json!([{"trigger":"晚上好","asset_id":imported["result"]["id"]}]);
        let before = app
            .app
            .dispatch("rules.save", json!({"rules":rules}))
            .await
            .unwrap();
        let result = app
            .preview_saved_rule_sample(RuleSampleRequest {
                revision: before["config_revision"].as_u64().unwrap(),
                kind: RuleTemplate::Chat,
            })
            .await
            .unwrap();
        assert_eq!(result.parts, [SamplePart::Sound("晚上好".into())]);
        assert_eq!(result.text, "晚上好");
        assert_eq!(result.voice_name.as_deref(), Some(voice.as_str()));
        assert_eq!(app.snapshot_since(None).unwrap()["queue"], before["queue"]);
        assert_eq!(app.snapshot_since(None).unwrap()["live"], before["live"]);
    }
    #[tokio::test]
    async fn five_saved_samples_match_the_legacy_preview_without_mutating_notices_queue_or_rules() {
        let a = OfflinePreview::open().unwrap();
        let old = OfflinePreview::open().unwrap();
        let mut rules = a.snapshot_since(None).unwrap()["rules"].clone();
        rules["templates"]["danmaku"] = json!("{{样例}}{user_name}：{message}");
        rules["message_words"] = json!([{"from":"晚上好","to":"你好"}]);
        rules["events"]["gift_threshold_yuan"] = json!(10.);
        for core in [&a, &old] {
            core.app
                .dispatch("rules.save", json!({"rules":rules}))
                .await
                .unwrap();
        }
        // Establish a real diagnostic/notice in this synthetic profile; a read cannot erase it.
        assert!(
            a.app
                .dispatch(
                    "rules.save",
                    json!({"rules":{"invalid":"fixture","events":{"danmaku_on":"invalid"}}})
                )
                .await
                .is_err()
        );
        let before = a.snapshot_since(None).unwrap();
        let bytes = a.app.configuration_export_bytes().unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let old_rev = old.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        for kind in RuleTemplate::ALL {
            let req = RuleSampleRequest {
                kind,
                revision: rev,
            };
            let p = a.preview_saved_rule_sample(req).await.unwrap();
            let reference = old
                .app
                .dispatch("rules.preview", json!({"event":req.event()}))
                .await
                .unwrap();
            let reference = &reference["result"];
            assert_eq!(p.text, reference["final_text"].as_str().unwrap());
            assert_eq!(p.filtered.as_deref(), reference["filtered_reason"].as_str());
            assert_eq!(p.voice_name.as_deref(), reference["voice"]["name"].as_str());
            assert_eq!(
                p.pending_legacy_binding,
                reference["pending_legacy_binding"].as_bool().unwrap()
            );
            let ref_parts = reference["parts"].as_array().unwrap();
            assert_eq!(p.parts.len(), ref_parts.len());
            for (part, expected) in p.parts.iter().zip(ref_parts) {
                match part {
                    SamplePart::Text(t) => assert_eq!(expected["Text"], json!(t)),
                    SamplePart::Sound(t) => assert_eq!(expected["Sound"]["trigger"], json!(t)),
                }
            }
            if kind == RuleTemplate::Chat {
                assert_eq!(p.text, "{样例}示例观众：你好");
            }
            if kind == RuleTemplate::Gift || kind == RuleTemplate::Entry {
                assert!(p.filtered.is_some());
            }
            assert_eq!(a.snapshot_since(None).unwrap(), before);
            assert_eq!(a.app.configuration_export_bytes().unwrap(), bytes);
        }
        assert_eq!(
            old.snapshot_since(None).unwrap()["config_revision"]
                .as_u64()
                .unwrap(),
            old_rev
        );
        let after = a
            .edit_event_rules(RulePanelEdit {
                revision: rev,
                danmaku_template: Some("新规则".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(
            a.preview_saved_rule_sample(RuleSampleRequest {
                revision: rev,
                kind: RuleTemplate::Chat
            })
            .await
            .is_err()
        );
        let current = after["config_revision"].as_u64().unwrap();
        assert_eq!(
            a.preview_saved_rule_sample(RuleSampleRequest {
                revision: current,
                kind: RuleTemplate::Chat
            })
            .await
            .unwrap()
            .text,
            "新规则"
        );
        assert_eq!(a.snapshot_since(None).unwrap(), after);
        assert_eq!(before["status"]["error"], true);
        assert!(!before["status"]["message"].as_str().unwrap().is_empty());
    }
}
