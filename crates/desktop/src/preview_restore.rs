//! Two-step restore into the temporary offline profile.
use super::{ConfigurationExport, Controller};
use crate::OfflinePreview;
use danmakuvoice_engine::{legacy, migration};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

const MAX_BACKUP_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreSummary {
    pub format: u32,
    pub connections: usize,
    pub presets: usize,
    pub bindings: usize,
}

pub struct PreparedRestore {
    instance_id: uuid::Uuid,
    revision: u64,
    source: ReviewedSource,
    rule_changes: Vec<String>,
    live_conflict: Option<String>,
}

enum ReviewedSource {
    Backup(ConfigurationExport),
    Legacy(
        std::path::PathBuf,
        legacy::LegacyPreview,
        migration::LegacyImportOptions,
    ),
}

impl PreparedRestore {
    pub fn existing_settings(&self) -> (&[String], Option<&str>) {
        (&self.rule_changes, self.live_conflict.as_deref())
    }
    pub fn legacy_selection(
        &mut self,
    ) -> Option<(&legacy::LegacyPreview, &mut migration::LegacyImportOptions)> {
        match &mut self.source {
            ReviewedSource::Legacy(_, review, options) => Some((review, options)),
            _ => None,
        }
    }

    pub fn summary(&self) -> Option<RestoreSummary> {
        let ReviewedSource::Backup(backup) = &self.source else {
            return None;
        };
        Some(RestoreSummary {
            format: backup.format_version,
            connections: backup.connections.len(),
            presets: backup.presets.len(),
            bindings: backup.bindings.len(),
        })
    }
}

