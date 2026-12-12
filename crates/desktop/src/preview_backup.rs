//! Credential-free v4 configuration export to a selected file or a scoped test receipt.
use super::OfflinePreview;
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, TempDir};

const FILE_NAME: &str = "danmakuvoice-backup.json";

/// Owns a temporary backup. Dropping the receipt removes its private directory
/// and file, subject to normal OS filesystem semantics. The path is never a
/// production configuration path and the export is not a database copy.
#[must_use = "dropping the receipt removes the temporary backup"]
pub struct PreviewBackup {
    path: PathBuf,
    bytes: u64,
    _directory: TempDir,
}

impl PreviewBackup {
    /// This path is valid only while the receipt is held. Do not persist it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn size_bytes(&self) -> u64 {
        self.bytes
    }

    fn write(directory: TempDir, data: &[u8]) -> io::Result<Self> {
        let path = directory.path().join(FILE_NAME);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(Self {
            path,
            bytes: data.len() as u64,
            _directory: directory,
        })
    }
}

impl OfflinePreview {
    /// Atomically publish a new v4 backup without overwriting an existing file.
    pub async fn export_configuration_to(&self, path: &Path) -> Result<u64, String> {
        if !path.is_absolute() {
            return Err("请选择完整的备份路径".into());
        }
        let parent = path.parent().ok_or("备份路径无效")?;
        let bytes = {
            let _guard = self.changes.lock().await;
            self.app.configuration_export_bytes()?
        };
        let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        staged
            .write_all(&bytes)
            .and_then(|_| staged.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        staged
            .persist_noclobber(path)
            .map_err(|e| e.error.to_string())?;
        Ok(bytes.len() as u64)
    }

    /// Export only the current preview's ordinary v4 backup. No input path,
    /// generic IPC dispatch, profile migration, or restore is exposed.
    pub async fn export_configuration_preview(&self) -> Result<PreviewBackup, String> {
        let data = {
            let _serialize = self.changes.lock().await;
            self.app
                .configuration_export_bytes()
                .map_err(|_| "无法生成隔离预览配置备份".to_owned())?
        };
        let directory = Builder::new()
            .prefix("danmakuvoice-preview-backup-")
            .tempdir()
            .map_err(|_| "无法创建隔离预览备份目录".to_owned())?;
        PreviewBackup::write(directory, &data).map_err(|_| "无法写入隔离预览备份".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_readings::{ReadingEdit, ReadingGroup, ReadingPair};
    use crate::{AppearancePreference, PreviewAction};
    use danmakuvoice_engine::storage::ConfigurationExport;
    use serde_json::{Value, json};
    use std::fs;

    fn read(backup: &PreviewBackup) -> (Vec<u8>, Value) {
        let data = fs::read(backup.path()).unwrap();
        assert_eq!(data.len() as u64, backup.size_bytes());
        let export: ConfigurationExport = serde_json::from_slice(&data).unwrap();
        assert_eq!(export.format_version, 4);
        assert!(export.connections.iter().all(|c| !c.has_credential));
        let json: Value = serde_json::from_slice(&data).unwrap();
        (data, json)
    }

    #[tokio::test]
    async fn export_uses_legacy_v4_bytes_without_mutating_status_or_configuration() {
        let a = OfflinePreview::open().unwrap();
        a.apply(PreviewAction::Appearance(AppearancePreference::Dark))
            .await
            .unwrap();
        let start = a.snapshot_since(None).unwrap();
        a.edit_reading(ReadingEdit {
            viewer_id: None,
            voice: None,
            revision: start["config_revision"].as_u64().unwrap(),
            group: ReadingGroup::Word,
            original: None,
            replacement: Some(ReadingPair {
                from: "preview export synthetic".into(),
                to: "测试发音".into(),
            }),
        })
        .await
        .unwrap();

        // Exercise preexisting error-status preservation with no I/O or
        // provider command. The user’s normal export dispatcher clears status.
        assert!(
            a.app
                .dispatch("preview.test.invalid", json!({}))
                .await
                .is_err()
        );
        let before = a.snapshot_since(None).unwrap();
        assert_eq!(before["status"]["error"], true);
        let backup = a.export_configuration_preview().await.unwrap();
        let (bytes, export) = read(&backup);
        assert_eq!(bytes, a.app.configuration_export_bytes().unwrap());
        assert_eq!(backup.path().file_name().unwrap(), FILE_NAME);
        assert!(!backup.path().starts_with(a._profile.path()));
        assert_eq!(
            export["rules"]["message_words"],
            before["rules"]["message_words"]
        );
        assert_eq!(
            export["rules"]["message_words"][0],
            json!({"from":"preview export synthetic","to":"测试发音"})
        );
        // Preferences, account status, overlays, actual credential bytes and
        // history are not members of the legacy ordinary export contract.
        for forbidden in [
            "preferences",
            "account",
            "qr",
            "live_history",
            "obs",
            "overlay",
            "credentials",
            "assets",
            "data_dir",
        ] {
            assert!(
                export.get(forbidden).is_none(),
                "unexpected field: {forbidden}"
            );
        }
        assert_eq!(a.snapshot_since(None).unwrap(), before);

        let b = OfflinePreview::open().unwrap();
        let b_backup = b.export_configuration_preview().await.unwrap();
        let (_, independent) = read(&b_backup);
        assert_ne!(backup.path(), b_backup.path());
        assert_ne!(
            export["rules"]["message_words"],
            independent["rules"]["message_words"]
        );
        assert_eq!(independent["rules"]["message_words"], json!([]));
    }

    #[tokio::test]
    async fn receipts_do_not_overwrite_one_another_and_drop_cleans_only_their_file() {
        let preview = OfflinePreview::open().unwrap();
        let first = preview.export_configuration_preview().await.unwrap();
        let second = preview.export_configuration_preview().await.unwrap();
        let first_path = first.path().to_path_buf();
        let second_path = second.path().to_path_buf();
        assert_ne!(first_path, second_path);
        assert_eq!(read(&first).0, read(&second).0);

        drop(first);
        assert!(!first_path.parent().unwrap().exists());
        assert!(second_path.is_file());
        assert!(preview._profile.path().is_dir());
        drop(second);
        assert!(!second_path.parent().unwrap().exists());
        assert!(preview._profile.path().is_dir());
    }

    #[test]
    fn existing_target_fails_closed_and_releases_the_private_directory() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_path_buf();
        fs::write(path.join(FILE_NAME), b"synthetic existing fixture").unwrap();
        let Err(error) = PreviewBackup::write(directory, b"other bytes") else {
            panic!("existing file should never be overwritten");
        };
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(!path.exists());
    }
}
