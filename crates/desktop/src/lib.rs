//! Shared desktop controller; the main-window host is selected by the binary.
//! The separate controller package has no legacy WebView feature or build script.

// Opt in only inside controller test binaries. Default test commands skip
// manual hardware tests, but legacy Application::new still enumerates the
// installed devices and OBS for its first snapshot.
#[cfg(test)]
pub(crate) fn isolated_unit_host() -> bool {
    std::env::var_os("DANMAKUVOICE_TEST_ISOLATE_HOST").is_some_and(|value| value == "1")
}

pub mod about;
pub mod app;
mod app_data;
mod embedded_ffmpeg;
mod local_service;
mod native_profile;
pub use native_profile::migration::LegacySettings;
mod native_qr_pixels;
mod overlay;
mod package;
pub mod preview_backup;
pub mod preview_rule_toggles;
#[cfg(windows)]
mod startup;
pub mod updates;
#[cfg(windows)]
pub use startup::NativeStartup;
mod system_page;

pub use app::audience_viewer::{AudienceTarget, ViewerOrigin};
#[cfg(feature = "native-login-trial")]
pub use app::native_bili_qr::NativeLoginTrial;
pub use app::native_bili_qr::{
    NativeBiliQrAttempt, NativeBiliQrError, NativeBiliQrStatus, NativeBiliRoomFailure,
};
#[cfg(feature = "qa-native-login")]
pub use app::native_bili_qr::{NativeLoginFixture, NativeLoginStage};
#[cfg(feature = "native-receive-trial")]
pub use app::native_bili_qr::{
    NativeReceiveError, NativeReceivePage, NativeReceivePhase, NativeReceiveRow,
    NativeReceiveTrial, NativeReceiveView, NativeReceiveWatch, NativeSealedHistory,
};
pub use app::native_console;
pub use app::native_fish;
pub use app::native_room::{
    NativeLogout, NativeRoomEntry, NativeRoomFrame, NativeRoomRequest, NativeRoomSession,
    NativeRoomUpdates, NativeSpeechNotice, NativeUpcomingSpeech,
};
pub use app::preview_bindings;
pub use app::preview_models;
pub use app::preview_obs;
pub use app::preview_presets;
pub use app::preview_readings;
pub use app::preview_restore;
pub use app::preview_sounds;
pub use app::{NativeChatAction, NativeChatScope};
pub use danmakuvoice_engine::audience::{AudienceFeed, AudienceSnapshot, AudienceUser};
pub use danmakuvoice_engine::live_history::{HistoryItem, HistoryPage, HistoryStats};
pub use danmakuvoice_engine::model::{EventKind, LiveEvent};
pub use danmakuvoice_engine::storage::{AppearancePreference, LanguagePreference};
pub use native_qr_pixels::NativeQrPixels;
pub use overlay::{AssetLoader as OverlayAssetLoader, PreviewOverlay, bundled_overlay_assets};
pub use package::installed_root as installed_package_root;

/// Deliberately limited actions for the fresh offline preview profile.
/// No arbitrary IPC, provider calls, account commands, or host-side effects.
#[derive(Clone, Copy, Debug)]
pub enum PreviewAction {
    Appearance(AppearancePreference),
    Language(LanguagePreference),
    VolumePercent(u8),
    Muted(bool),
    Speech(bool),
    DismissNativeWelcome,
}

/// Native controller. Its default preview is isolated and offline. Only the
/// registered app can reopen its own Store profile. No constructor schedules
/// host startup jobs or accepts a production directory.
pub struct OfflinePreview {
    #[cfg(windows)]
    startup_ticket: std::sync::Mutex<Option<uuid::Uuid>>,
    startup_home: Option<Option<std::path::PathBuf>>,
    app: app::Application,
    changes: tokio::sync::Mutex<()>,
    // Drop SQLite/other profile-backed controller resources before the directory.
    _profile: native_profile::Profile,
    instance_id: uuid::Uuid,
    #[cfg(feature = "qa-audio-output")]
    fish_fixture: Option<u16>,
}

/// QR operations borrow the window's controller and cannot outlive its profile lock.
pub struct NativeAccountQr<'a>(&'a app::Application);