fn require_revision(state: &Controller, revision: u64) -> Result<(), String> {
    if !state.isolated_preview
        || !state.network_disabled
        || state.shutdown.is_cancelled()
        || state.reconfiguring
        || state.connecting
        || state.audition_starting
        || state.live.is_some()
        || state.stopping
        || state.scheduler.as_ref().is_some_and(|scheduler| {
            let updates = scheduler.state();
            let queue = updates.borrow();
            queue.current.is_some() || !queue.pending.is_empty()
        })
        || state
            .audio
            .as_ref()
            .is_some_and(|audio| audio.writer.queued_samples() > 0)
    {
        return Err("只能在未接收或播放的隔离预览中恢复配置".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("配置已更新，请重新选择备份".into());
    }
    Ok(())
}

impl OfflinePreview {
    pub async fn prepare_legacy_import(
        &self,
        revision: u64,
        path: &Path,
    ) -> Result<PreparedRestore, String> {
        let _serialize = self.changes.lock().await;
        require_revision(&*self.app.lock()?, revision)?;
        #[cfg(windows)]
        if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err("请选择本机旧版配置文件".into());
        }
        if !path.is_absolute() || !path.is_file() {
            return Err("请选择旧版配置文件".into());
        }
        let review = legacy::preview_legacy_config_file(path).map_err(|_| "无法预览旧版配置")?;
        if review
            .warnings
            .iter()
            .any(|warning| warning.path == "format_version")
        {
            return Err("本版配置请使用备份恢复".into());
        }
        let state = self.app.lock()?;
        require_revision(&state, revision)?;
        let current = state.store.load_rules().map_err(|_| "无法读取现有规则")?;
        let mut rule_changes = Vec::new();
        if current != Default::default() {
            let old = serde_json::to_value(current).map_err(|_| "无法比较规则")?;
            let new = serde_json::to_value(&review.rules).map_err(|_| "无法比较规则")?;
            if let Some(fields) = old.as_object() {
                rule_changes.extend(fields.keys().filter(|key| old[*key] != new[*key]).cloned());
            }
            if rule_changes.is_empty() {
                rule_changes.push("rules".into());
            }
        }
        let live = state
            .store
            .load_live_settings()
            .map_err(|_| "无法读取直播设置")?;
        let live_conflict = (live != Default::default()).then(|| {
            let room = |value: Option<u64>| value.map_or_else(|| "—".into(), |id| id.to_string());
            format!(
                "{} → {} · {} ({}/{}/{} s) → {} ({}/{}/{} s)",
                room(live.room_id),
                room(review.room_id),
                live.gift_merge.enabled,
                live.gift_merge.initial_seconds,
                live.gift_merge.increment_seconds,
                live.gift_merge.maximum_seconds,
                review.gift_merge.enabled,
                review.gift_merge.initial_seconds,
                review.gift_merge.increment_seconds,
                review.gift_merge.maximum_seconds
            )
        });
        Ok(PreparedRestore {
            instance_id: self.instance_id,
            revision,
            source: ReviewedSource::Legacy(path.into(), review, Default::default()),
            rule_changes,
            live_conflict,
        })
    }

    pub async fn prepare_restore(
        &self,
        revision: u64,
        path: &Path,
    ) -> Result<PreparedRestore, String> {
        let _serialize = self.changes.lock().await;
        {
            let state = self.app.lock()?;
            require_revision(&state, revision)?;
        }
        if !path.is_absolute() || !path.is_file() {
            return Err("请选择有效的配置备份文件".into());
        }
        let input = File::open(path).map_err(|_| "无法打开配置备份")?;
        let mut bytes = Vec::new();
        input
            .take(MAX_BACKUP_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "无法读取配置备份")?;
        if bytes.len() as u64 > MAX_BACKUP_BYTES {
            return Err("配置备份超过 16 MiB 限制".into());
        }
        let backup: ConfigurationExport =
            serde_json::from_slice(&bytes).map_err(|_| "配置备份格式无效")?;
        if !(1..=4).contains(&backup.format_version) {
            return Err("配置备份版本不受支持".into());
        }
        Ok(PreparedRestore {
            instance_id: self.instance_id,
            revision,
            source: ReviewedSource::Backup(backup),
            rule_changes: Vec::new(),
            live_conflict: None,
        })
    }

    pub async fn restore_prepared(&self, prepared: PreparedRestore) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        if prepared.instance_id != self.instance_id {
            return Err("备份确认不属于当前预览档案".into());
        }
        {
            let mut state = self.app.lock()?;
            require_revision(&state, prepared.revision)?;
            // Storage checks the complete import transaction against the current
            // database, including managed sound IDs. Keep backup contents out of errors.
            match prepared.source {
                ReviewedSource::Backup(backup) => {
                    state
                        .restore_configuration(&backup)
                        .map_err(|_| "恢复失败，请检查备份内容与所需音效素材")?;
                }
                ReviewedSource::Legacy(path, review, options) => {
                    if !(options.import_rules
                        || options.import_connections
                        || options.import_live_settings
                        || options.import_pending_bindings)
                    {
                        return Err("请先选择要导入的项目".into());
                    }
                    migration::apply_confirmed_legacy_import_with_finalize(
                        &mut state.store,
                        &path,
                        &review,
                        &options,
                        |store| Controller::ensure_first_default_in(store, None),
                    )
                    .map_err(|_| "旧版导入失败，请重新核对文件、选择和现有设置")?;
                    state.config_snapshot = None;
                }
            }
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PreviewAction;
    use danmakuvoice_engine::storage::DataStore;
    use serde_json::json;
    use std::fs;

    fn revision(preview: &OfflinePreview) -> u64 {
        preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap()
    }

    #[tokio::test]
    async fn legacy_review_is_opt_in_and_rechecks_selected_source() {
        let preview = OfflinePreview::open().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("config.json");
        let write =
            |room| fs::write(&source, json!({"BiliService":{"RoomId":room}}).to_string()).unwrap();
        write(42);
        let rev = revision(&preview);
        let prepare = || preview.prepare_legacy_import(rev, &source);
        drop(prepare().await.unwrap());
        assert!(
            preview
                .restore_prepared(prepare().await.unwrap())
                .await
                .is_err()
        );
        let room = || {
            preview
                .app
                .lock()
                .unwrap()
                .store
                .load_live_settings()
                .unwrap()
                .room_id
        };
        let original = room();
        let mut stale = prepare().await.unwrap();
        stale.legacy_selection().unwrap().1.import_live_settings = true;
        write(43);
        assert!(preview.restore_prepared(stale).await.is_err());
        assert_eq!(room(), original);
        let mut ready = prepare().await.unwrap();
        ready.legacy_selection().unwrap().1.import_live_settings = true;
        preview.restore_prepared(ready).await.unwrap();
        assert_eq!(room(), Some(43));
        write(44);
        let next = revision(&preview);
        let mut conflict = preview.prepare_legacy_import(next, &source).await.unwrap();
        assert!(conflict.existing_settings().1.is_some());
        conflict.legacy_selection().unwrap().1.import_live_settings = true;
        assert!(preview.restore_prepared(conflict).await.is_err());
        assert_eq!(room(), Some(43));
        let mut accepted = preview.prepare_legacy_import(next, &source).await.unwrap();
        let (_, options) = accepted.legacy_selection().unwrap();
        options.import_live_settings = true;
        options.replace_existing_live_settings = true;
        preview.restore_prepared(accepted).await.unwrap();
        assert_eq!(room(), Some(44));
        let backup = preview.export_configuration_preview().await.unwrap();
        assert!(
            preview
                .prepare_legacy_import(revision(&preview), backup.path())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn restore_checks_playback_activity_at_review_and_confirmation() {
        use danmakuvoice_engine::{
            audio::AudioWriter,
            playback::{PlaybackExecutor, PreparedPlayback},
            scheduler::{self, JobOrigin},
        };
        use std::{sync::Arc, time::Duration};

        let preview = OfflinePreview::open().unwrap();
        let file = preview.export_configuration_preview().await.unwrap();
        let rev = revision(&preview);
        let reviewed = preview.prepare_restore(rev, file.path()).await.unwrap();
        let pcm = AudioWriter::memory_fixture(48_000, 65_536);
        // This test needs real, audible PCM in the in-memory writer. Spawning
        // the embedded Windows PE on Linux completes the job with a decode
        // error before the restore checks, so the test never exercises them.
        #[cfg(target_os = "linux")]
        let ffmpeg = std::path::PathBuf::from("/usr/bin/ffmpeg");
        #[cfg(not(target_os = "linux"))]
        let ffmpeg = crate::embedded_ffmpeg::ensure(preview._profile.path()).unwrap();
        let actor = scheduler::spawn(Arc::new(
            PlaybackExecutor::new(pcm.clone(), &ffmpeg).unwrap(),
        ));
        preview.app.lock().unwrap().scheduler = Some(actor.clone());
        actor.start().await.unwrap();
        let (sample, plan) = PreparedPlayback::output_test();
        actor
            .submit_prepared(sample, JobOrigin::Audition, plan)
            .await
            .unwrap();

        assert!(preview.prepare_restore(rev, file.path()).await.is_err());
        assert!(preview.restore_prepared(reviewed).await.is_err());

        let mut heard = false;
        let updates = actor.state();
        tokio::time::timeout(Duration::from_secs(5), async {
            while updates.borrow().current.is_some() {
                let mut frame = vec![0.; pcm.queued_samples()];
                if !frame.is_empty() {
                    pcm.fill_fixture_output(&mut frame);
                    heard |= frame.iter().any(|s| s.abs() > 0.001);
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert!(heard);
        let reviewed = preview
            .prepare_restore(revision(&preview), file.path())
            .await
            .unwrap();
        preview.restore_prepared(reviewed).await.unwrap();
    }

    #[tokio::test]
    async fn confirmation_applies_the_reviewed_bytes_and_rolls_back_failed_imports() {
        let preview = OfflinePreview::open().unwrap();
        let file = preview.export_configuration_preview().await.unwrap();
        let mut fixture: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        let mut connections = fixture["connections"].as_array().unwrap().clone();
        connections.push(json!({
            "id":"restore-fixture", "name":"reviewed", "has_credential":true,
            "settings":{"provider":"fish_audio", "timeout_secs":30}
        }));
        fixture["connections"] = json!(connections);
        fixture["credentials"] = json!({"restore-fixture":"synthetic-only"});
        let reviewed = serde_json::to_vec(&fixture).unwrap();
        fs::write(file.path(), &reviewed).unwrap();
        let start = revision(&preview);
        let prepared = preview.prepare_restore(start, file.path()).await.unwrap();
        assert_eq!(prepared.summary().unwrap().connections, connections.len());
        let read = || DataStore::open(preview._profile.path()).unwrap();
        assert!(
            !read()
                .connections()
                .unwrap()
                .iter()
                .any(|c| c.id == "restore-fixture")
        );
        fs::write(file.path(), b"changed after review").unwrap();
        preview.restore_prepared(prepared).await.unwrap();
        let connection = || {
            read()
                .connections()
                .unwrap()
                .into_iter()
                .find(|c| c.id == "restore-fixture")
                .unwrap()
        };
        assert_eq!(connection().name, "reviewed");
        assert!(!connection().has_credential);
        assert!(
            read()
                .connection_credential("restore-fixture")
                .unwrap()
                .is_none()
        );
        assert!(
            fs::read_dir(preview._profile.path().join("backups"))
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "sqlite3"))
        );
        let current = revision(&preview);
        assert_ne!(current, start);
        fixture["connections"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["name"] = json!("rollback");
        fixture["rules"]["sounds"] = json!([{"trigger":"fixture", "asset_id":"missing"}]);
        fs::write(file.path(), serde_json::to_vec(&fixture).unwrap()).unwrap();
        let broken = preview.prepare_restore(current, file.path()).await.unwrap();
        assert!(preview.restore_prepared(broken).await.is_err());
        assert_eq!(connection().name, "reviewed");
        assert_eq!(revision(&preview), current);
    }

    #[tokio::test]
    async fn stale_and_foreign_confirmations_leave_the_target_alone() {
        let preview = OfflinePreview::open().unwrap();
        let other = OfflinePreview::open().unwrap();
        let file = preview.export_configuration_preview().await.unwrap();
        let start = revision(&preview);
        let stale = preview.prepare_restore(start, file.path()).await.unwrap();
        let foreign = preview.prepare_restore(start, file.path()).await.unwrap();
        let before = other.snapshot_since(None).unwrap();
        assert!(other.restore_prepared(foreign).await.is_err());
        assert_eq!(other.snapshot_since(None).unwrap(), before);
        preview
            .apply(PreviewAction::VolumePercent(23))
            .await
            .unwrap();
        let changed = preview.snapshot_since(None).unwrap();
        assert!(preview.restore_prepared(stale).await.is_err());
        assert!(preview.prepare_restore(start, file.path()).await.is_err());
        assert_eq!(preview.snapshot_since(None).unwrap(), changed);
    }
}
