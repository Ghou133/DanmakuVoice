//! The saved internal profile uses its own marked directory under an explicit
//! parent (portable desktop) or Windows LocalAppData (legacy explicit mode).
//! Preview, QA and login-trial paths continue to allocate temporary profiles.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) mod migration;

const DIRECTORY: &str = "DanmakuVoice-native-internal";
const OWNER: &str = ".danmakuvoice-native-profile";
const SIGNATURE: &[u8] = b"DanmakuVoice native internal profile v1\n";

pub(crate) enum Profile {
    Temporary(tempfile::TempDir),
    Saved { path: PathBuf, _owner: File },
}

impl Profile {
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Temporary(dir) => dir.path(),
            Self::Saved { path, .. } => path,
        }
    }

    pub(crate) fn saved(parent: &Path) -> Result<Self, String> {
        let path = parent.join(DIRECTORY);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("无法创建原生试用配置目录".into()),
        }
        let meta = fs::symlink_metadata(&path).map_err(|_| "无法读取原生试用配置目录")?;
        if !crate::embedded_ffmpeg::plain_directory(&meta) {
            return Err("原生试用配置目录已被重定向".into());
        }
        let marker = path.join(OWNER);
        // Claim an empty directory only. Publish the complete marker before
        // another instance can open the store. Never adopt an existing database.
        if fs::read_dir(&path)
            .map_err(|_| "无法检查配置目录")?
            .next()
            .is_none()
        {
            let mut staged =
                tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法准备配置标记")?;
            staged
                .write_all(SIGNATURE)
                .and_then(|()| staged.as_file().sync_all())
                .map_err(|_| "无法写入配置标记")?;
            match staged.persist_noclobber(&marker) {
                Ok(_) => {}
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("无法保存配置标记".into()),
            }
        }
        let meta = fs::symlink_metadata(&marker).map_err(|_| "已有目录不是原生试用配置")?;
        if !crate::embedded_ffmpeg::plain_file(&meta) || meta.len() != SIGNATURE.len() as u64 {
            return Err("原生试用配置标记无效".into());
        }
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .open(marker)
            .map_err(|_| "无法打开原生试用配置标记")?;
        owner
            .try_lock()
            .map_err(|_| "原生试用配置正由其他窗口使用或无法锁定")?;
        let mut bytes = [0; SIGNATURE.len()];
        (&owner)
            .read_exact(&mut bytes)
            .map_err(|_| "无法读取配置标记")?;
        if bytes != SIGNATURE {
            return Err("已有目录不是原生试用配置".into());
        }
        // Check the files opened at startup before handing the directory
        // to SQLite and the shared desktop controller.
        for (name, directory) in [
            ("danmakuvoice.sqlite3", false),
            ("danmakuvoice.sqlite3-wal", false),
            ("danmakuvoice.sqlite3-shm", false),
            ("danmakuvoice.sqlite3-journal", false),
            ("desktop-paths.json", false),
            ("assets", true),
            ("backups", true),
            ("cache", true),
        ] {
            match fs::symlink_metadata(path.join(name)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Ok(m)
                    if if directory {
                        crate::embedded_ffmpeg::plain_directory(&m)
                    } else {
                        crate::embedded_ffmpeg::plain_file(&m)
                    } => {}
                _ => return Err("原生试用配置含重定向或无效文件".into()),
            }
        }
        Ok(Self::Saved {
            path,
            _owner: owner,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_readings::{ReadingEdit, ReadingGroup, ReadingPair};
    use crate::{OfflinePreview, PreviewAction};

    #[test]
    fn saved_account_window_holds_the_writer_during_qr() {
        let parent = tempfile::tempdir().unwrap();
        let saved = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        assert!(saved.app.start_native_bili_qr().is_err());
        drop(saved);
        let account = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let qr = account.account_qr();
        let ticket = qr.start().expect("reserve without network");
        assert!(matches!(
            qr.status(&ticket),
            Some(crate::NativeBiliQrStatus::Preparing)
        ));
        assert!(OfflinePreview::open_saved(Some(parent.path())).is_err());
        assert!(qr.cancel(&ticket));
        assert!(matches!(
            qr.status(&ticket),
            Some(crate::NativeBiliQrStatus::Canceled)
        ));
        drop(account);
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        assert!(reopened.app.native_bili_qr_status(&ticket).is_none());
        assert!(reopened.app.start_native_bili_qr().is_err());
    }

    #[tokio::test]
    async fn saved_native_profile_reopens_settings_and_retires_restore_confirmations() {
        let parent = tempfile::tempdir().unwrap();
        let open = || OfflinePreview::open_saved(Some(parent.path()));
        let first = open().unwrap();
        assert!(open().is_err());
        let state = first.apply(PreviewAction::VolumePercent(37)).await.unwrap();
        first
            .edit_reading(ReadingEdit {
                viewer_id: None,
                voice: None,
                group: ReadingGroup::Word,
                revision: state["config_revision"].as_u64().unwrap(),
                original: None,
                replacement: Some(ReadingPair {
                    from: "Rust".into(),
                    to: "测试".into(),
                }),
            })
            .await
            .unwrap();
        let landed = first
            .apply(PreviewAction::DismissNativeWelcome)
            .await
            .unwrap();
        assert_eq!(landed["onboarding_done"], false);
        let backup = first.export_configuration_preview().await.unwrap();
        drop(first);
        let second = open().unwrap();
        let snapshot = second.snapshot_since(None).unwrap();
        assert_eq!(snapshot["network_disabled"], true);
        assert_eq!(snapshot["onboarding_done"], false);
        assert_eq!(snapshot["preferences"]["native_welcome_dismissed"], true);
        assert_eq!(
            snapshot["preferences"]["master_volume"],
            serde_json::json!(0.37_f32)
        );
        assert_eq!(
            snapshot["rules"]["message_words"],
            serde_json::json!([{"from":"Rust","to":"测试"}])
        );
        let rev = snapshot["config_revision"].as_u64().unwrap();
        let review = second.prepare_restore(rev, backup.path()).await.unwrap();
        drop(second);
        let third = open().unwrap();
        assert_eq!(third.snapshot_since(None).unwrap()["config_revision"], rev);
        assert!(
            third
                .restore_prepared(review)
                .await
                .unwrap_err()
                .contains("不属于")
        );
        assert!(!parent.path().join("DanmakuVoice").exists());
    }

    #[test]
    fn saved_native_profile_refuses_an_unowned_directory_before_opening_sqlite() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join(DIRECTORY);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("sentinel"), b"untouched").unwrap();
        assert!(Profile::saved(parent.path()).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(fs::read(dir.join("sentinel")).unwrap(), b"untouched");
    }
}
