//! One-step undo for edits in the rule drawer. A receipt is private to the
//! controller that produced it. There are no file, credential or profile paths
//! in the receipt and no facility to deserialize or apply arbitrary snapshots.
use super::display;
use crate::OfflinePreview;
use crate::preview_rule_toggles::{GiftMergeSettings, RulePanelAction};
use crate::preview_sounds::{SoundChange, SoundEdit};
use danmakuvoice_engine::rules::{EventRules, EventTemplates, SoundRule};
use serde_json::Value;
use std::sync::Arc;

pub enum RuleChange {
    Panel(RulePanelAction),
    Sound(SoundEdit),
    Reset(u64),
    Undo(Arc<RuleUndo>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleArea {
    Events,
    Template,
    Group,
    Sounds,
    Reset,
}

pub struct RuleUndo {
    owner: uuid::Uuid,
    revision: u64,
    area: RuleArea,
    events: EventRules,
    templates: EventTemplates,
    sounds: Vec<SoundRule>,
    group: GiftMergeSettings,
}

impl RuleUndo {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn area(&self) -> RuleArea {
        self.area
    }
}

impl OfflinePreview {
    /// Narrow writes leave the cached revision intact on failure. The generic
    /// dispatcher must invalidate it even on error for commands with multiple
    /// independent side effects. These edits each have one SQLite commit.
    /// Called while holding the profile's change lock.
    pub(crate) fn commit_native_rule_edit(
        &self,
        revision: u64,
        write: impl FnOnce(&mut danmakuvoice_engine::storage::DataStore) -> Result<(), String>,
    ) -> Result<Value, String> {
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview
                || !state.network_disabled
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision
            {
                return Err("播报规则已更新，请核对当前设置后重试".into());
            }
            write(&mut state.store)?;
            state.config_snapshot = None;
            state.status.clear();
            state.status_error = false;
        }
        self.app.snapshot()
    }

    /// The original mutation still owns validation and the lock around the write.
    /// It must accept the very same revision as the preimage. Interleaved edits
    /// therefore fail the original CAS or invalidate the undo receipt.
    pub async fn change_rules(
        &self,
        change: RuleChange,
    ) -> Result<(Value, Option<Arc<RuleUndo>>), String> {
        let (revision, area) = match &change {
            RuleChange::Panel(RulePanelAction::Events(edit)) => {
                let template = edit.danmaku_template.is_some()
                    || edit.gift_template.is_some()
                    || edit.super_chat_template.is_some()
                    || edit.guard_template.is_some()
                    || edit.entry_template.is_some();
                (
                    edit.revision,
                    if template {
                        RuleArea::Template
                    } else {
                        RuleArea::Events
                    },
                )
            }
            RuleChange::Panel(RulePanelAction::GiftGroup(edit)) => (edit.revision, RuleArea::Group),
            RuleChange::Sound(edit)
                if matches!(
                    edit.change,
                    SoundChange::SaveRule { .. } | SoundChange::RemoveRule(_)
                ) =>
            {
                (edit.revision, RuleArea::Sounds)
            }
            RuleChange::Sound(_) => {
                // Importing, replacing or deleting a managed file is not a rule edit.
                let RuleChange::Sound(edit) = change else {
                    unreachable!()
                };
                return self.edit_sounds(edit).await.map(|view| (view, None));
            }
            RuleChange::Reset(rev) => (*rev, RuleArea::Reset),
            RuleChange::Undo(receipt) => {
                return self.undo_rules(receipt).await.map(|view| (view, None));
            }
        };
        let undo = {
            let state = self.app.lock()?;
            if !state.isolated_preview
                || !state.network_disabled
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision
            {
                return Err("播报规则已更新，请核对当前设置后重试".into());
            }
            let rules = state.store.load_rules().map_err(display)?;
            let group = state
                .store
                .load_live_settings()
                .map_err(display)?
                .gift_merge;
            RuleUndo {
                owner: self.instance_id,
                revision: revision.wrapping_add(1),
                area,
                events: rules.events,
                templates: rules.templates,
                sounds: rules.sounds,
                group,
            }
        };
        let result = match change {
            RuleChange::Panel(edit) => self.edit_rule_panel(edit).await,
            RuleChange::Sound(edit) => self.edit_sounds(edit).await,
            RuleChange::Reset(revision) => self.reset_advanced(revision).await,
            RuleChange::Undo(_) => unreachable!(),
        }?;
        let changed = result["config_revision"].as_u64() == Some(undo.revision);
        Ok((result, changed.then(|| Arc::new(undo))))
    }

    async fn undo_rules(&self, before: &RuleUndo) -> Result<Value, String> {
        let _serial = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if self.instance_id != before.owner
                || !state.isolated_preview
                || !state.network_disabled
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != before.revision
            {
                return Err("设置已更新，无法撤销这次修改。".into());
            }
            state
                .store
                .with_savepoint(|store| {
                    if before.area != RuleArea::Group {
                        let mut rules = store.load_rules()?;
                        // Template autosave can also normalize filter_bilibili_emoticons.
                        if matches!(
                            before.area,
                            RuleArea::Events | RuleArea::Template | RuleArea::Reset
                        ) {
                            rules.events = before.events.clone();
                            rules.templates = before.templates.clone();
                        }
                        if matches!(before.area, RuleArea::Sounds | RuleArea::Reset) {
                            rules.sounds = before.sounds.clone();
                        }
                        store.save_rules(&rules)?;
                    }
                    if matches!(before.area, RuleArea::Group | RuleArea::Reset) {
                        let mut live = store.load_live_settings()?;
                        live.gift_merge = before.group.clone();
                        store.save_live_settings(&live)?;
                    }
                    Ok(())
                })
                .map_err(display)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PreviewAction;
    use crate::preview_rule_toggles::{GiftGroupEdit, RulePanelEdit};
    fn rev(v: &Value) -> u64 {
        v["config_revision"].as_u64().unwrap()
    }
    fn write(revision: u64) -> RuleChange {
        RuleChange::Panel(RulePanelAction::Events(RulePanelEdit {
            revision,
            gift_minimum: Some(10.),
            gift_template: Some("谢谢{user_name}的{gift_name}".into()),
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn rule_receipt_cannot_cross_instances_revisions_or_outlive_undo() {
        let a = OfflinePreview::open().unwrap();
        let b = OfflinePreview::open().unwrap();
        let before = a.snapshot_since(None).unwrap();
        let (after, undo) = a.change_rules(write(rev(&before))).await.unwrap();
        let undo = undo.unwrap();
        assert_eq!(after["rules"]["events"]["gift_threshold_yuan"], 10.);
        assert_eq!(undo.area(), RuleArea::Template);
        assert_eq!(undo.revision(), rev(&after));
        let other = b.snapshot_since(None).unwrap();
        let (other, _) = b.change_rules(write(rev(&other))).await.unwrap();
        assert_eq!(rev(&other), rev(&after));
        assert!(b.undo_rules(&undo).await.is_err());
        let restored = a.undo_rules(&undo).await.unwrap();
        assert_eq!(restored["rules"], before["rules"]);
        assert!(a.undo_rules(&undo).await.is_err());
        let (next, undo) = a.change_rules(write(rev(&restored))).await.unwrap();
        assert!(a.change_rules(write(rev(&next))).await.unwrap().1.is_none());
        let later = a.apply(PreviewAction::VolumePercent(32)).await.unwrap();
        assert!(a.undo_rules(&undo.unwrap()).await.is_err());
        assert_eq!(a.snapshot_since(None).unwrap()["rules"], later["rules"]);
    }

    #[tokio::test]
    async fn undo_all_rule_sections_is_atomic_and_retryable_across_database_failures() {
        let root = tempfile::tempdir().unwrap();
        let app = OfflinePreview::open_saved(Some(root.path())).unwrap();
        let start = app.snapshot_since(None).unwrap();
        let file = root.path().join("雨滴.wav");
        std::fs::write(&file, b"storage only").unwrap();
        let (imported, no_undo) = app
            .change_rules(RuleChange::Sound(SoundEdit {
                revision: rev(&start),
                change: SoundChange::Import(file),
            }))
            .await
            .unwrap();
        assert!(no_undo.is_none());
        let id = imported["assets"][0]["id"].as_str().unwrap().to_owned();
        let (bound, receipt) = app
            .change_rules(RuleChange::Sound(SoundEdit {
                revision: rev(&imported),
                change: SoundChange::SaveRule {
                    row: None,
                    rule: SoundRule {
                        asset_id: id,
                        trigger: "下雨".into(),
                    },
                },
            }))
            .await
            .unwrap();
        assert_eq!(receipt.unwrap().area(), RuleArea::Sounds);
        let (_, receipt) = app
            .change_rules(RuleChange::Sound(SoundEdit {
                revision: rev(&bound),
                change: SoundChange::RemoveRule(0),
            }))
            .await
            .unwrap();
        let restored = app.undo_rules(&receipt.unwrap()).await.unwrap();
        assert_eq!(restored["rules"]["sounds"], bound["rules"]["sounds"]);
        let (edited, _) = app.change_rules(write(rev(&restored))).await.unwrap();
        let group = |revision| {
            RuleChange::Panel(RulePanelAction::GiftGroup(GiftGroupEdit {
                revision,
                settings: GiftMergeSettings {
                    enabled: true,
                    initial_seconds: 1.2,
                    increment_seconds: 0.2,
                    maximum_seconds: 3.,
                },
            }))
        };
        let (_, receipt) = app.change_rules(group(rev(&edited))).await.unwrap();
        let ungrouped = app.undo_rules(&receipt.unwrap()).await.unwrap();
        assert_eq!(ungrouped["live_settings"], edited["live_settings"]);
        let (before, _) = app.change_rules(group(rev(&ungrouped))).await.unwrap();
        let (reset, receipt) = app
            .change_rules(RuleChange::Reset(rev(&before)))
            .await
            .unwrap();
        let receipt = receipt.unwrap();
        assert_eq!(reset["rules"]["events"], start["rules"]["events"]);
        assert_eq!(reset["rules"]["sounds"], start["rules"]["sounds"]);
        let path =
            std::path::Path::new(start["data_dir"].as_str().unwrap()).join("danmakuvoice.sqlite3");
        let db = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        db.execute_batch("CREATE TRIGGER block_restore BEFORE UPDATE ON settings WHEN NEW.key='live' BEGIN SELECT RAISE(ABORT,'synthetic write failure'); END;").unwrap();
        assert!(app.undo_rules(&receipt).await.is_err());
        let persisted: String = db
            .query_row("SELECT json FROM settings WHERE key='rules'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&persisted).unwrap()["sounds"],
            reset["rules"]["sounds"]
        );
        assert_eq!(rev(&app.snapshot_since(None).unwrap()), rev(&reset));
        db.execute_batch("DROP TRIGGER block_restore").unwrap();
        let done = app.undo_rules(&receipt).await.unwrap();
        assert_eq!(done["rules"], before["rules"]);
        assert_eq!(done["live_settings"], before["live_settings"]);
        drop(db);
        drop(app);
        let reopened = OfflinePreview::open_saved(Some(root.path()))
            .unwrap()
            .snapshot_since(None)
            .unwrap();
        for key in ["rules", "assets", "live_settings"] {
            assert_eq!(reopened[key], before[key]);
        }
    }
}
