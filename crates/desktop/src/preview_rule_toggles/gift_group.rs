//! Narrow isolated controller for the legacy gift grouping form. Never accepts a
//! room ID, authentication option or arbitrary live action from the native UI.
use super::RulePanelEdit;
use crate::OfflinePreview;
pub use danmakuvoice_engine::model::GiftMergeSettings;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct GiftGroupEdit {
    pub revision: u64,
    pub settings: GiftMergeSettings,
}

pub enum RulePanelAction {
    Events(RulePanelEdit),
    GiftGroup(GiftGroupEdit),
}

impl OfflinePreview {
    pub async fn edit_rule_panel(&self, edit: RulePanelAction) -> Result<Value, String> {
        match edit {
            RulePanelAction::Events(e) => self.save_event_edit(e, true).await,
            RulePanelAction::GiftGroup(e) => self.edit_gift_group(e).await,
        }
    }

    pub async fn edit_gift_group(&self, edit: GiftGroupEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let snapshot = self.app.snapshot()?;
        if snapshot["network_disabled"].as_bool() != Some(true) {
            return Err("修改礼物合并设置需要隔离离线档案".into());
        }
        if snapshot["config_revision"].as_u64() != Some(edit.revision) {
            return Err("礼物合并设置已更新，请核对后重试".into());
        }
        if !edit.settings.is_valid() {
            return Err("礼物合并时间设置无效".into());
        }
        let old: GiftMergeSettings =
            serde_json::from_value(snapshot["live_settings"]["gift_merge"].clone())
                .map_err(|_| "礼物合并设置未就绪")?;
        if old == edit.settings {
            return Ok(snapshot);
        }
        self.commit_native_rule_edit(edit.revision, |store| {
            let mut settings = store.load_live_settings().map_err(|e| e.to_string())?;
            settings.gift_merge = edit.settings;
            store
                .save_live_settings(&settings)
                .map_err(|e| e.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn merge_edit_preserves_rest_of_profile_and_uses_the_existing_sqlite_row() {
        use danmakuvoice_engine::{
            event_pipeline::EventPipeline,
            model::{EventKind, LiveEvent},
        };
        use std::time::{Duration, Instant};
        let app = OfflinePreview::open().unwrap();
        let untouched = OfflinePreview::open().unwrap();
        let other = untouched.snapshot_since(None).unwrap();
        let before = app
            .app
            .dispatch("live.save", json!({"room_id":789}))
            .await
            .unwrap();
        let revision = before["config_revision"].as_u64().unwrap();
        let settings = GiftMergeSettings {
            enabled: true,
            initial_seconds: 0.2,
            increment_seconds: 0.1,
            maximum_seconds: 0.5,
        };
        let after = app
            .edit_gift_group(GiftGroupEdit {
                revision,
                settings: settings.clone(),
            })
            .await
            .unwrap();
        assert_eq!(
            after["live_settings"],
            json!({"room_id":789,"gift_merge":settings})
        );
        assert_eq!(after["rules"], before["rules"]);
        assert_eq!(after["network_disabled"], true);
        assert_eq!(after["live"]["running"], false);
        // The existing backup export reads the SQLite settings row, not the UI snapshot cache.
        let reread: Value =
            serde_json::from_slice(&app.app.configuration_export_bytes().unwrap()).unwrap();
        assert_eq!(reread["live_settings"], after["live_settings"]);
        assert_eq!(untouched.snapshot_since(None).unwrap(), other);
        let mut pipeline = EventPipeline::new(
            serde_json::from_value(reread["live_settings"]["gift_merge"].clone()).unwrap(),
        )
        .unwrap();
        let mut gift = LiveEvent::danmaku(789, Some(7), "fixture", "");
        gift.kind = EventKind::Gift;
        gift.quantity = 1;
        gift.gift_name = "测试".into();
        let now = Instant::now();
        assert!(pipeline.ingest(gift.clone(), now).is_empty());
        assert!(
            pipeline
                .ingest(gift, now + Duration::from_millis(100))
                .is_empty()
        );
        assert!(
            pipeline
                .drain_due(now + Duration::from_millis(399))
                .is_empty()
        );
        assert_eq!(
            pipeline.drain_due(now + Duration::from_millis(401))[0].quantity,
            2
        );
        assert!(
            app.edit_gift_group(GiftGroupEdit {
                revision,
                settings: settings.clone()
            })
            .await
            .is_err()
        );
        let revision = after["config_revision"].as_u64().unwrap();
        assert_eq!(
            app.edit_gift_group(GiftGroupEdit {
                revision,
                settings: settings.clone()
            })
            .await
            .unwrap(),
            after
        );
        for bad in [
            GiftMergeSettings {
                initial_seconds: f64::NAN,
                ..settings.clone()
            },
            GiftMergeSettings {
                maximum_seconds: 0.1,
                ..settings
            },
        ] {
            assert!(
                app.edit_gift_group(GiftGroupEdit {
                    revision,
                    settings: bad
                })
                .await
                .is_err()
            );
            assert_eq!(app.snapshot_since(None).unwrap(), after);
        }
    }
}
