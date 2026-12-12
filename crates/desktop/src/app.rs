//! Application orchestration shared by the local WebView commands and tray.
//! The engine owns rules, credentials, live packets and the single playback FIFO.
#[path = "broadcast.rs"]
mod broadcast;
pub use broadcast::native_console;
#[path = "broadcast_sessions.rs"]
mod broadcast_sessions;
#[path = "chat_send.rs"]
mod chat_send;
pub use chat_send::{NativeChatAction, NativeChatScope};
#[path = "moderation.rs"]
mod moderation;
pub use moderation::{ViewerAction, ViewerTarget};
#[path = "audience_viewer.rs"]
pub mod audience_viewer;
#[path = "native_bili_qr.rs"]
pub mod native_bili_qr;
#[path = "native_doubao.rs"]
pub mod native_doubao;
#[path = "native_fish.rs"]
pub mod native_fish;
#[path = "native_room.rs"]
pub mod native_room;
#[path = "preview_bindings.rs"]
pub mod preview_bindings;
#[path = "preview_models.rs"]
pub mod preview_models;
#[path = "preview_obs.rs"]
pub mod preview_obs;
#[path = "preview_presets.rs"]
pub mod preview_presets;
#[path = "preview_readings.rs"]
pub mod preview_readings;
#[path = "preview_restore.rs"]
pub mod preview_restore;
#[path = "preview_sounds.rs"]
pub mod preview_sounds;
#[path = "rule_history.rs"]
pub mod rule_history;

use crate::embedded_ffmpeg;
use crate::local_service::{self, Endpoint, Health, Kind, LocalServices};
use crate::overlay::{AssetLoader, OverlayHub, OverlayServer};
use base64::Engine;
use danmakuvoice_engine::{
    audio::{self, AudioOutput},
    bilibili::{
        BiliAccountProfile, BiliSession, QrChallenge, QrLoginClient, QrPhase, QrPoll, RoomState,
    },
    diagnostics::{self, DiagnosticCode},
    legacy::{self, LegacyPreview},
    live::{
        LIVE_RECENT_EVENT_LIMIT, LiveController, LiveEventOutcome, LiveSnapshot, ProcessedLiveEvent,
    },
    migration::{self, LegacyImportOptions},
    model::{EventKind, LiveEvent, Provider, VoiceBinding, VoicePreset},
    obs::ObsSettings,
    playback::{PlaybackExecutor, PreparedPlayback},
    rules::{PlanPart, RulePreview, RuleSet},
    scheduler::{self, JobOrigin, QueueSnapshot, SchedulerHandle, SpeechJob},
    storage::{
        ConfigurationExport, ConnectionSettings, DataStore, DesktopPreferences,
        OVERLAY_TITLE_LIMIT, OverlayNames, OverlaySettings, OverlayStyle, ServiceConnection,
        StorageError,
    },
    tts::{
        dobao::{self, DEFAULT_VOICE_ID},
        dobao_auth::{DoubaoQrAuth, QrSession as DoubaoSession, QrStatus, QrVisual},
        dots::{DotsClient, DotsConfig},
        fish::{self, FishClient, FishConfig, FishPlaybackSettings},
    },
    voice_library::{ReferenceProfile, scan_sovits_models},
};
use native_bili_qr::{NativeAttemptState, NativeBiliRoomFailure, RoomLookupFailure};
use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

fn validate_preset_fields(preset: &VoicePreset) -> Result<(), String> {
    if preset.name.trim().is_empty() || preset.voice_id.trim().is_empty() {
        return Err("请填写预设名称与音色".into());
    }
    if !preset.speed.is_finite()
        || !(0.5..=2.0).contains(&preset.speed)
        || !preset.volume.is_finite()
        || !(0.0..=2.0).contains(&preset.volume)
    {
        return Err("语速须在 0.5–2，音量须在 0–2 之间".into());
    }
    Ok(())
}

const ANONYMOUS_DISABLED: &str = "匿名模式已关闭，请先扫码登录 B 站账号";

pub struct LaunchOptions {
    pub data_dir: PathBuf,
    pub disable_network: bool,
    pub show_setup: bool,
}

impl LaunchOptions {
    pub fn default_data_dir() -> Result<PathBuf, String> {
        crate::app_data::default_directory()
    }

    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut args = args.into_iter();
        let mut directory = None;
        let mut disable_network = false;
        let mut show_setup = false;
        while let Some(arg) = args.next() {
            if arg == "--data-dir" {
                if directory.is_some() {
                    return Err("--data-dir 只能提供一次".into());
                }
                let value = args.next().ok_or("--data-dir 缺少目录")?;
                if value.is_empty() {
                    return Err("数据目录不能为空".into());
                }
                directory = Some(PathBuf::from(value));
            } else if arg == "--disable-network" {
                disable_network = true;
            } else if arg == "--setup" {
                show_setup = true;
            } else {
                return Err(format!("不支持的参数：{}", arg.to_string_lossy()));
            }
        }
        if disable_network && directory.is_none() {
            return Err("离线测试必须用 --data-dir 指定独立目录，不能使用日常配置".into());
        }
        let directory = directory.map_or_else(Self::default_data_dir, Ok)?;
        Ok(Self {
            data_dir: if directory.is_absolute() {
                directory
            } else {
                std::env::current_dir().map_err(display)?.join(directory)
            },
            disable_network,
            show_setup,
        })
    }
}

#[derive(Clone)]
pub struct Application(Arc<Mutex<Controller>>);

struct ReconfigurationGuard(Application);

impl Drop for ReconfigurationGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.reconfiguring = false;
        }
    }
}

/// The one in-flight QR request. An early return, including through `?`,
/// releases it and expires the code so later polls cannot stall silently.
/// A newer QR generation owns its own request and display.
struct QrRequest {
    app: Application,
    generation: u64,
    armed: bool,
}

impl QrRequest {
    fn new(app: &Application, generation: u64) -> Self {
        Self {
            app: app.clone(),
            generation,
            armed: true,
        }
    }

    /// Releases the request after its result is shown, under the caller's lock.
    fn finish(mut self, state: &mut Controller) {
        self.armed = false;
        if state.qr_generation == self.generation {
            state.qr_busy = false;
        }
    }
}

impl Drop for QrRequest {
    fn drop(&mut self) {
        if self.armed
            && let Ok(mut state) = self.app.lock()
            && state.qr_generation == self.generation
        {
            state.finish_native_error(self.generation, NativeBiliRoomFailure::Cancelled);
            state.qr_busy = false;
            state.qr.status = "expired";
            state.qr.message = "二维码已过期，点击刷新".into();
            state.qr.image_data_url = None;
            state.bili_qr = None;
            state.doubao_qr = None;
        }
    }
}

#[derive(Default, Serialize)]
struct QrView {
    provider: Option<&'static str>,
    status: &'static str,
    image_data_url: Option<String>,
    message: String,
}

