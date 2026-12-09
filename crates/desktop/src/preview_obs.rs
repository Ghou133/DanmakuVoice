//! Non-secret OBS settings for the isolated native profile.
pub use super::broadcast::normalize_obs_settings;
use crate::OfflinePreview;
pub use danmakuvoice_engine::obs::ObsSettings;
pub use danmakuvoice_engine::obs::{
    OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS, ObsBitrate, ObsProbe,
};
use serde_json::Value;

pub type ObsPassword = zeroize::Zeroizing<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsAction {
    Probe,
    ReadBitrate,
    SaveBitrate(u32),
}

#[derive(Debug)]
pub enum ObsObservation {
    Connection(ObsProbe),
    Bitrate(ObsBitrate),
}

impl ObsObservation {
    pub(super) fn into_json(self) -> Value {
        match self {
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
