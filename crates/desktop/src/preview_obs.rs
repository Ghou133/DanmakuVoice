//! Non-secret OBS settings for the isolated native profile.
pub use super::broadcast::normalize_obs_settings;
use crate::OfflinePreview;
pub use danmakuvoice_engine::obs::ObsSettings;
pub use danmakuvoice_engine::obs::{
    OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS, ObsBitrate, ObsProbe,
};
use serde_json::Value;

pub use danmakuvoice_engine::storage::{OverlayCorner, OverlayNames, OverlaySettings};

pub enum OverlayAction {
    Save(OverlaySettings),
    Title(String),
    ResetToken,
    Sample(bool),
    Add,
    Sync,
}

impl OfflinePreview {
    #[cfg(feature = "qa-broadcast")]
    pub fn inject_obs_process(
        &self,
        operation: fn(&ObsSettings) -> Result<bool, danmakuvoice_engine::obs::ObsError>,
    ) -> Result<(), String> {
        self.app.lock()?.obs_activity.process = super::broadcast::ObsProcess(operation);
        Ok(())
    }

    pub async fn start_native_overlay(&self) -> Option<tokio::task::JoinHandle<()>> {
        if self.app.lock().is_ok_and(|s| s.saved_account_qr) {
            self.app
                .start_overlay(crate::bundled_overlay_assets())
                .await;
            let app = self.app.clone();
            Some(tokio::spawn(async move { app.run_overlay_feed().await }))
        } else {
            None
        }
    }

    pub async fn overlay_action(
        &self,
        revision: u64,
        action: OverlayAction,
    ) -> Result<Value, String> {
        let serial = self.changes.lock().await;
        {
            let state = self.app.lock()?;
            if !state.saved_account_qr
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision
            {
                return Err("叠加层设置已变更，请重新打开后重试".into());
            }
        }
        use serde_json::json;
        let (name, payload) = match action {
            OverlayAction::Save(settings) => ("overlay.save", json!({"settings":settings})),
            OverlayAction::Title(title) => ("overlay.title.save", json!({"title":title})),
            OverlayAction::ResetToken => ("overlay.token.reset", json!({})),
            OverlayAction::Sample(paid) => (
                "overlay.test",
                json!({"kind":if paid {"super_chat"} else {"danmaku"}}),
            ),
            OverlayAction::Add | OverlayAction::Sync => {
                let mut revision = revision;
                if matches!(action, OverlayAction::Add) {
                    let mut settings = self.app.lock()?.overlay_settings.clone();
                    if !settings.enabled {
                        settings.enabled = true;
                        let saved = self
                            .app
                            .dispatch("overlay.save", json!({"settings":settings}))
                            .await?;
                        revision = saved["config_revision"].as_u64().ok_or("缺少配置修订")?;
                    }
                }
                drop(serial);
                let found = self
                    .app
                    .put_obs_overlay_mode(
                        matches!(action, OverlayAction::Sync),
                        false,
                        false,
                        Some(revision),
                    )
                    .await?;
                let mut snapshot = self.app.snapshot()?;
                snapshot["result"] = found;
                return Ok(snapshot);
            }
        };
        self.app.dispatch(name, payload).await
    }
}

pub type ObsPassword = zeroize::Zeroizing<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsAction {
    Probe,
    Launch,
    StorePassword,
    ReadBitrate,
    SaveBitrate(u32),
}

#[derive(Debug)]
pub enum ObsObservation {
    Connection(ObsProbe),
    Launched(bool, ObsProbe),
    PasswordStored,
    Bitrate(ObsBitrate),
}

impl ObsObservation {
    pub(super) fn into_json(self) -> Value {
        match self {
            Self::PasswordStored => Value::Null,
            Self::Launched(started, found) => serde_json::json!({"launched":started,"probe":found}),
            Self::Connection(found) => serde_json::json!(found),
            Self::Bitrate(found) => serde_json::json!(found),
        }
    }
}

