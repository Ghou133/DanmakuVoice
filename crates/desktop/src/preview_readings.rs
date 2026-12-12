//! Narrow, compare-and-set reading edits for OfflinePreview. No API accepts a
//! data directory, full rule payload, untrusted command name, or credentials.
use crate::OfflinePreview;
use crate::preview_bindings::{DictionaryTarget, viewer_record};
use danmakuvoice_engine::{model::VoiceBinding, rules::Replacement};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadingGroup {
    Viewer,
    Word,
    Emote,
}
impl ReadingGroup {
    pub fn key(self) -> &'static str {
        match self {
            Self::Viewer => "user_words",
            Self::Word => "message_words",
            Self::Emote => "emote_words",
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadingPair {
    pub from: String,
    pub to: String,
}
#[derive(Clone, Debug)]
pub struct ReadingEdit {
    pub revision: u64,
    /// Set only for an existing row obtained from a viewer card. A typed
    /// name (including "UID 123") can never assert an account identity.
    pub viewer_id: Option<u64>,
    pub group: ReadingGroup,
    pub voice: Option<(DictionaryTarget, Option<String>)>,
    /// None inserts. A Some original must still have this exact reading.
    pub original: Option<ReadingPair>,
    /// None removes the named original. Blank entries are never new reads.
    pub replacement: Option<ReadingPair>,
}

fn edit_confirmed(
    store: &super::DataStore,
    rules: &mut danmakuvoice_engine::rules::RuleSet,
    uid: u64,
    edit: &ReadingEdit,
) -> Result<String, String> {
    if uid == 0 || edit.group != ReadingGroup::Viewer {
        return Err("无效的观众记录".into());
    }
    let records = store.binding_records().map_err(super::display)?;
    let binding = records
        .iter()
        .find(|r| r.binding.platform == "bilibili" && r.binding.user_id == Some(uid));
    let saved = rules.viewer_readings.get(&uid);
    if saved.map(|p| (&p.from, &p.to)) != edit.original.as_ref().map(|p| (&p.from, &p.to)) {
        return Err("这条读法已更改，请核对后重试".into());
    }
    let name = saved
        .map(|p| p.from.clone())
        .or_else(|| {
            binding.map(|r| {
                r.binding
                    .user_name
                    .clone()
                    .or_else(|| r.binding.legacy_user_name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("UID {uid}"))
            })
        })
        .ok_or("原观众记录已移除")?;
    match &edit.replacement {
        Some(pair) => {
            if pair.from.trim() != name.trim() || pair.to.trim().is_empty() {
                return Err("请保留原观众并填入读法".into());
            }
            rules.viewer_readings.insert(
                uid,
                Replacement {
                    from: name.clone(),
                    to: pair.to.trim().into(),
                },
            );
        }
        None if saved.is_some() => {
            rules.viewer_readings.remove(&uid);
        }
        None if edit.voice.is_none() => return Err("没有可删除的读法".into()),
        None => {}
    }
    Ok(name)
}

impl OfflinePreview {
    pub async fn edit_reading(&self, edit: ReadingEdit) -> Result<Value, String> {
        self.save_reading_row(edit, false).await
    }

    pub(super) async fn save_reading_row(
        &self,
        edit: ReadingEdit,
        require_saved_name: bool,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview
                || !state.network_disabled
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != edit.revision
            {
                return Err("读法已更新，请核对当前内容后重试".into());
            }
            let mut rules = state.store.load_rules().map_err(super::display)?;
            let reading_changed = edit.original != edit.replacement;
            let confirmed_name = if let Some(uid) = edit.viewer_id {
                Some(edit_confirmed(&state.store, &mut rules, uid, &edit)?)
            } else {
                let rows = match edit.group {
                    ReadingGroup::Viewer => &mut rules.user_words,
                    ReadingGroup::Word => &mut rules.message_words,
                    ReadingGroup::Emote => &mut rules.emote_words,
                };
                let at = edit
                    .original
                    .as_ref()
                    .map(|old| {
                        rows.iter()
                            .position(|row| row.from == old.from && row.to == old.to)
                            .ok_or("这条读法已更改，请核对后重试")
                    })
                    .transpose()?;
                let replacement = match edit.replacement {
                    None if at.is_none() && edit.voice.is_none() => {
                        return Err("没有可删除的读法".into());
                    }
                    None => None,
                    Some(pair) => {
                        let from = pair.from.trim();
                        let to = pair.to.trim();
                        if from.is_empty() || to.is_empty() {
                            return Err("请填入原文和读法".into());
                        }
                        if edit.group != ReadingGroup::Word
                            && edit.original.as_ref().is_some_and(|old| old.from != from)
                        {
                            return Err("已有观众或表情的原文不能改名".into());
                        }
                        Some((from.to_owned(), to.to_owned()))
                    }
                };
                // Match the legacy drawer: a new row goes first, an edited row keeps
                // its position, and a collision replaces exactly the same source key.
                rows.retain(|row| {
                    let key = &row.from;
                    !edit.original.as_ref().is_some_and(|old| key == &old.from)
                        && !replacement.as_ref().is_some_and(|(from, _)| key == from)
                });
                if let Some((from, to)) = replacement {
                    rows.insert(at.unwrap_or(0).min(rows.len()), Replacement { from, to });
                }
                None
            };
            let binding = if let Some((target, preset)) = edit.voice {
                if edit.group != ReadingGroup::Viewer {
                    return Err("只有观众可以指定声音".into());
                }
                let records = state.store.binding_records().map_err(super::display)?;
                Some(match target {
                    DictionaryTarget::Binding(id) => {
                        let mut binding = records
                            .into_iter()
                            .find(|r| {
                                r.id == id
                                    && r.binding.platform == "bilibili"
                                    && (require_saved_name || r.binding.user_id == edit.viewer_id)
                            })
                            .ok_or("原绑定已移除")?
                            .binding;
                        (
                            id,
                            preset.map(|preset| {
                                binding.preset_id = preset;
                                binding.enabled = true;
                                binding
                            }),
                        )
                    }
                    DictionaryTarget::UnboundName(name) => {
                        if let Some(stored) = confirmed_name.as_deref() {
                            if name.trim() != stored.trim()
                                || records.iter().any(|r| {
                                    r.binding.platform == "bilibili"
                                        && r.binding.user_id == edit.viewer_id
                                })
                            {
                                return Err("观众账号或声音绑定已变动".into());
                            }
                        } else if name.trim().is_empty()
                            || viewer_record(&records, None, &name).is_some()
                            || (require_saved_name
                                && !rules.user_words.iter().any(|row| row.from == name))
                        {
                            return Err("观众名称为空或绑定已变动".into());
                        }
                        let preset_id = preset.ok_or("尚未选择声音")?;
                        (
                            super::Uuid::new_v4().to_string(),
                            Some(VoiceBinding {
                                platform: "bilibili".into(),
                                user_id: edit.viewer_id,
                                legacy_user_name: confirmed_name,
                                user_name: edit.viewer_id.is_none().then_some(name),
                                preset_id,
                                enabled: true,
                            }),
                        )
                    }
                })
            } else {
                None
            };
            state
                .store
                .with_savepoint(|store| {
                    if reading_changed {
                        store.save_rules(&rules)?;
                    }
                    if let Some((id, value)) = binding {
                        if let Some(value) = value {
                            store.save_binding(&id, &value)?;
                        } else {
                            store.delete_binding(&id)?;
                        }
                    }
                    Ok(())
                })
                .map_err(super::display)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(from: &str, to: &str) -> ReadingPair {
        ReadingPair {
            from: from.into(),
            to: to.into(),
        }
    }
    fn edit(
        s: &Value,
        group: ReadingGroup,
        original: Option<ReadingPair>,
        replacement: Option<ReadingPair>,
    ) -> ReadingEdit {
        ReadingEdit {
            viewer_id: None,
            voice: None,
            revision: s["config_revision"].as_u64().unwrap(),
            group,
            original,
            replacement,
        }
    }
    #[tokio::test]
    async fn viewer_card_settings_and_reopening_share_only_the_confirmed_account() {
        use crate::preview_bindings::ViewerAliasEdit;
        use crate::preview_presets::DEMO_PRESET_ID;
        use danmakuvoice_engine::{
            live_history::LiveHistory, model::LiveEvent, storage::DataStore,
        };
        let preview = OfflinePreview::open().unwrap();
        let history = LiveHistory::viewer_binding_fixture();
        preview.app.lock().unwrap().live_history = history.clone();
        let fresh = preview.ensure_demo_preset().await.unwrap();
        let revision = |value: &Value| value["config_revision"].as_u64().unwrap();
        let id = u64::MAX;
        let saved = preview
            .edit_viewer_alias(ViewerAliasEdit {
                revision: revision(&fresh),
                session: history.stats().session_id,
                sequence: 2,
                alias: "小星".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            saved["rules"]["viewer_readings"][id.to_string()]["to"],
            "小星"
        );
        assert_eq!(saved["rules"]["user_words"], json!([]));
        let mut change = ReadingEdit {
            revision: revision(&saved),
            viewer_id: Some(id),
            group: ReadingGroup::Viewer,
            original: Some(pair("同名", "小星")),
            replacement: Some(pair("同名", "星辰")),
            voice: Some((
                DictionaryTarget::UnboundName("同名".into()),
                Some(DEMO_PRESET_ID.into()),
            )),
        };
        let mut invalid = change.clone();
        invalid.viewer_id = Some(1);
        assert!(preview.edit_reading(invalid).await.is_err());
        let mut invalid = change.clone();
        invalid.voice.as_mut().unwrap().1 = Some("missing".into());
        assert!(preview.edit_reading(invalid).await.is_err());
        {
            let state = preview.app.lock().unwrap();
            assert_eq!(
                state.store.load_rules().unwrap().viewer_readings[&id].to,
                "小星"
            );
            assert!(state.store.binding_records().unwrap().is_empty());
        }
        let saved = preview.edit_reading(change.clone()).await.unwrap();
        assert!(preview.edit_reading(change.clone()).await.is_err());
        assert_eq!(saved["bindings"][0]["binding"]["user_id"], id);
        let binding =
            DictionaryTarget::Binding(saved["bindings"][0]["id"].as_str().unwrap().to_owned());
        change.revision = revision(&saved);
        change.original = change.replacement.take();
        change.voice = None;
        let voice_only = preview.edit_reading(change.clone()).await.unwrap();
        assert!(voice_only["rules"]["viewer_readings"].is_null());
        assert_eq!(voice_only["bindings"], saved["bindings"]);
        change.revision = revision(&voice_only);
        change.replacement = change.original.take();
        let restored = preview.edit_reading(change.clone()).await.unwrap();
        assert_eq!(
            restored["rules"]["viewer_readings"][id.to_string()]["to"],
            "星辰"
        );
        change.revision = revision(&restored);
        change.original = change.replacement.take();
        change.voice = Some((binding, None));
        change.viewer_id = Some(42);
        assert!(preview.edit_reading(change).await.is_err());
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        let rules = store.load_rules().unwrap();
        let plan = |uid, name: &str| {
            rules
                .preview(
                    &LiveEvent::danmaku(77, uid, name, "你好"),
                    &store.presets().unwrap(),
                    &store.bindings().unwrap(),
                )
                .unwrap()
        };
        for name in ["同名", "后来改名"] {
            let target = plan(Some(id), name);
            assert!(target.final_text.contains("星辰"));
            assert_eq!(target.voice.unwrap().id, DEMO_PRESET_ID);
        }
        for uid in [Some(1), None] {
            let other = plan(uid, "同名");
            assert!(other.final_text.contains("同名") && !other.final_text.contains("星辰"));
            assert!(other.voice.is_none() && !other.voice_from_binding);
        }
    }

    #[tokio::test]
    async fn combined_edit_rolls_back_on_invalid_voice_and_reopens_voice_only_rows() {
        use crate::preview_presets::DEMO_PRESET_ID;
        use danmakuvoice_engine::storage::DataStore;
        let preview = OfflinePreview::open().unwrap();
        let before = preview.ensure_demo_preset().await.unwrap();
        let mut create = edit(
            &before,
            ReadingGroup::Viewer,
            None,
            Some(pair("C16", "Sixteen")),
        );
        let target = DictionaryTarget::UnboundName("C16".into());
        create.voice = Some((target.clone(), Some("missing-preset".into())));
        assert!(preview.edit_reading(create.clone()).await.is_err());
        let same = preview.snapshot_since(None).unwrap();
        assert_eq!(same["config_revision"], before["config_revision"]);
        assert_eq!(same["rules"], before["rules"]);
        assert_eq!(same["bindings"], before["bindings"]);
        create.voice = Some((target, Some(DEMO_PRESET_ID.into())));
        let saved = preview.edit_reading(create).await.unwrap();
        assert_eq!(saved["rules"]["user_words"][0]["to"], "Sixteen");
        let id = saved["bindings"][0]["id"].as_str().unwrap().to_owned();
        // Erasing the reading preserves the original named voice, while a new viewer
        // can also choose a voice without entering any pronunciation.
        let clear = edit(
            &saved,
            ReadingGroup::Viewer,
            Some(pair("C16", "Sixteen")),
            None,
        );
        let saved = preview.edit_reading(clear).await.unwrap();
        let mut voice_only = edit(&saved, ReadingGroup::Viewer, None, None);
        voice_only.voice = Some((
            DictionaryTarget::UnboundName("Second".into()),
            Some(DEMO_PRESET_ID.into()),
        ));
        preview.edit_reading(voice_only).await.unwrap();
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        assert!(store.load_rules().unwrap().user_words.is_empty());
        let records = store.binding_records().unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(viewer_record(&records, None, "C16").unwrap().id, id);
        assert_eq!(
            viewer_record(&records, None, "Second")
                .unwrap()
                .binding
                .preset_id,
            DEMO_PRESET_ID
        );
    }

    #[tokio::test]
    async fn edits_are_scoped_atomic_ordered_and_checked_by_existing_rules() {
        let c = OfflinePreview::open().unwrap();
        let initial = c.snapshot_since(None).unwrap();
        let v = c
            .edit_reading(edit(
                &initial,
                ReadingGroup::Word,
                None,
                Some(pair("弹幕", "读音一")),
            ))
            .await
            .unwrap();
        let z = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Word,
                None,
                Some(pair("新", "读音二")),
            ))
            .await
            .unwrap();
        assert_eq!(z["rules"]["message_words"][0]["from"], "新");
        assert!(
            c.edit_reading(edit(
                &v,
                ReadingGroup::Word,
                Some(pair("弹幕", "读音一")),
                None
            ))
            .await
            .is_err()
        );
        let v = c
            .edit_reading(edit(
                &z,
                ReadingGroup::Word,
                Some(pair("弹幕", "读音一")),
                Some(pair("新", "合并读法")),
            ))
            .await
            .unwrap();
        assert_eq!(
            v["rules"]["message_words"],
            json!([{"from":"新","to":"合并读法"}])
        );
        assert_eq!(v["rules"]["templates"], initial["rules"]["templates"]);
        assert_eq!(v["rules"]["sounds"], initial["rules"]["sounds"]);
        let old = c.snapshot_since(None).unwrap();
        assert!(
            c.edit_reading(edit(
                &old,
                ReadingGroup::Word,
                None,
                Some(pair("超长", &"x".repeat(100_000)))
            ))
            .await
            .is_err()
        );
        let restored = c.snapshot_since(None).unwrap();
        assert_eq!(restored["rules"], old["rules"]);
        let gone = c
            .edit_reading(edit(
                &restored,
                ReadingGroup::Word,
                Some(pair("新", "合并读法")),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(gone["rules"]["message_words"], json!([]));
    }
    #[tokio::test]
    async fn removing_a_viewer_reading_does_not_remove_other_groups_or_bindings() {
        let c = OfflinePreview::open().unwrap();
        let first = c.snapshot_since(None).unwrap();
        let v = c
            .edit_reading(edit(
                &first,
                ReadingGroup::Viewer,
                None,
                Some(pair("虚构观众", "合成读法")),
            ))
            .await
            .unwrap();
        let v = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Emote,
                None,
                Some(pair("[示例]", "虚构")),
            ))
            .await
            .unwrap();
        let v = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Viewer,
                Some(pair("虚构观众", "合成读法")),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(v["rules"]["user_words"], json!([]));
        assert_eq!(v["rules"]["emote_words"][0]["to"], "虚构");
        assert_eq!(v["bindings"], first["bindings"]);
    }
    #[tokio::test]
    async fn rename_collision_before_original_uses_legacy_splice_index() {
        let c = OfflinePreview::open().unwrap();
        let mut s = c.snapshot_since(None).unwrap();
        for key in ["d", "c", "b", "a"] {
            s = c
                .edit_reading(edit(&s, ReadingGroup::Word, None, Some(pair(key, key))))
                .await
                .unwrap();
        }
        // JS: at=2; filter deletes a/c leaving [b,d]; splice(min(2,2),0,a).
        let s = c
            .edit_reading(edit(
                &s,
                ReadingGroup::Word,
                Some(pair("c", "c")),
                Some(pair("a", "renamed")),
            ))
            .await
            .unwrap();
        let rows = s["rules"]["message_words"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| r["from"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["b", "d", "a"]
        );
    }
}