#[derive(Clone, Default, Serialize)]
struct DoubaoWebLoginView {
    active: bool,
    status: &'static str,
    message: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VoiceLoginPurpose {
    Setup,
    Reauthorize,
}

// Bind setup policy to the reserved attempt. A native re-login can be for
// audition alone, so only the caller may subsequently select a default.
#[derive(Clone)]
struct DoubaoLoginTarget {
    id: String,
    purpose: VoiceLoginPurpose,
}

impl DoubaoLoginTarget {
    fn resolve(
        store: &DataStore,
        requested_id: Option<&str>,
        native: bool,
    ) -> Result<Self, String> {
        let connections = store.connections().map_err(display)?;
        let mut doubao = connections
            .iter()
            .filter(|c| c.settings.provider() == Provider::Doubao);
        let id = match requested_id {
            Some(id) => doubao
                .find(|c| c.id == id)
                .ok_or("豆包连接不存在")?
                .id
                .clone(),
            None => doubao
                .next()
                .map(|c| c.id.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
        };
        let purpose = if native && requested_id.is_some() {
            VoiceLoginPurpose::Reauthorize
        } else {
            VoiceLoginPurpose::Setup
        };
        Ok(Self { id, purpose })
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct DesktopPaths {
    dots_dir: Option<PathBuf>,
    gpt_sovits_dir: Option<PathBuf>,
}

struct Controller {
    store: DataStore,
    prefs: DesktopPreferences,
    local_services: LocalServices,
    network_disabled: bool,
    verified_watch: Option<native_room::VerifiedWatch>,
    saved_account_qr: bool,
    isolated_preview: bool,
    #[cfg(feature = "native-login-trial")]
    native_login_trial: bool,
    shutdown: CancellationToken,
    status: String,
    status_error: bool,
    bili_user_id: Option<u64>,
    bili_profile: Option<BiliAccountProfile>,
    bili_profile_epoch: u64,
    #[cfg(feature = "qa-broadcast")]
    broadcast_fixture: Option<(u16, u64)>,
    #[cfg(feature = "qa-native-chat")]
    chat_fixture: Option<(u16, u64)>,
    broadcast: broadcast::BroadcastState,
    broadcast_session: broadcast_sessions::BroadcastSessionTracker,
    broadcast_receiver_epoch: u64,
    broadcast_receiver_started_at: u64,
    moderation: moderation::ModerationState,
    chat_send: chat_send::ChatSendState,
    qr: QrView,
    qr_generation: u64,
    qr_cancel: CancellationToken,
    qr_busy: bool,
    qr_last_poll: Option<Instant>,
    bili_qr: Option<Arc<AsyncMutex<QrChallenge>>>,
    native_bili_qr: Option<NativeAttemptState>,
    doubao_qr: Option<Arc<AsyncMutex<DoubaoSession>>>,
    doubao_connection: Option<DoubaoLoginTarget>,
    doubao_web_login: DoubaoWebLoginView,
    doubao_web_connection: Option<DoubaoLoginTarget>,
    doubao_web_generation: u64,
    doubao_web_cancel: CancellationToken,
    live: Option<Arc<LiveController>>,
    last_live: LiveSnapshot,
    live_history: danmakuvoice_engine::live_history::LiveHistory,
    /// Chat kept on screen while only the speech switch restarts the live session.
    carried_events: Vec<LiveEvent>,
    connecting: bool,
    live_receive_only: bool,
    generation: u64,
    live_generation: u64,
    start_cancel: CancellationToken,
    audition_cancel: CancellationToken,
    activity_gate: Arc<AsyncMutex<()>>,
    stopping: bool,
    pending_stops: usize,
    reconfiguring: bool,
    audition_starting: bool,
    scheduler: Option<SchedulerHandle>,
    audio: Option<AudioOutput>,
    #[cfg(feature = "qa-audio-output")]
    resident_audio: Option<audio::AudioWriter>,
    resume_live_after_default_device_change: bool,
    default_device_resume_epoch: u64,
    explicit_stop_epoch: u64,
    startup_connection_attempted: bool,
    devices: Value,
    // Settings change through dispatch; polling only needs to clone their
    // last serialized view, then overlay the live in-memory runtime state.
    config_snapshot: Option<Value>,
    config_revision: u64,
    migration: Option<(PathBuf, LegacyPreview)>,
    overlay_settings: OverlaySettings,
    overlay_hub: Arc<OverlayHub>,
    overlay_broadcast_observation: Option<broadcast_sessions::OverlayBroadcastObservation>,
    overlay_server: Option<OverlayServer>,
    overlay_error: Option<String>,
    overlay_assets: Option<AssetLoader>,
    overlay_gate: Arc<AsyncMutex<()>>,
    /// Experimental: drive OBS through obs-websocket on go-live/end.
    obs_settings: ObsSettings,
    obs_has_password: bool,
    /// Detected obs64.exe (registry or default folders), for display only.
    obs_detected: Option<String>,
    /// Last measured transport status and separate managed-source sync result.
    obs_status: Value,
    obs_activity: broadcast::ObsActivity,
}

/// Progress of the overlay feed between ticks. It keeps a bounded replay while
/// the server is enabled, including when OBS temporarily closes its source.
#[derive(Default)]
pub struct OverlayCursor {
    controller: usize,
    last: Option<ProcessedLiveEvent>,
    primed: bool,
    session: u64,
}

#[derive(Clone, Copy)]
struct OnboardingRoom {
    room_id: u64,
    account_epoch: u64,
    stop_epoch: u64,
    live_generation: u64,
}

impl OnboardingRoom {
    fn check(&self, state: &Controller, generation: u64) -> Result<(), String> {
        if state.stopping
            || state.shutdown.is_cancelled()
            || state.live_generation != generation
            || state.explicit_stop_epoch != self.stop_epoch
            || state.bili_profile_epoch != self.account_epoch
            || state.store.load_live_settings().map_err(display)?.room_id != Some(self.room_id)
        {
            return Err("直播间连接已取消，请重新点击开始接收".into());
        }
        Ok(())
    }
}

impl Application {
    fn begin_reconfiguration(&self) -> Result<ReconfigurationGuard, String> {
        let mut state = self.lock()?;
        if state.reconfiguring {
            return Err("正在应用设置，请稍候".into());
        }
        state.reconfiguring = true;
        Ok(ReconfigurationGuard(self.clone()))
    }
    pub fn new(data_dir: PathBuf, network_disabled: bool) -> Result<Self, String> {
        Self::open_profile(data_dir, network_disabled, false, false)
    }

    pub(crate) fn new_isolated_preview(data_dir: PathBuf) -> Result<Self, String> {
        // The diagnostics sink is process-global. A temporary preview must not
        // attach or retarget it, especially when a preview profile is dropped.
        Self::open_profile(data_dir, true, true, false)
    }

    pub(crate) fn new_saved_account_profile(data_dir: PathBuf) -> Result<Self, String> {
        let app = Self::new_isolated_preview(data_dir)?;
        app.lock()?.saved_account_qr = true;
        Ok(app)
    }

    #[cfg(feature = "native-login-trial")]
    fn new_native_login_trial(data_dir: PathBuf) -> Result<Self, String> {
        // Keep the entire shared controller offline. Only the typed native
        // QR interface may use the fixed provider in this new private profile.
        Self::open_profile(data_dir, true, true, true)
    }

    fn open_profile(
        data_dir: PathBuf,
        network_disabled: bool,
        isolated_preview: bool,
        native_login_trial: bool,
    ) -> Result<Self, String> {
        let mut store = DataStore::open(&data_dir).map_err(display)?;
        let mut prefs = store.load_desktop_preferences().map_err(display)?;
        // Keep legacy room/UID choices, but never restore anonymous reception.
        // This preference expresses the required mode, not a logged-in session.
        prefs.authenticated = true;
        prefs.output = audio::OutputSelection::Default;
        prefs.scale = 1.0;
        // A damaged overlay record must not stop the app; it reverts to off.
        let overlay_settings = store
            .load_overlay_settings()
            .unwrap_or_default()
            .with_lake_design();
        let overlay_hub = OverlayHub::new();
        overlay_hub.set_artwork(&overlay_settings, overlay_config(&overlay_settings));
        // Like the overlay, a damaged OBS record reverts to off instead of blocking startup.
        let obs_settings = store.load_obs_settings().unwrap_or_default();
        let obs_has_password = store.has_obs_password().unwrap_or(false);
        let (bili_session, startup_status, startup_status_error) = match store.load_bili_session() {
            Ok(session) => (session, String::new(), false),
            Err(error) => (
                None,
                format!(
                    "已保存的 B 站登录无法读取（{}），请重新扫码登录",
                    display(error)
                ),
                true,
            ),
        };
        let bili_user_id = bili_session.as_ref().map(BiliSession::user_id);
        // Lake exposes the owner's room controls after account login. Migrate
        // the retired experimental switch without starting or stopping a stream.
        if bili_user_id.is_some() && !prefs.broadcast_console {
            prefs.broadcast_console = true;
            store.save_desktop_preferences(&prefs).map_err(display)?;
        }
        let bili_profile = bili_session
            .as_ref()
            .and_then(BiliSession::profile)
            .cloned();
        let paths = std::fs::read(data_dir.join("desktop-paths.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<DesktopPaths>(&bytes).ok())
            .unwrap_or_default();
        let local_services = LocalServices::new(paths.dots_dir, paths.gpt_sovits_dir);
        // Prepare the built-in decoder on first launch. Audio setup retries if
        // a transient filesystem error prevented this optional warm-up.
        if !native_login_trial {
            let _ = embedded_ffmpeg::ensure(&data_dir);
        }
        if !isolated_preview {
            let _ = diagnostics::init(&data_dir);
        }
        let app = Self(Arc::new(Mutex::new(Controller {
            store,
            prefs,
            local_services,
            network_disabled,
            verified_watch: None,
            saved_account_qr: false,
            isolated_preview,
            #[cfg(feature = "native-login-trial")]
            native_login_trial,
            shutdown: CancellationToken::new(),
            status: startup_status,
            status_error: startup_status_error,
            bili_user_id,
            bili_profile,
            bili_profile_epoch: 0,
            #[cfg(feature = "qa-broadcast")]
            broadcast_fixture: None,
            #[cfg(feature = "qa-native-chat")]
            chat_fixture: None,
            broadcast: broadcast::BroadcastState::default(),
            broadcast_session: broadcast_sessions::BroadcastSessionTracker::default(),
            broadcast_receiver_epoch: 0,
            broadcast_receiver_started_at: 0,
            moderation: moderation::ModerationState::default(),
            chat_send: chat_send::ChatSendState::default(),
            qr: QrView {
                status: "idle",
                ..Default::default()
            },
            qr_generation: 0,
            qr_cancel: CancellationToken::new(),
            qr_busy: false,
            qr_last_poll: None,
            bili_qr: None,
            native_bili_qr: None,
            doubao_qr: None,
            doubao_connection: None,
            doubao_web_login: DoubaoWebLoginView {
                status: "idle",
                ..Default::default()
            },
            doubao_web_connection: None,
            doubao_web_generation: 0,
            doubao_web_cancel: CancellationToken::new(),
            live: None,
            last_live: LiveSnapshot::default(),
            live_history: danmakuvoice_engine::live_history::LiveHistory::default(),
            carried_events: Vec::new(),
            connecting: false,
            live_receive_only: false,
            generation: 0,
            live_generation: 0,
            start_cancel: CancellationToken::new(),
            audition_cancel: CancellationToken::new(),
            activity_gate: Arc::new(AsyncMutex::new(())),
            stopping: false,
            pending_stops: 0,
            reconfiguring: false,
            audition_starting: false,
            scheduler: None,
            audio: None,
            #[cfg(feature = "qa-audio-output")]
            resident_audio: None,
            resume_live_after_default_device_change: false,
            default_device_resume_epoch: 0,
            explicit_stop_epoch: 0,
            startup_connection_attempted: false,
            devices: if isolated_preview {
                json!([])
            } else {
                devices_json()
            },
            config_snapshot: None,
            config_revision: 0,
            migration: None,
            overlay_settings,
            overlay_hub,
            overlay_broadcast_observation: None,
            overlay_server: None,
            overlay_error: None,
            overlay_assets: None,
            overlay_gate: Arc::new(AsyncMutex::new(())),
            obs_settings,
            obs_has_password,
            obs_detected: if isolated_preview {
                None
            } else {
                broadcast::detect_obs()
            },
            obs_status: json!({"state": "idle"}),
            obs_activity: broadcast::ObsActivity::default(),
        })));
        if !native_login_trial {
            app.lock()?.ensure_first_default(None)?;
            app.lock()?.ensure_overlay_token()?;
        }
        Ok(app)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Controller>, String> {
        self.0
            .lock()
            .map_err(|_| "应用状态无法访问，请重新启动".into())
    }

    #[cfg(windows)]
    pub(crate) fn valid_startup_revision(&self, revision: u64) -> Result<bool, String> {
        let state = self.lock()?;
        Ok(!state.shutdown.is_cancelled()
            && state.config_snapshot.is_some()
            && state.config_revision == revision)
    }

    pub fn data_dir(&self) -> Result<PathBuf, String> {
        Ok(self.lock()?.store.data_dir().to_owned())
    }

    /// The encrypted session carries a small display cache. Refresh only once
    /// at launch/login; failure never blocks room lookup, reception or playback.
    pub async fn refresh_bili_profile(&self) {
        let _ = self
            .refresh_bili_profile_with(|session| async move {
                let client = QrLoginClient::new().map_err(display)?;
                tokio::time::timeout(Duration::from_secs(5), client.account_profile(&session))
                    .await
                    .map_err(|_| "账号资料请求超时".to_owned())?
                    .map_err(display)
            })
            .await;
    }

    async fn refresh_bili_profile_with<F, Fut>(&self, lookup: F) -> Result<(), String>
    where
        F: FnOnce(BiliSession) -> Fut,
        Fut: std::future::Future<Output = Result<BiliAccountProfile, String>>,
    {
        let (epoch, mut session) = {
            let state = self.lock()?;
            if state.shutdown.is_cancelled() || state.network_disabled {
                return Ok(());
            }
            let Some(session) = state.store.load_bili_session().map_err(display)? else {
                return Ok(());
            };
            (state.bili_profile_epoch, session)
        };
        let shutdown = self.shutdown_token()?;
        let profile = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return Ok(()),
            result = lookup(session.clone()) => result?,
        };
        session.set_profile(profile).map_err(display)?;
        let mut state = self.lock()?;
        if state.bili_profile_epoch != epoch || state.bili_user_id != Some(session.user_id()) {
            return Ok(());
        }
        if state.bili_profile.as_ref() != session.profile() {
            state.store.save_bili_session(&session).map_err(display)?;
            state.bili_profile = session.profile().cloned();
        }
        Ok(())
    }

    fn require_network(&self) -> Result<(), String> {
        let state = self.lock()?;
        if state.shutdown.is_cancelled() {
            return Err("程序正在退出".into());
        }
        if state.network_disabled {
            Err("这是离线测试窗口。请关闭此窗口后直接打开正式程序。".into())
        } else {
            Ok(())
        }
    }

    /// A changed Windows default device invalidates the CPAL stream and its
    /// sample format. Rebuild the shared playback queue, then reconnect the
    /// live listener once an output device is available again. Explicit user
    /// disconnects clear the pending reconnect in `stop`.
    pub async fn reconcile_default_output(&self) {
        let change_epoch = match self.lock() {
            Ok(state) => (!state.shutdown.is_cancelled()
                && state.prefs.output == audio::OutputSelection::Default
                && !state.reconfiguring
                && !state.stopping
                && !state.connecting
                && !state.audition_starting
                && state.audio.as_ref().is_some_and(|output| {
                    output.writer.disconnected() || output.default_device_changed()
                }))
            .then_some(state.explicit_stop_epoch),
            Err(_) => return,
        };
        if let Some(observed_epoch) = change_epoch {
            let Ok(transition) = self.begin_reconfiguration() else {
                return;
            };
            let was_live = self
                .lock()
                .ok()
                .and_then(|state| {
                    (!state.stopping && state.explicit_stop_epoch == observed_epoch).then(|| {
                        state
                            .live
                            .as_ref()
                            .is_some_and(|live| live.snapshot().running)
                    })
                })
                .unwrap_or(false);
            if self
                .lock()
                .is_ok_and(|state| state.stopping || state.explicit_stop_epoch != observed_epoch)
            {
                return;
            }
            if let Err(error) = self.stop(true).await {
                if let Ok(mut state) = self.lock() {
                    state.status = format!("切换默认输出设备失败：{error}");
                    state.status_error = true;
                }
                return;
            }
            if let Ok(mut state) = self.lock() {
                if state.shutdown.is_cancelled() {
                    return;
                }
                state.audio = None;
                state.scheduler = None;
                state.devices = devices_json();
                state.config_snapshot = None;
                state.resume_live_after_default_device_change =
                    was_live && state.explicit_stop_epoch == observed_epoch;
                state.default_device_resume_epoch = observed_epoch;
                state.status = if was_live {
                    "系统默认输出设备已变化或中断，正在恢复直播播报".into()
                } else {
                    "系统默认输出设备已变化或中断，下次播报将使用新设备".into()
                };
                state.status_error = false;
            }
            drop(transition);
        }
        let resume_epoch = self
            .lock()
            .map(|state| {
                (!state.shutdown.is_cancelled()
                    && state.resume_live_after_default_device_change
                    && state.explicit_stop_epoch == state.default_device_resume_epoch
                    && state.prefs.output == audio::OutputSelection::Default
                    && !state.reconfiguring
                    && !state.stopping
                    && !state.connecting)
                    .then_some(state.default_device_resume_epoch)
            })
            .ok()
            .flatten();
        let Some(resume_epoch) = resume_epoch else {
            return;
        };
        #[cfg(test)]
        assert!(
            !crate::isolated_unit_host(),
            "unexpected physical output probe in an isolated test"
        );
        if !audio::default_output_available() {
            if let Ok(mut state) = self.lock() {
                state.status = "系统默认输出设备不可用，等待设备恢复 [DV-A01]".into();
                state.status_error = true;
            }
            return;
        }
        // Opening the new output before reconnecting avoids repeated B站
        // connection attempts while a device exists but its driver is not
        // yet able to start a CPAL stream.
        if let Ok(mut state) = self.lock() {
            if state.shutdown.is_cancelled()
                || state.explicit_stop_epoch != resume_epoch
                || !state.resume_live_after_default_device_change
                || state.reconfiguring
                || state.stopping
                || state.connecting
                || state.prefs.output != audio::OutputSelection::Default
            {
                return;
            }
            if let Err(error) = state.ensure_audio() {
                state.status = format!("默认输出设备尚未就绪：{error}");
                state.status_error = true;
                return;
            }
            state.resume_live_after_default_device_change = false;
        }
        match self
            .connect_with_intent(None, None, Some(resume_epoch))
            .await
        {
            Ok(()) => {
                if let Ok(mut state) = self.lock() {
                    state.status.clear();
                    state.status_error = false;
                }
            }
            Err(error) => {
                if let Ok(mut state) = self.lock() {
                    state.resume_live_after_default_device_change = state
                        .audio
                        .as_ref()
                        .is_some_and(|output| output.writer.disconnected());
                    state.status = format!("默认输出设备已恢复，但重新连接直播失败：{error}");
                    state.status_error = true;
                }
            }
        }
        if self
            .lock()
            .is_ok_and(|state| state.explicit_stop_epoch != resume_epoch)
        {
            // An explicit Stop may have raced with the device reconnect. It
            // must win even if the network connection completed afterward.
            let _ = self.stop(true).await;
        }
    }

    pub fn snapshot(&self) -> Result<Value, String> {
        self.snapshot_since(None)
    }

    /// The host supplies embedded fonts once the WebView assets exist, then
    /// the overlay starts if the user enabled it earlier.
    pub async fn start_overlay(&self, assets: AssetLoader) {
        if let Ok(mut state) = self.lock() {
            if state.shutdown.is_cancelled() {
                return;
            }
            state.overlay_assets = Some(assets);
        }
        let _ = self.apply_overlay().await;
    }

    /// Start or stop the loopback server to match the saved switch.
    async fn apply_overlay(&self) -> Result<(), String> {
        let gate = self.lock()?.overlay_gate.clone();
        let _guard = gate.lock().await;
        let (enabled, port, hub, assets) = {
            let state = self.lock()?;
            (
                state.overlay_settings.enabled,
                state.overlay_settings.port,
                state.overlay_hub.clone(),
                state.overlay_assets.clone(),
            )
        };
        if !enabled {
            let server = {
                let mut state = self.lock()?;
                if state.overlay_settings.enabled {
                    return Ok(());
                }
                state.overlay_error = None;
                state.overlay_hub.refresh_feed();
                state.overlay_server.take()
            };
            if let Some(server) = server {
                server.stop().await;
            }
            return Ok(());
        }
        if self.lock()?.overlay_server.is_some() {
            return Ok(());
        }
        let Some(assets) = assets else {
            // Commands can run before the window finished setup; start_overlay
            // applies the saved switch as soon as the assets are available.
            return Ok(());
        };
        let bound = OverlayServer::bind(port, hub, assets).await;
        let stale_server = {
            let mut state = self.lock()?;
            if state.shutdown.is_cancelled()
                || !state.overlay_settings.enabled
                || state.overlay_server.is_some()
            {
                bound.ok()
            } else {
                match bound {
                    Ok(server) => {
                        if server.port() != state.overlay_settings.port {
                            let mut settings = state.overlay_settings.clone();
                            settings.port = server.port();
                            state
                                .store
                                .save_overlay_settings(&settings)
                                .map_err(display)?;
                            state.overlay_settings = settings;
                        }
                        state.overlay_server = Some(server);
                        state.overlay_hub.refresh_feed();
                        state.overlay_error = None;
                        // The bound port may differ from the saved one. Repair only an
                        // already managed OBS source after the feed can start.
                        state.invalidate_obs_activity(false);
                        drop(state);
                        self.schedule_existing_obs_overlay();
                        return Ok(());
                    }
                    Err(error) => {
                        state.overlay_error = Some(error.clone());
                        return Err(error);
                    }
                }
            }
        };
        if let Some(server) = stale_server {
            server.stop().await;
        }
        Ok(())
    }

    async fn save_overlay(&self, payload: &Value) -> Result<(), String> {
        let edited: OverlaySettings = parse(payload.get("settings").ok_or("缺少叠加层设置")?)?;
        {
            let mut state = self.lock()?;
            let merged = state.overlay_settings.with_edits_from(&edited);
            state
                .store
                .save_overlay_settings(&merged)
                .map_err(display)?;
            if state.overlay_settings.enabled != merged.enabled
                || state.overlay_settings.port != merged.port
            {
                state.invalidate_obs_activity(false);
            }
            state
                .overlay_hub
                .set_artwork(&merged, overlay_config(&merged));
            state.overlay_settings = merged;
        }
        self.apply_overlay().await
    }

    fn save_overlay_title(&self, payload: &Value) -> Result<(), String> {
        let title = required_str(payload, "title")?.trim();
        if !(1..=OVERLAY_TITLE_LIMIT).contains(&title.chars().count()) {
            return Err(format!("叠加层主标题须为 1–{OVERLAY_TITLE_LIMIT} 个字"));
        }
        let mut state = self.lock()?;
        if !state.overlay_settings.enabled {
            return Err("请先启用 OBS 叠加层".into());
        }
        let mut settings = state.overlay_settings.clone();
        settings.title = title.to_owned();
        state
            .store
            .save_overlay_settings(&settings)
            .map_err(display)?;
        state
            .overlay_hub
            .set_artwork(&settings, overlay_config(&settings));
        state.overlay_settings = settings;
        Ok(())
    }

    /// Feed pages and independently recover a previously managed OBS source.
    /// Neither the feed nor recovery depends on a visible settings panel.
    pub async fn run_overlay_feed(&self) {
        // Dropping a scheduler/room must not cause a closed watch to spin.
        async fn changed<T>(watch: &mut Option<tokio::sync::watch::Receiver<T>>) {
            if let Some(rx) = watch {
                if rx.changed().await.is_err() {
                    *watch = None;
                }
            } else {
                std::future::pending().await
            }
        }
        let Ok(shutdown) = self.shutdown_token() else {
            return;
        };
        let Ok(mut interest) = self.lock().map(|s| s.overlay_hub.feed_changes()) else {
            return;
        };
        let mut cursor = OverlayCursor::default();
        let clock = Duration::from_millis(150);
        let mut audio = tokio::time::interval(clock);
        audio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut recovery = tokio::time::interval(broadcast::OBS_RECOVERY_INTERVAL);
        recovery.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        'rebind: loop {
            // Subscribe before the first snapshot. Later notifications can
            // be merged, since ingress and playback have independent stores.
            interest.mark_unchanged();
            let (enabled, mut live, mut queue) = {
                let Ok(state) = self.lock() else { return };
                let on = state.overlay_server.is_some() || state.overlay_hub.native_active();
                if on {
                    let mut queue = state.scheduler.as_ref().map(SchedulerHandle::state);
                    if let Some(rx) = &mut queue {
                        rx.mark_unchanged();
                    }
                    (true, state.live.as_ref().map(|l| l.subscribe()), queue)
                } else {
                    cursor.primed = false;
                    (false, None, None)
                }
            };
            let mut dirty = enabled;
            let mut timing = false;
            loop {
                if dirty && self.overlay_tick(&mut cursor).is_err() {
                    return;
                }
                let playing = queue.as_ref().is_some_and(|rx| {
                    rx.borrow()
                        .current
                        .as_ref()
                        .is_some_and(|job| job.origin == JobOrigin::Live)
                });
                if playing && !timing {
                    audio.reset();
                }
                timing = playing;
                dirty = true;
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => return,
                    change = interest.changed() => {
                        if change.is_err() { return; }
                        continue 'rebind;
                    }
                    scheduled = recovery.tick() => {
                        self.schedule_obs_overlay_recovery_at(false,scheduled);
                        dirty = false;
                    }
                    _ = changed(&mut live) => {}
                    _ = changed(&mut queue) => {}
                    _ = audio.tick(), if playing => {}
                }
            }
        }
    }

    pub(crate) fn overlay_tick(&self, cursor: &mut OverlayCursor) -> Result<(), String> {
        #[cfg(feature = "qa-audio-output")]
        preview_obs::count_overlay_tick();
        let (
            hub,
            settings,
            live,
            current,
            writer,
            tts,
            connecting,
            (mut session, mut replay_after_ms),
        ) = {
            let state = self.lock()?;
            if state.overlay_server.is_none() && !state.overlay_hub.native_active() {
                cursor.primed = false;
                return Ok(());
            }
            (
                state.overlay_hub.clone(),
                state.overlay_settings.clone(),
                state.live.clone(),
                state
                    .scheduler
                    .as_ref()
                    .and_then(|scheduler| scheduler.state().borrow().current.clone()),
                {
                    let output = state.audio.as_ref().map(|audio| audio.writer.clone());
                    #[cfg(feature = "qa-audio-output")]
                    let output = output.or_else(|| state.resident_audio.clone());
                    output
                },
                state.prefs.tts_enabled,
                state.connecting,
                state.overlay_hub.replay_boundary(),
            )
        };
        let snapshot = live.as_ref().map(|live| live.snapshot());
        let connection = if connecting {
            "connecting"
        } else {
            snapshot
                .as_ref()
                .filter(|snapshot| snapshot.running)
                .map_or("stopped", |snapshot| room_state(&snapshot.room_state).0)
        };
        hub.set_status(json!({
            "connection": connection,
            "tts": tts,
            "words": snapshot.as_ref().map_or(0, |snapshot| snapshot.received),
        }));
        let key = live.as_ref().map_or(0, |live| Arc::as_ptr(live) as usize);
        if key != cursor.controller {
            cursor.controller = key;
            cursor.last = None;
            // connect/stop normally clear synchronously. This still covers
            // other receiver replacements without advancing the session twice.
            if cursor.primed
                && cursor.session == session
                && let Some(boundary) = hub.clear_session_items(session)
            {
                (session, replay_after_ms) = boundary;
            }
        }
        cursor.session = session;
        let current = overlay_reading_job(current, replay_after_ms);
        let reading_job = current.as_ref().map(|job| job.id);
        if let Some(snapshot) = &snapshot {
            publish_overlay_results(
                &hub,
                &settings,
                cursor,
                &snapshot.recent_results,
                now_ms(),
                (session, replay_after_ms),
                reading_job,
            );
        }
        cursor.primed = true;
        let reading = current
            .map(|job| {
                let progress = writer
                    .as_ref()
                    .map(|writer| writer.progress())
                    .filter(|progress| progress.job_id == job.id)
                    .unwrap_or_default();
                json!({
                    "job_id": job.id,
                    "played_ms": progress.played_ms,
                    "queued_ms": progress.queued_ms,
                    "chars": job.preview.final_text.chars().count(),
                })
            })
            .unwrap_or(Value::Null);
        hub.set_session_reading(reading, session);
        Ok(())
    }

    /// Export only an already-allocated isolated profile. This avoids the
    /// dispatcher's user-status side effects and has no destination parameter.
    pub(crate) fn configuration_export_bytes(&self) -> Result<Vec<u8>, String> {
        let state = self.lock()?;
        if !state.isolated_preview || !state.network_disabled {
            return Err("配置导出预览需要隔离离线档案".into());
        }
        let export = state.store.export_configuration().map_err(display)?;
        serde_json::to_vec_pretty(&export).map_err(display)
    }

    /// Read-only, fixed synthetic events for the isolated native rules pane.
    /// Unlike a dispatch, reading cannot clear a notice or append a diagnostic.
    pub(super) fn preview_isolated_rule_sample(
        &self,
        sample: crate::preview_rule_toggles::sample::RuleSampleRequest,
    ) -> Result<RulePreview, String> {
        let state = self.lock()?;
        if !state.isolated_preview || !state.network_disabled {
            return Err("规则样例仅限隔离离线预览".into());
        }
        if state.config_snapshot.is_none() || sample.revision != state.config_revision {
            return Err("规则已更新，请重新预览".into());
        }
        state.preview_event(&sample.event())
    }

    pub(crate) fn native_update_checks(&self) -> Result<bool, String> {
        Ok(self.lock()?.saved_account_qr)
    }

    pub fn network_disabled(&self) -> Result<bool, String> {
        Ok(self.lock()?.network_disabled)
    }

    pub fn snapshot_since(&self, known_revision: Option<u64>) -> Result<Value, String> {
        // Declared before the lock, so exited process trees end after it is
        // released. The polling command runs this on a blocking thread.
        let mut exited = Vec::new();
        let mut state = self.lock()?;
        exited.extend(state.local_services.dots.take_exited());
        exited.extend(state.local_services.gpt_sovits.take_exited());
        if state.config_snapshot.is_none() {
            for kind in [Kind::Dots, Kind::GptSovits] {
                if let Ok(endpoint) = state.local_service_endpoint(kind, None) {
                    state
                        .local_services
                        .get_mut(kind)
                        .observe_endpoint(&endpoint);
                }
            }

            let connections = state.store.connections().map_err(display)?;
            let fish_audio_settings = connections
                .iter()
                .filter(|connection| connection.settings.provider() == Provider::FishAudio)
                .map(|connection| {
                    state
                        .store
                        .fish_audio_settings(&connection.id)
                        .map(|settings| (connection.id.clone(), settings))
                        .map_err(display)
                })
                .collect::<Result<std::collections::BTreeMap<_, _>, _>>()?;
            let bindings: Vec<Value> = state
                .store
                .binding_records()
                .map_err(display)?
                .into_iter()
                .map(|r| json!({"id":r.id,"binding":r.binding}))
                .collect();
            let voices: Vec<Value> = dobao::voice_catalog()
                .iter()
                .map(|v| json!({"id":v.id,"name":v.name}))
                .collect();
            #[cfg(windows)]
            let startup_enabled = !state.isolated_preview
                && std::env::current_exe()
                    .ok()
                    .and_then(|exe| crate::startup::is_enabled(&exe, state.store.data_dir()).ok())
                    .unwrap_or(false);
            #[cfg(not(windows))]
            let startup_enabled = false;
            state.config_snapshot = Some(json!({
                "app_version": env!("CARGO_PKG_VERSION"),
                "native_update_checks": state.saved_account_qr,
                "update_channel": if crate::package::installed_root()?.is_some() {
                    "store"
                } else if state.isolated_preview && !state.saved_account_qr {
                    "offline_preview"
                } else {
                    "github"
                },
                "connections":connections,
                "fish_audio_settings":fish_audio_settings,
                "presets":state.store.presets().map_err(display)?,
                "bindings":bindings,"assets":state.store.assets().map_err(display)?,
                "rules":state.store.load_rules().map_err(display)?,
                "live_settings":state.store.load_live_settings().map_err(display)?,
                "devices":state.devices,"doubao_voices":voices,"startup_enabled":startup_enabled,
            }));
            state.config_revision = state.config_revision.wrapping_add(1);
        }
        let config = state
            .config_snapshot
            .as_ref()
            .expect("initialized snapshot");
        let room = config["live_settings"]["room_id"].as_u64();
        let config_unchanged = known_revision == Some(state.config_revision);
        let mut snapshot = if config_unchanged {
            json!({})
        } else {
            config.clone()
        };
        let live = state
            .live
            .as_ref()
            .map(|live| live.snapshot())
            .unwrap_or_else(|| state.last_live.clone());
        state.observe_broadcast_received(&live, broadcast_sessions::observed_now())?;
        // Between a speech-mode stop and the restarted session, the stopped
        // session's events are already part of the carried chat.
        let events = if state.live.is_none() && !state.carried_events.is_empty() {
            state.carried_events.clone()
        } else {
            carried_chat(&state.carried_events, &live.recent_events)
        };
        let queue = state
            .scheduler
            .as_ref()
            .map(|s| s.state().borrow().clone())
            .unwrap_or_default();
        let (live_state, live_message) = room_state(&live.room_state);
        let device_lost = state
            .audio
            .as_ref()
            .is_some_and(|a| a.writer.disconnected());
        let status_message = if device_lost {
            "输出设备已断开，请在设置中重新应用设备 [DV-A07]".to_owned()
        } else if state.status_error {
            danmakuvoice_engine::error_codes::tag(&state.status, "DV-X00")
        } else {
            state.status.clone()
        };
        let (doubao_expired, doubao_pause) =
            state.doubao_status(dobao::DoubaoClient::process_pause_reason);
        let dynamic = json!({
            "live_history": state.live_history.stats(),
            "config_revision": state.config_revision,
            "config_unchanged": config_unchanged,
            "onboarding_done":state.prefs.onboarding_done,
            "setup":{"verified_watch":state.watched_canonical(room).is_some(),"mode":"account","uid":state.prefs.broadcaster_uid,"room_id":room,"tts_enabled":state.prefs.tts_enabled},
            "account":{"user_id":state.bili_user_id,"name":state.bili_profile.as_ref().map(|p| &p.name),"avatar_url":state.bili_profile.as_ref().and_then(|p| p.avatar_url.as_deref())}, "qr":state.qr,
            "live":{"running":live.running,"connecting":state.connecting,"room_id":live.room_id.or(room),"state":if state.connecting {"connecting"} else {live_state},"message":live_message,"reconnect_code":reconnect_code(&live.room_state),"received":live.received,"events":events,"errors":live.errors,"no_voice":live.no_voice,"audience":state.live.as_ref().map(|live| live.audience_snapshot()).unwrap_or_default()},
            "queue":queue_json(&queue), "preferences":state.prefs,
            "playback": state.audio.as_ref().map(|audio| {
                let progress = audio.writer.progress();
                json!({"job_id": progress.job_id, "played_ms": progress.played_ms, "queued_ms": progress.queued_ms})
            }),
            "received_emotes_error":live.emote_lookup_error,
            "status":{"error":state.status_error || device_lost,"message":status_message},
            "data_dir":state.store.data_dir(),
            "network_disabled":state.network_disabled,
            // The saved Doubao login still exists but the service rejected or paused it;
            // settings offer a new QR login or manual resume until resolved.
            "native_doubao_sign_in": state.saved_account_qr,
            "doubao_login_expired": doubao_expired,
            "doubao_pause_reason": doubao_pause,
            "doubao_web_login": state.doubao_web_login,
            "overlay":state.overlay_view(),
            "obs":{"settings":state.obs_settings,"has_password":state.obs_has_password,"status":state.obs_view_status(),"detected":state.obs_detected,"local":state.obs_settings.is_local()}
        });
        if state.saved_account_qr {
            let scope = native_console::ConsoleScope::new(&state, room);
            state.broadcast.discard_stale_private(scope);
        }
        snapshot["broadcast"] = state.broadcast.view();
        if state.saved_account_qr {
            snapshot["broadcast"]["scope"] = json!(native_console::ConsoleScope::new(&state, room));
        }
        let own_room = state.broadcast.room.as_ref().map(|room| room.room_id);
        snapshot["broadcast"]["last_session"] = json!(
            state
                .broadcast_session
                .summary(state.bili_user_id, own_room)
        );
        snapshot["broadcast"]["session_active"] =
            json!(state.broadcast_session.active(state.bili_user_id, own_room));
        snapshot["moderation"] = state.moderation.view();
        snapshot["chat_send"] = state.chat_send.view();
        if state.saved_account_qr {
            snapshot["chat_send"]["scope"] = json!(NativeChatScope::new(&state, room));
        }
        let Value::Object(dynamic) = dynamic else {
            unreachable!("dynamic snapshot is an object")
        };
        snapshot
            .as_object_mut()
            .expect("configuration object")
            .extend(dynamic);
        snapshot["local_services"] = json!({
            "dots": state.local_services.dots.view(),
            "gpt_sovits": state.local_services.gpt_sovits.view(),
        });
        Ok(snapshot)
    }

    /// Read the runtime archive without rebuilding or serializing the entire UI
    /// snapshot. Session-bound cursors must never reveal another room's history.
    pub fn history_page(
        &self,
        session: &str,
        before: Option<u64>,
        limit: usize,
        viewer: Option<&str>,
    ) -> Result<danmakuvoice_engine::live_history::HistoryPage, String> {
        self.history_page_impl(session, before, limit, viewer, |_| {})
    }

    fn history_page_impl(
        &self,
        session: &str,
        before: Option<u64>,
        limit: usize,
        viewer: Option<&str>,
        after_shaping: impl FnOnce(&danmakuvoice_engine::live_history::HistoryPage),
    ) -> Result<danmakuvoice_engine::live_history::HistoryPage, String> {
        let selected = {
            let state = self.lock()?;
            if before == Some(0) {
                return Err("历史游标无效".into());
            }
            if viewer.is_some_and(|value| value.len() > 300) {
                return Err("观众标识过长".into());
            }
            state.live_history.clone()
        };
        // Event cloning and catalog enrichment need the selected archive,
        // not exclusive access to the controller's settings and commands.
        let page = selected
            .page(session, before, limit, viewer)
            .map_err(str::to_owned)?;
        after_shaping(&page);
        // Account changes replace the entire archive; room or broadcast
        // changes can rotate its session in place. Validate both again after
        // enrichment, while the controller still owns the checked archive.
        let state = self.lock()?;
        state
            .live_history
            .confirm_current_session(&selected, &page.stats.session_id)
            .map_err(str::to_owned)?;
        Ok(page)
    }

    pub async fn dispatch(&self, action: &str, payload: Value) -> Result<Value, String> {
        let shutdown = {
            let state = self.lock()?;
            #[cfg(feature = "native-login-trial")]
            if state.native_login_trial {
                return Err("原生临时登录试用不接受通用命令".into());
            }
            state.shutdown.clone()
        };
        if shutdown.is_cancelled() {
            return Err("程序正在退出".into());
        }
        let observation_only =
            matches!(action, "obs.refresh" | "obs.overlay.sync" | "live.history")
                || action == "local_services.check" && bool_field(&payload, "automatic", false);
        if matches!(action, "queue.stop" | "live.disconnect") {
            let mut state = self.lock()?;
            state.explicit_stop_epoch = state.explicit_stop_epoch.wrapping_add(1);
        }
        let anonymous_reception_requested = matches!(action, "live.connect" | "live.save")
            && payload.get("authenticated").and_then(Value::as_bool) == Some(false);
        if !anonymous_reception_requested
            && matches!(
                action,
                "queue.stop"
                    | "live.disconnect"
                    | "live.connect"
                    | "onboarding.finish"
                    | "onboarding.reset"
                    | "bili.use_account"
                    | "bili.logout"
            )
        {
            self.lock()?.carried_events.clear();
        }
        let result = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return Err("程序正在退出".into()),
            result = self.execute(action, payload) => result,
        }
        .map_err(|error| {
            danmakuvoice_engine::error_codes::tag(
                error,
                danmakuvoice_engine::error_codes::command_code(action),
            )
        });
        {
            let mut state = self.lock()?;
            // Failed actions may have written a partial result before an
            // error. Never retain a pre-dispatch configuration in that case.
            if !observation_only {
                if command_changes_configuration(action) {
                    state.config_snapshot = None;
                }
                match &result {
                    Ok(_) => {
                        state.status.clear();
                        state.status_error = false;
                    }
                    Err(error) => {
                        state.status = error.clone();
                        state.status_error = true;
                    }
                }
            }
        }
        let operation = result?;
        let mut snapshot = self.snapshot()?;
        if !operation.is_null() {
            snapshot["result"] = operation;
        }
        Ok(snapshot)
    }

    async fn execute(&self, action: &str, mut payload: Value) -> Result<Value, String> {
        if self.lock()?.reconfiguring
            && !matches!(
                action,
                "queue.stop"
                    | "live.disconnect"
                    | "bili.qr.cancel"
                    | "doubao.qr.cancel"
                    | "doubao.web.cancel"
            )
        {
            return Err("正在应用设置，请稍候".into());
        }
        match action {
            "live.history" => {
                let session = required_str(&payload, "session_id")?;
                let before = payload
                    .get("before")
                    .map(|value| {
                        value
                            .as_u64()
                            .filter(|value| *value > 0)
                            .ok_or("历史游标无效")
                    })
                    .transpose()?;
                let limit = payload
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(100)
                    .clamp(1, 100) as usize;
                let viewer = payload.get("viewer").and_then(Value::as_str);
                return serde_json::to_value(self.history_page(session, before, limit, viewer)?)
                    .map_err(display);
            }
            action if action.starts_with("bili.chat.") => {
                return self.chat_send_command(action, &payload).await;
            }
            action if action.starts_with("bili.moderation.") => {
                return self.moderation_command(action, &payload).await;
            }
            action if action.starts_with("bili.broadcast.") => {
                return self.broadcast_command(action, &payload).await;
            }
            "data.clear" => {
                confirmed(&payload)?;
                return self.clear_data(None, || Ok(())).await;
            }
            "bili.qr.begin" => self.begin_bili().await?,
            "bili.qr.poll" => self.poll_bili().await?,
            "bili.use_account" => self.use_account().await?,
            "local_services.save" => self.save_local_directory(&payload).await?,
            "local_services.check" => self.check_local_service(&payload).await?,
            "local_services.start" => self.start_local_service(&payload).await?,
            "local_services.stop" => self.stop_local_service(&payload).await?,
            "fish.connect" => return self.connect_fish(&mut payload).await,
            "fish.voice.lookup" => return self.lookup_fish_voice(&payload).await,
            "presets.default" | "references.save" => {
                self.execute_local(action, payload)?;
                let app = self.clone();
                tokio::spawn(async move { app.auto_start_preferred_service().await });
            }
            "dots.voice.save" => {
                let result = self.execute_local(action, payload)?;
                let app = self.clone();
                tokio::spawn(async move { app.auto_start_preferred_service().await });
                return Ok(result);
            }
            "doubao.qr.begin" => {
                self.begin_doubao(payload.get("connection_id").and_then(Value::as_str))
                    .await?
            }
            "doubao.qr.poll" => self.poll_doubao().await?,
            "doubao.resume" => {
                if !dobao::DoubaoClient::resume_recoverable_pause()
                    && dobao::DoubaoClient::login_rejected()
                {
                    return Err("豆包登录已失效，请重新扫码登录".into());
                }
            }
            "bili.qr.cancel" | "doubao.qr.cancel" => self.lock()?.cancel_qr(),
            "doubao.web.cancel" => {
                self.cancel_doubao_web_login(None);
            }
            "onboarding.anonymous" => return Err(ANONYMOUS_DISABLED.into()),
            "onboarding.finish" => {
                let enabled = bool_field(&payload, "tts_enabled", true);
                let connect = bool_field(&payload, "connect", true);
                self.finish_onboarding(enabled, connect).await?;
            }
            "onboarding.reset" => {
                let _transition = self.begin_reconfiguration()?;
                self.stop(false).await?;
                let mut state = self.lock()?;
                state.update_onboarding_preferences(|prefs| prefs.onboarding_done = false)?;
                state.cancel_qr();
            }
            "live.connect" => {
                self.connect(payload.get("authenticated").and_then(Value::as_bool))
                    .await?
            }
            "live.disconnect" => self.stop(false).await?,
            "live.audience.refresh" | "live.audience.more" => {
                self.require_network()?;
                let controller = {
                    let state = self.lock()?;
                    state.live.clone().ok_or("请先连接直播间")?
                };
                controller
                    .request_audience(action == "live.audience.more")
                    .await
                    .map_err(display)?;
            }
            "queue.stop" => self.stop(true).await?,
            "queue.jump" => {
                let id = payload
                    .get("id")
                    .and_then(|value| {
                        value
                            .as_u64()
                            .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
                    })
                    .ok_or("播报编号无效")?;
                let scheduler = self.lock()?.scheduler.clone();
                let jumped = match scheduler {
                    Some(s) => s.jump_to(id).await.map_err(display)?,
                    None => false,
                };
                if !jumped {
                    return Err("这条弹幕已经读过或不在待读列表中".into());
                }
            }
            "queue.skip" | "queue.clear" => {
                let scheduler = self.lock()?.scheduler.clone();
                if let Some(s) = scheduler {
                    if action == "queue.skip" {
                        s.skip_current().await.map_err(display)?;
                    } else {
                        s.clear_pending().await.map_err(display)?;
                    }
                }
            }
            "bili.logout" => {
                confirmed(&payload)?;
                let _transition = self.begin_reconfiguration()?;
                self.logout_bili(None).await?;
            }
            "connections.clear_credential" => {
                confirmed(&payload)?;
                let id = required_str(&payload, "id")?;
                let _transition = self.begin_reconfiguration()?;
                self.stop(true).await?;
                let mut state = self.lock()?;
                let is_doubao = state
                    .store
                    .connections()
                    .map_err(display)?
                    .iter()
                    .any(|c| c.id == id && c.settings.provider() == Provider::Doubao);
                state
                    .store
                    .clear_connection_credential(id)
                    .map_err(display)?;
                if is_doubao {
                    dobao::DoubaoClient::resume_after_confirmed_login();
                }
            }
            "connections.save" | "connections.delete" => {
                let result = self.execute_local(action, payload)?;
                self.reconcile_local_services().await;
                return Ok(result);
            }
            "connections.probe" => return self.probe(required_str(&payload, "id")?).await,
            "audition" => self.audition(&payload, false).await?,
            "assets.audition" => {
                self.audition(&json!({"asset_id":required_str(&payload, "id")?}), false)
                    .await?;
            }
            "audition.catalog" => {
                let mut request = payload.clone();
                request["catalog"] = json!(true);
                self.audition(&request, false).await?;
            }
            "audio.test" => self.audition(&payload, true).await?,
            "configuration.import" => {
                confirmed(&payload)?;
                let path = absolute_path(required_str(&payload, "path")?)?;
                if std::fs::metadata(&path).map_err(display)?.len() > 16 * 1024 * 1024 {
                    return Err("配置备份超过 16 MiB 限制".into());
                }
                let export: ConfigurationExport =
                    serde_json::from_slice(&std::fs::read(path).map_err(display)?)
                        .map_err(display)?;
                let _transition = self.begin_reconfiguration()?;
                self.stop(true).await?;
                let backup_path = {
                    let mut state = self.lock()?;
                    state.restore_configuration(&export)?
                };
                self.reconcile_local_services().await;
                return Ok(
                    json!({"backup_path":backup_path,"connections":export.connections.len(),"presets":export.presets.len(),"bindings":export.bindings.len()}),
                );
            }
            "preferences.save" => self.preferences(&payload).await?,
            "overlay.save" => self.save_overlay(&payload).await?,
            "overlay.title.save" => self.save_overlay_title(&payload)?,
            "overlay.token.reset" => {
                let mut state = self.lock()?;
                let mut settings = state.overlay_settings.clone();
                settings.token = new_overlay_token();
                state
                    .store
                    .save_overlay_settings(&settings)
                    .map_err(display)?;
                state.overlay_hub.set_token(&settings.token);
                state.overlay_settings = settings;
                state.invalidate_obs_activity(false);
                drop(state);
                self.schedule_existing_obs_overlay();
            }
            "obs.save" => self.save_obs(&payload)?,
            "obs.password" => self.save_obs_password(&payload)?,
            "obs.test" => return self.test_obs().await,
            "obs.refresh" => return self.refresh_obs_status().await,
            "obs.bitrate.get" => return self.get_obs_bitrate().await,
            "obs.bitrate.set" => return self.set_obs_bitrate(&payload).await,
            "obs.launch" => return self.launch_obs().await,
            "obs.overlay.add" => return self.add_overlay_to_obs(&payload).await,
            "obs.overlay.sync" => return self.sync_existing_obs_overlay(&payload).await,
            "overlay.test" => {
                let state = self.lock()?;
                if state.overlay_server.is_none() && !state.overlay_hub.native_active() {
                    return Err("请先启用 OBS 叠加层".into());
                }
                let kind = payload
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("danmaku");
                state
                    .overlay_hub
                    .publish_item(overlay_demo_item(kind, &state.overlay_settings)?);
            }
            "migration.apply" => {
                confirmed(&payload)?;
                let _transition = self.begin_reconfiguration()?;
                self.stop(true).await?;
                return self.execute_local(action, payload);
            }
            _ => return self.execute_local(action, payload),
        }
        Ok(Value::Null)
    }

    fn execute_local(&self, action: &str, mut payload: Value) -> Result<Value, String> {
        let mut state = self.lock()?;
        match action {
            "live.save" => {
                if payload.get("authenticated").and_then(Value::as_bool) == Some(false) {
                    return Err(ANONYMOUS_DISABLED.into());
                }
                let changes_room = payload.get("room_id").is_some();
                if changes_room
                    && (state.connecting
                        || state.live.as_ref().is_some_and(|l| l.snapshot().running))
                {
                    return Err("请先断开直播间再更改房间".into());
                }
                let mut settings = state.store.load_live_settings().map_err(display)?;
                let previous_room = settings.room_id;
                if payload.get("room_id").is_some() {
                    settings.room_id = Some(positive_id(&payload["room_id"])?);
                }
                if let Some(merge) = payload.get("gift_merge") {
                    settings.gift_merge = parse(merge)?;
                }
                if changes_room {
                    state.moderation.invalidate();
                    state.chat_send.invalidate();
                }
                state.store.save_live_settings(&settings).map_err(display)?;
                if previous_room != settings.room_id {
                    // Group settings and rejected edits are not room switches.
                    // Only the committed new room relinquishes the carried chat.
                    state.carried_events.clear();
                    state.live_history = danmakuvoice_engine::live_history::LiveHistory::default();
                }
                state.save_preferences()?;
            }
            "connections.save" => {
                let mut connection: ServiceConnection = parse(&payload["connection"])?;
                if connection.id.trim().is_empty() {
                    connection.id = Uuid::new_v4().to_string();
                }
                if connection.name.trim().is_empty() {
                    return Err("请填写连接名称".into());
                }
                let secret = payload
                    .get_mut("credential")
                    .map(Value::take)
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .map(Zeroizing::new);
                if let Some(secret) = secret.as_ref().filter(|s| !s.trim().is_empty())
                    && connection.settings.provider() == Provider::Doubao
                {
                    dobao::validate_cookie_header(secret).map_err(display)?;
                }
                if secret.as_ref().is_some_and(|s| !s.trim().is_empty())
                    && connection.settings.provider() == Provider::FishAudio
                {
                    return Err("请使用 Fish Audio 登录入口验证 API Key".into());
                }
                let saved_doubao_secret = connection.settings.provider() == Provider::Doubao
                    && secret.as_ref().is_some_and(|s| !s.trim().is_empty());
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_connection_with_credential(
                            &connection,
                            secret
                                .as_ref()
                                .filter(|s| !s.trim().is_empty())
                                .map(|s| s.as_bytes()),
                        )?;
                        if connection.settings.provider() == Provider::Doubao
                            && store
                                .connections()?
                                .iter()
                                .any(|saved| saved.id == connection.id && saved.has_credential)
                        {
                            Controller::ensure_doubao_default_in(store, &connection.id)
                        } else {
                            Controller::ensure_first_default_in(store, None)
                        }
                    })
                    .map_err(display)?;
                if saved_doubao_secret {
                    dobao::DoubaoClient::resume_after_confirmed_login();
                }
                return Ok(json!({"id":connection.id}));
            }
            "connections.delete" => {
                confirmed(&payload)?;
                let id = required_str(&payload, "id")?;
                let is_doubao = state
                    .store
                    .connections()
                    .map_err(display)?
                    .iter()
                    .any(|c| c.id == id && c.settings.provider() == Provider::Doubao);
                state.store.delete_connection(id).map_err(display)?;
                if is_doubao {
                    dobao::DoubaoClient::resume_after_confirmed_login();
                }
            }
            "presets.save" => {
                let mut preset: VoicePreset = parse(&payload["preset"])?;
                if preset.id.trim().is_empty() {
                    preset.id = Uuid::new_v4().to_string();
                }
                state.save_preset(&mut preset)?;
                return Ok(json!({"id":preset.id}));
            }
            "fish.voice.save" => {
                let connection_id = required_str(&payload, "connection_id")?;
                let id_or_url = required_str(&payload, "id_or_url")?;
                let name = required_str(&payload, "name")?;
                let preset = state
                    .store
                    .with_savepoint(|store| {
                        let preset = store.save_fish_voice(connection_id, id_or_url, name)?;
                        Controller::ensure_first_default_in(store, Some(&preset.id))?;
                        Ok(preset)
                    })
                    .map_err(display)?;
                return serde_json::to_value(preset).map_err(display);
            }
            "fish.voices.restore_builtin" => {
                let connection_id = required_str(&payload, "connection_id")?;
                let created = state
                    .store
                    .with_savepoint(|store| {
                        let created = store.restore_builtin_fish_voices(connection_id)?;
                        Controller::ensure_first_default_in(store, None)?;
                        Ok(created)
                    })
                    .map_err(display)?;
                return serde_json::to_value(created).map_err(display);
            }
            "fish.settings.get" => {
                let settings = state
                    .store
                    .fish_audio_settings(required_str(&payload, "connection_id")?)
                    .map_err(display)?;
                return serde_json::to_value(settings).map_err(display);
            }
            "fish.settings.save" => {
                let settings: FishPlaybackSettings = parse(&payload["settings"])?;
                state
                    .store
                    .save_fish_audio_settings(required_str(&payload, "connection_id")?, &settings)
                    .map_err(display)?;
            }
            "dots.voice.save" => {
                let mut preset: VoicePreset = parse(&payload["preset"])?;
                let profile: ReferenceProfile = parse(&payload["profile"])?;
                state.save_dots_preset(
                    &mut preset,
                    &profile,
                    bool_field(&payload, "make_preferred", false),
                )?;
                return Ok(json!({"id":preset.id}));
            }
            "presets.delete" => {
                confirmed(&payload)?;
                state
                    .store
                    .delete_preset(required_str(&payload, "id")?)
                    .map_err(display)?;
            }
            "presets.remove" => {
                confirmed(&payload)?;
                state.remove_preset(required_str(&payload, "id")?)?;
            }
            "presets.default" => {
                state.set_default_preset(payload.get("id").and_then(Value::as_str))?;
            }
            "bindings.save" => {
                let binding: VoiceBinding = parse(&payload["binding"])?;
                if binding.enabled
                    && !binding.user_id.is_some_and(|id| id > 0)
                    && binding.user_name.is_none()
                {
                    return Err("启用用户绑定前须填写观众 UID 或名称".into());
                }
                let id = payload
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                state.store.save_binding(&id, &binding).map_err(display)?;
                return Ok(json!({"id":id}));
            }
            "bindings.delete" => {
                confirmed(&payload)?;
                state
                    .store
                    .delete_binding(required_str(&payload, "id")?)
                    .map_err(display)?;
            }
            "rules.save" => {
                let mut rules: RuleSet = parse(&payload["rules"])?;
                let prior = state.store.load_rules().map_err(display)?;
                if payload["rules"]["events"]
                    .get("filter_bilibili_emoticons")
                    .is_none()
                {
                    rules.events.filter_bilibili_emoticons = prior.events.filter_bilibili_emoticons;
                }
                // Older frontends do not know about backend-only entry speech.
                // Saving another rule must preserve its switch and template.
                if payload["rules"]["events"].get("entry_on").is_none() {
                    rules.events.entry_on = prior.events.entry_on;
                }
                if payload["rules"]["templates"].get("entry").is_none() {
                    rules.templates.entry = prior.templates.entry.clone();
                }
                if payload["rules"].get("preferred_presets").is_none() {
                    rules.preferred_presets = prior.preferred_presets.clone();
                }
                if payload["rules"].get("viewer_readings").is_none() {
                    rules.viewer_readings = prior.viewer_readings.clone();
                }
                rules.default_preset_explicitly_cleared =
                    if rules.default_preset_id == prior.default_preset_id {
                        prior.default_preset_explicitly_cleared
                    } else {
                        rules.default_preset_id.is_none()
                    };
                if rules.default_preset_id != prior.default_preset_id
                    && let Some(id) = &rules.default_preset_id
                    && let Some(preset) = state
                        .store
                        .presets()
                        .map_err(display)?
                        .into_iter()
                        .find(|preset| &preset.id == id)
                {
                    rules
                        .preferred_presets
                        .insert(preset.provider, preset.id.clone());
                }
                state.store.save_rules(&rules).map_err(display)?;
            }
            "rules.preview" => {
                let preview = state.preview(&payload)?;
                return Ok(preview_json(&preview));
            }
            "models.scan" => {
                let path = absolute_path(required_str(&payload, "path")?)?;
                return serde_json::to_value(scan_sovits_models(&path).map_err(display)?)
                    .map_err(display);
            }
            "references.save" => {
                let profile: ReferenceProfile = parse(&payload["profile"])?;
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_reference_profile(&profile)?;
                        Controller::ensure_first_default_in(store, None)
                    })
                    .map_err(display)?;
            }
            "references.list" => {
                let connection_id = required_str(&payload, "connection_id")?;
                let profiles = state
                    .store
                    .reference_profiles(connection_id)
                    .map_err(display)?;
                let records: Vec<_> = profiles
                    .into_iter()
                    .map(|profile| json!({"profile":profile}))
                    .collect();
                return Ok(Value::Array(records));
            }
            "assets.import" => {
                let path = absolute_path(required_str(&payload, "path")?)?;
                let name = required_str(&payload, "name")?;
                let asset = state.store.import_asset(&path, name).map_err(display)?;
                return serde_json::to_value(asset).map_err(display);
            }
            "assets.replace" => {
                confirmed(&payload)?;
                let path = absolute_path(required_str(&payload, "path")?)?;
                state
                    .store
                    .replace_asset(required_str(&payload, "id")?, &path)
                    .map_err(display)?;
            }
            "assets.delete" => {
                confirmed(&payload)?;
                state
                    .store
                    .delete_asset(required_str(&payload, "id")?)
                    .map_err(display)?;
            }
            "devices.refresh" => state.devices = devices_json(),
            "startup.set" => {
                if state.shutdown.is_cancelled() || state.network_disabled {
                    return Err("离线测试窗口不能设置开机启动，请在正式程序中设置".into());
                }
                #[cfg(windows)]
                crate::startup::set_enabled(
                    &std::env::current_exe().map_err(display)?,
                    state.store.data_dir(),
                    bool_field(&payload, "enabled", false),
                )
                .map_err(display)?;
                #[cfg(not(windows))]
                return Err("此版本仅支持 Windows 开机启动".into());
            }
            "configuration.export" => {
                let path = absolute_path(required_str(&payload, "path")?)?;
                let export = state.store.export_configuration().map_err(display)?;
                let bytes = serde_json::to_vec_pretty(&export).map_err(display)?;
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .map_err(display)?;
                file.write_all(&bytes).map_err(display)?;
                file.sync_all().map_err(display)?;
                return Ok(json!({"path":path}));
            }
            "diagnostics.report" => {
                let text =
                    build_diagnostics_report(&state, dobao::DoubaoClient::process_pause_reason);
                return Ok(json!({"text": text}));
            }
            "migration.preview" => {
                let path = absolute_path(required_str(&payload, "path")?)?;
                let preview = legacy::preview_legacy_config_file(&path).map_err(display)?;
                let result = serde_json::to_value(&preview).map_err(display)?;
                state.migration = Some((path, preview));
                return Ok(result);
            }
            "migration.cancel" => state.migration = None,
            "migration.apply" => {
                confirmed(&payload)?;
                if state.connecting
                    || state.audition_starting
                    || state.live.is_some()
                    || state
                        .scheduler
                        .as_ref()
                        .is_some_and(|s| s.state().borrow().accepting)
                {
                    return Err("播放活动已改变，请停止全部后重新确认导入".into());
                }
                let (path, preview) = state
                    .migration
                    .as_ref()
                    .cloned()
                    .ok_or("请先预览旧配置并核对选择")?;
                let v = &payload["options"];
                let options = LegacyImportOptions {
                    import_rules: bool_field(v, "import_rules", false),
                    import_live_settings: bool_field(v, "import_live_settings", false),
                    selected_sound_ids: v
                        .get("selected_sound_ids")
                        .map(parse)
                        .transpose()?
                        .unwrap_or_default(),
                    import_connections: bool_field(v, "import_connections", false),
                    import_pending_bindings: bool_field(v, "import_pending_bindings", false),
                    replace_existing_rules: bool_field(v, "replace_existing_rules", false),
                    replace_existing_live_settings: bool_field(
                        v,
                        "replace_existing_live_settings",
                        false,
                    ),
                };
                let report = migration::apply_confirmed_legacy_import_with_finalize(
                    &mut state.store,
                    &path,
                    &preview,
                    &options,
                    |store| Controller::ensure_first_default_in(store, None),
                )
                .map_err(display)?;
                state.migration = None;
                return Ok(
                    json!({"backup_path":report.backup_path,"rules_imported":report.rules_imported,"live_settings_imported":report.live_settings_imported,"sounds_imported":report.sounds_imported,"connections_created":report.connections_created,"presets_created":report.presets_created,"pending_bindings_created":report.pending_bindings_created,"excluded":report.excluded}),
                );
            }
            _ => return Err("不支持的操作".into()),
        }
        state.status = String::new();
        state.status_error = false;
        Ok(Value::Null)
    }
}