/// A manual request scoped to the settings displayed by the native window.
/// Password input lives only for the current panel, never in a snapshot.
pub struct ObsControl {
    pub action: ObsAction,
    pub revision: u64,
    pub password: Option<ObsPassword>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ObsSettingsEdit {
    pub revision: u64,
    pub settings: ObsSettings,
}

impl OfflinePreview {
    pub async fn run_obs_control(&self, request: ObsControl) -> Result<ObsObservation, String> {
        if request.action == ObsAction::Launch {
            return self
                .app
                .launch_obs_scoped(Some((request.revision, request.password)))
                .await
                .map(|(started, found)| ObsObservation::Launched(started, found));
        }
        if request.action == ObsAction::StorePassword {
            let _serial = self.changes.lock().await;
            let mut state = self.app.lock()?;
            if !state.saved_account_qr
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != request.revision
            {
                return Err("OBS 设置已变更，请重读后重试".into());
            }
            let password = request.password.unwrap_or_default();
            state
                .store
                .save_obs_password(&password)
                .map_err(super::display)?;
            state.obs_has_password = !password.is_empty();
            state.invalidate_obs_activity(true);
            return Ok(ObsObservation::PasswordStored);
        }
        self.app
            .obs_control(request.action, Some((request.revision, request.password)))
            .await
    }

    /// Save settings through the existing controller and storage validation.
    /// Installation detection and OBS transport are separate operations.
    pub async fn edit_obs_settings(&self, edit: ObsSettingsEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("OBS 设置需要正在运行的隔离离线档案".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("OBS 设置已更新，请重读后重试".into());
            }
            let settings = normalize_obs_settings(edit.settings);
            if state.obs_settings != settings {
                state.persist_obs_settings(settings)?;
                state.config_snapshot = None;
            }
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice_engine::storage::DataStore;

    #[tokio::test]
    async fn isolated_obs_settings_match_legacy_validation_and_survive_sqlite_reopen() {
        let preview = OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        assert!(
            preview
                .run_obs_control(ObsControl {
                    revision: before["config_revision"].as_u64().unwrap(),
                    action: ObsAction::Probe,
                    password: None,
                })
                .await
                .unwrap_err()
                .contains("离线预览")
        );
        let original = ObsSettings::default();
        let rev = |v: &Value| v["config_revision"].as_u64().unwrap();
        assert_eq!(before["obs"]["settings"], serde_json::json!(original));
        let executable = preview._profile.path().join("obs64.exe");
        let edited = ObsSettings {
            host: "  studio.example  ".into(),
            port: 4460,
            enabled: true,
            auto_launch: false,
            executable: Some(format!(" {} ", executable.display())),
        };
        let expected = ObsSettings {
            host: "studio.example".into(),
            executable: Some(executable.to_str().unwrap().into()),
            ..edited.clone()
        };
        let action = |revision, settings| ObsSettingsEdit { revision, settings };
        let profile = preview._profile.path().to_owned();
        let saved = preview
            .edit_obs_settings(action(rev(&before), edited))
            .await
            .unwrap();
        assert_ne!(rev(&before), rev(&saved));
        assert_eq!(saved["obs"]["settings"], serde_json::json!(expected));
        assert_eq!(saved["obs"]["detected"], Value::Null);
        assert_eq!(saved["obs"]["has_password"], false);
        assert_eq!(saved["obs"]["local"], false);
        assert_eq!(saved["overlay"], before["overlay"]);
        assert_eq!(saved["rules"], before["rules"]);
        assert_eq!(saved["queue"], before["queue"]);

        let stale = preview
            .edit_obs_settings(action(rev(&before), original))
            .await
            .unwrap_err();
        assert!(stale.contains("已更新"));
        for invalid in [
            ObsSettings {
                host: "ws://localhost".into(),
                ..expected.clone()
            },
            ObsSettings {
                port: 0,
                ..expected.clone()
            },
            ObsSettings {
                executable: Some("other.exe".into()),
                ..expected.clone()
            },
        ] {
            assert!(
                preview
                    .edit_obs_settings(action(rev(&saved), invalid))
                    .await
                    .is_err()
            );
        }
        assert_eq!(
            preview
                .edit_obs_settings(action(rev(&saved), expected.clone()))
                .await
                .unwrap(),
            saved
        );
        let partial = ObsSettings {
            enabled: false,
            ..expected.clone()
        };
        let one_change = preview
            .edit_obs_settings(action(rev(&saved), partial.clone()))
            .await
            .unwrap();
        assert_eq!(one_change["obs"]["settings"], serde_json::json!(partial));
        assert_eq!(one_change["obs"]["detected"], Value::Null);
        assert_eq!(one_change["overlay"], before["overlay"]);
        let data = DataStore::open(&profile).unwrap();
        assert_eq!(data.load_obs_settings().unwrap(), partial);
        assert!(!data.has_obs_password().unwrap());
        let export = serde_json::to_string(&data.export_configuration().unwrap()).unwrap();
        assert!(!export.contains("studio.example"));
        drop(data);
        drop(preview);
        assert!(!profile.exists());
    }
}