impl NativeAccountQr<'_> {
    pub fn start(&self) -> Result<NativeBiliQrAttempt, NativeBiliQrError> {
        self.0.start_native_bili_qr()
    }
    pub fn status(&self, ticket: &NativeBiliQrAttempt) -> Option<NativeBiliQrStatus> {
        self.0.native_bili_qr_status(ticket)
    }
    pub fn cancel(&self, ticket: &NativeBiliQrAttempt) -> bool {
        self.0.cancel_native_bili_qr(ticket)
    }
    pub async fn advance(&self, ticket: &NativeBiliQrAttempt) -> Result<(), NativeBiliQrError> {
        self.0.advance_native_bili_qr(ticket).await
    }
}

impl OfflinePreview {
    pub fn open() -> Result<Self, String> {
        let profile = tempfile::Builder::new()
            .prefix("danmakuvoice-native-preview-")
            .tempdir()
            .map_err(|_| "无法创建独立预览目录 [DV-X13]".to_string())?;
        Self::from_profile(native_profile::Profile::Temporary(profile), false)
    }

    /// User-selected persistent offline mode, separate from the legacy application.
    pub fn open_saved(parent: Option<&std::path::Path>) -> Result<Self, String> {
        Self::open_saved_mode(parent, false)
    }

    /// Opens the same isolated, single-writer directory. No login starts at open.
    pub fn open_account_profile(parent: Option<&std::path::Path>) -> Result<Self, String> {
        Self::open_saved_mode(parent, true)
    }

    /// An update of the same installed application opens its existing database
    /// directly. It never runs portable discovery, backup restore or import.
    pub fn open_installation() -> Result<Self, String> {
        Self::installed_controller(native_profile::Profile::installed()?)
    }

    fn installed_controller(profile: native_profile::Profile) -> Result<Self, String> {
        let mut preview = Self::from_profile(profile, true)?;
        preview.startup_home = Some(None);
        Ok(preview)
    }

    /// A double click can pick up the last installed version's settings
    /// once. The return flag belongs to this launch, never to future opens.
    pub fn open_portable_profile(
        parent: &std::path::Path,
        origin: LegacySettings,
    ) -> Result<(Self, bool), String> {
        Self::open_portable_from(parent, || native_profile::migration::legacy_home(origin))
    }

    fn open_portable_from(
        parent: &std::path::Path,
        discover: impl FnOnce() -> Result<Option<std::path::PathBuf>, String>,
    ) -> Result<(Self, bool), String> {
        if !parent.is_absolute() {
            return Err("请选择绝对配置目录".into());
        }
        let profile = native_profile::Profile::saved(parent)?;
        let imported = profile.migrate_if_new(discover)?;
        let mut preview = Self::from_profile(profile, true)?;
        preview.startup_home = Some(Some(parent.to_owned()));
        Ok((preview, imported))
    }

