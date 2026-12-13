//! The saved internal profile uses its own marked directory under an explicit
//! parent (portable desktop) or Windows LocalAppData (legacy explicit mode).
//! Preview, QA and login-trial paths continue to allocate temporary profiles.
//! The original registered app keeps its own SQLite directory across updates.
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
    Installed { path: PathBuf, _owner: File },
}

impl Profile {
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Temporary(dir) => dir.path(),
            Self::Saved { path, .. } | Self::Installed { path, .. } => path,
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
        Self::check_files(&path)?;
        Ok(Self::Saved {
            path,
            _owner: owner,
        })
    }

    /// No directory argument is exposed to callers, even in a development build.
    pub(super) fn installed() -> Result<Self, String> {
        if !crate::package::original_store()? {
            return Err("此安装包与原商店应用不匹配 [DV-X15]".into());
        }
        Self::installed_at(crate::app_data::default_directory()?)
    }

    fn installed_at(path: PathBuf) -> Result<Self, String> {
        let unavailable = "无法打开应用档案 [DV-S01]";
        if !path.is_absolute() {
            return Err(unavailable.into());
        }
        fs::create_dir_all(&path).map_err(|_| unavailable)?;
        let meta = fs::symlink_metadata(&path).map_err(|_| unavailable)?;
        if !crate::embedded_ffmpeg::plain_directory(&meta) {
            return Err(unavailable.into());
        }
        let lock = path.join(".danmakuvoice.lock");
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let owner = match options.create_new(true).open(&lock) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !crate::embedded_ffmpeg::plain_file(
                    &fs::symlink_metadata(&lock).map_err(|_| unavailable)?,
                ) {
                    return Err(unavailable.into());
                }
                options
                    .create_new(false)
                    .open(lock)
                    .map_err(|_| unavailable)?
            }
            Err(_) => return Err(unavailable.into()),
        };
        if !crate::embedded_ffmpeg::plain_file(&owner.metadata().map_err(|_| unavailable)?) {
            return Err(unavailable.into());
        }
        owner
            .try_lock()
            .map_err(|_| "已有窗口在使用应用档案 [DV-S02]")?;
        Self::check_files(&path)?;
        Ok(Self::Installed {
            path,
            _owner: owner,
        })
    }

    fn check_files(path: &Path) -> Result<(), String> {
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
                _ => return Err("应用档案含重定向或无效文件 [DV-S01]".into()),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_readings::{ReadingEdit, ReadingGroup, ReadingPair};
    use crate::{OfflinePreview, PreviewAction};

    #[tokio::test]
    async fn installed_update_reopens_the_original_store_without_projecting_a_second_profile() {
        use danmakuvoice_engine::{
            obs::ObsSettings,
            storage::{DataStore, DesktopPreferences, OverlaySettings},
        };
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("DanmakuVoice");
        let mut before = DataStore::open(&path).unwrap();
        let mut live = before.load_live_settings().unwrap();
        live.room_id = Some(424242);
        before.save_live_settings(&live).unwrap();
        before
            .save_desktop_preferences(&DesktopPreferences {
                onboarding_done: true,
                master_volume: 0.25,
                ..Default::default()
            })
            .unwrap();
        let obs = ObsSettings {
            enabled: true,
            port: 4567,
            auto_launch: false,
            ..Default::default()
        };
        let overlay = OverlaySettings {
            enabled: true,
            offset_x: 25,
            port: 48731,
            token: uuid::Uuid::new_v4().simple().to_string(),
            title: "Test lake".into(),
            ..Default::default()
        };
        before.save_obs_settings(&obs).unwrap();
        before.save_overlay_settings(&overlay).unwrap();
        drop(before);
        let reopen = || OfflinePreview::installed_controller(Profile::installed_at(path.clone())?);
        let current = reopen().unwrap();
        assert!(current.is_saved_profile());
        assert_eq!(current._profile.path(), path);
        assert_eq!(current.startup_home, Some(None));
        assert!(matches!(reopen(), Err(e) if e.contains("DV-S02")));
        let view = current.snapshot_since(None).unwrap();
        assert_eq!(view["onboarding_done"], true);
        assert_eq!(view["setup"]["room_id"], 424242);
        assert_eq!(view["live"]["running"], false);
        assert_eq!(view["live"]["connecting"], false);
        assert_eq!(view["preferences"]["master_volume"], 0.25);
        assert_eq!(view["obs"]["settings"]["enabled"], true);
        assert_eq!(view["obs"]["settings"]["port"], 4567);
        assert_eq!(view["obs"]["settings"]["auto_launch"], false);
        assert_eq!(view["overlay"]["settings"]["offset_x"], 25);
        assert_eq!(view["overlay"]["settings"]["enabled"], true);
        let original_url = format!(
            "http://127.0.0.1:{}/overlay?token={}",
            overlay.port, overlay.token
        );
        assert!(view["overlay"]["url"] == original_url);
        current
            .apply(PreviewAction::VolumePercent(75))
            .await
            .unwrap();
        drop(current);
        let after = DataStore::open(&path).unwrap();
        assert_eq!(after.load_live_settings().unwrap().room_id, live.room_id);
        assert_eq!(
            after.load_desktop_preferences().unwrap().master_volume,
            0.75
        );
        assert_eq!(after.load_obs_settings().unwrap(), obs);
        assert!(after.load_overlay_settings().unwrap() == overlay);
        drop(after);
        assert!(reopen().is_ok());
        assert!(!base.path().join(DIRECTORY).exists() && !path.join(OWNER).exists());
    }

    #[test]
    fn installed_entry_does_not_adopt_unknown_roots_or_replace_damaged_data() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("DanmakuVoice");
        let open = || OfflinePreview::installed_controller(Profile::installed_at(dir.clone())?);
        assert!(Profile::installed_at(PathBuf::from("relative")).is_err());
        if crate::package::installed_root().unwrap().is_none() {
            assert!(OfflinePreview::open_installation().is_err());
        }
        fs::create_dir(&dir).unwrap();
        let file = dir.join("danmakuvoice.sqlite3");
        fs::write(&file, b"not a database").unwrap();
        assert!(open().is_err());
        assert_eq!(fs::read(&file).unwrap(), b"not a database");
        let new = OfflinePreview::installed_controller(
            Profile::installed_at(base.path().join("new")).unwrap(),
        )
        .unwrap();
        assert_eq!(new.snapshot_since(None).unwrap()["onboarding_done"], false);
    }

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
