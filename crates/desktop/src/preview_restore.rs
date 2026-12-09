//! Two-step restore into the temporary offline profile.
use super::{ConfigurationExport, Controller};
use crate::OfflinePreview;
use serde_json::Value;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BACKUP_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreSummary {
    pub format: u32,
    pub connections: usize,
    pub presets: usize,
    pub bindings: usize,
}

pub struct PreparedRestore {
    profile: PathBuf,
    revision: u64,
    backup: ConfigurationExport,
}

impl PreparedRestore {
    pub fn summary(&self) -> RestoreSummary {
        RestoreSummary {
            format: self.backup.format_version,
            connections: self.backup.connections.len(),
            presets: self.backup.presets.len(),
            bindings: self.backup.bindings.len(),
        }
    }
}

fn require_revision(state: &Controller, revision: u64) -> Result<(), String> {
    if !state.isolated_preview
        || !state.network_disabled
        || state.shutdown.is_cancelled()
        || state.reconfiguring
        || state.connecting
        || state.live.is_some()
        || state.scheduler.is_some()
        || state.audio.is_some()
    {
        return Err("只能在未接收或播放的隔离预览中恢复配置".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("配置已更新，请重新选择备份".into());
    }
    Ok(())
}

impl OfflinePreview {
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
            profile: self._profile.path().to_owned(),
            revision,
            backup,
        })
    }

    pub async fn restore_prepared(&self, prepared: PreparedRestore) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        if prepared.profile != self._profile.path() {
            return Err("备份确认不属于当前预览档案".into());
        }
        {
            let mut state = self.app.lock()?;
            require_revision(&state, prepared.revision)?;
            // Storage checks the complete import transaction against the current
            // database, including managed sound IDs. Keep backup contents out of errors.
            state
                .restore_configuration(&prepared.backup)
                .map_err(|_| "恢复失败，请检查备份内容与所需音效素材")?;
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
        assert_eq!(prepared.summary().connections, connections.len());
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