impl Application {
    async fn logout_bili(&self, reviewed: Option<native_room::NativeLogout>) -> Result<(), String> {
        {
            let mut state = self.lock()?;
            if let Some(reviewed) = reviewed {
                reviewed.check(&state)?;
            }
            state.suspend_broadcast_observation(broadcast_sessions::observed_now())?;
            state.cancel_qr();
            state.broadcast.invalidate();
            state.moderation.invalidate();
            state.chat_send.invalidate();
        }
        self.stop(false).await?;
        let mut state = self.lock()?;
        let mut prefs = state.prefs.clone();
        prefs.authenticated = true;
        state
            .store
            .with_savepoint(|store| {
                store.clear_bili_session()?;
                store.save_desktop_preferences(&prefs)
            })
            .map_err(display)?;
        state.prefs = prefs;
        state.config_snapshot = None;
        state.bili_user_id = None;
        state.bili_profile = None;
        state.bili_profile_epoch = state.bili_profile_epoch.wrapping_add(1);
        state.last_live = LiveSnapshot::default();
        state.carried_events.clear();
        state.live_history = danmakuvoice_engine::live_history::LiveHistory::default();
        state.overlay_broadcast_observation = None;
        state.broadcast.invalidate();
        state.moderation.invalidate();
        state.chat_send.invalidate();
        Ok(())
    }
}

impl Controller {
    // Native account mode uses the isolated controller but can use Doubao.
    // Offline profiles must never read another profile's process-wide pause.
    fn doubao_status(
        &self,
        read_pause: impl FnOnce() -> Option<dobao::DoubaoPauseReason>,
    ) -> (bool, Option<&'static str>) {
        let pause = (!self.isolated_preview || self.saved_account_qr)
            .then(read_pause)
            .flatten();
        (
            pause == Some(dobao::DoubaoPauseReason::Authentication),
            pause.map(dobao::DoubaoPauseReason::as_str),
        )
    }

