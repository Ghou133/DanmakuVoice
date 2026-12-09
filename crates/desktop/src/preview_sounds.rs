//! Keyword sound settings backed by the real temporary profile.
use super::display;
use crate::OfflinePreview;
pub use danmakuvoice_engine::rules::SoundRule;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn check_source(source: &Path) -> Result<(), String> {
    if !source.is_absolute() || !source.is_file() {
        return Err("请选择有效的音效文件".into());
    }
    Ok(())
}

pub struct SoundEdit {
    pub revision: u64,
    pub change: SoundChange,
}

pub enum SoundChange {
    Import(PathBuf),
    Replace { id: String, source: PathBuf },
    DeleteAsset(String),
    SaveRule { row: Option<usize>, rule: SoundRule },
    RemoveRule(usize),
}

impl OfflinePreview {
    pub async fn edit_sounds(&self, edit: SoundEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("关键词音效设置需要正在运行的隔离离线档案".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("关键词音效设置已更新，请重读后重试".into());
            }
            match edit.change {
                SoundChange::Import(source) => {
                    check_source(&source)?;
                    let name = source
                        .file_stem()
                        .and_then(|name| name.to_str())
                        .filter(|name| !name.trim().is_empty())
                        .ok_or("音效文件名无效")?;
                    state.store.import_asset(&source, name).map_err(display)?;
                }
                SoundChange::Replace { id, source } => {
                    check_source(&source)?;
                    state.store.replace_asset(&id, &source).map_err(display)?;
                }
                SoundChange::DeleteAsset(id) => state.store.delete_asset(&id).map_err(display)?,
                SoundChange::SaveRule { row, mut rule } => {
                    rule.trigger = rule.trigger.trim().to_owned();
                    let mut rules = state.store.load_rules().map_err(display)?;
                    if let Some(index) = row {
                        let slot = rules.sounds.get_mut(index).ok_or("关键词音效规则不存在")?;
                        *slot = rule;
                    } else {
                        rules.sounds.push(rule);
                    }
                    state.store.save_rules(&rules).map_err(display)?;
                }
                SoundChange::RemoveRule(index) => {
                    let mut rules = state.store.load_rules().map_err(display)?;
                    if index >= rules.sounds.len() {
                        return Err("关键词音效规则不存在".into());
                    }
                    rules.sounds.remove(index);
                    state.store.save_rules(&rules).map_err(display)?;
                }
            }
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice_engine::{model::LiveEvent, rules::PlanPart, storage::DataStore};

    #[tokio::test]
    async fn managed_sound_settings_keep_legacy_rule_and_file_lifetimes() {
        let preview = OfflinePreview::open().unwrap();
        let source = tempfile::tempdir().unwrap();
        let first = source.path().join("水花.wav");
        let replacement = source.path().join("替换.mp3");
        // Storage is format-preserving. Decoder fixtures are exercised in the engine.
        std::fs::write(&first, b"original fixture").unwrap();
        std::fs::write(&replacement, b"replacement fixture").unwrap();
        let rev = |snapshot: &Value| snapshot["config_revision"].as_u64().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let edit = |snapshot: &Value, change| SoundEdit {
            revision: rev(snapshot),
            change,
        };
        let imported = preview
            .edit_sounds(edit(&before, SoundChange::Import(first.clone())))
            .await
            .unwrap();
        assert_eq!(imported["assets"][0]["name"], "水花");
        let id = imported["assets"][0]["id"].as_str().unwrap().to_owned();
        assert!(
            preview
                .edit_sounds(edit(&before, SoundChange::Import(first)))
                .await
                .is_err()
        );
        let rule = SoundRule {
            trigger: "水花".into(),
            asset_id: id.clone(),
        };
        let bound = preview
            .edit_sounds(edit(
                &imported,
                SoundChange::SaveRule {
                    row: None,
                    rule: rule.clone(),
                },
            ))
            .await
            .unwrap();
        let old_path = preview.app.lock().unwrap().store.asset_path(&id).unwrap();
        assert!(
            preview
                .edit_sounds(edit(&bound, SoundChange::DeleteAsset(id.clone())))
                .await
                .is_err()
        );
        let wrong = SoundRule {
            trigger: "改词".into(),
            asset_id: "missing".into(),
        };
        assert!(
            preview
                .edit_sounds(edit(
                    &bound,
                    SoundChange::SaveRule {
                        row: Some(0),
                        rule: wrong
                    }
                ))
                .await
                .is_err()
        );
        assert_eq!(preview.snapshot_since(None).unwrap(), bound);
        let replaced = preview
            .edit_sounds(edit(
                &bound,
                SoundChange::Replace {
                    id: id.clone(),
                    source: replacement,
                },
            ))
            .await
            .unwrap();
        assert_eq!(replaced["assets"][0]["id"], id);
        assert_eq!(replaced["rules"], bound["rules"]);
        let new_path = preview.app.lock().unwrap().store.asset_path(&id).unwrap();
        assert_ne!(old_path, new_path);
        assert_eq!(std::fs::read(&old_path).unwrap(), b"original fixture");
        let data = preview._profile.path().to_owned();
        {
            let db = DataStore::open(&data).unwrap();
            let stored = db.load_rules().unwrap();
            assert_eq!(stored.sounds, [rule]);
            let plan = stored
                .preview(&LiveEvent::danmaku(1, None, "观众", "水花"), &[], &[])
                .unwrap();
            assert!(plan.parts.contains(&PlanPart::Sound {
                trigger: "水花".into(),
                asset_id: id.clone()
            }));
        }
        let unbound = preview
            .edit_sounds(edit(&replaced, SoundChange::RemoveRule(0)))
            .await
            .unwrap();
        assert_eq!(unbound["rules"], before["rules"]);
        assert_eq!(unbound["assets"], replaced["assets"]);
        let deleted = preview
            .edit_sounds(edit(&unbound, SoundChange::DeleteAsset(id)))
            .await
            .unwrap();
        assert_eq!(deleted["assets"], before["assets"]);
        assert_eq!(deleted["queue"], before["queue"]);
        assert_eq!(std::fs::read(&new_path).unwrap(), b"replacement fixture");
        assert!(old_path.is_file());
        drop(preview);
        assert!(!data.exists());
    }
}
