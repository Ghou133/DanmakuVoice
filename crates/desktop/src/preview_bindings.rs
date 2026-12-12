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

#[derive(Clone, Debug)]
pub struct ViewerAliasEdit {
    pub revision: u64,
    pub session: String,
    pub sequence: u64,
    pub alias: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ViewerVoiceChange {
    #[default]
    Keep,
    Follow,
    Preset(String),
}

impl ViewerVoiceChange {
    pub fn selected(&self) -> Option<Option<&str>> {
        match self {
            Self::Keep => None,
            Self::Follow => Some(None),
            Self::Preset(id) => Some(Some(id)),
        }
    }
}

/// An absent alias leaves the reading intact. An empty one removes it.
/// Both fields use the identity from one received event and one revision.
#[derive(Clone, Debug)]
pub struct ViewerCardEdit {
    pub revision: u64,
    pub session: String,
    pub sequence: u64,
    pub alias: Option<String>,
    pub voice: ViewerVoiceChange,
}

impl From<ViewerVoiceEdit> for ViewerCardEdit {
    fn from(edit: ViewerVoiceEdit) -> Self {
        Self {
            revision: edit.revision,
            session: edit.session,
            sequence: edit.sequence,
            alias: None,
            voice: edit
                .preset
                .map_or(ViewerVoiceChange::Follow, ViewerVoiceChange::Preset),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DictionaryTarget {
    Binding(String),
    UnboundName(String),
}

#[derive(Clone, Debug)]
pub struct DictionaryVoiceEdit {
    pub revision: u64,
    pub target: DictionaryTarget,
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
    pub fn seed_viewer_fixture(
        &self,
    ) -> Result<danmakuvoice_engine::live_history::LiveHistory, String> {
        let mut state = self.app.lock()?;
        if !state.isolated_preview
            || !state.network_disabled
            || state.live_history.stats().messages != 0
        {
            return Err("合成历史需要空的隔离档案".into());
        }
        state.live_history =
            danmakuvoice_engine::live_history::LiveHistory::viewer_binding_fixture();
        Ok(state.live_history.clone())
    }

    /// Dictionary rows can outlive the session in which a viewer was seen.
    /// Resolve identity from the saved record, never from its display label.
    pub async fn edit_dictionary_voice(&self, edit: DictionaryVoiceEdit) -> Result<Value, String> {
        use crate::preview_readings::{ReadingEdit, ReadingGroup};
        self.save_reading_row(
            ReadingEdit {
                viewer_id: None,
                revision: edit.revision,
                group: ReadingGroup::Viewer,
                original: None,
                replacement: None,
                voice: Some((edit.target, edit.preset)),
            },
            true,
        )
        .await
    }

    pub async fn edit_viewer_voice(&self, edit: ViewerVoiceEdit) -> Result<Value, String> {
        self.edit_viewer_card(edit.into()).await
    }

    pub async fn edit_viewer_alias(&self, edit: ViewerAliasEdit) -> Result<Value, String> {
        self.edit_viewer_card(ViewerCardEdit {
            revision: edit.revision,
            session: edit.session,
            sequence: edit.sequence,
            alias: Some(edit.alias),
            voice: ViewerVoiceChange::Keep,
        })
        .await
    }

    pub async fn edit_viewer_card(&self, edit: ViewerCardEdit) -> Result<Value, String> {
        self.edit_viewer(
            edit.revision,
            &edit.session,
            edit.sequence,
            |store, event| {
                let name = &event.user_name;
                let uid = event.user_id.filter(|id| *id > 0);
                if name.trim().is_empty() && (edit.alias.is_some() || uid.is_none()) {
                    return Err("这条消息没有可用的观众名".into());
                }
                if edit
                    .alias
                    .as_ref()
                    .is_some_and(|s| s.encode_utf16().count() > 40)
                {
                    return Err("读音最多可填 40 个 UTF-16 单元".into());
                }
                store
                    .with_savepoint(|store| {
                        if let Some(alias) = edit.alias.as_deref().map(str::trim) {
                            let mut rules = store.load_rules()?;
                            let replacement = (!alias.is_empty() && alias != name).then(|| {
                                danmakuvoice_engine::rules::Replacement {
                                    from: name.clone(),
                                    to: alias.into(),
                                }
                            });
                            if let Some(uid) = uid {
                                if let Some(row) = replacement {
                                    rules.viewer_readings.insert(uid, row);
                                } else {
                                    rules.viewer_readings.remove(&uid);
                                }
                            } else {
                                rules.user_words.retain(|row| &row.from != name);
                                rules.user_words.extend(replacement);
                            }
                            store.save_rules(&rules)?;
                        }
                        match edit.voice {
                            ViewerVoiceChange::Keep => Ok(()),
                            ViewerVoiceChange::Follow => set_binding(store, event, None),
                            ViewerVoiceChange::Preset(id) => set_binding(store, event, Some(id)),
                        }
                    })
                    .map_err(display)
            },
        )
        .await
    }

    async fn edit_viewer(
        &self,
        revision: u64,
        session: &str,
        sequence: u64,
        apply: impl FnOnce(&mut super::DataStore, &LiveEvent) -> Result<(), String>,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法编辑观众声音".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("声音设置已更新，请核对后重试".into());
            }
            let archive = state.live_history.clone();
            archive
                .with_event(session, sequence, |event| apply(&mut state.store, event))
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
) -> Result<(), danmakuvoice_engine::storage::StorageError> {
    let uid = event.user_id.filter(|id| *id > 0);
    let records = store.binding_records()?;
    // A name rule can supply the current voice, but editing one
    // confirmed viewer must never promote or delete that shared rule.
    let old = viewer_record(&records, uid, &event.user_name).filter(|r| r.binding.user_id == uid);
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
                legacy_user_name: uid
                    .and_then(|_| {
                        (!event.user_name.trim().is_empty()).then(|| event.user_name.clone())
                    })
                    .or_else(|| old.and_then(|r| r.binding.legacy_user_name.clone())),
                preset_id,
                enabled: true,
            },
        )?;
    } else if let Some(record) = old {
        store.delete_binding(&record.id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_presets::DEMO_PRESET_ID;
    use danmakuvoice_engine::{live_history::LiveHistory, storage::DataStore};

    #[tokio::test]
    async fn dictionary_voice_preserves_same_name_uid_and_readings_across_reopen() {
        use danmakuvoice_engine::rules::Replacement;
        let preview = OfflinePreview::open().unwrap();
        preview.ensure_demo_preset().await.unwrap();
        {
            let mut st = preview.app.lock().unwrap();
            let mut rules = st.store.load_rules().unwrap();
            rules.user_words.push(Replacement {
                from: "同名".into(),
                to: "读音".into(),
            });
            st.store.save_rules(&rules).unwrap();
            st.store
                .save_binding(
                    "old-uid",
                    &VoiceBinding {
                        platform: "bilibili".into(),
                        user_id: Some(44),
                        user_name: None,
                        legacy_user_name: Some("同名".into()),
                        preset_id: DEMO_PRESET_ID.into(),
                        enabled: false,
                    },
                )
                .unwrap();
            st.config_snapshot = None;
        }
        let before = preview.snapshot_since(None).unwrap();
        let edit = |v: &Value, target, preset: Option<&str>| DictionaryVoiceEdit {
            revision: v["config_revision"].as_u64().unwrap(),
            target,
            preset: preset.map(str::to_owned),
        };
        let named = DictionaryTarget::UnboundName("同名".into());
        let add = edit(&before, named.clone(), Some(DEMO_PRESET_ID));
        let bound = preview.edit_dictionary_voice(add.clone()).await.unwrap();
        assert!(
            preview
                .edit_dictionary_voice(add)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        assert!(
            preview
                .edit_dictionary_voice(edit(&bound, named, Some(DEMO_PRESET_ID)))
                .await
                .is_err()
        );
        let uid = DictionaryTarget::Binding("old-uid".into());
        assert!(
            preview
                .edit_dictionary_voice(edit(&bound, uid.clone(), Some("missing")))
                .await
                .is_err()
        );
        let updated = preview
            .edit_dictionary_voice(edit(&bound, uid.clone(), Some(DEMO_PRESET_ID)))
            .await
            .unwrap();
        let row = updated["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "old-uid")
            .unwrap();
        assert_eq!(row["binding"]["enabled"], true);
        assert_eq!(row["binding"]["legacy_user_name"], "同名");
        assert_eq!(row["binding"]["user_id"], 44);
        let cleared = preview
            .edit_dictionary_voice(edit(&updated, uid, None))
            .await
            .unwrap();
        assert_eq!(cleared["rules"], before["rules"]);
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        let rows = store.binding_records().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].binding.user_name.as_deref(), Some("同名"));
        assert_eq!(rows[0].binding.user_id, None);
        assert_eq!(rows[0].binding.preset_id, DEMO_PRESET_ID);
        assert_eq!(store.load_rules().unwrap().user_words[0].to, "读音");
    }

    #[tokio::test]
    async fn viewer_alias_is_an_ordered_name_rule_and_rejects_stale_drafts() {
        use danmakuvoice_engine::rules::Replacement;
        let preview = OfflinePreview::open().unwrap();
        let history = LiveHistory::viewer_binding_fixture();
        {
            let mut state = preview.app.lock().unwrap();
            state.live_history = history.clone();
            let mut rules = state.store.load_rules().unwrap();
            rules.user_words = ["同名", "另一位", "同名"]
                .map(|name| Replacement {
                    from: name.into(),
                    to: "旧读音".into(),
                })
                .to_vec();
            state.store.save_rules(&rules).unwrap();
        }
        let first = preview.ensure_demo_preset().await.unwrap();
        let edit = |view: &Value, sequence, alias: &str| ViewerAliasEdit {
            revision: view["config_revision"].as_u64().unwrap(),
            session: history.stats().session_id,
            sequence,
            alias: alias.into(),
        };
        let initial = edit(&first, 1, " 新读音 ");
        let saved = preview.edit_viewer_alias(initial.clone()).await.unwrap();
        assert!(
            preview
                .edit_viewer_alias(initial)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let mut expected = first["rules"].clone();
        expected["user_words"] =
            serde_json::json!([{"from":"另一位","to":"旧读音"},{"from":"同名","to":"新读音"}]);
        assert_eq!(saved["rules"], expected);
        assert_eq!(saved["bindings"], first["bindings"]);
        let cleared = preview
            .edit_viewer_alias(edit(&saved, 1, "同名"))
            .await
            .unwrap();
        assert_eq!(cleared["rules"]["user_words"].as_array().unwrap().len(), 1);
        let max = "😀".repeat(20);
        assert!(
            preview
                .edit_viewer_alias(edit(&cleared, 2, &format!("{max}a")))
                .await
                .is_err()
        );
        let changed = preview
            .edit_viewer_alias(edit(&cleared, 2, &max))
            .await
            .unwrap();
        let removed = preview
            .edit_viewer_alias(edit(&changed, 2, "  "))
            .await
            .unwrap();
        let old = edit(&removed, 1, "迟到");
        history.begin_room(88);
        assert!(
            preview
                .edit_viewer_alias(old)
                .await
                .unwrap_err()
                .contains("切换")
        );
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let rules = DataStore::open(_profile.path())
            .unwrap()
            .load_rules()
            .unwrap();
        assert_eq!(
            rules.user_words,
            vec![Replacement {
                from: "另一位".into(),
                to: "旧读音".into()
            }]
        );
    }

    #[tokio::test]
    async fn card_update_rolls_the_reading_back_with_a_rejected_voice_then_saves_both() {
        let preview = OfflinePreview::open().unwrap();
        let history = LiveHistory::viewer_binding_fixture();
        preview.app.lock().unwrap().live_history = history.clone();
        let view = preview.ensure_demo_preset().await.unwrap();
        let mut edit = ViewerCardEdit {
            session: history.stats().session_id,
            sequence: 2,
            revision: view["config_revision"].as_u64().unwrap(),
            alias: Some("小星".into()),
            voice: ViewerVoiceChange::Preset("missing".into()),
        };
        assert!(preview.edit_viewer_card(edit.clone()).await.is_err());
        {
            let state = preview.app.lock().unwrap();
            assert!(state.store.load_rules().unwrap().viewer_readings.is_empty());
            assert!(state.store.binding_records().unwrap().is_empty());
        }
        edit.voice = ViewerVoiceChange::Preset(DEMO_PRESET_ID.into());
        let saved = preview.edit_viewer_card(edit.clone()).await.unwrap();
        let id = u64::MAX;
        assert_eq!(
            saved["rules"]["viewer_readings"][id.to_string()]["to"],
            "小星"
        );
        assert_eq!(saved["bindings"][0]["binding"]["user_id"], id);
        assert_eq!(saved["bindings"][0]["binding"]["preset_id"], DEMO_PRESET_ID);
        assert_eq!(saved["rules"]["user_words"], view["rules"]["user_words"]);
        assert!(preview.edit_viewer_card(edit.clone()).await.is_err());
        edit.revision = saved["config_revision"].as_u64().unwrap();
        edit.voice = ViewerVoiceChange::Follow;
        edit.alias = None;
        let follow = preview.edit_viewer_card(edit).await.unwrap();
        assert_eq!(follow["rules"], saved["rules"]);
        assert_eq!(follow["bindings"], view["bindings"]);
    }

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
        let rows = view["bindings"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r["id"] == record
            && r["binding"]["user_id"].is_null()
            && r["binding"]["user_name"] == "同名"));
        assert!(
            rows.iter()
                .any(|r| r["id"] != record && r["binding"]["user_id"] == u64::MAX)
        );
        view = preview
            .edit_viewer_voice(edit(&view, 3, Some(DEMO_PRESET_ID)))
            .await
            .unwrap();
        assert_eq!(view["bindings"].as_array().unwrap().len(), 3);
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
        let rows = view["bindings"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r["id"] == record));
        assert!(!rows.iter().any(|r| r["binding"]["user_id"] == u64::MAX));
        view = preview
            .edit_viewer_voice(edit(&view, 1, None))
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