    fn restore_configuration(&mut self, export: &ConfigurationExport) -> Result<PathBuf, String> {
        let rollback = self.store.backup_before_legacy_import().map_err(display)?;
        self.store.import_configuration(export).map_err(display)?;
        self.moderation.invalidate();
        self.chat_send.invalidate();
        self.carried_events.clear();
        self.last_live = LiveSnapshot::default();
        self.live_history = danmakuvoice_engine::live_history::LiveHistory::default();
        self.overlay_broadcast_observation = None;
        self.config_snapshot = None;
        Ok(rollback)
    }

    fn save_dots_preset(
        &mut self,
        preset: &mut VoicePreset,
        profile: &ReferenceProfile,
        make_preferred: bool,
    ) -> Result<(), String> {
        if preset.id.trim().is_empty() {
            preset.id = Uuid::new_v4().to_string();
        }
        if preset.provider != Provider::Dots || preset.name.trim().is_empty() {
            return Err("请填写 dots.tts 音色名称".into());
        }
        if !preset.speed.is_finite()
            || !(0.5..=2.0).contains(&preset.speed)
            || !preset.volume.is_finite()
            || !(0.0..=2.0).contains(&preset.volume)
        {
            return Err("语速须在 0.5–2，音量须在 0–2 之间".into());
        }
        self.store
            .with_savepoint(|store| {
                store.save_dots_voice_with_preference(preset, profile, make_preferred)?;
                Controller::ensure_first_default_in(store, Some(&preset.id))
            })
            .map_err(display)?;
        Ok(())
    }

    fn save_preset(&mut self, preset: &mut VoicePreset) -> Result<(), String> {
        validate_preset_fields(preset)?;
        if preset.provider == Provider::Doubao {
            preset.voice_id = dobao::normalize_voice_id(&preset.voice_id).map_err(display)?;
        }
        self.store
            .with_savepoint(|store| {
                store.save_preset(preset)?;
                Self::ensure_first_default_in(store, Some(&preset.id))
            })
            .map_err(display)
    }

    fn remove_preset(&mut self, id: &str) -> Result<(), String> {
        self.store
            .with_savepoint(|store| {
                let mut rules = store.load_rules()?;
                if rules.default_preset_id.as_deref() == Some(id) {
                    rules.default_preset_id = None;
                    rules.default_preset_explicitly_cleared = true;
                    store.save_rules(&rules)?;
                }
                store.delete_preset(id)
            })
            .map_err(display)
    }

    fn set_default_preset(&mut self, id: Option<&str>) -> Result<(), String> {
        let presets = self.store.presets().map_err(display)?;
        let selected = id
            .map(|id| {
                presets
                    .iter()
                    .find(|preset| preset.id == id)
                    .ok_or("声音预设不存在")
            })
            .transpose()?;
        let mut rules = self.store.load_rules().map_err(display)?;
        if let Some(preset) = selected
            && rules.default_preset_id.as_deref() != Some(preset.id.as_str())
            && matches!(preset.provider, Provider::Doubao | Provider::FishAudio)
        {
            let connected =
                self.store
                    .connections()
                    .map_err(display)?
                    .into_iter()
                    .any(|connection| {
                        connection.id == preset.connection_id && connection.has_credential
                    });
            if !connected {
                return Err(match preset.provider {
                    Provider::Doubao => "请先扫码连接豆包，再设为首选声音",
                    Provider::FishAudio => "请先连接 Fish Audio 账号，再设为首选声音",
                    _ => unreachable!(),
                }
                .into());
            }
        }
        rules.default_preset_id = id.map(str::to_owned);
        rules.default_preset_explicitly_cleared = id.is_none();
        if let Some(preset) = selected {
            rules
                .preferred_presets
                .insert(preset.provider, preset.id.clone());
        }
        self.store.save_rules(&rules).map_err(display)?;
        Ok(())
    }

    fn local_service_endpoint(
        &self,
        kind: Kind,
        connection_id: Option<&str>,
    ) -> Result<String, String> {
        let state = self;
        let rules = state.store.load_rules().map_err(display)?;
        let provider = match kind {
            Kind::Dots => Provider::Dots,
            Kind::GptSovits => Provider::GptSovits,
        };
        let presets = state.store.presets().map_err(display)?;
        // Match the voice shown by the service card, including older rules
        // without a remembered preset and deleted remembered voices.
        let selected_connection = presets
            .iter()
            .find(|preset| {
                preset.provider == provider
                    && rules.preferred_presets.get(&provider) == Some(&preset.id)
            })
            .or_else(|| {
                presets.iter().find(|preset| {
                    preset.provider == provider
                        && rules.default_preset_id.as_ref() == Some(&preset.id)
                })
            })
            .or_else(|| presets.iter().find(|preset| preset.provider == provider))
            .map(|preset| preset.connection_id.clone());
        let selected_connection = connection_id.map(str::to_owned).or(selected_connection);
        let mut fallback = None;
        for connection in state.store.connections().map_err(display)? {
            let endpoint = match (kind, connection.settings) {
                (Kind::Dots, ConnectionSettings::Dots { endpoint, .. })
                | (Kind::GptSovits, ConnectionSettings::GptSovits { endpoint, .. }) => endpoint,
                _ => continue,
            };
            if selected_connection.as_ref() == Some(&connection.id) {
                return Ok(endpoint);
            }
            if fallback.is_none() {
                fallback = Some(endpoint);
            }
        }
        if connection_id.is_some() {
            return Err("本地服务连接不存在或类型不一致".into());
        }
        fallback.ok_or_else(|| "请先保存本地服务连接".into())
    }