    pub fn account_qr(&self) -> NativeAccountQr<'_> {
        NativeAccountQr(&self.app)
    }

    fn open_saved_mode(parent: Option<&std::path::Path>, sign_in: bool) -> Result<Self, String> {
        let startup_home = sign_in.then(|| parent.map(std::path::Path::to_owned));
        let system;
        let parent = match parent {
            Some(parent) if parent.is_absolute() => parent,
            Some(_) => return Err("请选择绝对配置目录".into()),
            None => {
                system = app_data::local_app_data()?;
                &system
            }
        };
        let mut preview = Self::from_profile(native_profile::Profile::saved(parent)?, sign_in)?;
        preview.startup_home = startup_home;
        Ok(preview)
    }

    pub fn is_saved_profile(&self) -> bool {
        !matches!(self._profile, native_profile::Profile::Temporary(_))
    }

    fn from_profile(profile: native_profile::Profile, sign_in: bool) -> Result<Self, String> {
        let path = profile.path().to_path_buf();
        let app = if sign_in {
            app::Application::new_saved_account_profile(path)?
        } else {
            app::Application::new_isolated_preview(path)?
        };
        Ok(Self {
            startup_home: None,
            #[cfg(windows)]
            startup_ticket: Default::default(),
            app,
            _profile: profile,
            instance_id: uuid::Uuid::new_v4(),
            #[cfg(feature = "qa-audio-output")]
            fish_fixture: None,
            changes: tokio::sync::Mutex::new(()),
        })
    }

    pub fn snapshot_since(&self, revision: Option<u64>) -> Result<serde_json::Value, String> {
        self.app.snapshot_since(revision)
    }

    /// Exposes the same session-bound archive as the legacy UI without an IPC
    /// roundtrip or a fresh full snapshot.
    pub fn history_page(
        &self,
        session: &str,
        before: Option<u64>,
        limit: usize,
        viewer: Option<&str>,
    ) -> Result<HistoryPage, String> {
        self.app.history_page(session, before, limit, viewer)
    }

    /// Applies a narrow preference patch using the same validation, persistence,
    /// volume semantics and response shape as the legacy primary window.
    pub async fn apply(&self, action: PreviewAction) -> Result<serde_json::Value, String> {
        use serde_json::json;
        let _serialize = self.changes.lock().await;
        let patch = match action {
            PreviewAction::Appearance(appearance) => json!({"appearance": appearance}),
            PreviewAction::Language(language) => json!({"language": language}),
            PreviewAction::VolumePercent(percent) if percent <= 100 => {
                json!({"master_volume": f64::from(percent) / 100.0, "muted": false})
            }
            PreviewAction::VolumePercent(_) => return Err("音量百分比必须在 0–100".into()),
            PreviewAction::Muted(muted) => {
                let snapshot = self.app.snapshot()?;
                if !muted && snapshot["preferences"]["master_volume"].as_f64() == Some(0.0) {
                    json!({"muted": false, "master_volume": 1.0})
                } else {
                    json!({"muted": muted})
                }
            }
            PreviewAction::DismissNativeWelcome if self.is_saved_profile() => {
                json!({"native_welcome_dismissed":true})
            }
            PreviewAction::DismissNativeWelcome => return Err("只有独立配置可保存启动页".into()),
            PreviewAction::Speech(tts_enabled) => json!({"tts_enabled": tts_enabled}),
        };
        self.app
            .dispatch("preferences.save", json!({"preferences": patch}))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preview_preferences_use_real_controller_but_are_not_shared() {
        let a = OfflinePreview::open().unwrap();
        let b = OfflinePreview::open().unwrap();
        let changed = a
            .apply(PreviewAction::Appearance(AppearancePreference::Dark))
            .await
            .unwrap();
        assert_eq!(changed["preferences"]["appearance"], "dark");
        assert_eq!(
            b.snapshot_since(None).unwrap()["preferences"]["appearance"],
            "system"
        );

        assert!(a.apply(PreviewAction::VolumePercent(101)).await.is_err());
        a.apply(PreviewAction::VolumePercent(0)).await.unwrap();
        a.apply(PreviewAction::Muted(true)).await.unwrap();
        let unmuted = a.apply(PreviewAction::Muted(false)).await.unwrap();
        assert_eq!(unmuted["preferences"]["muted"], false);
        assert_eq!(unmuted["preferences"]["master_volume"].as_f64(), Some(1.0));
    }

    #[test]
    fn preview_uses_independent_network_disabled_profiles() {
        let a = OfflinePreview::open().unwrap();
        let b = OfflinePreview::open().unwrap();
        assert_ne!(a._profile.path(), b._profile.path());
        assert_eq!(a.app.data_dir().unwrap(), a._profile.path());
        assert!(a.app.network_disabled().unwrap());
        assert!(b.app.network_disabled().unwrap());
        let snapshot = a.snapshot_since(None).unwrap();
        assert_eq!(snapshot["startup_enabled"], false);
        assert_eq!(snapshot["update_channel"], "offline_preview");
        assert_eq!(snapshot["devices"], serde_json::json!([]));
        assert!(snapshot["obs"]["detected"].is_null());
        let other_snapshot = b.snapshot_since(None).unwrap();
        let session = snapshot["live_history"]["session_id"].as_str().unwrap();
        let other = other_snapshot["live_history"]["session_id"]
            .as_str()
            .unwrap();
        assert!(
            a.history_page(session, None, 100, None)
                .unwrap()
                .items
                .is_empty()
        );
        assert!(a.history_page(other, None, 100, None).is_err());
        assert!(a.history_page(session, Some(0), 100, None).is_err());
    }
}
