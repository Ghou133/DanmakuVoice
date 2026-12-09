//! Viewer edits use the event that opened the card. UI input contains no identity fields.
use super::{LiveEvent, Value, VoiceBinding, display};
use crate::OfflinePreview;
pub use danmakuvoice_engine::storage::BindingRecord;

#[derive(Clone, Debug)]
pub struct ViewerVoiceEdit {
    pub revision: u64,
    pub session: String,
    pub sequence: u64,
    pub preset: Option<String>,
}

/// Match the legacy drawer even for disabled records (which can be re-enabled).
pub fn viewer_record<'a>(
    records: &'a [BindingRecord],
    uid: Option<u64>,
    name: &str,
) -> Option<&'a BindingRecord> {
    let records = || records.iter().filter(|r| r.binding.platform == "bilibili");
    uid.filter(|uid| *uid > 0)
        .and_then(|uid| records().find(|r| r.binding.user_id == Some(uid)))
        .or_else(|| {
            records().find(|r| {
                r.binding.user_id.is_none() && r.binding.user_name.as_deref() == Some(name)
            })
        })
}

impl OfflinePreview {
    /// The native voice fixture gets three deterministic rows in its empty history.
    #[cfg(feature = "qa-viewer-history")]
    pub fn seed_viewer_fixture(&self) -> Result<(), String> {
        let mut state = self.app.lock()?;
        if !state.isolated_preview
            || !state.network_disabled
            || state.live_history.stats().messages != 0
        {
            return Err("合成历史需要空的隔离档案".into());
        }
        state.live_history =
            danmakuvoice_engine::live_history::LiveHistory::viewer_binding_fixture();
        Ok(())
    }

    pub async fn edit_viewer_voice(&self, edit: ViewerVoiceEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法编辑观众声音".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("声音设置已更新，请核对后重试".into());
            }
            let archive = state.live_history.clone();
            archive
                .with_event(&edit.session, edit.sequence, |event| {
                    set_binding(&mut state.store, event, edit.preset)
                })
                .map_err(str::to_owned)??;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

fn set_binding(
    store: &mut super::DataStore,
    event: &LiveEvent,
    preset: Option<String>,
) -> Result<(), String> {
    let uid = event.user_id.filter(|id| *id > 0);
    if uid.is_none() && event.user_name.trim().is_empty() {
        return Err("这条弹幕没有可用用户名或 UID".into());
    }
    store
        .with_savepoint(|store| {
            let records = store.binding_records()?;
            let old = viewer_record(&records, uid, &event.user_name);
            if let Some(preset_id) = preset {
                let id = old
                    .map(|r| r.id.clone())
                    .unwrap_or_else(|| super::Uuid::new_v4().to_string());
                store.save_binding(
                    &id,
                    &VoiceBinding {
                        platform: "bilibili".into(),
                        user_id: uid,
                        user_name: uid.is_none().then(|| event.user_name.clone()),
                        legacy_user_name: old.and_then(|r| r.binding.legacy_user_name.clone()),
                        preset_id,
                        enabled: true,
                    },
                )?;
            } else if let Some(record) = old {
                store.delete_binding(&record.id)?;
            }
            Ok(())
        })
        .map_err(display)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_presets::DEMO_PRESET_ID;
    use danmakuvoice_engine::{live_history::LiveHistory, storage::DataStore};

    #[tokio::test]
    async fn viewer_card_saves_exact_identity_and_rejects_retired_cards() {
        let preview = OfflinePreview::open().unwrap();
        let history = LiveHistory::viewer_binding_fixture();
        preview.app.lock().unwrap().live_history = history.clone();
        let mut view = preview.ensure_demo_preset().await.unwrap();
        let edit = |view: &Value, sequence, preset: Option<&str>| ViewerVoiceEdit {
            revision: view["config_revision"].as_u64().unwrap(),
            session: history.stats().session_id,
            sequence,
            preset: preset.map(str::to_owned),
        };
        for sequence in [0, 4, u64::MAX] {
            assert!(
                preview
                    .edit_viewer_voice(edit(&view, sequence, Some(DEMO_PRESET_ID)))
                    .await
                    .is_err()
            );
        }
        let guest = edit(&view, 1, Some(DEMO_PRESET_ID));
        view = preview.edit_viewer_voice(guest.clone()).await.unwrap();
        assert!(
            preview
                .edit_viewer_voice(guest)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        assert_eq!(view["bindings"][0]["binding"]["user_name"], "同名");
        let record = view["bindings"][0]["id"].clone();
        view = preview
            .edit_viewer_voice(edit(&view, 2, Some(DEMO_PRESET_ID)))
            .await
            .unwrap();
        assert_eq!(view["bindings"][0]["id"], record);
        assert_eq!(view["bindings"][0]["binding"]["user_id"], u64::MAX);
        view = preview
            .edit_viewer_voice(edit(&view, 3, Some(DEMO_PRESET_ID)))
            .await
            .unwrap();
        assert_eq!(view["bindings"].as_array().unwrap().len(), 2);
        assert!(
            preview
                .edit_viewer_voice(edit(&view, 2, Some("missing")))
                .await
                .is_err()
        );
        view = preview
            .edit_viewer_voice(edit(&view, 2, None))
            .await
            .unwrap();
        let retired = edit(&view, 3, None);
        history.begin_room(88);
        assert!(
            preview
                .edit_viewer_voice(retired)
                .await
                .unwrap_err()
                .contains("切换")
        );
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        let saved = store.binding_records().unwrap();
        let rules = store.load_rules().unwrap();
        assert!(rules.default_preset_id.is_none());
        let plan = |uid| {
            rules
                .preview(
                    &LiveEvent::danmaku(77, Some(uid), "同名", "你好"),
                    &store.presets().unwrap(),
                    &store.bindings().unwrap(),
                )
                .unwrap()
        };
        assert_eq!(plan(1).voice.unwrap().id, DEMO_PRESET_ID);
        assert!(plan(u64::MAX).voice.is_none());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].binding.user_id, Some(1));
        assert_eq!(saved[0].binding.preset_id, DEMO_PRESET_ID);
    }
}