    fn save_desktop_paths(&self) -> Result<(), String> {
        let paths = DesktopPaths {
            dots_dir: self.local_services.dots.directory.clone(),
            gpt_sovits_dir: self.local_services.gpt_sovits.directory.clone(),
        };
        let bytes = serde_json::to_vec(&paths).map_err(display)?;
        let target = self.store.data_dir().join("desktop-paths.json");
        let temporary = self
            .store
            .data_dir()
            .join(format!("desktop-paths-{}.tmp", Uuid::new_v4()));
        let result = (|| -> Result<(), String> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(display)?;
            file.write_all(&bytes).map_err(display)?;
            file.sync_all().map_err(display)?;
            std::fs::rename(&temporary, target).map_err(display)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    fn update_onboarding_preferences(
        &mut self,
        update: impl FnOnce(&mut DesktopPreferences),
    ) -> Result<(), String> {
        let mut next = self.prefs.clone();
        update(&mut next);
        next.authenticated = true;
        self.store
            .save_desktop_preferences(&next)
            .map_err(display)?;
        self.prefs = next;
        self.overlay_hub.refresh_feed();
        self.config_snapshot = None;
        Ok(())
    }

    fn save_preferences(&mut self) -> Result<(), String> {
        self.prefs.authenticated = true;
        self.config_snapshot = None;
        self.store
            .save_desktop_preferences(&self.prefs)
            .map_err(display)
    }

    fn cancel_qr(&mut self) {
        self.native_bili_qr = None;
        self.qr_cancel.cancel();
        self.qr_cancel = CancellationToken::new();
        self.qr_generation = self.qr_generation.wrapping_add(1);
        self.qr = QrView {
            status: "idle",
            ..Default::default()
        };
        self.bili_qr = None;
        self.doubao_qr = None;
        self.doubao_connection = None;
        self.qr_busy = false;
        self.qr_last_poll = None;
    }

    fn begin_qr(&mut self, provider: &'static str) -> (u64, CancellationToken) {
        self.cancel_qr();
        self.qr.provider = Some(provider);
        self.qr.status = "waiting";
        self.qr.message = "正在获取二维码".into();
        self.qr_busy = true;
        (self.qr_generation, self.qr_cancel.clone())
    }

    fn qr_poll_ready(&mut self, provider: &str) -> bool {
        if self.qr.provider != Some(provider)
            || self.qr_busy
            || self
                .qr_last_poll
                .is_some_and(|p| p.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        self.qr_busy = true;
        self.qr_last_poll = Some(Instant::now());
        true
    }

    fn validate_default_voice(&self) -> Result<(), String> {
        let rules = self.store.load_rules().map_err(display)?;
        let presets = self.store.presets().map_err(display)?;
        let Some(id) = rules.default_preset_id else {
            // The engine can play a managed sound clip without a TTS preset.
            // Explicit UID or name bindings can select a voice independently
            // of the default. Imported legacy names do not count here.
            let bound_voice = self
                .store
                .bindings()
                .map_err(display)?
                .iter()
                .any(|binding| {
                    binding.enabled
                        && binding.platform == "bilibili"
                        && (binding.user_id.is_some_and(|user_id| user_id > 0)
                            || binding
                                .user_name
                                .as_deref()
                                .is_some_and(|name| binding.matches_explicit_name(name)))
                        && presets.iter().any(|preset| preset.id == binding.preset_id)
                });
            return if rules.sounds.is_empty() && !bound_voice {
                Err("请先选择默认声音、用户声音绑定或关键词音效，或关闭播报".into())
            } else {
                Ok(())
            };
        };
        let preset = presets
            .iter()
            .find(|p| p.id == id)
            .ok_or("默认声音已不存在")?;
        if matches!(preset.provider, Provider::Doubao | Provider::FishAudio) {
            let connection = self
                .store
                .connections()
                .map_err(display)?
                .into_iter()
                .find(|c| c.id == preset.connection_id)
                .ok_or("默认声音连接不存在")?;
            if !connection.has_credential {
                return Err("默认声音还未登录，请扫码后继续".into());
            }
        }
        Ok(())
    }

    fn ensure_overlay_token(&mut self) -> Result<(), String> {
        if self.overlay_settings.token.is_empty() {
            let mut settings = self.overlay_settings.clone();
            settings.token = new_overlay_token();
            self.store
                .save_overlay_settings(&settings)
                .map_err(display)?;
            self.overlay_settings = settings;
        }
        self.overlay_hub.set_token(&self.overlay_settings.token);
        Ok(())
    }

    fn overlay_view(&self) -> Value {
        let settings = &self.overlay_settings;
        let port = self
            .overlay_server
            .as_ref()
            .map_or(settings.port, OverlayServer::port);
        json!({
            "settings": settings,
            "running": self.overlay_server.is_some(),
            "port": port,
            "url": format!("http://127.0.0.1:{port}/overlay?token={}", settings.token),
            "error": self.overlay_error,
            "clients": self.overlay_hub.clients(),
            "obs_clients": self.overlay_hub.obs_health().0,
            "preview": self.overlay_hub.replay_snapshot(),
        })
    }

    fn ensure_first_default(&mut self, preferred_id: Option<&str>) -> Result<(), String> {
        Self::ensure_first_default_in(&mut self.store, preferred_id).map_err(display)
    }

    fn ensure_first_default_in(
        store: &mut DataStore,
        preferred_id: Option<&str>,
    ) -> Result<(), StorageError> {
        let mut rules = store.load_rules()?;
        if rules.default_preset_explicitly_cleared {
            return Ok(());
        }
        let presets = store.presets()?;
        // A selected preset remains the user's choice even while its service
        // is offline. Only a missing/deleted selection needs repair.
        if let Some(preset) = rules
            .default_preset_id
            .as_ref()
            .and_then(|id| presets.iter().find(|preset| &preset.id == id))
        {
            if rules.preferred_presets.get(&preset.provider) != Some(&preset.id) {
                rules
                    .preferred_presets
                    .insert(preset.provider, preset.id.clone());
                store.save_rules(&rules)?;
            }
            return Ok(());
        }
        let mut candidates = presets.iter().collect::<Vec<_>>();
        if let Some(id) = preferred_id
            && let Some(index) = candidates.iter().position(|preset| preset.id == id)
        {
            let preferred = candidates.remove(index);
            candidates.insert(0, preferred);
        }
        let mut device = None;
        for preset in candidates {
            // A connection alone, or a cloud voice without login, is not a
            // playable first choice. Use the same prepare gate as audition.
            if preset.provider == Provider::Doubao {
                let has_credential = store.connections()?.iter().any(|connection| {
                    connection.id == preset.connection_id && connection.has_credential
                });
                if !has_credential {
                    continue;
                }
                if device.is_none() {
                    device = Some(store.load_or_create_dobao_device()?);
                }
            }
            let preview = RulePreview::voice_audition(preset.clone(), "试听")?;
            if PreparedPlayback::from_store(store, &preview, device.as_ref()).is_ok() {
                rules.default_preset_id = Some(preset.id.clone());
                rules
                    .preferred_presets
                    .insert(preset.provider, preset.id.clone());
                store.save_rules(&rules)?;
                break;
            }
        }
        Ok(())
    }

    fn confirm_doubao_login(
        &mut self,
        target: &DoubaoLoginTarget,
        cookie: &[u8],
        cancel: &CancellationToken,
    ) -> Result<bool, String> {
        let connection = match target.purpose {
            VoiceLoginPurpose::Setup => doubao_connection_for_login(&self.store, &target.id)?,
            VoiceLoginPurpose::Reauthorize => self
                .store
                .connections()
                .map_err(display)?
                .into_iter()
                .find(|c| c.id == target.id && c.settings.provider() == Provider::Doubao)
                .ok_or("豆包连接不存在")?,
        };
        if !save_confirmed_doubao_credential(
            &mut self.store,
            &connection,
            cookie,
            cancel,
            dobao::DoubaoClient::resume_after_confirmed_login,
        )? {
            return Ok(false);
        }
        self.config_snapshot = None;
        if target.purpose == VoiceLoginPurpose::Setup {
            self.store.load_or_create_dobao_device().map_err(display)?;
            self.ensure_doubao_default(&target.id)?;
        }
        Ok(true)
    }

    fn ensure_doubao_default(&mut self, connection_id: &str) -> Result<(), String> {
        self.config_snapshot = None;
        self.store
            .with_savepoint(|store| Self::ensure_doubao_default_in(store, connection_id))
            .map_err(display)
    }

    fn ensure_doubao_default_in(
        store: &mut DataStore,
        connection_id: &str,
    ) -> Result<(), StorageError> {
        let presets = store.presets()?;
        let existing = presets
            .iter()
            .find(|p| p.connection_id == connection_id && p.provider == Provider::Doubao);
        let id = if let Some(preset) = existing {
            preset.id.clone()
        } else {
            let preset = VoicePreset {
                id: Uuid::new_v4().to_string(),
                name: "温柔桃子".into(),
                connection_id: connection_id.into(),
                provider: Provider::Doubao,
                voice_id: DEFAULT_VOICE_ID.into(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            };
            store.save_preset(&preset)?;
            preset.id
        };
        Self::ensure_first_default_in(store, Some(&id))
    }

    fn prepare_asset_audition(
        &self,
        id: &str,
    ) -> Result<(RulePreview, Arc<PreparedPlayback>), String> {
        let asset = self
            .store
            .asset(id)
            .map_err(display)?
            .ok_or_else(|| "音效素材不存在".to_owned())?;
        let preview = RulePreview {
            event: LiveEvent::danmaku(0, None, "", &asset.name),
            filtered_reason: None,
            final_text: asset.name.clone(),
            parts: vec![PlanPart::Sound {
                trigger: asset.name,
                asset_id: id.to_owned(),
            }],
            voice: None,
            default_voice: None,
            voice_from_binding: false,
            pending_legacy_binding: false,
        };
        let prepared =
            PreparedPlayback::from_store(&self.store, &preview, None).map_err(display)?;
        Ok((preview, prepared))
    }

    fn ensure_audio(&mut self) -> Result<SchedulerHandle, String> {
        if self.shutdown.is_cancelled() {
            return Err("程序正在退出".into());
        }
        if self.audio.as_ref().is_some_and(|a| a.writer.disconnected()) {
            return Err("输出设备已断开，请在设置中重新应用设备 [DV-A07]".into());
        }
        if let Some(scheduler) = &self.scheduler {
            return Ok(scheduler.clone());
        }
        let ffmpeg = embedded_ffmpeg::ensure(self.store.data_dir())?;
        #[cfg(test)]
        if crate::isolated_unit_host() {
            // The reconnect test deliberately requests a nonexistent device.
            // Answer from the same empty inventory as devices_json, without CPAL.
            if let audio::OutputSelection::Named(name) = &self.prefs.output {
                return Err(display(audio::AudioError::DeviceNotFound(name.clone())));
            }
            panic!("unexpected physical output in an isolated test");
        }
        let output =
            AudioOutput::open(&self.prefs.output, self.prefs.playback_volume()).map_err(display)?;
        let executor = PlaybackExecutor::new(output.writer.clone(), &ffmpeg).map_err(display)?;
        let scheduler = scheduler::spawn(Arc::new(executor));
        self.audio = Some(output);
        self.scheduler = Some(scheduler.clone());
        self.overlay_hub.refresh_feed();
        Ok(scheduler)
    }

    fn preferred_local_service(&self) -> Result<Option<(Kind, String)>, String> {
        let Some(default_id) = self.store.load_rules().map_err(display)?.default_preset_id else {
            return Ok(None);
        };
        let Some(preset) = self
            .store
            .presets()
            .map_err(display)?
            .into_iter()
            .find(|preset| preset.id == default_id)
        else {
            return Ok(None);
        };
        let kind = match preset.provider {
            Provider::Dots => Kind::Dots,
            Provider::GptSovits => Kind::GptSovits,
            _ => return Ok(None),
        };
        let connection = self
            .store
            .connections()
            .map_err(display)?
            .into_iter()
            .find(|connection| connection.id == preset.connection_id)
            .ok_or("首选声音的服务连接不存在")?;
        let endpoint = match connection.settings {
            ConnectionSettings::Dots { endpoint, .. }
            | ConnectionSettings::GptSovits { endpoint, .. } => endpoint,
            _ => return Err("首选声音的服务类型不一致".into()),
        };
        Ok(Some((kind, endpoint)))
    }

    fn preview(&self, payload: &Value) -> Result<RulePreview, String> {
        let event: LiveEvent = parse(&payload["event"])?;
        self.preview_event(&event)
    }

    fn preview_event(&self, event: &LiveEvent) -> Result<RulePreview, String> {
        let rules = self.store.load_rules().map_err(display)?;
        rules
            .preview(
                event,
                &self.store.presets().map_err(display)?,
                &self.store.bindings().map_err(display)?,
            )
            .map_err(display)
    }
}

impl Application {
    async fn use_account(&self) -> Result<(), String> {
        self.use_account_with_lookup(|session| async move {
            let client = QrLoginClient::new().map_err(display)?;
            client.own_room_id(&session).await.map_err(display)
        })
        .await
    }

    async fn use_account_with_lookup<F, Fut>(&self, lookup: F) -> Result<(), String>
    where
        F: FnOnce(BiliSession) -> Fut,
        Fut: std::future::Future<Output = Result<u64, String>>,
    {
        self.require_network()?;
        let (generation, cancel, session, uid) = {
            let mut state = self.lock()?;
            let session = state
                .store
                .load_bili_session()
                .map_err(display)?
                .ok_or("请先扫码登录 B 站账号")?;
            state.cancel_qr();
            let uid = session.user_id();
            state.bili_user_id = Some(uid);
            (state.qr_generation, state.qr_cancel.clone(), session, uid)
        };
        let room = tokio::select! {
            _ = cancel.cancelled() => return Ok(()),
            result = lookup(session) => result?,
        };
        self.commit_room_resolution(generation, &cancel, uid, room)
            .await?;
        Ok(())
    }

    async fn commit_room_resolution(
        &self,
        generation: u64,
        cancel: &CancellationToken,
        uid: u64,
        room: u64,
    ) -> Result<bool, String> {
        self.commit_room_resolution_inner(generation, cancel, uid, room, None)
            .await
    }

    async fn commit_room_resolution_inner(
        &self,
        generation: u64,
        cancel: &CancellationToken,
        uid: u64,
        room: u64,
        native_deadline: Option<Instant>,
    ) -> Result<bool, String> {
        let native_transition = {
            let mut state = self.lock()?;
            if state.qr_generation != generation || cancel.is_cancelled() {
                return Ok(false);
            }
            if state
                .store
                .load_bili_session()
                .map_err(display)?
                .as_ref()
                .map(BiliSession::user_id)
                != Some(uid)
            {
                return Ok(false);
            }
            if let Some(deadline) = native_deadline {
                if Instant::now() >= deadline {
                    state.native_qr_room_failed(generation, NativeBiliRoomFailure::TimedOut);
                    return Ok(false);
                }
                // Validate and reserve reconfiguration under the same lock.
                if !state.native_qr_room_current(generation)? {
                    state.native_qr_room_failed(generation, NativeBiliRoomFailure::Cancelled);
                    return Ok(false);
                }
                if state.reconfiguring {
                    return Err("正在应用设置，请稍候".into());
                }
                state.reconfiguring = true;
                Some(ReconfigurationGuard(self.clone()))
            } else {
                None
            }
        };
        let (_legacy_transition, _native_transition) = if let Some(transition) = native_transition {
            let lease = Arc::new(transition);
            self.finish_native_bili_stop(Some(lease.clone())).await?;
            (None, Some(lease))
        } else {
            let transition = self.begin_reconfiguration()?;
            self.stop(false).await?;
            (Some(transition), None)
        };
        let mut state = self.lock()?;
        if state.qr_generation != generation || cancel.is_cancelled() {
            return Ok(false);
        }
        if state
            .store
            .load_bili_session()
            .map_err(display)?
            .as_ref()
            .map(BiliSession::user_id)
            != Some(uid)
        {
            return Ok(false);
        }
        if let Some(deadline) = native_deadline {
            if Instant::now() >= deadline {
                state.native_qr_room_failed(generation, NativeBiliRoomFailure::TimedOut);
                return Ok(false);
            }
            if !state.native_qr_room_current(generation)? {
                state.native_qr_room_failed(generation, NativeBiliRoomFailure::Cancelled);
                return Ok(false);
            }
        }
        let mut settings = state.store.load_live_settings().map_err(display)?;
        settings.room_id = Some(room);
        state.moderation.invalidate();
        state.chat_send.invalidate();
        let mut prefs = state.prefs.clone();
        prefs.authenticated = true;
        prefs.broadcaster_uid = Some(uid);
        state
            .store
            .with_savepoint(|store| {
                store.save_live_settings(&settings)?;
                store.save_desktop_preferences(&prefs)
            })
            .map_err(display)?;
        state.prefs = prefs;
        state.config_snapshot = None;
        if native_deadline.is_some() {
            state.native_qr_room_ready(generation, uid, room);
        }
        state.status.clear();
        state.status_error = false;
        Ok(true)
    }

    /// Once stop has updated pending_stops it must finish even if the native
    /// host drops its login task. Only stop is detached, never the room write.
    async fn finish_native_bili_stop(
        &self,
        lease: Option<Arc<ReconfigurationGuard>>,
    ) -> Result<(), String> {
        #[cfg(feature = "native-login-trial")]
        {
            let state = self.lock()?;
            if state.native_login_trial {
                // This fresh login-only role cannot start live/audio or
                // dispatch general commands. Do not spawn a stop actor that
                // could retain the private database beyond worker teardown.
                if !state.isolated_preview
                    || !state.network_disabled
                    || state.live.is_some()
                    || state.scheduler.is_some()
                    || state.audio.is_some()
                    || state.connecting
                    || state.stopping
                    || state.pending_stops != 0
                {
                    return Err("临时登录试用无法处理正在运行的接收任务".into());
                }
                return Ok(());
            }
        }
        let app = self.clone();
        tokio::spawn(async move {
            let _lease = lease;
            app.stop(false).await
        })
        .await
        .map_err(|_| "结束接收任务失败".to_owned())?
    }

    async fn begin_bili(&self) -> Result<(), String> {
        self.require_network()?;
        let (generation, cancel) = self.lock()?.begin_qr("bilibili");
        self.run_bili_begin(generation, cancel).await
    }

    async fn run_bili_begin(
        &self,
        generation: u64,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        let request = QrRequest::new(self, generation);
        let client = QrLoginClient::new().map_err(display)?;
        let result = tokio::select! {_=cancel.cancelled()=>return Ok(()),result=client.begin()=>result.map_err(display)};
        let mut state = self.lock()?;
        if state.qr_generation != generation {
            return Ok(());
        }
        match result {
            Ok(challenge) => {
                if state.native_qr_status_mut(generation).is_some() {
                    let expires_at = Instant::now() + challenge.time_left();
                    let pixels =
                        crate::NativeQrPixels::from_url(challenge.qr_url()).map_err(display)?;
                    state.native_qr_issued(generation, pixels, expires_at);
                    state.qr.image_data_url = None;
                } else {
                    state.qr.image_data_url = Some(qr_url_png(challenge.qr_url())?);
                }
                state.qr.message = "使用哔哩哔哩扫码登录".into();
                state.bili_qr = Some(Arc::new(AsyncMutex::new(challenge)));
            }
            Err(error) => {
                state.qr.message = error.clone();
                state.qr.status = "expired";
                request.finish(&mut state);
                return Err(error);
            }
        }
        request.finish(&mut state);
        Ok(())
    }

    async fn poll_bili(&self) -> Result<(), String> {
        self.require_network()?;
        let (generation, cancel, challenge) = {
            let mut state = self.lock()?;
            if state.native_bili_qr.is_some()
                || state.bili_qr.is_none()
                || !state.qr_poll_ready("bilibili")
            {
                return Ok(());
            }
            (
                state.qr_generation,
                state.qr_cancel.clone(),
                state.bili_qr.clone().expect("checked QR"),
            )
        };
        self.run_bili_poll(generation, cancel, challenge, None)
            .await
    }

    async fn run_bili_poll(
        &self,
        generation: u64,
        cancel: CancellationToken,
        challenge: Arc<AsyncMutex<QrChallenge>>,
        native_room_timeout: Option<Duration>,
    ) -> Result<(), String> {
        let request = QrRequest::new(self, generation);
        let client = QrLoginClient::new().map_err(display)?;
        let (result, finished) = tokio::select! {
            _=cancel.cancelled()=>return Ok(()),
            result=async {
                let mut challenge = challenge.lock().await;
                let res = client.poll(&mut challenge).await;
                let finished = matches!(challenge.phase(), QrPhase::Complete | QrPhase::Expired);
                (res.map_err(display), finished)
            }=>result,
        };
        let applied = if let Some(room_timeout) = native_room_timeout {
            self.apply_native_bili_poll(request, &cancel, result, room_timeout, async |session| {
                client.own_room_id(&session).await
            })
            .await
        } else {
            self.apply_bili_poll(request, &cancel, result, |session| async move {
                client.own_room_id(&session).await.map_err(display)
            })
            .await
        };
        if applied.is_err() && finished {
            let mut state = self.lock()?;
            if state.qr_generation == generation && !cancel.is_cancelled() {
                state.qr.status = "expired";
                state.qr.image_data_url = None;
                state.bili_qr = None;
            }
        }
        applied
    }

    /// Applies one poll result; split from the request so the login commit
    /// can be exercised without a live QR code.
    async fn apply_bili_poll<F, Fut>(
        &self,
        request: QrRequest,
        cancel: &CancellationToken,
        result: Result<QrPoll, String>,
        own_room: F,
    ) -> Result<(), String>
    where
        F: FnOnce(BiliSession) -> Fut,
        Fut: std::future::Future<Output = Result<u64, String>>,
    {
        self.apply_bili_poll_inner(request, cancel, result, None, |session| async move {
            own_room(session)
                .await
                .map_err(|legacy_message| RoomLookupFailure {
                    reason: NativeBiliRoomFailure::LookupFailed,
                    legacy_message,
                })
        })
        .await
    }

    async fn apply_bili_poll_inner<F, Fut>(
        &self,
        request: QrRequest,
        cancel: &CancellationToken,
        result: Result<QrPoll, String>,
        native_room_timeout: Option<Duration>,
        own_room: F,
    ) -> Result<(), String>
    where
        F: FnOnce(BiliSession) -> Fut,
        Fut: std::future::Future<Output = Result<u64, RoomLookupFailure>>,
    {
        let generation = request.generation;
        if let Ok(QrPoll::Complete(session)) = result {
            let uid = session.user_id();
            let (had_live, refresh_profile) = {
                let mut state = self.lock()?;
                if state.qr_generation != generation || cancel.is_cancelled() {
                    return Ok(());
                }
                let had_live = state.live.as_ref().is_some_and(|l| l.snapshot().running);
                let room_origin = if native_room_timeout.is_some() {
                    Some((
                        state.store.load_live_settings().map_err(display)?.room_id,
                        state.prefs.broadcaster_uid,
                    ))
                } else {
                    None
                };
                state.suspend_broadcast_observation(broadcast_sessions::observed_now())?;
                let mut prefs = state.prefs.clone();
                prefs.authenticated = true;
                prefs.broadcast_console = true;
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_bili_session(&session)?;
                        store.save_desktop_preferences(&prefs)
                    })
                    .map_err(display)?;
                state.prefs = prefs;
                state.config_snapshot = None;
                state.broadcast.invalidate();
                state.moderation.invalidate();
                state.chat_send.invalidate();
                state.bili_user_id = Some(session.user_id());
                if let Some(room_origin) = room_origin {
                    state.native_qr_account_saved(generation, uid, room_origin);
                }
                state.live_history = danmakuvoice_engine::live_history::LiveHistory::default();
                state.overlay_broadcast_observation = None;
                state.bili_profile = None;
                state.bili_profile_epoch = state.bili_profile_epoch.wrapping_add(1);
                state.qr.image_data_url = None;
                state.qr.message = "登录成功，正在寻找直播间".into();
                state.bili_qr = None;
                (had_live, !state.network_disabled)
            };
            let native_deadline = native_room_timeout.map(|timeout| Instant::now() + timeout);
            if had_live {
                if native_room_timeout.is_some() {
                    let _ = self.finish_native_bili_stop(None).await;
                } else {
                    let _ = self.stop(false).await;
                }
            }
            // No detached owner of the fixture database: offline refresh
            // would immediately return without looking up the account anyway.
            if refresh_profile {
                let application = self.clone();
                tokio::spawn(async move {
                    application.refresh_bili_profile().await;
                });
            }
            let room = if let Some(deadline) = native_deadline {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Ok(()),
                    _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => Err(RoomLookupFailure::timed_out()),
                    result = own_room(session) => result.and_then(|room| if room > 0 { Ok(room) } else {
                        Err(RoomLookupFailure { reason: NativeBiliRoomFailure::Missing, legacy_message: "未找到本人直播间".into() })
                    }),
                }
            } else {
                tokio::select! {_=cancel.cancelled()=>return Ok(()),result=own_room(session)=>result}
            };
            match room {
                Ok(room) => {
                    let committed = if native_deadline.is_some() {
                        self.commit_room_resolution_inner(
                            generation,
                            cancel,
                            uid,
                            room,
                            native_deadline,
                        )
                        .await
                    } else {
                        self.commit_room_resolution(generation, cancel, uid, room)
                            .await
                    };
                    match committed {
                        Ok(false) => return Ok(()),
                        Ok(true) => {
                            let mut state = self.lock()?;
                            if state.qr_generation != generation || cancel.is_cancelled() {
                                return Ok(());
                            }
                            state.qr.status = "complete";
                            state.qr.message = "登录成功".into();
                            state.status.clear();
                            state.status_error = false;
                            request.finish(&mut state);
                        }
                        Err(error) => {
                            let mut state = self.lock()?;
                            if state.qr_generation == generation && !cancel.is_cancelled() {
                                state.qr.status = "expired";
                                state.qr.message = error.clone();
                                request.finish(&mut state);
                            }
                            return Err(error);
                        }
                    }
                }
                Err(error) => {
                    let mut state = self.lock()?;
                    if state.qr_generation != generation || cancel.is_cancelled() {
                        return Ok(());
                    }
                    state.qr.status = "expired";
                    state.qr.message =
                        "登录成功，但未找到本账号直播间；可以在下方填写主播 UID".into();
                    state.native_qr_room_failed(generation, error.reason);
                    request.finish(&mut state);
                    return Err(error.legacy_message);
                }
            }
            return Ok(());
        }
        let mut state = self.lock()?;
        if state.qr_generation != generation {
            return Ok(());
        }
        match result {
            Ok(QrPoll::WaitingForScan) => {
                state.native_qr_scanned(generation, false);
                state.qr.status = "waiting";
                state.qr.message = "使用哔哩哔哩扫码登录".into();
            }
            Ok(QrPoll::WaitingForConfirmation) => {
                state.native_qr_scanned(generation, true);
                state.qr.status = "scanned";
                state.qr.message = "请在手机上确认登录".into();
            }
            Ok(QrPoll::Expired) => {
                state.native_qr_expired(generation);
                state.qr.status = "expired";
                state.qr.message = "二维码已过期，点击刷新".into();
                state.qr.image_data_url = None;
                state.bili_qr = None;
            }
            Err(error) => {
                state.qr.message = error.clone();
                if error.contains("[DV-B06]") {
                    state.qr.status = "expired";
                    state.qr.image_data_url = None;
                    state.bili_qr = None;
                }
                request.finish(&mut state);
                return Err(error);
            }
            Ok(QrPoll::Complete(_)) => unreachable!(),
        }
        request.finish(&mut state);
        Ok(())
    }

    async fn begin_doubao(&self, requested_id: Option<&str>) -> Result<(), String> {
        self.require_network()?;
        let auth = DoubaoQrAuth::new().map_err(display)?;
        let (generation, cancel) = self.reserve_doubao(requested_id, None)?;
        self.issue_doubao(&auth, generation, cancel).await
    }

    fn reserve_doubao(
        &self,
        requested_id: Option<&str>,
        native_request: Option<(u64, &CancellationToken)>,
    ) -> Result<(u64, CancellationToken), String> {
        let mut state = self.lock()?;
        if let Some((revision, cancel)) = native_request
            && (cancel.is_cancelled()
                || !state.saved_account_qr
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision)
        {
            return Err("当前档案或声音设置已变更 / Profile or settings unavailable".into());
        }
        let target =
            DoubaoLoginTarget::resolve(&state.store, requested_id, native_request.is_some())?;
        let (generation, _) = state.begin_qr("doubao");
        if let Some((_, cancel)) = native_request {
            state.qr_cancel = cancel.child_token();
        }
        state.doubao_connection = Some(target);
        Ok((generation, state.qr_cancel.clone()))
    }

    async fn issue_doubao(
        &self,
        auth: &DoubaoQrAuth,
        generation: u64,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        let request = QrRequest::new(self, generation);
        let result = auth.start_qr_login(&cancel).await.map_err(display);
        let mut state = self.lock()?;
        if state.qr_generation != generation || cancel.is_cancelled() {
            return Ok(());
        }
        match result {
            Ok(session) => {
                state.qr.image_data_url = Some(qr_visual_png(session.qr_visual())?);
                state.qr.message = "使用豆包扫码，开启弹幕朗读".into();
                state.doubao_qr = Some(Arc::new(AsyncMutex::new(session)));
            }
            Err(error) => {
                state.qr.status = "expired";
                state.qr.message = error.clone();
                request.finish(&mut state);
                return Err(error);
            }
        }
        request.finish(&mut state);
        Ok(())
    }

    async fn poll_doubao(&self) -> Result<(), String> {
        self.require_network()?;
        let auth = DoubaoQrAuth::new().map_err(display)?;
        self.poll_doubao_with(&auth, None).await
    }

    async fn poll_doubao_with(
        &self,
        auth: &DoubaoQrAuth,
        expected: Option<(u64, u64)>,
    ) -> Result<(), String> {
        let (generation, cancel, session) = {
            let mut state = self.lock()?;
            if expected.is_some_and(|(id, rev)| {
                id != state.qr_generation
                    || state.config_revision != rev
                    || state.config_snapshot.is_none()
            }) {
                return Err("扫码已取消 / Sign-in cancelled".into());
            }
            if state.doubao_qr.is_none() || !state.qr_poll_ready("doubao") {
                return Ok(());
            }
            (
                state.qr_generation,
                state.qr_cancel.clone(),
                state.doubao_qr.clone().expect("checked QR"),
            )
        };
        let request = QrRequest::new(self, generation);
        let (result, cookie) = {
            let mut session = session.lock().await;
            let result = auth
                .poll_qr_login(&mut session, &cancel)
                .await
                .map_err(display);
            let cookie = if matches!(result, Ok(QrStatus::Confirmed)) {
                Some(session.take_confirmed_cookie().map_err(display)?)
            } else {
                None
            };
            (result, cookie)
        };
        let mut state = self.lock()?;
        if state.qr_generation != generation || cancel.is_cancelled() {
            return Ok(());
        }
        if expected
            .is_some_and(|(_, rev)| state.config_revision != rev || state.config_snapshot.is_none())
        {
            return Err("声音设置已更新 / Voice settings changed".into());
        }
        match result {
            Ok(QrStatus::Waiting) => {
                state.qr.status = "waiting";
                state.qr.message = "使用豆包扫码，开启弹幕朗读".into();
            }
            Ok(QrStatus::Scanned) => {
                state.qr.status = "scanned";
                state.qr.message = "请在手机上确认登录".into();
            }
            Ok(QrStatus::Expired | QrStatus::Consumed) => {
                state.qr.status = "expired";
                state.qr.message = "二维码已过期，点击刷新".into();
                state.qr.image_data_url = None;
                state.doubao_qr = None;
            }
            Ok(QrStatus::Confirmed) => {
                let target = state
                    .doubao_connection
                    .clone()
                    .ok_or("豆包连接已更改，请重新扫码")?;
                let cookie = cookie.ok_or("扫码尚未确认")?;
                if !state.confirm_doubao_login(&target, cookie.as_bytes(), &cancel)? {
                    return Ok(());
                }
                state.qr.status = "complete";
                state.qr.message = "豆包已连接".into();
                state.qr.image_data_url = None;
                state.doubao_qr = None;
                state.status.clear();
                state.status_error = false;
            }
            Err(error) => {
                state.qr.message = error.clone();
                request.finish(&mut state);
                return Err(error);
            }
        }
        request.finish(&mut state);
        Ok(())
    }

    pub fn begin_doubao_web_login(
        &self,
        requested_id: Option<&str>,
    ) -> Result<(u64, CancellationToken, bool), String> {
        self.require_network()?;
        self.reserve_doubao_web(requested_id, None)
    }

    fn reserve_doubao_web(
        &self,
        requested_id: Option<&str>,
        native: Option<(u64, &CancellationToken)>,
    ) -> Result<(u64, CancellationToken, bool), String> {
        let mut state = self.lock()?;
        if let Some((revision, cancel)) = native
            && (!state.saved_account_qr
                || cancel.is_cancelled()
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision)
        {
            return Err("当前档案或声音设置已变更 / Profile or settings unavailable".into());
        }
        if state.reconfiguring {
            return Err("正在应用设置，请稍候".into());
        }
        let target = DoubaoLoginTarget::resolve(&state.store, requested_id, native.is_some())?;
        state.cancel_qr();
        state.doubao_web_cancel.cancel();
        state.doubao_web_generation = state.doubao_web_generation.wrapping_add(1).max(1);
        let generation = state.doubao_web_generation;
        let cancel = native.map_or_else(CancellationToken::new, |(_, c)| c.child_token());
        state.doubao_web_cancel = cancel.clone();
        state.doubao_web_connection = Some(target);
        state.doubao_web_login = DoubaoWebLoginView {
            active: true,
            status: "waiting",
            message: "请在打开的豆包官方页面中完成登录和验证".into(),
        };
        let english =
            state.prefs.language == danmakuvoice_engine::storage::LanguagePreference::English;
        Ok((generation, cancel, english))
    }

    pub fn complete_doubao_web_login(
        &self,
        generation: u64,
        cookie: &[u8],
    ) -> Result<bool, String> {
        self.complete_doubao_web_at(generation, cookie, None)
    }

    fn complete_doubao_web_at(
        &self,
        generation: u64,
        cookie: &[u8],
        revision: Option<u64>,
    ) -> Result<bool, String> {
        let cookie_text = std::str::from_utf8(cookie).map_err(|_| "豆包登录信息无效".to_owned())?;
        dobao::validate_cookie_header(cookie_text).map_err(display)?;
        let mut state = self.lock()?;
        if state.shutdown.is_cancelled()
            || revision
                .is_some_and(|rev| state.config_revision != rev || state.config_snapshot.is_none())
            || state.doubao_web_generation != generation
            || state.doubao_web_cancel.is_cancelled()
        {
            return Ok(false);
        }
        let target = state
            .doubao_web_connection
            .clone()
            .ok_or("豆包连接已更改，请重新打开登录窗口")?;
        let cancel = state.doubao_web_cancel.clone();
        if !state.confirm_doubao_login(&target, cookie, &cancel)? {
            return Ok(false);
        }
        state.doubao_web_cancel.cancel();
        state.doubao_web_connection = None;
        state.doubao_web_login = DoubaoWebLoginView {
            active: false,
            status: "complete",
            message: "豆包已连接".into(),
        };
        state.config_snapshot = None;
        state.config_revision = state.config_revision.wrapping_add(1);
        state.status.clear();
        state.status_error = false;
        diagnostics::record(DiagnosticCode::DoubaoWebLoginCompleted, None);
        Ok(true)
    }

    pub fn cancel_doubao_web_login(&self, generation: Option<u64>) -> bool {
        let Ok(mut state) = self.lock() else {
            return false;
        };
        if let Some(expected) = generation
            && state.doubao_web_generation != expected
        {
            return false;
        }
        state.doubao_web_cancel.cancel();
        state.doubao_web_connection = None;
        if state.doubao_web_login.active {
            state.doubao_web_login = DoubaoWebLoginView {
                active: false,
                status: "cancelled",
                message: String::new(),
            };
            return true;
        }
        false
    }

    pub fn fail_doubao_web_login(&self, generation: u64, message: String) {
        if let Ok(mut state) = self.lock()
            && state.doubao_web_generation == generation
            && state.doubao_web_login.active
            && !state.shutdown.is_cancelled()
        {
            state.doubao_web_cancel.cancel();
            state.doubao_web_connection = None;
            state.doubao_web_login = DoubaoWebLoginView {
                active: false,
                status: "failed",
                message,
            };
            diagnostics::record(DiagnosticCode::DoubaoWebLoginFailed, None);
        }
    }

    /// One startup attempt; window focus and page reloads must never reconnect
    /// a room the user has deliberately disconnected.
    pub async fn auto_connect_saved_room(&self) {
        let epoch = {
            let Ok(mut state) = self.lock() else { return };
            if state.startup_connection_attempted {
                return;
            }
            state.startup_connection_attempted = true;
            if state.network_disabled
                || !state.prefs.onboarding_done
                || state.explicit_stop_epoch != 0
                || state
                    .store
                    .load_live_settings()
                    .ok()
                    .and_then(|s| s.room_id)
                    .is_none()
            {
                return;
            }
            state.explicit_stop_epoch
        };
        if let Err(error) = self
            .connect_with_intent(None, Some(epoch), Some(epoch))
            .await
            && let Ok(mut state) = self.lock()
            && state.explicit_stop_epoch == epoch
            && !state.stopping
            && !state
                .live
                .as_ref()
                .is_some_and(|live| live.snapshot().running)
        {
            state.status = format!("自动连接未完成：{error}。请重试连接或检查直播间设置。");
            state.status_error = true;
        }
    }

    async fn connect(&self, authenticated: Option<bool>) -> Result<(), String> {
        self.connect_with_intent(authenticated, None, None).await
    }

    async fn connect_with_intent(
        &self,
        authenticated: Option<bool>,
        startup_epoch: Option<u64>,
        expected_stop_epoch: Option<u64>,
    ) -> Result<(), String> {
        if authenticated == Some(false) {
            return Err(ANONYMOUS_DISABLED.into());
        }
        self.require_network()?;
        let gate = self.lock()?.activity_gate.clone();
        let _activity = gate.lock().await;
        self.connect_under_gate(startup_epoch, expected_stop_epoch, None)
            .await
    }

    async fn connect_under_gate(
        &self,
        startup_epoch: Option<u64>,
        expected_stop_epoch: Option<u64>,
        setup: Option<OnboardingRoom>,
    ) -> Result<(), String> {
        self.connect_under_gate_with(
            startup_epoch,
            expected_stop_epoch,
            setup,
            None,
            native_room::start_transport,
        )
        .await
    }

    async fn connect_under_gate_with<F>(
        &self,
        startup_epoch: Option<u64>,
        expected_stop_epoch: Option<u64>,
        setup: Option<OnboardingRoom>,
        native_cancel: Option<&CancellationToken>,
        start: impl FnOnce(Arc<LiveController>, u64, Option<BiliSession>) -> F,
    ) -> Result<(), String>
    where
        F: std::future::Future<Output = Result<(), String>>,
    {
        let (controller, scheduler, session, room, generation, cancel) = {
            let mut state = self.lock()?;
            if let Some(target) = setup {
                target.check(&state, target.live_generation)?;
            }
            // Automatic recovery and settings-driven restarts must not reopen
            // a listener after a newer explicit Disconnect or Stop All.
            if expected_stop_epoch.is_some_and(|epoch| state.explicit_stop_epoch != epoch) {
                return Ok(());
            }
            if startup_epoch.is_some_and(|epoch| {
                state.explicit_stop_epoch != epoch
                    || !state.prefs.onboarding_done
                    || state.stopping
                    || state.reconfiguring
            }) {
                return Ok(());
            }
            if state.shutdown.is_cancelled()
                || state.connecting
                || state.stopping
                || (state.reconfiguring && native_cancel.is_none())
                || state.audition_starting
            {
                return Err("正在处理上一项操作，请稍候".into());
            }
            let session = state
                .store
                .load_bili_session()
                .map_err(display)?
                .ok_or("请先扫码登录 B 站账号")?;
            if state.live.as_ref().is_some_and(|l| l.snapshot().running) {
                return Ok(());
            }
            let room = state
                .store
                .load_live_settings()
                .map_err(display)?
                .room_id
                .ok_or("请先设置直播间")?;
            let (controller, scheduler) = if state.prefs.tts_enabled {
                state.validate_default_voice()?;
                let scheduler = state.ensure_audio()?;
                // The engine loads Doubao identity only for an event that uses it.
                let controller =
                    LiveController::new(state.store.data_dir(), scheduler.clone(), None)
                        .map_err(display)?
                        .with_history(state.live_history.clone());
                (Arc::new(controller), Some(scheduler))
            } else {
                (
                    Arc::new(
                        LiveController::new_receive_only(state.store.data_dir())
                            .map_err(display)?
                            .with_history(state.live_history.clone()),
                    ),
                    None,
                )
            };
            if let Some(view) = state.chat_send.received_emoticons(session.user_id(), room) {
                controller.set_received_emoticons(session.user_id(), room, &view.emoticons);
            }
            state.start_cancel = native_cancel.cloned().unwrap_or_default();
            state.live_generation = state.live_generation.wrapping_add(1);
            state.connecting = true;
            state.live_receive_only = !state.prefs.tts_enabled;
            state.live = Some(controller.clone());
            state.overlay_hub.clear_items();
            state.broadcast_receiver_epoch = state.broadcast_receiver_epoch.wrapping_add(1);
            state.broadcast_receiver_started_at = broadcast_sessions::observed_now();
            (
                controller,
                scheduler,
                Some(session),
                room,
                state.live_generation,
                state.start_cancel.clone(),
            )
        };
        let result = async {
            if let Some(scheduler) = &scheduler {
                scheduler.start().await.map_err(display)?;
            }
            if cancel.is_cancelled() {
                return Err("连接已取消".into());
            }
            let starting = start(controller.clone(), room, session);
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err("连接已取消".into()),
                result = starting => result,
            }
        }
        .await;
        let stale = {
            let state = self.lock()?;
            state.live_generation != generation || cancel.is_cancelled()
        };
        if stale {
            let _ = controller.stop().await;
            if let Some(scheduler) = scheduler {
                let _ = scheduler.stop_origin(JobOrigin::Live).await;
            }
            let mut state = self.lock()?;
            state.connecting = false;
            state.overlay_hub.refresh_feed();
            return Ok(());
        }
        let mut state = self.lock()?;
        state.connecting = false;
        state.overlay_hub.refresh_feed();
        if let Err(error) = result {
            state.last_live = controller.snapshot();
            state.live = None;
            return Err(error);
        }
        state.status.clear();
        state.status_error = false;
        Ok(())
    }

