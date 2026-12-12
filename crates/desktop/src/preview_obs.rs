//! Non-secret OBS settings for the isolated native profile.
pub use super::broadcast::normalize_obs_settings;
#[cfg(feature = "qa-audio-output")]
static FEED_WAKE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "qa-audio-output")]
pub(super) fn count_overlay_tick() {
    FEED_WAKE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
use crate::OfflinePreview;
use danmakuvoice_engine::obs::OverlayWindow;
pub use danmakuvoice_engine::obs::{NATIVE_OVERLAY_EDGE, NATIVE_OVERLAY_TITLE, ObsSettings};
pub use danmakuvoice_engine::obs::{
    OBS_MAX_BITRATE_KBPS, OBS_MIN_BITRATE_KBPS, ObsBitrate, ObsProbe,
};
use serde_json::Value;

pub use danmakuvoice_engine::storage::{OverlayCorner, OverlayNames, OverlaySettings};

/// Narrow, non-owning output handle. No application lock, database, address,
/// or ability to start the browser listener is passed to the paint thread.
#[derive(Clone)]
pub struct NativeOverlaySource {
    hub: std::sync::Weak<crate::overlay::OverlayHub>,
    web_controls: bool,
}

impl NativeOverlaySource {
    pub fn web_controls_available(&self) -> bool {
        self.web_controls
    }

    pub fn is_open(&self) -> bool {
        self.hub.upgrade().is_some_and(|hub| hub.native_active())
    }

    pub fn set_open(&self, enabled: bool) {
        if let Some(hub) = self.hub.upgrade() {
            hub.set_native_active(enabled);
        }
    }

    /// Called by the owning renderer only after the real surface is shown.
    pub fn window_ready(&self, class: &str) {
        if let (Some(hub), Some(window)) = (self.hub.upgrade(), OverlayWindow::for_class(class)) {
            hub.window_ready(window);
        }
    }

    /// Explicit one-click placement. The browser server is never started here.
    pub fn add_window_to_obs(&self) -> Option<OverlayAction> {
        if !self.web_controls {
            return None;
        }
        let hub = self.hub.upgrade()?;
        hub.set_native_active(true);
        Some(OverlayAction::AddWindow(WindowTicket {
            hub: self.hub.clone(),
            ready: hub.capture_receiver()?,
        }))
    }

    /// Artwork, history and reading progress are a single atomic observation.
    pub fn frame(&self) -> Option<(OverlaySettings, Value)> {
        self.shared_frame()
            .map(|(settings, replay)| (settings, (*replay).clone()))
    }

    pub fn output_changes(&self) -> Option<tokio::sync::watch::Receiver<()>> {
        Some(self.hub.upgrade()?.output_changes())
    }

    pub fn shared_frame(&self) -> Option<(OverlaySettings, std::sync::Arc<Value>)> {
        self.hub.upgrade()?.native_frame()
    }
}

pub struct WindowTicket {
    hub: std::sync::Weak<crate::overlay::OverlayHub>,
    pub(super) ready: tokio::sync::watch::Receiver<Option<OverlayWindow>>,
}

impl WindowTicket {
    pub(super) fn belongs_to(&self, hub: &std::sync::Arc<crate::overlay::OverlayHub>) -> bool {
        self.hub.ptr_eq(&std::sync::Arc::downgrade(hub)) && self.ready.has_changed().is_ok()
    }
}

pub enum OverlayAction {
    Save(OverlaySettings),
    Title(String),
    ResetToken,
    Sample(bool),
    AddWindow(WindowTicket),
    Add,
    Sync,
}

impl OfflinePreview {
    /// Internal measurement builds only. Share the real overlay producer,
    /// with no browser listener, audio device or network service.
    #[cfg(feature = "qa-audio-output")]
    pub fn start_memory_feed(
        &self,
        pcm: danmakuvoice_engine::audio::AudioWriter,
    ) -> Result<tokio::task::JoinHandle<()>, String> {
        let mut state = self.app.lock()?;
        if !state.isolated_preview
            || !state.network_disabled
            || state.audio.is_some()
            || state.overlay_server.is_some()
        {
            return Err("expected an isolated memory-only profile".into());
        }
        state.resident_audio = Some(pcm);
        let app = self.app.clone();
        Ok(tokio::spawn(async move { app.run_overlay_feed().await }))
    }

    #[cfg(feature = "qa-audio-output")]
    pub fn resident_counters(&self) -> Result<Value, String> {
        let state = self.app.lock()?;
        let live = state
            .live
            .as_ref()
            .map(|l| l.snapshot())
            .unwrap_or_default();
        Ok(serde_json::json!({
            "room":live.room_id,"running":live.running,
            "received":live.received,"enqueued":live.enqueued,"filtered":live.filtered,
            "errors":live.errors,"no_voice":live.no_voice,"history":state.live_history.stats(),
            "overlay":state.overlay_hub.native_active(),
            "web":state.overlay_server.is_some(),"device":state.audio.is_some(),
            "feed_wakes":FEED_WAKE.load(std::sync::atomic::Ordering::Relaxed),
        }))
    }

    pub fn native_overlay_source(&self) -> Option<NativeOverlaySource> {
        let state = self.app.lock().ok()?;
        (!state.shutdown.is_cancelled()).then(|| NativeOverlaySource {
            hub: std::sync::Arc::downgrade(&state.overlay_hub),
            web_controls: state.saved_account_qr,
        })
    }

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
            if !state.saved_account_qr {
                // Offline modes can edit artwork and send a preview to the
                // local capture window. Do not change browser/OBS bindings.
                match &action {
                    OverlayAction::Sample(_) => {}
                    OverlayAction::Save(next) if next.enabled == state.overlay_settings.enabled => {
                    }
                    _ => return Err("离线档案只支持透明窗和画面设置".into()),
                }
            }
            if state.shutdown.is_cancelled()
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
            OverlayAction::AddWindow(ticket) => {
                drop(serial);
                let found = self.app.add_capture_to_obs(revision, ticket).await?;
                let mut snapshot = self.app.snapshot()?;
                snapshot["result"] = found;
                return Ok(snapshot);
            }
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
    async fn native_overlay_is_opt_in_listener_free_and_drops_with_the_profile() {
        let offline = OfflinePreview::open().unwrap();
        let local = offline.native_overlay_source().unwrap();
        assert!(!local.web_controls_available());
        assert!(local.add_window_to_obs().is_none());
        assert!(!local.is_open());
        assert!(offline.start_native_overlay().await.is_none());
        local.set_open(true);
        let view = offline.snapshot_since(None).unwrap();
        let rev = view["config_revision"].as_u64().unwrap();
        for command in [
            OverlayAction::Add,
            OverlayAction::Sync,
            OverlayAction::ResetToken,
            OverlayAction::Save(OverlaySettings {
                enabled: true,
                ..Default::default()
            }),
        ] {
            assert!(offline.overlay_action(rev, command).await.is_err());
        }
        let local_view = offline
            .overlay_action(
                rev,
                OverlayAction::Save(OverlaySettings {
                    names: OverlayNames::None,
                    ..Default::default()
                }),
            )
            .await
            .unwrap();
        let rev = local_view["config_revision"].as_u64().unwrap();
        offline
            .overlay_action(rev, OverlayAction::Sample(false))
            .await
            .unwrap();
        let (art, feed) = local.frame().unwrap();
        assert_eq!(art.names, OverlayNames::None);
        assert_eq!(feed["items"].as_array().unwrap().len(), 1);
        assert!(offline.app.lock().unwrap().overlay_server.is_none());
        local.set_open(false);
        assert!(local.frame().is_none());
        let dir = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
        let source = preview.native_overlay_source().unwrap();
        let mut cursor = super::super::OverlayCursor::default();
        preview.app.overlay_tick(&mut cursor).unwrap();
        assert!(!cursor.primed);
        assert!(!source.is_open());
        assert!(source.frame().is_none());

        let before = preview.snapshot_since(None).unwrap();
        let art = OverlaySettings {
            title: "原生测试".to_owned(),
            show_gift: false,
            offset_x: -57,
            ..Default::default()
        };
        source.set_open(true);
        let saved = preview
            .overlay_action(
                before["config_revision"].as_u64().unwrap(),
                OverlayAction::Save(art),
            )
            .await
            .unwrap();
        preview.app.overlay_tick(&mut cursor).unwrap();
        assert!(cursor.primed);
        assert_eq!(saved["overlay"]["running"], false);
        assert_eq!(saved["overlay"]["settings"]["enabled"], false);
        let sample = preview
            .overlay_action(
                saved["config_revision"].as_u64().unwrap(),
                OverlayAction::Sample(false),
            )
            .await
            .unwrap();
        let (settings, feed) = source.frame().unwrap();
        assert_eq!(settings.title, "原生测试");
        assert_eq!(settings.offset_x, -57);
        assert!(!settings.show_gift);
        assert!(settings.token.is_empty());
        assert!(feed.get("token").is_none());
        assert!(feed.get("url").is_none());
        assert_eq!(feed, sample["overlay"]["preview"]);
        assert_eq!(feed["items"].as_array().unwrap().len(), 1);
        assert!(preview.app.lock().unwrap().overlay_server.is_none());

        preview.app.lock().unwrap().overlay_hub.clear_items();
        assert_eq!(source.frame().unwrap().1["items"], serde_json::json!([]));
        source.set_open(false);
        preview.app.overlay_tick(&mut cursor).unwrap();
        assert!(!cursor.primed);
        assert!(source.frame().is_none());
        source.set_open(true);
        drop(preview);
        assert!(!source.is_open());
        assert!(source.frame().is_none());
        let reopened = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
        assert!(!reopened.native_overlay_source().unwrap().is_open());
    }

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