    /// The host must close authorization windows and clear its own profile before dispatching data.clear.
    pub fn preflight_data_clear(&self) -> Result<(), String> {
        let _transition = self.begin_reconfiguration()?;
        DataResetPlan::inspect(&self.data_dir()?)?;
        Ok(())
    }

    async fn clear_data(
        &self,
        native_revision: Option<u64>,
        clear_startup: impl FnOnce() -> Result<(), String> + Send,
    ) -> Result<Value, String> {
        let _transition = self.begin_reconfiguration()?;
        let data_dir = self.data_dir()?;
        if let Some(revision) = native_revision {
            let state = self.lock()?;
            if !state.isolated_preview
                || !state.network_disabled
                || state.config_snapshot.is_none()
                || state.config_revision != revision
                || state.connecting
                || state.live.is_some()
                || state.stopping
            {
                return Err("档案已变化，请重新确认".into());
            }
            match std::fs::symlink_metadata(data_dir.join("webview")) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err("无法确认浏览数据已清除".into()),
            }
        }
        // Preflight every managed location before changing either storage or
        // runtime state. Explicit --data-dir may contain unrelated user files.
        let plan = DataResetPlan::inspect(&data_dir)?;
        {
            let mut state = self.lock()?;
            state.invalidate_obs_activity(true);
            state.broadcast.invalidate();
            state.moderation.invalidate();
            state.chat_send.invalidate();
        }
        self.lock()?.cancel_qr();
        self.cancel_doubao_web_login(None);
        self.stop(true).await?;
        // End owned services before their stderr logs are removed below, and
        // outside the state lock because a process tree can take seconds.
        let retired = self.lock()?.local_services.stop_owned();
        retired.reap().await;
        // Declared before the lock: a service started meanwhile ends after
        // the lock is released.
        let _late;
        let mut state = self.lock()?;
        state.store.clear_application_data().map_err(display)?;
        if native_revision.is_none() {
            dobao::DoubaoClient::resume_after_confirmed_login();
        }
        state.invalidate_obs_activity(true);
        state.prefs = state.store.load_desktop_preferences().map_err(display)?;
        state.prefs.authenticated = true;
        state.overlay_server = None;
        state.overlay_error = None;
        state.overlay_broadcast_observation = None;
        state.overlay_settings = state
            .store
            .load_overlay_settings()
            .unwrap_or_default()
            .with_lake_design();
        // Cleared settings carry no token. Issue a new one now so the previous
        // OBS address stops working and the address shown in the UI is valid.
        state.ensure_overlay_token()?;
        let overlay_config = overlay_config(&state.overlay_settings);
        state.overlay_hub.set_native_active(false);
        state
            .overlay_hub
            .set_artwork(&state.overlay_settings, overlay_config);
        state.overlay_hub.clear_items();
        state.obs_settings = ObsSettings::default();
        state.obs_has_password = false;
        state.obs_status = json!({"state": "idle"});
        state.bili_user_id = None;
        state.bili_profile = None;
        state.bili_profile_epoch = state.bili_profile_epoch.wrapping_add(1);
        state.broadcast.invalidate();
        state.broadcast_session = broadcast_sessions::BroadcastSessionTracker::default();
        state.broadcast_receiver_epoch = 0;
        state.broadcast_receiver_started_at = 0;
        state.moderation.invalidate();
        state.chat_send.invalidate();
        state.scheduler = None;
        state.audio = None;
        state.resume_live_after_default_device_change = false;
        state.last_live = LiveSnapshot::default();
        state.live_history = danmakuvoice_engine::live_history::LiveHistory::default();
        state.carried_events.clear();
        state.live_receive_only = false;
        state.migration = None;
        _late = state.local_services.stop_owned();
        state.local_services = LocalServices::new(None, None);
        let mut removed = Vec::new();
        let mut cleanup_errors = Vec::new();
        for path in &plan.remove {
            let result = path
                .parent()
                .ok_or_else(|| "应用文件路径无效".to_owned())
                .and_then(|parent| checked_data_entry(path, parent, false))
                .and_then(|()| std::fs::remove_file(path).map_err(display));
            match result {
                Ok(()) => removed.push(plan.relative(path)),
                Err(error) => cleanup_errors.push(format!("{}：{error}", plan.relative(path))),
            }
        }
        for path in &plan.remove_dirs {
            let result = path
                .parent()
                .ok_or_else(|| "应用文件路径无效".to_owned())
                .and_then(|parent| checked_data_entry(path, parent, true))
                .and_then(|()| std::fs::remove_dir(path).map_err(display));
            if let Err(error) = result {
                cleanup_errors.push(format!("{}：{error}", plan.relative(path)));
            }
        }
        if let Err(error) = diagnostics::clear(&data_dir) {
            cleanup_errors.push(format!("运行日志：{error}"));
        }
        #[cfg(windows)]
        if native_revision.is_none() {
            match std::env::current_exe() {
                Ok(executable) => match crate::startup::is_enabled(&executable, &data_dir) {
                    Ok(true) => {
                        if let Err(error) =
                            crate::startup::set_enabled(&executable, &data_dir, false)
                        {
                            cleanup_errors.push(format!("开机启动：{error}"));
                        }
                    }
                    Ok(false) => {}
                    Err(error) => cleanup_errors.push(format!("开机启动：{error}")),
                },
                Err(error) => cleanup_errors.push(format!("开机启动：{error}")),
            }
        }
        if native_revision.is_some()
            && let Err(error) = clear_startup()
        {
            cleanup_errors.push(format!("开机启动：{error}"));
        }
        if let Err(error) = state.store.purge_deleted_application_data() {
            cleanup_errors.push(format!("数据库物理清理：{error}"));
        }
        if !cleanup_errors.is_empty() {
            return Err(format!(
                "设置已清除，但后续清理未完成；请关闭其他实例后重试：{}",
                cleanup_errors.join("；")
            ));
        }
        state.status.clear();
        state.status_error = false;
        Ok(
            json!({"removed_paths":removed,"preserved_paths":plan.preserved,"webview_profile":"handled_by_host"}),
        )
    }

    async fn stop(&self, all: bool) -> Result<(), String> {
        self.stop_if_generation(all, None).await
    }

    async fn stop_if_generation(&self, all: bool, expected: Option<u64>) -> Result<(), String> {
        let (scheduler, gate) = {
            let mut state = self.lock()?;
            if expected.is_some_and(|generation| {
                state.live.is_none() || state.live_generation != generation
            }) {
                return Err("接收会话已变化，请重新确认".into());
            }
            state.resume_live_after_default_device_change = false;
            state.start_cancel.cancel();
            state.live_generation = state.live_generation.wrapping_add(1);
            if all {
                state.audition_cancel.cancel();
                state.generation = state.generation.wrapping_add(1);
            }
            state.pending_stops += 1;
            state.stopping = true;
            if all && let Some(audio) = &state.audio {
                audio.writer.cancel_active();
            }
            (state.scheduler.clone(), state.activity_gate.clone())
        };
        // Silence and close intake before waiting for network shutdown.
        let queue_result = if let Some(scheduler) = &scheduler {
            if all {
                scheduler.stop_all().await.map_err(display)
            } else {
                scheduler
                    .stop_origin(JobOrigin::Live)
                    .await
                    .map_err(display)
            }
        } else {
            Ok(())
        };
        let _activity = gate.lock().await;
        // An already-starting task could have reopened the queue after the
        // first stop. Reassert the requested scope once all starters settled.
        let settled_queue_result = if let Some(scheduler) = &scheduler {
            if all {
                scheduler.stop_all().await.map_err(display)
            } else {
                scheduler
                    .stop_origin(JobOrigin::Live)
                    .await
                    .map_err(display)
            }
        } else {
            Ok(())
        };
        let live = self.lock()?.live.clone();
        let live_result = if let Some(live) = &live {
            live.stop().await.map_err(display)
        } else {
            Ok(())
        };
        let mut state = self.lock()?;
        if let Some(live) = live {
            state.last_live = live.snapshot();
        }
        let last_live = state.last_live.clone();
        let session_result =
            state.observe_broadcast_received(&last_live, broadcast_sessions::observed_now());
        state.live = None;
        state.overlay_hub.clear_items();
        state.pending_stops -= 1;
        state.stopping = state.pending_stops != 0;
        state.connecting = false;
        if all {
            state.audition_starting = false;
        }
        queue_result
            .and(settled_queue_result)
            .and(live_result)
            .and(session_result)?;
        state.status.clear();
        state.status_error = false;
        Ok(())
    }

    async fn audition(&self, payload: &Value, output_test: bool) -> Result<(), String> {
        if !output_test && payload.get("asset_id").is_none() {
            self.require_network()?;
        }
        let gate = self.lock()?.activity_gate.clone();
        let _activity = gate.lock().await;
        let (preview, prepared, scheduler, generation, cancel) = {
            let mut state = self.lock()?;
            if state.stopping || state.reconfiguring || state.audition_starting || state.connecting
            {
                return Err("正在处理上一项操作，请稍候".into());
            }
            if output_test && state.prefs.playback_volume() <= 0.0 {
                return Err("请先取消静音并调高主音量，再测试声音".into());
            }
            let (preview, prepared) =
                if let Some(id) = payload.get("asset_id").and_then(Value::as_str) {
                    state.prepare_asset_audition(id)?
                } else if output_test {
                    PreparedPlayback::output_test()
                } else {
                    let preview =
                        if let Some(preset_id) = payload.get("preset_id").and_then(Value::as_str) {
                            state
                                .store
                                .voice_audition_preview(preset_id, required_str(payload, "text")?)
                                .map_err(display)?
                        } else if payload["catalog"].as_bool() == Some(true) {
                            catalog_audition_preview(&state.store, payload)?
                        } else {
                            state.preview(payload)?
                        };
                    let device = if preview
                        .voice
                        .as_ref()
                        .is_some_and(|v| v.provider == Provider::Doubao)
                    {
                        Some(state.store.load_or_create_dobao_device().map_err(display)?)
                    } else {
                        None
                    };
                    let prepared =
                        PreparedPlayback::from_store(&state.store, &preview, device.as_ref())
                            .map_err(display)?;
                    (preview, prepared)
                };
            let scheduler = state.ensure_audio()?;
            state.audition_cancel = CancellationToken::new();
            state.audition_starting = true;
            (
                preview,
                prepared,
                scheduler,
                state.generation,
                state.audition_cancel.clone(),
            )
        };
        let result = async {
            if cancel.is_cancelled() {
                return Err("试听已取消".into());
            }
            scheduler.start().await.map_err(display)?;
            if cancel.is_cancelled() {
                scheduler.stop_all().await.map_err(display)?;
                return Err("试听已取消".into());
            }
            scheduler
                .submit_prepared(preview, JobOrigin::Audition, prepared)
                .await
                .map_err(|e| format!("无法加入试听队列：{e:?}"))?;
            Ok(())
        }
        .await;
        let stale = {
            let mut state = self.lock()?;
            state.audition_starting = false;
            state.generation != generation || cancel.is_cancelled()
        };
        if stale {
            scheduler.stop_all().await.map_err(display)?;
            return Ok(());
        }
        result
    }

    async fn finish_onboarding(&self, enabled: bool, connect: bool) -> Result<(), String> {
        let (target, running) = {
            let mut state = self.lock()?;
            let room = state
                .store
                .load_live_settings()
                .map_err(display)?
                .room_id
                .ok_or("请先扫码登录并设置直播间")?;
            let target = OnboardingRoom {
                room_id: room,
                account_epoch: state.bili_profile_epoch,
                stop_epoch: state.explicit_stop_epoch,
                live_generation: state.live_generation,
            };
            if enabled {
                state.validate_default_voice()?;
            }
            let live = state
                .live
                .clone()
                .filter(|l| connect && l.snapshot().running);
            if let Some(live) = &live {
                if live.snapshot().room_id != Some(room) {
                    return Err("当前接收的直播间已变化，请重新打开引导".into());
                }
            } else {
                state.update_onboarding_preferences(|prefs| prefs.tts_enabled = enabled)?;
            }
            state.cancel_qr();
            if !connect {
                return state.update_onboarding_preferences(|prefs| prefs.onboarding_done = true);
            }
            (target, live)
        };
        self.require_network()?;
        let gate = self.lock()?.activity_gate.clone();
        let _activity = gate.lock().await;
        if let Some(live) = running {
            let _transition = self.begin_reconfiguration()?;
            let current = |state: &Controller| -> Result<(), String> {
                target.check(state, target.live_generation)?;
                if !state
                    .live
                    .as_ref()
                    .is_some_and(|l| Arc::ptr_eq(l, &live) && l.snapshot().running)
                {
                    return Err("直播间连接已取消，请重新点击开始接收".into());
                }
                Ok(())
            };
            {
                let state = self.lock()?;
                current(&state)?;
                if state.store.load_bili_session().map_err(display)?.is_none() {
                    return Err("请先扫码登录 B 站账号".into());
                }
            }
            self.prepare_session_speech(&live, enabled).await?;
            {
                let mut state = self.lock()?;
                current(&state)?;
                state.update_onboarding_preferences(|prefs| prefs.tts_enabled = enabled)?;
            }
            live.set_tts_enabled(enabled).await.map_err(display)?;
            let mut state = self.lock()?;
            current(&state)?;
            state.update_onboarding_preferences(|prefs| prefs.onboarding_done = true)?;
            return Ok(());
        }
        self.connect_under_gate(None, None, Some(target)).await?;
        let mut state = self.lock()?;
        target.check(&state, target.live_generation.wrapping_add(1))?;
        if !state.live.as_ref().is_some_and(|live| {
            let snapshot = live.snapshot();
            snapshot.running && snapshot.room_id == Some(target.room_id)
        }) {
            return Err("直播间连接已取消，请重新点击开始接收".into());
        }
        state.update_onboarding_preferences(|prefs| prefs.onboarding_done = true)?;
        Ok(())
    }

    // Called under the activity gate, which holds the current transport in place.
    async fn prepare_session_speech(
        &self,
        live: &LiveController,
        enabled: bool,
    ) -> Result<(), String> {
        let scheduler = {
            let mut state = self.lock()?;
            if !enabled || !state.live_receive_only {
                return Ok(());
            }
            state.ensure_audio()?
        };
        live.attach_session_playback(scheduler)
            .await
            .map_err(display)?;
        self.lock()?.live_receive_only = false;
        Ok(())
    }

    async fn preferences(&self, payload: &Value) -> Result<(), String> {
        if payload["preferences"]
            .get("authenticated")
            .and_then(Value::as_bool)
            == Some(false)
        {
            return Err(ANONYMOUS_DISABLED.into());
        }
        // Acquire before reading the patch base or awaiting a live speech
        // change. A second settings request must not merge against old prefs
        // and later overwrite a newer save while this operation is suspended.
        let transition = self.begin_reconfiguration()?;
        let reopen_output = bool_field(payload, "reopen_output", false);
        let (prefs, device_changed, speech_changed, reconnect, stop_epoch) = {
            let state = self.lock()?;
            let mut merged = serde_json::to_value(&state.prefs).map_err(display)?;
            let patch = payload
                .get("preferences")
                .and_then(Value::as_object)
                .ok_or("设置格式无效")?;
            for (key, value) in patch {
                merged[key] = value.clone();
            }
            let prefs: DesktopPreferences = parse(&merged)?;
            prefs.validate().map_err(display)?;
            let touches_output = patch.contains_key("output") || reopen_output;
            let changed = state.prefs.output != prefs.output
                || reopen_output
                || (touches_output
                    && state
                        .audio
                        .as_ref()
                        .is_some_and(|a| a.writer.disconnected()));
            (
                prefs.clone(),
                changed,
                state.prefs.tts_enabled != prefs.tts_enabled,
                state.live.as_ref().is_some_and(|l| l.snapshot().running),
                state.explicit_stop_epoch,
            )
        };
        let hot_speech = speech_changed && reconnect && !device_changed;
        if speech_changed && prefs.tts_enabled && reconnect {
            self.lock()?.validate_default_voice()?;
        }
        let enabled = prefs.tts_enabled;
        let hot_session = if hot_speech {
            // Stop All also holds this gate while settling its last queue stop.
            // Never grant playback to a successor room or restart a stopped queue.
            let gate = self.lock()?.activity_gate.clone();
            let activity = gate.lock_owned().await;
            let live = {
                let state = self.lock()?;
                if state.explicit_stop_epoch != stop_epoch
                    || state.stopping
                    || state.shutdown.is_cancelled()
                {
                    return Err("直播间连接已取消".into());
                }
                state
                    .live
                    .clone()
                    .filter(|l| l.snapshot().running)
                    .ok_or("直播间已停止接收")?
            };
            self.prepare_session_speech(&live, enabled).await?;
            Some((activity, live))
        } else {
            None
        };
        if device_changed {
            confirmed(payload)?;
            if speech_changed && reconnect {
                // Changing output and speech together still requires a new audio
                // controller; retain the current chat across that restart.
                let mut state = self.lock()?;
                if let Some(live) = &state.live {
                    state.carried_events =
                        carried_chat(&state.carried_events, &live.snapshot().recent_events);
                }
            }
            self.stop(true).await?;
        } else if speech_changed && !hot_speech {
            self.stop(false).await?;
        }
        {
            let mut state = self.lock()?;
            if state.prefs.broadcast_console && !prefs.broadcast_console {
                state.suspend_broadcast_observation(broadcast_sessions::observed_now())?;
            }
            state.save_desktop_paths()?;
            // Validation happens before replacing the in-memory preferences.
            state
                .store
                .save_desktop_preferences(&prefs)
                .map_err(display)?;
            if state.prefs.broadcast_console && !prefs.broadcast_console {
                state.moderation.invalidate();
            }
            state.prefs = prefs;
            state.overlay_hub.refresh_feed();
            if device_changed {
                state.audio = None;
                state.scheduler = None;
            }
            if let Some(audio) = &state.audio {
                audio
                    .writer
                    .set_master_volume(state.prefs.playback_volume());
            }
            if reopen_output {
                state
                    .ensure_audio()
                    .map_err(|error| format!("重新连接输出设备失败：{error}"))?;
            }
        }
        if let Some((_activity, live)) = hot_session {
            // A rejected preference write leaves the worker in its original mode.
            live.set_tts_enabled(enabled).await.map_err(display)?;
        }
        drop(transition);
        if reconnect && device_changed {
            self.connect_with_intent(None, None, Some(stop_epoch))
                .await?;
        }
        Ok(())
    }

    fn preferred_local_service(&self) -> Result<Option<(Kind, String)>, String> {
        self.lock()?.preferred_local_service()
    }

    pub async fn auto_start_preferred_service(&self) {
        if let Ok(Some((kind, endpoint))) = self.preferred_local_service() {
            self.ensure_local_service(kind, &endpoint, true, None).await;
        }
    }

    /// Stop any owned local TTS process whose saved connection was removed or
    /// moved to a different local port / remote host.
    async fn reconcile_local_services(&self) {
        let retired = {
            let Ok(mut state) = self.lock() else { return };
            let Ok(connections) = state.store.connections() else {
                return;
            };
            let mut retired = Vec::new();
            for kind in [Kind::Dots, Kind::GptSovits] {
                let target = state.local_service_endpoint(kind, None).ok().or_else(|| {
                    connections.iter().find_map(|c| match (&c.settings, kind) {
                        (ConnectionSettings::Dots { endpoint, .. }, Kind::Dots)
                        | (ConnectionSettings::GptSovits { endpoint, .. }, Kind::GptSovits) => {
                            Some(endpoint.clone())
                        }
                        _ => None,
                    })
                });
                let slot = state.local_services.get_mut(kind);
                match target {
                    Some(endpoint) => {
                        slot.observe_endpoint(&endpoint);
                        if let Ok(parsed) = Endpoint::parse(kind, &endpoint) {
                            retired.push(slot.switch_endpoint(parsed.port));
                        } else {
                            retired.push(slot.stop_owned());
                        }
                    }
                    None => retired.push(slot.stop_owned()),
                }
            }
            retired
        };
        for item in retired {
            item.reap().await;
        }
    }

    async fn save_local_directory(&self, payload: &Value) -> Result<(), String> {
        let kind = Kind::parse(required_str(payload, "provider")?)?;
        let value = payload
            .get("directory")
            .and_then(Value::as_str)
            .ok_or("请选择本地 TTS 目录")?;
        let directory = if value.trim().is_empty() {
            None
        } else {
            Some(local_service::validate_directory(
                kind,
                &absolute_path(value)?,
            )?)
        };
        self.apply_local_directory(kind, directory, None).await
    }

    async fn apply_local_directory(
        &self,
        kind: Kind,
        directory: Option<PathBuf>,
        preview_revision: Option<u64>,
    ) -> Result<(), String> {
        let _transition = self.begin_reconfiguration()?;
        let (retired, auto_start) = {
            let mut state = self.lock()?;
            if let Some(revision) = preview_revision {
                if !state.isolated_preview
                    || !state.network_disabled
                    || state.shutdown.is_cancelled()
                {
                    return Err("当前无法修改隔离服务目录".into());
                }
                if state.config_snapshot.is_none() || state.config_revision != revision {
                    return Err("服务设置已更新，请重新选择目录".into());
                }
            }
            if state.connecting || state.live.as_ref().is_some_and(|l| l.snapshot().running) {
                return Err("请先断开直播再更改本地 TTS 目录".into());
            }
            if state.scheduler.as_ref().is_some_and(|scheduler| {
                let queue = scheduler.state();
                let queue = queue.borrow();
                queue.current.is_some() || !queue.pending.is_empty()
            }) {
                return Err("请先等待播报队列结束再更改本地 TTS 目录".into());
            }
            let slot = state.local_services.get_mut(kind);
            if slot.directory == directory {
                return Ok(());
            }
            let previous = std::mem::replace(&mut slot.directory, directory);
            if let Err(error) = state.save_desktop_paths() {
                state.local_services.get_mut(kind).directory = previous;
                return Err(error);
            }
            let slot = state.local_services.get_mut(kind);
            let retired = slot.stop_owned();
            slot.resume_auto_start();
            slot.set(
                if slot.directory.is_some() {
                    "unknown"
                } else {
                    "unconfigured"
                },
                if slot.directory.is_some() {
                    "目录已保存，尚未检查服务"
                } else {
                    "尚未配置本地服务目录"
                },
            );
            state.config_snapshot = None;
            (retired, !state.network_disabled)
        };
        retired.reap().await;
        if auto_start {
            let app = self.clone();
            tokio::spawn(async move { app.auto_start_preferred_service().await });
        }
        Ok(())
    }

    fn local_service_endpoint(
        &self,
        kind: Kind,
        connection_id: Option<&str>,
    ) -> Result<String, String> {
        self.lock()?.local_service_endpoint(kind, connection_id)
    }

    async fn start_local_service(&self, payload: &Value) -> Result<(), String> {
        self.require_network()?;
        let kind = Kind::parse(required_str(payload, "provider")?)?;
        let endpoint = self
            .local_service_endpoint(kind, payload.get("connection_id").and_then(Value::as_str))?;
        self.launch_local_service(kind, endpoint)
    }

    fn launch_local_service(&self, kind: Kind, endpoint: String) -> Result<(), String> {
        let generation = {
            let mut state = self.lock()?;
            let slot = state.local_services.get_mut(kind);
            slot.observe_endpoint(&endpoint);
            slot.start_manual();
            slot.generation
        };
        let app = self.clone();
        tokio::spawn(async move {
            app.ensure_local_service(kind, &endpoint, false, Some(generation))
                .await
        });
        Ok(())
    }

    async fn stop_local_service(&self, payload: &Value) -> Result<(), String> {
        let kind = Kind::parse(required_str(payload, "provider")?)?;
        self.stop_service_at(kind, None).await
    }

    async fn stop_service_at(&self, kind: Kind, endpoint: Option<&str>) -> Result<(), String> {
        let retired = {
            let mut state = self.lock()?;
            if state.scheduler.as_ref().is_some_and(|scheduler| {
                let queue = scheduler.state();
                let queue = queue.borrow();
                queue.current.is_some() || !queue.pending.is_empty()
            }) {
                return Err("请先等待播报队列结束或停止全部播报".into());
            }
            let slot = state.local_services.get_mut(kind);
            if endpoint.is_some_and(|expected| slot.endpoint.as_deref() != Some(expected)) {
                return Err("服务地址已变化，请重新检查".into());
            }
            if !slot.view().owned {
                return Err("此服务不是本应用启动，无法在本应用关闭".into());
            }
            slot.stop_manual()
        };
        retired.reap().await;
        Ok(())
    }

    async fn check_local_service(&self, payload: &Value) -> Result<(), String> {
        self.require_network()?;
        let kind = Kind::parse(required_str(payload, "provider")?)?;
        let endpoint = self
            .local_service_endpoint(kind, payload.get("connection_id").and_then(Value::as_str))?;
        self.check_local_endpoint(
            kind,
            payload.get("connection_id").and_then(Value::as_str),
            endpoint,
        )
        .await
    }

    async fn check_local_endpoint(
        &self,
        kind: Kind,
        connection: Option<&str>,
        endpoint: String,
    ) -> Result<(), String> {
        let parsed_endpoint = Endpoint::parse(kind, &endpoint)?;
        let (generation, observation) = {
            let mut state = self.lock()?;
            let slot = state.local_services.get_mut(kind);
            slot.observe_endpoint(&endpoint);
            slot.observation = slot.observation.wrapping_add(1);
            (slot.generation, slot.observation)
        };
        let health = local_service::probe(kind, &parsed_endpoint).await;
        let exited = {
            let mut state = self.lock()?;
            // The saved address, lifecycle, and newest observation must all still
            // match. A late probe must never resurrect a stopped/reconfigured service.
            if state.local_service_endpoint(kind, connection)? != endpoint {
                return Ok(());
            }
            let slot = state.local_services.get_mut(kind);
            if slot.generation != generation || slot.observation != observation {
                return Ok(());
            }
            let exited = slot.take_exited();
            match health {
                Health::Ready => slot.set("ready", "本地服务健康检查已就绪"),
                Health::Offline | Health::Unready | Health::Timeout if exited.is_some() => {
                    // Retain the crash failure recorded by `take_exited()`.
                }
                Health::Offline | Health::Unready | Health::Timeout
                    if slot.view().owned && matches!(slot.state, "checking" | "starting") =>
                {
                    slot.set("starting", "服务正在加载模型")
                }
                Health::Offline => slot.set("stopped", "本地服务尚未运行"),
                Health::Timeout => slot.set("unknown", "服务检查超时，请稍后重试"),
                Health::Unready => slot.set("failed", "本地服务已响应但模型尚未就绪"),
                Health::Foreign => slot.set("failed", "端口已占用，但不是对应的 TTS 服务"),
                Health::LegacyDots => slot.set(
                    "failed",
                    "已有旧版 dots 服务不支持任意参考路径；请关闭后用本应用启动",
                ),
            }
            exited
        };
        if let Some(exited) = exited {
            exited.reap().await;
        }
        Ok(())
    }

    async fn connect_fish(&self, payload: &mut Value) -> Result<Value, String> {
        let cancel = self.shutdown_token()?;
        self.connect_fish_with_verify(payload, |secret| async move {
            fish::verify_api_key(&secret, &cancel)
                .await
                .map_err(display)
        })
        .await
    }

    async fn connect_fish_with_verify<F, Fut>(
        &self,
        payload: &mut Value,
        verify: F,
    ) -> Result<Value, String>
    where
        F: FnOnce(Zeroizing<String>) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        self.require_network()?;
        self.store_verified_fish(payload, None, verify).await
    }

    async fn store_verified_fish<F, Fut>(
        &self,
        payload: &mut Value,
        native: Option<(u64, VoiceLoginPurpose)>,
        verify: F,
    ) -> Result<Value, String>
    where
        F: FnOnce(Zeroizing<String>) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let secret = match payload.get_mut("credential").map(Value::take) {
            Some(Value::String(value)) if !value.is_empty() => Zeroizing::new(value),
            _ => return Err("请先填写 Fish Audio API Key".into()),
        };
        if secret.trim() != secret.as_str() {
            return Err("API Key 前后不能包含空格".into());
        }
        let requested_id = payload.get("connection_id").and_then(Value::as_str);
        let reauthorize = matches!(native, Some((_, VoiceLoginPurpose::Reauthorize)));
        let generation = {
            let state = self.lock()?;
            if let Some((rev, _)) = native {
                native_fish::check(&state, rev)?;
            }
            if reauthorize
                && !state.store.connections().map_err(display)?.iter().any(|c| {
                    Some(c.id.as_str()) == requested_id
                        && c.settings.provider() == Provider::FishAudio
                })
            {
                return Err("Fish Audio 连接不存在".into());
            }
            state.generation
        };
        verify(secret.clone()).await?;
        let mut state = self.lock()?;
        // Stop All is also the boundary used by clear-data, credential removal
        // and migration. Their completed changes must win over a late login.
        if state.generation != generation || state.reconfiguring || state.stopping {
            return Err("Fish Audio 登录已取消，请重新连接账号".into());
        }
        if let Some((rev, _)) = native {
            native_fish::check(&state, rev)?;
        }
        let existing = state
            .store
            .connections()
            .map_err(display)?
            .into_iter()
            .filter(|connection| connection.settings.provider() == Provider::FishAudio)
            .find(|connection| requested_id.is_none_or(|id| id == connection.id));
        if requested_id.is_some() && existing.is_none() {
            return Err("Fish Audio 连接不存在".into());
        }
        let first_connection = existing.is_none();
        let connection = existing.unwrap_or_else(|| ServiceConnection {
            id: Uuid::new_v4().to_string(),
            name: "Fish Audio".into(),
            settings: ConnectionSettings::FishAudio { timeout_secs: 30 },
            has_credential: false,
        });
        state
            .store
            .with_savepoint(|store| {
                store.save_connection_with_credential(&connection, Some(secret.as_bytes()))?;
                if reauthorize {
                    return Ok(());
                }
                if first_connection {
                    store.restore_builtin_fish_voices(&connection.id)?;
                }
                let preferred = store
                    .presets()?
                    .into_iter()
                    .find(|preset| {
                        preset.connection_id == connection.id
                            && preset.voice_id == fish::DEFAULT_VOICE_ID
                    })
                    .map(|preset| preset.id);
                Controller::ensure_first_default_in(store, preferred.as_deref())
            })
            .map_err(display)?;
        state.config_snapshot = None;
        Ok(json!({"id":connection.id,"verified":true}))
    }

    async fn lookup_fish_voice(&self, payload: &Value) -> Result<Value, String> {
        self.require_network()?;
        self.read_fish_model(
            payload,
            #[cfg(feature = "qa-audio-output")]
            None,
        )
        .await
    }

    async fn read_fish_model(
        &self,
        payload: &Value,
        #[cfg(feature = "qa-audio-output")] fixture: Option<u16>,
    ) -> Result<Value, String> {
        let connection_id = required_str(payload, "connection_id")?;
        let voice_id =
            fish::normalize_voice_id(required_str(payload, "id_or_url")?).map_err(display)?;
        let secret = {
            let state = self.lock()?;
            let connection = state
                .store
                .connections()
                .map_err(display)?
                .into_iter()
                .find(|connection| connection.id == connection_id)
                .ok_or("Fish Audio 连接不存在")?;
            if connection.settings.provider() != Provider::FishAudio {
                return Err("所选连接不是 Fish Audio".into());
            }
            let protected = state
                .store
                .connection_credential(connection_id)
                .map_err(display)?
                .ok_or("请先连接 Fish Audio 账号")?;
            Zeroizing::new(protected.as_str().map_err(display)?.to_owned())
        };
        let mut config = FishConfig::new(secret.as_str(), voice_id.clone());
        config.timeout_secs = 10;
        let client = FishClient::new(config).map_err(display)?;
        #[cfg(feature = "qa-audio-output")]
        let client = if let Some(port) = fixture {
            let mut c = client;
            c.use_fixture(port).map_err(display)?;
            c
        } else {
            client
        };
        let name = client
            .voice_name(&self.shutdown_token()?)
            .await
            .map_err(display)?;
        Ok(json!({"voice_id":voice_id,"name":name}))
    }

    async fn ensure_local_service(
        &self,
        kind: Kind,
        endpoint: &str,
        preferred_only: bool,
        requested_generation: Option<u64>,
    ) {
        let Ok(shutdown) = self.shutdown_token() else {
            return;
        };
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => {},
            _ = self.ensure_local_service_running(kind, endpoint, preferred_only, requested_generation) => {},
        }
    }

    async fn ensure_local_service_running(
        &self,
        kind: Kind,
        endpoint: &str,
        preferred_only: bool,
        requested_generation: Option<u64>,
    ) {
        let requested_endpoint = endpoint;
        let (endpoint, generation, retired, already_starting) = {
            let Ok(mut state) = self.lock() else { return };
            let explicit_native_start =
                state.saved_account_qr && !preferred_only && requested_generation.is_some();
            if state.shutdown.is_cancelled() || (state.network_disabled && !explicit_native_start) {
                return;
            }
            if preferred_only
                && !matches!(state.preferred_local_service(), Ok(Some((current_kind, current_endpoint))) if current_kind == kind && current_endpoint == requested_endpoint)
            {
                return;
            }
            let slot = state.local_services.get_mut(kind);
            if requested_generation.is_some_and(|value| value != slot.generation)
                || !slot.auto_start_allowed()
            {
                return;
            }
            // Validate only after the lifecycle/selection checks. A delayed
            // task for an invalid old address must not overwrite a newer
            // service state or undo an explicit Stop.
            let endpoint = match Endpoint::parse(kind, endpoint) {
                Ok(endpoint) => endpoint,
                Err(_) => {
                    slot.set("failed", "首选服务地址不是本机 HTTP 地址");
                    return;
                }
            };
            slot.observe_endpoint(requested_endpoint);
            let retired = slot.switch_endpoint(endpoint.port);
            if requested_generation.is_none() && slot.view().owned && slot.state == "starting" {
                (endpoint, slot.generation, retired, true)
            } else {
                slot.generation = slot.generation.wrapping_add(1);
                slot.set("checking", "正在检查本地服务");
                (endpoint, slot.generation, retired, false)
            }
        };
        retired.reap().await;
        if already_starting {
            // An owned process is already booting on this port under an active
            // readiness loop; do not cancel its monitor or mark it failed.
            return;
        }
        match local_service::probe(kind, &endpoint).await {
            Health::Ready => {
                self.set_local_status(kind, Some(generation), "ready", "本地服务已就绪");
                return;
            }
            Health::Timeout => {
                self.set_local_status(
                    kind,
                    Some(generation),
                    "unknown",
                    "服务检查超时，请稍后重试",
                );
                return;
            }
            Health::Unready => {
                self.set_local_status(
                    kind,
                    Some(generation),
                    "failed",
                    "已有服务未就绪，请检查其模型状态",
                );
                return;
            }
            Health::Foreign => {
                self.set_local_status(
                    kind,
                    Some(generation),
                    "failed",
                    "端口已占用，但不是对应的 TTS 服务",
                );
                return;
            }
            Health::LegacyDots => {
                self.set_local_status(
                    kind,
                    Some(generation),
                    "failed",
                    "已有旧版 dots 服务不支持任意参考路径；请关闭后用本应用启动",
                );
                return;
            }
            Health::Offline => {}
        }
        let (retired, launched) = {
            let Ok(mut state) = self.lock() else { return };
            if preferred_only
                && !matches!(state.preferred_local_service(), Ok(Some((current_kind, current_endpoint))) if current_kind == kind && current_endpoint == requested_endpoint)
            {
                return;
            }
            if state.shutdown.is_cancelled() {
                return;
            }
            let data_dir = state.store.data_dir().to_path_buf();
            let slot = state.local_services.get_mut(kind);
            if slot.generation != generation || !slot.auto_start_allowed() {
                return;
            }
            if slot.directory.is_none() {
                slot.set("unconfigured", "请选择本地 TTS 安装目录");
                return;
            }
            let (retired, launched) = slot.launch(kind, &endpoint, &data_dir);
            if let Err(error) = &launched {
                slot.set("failed", "本地服务启动失败");
                slot.message = error.clone();
            }
            (retired, launched.is_ok())
        };
        retired.reap().await;
        if !launched {
            return;
        }
        // Model initialization may compile kernels on first run. This task is
        // asynchronous and never blocks the window or retries a failed spawn.
        for _ in 0..360 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let exited = {
                let Ok(mut state) = self.lock() else { return };
                let slot = state.local_services.get_mut(kind);
                if slot.generation != generation {
                    return;
                }
                slot.take_exited()
            };
            if let Some(exited) = exited {
                exited.reap().await;
                return;
            }
            match local_service::probe(kind, &endpoint).await {
                Health::Ready => {
                    self.set_local_status(kind, Some(generation), "ready", "本地服务已就绪");
                    return;
                }
                Health::Foreign => {
                    self.set_local_status(
                        kind,
                        Some(generation),
                        "failed",
                        "端口被其他服务占用，请检查本地服务",
                    );
                    return;
                }
                Health::LegacyDots => {
                    self.set_local_status(
                        kind,
                        Some(generation),
                        "failed",
                        "已有旧版 dots 服务不支持任意参考路径；请关闭后用本应用启动",
                    );
                    return;
                }
                Health::Offline | Health::Unready | Health::Timeout => {}
            }
        }
        self.set_local_status(
            kind,
            Some(generation),
            "failed",
            "服务加载超过 30 分钟，请检查安装目录",
        );
    }

    fn set_local_status(
        &self,
        kind: Kind,
        generation: Option<u64>,
        status: &'static str,
        message: &'static str,
    ) {
        if let Ok(mut state) = self.lock() {
            let slot = state.local_services.get_mut(kind);
            if generation.is_none_or(|value| value == slot.generation) {
                slot.set(status, message);
            }
        }
    }

    pub fn shutdown_token(&self) -> Result<CancellationToken, String> {
        Ok(self.lock()?.shutdown.clone())
    }

    /// A terminal barrier, unlike Stop All which allows an explicit restart.
    pub fn stop_owned_local_services(&self) {
        // The process trees end after the state lock is released.
        drop(self.close_owned_local_services());
    }

    fn close_owned_local_services(&self) -> local_service::Retired {
        let Ok(mut state) = self.lock() else {
            return local_service::Retired::default();
        };
        state.shutdown.cancel();
        state.start_cancel.cancel();
        state.audition_cancel.cancel();
        state.qr_cancel.cancel();
        if state.native_bili_qr.take().is_some() {
            state.bili_qr = None;
        }
        state.qr_generation = state.qr_generation.wrapping_add(1);
        state.bili_profile_epoch = state.bili_profile_epoch.wrapping_add(1);
        state.broadcast.invalidate();
        state.moderation.invalidate();
        state.chat_send.invalidate();
        state.invalidate_obs_activity(false);
        state.overlay_server = None;
        if let Some(audio) = &state.audio {
            audio.writer.cancel_active();
        }
        state.local_services.stop_owned()
    }

    pub async fn shutdown(&self) {
        self.cancel_doubao_web_login(None);
        self.close_owned_local_services().reap().await;
        let _ = tokio::time::timeout(Duration::from_secs(3), self.stop(true)).await;
        if let Ok(mut state) = self.lock() {
            state.live = None;
            state.scheduler = None;
            state.audio = None;
        }
    }

    async fn probe(&self, id: &str) -> Result<Value, String> {
        self.require_network()?;
        let connection = self
            .lock()?
            .store
            .connections()
            .map_err(display)?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or("服务连接不存在")?;
        let ConnectionSettings::Dots {
            endpoint,
            timeout_secs,
        } = connection.settings
        else {
            return Err("此服务通过明确的试听操作验证；健康检查仅适用于 dots.tts".into());
        };
        let mut config = DotsConfig::new(endpoint);
        config.timeout_secs = timeout_secs;
        let client = DotsClient::new(config).map_err(display)?;
        let cancel = CancellationToken::new();
        let health = client.health(&cancel).await.map_err(display)?;
        if !health.ready {
            return Ok(
                json!({"ready":false,"status":health.status,"needs_restart":health.needs_restart,"voices":[]}),
            );
        }
        let voices = client.voices(&cancel).await.map_err(display)?;
        Ok(
            json!({"ready":health.ready,"status":health.status,"needs_restart":health.needs_restart,"voices":voices.into_iter().map(|v|json!({"name":v.name,"size_kb":v.size_kb,"has_prompt_text":v.has_prompt_text})).collect::<Vec<_>>()}),
        )
    }
}

fn catalog_audition_preview(store: &DataStore, payload: &Value) -> Result<RulePreview, String> {
    let connection_id = required_str(payload, "connection_id")?;
    let connection = store
        .connections()
        .map_err(display)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or("请先连接这个声音服务")?;
    let provider = connection.settings.provider();
    let raw_voice = required_str(payload, "voice_id")?;
    let voice_id = match provider {
        Provider::Doubao => dobao::normalize_voice_id(raw_voice).map_err(display)?,
        Provider::FishAudio => fish::normalize_voice_id(raw_voice).map_err(display)?,
        _ => raw_voice.to_owned(),
    };
    let sovits = if provider == Provider::GptSovits {
        Some(parse(&payload["sovits"])?)
    } else {
        None
    };
    let preset = VoicePreset {
        id: format!("catalog-{}", Uuid::new_v4()),
        name: voice_id.clone(),
        connection_id: connection_id.to_owned(),
        provider,
        voice_id,
        speed: 1.0,
        volume: 1.0,
        sovits,
    };
    RulePreview::voice_audition(preset, required_str(payload, "text")?).map_err(display)
}

fn doubao_connection_for_login(store: &DataStore, id: &str) -> Result<ServiceConnection, String> {
    let existing = store
        .connections()
        .map_err(display)?
        .into_iter()
        .find(|connection| connection.id == id);
    let mut connection = match existing {
        Some(connection) if connection.settings.provider() == Provider::Doubao => connection,
        Some(_) => return Err("豆包连接已更改，请重新扫码".into()),
        None => ServiceConnection {
            id: id.to_owned(),
            name: "豆包".into(),
            settings: ConnectionSettings::Doubao { timeout_secs: 30 },
            has_credential: false,
        },
    };
    // Keep newly confirmed login requests short even if an older build saved
    // a much longer timeout. Explicit shorter values remain intact.
    if let ConnectionSettings::Doubao { timeout_secs } = &mut connection.settings
        && !(1..=30).contains(timeout_secs)
    {
        *timeout_secs = 30;
    }
    Ok(connection)
}

fn save_confirmed_doubao_credential(
    store: &mut DataStore,
    connection: &ServiceConnection,
    cookie: &[u8],
    cancel: &CancellationToken,
    resume: impl FnOnce(),
) -> Result<bool, String> {
    if cancel.is_cancelled() {
        return Ok(false);
    }
    store
        .save_connection_with_credential(connection, Some(cookie))
        .map_err(display)?;
    resume();
    Ok(true)
}

fn qr_url_png(url: &str) -> Result<String, String> {
    let code = QrCode::new(url.as_bytes()).map_err(display)?;
    let width = code.width();
    let modules: Vec<bool> = code
        .to_colors()
        .into_iter()
        .map(|c| c == Color::Dark)
        .collect();
    matrix_png(width, &modules)
}
fn qr_visual_png(visual: &QrVisual) -> Result<String, String> {
    match visual {
        QrVisual::Png(bytes) => Ok(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )),
        QrVisual::Matrix { width, modules } => matrix_png(*width, modules),
    }
}
fn matrix_png(width: usize, modules: &[bool]) -> Result<String, String> {
    if width == 0 || width > 2048 || modules.len() != width * width {
        return Err("二维码格式无效".into());
    }
    let scale = 5;
    let border = 4;
    let side = (width + border * 2) * scale;
    let mut pixels = vec![255u8; side * side];
    for y in 0..width {
        for x in 0..width {
            if modules[y * width + x] {
                for dy in 0..scale {
                    for dx in 0..scale {
                        pixels[((y + border) * scale + dy) * side + (x + border) * scale + dx] = 0;
                    }
                }
            }
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, side as u32, side as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(display)?;
        writer.write_image_data(&pixels).map_err(display)?;
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

struct DataResetPlan {
    root: PathBuf,
    remove: Vec<PathBuf>,
    remove_dirs: Vec<PathBuf>,
    preserved: Vec<String>,
}

impl DataResetPlan {
    fn inspect(data_dir: &Path) -> Result<Self, String> {
        let root = data_dir.canonicalize().map_err(display)?;
        let mut plan = Self {
            root,
            remove: Vec::new(),
            remove_dirs: Vec::new(),
            preserved: Vec::new(),
        };
        for entry in std::fs::read_dir(&plan.root).map_err(display)? {
            let path = entry.map_err(display)?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match name.as_ref() {
                "danmakuvoice.sqlite3"
                | "danmakuvoice.sqlite3-wal"
                | "danmakuvoice.sqlite3-shm"
                | "danmakuvoice.sqlite3-journal" => {
                    checked_data_entry(&path, &plan.root, false)?;
                }
                "desktop-paths.json" => {
                    checked_data_entry(&path, &plan.root, false)?;
                    plan.remove.push(path);
                }
                "cache" => {
                    checked_data_entry(&path, &plan.root, true)?;
                    for child in std::fs::read_dir(&path).map_err(display)? {
                        let child = child.map_err(display)?.path();
                        match child.file_name().and_then(|name| name.to_str()) {
                            Some("dots") => plan.inspect_owned_cache(&child, &path, 0)?,
                            Some("ffmpeg") => plan.inspect_embedded_ffmpeg_cache(&child, &path)?,
                            _ => plan.preserved.push(plan.relative(&child)),
                        }
                    }
                }
                "references" => {
                    // Reference audio is always an original path now. Older
                    // builds may have stored files here, so keep the entire
                    // directory when clearing application settings.
                    checked_data_entry(&path, &plan.root, true)?;
                    plan.preserved.push(plan.relative(&path));
                }
                "assets" | "backups" | "logs" => {
                    checked_data_entry(&path, &plan.root, true)?;
                    for child in std::fs::read_dir(&path).map_err(display)? {
                        let child = child.map_err(display)?.path();
                        let child_name = child.file_name().unwrap_or_default().to_string_lossy();
                        let service_log =
                            name == "logs" && local_service::is_service_log_name(&child_name);
                        let owned = match name.as_ref() {
                            "assets" => managed_asset_name(&child_name),
                            "backups" => managed_backup_name(&child_name),
                            _ => {
                                service_log
                                    || matches!(
                                        child_name.as_ref(),
                                        "current.jsonl"
                                            | "previous-1.jsonl"
                                            | "previous-2.jsonl"
                                            | "previous-3.jsonl"
                                            | "previous-4.jsonl"
                                    )
                            }
                        };
                        if owned {
                            checked_data_entry(&child, &path, false)?;
                            // diagnostics::clear removes its own JSONL files.
                            if name != "logs" || service_log {
                                plan.remove.push(child);
                            }
                        } else {
                            plan.preserved.push(plan.relative(&child));
                        }
                    }
                }
                // The host clears WebView browsing data through its profile API.
                // Unknown directories and all their contents stay untouched.
                _ => plan.preserved.push(plan.relative(&path)),
            }
        }
        Ok(plan)
    }

    fn inspect_owned_cache(
        &mut self,
        path: &Path,
        parent: &Path,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 32 || self.remove.len() + self.remove_dirs.len() > 100_000 {
            return Err("本地 TTS 缓存目录过大，未清除任何数据".into());
        }
        checked_data_entry(path, parent, true)?;
        for entry in std::fs::read_dir(path).map_err(display)? {
            let child = entry.map_err(display)?.path();
            let metadata = std::fs::symlink_metadata(&child).map_err(display)?;
            if metadata.is_dir() {
                self.inspect_owned_cache(&child, path, depth + 1)?;
            } else {
                checked_data_entry(&child, path, false)?;
                self.remove.push(child);
            }
        }
        self.remove_dirs.push(path.to_owned());
        Ok(())
    }

    fn inspect_embedded_ffmpeg_cache(&mut self, path: &Path, parent: &Path) -> Result<(), String> {
        checked_data_entry(path, parent, true)?;
        let mut contains_unknown = false;
        for entry in std::fs::read_dir(path).map_err(display)? {
            let child = entry.map_err(display)?.path();
            let name = child.file_name().unwrap_or_default().to_string_lossy();
            let binary_hash = name
                .strip_prefix("ffmpeg-")
                .and_then(|name| name.strip_suffix(".exe"));
            let temporary_id = name
                .strip_prefix(".ffmpeg-")
                .and_then(|name| name.strip_suffix(".tmp"));
            // embedded_ffmpeg names its temporary file with a hyphenated UUID.
            let owned = binary_hash.is_some_and(|hash| {
                hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) || temporary_id.is_some_and(|id| {
                Uuid::parse_str(id).is_ok_and(|parsed| {
                    parsed.hyphenated().to_string() == id || parsed.simple().to_string() == id
                })
            });
            if owned {
                checked_data_entry(&child, path, false)?;
                self.remove.push(child);
            } else {
                contains_unknown = true;
                self.preserved.push(self.relative(&child));
            }
        }
        if !contains_unknown {
            self.remove_dirs.push(path.to_owned());
        }
        Ok(())
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
    }
}

fn checked_data_entry(path: &Path, parent: &Path, directory: bool) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path).map_err(display)?;
    let mut redirected = metadata.file_type().is_symlink();
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        redirected |= metadata.file_attributes() & 0x400 != 0;
    }
    if redirected
        || (directory && !metadata.is_dir())
        || (!directory && !metadata.is_file())
        || path.canonicalize().map_err(display)?.parent() != Some(parent)
    {
        return Err("应用数据路径含有链接或指向其他位置，未执行清除".into());
    }
    Ok(())
}

fn managed_asset_name(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(extension, "wav" | "mp3" | "flac" | "ogg" | "aac" | "m4a")
        && Uuid::parse_str(stem).is_ok_and(|id| id.to_string() == stem)
}

fn managed_backup_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".sqlite3") else {
        return false;
    };
    let Some(at) = stem.len().checked_sub(37) else {
        return false;
    };
    if !stem.is_char_boundary(at) || !stem.is_char_boundary(at + 1) {
        return false;
    }
    let (prefix, id) = stem.split_at(at);
    let Some(id) = id.strip_prefix('-') else {
        return false;
    };
    if !Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id) {
        return false;
    }
    if let Some(stamp) = prefix.strip_prefix("before-legacy-import-") {
        return stamp.parse::<u64>().is_ok();
    }
    let parts: Vec<_> = prefix.split('-').collect();
    if let ["before", old, "to", new, stamp] = parts.as_slice() {
        let version = |text: &str| {
            text.strip_prefix('v')
                .and_then(|value| value.parse::<u32>().ok())
        };
        return version(old)
            .zip(version(new))
            .is_some_and(|(old, new)| old > 0 && new > old)
            && stamp.parse::<u64>().is_ok();
    }
    false
}

/// Chat carried over a speech-mode restart, followed by the current session,
/// bounded like a single session's recent events.
fn carried_chat(carried: &[LiveEvent], current: &[LiveEvent]) -> Vec<LiveEvent> {
    let total = carried.len() + current.len();
    let skip = total.saturating_sub(LIVE_RECENT_EVENT_LIMIT);
    carried
        .iter()
        .chain(current.iter())
        .skip(skip)
        .cloned()
        .collect()
}

fn command_changes_configuration(action: &str) -> bool {
    !action.starts_with("bili.broadcast.")
        && !action.starts_with("bili.moderation.")
        && !action.starts_with("bili.chat.")
        && !matches!(
            action,
            "bili.qr.begin"
                | "bili.qr.cancel"
                | "doubao.qr.begin"
                | "doubao.qr.cancel"
                | "doubao.web.cancel"
                | "diagnostics.report"
                | "live.connect"
                | "live.disconnect"
                | "live.audience.refresh"
                | "live.audience.more"
                | "queue.stop"
                | "queue.skip"
                | "queue.clear"
                | "queue.jump"
                | "audition"
                | "audition.catalog"
                | "assets.audition"
                | "audio.test"
                | "rules.preview"
                | "models.scan"
                | "references.list"
                | "fish.settings.get"
                | "fish.voice.lookup"
                | "connections.probe"
                | "configuration.export"
                | "migration.preview"
                | "migration.cancel"
                | "local_services.check"
                | "local_services.start"
                | "local_services.stop"
                | "obs.test"
                | "obs.refresh"
                | "obs.bitrate.get"
                | "obs.bitrate.set"
                | "obs.launch"
                | "obs.overlay.add"
                | "obs.overlay.sync"
        )
}
fn new_overlay_token() -> String {
    Uuid::new_v4().simple().to_string()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as u64)
}

fn extract_diagnostic_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(end) = text[i + 1..].find(']')
        {
            let candidate = &text[i + 1..i + 1 + end];
            if candidate.starts_with("DV-")
                && candidate.len() <= 16
                && candidate
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                let token = format!("[{candidate}]");
                if !tokens.contains(&token) {
                    tokens.push(token);
                }
            }
            i += end + 2;
            continue;
        }
        i += 1;
    }
    for open in ['(', '（'] {
        let close = if open == '(' { ')' } else { '）' };
        let mut rest = text;
        while let Some(start) = rest.find(open) {
            let after = &rest[start + open.len_utf8()..];
            if let Some(end) = after.find(close) {
                let candidate = after[..end].trim();
                if !candidate.is_empty()
                    && candidate.len() <= 12
                    && candidate.bytes().all(|byte| byte.is_ascii_digit())
                {
                    let token = format!("code:{candidate}");
                    if !tokens.contains(&token) {
                        tokens.push(token);
                    }
                }
                rest = &after[end + close.len_utf8()..];
            } else {
                break;
            }
        }
    }
    tokens
}

impl crate::OfflinePreview {
    /// Commit exactly the settings covered by the Advanced confirmation. Hold the
    /// controller lock from the revision check through SQLite commit and cache invalidation.
    pub async fn reset_advanced(&self, revision: u64) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法恢复高级设置".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("高级设置已更新，请核对后重试".into());
            }
            state
                .store
                .with_savepoint(|store| {
                    let mut rules = store.load_rules()?;
                    rules.events = Default::default();
                    rules.templates = Default::default();
                    rules.sounds.clear();
                    store.save_rules(&rules)?;
                    let mut live = store.load_live_settings()?;
                    live.gift_merge = Default::default();
                    store.save_live_settings(&live)
                })
                .map_err(display)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn clear_reviewed_profile(&self, revision: u64) -> Result<Value, String> {
        #[cfg(windows)]
        let cleanup = crate::startup::clear_native_run;
        // Other platforms cannot create a Windows Run entry (see startup.set).
        // Keep the same revision-bound database and file cleanup on every host.
        #[cfg(not(windows))]
        let cleanup = |_: Option<&Path>| Ok(());
        self.clear_reviewed_profile_with(revision, cleanup).await
    }

    async fn clear_reviewed_profile_with(
        &self,
        revision: u64,
        cleanup: impl FnOnce(Option<&Path>) -> Result<(), String> + Send,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        self.app
            .clear_data(Some(revision), || match &self.startup_home {
                Some(parent) => cleanup(parent.as_deref()),
                None => Ok(()),
            })
            .await
            .map_err(|_| "未完成清除。请检查浏览数据或档案占用；部分数据可能已清除。".to_owned())?;
        self.app.snapshot()
    }

    pub fn diagnostics_report(&self) -> Result<String, String> {
        let state = self.app.lock()?;
        if !state.isolated_preview || !state.network_disabled {
            return Err("诊断报告需要隔离离线档案".into());
        }
        Ok(build_diagnostics_report(
            &state,
            dobao::DoubaoClient::process_pause_reason,
        ))
    }
}

fn build_diagnostics_report(
    state: &Controller,
    read_pause: impl FnOnce() -> Option<dobao::DoubaoPauseReason>,
) -> String {
    let install_mode = match crate::package::installed_root() {
        Ok(Some(_)) => "Microsoft Store (MSIX)",
        Ok(None) => "Portable / Local",
        Err(_) => "Unknown",
    };
    let live = state
        .live
        .as_ref()
        .map(|live| live.snapshot())
        .unwrap_or_else(|| state.last_live.clone());
    let default_preset = state.store.load_rules().ok().and_then(|rules| {
        let default_id = rules.default_preset_id?;
        state
            .store
            .presets()
            .ok()?
            .into_iter()
            .find(|preset| preset.id == default_id)
    });
    let default_provider = default_preset
        .as_ref()
        .map(|preset| format!("{:?}", preset.provider))
        .unwrap_or_else(|| "None".to_owned());
    let default_voice_tuning = default_preset.as_ref().map_or_else(
        || "none".to_owned(),
        |preset| {
            format!(
                "volume={}% speed={:.1}x",
                (preset.volume * 100.0).round() as i64,
                preset.speed
            )
        },
    );
    let queue_history: Vec<_> = state
        .scheduler
        .as_ref()
        .map(|scheduler| {
            let queue_state = scheduler.state();
            let queue = queue_state.borrow();
            let start = queue.history.len().saturating_sub(10);
            queue.history[start..].to_vec()
        })
        .unwrap_or_default();
    let mut codes = Vec::new();
    for source in [
        state.status.as_str(),
        state.qr.message.as_str(),
        state.doubao_web_login.message.as_str(),
    ] {
        for token in extract_diagnostic_tokens(source) {
            if !codes.contains(&token) {
                codes.push(token);
            }
        }
    }
    if let Some(failed) = queue_history
        .iter()
        .rev()
        .find(|record| record.state == scheduler::JobState::Failed)
    {
        for token in extract_diagnostic_tokens(&failed.detail) {
            if !codes.contains(&token) {
                codes.push(token);
            }
        }
    }
    let output_mode = match &state.prefs.output {
        audio::OutputSelection::Default => "default",
        audio::OutputSelection::Named(_) => "custom",
    };
    let (doubao_expired, doubao_pause) = state.doubao_status(read_pause);
    let mut lines = vec![
        "DanmakuVoice Diagnostics (no credentials, cookies, usernames or room IDs)".to_owned(),
        format!("App Version: {}", env!("CARGO_PKG_VERSION")),
        format!("OS: {} ({})", std::env::consts::OS, std::env::consts::ARCH),
        format!("Install Mode: {install_mode}"),
        if state.saved_account_qr {
            // The shared command gate does not describe native account connectivity.
            "Profile Mode: Account".to_owned()
        } else {
            format!("Network Disabled: {}", state.network_disabled)
        },
        format!(
            "Account Signed In: {} | Onboarding Done: {}",
            state.bili_user_id.is_some(),
            state.prefs.onboarding_done
        ),
        format!(
            "Live: running={} connecting={} state={} errors={}",
            live.running,
            state.connecting,
            room_state(&live.room_state).0,
            live.errors
        ),
        format!(
            "Audio: master_volume={}% muted={} effective_volume={}% output={} default_voice=({})",
            (state.prefs.master_volume * 100.0).round() as i64,
            state.prefs.muted,
            (state.prefs.playback_volume() * 100.0).round() as i64,
            output_mode,
            default_voice_tuning,
        ),
        format!(
            "TTS: enabled={} default_provider={} doubao_expired={} doubao_pause={} doubao_web={}",
            state.prefs.tts_enabled,
            default_provider,
            doubao_expired,
            doubao_pause.unwrap_or("none"),
            state.doubao_web_login.status
        ),
        format!(
            "Overlay: enabled={} running={} | Local Services: dots={} gpt_sovits={}",
            state.overlay_settings.enabled,
            state.overlay_server.is_some(),
            state.local_services.dots.view().state,
            state.local_services.gpt_sovits.view().state,
        ),
        format!(
            "Active Error Codes: {}",
            if codes.is_empty() {
                "none".to_owned()
            } else {
                codes.join(", ")
            }
        ),
    ];
    if queue_history.is_empty() {
        lines.push("Recent Playback: none".to_owned());
    } else {
        lines.push(format!("Recent Playback ({}):", queue_history.len()));
        for record in &queue_history {
            let state_label = format!("{:?}", record.state).to_lowercase();
            let detail_codes = if record.state == scheduler::JobState::Failed {
                extract_diagnostic_tokens(&record.detail).join(" ")
            } else {
                String::new()
            };
            if detail_codes.is_empty() {
                lines.push(format!("  #{}  {}", record.id, state_label));
            } else {
                lines.push(format!(
                    "  #{}  {}  {}",
                    record.id, state_label, detail_codes
                ));
            }
        }
    }
    match diagnostics::recent_records(state.store.data_dir(), 200) {
        Ok(records) => {
            let filtered: Vec<_> = records
                .into_iter()
                .filter(|record| record.code != "ui_activity" && record.code != "ui_memory_target")
                .collect();
            let tail = &filtered[filtered.len().saturating_sub(30)..];
            if tail.is_empty() {
                lines.push("Recent Diagnostic Events: none".to_owned());
            } else {
                lines.push(format!("Recent Diagnostic Events ({}):", tail.len()));
                for record in tail {
                    if let Some(number) = record.number {
                        lines.push(format!(
                            "  {}  {}  ({})",
                            record.at_unix_ms, record.code, number
                        ));
                    } else {
                        lines.push(format!("  {}  {}", record.at_unix_ms, record.code));
                    }
                }
            }
        }
        Err(_) => lines.push("Recent Diagnostic Events: unavailable".to_owned()),
    }
    lines.join("\n")
}

/// Render options sent to overlay pages. The token and port stay in the app.
fn overlay_config(settings: &OverlaySettings) -> Value {
    json!({
        "style": settings.style,
        "corner": settings.corner,
        "offset_x": settings.offset_x,
        "offset_y": settings.offset_y,
        "scale": settings.scale,
        "vignette": settings.vignette,
        "history_opacity": settings.history_opacity,
        "title": settings.title,
        "tagline": settings.tagline,
        "merge": settings.merge_duplicates,
        "linger_seconds": settings.linger_seconds,
    })
}

/// Audio-only entry results must not consume an overlay replay slot.
fn overlay_recent_start(results: &[ProcessedLiveEvent], limit: usize) -> usize {
    results
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, result)| result.event.kind != EventKind::Entry)
        .nth(limit.saturating_sub(1))
        .map_or(0, |(index, _)| index)
}

/// First result to send. Initial spine replay is bounded by the hub capacity
/// and survives idle time; cards retain their existing freshness window.
fn overlay_feed_start(
    results: &[ProcessedLiveEvent],
    previous: Option<Option<&ProcessedLiveEvent>>,
    now_ms: u64,
    linger_ms: u64,
    persistent_spine: bool,
) -> usize {
    let start = match previous {
        None if persistent_spine => {
            let recent = overlay_recent_start(results, crate::overlay::REPLAY_ITEMS);
            results
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, result)| {
                    !matches!(result.event.kind, EventKind::SuperChat | EventKind::Entry)
                })
                .take(crate::overlay::SPINE_REPLAY_ITEMS)
                .last()
                .map_or(recent, |(index, _)| recent.min(index))
        }
        None => {
            let fresh = results
                .iter()
                .enumerate()
                .rev()
                .find(|(_, result)| {
                    result.event.kind != EventKind::Entry
                        && now_ms.saturating_sub(result.event.observed_at_ms) > linger_ms
                })
                .map_or(0, |(index, _)| index + 1);
            fresh.max(overlay_recent_start(results, 3))
        }
        Some(None) => 0,
        Some(Some(last)) => results
            .iter()
            .rposition(|result| result == last)
            .map(|index| index + 1)
            .unwrap_or_else(|| {
                results
                    .iter()
                    .position(|result| result.event.observed_at_ms > last.event.observed_at_ms)
                    .unwrap_or(results.len())
            }),
    };
    start.min(results.len())
}

fn publish_overlay_results(
    hub: &OverlayHub,
    settings: &OverlaySettings,
    cursor: &mut OverlayCursor,
    results: &[ProcessedLiveEvent],
    clock_ms: u64,
    boundary: (u64, u64),
    reading_job: Option<u64>,
) {
    let (session, replay_after_ms) = boundary;
    let start = overlay_feed_start(
        results,
        cursor.primed.then_some(cursor.last.as_ref()),
        clock_ms,
        u64::from(settings.linger_seconds) * 1000,
        settings.style == OverlayStyle::Spine,
    );
    if settings.style == OverlayStyle::Spine
        && let Some(job_id) = reading_job
        && let Some((_, result)) = results.iter().enumerate().find(|(index, result)| {
            *index < start && matches!(result.outcome, LiveEventOutcome::Enqueued { job_id: found } if found == job_id)
        })
        && result.event.kind != EventKind::SuperChat
        && let Some(item) = overlay_item(result, settings)
    {
        hub.ensure_session_reading_item(item, session, result.event.observed_at_ms, job_id);
    }
    let initial_spine = !cursor.primed && settings.style == OverlayStyle::Spine;
    let recent = overlay_recent_start(results, crate::overlay::REPLAY_ITEMS);
    for (index, result) in results.iter().enumerate().skip(start) {
        if initial_spine
            && result.event.kind == EventKind::SuperChat
            && (index < recent
                || clock_ms.saturating_sub(result.event.observed_at_ms)
                    > u64::from(settings.linger_seconds) * 1000)
        {
            continue;
        }
        if result.event.observed_at_ms >= replay_after_ms
            && let Some(item) = overlay_item(result, settings)
        {
            hub.publish_session_item(item, session, result.event.observed_at_ms, reading_job);
        }
    }
    cursor.last = results.last().cloned();
}

fn overlay_reading_job(current: Option<SpeechJob>, replay_after_ms: u64) -> Option<SpeechJob> {
    current.filter(|job| {
        job.origin == JobOrigin::Live
            && job.preview.event.kind != EventKind::Entry
            && job.preview.event.observed_at_ms >= replay_after_ms
    })
}

/// A stable, non-reversible viewer key for avatar colors and grouping.
fn viewer_key(event: &LiveEvent) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    match event.user_id {
        Some(id) => id.hash(&mut hasher),
        None => event.user_name.hash(&mut hasher),
    }
    format!("{:016x}", hasher.finish())
}

/// Copy of one processed live message for overlay pages, filtered by the
/// overlay switches. Names are removed here, not in the page.
fn overlay_item(result: &ProcessedLiveEvent, settings: &OverlaySettings) -> Option<Value> {
    let event = &result.event;
    let shown = match event.kind {
        EventKind::Danmaku => settings.show_danmaku,
        EventKind::Gift => settings.show_gift,
        EventKind::SuperChat => settings.show_super_chat,
        EventKind::Guard => settings.show_guard,
        // Entry announcements are audio-only until an overlay design is requested.
        EventKind::Entry => false,
    };
    if !shown {
        return None;
    }
    let named = match settings.names {
        OverlayNames::None => false,
        OverlayNames::Special => event.kind != EventKind::Danmaku,
        OverlayNames::All => true,
    };
    Some(json!({
        "kind": event.kind,
        "viewer": viewer_key(event),
        "name": if named { event.user_name.as_str() } else { "" },
        "avatar": event.avatar_url,
        "message": event.message,
        "emotes": event.emotes,
        "sticker": event.is_bilibili_emoticon,
        "gift": event.gift_name,
        "quantity": event.quantity,
        "price": event.price_yuan,
        "guard": event.guard_name,
        "at": event.observed_at_ms,
        "job_id": match result.outcome {
            LiveEventOutcome::Enqueued { job_id } => Some(job_id),
            _ => None,
        },
    }))
}

/// Test messages appear only on overlay pages: they are not chat, never
/// enter the playback queue and never reach the B站 connection.
fn overlay_demo_item(kind: &str, settings: &OverlaySettings) -> Result<Value, String> {
    let named = settings.names != OverlayNames::None;
    let item = match kind {
        "danmaku" => json!({
            "kind": "danmaku",
            "message": "这是一条测试弹幕，OBS 里看到它就说明已经连好了",
            "demo_read_ms": 4200,
        }),
        "super_chat" => json!({
            "kind": "super_chat",
            "name": if named { "弹幕姬测试" } else { "" },
            "message": "测试醒目留言：今晚也要开开心心～",
            "price": 50,
            "demo_read_ms": 3600,
        }),
        _ => return Err("不支持的测试内容".into()),
    };
    let mut item = item;
    item["viewer"] = json!("demo");
    item["demo"] = json!(true);
    item["at"] = json!(now_ms());
    Ok(item)
}

fn display(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn parse<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|_| "表单内容不完整或格式无效".into())
}
fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("请填写 {key}"))
}
fn bool_field(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}
fn positive_id(value: &Value) -> Result<u64, String> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|n| *n > 0)
        .ok_or_else(|| "UID / 房间号必须是正整数".into())
}
fn confirmed(payload: &Value) -> Result<(), String> {
    if bool_field(payload, "confirmed", false) {
        Ok(())
    } else {
        Err("请先确认此操作".into())
    }
}
fn absolute_path(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("请选择完整的绝对路径".into())
    }
}
fn devices_json() -> Value {
    #[cfg(test)]
    if crate::isolated_unit_host() {
        return json!([]);
    }
    match audio::enumerate_devices() {
        Ok(devices)=>json!(devices.into_iter().map(|d|json!({"name":d.name,"is_default":d.is_default,"selection":{"named":d.name}})).collect::<Vec<_>>()),
        Err(_)=>json!([]),
    }
}
fn preview_json(p: &RulePreview) -> Value {
    json!({"event":p.event,"filtered_reason":p.filtered_reason,"final_text":p.final_text,"parts":p.parts,"voice":p.voice,"pending_legacy_binding":p.pending_legacy_binding})
}
fn job_json(j: &SpeechJob) -> Value {
    json!({"id":j.id,"origin":if j.origin==JobOrigin::Live{"live"}else{"audition"},"text":j.preview.final_text,"user_name":j.preview.event.user_name,"event":if j.origin==JobOrigin::Live {Some(&j.preview.event)} else {None}})
}
fn queue_json(q: &QueueSnapshot) -> Value {
    json!({"accepting":q.accepting,"current":q.current.as_ref().map(job_json),"pending":q.pending.iter().map(job_json).collect::<Vec<_>>(),"history":q.history.iter().map(|h|json!({"id":h.id,"state":format!("{:?}",h.state).to_lowercase(),"detail":h.detail})).collect::<Vec<_>>()})
}
fn room_state(state: &RoomState) -> (&'static str, String) {
    match state {
        RoomState::Stopped => ("stopped", "尚未连接".into()),
        RoomState::SessionExpired { .. } => (
            "session_expired",
            "哔哩哔哩登录已失效，请重新扫码 [DV-B09]".into(),
        ),
        RoomState::RoomNotFound { .. } => (
            "room_not_found",
            "直播间不存在，请检查房间号 [DV-B12]".into(),
        ),
        RoomState::Connecting { .. } => ("connecting", "正在连接".into()),
        RoomState::Connected { .. } => ("connected", "已连接，等待弹幕".into()),
        RoomState::Reconnecting {
            api_code: Some(code),
            ..
        } => (
            "reconnecting",
            format!("B站拒绝了请求（代码 {code}），正在重试"),
        ),
        RoomState::Reconnecting { .. } => ("reconnecting", "连接中断，正在重连".into()),
    }
}

/// Bilibili's API code for the reconnect in progress; `None` for network loss.
fn reconnect_code(state: &RoomState) -> Option<i64> {
    match state {
        RoomState::Reconnecting { api_code, .. } => *api_code,
        _ => None,
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "app_history_epoch_tests.rs"]
mod history_epoch_tests;
