//! Explicit live-room session, with enqueue-time configuration snapshots.
//!
//! Constructing this controller performs no login, room connection, or TTS
//! request. `start` is the user action that begins receiving room events. It
//! shares the audio scheduler with audition: `stop` cancels only live jobs,
//! leaving audition jobs in the same FIFO.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

use thiserror::Error;
use tokio::{
    sync::{Mutex, mpsc, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{
    bilibili::{BiliError, BiliRoomClient, BiliSession, RoomState},
    diagnostics::{self, DiagnosticCode},
    event_pipeline::EventPipeline,
    live_history::LiveHistory,
    model::{EventKind, GiftMergeSettings, LiveEvent, Provider},
    playback::PreparedPlayback,
    received_emotes::ReceivedEmoteCatalog,
    rules::{RulePreview, RuleSet},
    scheduler::{JobOrigin, SchedulerHandle, SubmitError},
    storage::{DataStore, StorageError},
    tts::dobao::DoubaoDevice,
};

/// Backpressure reaches the room receiver when configuration or playback
/// cannot keep up. A disconnected receiver causes the room task to exit.
pub const LIVE_EVENT_CHANNEL_CAPACITY: usize = 128;
/// Raw event limit and the per-class processed result limit.
pub const LIVE_RECENT_EVENT_LIMIT: usize = 100;
/// A private authenticated receive trial seals its memory archive at this size.
pub const PRIVATE_RECEIVE_TRIAL_MAX_EVENTS: u64 = 4096;
pub(crate) const MAX_LIVE_EVENT_BYTES: usize = 16 * 1024;
// This is a bound on retained raw rule text, not on the rules users can save.
// Oversized dictionaries still use a fresh full decode per ingress read.
const MAX_CACHED_INGRESS_RULES_BYTES: usize = 256 * 1024;

#[cfg(feature = "qa-fixtures")]
#[doc(hidden)]
pub mod announcement;
#[cfg(test)]
#[path = "live/receive_lifecycle_tests.rs"]
mod receive_lifecycle_tests;
#[cfg(any(test, feature = "qa-fixtures"))]
pub mod synthetic;
#[cfg(feature = "qa-fixtures")]
pub mod trial_transport;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveFailure {
    Storage,
    Rules,
    Prepare,
    QueueFull,
    QueueStopped,
    Worker,
}

impl From<StorageError> for LiveFailure {
    fn from(_: StorageError) -> Self {
        Self::Storage
    }
}

/// Counters belong to the current (or most recently stopped) session. Recent
/// message text is kept only in memory for the UI; events above 16 KiB are
/// rejected before retention. No credential, provider error, or path is kept.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveEventOutcome {
    DisplayOnly,
    Filtered,
    NoVoice,
    Enqueued { job_id: u64 },
    Failed(LiveFailure),
}

/// A de-duplicated or merged event after rule evaluation. It may represent
/// several source gifts; raw packets remain in `recent_events` separately.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessedLiveEvent {
    pub event: LiveEvent,
    pub outcome: LiveEventOutcome,
}

#[derive(Clone, PartialEq)]
pub struct LiveSnapshot {
    pub running: bool,
    pub room_id: Option<u64>,
    /// Canonical room returned by room_init; retained through reconnect/stop.
    pub resolved_room_id: Option<u64>,
    pub room_state: RoomState,
    pub received: u64,
    pub enqueued: u64,
    pub filtered: u64,
    pub no_voice: u64,
    pub errors: u64,
    pub emote_lookup_error: Option<String>,
    pub last_failure: Option<LiveFailure>,
    /// Most recent raw events, at most `LIVE_RECENT_EVENT_LIMIT` in total.
    pub recent_events: Vec<LiveEvent>,
    /// Keeps up to `LIVE_RECENT_EVENT_LIMIT` entries and the same number of
    /// other results, retaining their global processing order. Entry bursts
    /// must not evict the visible events needed to restore an OBS overlay.
    pub recent_results: Vec<ProcessedLiveEvent>,
}

impl fmt::Debug for LiveSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveSnapshot")
            .field("running", &self.running)
            .field("room_id", &self.room_id)
            .field("room_state", &self.room_state)
            .field("received", &self.received)
            .field("enqueued", &self.enqueued)
            .field("filtered", &self.filtered)
            .field("no_voice", &self.no_voice)
            .field("errors", &self.errors)
            .field("last_failure", &self.last_failure)
            .field("recent_events", &self.recent_events.len())
            .field("recent_results", &self.recent_results.len())
            .finish()
    }
}

impl LiveSnapshot {
    pub fn canonical_room_id(&self) -> Option<u64> {
        self.resolved_room_id.or(match self.room_state {
            RoomState::Connected { room_id, .. } => Some(room_id),
            _ => self.room_id,
        })
    }
}

impl Default for LiveSnapshot {
    fn default() -> Self {
        Self {
            running: false,
            room_id: None,
            resolved_room_id: None,
            room_state: RoomState::Stopped,
            received: 0,
            enqueued: 0,
            filtered: 0,
            no_voice: 0,
            errors: 0,
            last_failure: None,
            emote_lookup_error: None,
            recent_events: Vec::new(),
            recent_results: Vec::new(),
        }
    }
}

#[derive(Debug, Error)]
pub enum LiveError {
    #[error("直播会话已启动 [DV-V01]")]
    AlreadyRunning,
    #[error("直播间连接失败：{0} [DV-V02]")]
    Room(#[from] BiliError),
    #[error("播放调度器已关闭 [DV-V03]")]
    Scheduler,
    #[error("仅显示弹幕的会话没有播放组件，请启用语音后重新连接 [DV-V04]")]
    PlaybackUnavailable,
    #[error("隔离接收试用不支持此启动方式 [DV-V05]")]
    ReceiveTrialMode,
}

enum LiveStart {
    Standard(Option<BiliSession>),
    PrivateReceiveTrial(BiliSession),
}

struct Running {
    cancel: CancellationToken,
    worker: JoinHandle<()>,
}

struct WorkerContext {
    history: LiveHistory,
    scheduler: Arc<OnceLock<SchedulerHandle>>,
    tts_enabled: Arc<Mutex<bool>>,
    playback_changes: watch::Receiver<u64>,
    emote_catalog: watch::Receiver<Arc<ReceivedEmoteCatalog>>,
    // No storage capability exists in the synthetic display-only worker.
    data_dir: Option<WorkerStorage>,
    dobao_device: Option<DoubaoDevice>,
    updates: watch::Sender<LiveSnapshot>,
    cancel: CancellationToken,
    room_driven: bool,
}

#[derive(Clone)]
enum WorkerStorage {
    Profile(PathBuf),
    // Tokio cannot abort a running spawn_blocking operation. Its owned clone
    // must keep a test profile alive until that operation has closed SQLite.
    #[cfg(any(test, feature = "qa-fixtures"))]
    Fixture(Arc<tempfile::TempDir>),
}

impl WorkerStorage {
    fn path(&self) -> &Path {
        match self {
            Self::Profile(path) => path,
            #[cfg(any(test, feature = "qa-fixtures"))]
            Self::Fixture(directory) => directory.path(),
        }
    }
}

/// A single-room controller. A supplied device stays fixed; otherwise a stored
/// Doubao identity is loaded lazily only for an event that needs it.
pub struct LiveController {
    history: LiveHistory,
    room: BiliRoomClient,
    scheduler: Arc<OnceLock<SchedulerHandle>>,
    tts_enabled: Arc<Mutex<bool>>,
    playback_changes: watch::Sender<u64>,
    // A private receive trial has no profile, not even a placeholder path.
    data_dir: Option<PathBuf>,
    dobao_device: Option<DoubaoDevice>,
    running: Mutex<Option<Running>>,
    updates: watch::Sender<LiveSnapshot>,
    emote_catalog: watch::Sender<Arc<ReceivedEmoteCatalog>>,
}

impl LiveController {
    pub fn new(
        data_dir: impl AsRef<Path>,
        scheduler: SchedulerHandle,
        dobao_device: Option<DoubaoDevice>,
    ) -> Result<Self, LiveError> {
        Self::with_playback(Some(data_dir.as_ref()), Some(scheduler), dobao_device)
    }

    /// Receive and display events without constructing an audio device,
    /// decoder, speech provider or scheduler. Playback can be attached later
    /// when the user enables speech for this same room.
    pub fn new_receive_only(data_dir: impl AsRef<Path>) -> Result<Self, LiveError> {
        Self::with_playback(Some(data_dir.as_ref()), None, None)
    }

    /// Construct an inert, memory-only authenticated receive trial. No profile
    /// path or playback capability exists. No platform request is made here.
    pub fn new_private_receive_trial() -> Result<Self, LiveError> {
        Self::with_playback(None, None, None)
    }

    fn with_playback(
        data_dir: Option<&Path>,
        scheduler: Option<SchedulerHandle>,
        dobao_device: Option<DoubaoDevice>,
    ) -> Result<Self, LiveError> {
        let (updates, _) = watch::channel(LiveSnapshot::default());
        let (emote_catalog, _) = watch::channel(Arc::new(ReceivedEmoteCatalog::default()));
        let (playback_changes, _) = watch::channel(0);
        let tts_enabled = Arc::new(Mutex::new(scheduler.is_some()));
        Ok(Self {
            history: LiveHistory::default(),
            room: BiliRoomClient::new()?,
            scheduler: Arc::new(scheduler.map(OnceLock::from).unwrap_or_default()),
            tts_enabled,
            playback_changes,
            data_dir: data_dir.map(Path::to_path_buf),
            dobao_device,
            running: Mutex::new(None),
            updates,
            emote_catalog,
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<LiveSnapshot> {
        self.updates.subscribe()
    }

    /// Subscribe only to playback attached to this single-room controller.
    pub fn playback_state(&self) -> Option<watch::Receiver<crate::scheduler::QueueSnapshot>> {
        self.scheduler.get().map(SchedulerHandle::state)
    }

    pub fn with_history(mut self, history: LiveHistory) -> Self {
        self.history = history;
        self
    }

    pub fn snapshot(&self) -> LiveSnapshot {
        self.updates.borrow().clone()
    }

    /// Only verified current-account metadata may enter this in-memory catalog.
    /// Updating display metadata never requeues speech or changes old outcomes.
    pub fn set_received_emoticons(
        &self,
        account_id: u64,
        room_id: u64,
        packs: &[crate::chat_send::ChatEmoticonPack],
    ) {
        let catalog = Arc::new(ReceivedEmoteCatalog::from_packs(account_id, room_id, packs));
        self.emote_catalog.send_replace(catalog.clone());
        self.history
            .set_emote_catalog(catalog.clone(), self.updates.borrow().canonical_room_id());
        self.updates.send_modify(|state| {
            state.emote_lookup_error = None;
            for event in &mut state.recent_events {
                catalog.enrich(event);
            }
            for item in &mut state.recent_results {
                catalog.enrich(&mut item.event);
            }
        });
    }

    pub fn set_received_emoticon_error(&self, error: String) {
        self.updates
            .send_modify(|state| state.emote_lookup_error = Some(error.clone()));
    }

    pub fn audience_snapshot(&self) -> crate::audience::AudienceSnapshot {
        self.room.audience_snapshot()
    }

    pub async fn audience_feed(&self) -> Option<crate::audience::AudienceFeed> {
        self.room.audience_feed().await
    }

    pub async fn request_audience(&self, more: bool) -> Result<(), LiveError> {
        self.room.request_audience(more).await?;
        Ok(())
    }

    /// Serialize a short synchronous service-retirement check with live
    /// preparation and submission. The closure must not block or await.
    pub async fn with_speech_submissions_paused<F, R>(&self, check: F) -> R
    where
        F: FnOnce() -> R,
    {
        let _gate = self.tts_enabled.lock().await;
        check()
    }

    /// Start and attach the caller's playback queue to the current profile-backed
    /// worker. The receive transport, archive cursor and pipeline stay in place.
    pub async fn attach_session_playback(
        &self,
        scheduler: SchedulerHandle,
    ) -> Result<(), LiveError> {
        if self.data_dir.is_none() {
            return Err(LiveError::ReceiveTrialMode);
        }
        let running = self.running.lock().await;
        if !running
            .as_ref()
            .is_some_and(|slot| !slot.cancel.is_cancelled() && !slot.worker.is_finished())
        {
            return Err(LiveError::PlaybackUnavailable);
        }
        if self.scheduler.get().is_some() {
            return Err(LiveError::AlreadyRunning);
        }
        scheduler.start().await.map_err(|_| LiveError::Scheduler)?;
        self.scheduler
            .set(scheduler)
            .map_err(|_| LiveError::AlreadyRunning)?;
        Ok(())
    }

    /// Stop live speech immediately while continuing to receive messages.
    /// The same gate protects submissions so a pending preparation cannot
    /// enqueue after this method acknowledges. Audition jobs are unaffected.
    pub async fn set_tts_enabled(&self, enabled: bool) -> Result<(), LiveError> {
        if enabled && self.scheduler.get().is_none() {
            return Err(LiveError::PlaybackUnavailable);
        }
        let mut gate = self.tts_enabled.lock().await;
        if *gate != enabled {
            *gate = enabled;
            self.playback_changes
                .send_modify(|generation| *generation = generation.wrapping_add(1));
        }
        if !enabled {
            stop_live_jobs(self.scheduler.get()).await?;
        }
        Ok(())
    }

    /// The caller must explicitly start the shared scheduler before this call.
    /// A room connection cannot reopen a queue stopped by Stop All while its
    /// network start is still in flight. `None` uses only public room access
    /// and never initiates QR login.
    pub async fn start(&self, room_id: u64, session: Option<BiliSession>) -> Result<(), LiveError> {
        self.start_with_mode(room_id, LiveStart::Standard(session))
            .await
    }

    /// Start only after the caller has obtained consent and verified the room
    /// on this same session. No anonymous fallback, personal emote lookup,
    /// optional audience lookup, stored profile, or playback is enabled.
    pub async fn start_private_receive_trial(
        &self,
        room_id: u64,
        session: BiliSession,
    ) -> Result<(), LiveError> {
        self.start_with_mode(room_id, LiveStart::PrivateReceiveTrial(session))
            .await
    }

    async fn start_with_mode(&self, room_id: u64, start: LiveStart) -> Result<(), LiveError> {
        if matches!(&start, LiveStart::PrivateReceiveTrial(_)) != self.data_dir.is_none() {
            return Err(LiveError::ReceiveTrialMode);
        }
        let mut running = self.running.lock().await;
        self.check_can_start(&mut running, room_id).await?;
        let mut lookup_error = None;
        if let LiveStart::Standard(Some(session)) = &start {
            if !self
                .emote_catalog
                .borrow()
                .matches_context(session.user_id(), room_id)
            {
                // Never retain another account's catalog when this read fails.
                self.emote_catalog
                    .send_replace(Arc::new(ReceivedEmoteCatalog::default()));
                let prior = self.emote_catalog.subscribe();
                let result = tokio::time::timeout(Duration::from_secs(5), async {
                    crate::chat_send::ChatSendClient::new()?
                        .account_emoticons_for(session, room_id)
                        .await
                })
                .await;
                // A newer UI metadata read can finish while this read waits.
                if !prior.has_changed().unwrap_or(true) {
                    match result {
                        Ok(Ok(packs)) => {
                            self.set_received_emoticons(session.user_id(), room_id, &packs)
                        }
                        Ok(Err(error)) => lookup_error = Some(error.to_string()),
                        Err(_) => {
                            lookup_error = Some("表情图片资料读取超时，请刷新表情列表".into())
                        }
                    }
                }
            }
        } else {
            self.emote_catalog
                .send_replace(Arc::new(ReceivedEmoteCatalog::default()));
        }
        if self
            .scheduler
            .get()
            .is_some_and(|scheduler| !scheduler.state().borrow().accepting)
        {
            return Err(LiveError::Scheduler);
        }
        let (events_tx, events_rx) = mpsc::channel(LIVE_EVENT_CHANNEL_CAPACITY);
        *running = Some(self.spawn_worker(room_id, events_rx, true));
        self.updates
            .send_modify(|state| state.emote_lookup_error = lookup_error);
        let result = match start {
            LiveStart::Standard(session) => self.room.start(room_id, session, events_tx).await,
            LiveStart::PrivateReceiveTrial(session) => {
                self.room
                    .start_private_receive_trial(room_id, session, events_tx)
                    .await
            }
        };
        if let Err(error) = result {
            // Publish ownership before the room start can yield. If the
            // caller drops this future, stop/reap still owns the worker.
            let slot = running
                .as_mut()
                .expect("worker installed before room start");
            slot.cancel.cancel();
            let _ = stop_live_jobs(self.scheduler.get()).await;
            let _ = (&mut slot.worker).await;
            running.take();
            self.updates.send_replace(LiveSnapshot::default());
            if self.data_dir.is_some() {
                diagnostics::record(DiagnosticCode::RoomFailed, None);
            }
            return Err(error.into());
        }
        Ok(())
    }

    /// Cancel intake and silence jobs before waiting for socket shutdown.
    /// Repeated stops are harmless.
    pub async fn stop(&self) -> Result<(), LiveError> {
        let mut running = self.running.lock().await;
        let Some(slot) = running.as_mut() else {
            return Ok(());
        };
        slot.cancel.cancel();
        // A dispatch past its cancellation check holds the speech gate until
        // its submission is acknowledged; stop live jobs only after it.
        let scheduler_result = {
            let _gate = self.tts_enabled.lock().await;
            stop_live_jobs(self.scheduler.get()).await
        };
        self.room.stop().await;
        let _ = (&mut slot.worker).await;
        // A caller can abandon the stop future at any await above. Retain
        // the join handle in the slot until we actually observed completion.
        running.take();
        self.updates.send_modify(|state| {
            state.running = false;
            state.room_state = RoomState::Stopped;
        });
        if self.data_dir.is_some() {
            diagnostics::record(DiagnosticCode::RoomStopped, None);
        }
        scheduler_result
    }

    fn spawn_worker(
        &self,
        room_id: u64,
        events: mpsc::Receiver<LiveEvent>,
        room_driven: bool,
    ) -> Running {
        self.history.begin_room(room_id);
        self.updates.send_replace(LiveSnapshot {
            running: true,
            room_id: Some(room_id),
            room_state: RoomState::Connecting { room_id },
            ..LiveSnapshot::default()
        });
        let cancel = CancellationToken::new();
        let room_state = self.room.subscribe_state();
        let context = WorkerContext {
            history: self.history.clone(),
            scheduler: self.scheduler.clone(),
            tts_enabled: self.tts_enabled.clone(),
            playback_changes: self.playback_changes.subscribe(),
            data_dir: self.data_dir.clone().map(WorkerStorage::Profile),
            dobao_device: self.dobao_device.clone(),
            updates: self.updates.clone(),
            cancel: cancel.clone(),
            room_driven,
            emote_catalog: self.emote_catalog.subscribe(),
        };
        let worker = if self.data_dir.is_none() {
            tokio::spawn(run_events_with_archive_limit(
                events,
                room_state,
                context,
                Some(PRIVATE_RECEIVE_TRIAL_MAX_EVENTS),
            ))
        } else {
            tokio::spawn(run_events(events, room_state, context))
        };
        Running { cancel, worker }
    }

    async fn reap_finished(&self, running: &mut Option<Running>) {
        if let Some(slot) = running.as_mut()
            && slot.worker.is_finished()
        {
            let _ = stop_live_jobs(self.scheduler.get()).await;
            self.room.stop().await;
            let _ = (&mut slot.worker).await;
            running.take();
        }
    }

    /// Shared start preconditions; the caller holds the `running` lock.
    async fn check_can_start(
        &self,
        running: &mut Option<Running>,
        room_id: u64,
    ) -> Result<(), LiveError> {
        self.reap_finished(running).await;
        if running.is_some() {
            return Err(LiveError::AlreadyRunning);
        }
        if room_id == 0 {
            return Err(BiliError::InvalidRoom.into());
        }
        if self
            .scheduler
            .get()
            .is_some_and(|scheduler| !scheduler.state().borrow().accepting)
        {
            return Err(LiveError::Scheduler);
        }
        Ok(())
    }

    #[cfg(feature = "qa-fixtures")]
    pub async fn start_fixture(
        &self,
        room_id: u64,
        dials: mpsc::UnboundedSender<crate::bilibili::FixtureDial>,
    ) -> Result<(), LiveError> {
        let mut running = self.running.lock().await;
        self.check_can_start(&mut running, room_id).await?;
        let (sender, events) = mpsc::channel(LIVE_EVENT_CHANNEL_CAPACITY);
        self.room.start_fixture(room_id, sender, dials).await?;
        *running = Some(self.spawn_worker(room_id, events, true));
        Ok(())
    }

    /// Inject events into an isolated test session without opening a room transport.
    #[cfg(any(test, feature = "qa-fixtures"))]
    #[doc(hidden)]
    pub async fn start_offline(&self, room_id: u64) -> Result<mpsc::Sender<LiveEvent>, LiveError> {
        let mut running = self.running.lock().await;
        self.check_can_start(&mut running, room_id).await?;
        let (sender, events) = mpsc::channel(LIVE_EVENT_CHANNEL_CAPACITY);
        *running = Some(self.spawn_worker(room_id, events, false));
        Ok(sender)
    }
}

impl Drop for LiveController {
    fn drop(&mut self) {
        if let Ok(mut running) = self.running.try_lock()
            && let Some(slot) = running.take()
        {
            slot.cancel.cancel();
            slot.worker.abort();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                let scheduler = self.scheduler.clone();
                runtime.spawn(async move {
                    let _ = stop_live_jobs(scheduler.get()).await;
                });
            }
        }
    }
}

async fn stop_live_jobs(scheduler: Option<&SchedulerHandle>) -> Result<(), LiveError> {
    if let Some(scheduler) = scheduler {
        scheduler
            .stop_origin(JobOrigin::Live)
            .await
            .map_err(|_| LiveError::Scheduler)?;
    }
    Ok(())
}

enum PreparedEvent {
    Filtered,
    NoVoice,
    Ready(Box<RulePreview>, Arc<PreparedPlayback>),
}

enum SnapshotPrepareError {
    Storage,
    Rules,
    Prepare,
    NeedsDoubaoDevice { fallback_only: bool },
}

impl From<StorageError> for SnapshotPrepareError {
    fn from(_: StorageError) -> Self {
        Self::Storage
    }
}

impl From<SnapshotPrepareError> for LiveFailure {
    fn from(value: SnapshotPrepareError) -> Self {
        match value {
            SnapshotPrepareError::Storage => Self::Storage,
            SnapshotPrepareError::Rules => Self::Rules,
            SnapshotPrepareError::Prepare | SnapshotPrepareError::NeedsDoubaoDevice { .. } => {
                Self::Prepare
            }
        }
    }
}

fn prepare_event(
    data_dir: &Path,
    event: LiveEvent,
    dobao_device: Option<&DoubaoDevice>,
) -> Result<PreparedEvent, LiveFailure> {
    let mut store = DataStore::open(data_dir)?;
    let mut generated_device = None;
    let mut optional_device_unavailable = false;
    loop {
        let device = dobao_device.or(generated_device.as_ref());
        let result = store.with_read_snapshot(|store| {
            let rules = store.load_rules()?;
            let presets = store.presets()?;
            let bindings = store.bindings()?;
            let preview = rules
                .preview(&event, &presets, &bindings)
                .map_err(|_| SnapshotPrepareError::Rules)?;
            if preview.filtered_reason.is_some() {
                return Ok(PreparedEvent::Filtered);
            }
            if !preview.has_playable_audio() || (preview.needs_tts() && preview.voice.is_none()) {
                return Ok(PreparedEvent::NoVoice);
            }
            if device.is_none() && !optional_device_unavailable && preview.needs_tts() {
                if preview
                    .voice
                    .as_ref()
                    .is_some_and(|voice| voice.provider == Provider::Doubao)
                {
                    return Err(SnapshotPrepareError::NeedsDoubaoDevice {
                        fallback_only: preview.voice_from_binding,
                    });
                }
                if preview.voice_from_binding
                    && preview
                        .default_voice
                        .as_ref()
                        .is_some_and(|voice| voice.provider == Provider::Doubao)
                {
                    return Err(SnapshotPrepareError::NeedsDoubaoDevice {
                        fallback_only: true,
                    });
                }
            }
            let prepared = PreparedPlayback::from_store(store, &preview, device)
                .map_err(|_| SnapshotPrepareError::Prepare)?;
            Ok(PreparedEvent::Ready(Box::new(preview), prepared))
        });
        match result {
            Ok(prepared) => return Ok(prepared),
            Err(SnapshotPrepareError::NeedsDoubaoDevice { fallback_only }) => {
                // The read transaction has rolled back. Persist the stable
                // identity only for an event whose selected voice or primary
                // fallback needs Doubao, then re-plan against a fresh snapshot.
                match store.load_or_create_dobao_device() {
                    Ok(device) => generated_device = Some(device),
                    Err(_) if fallback_only => optional_device_unavailable = true,
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
}

async fn run_events(
    events: mpsc::Receiver<LiveEvent>,
    room_state: watch::Receiver<RoomState>,
    context: WorkerContext,
) {
    run_events_with_archive_limit(events, room_state, context, None).await;
}

async fn run_events_with_archive_limit(
    mut events: mpsc::Receiver<LiveEvent>,
    mut room_state: watch::Receiver<RoomState>,
    context: WorkerContext,
    archive_limit: Option<u64>,
) {
    let WorkerContext {
        history,
        scheduler,
        tts_enabled,
        mut playback_changes,
        emote_catalog,
        data_dir,
        dobao_device,
        updates,
        cancel,
        room_driven,
    } = context;
    let mut pipeline = EventPipeline::new(GiftMergeSettings::default())
        .expect("default gift merge settings are valid");
    let mut ingress_rules = None;
    // Use the same monotonic clock for event deadlines and the timer that drains them.
    let event_time = || tokio::time::Instant::now().into_std();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut ticks = 0u8;
    let mut room_ended = false;
    let mut archive_remaining =
        archive_limit.map(|limit| limit.saturating_sub(history.stats().messages));
    let mut playback_generation = *playback_changes.borrow_and_update();
    'session: loop {
        if archive_remaining == Some(0) {
            // Stop the linked transport before publishing the sealed archive.
            events.close();
            break;
        }
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            changed = playback_changes.changed() => {
                if changed.is_err() { break; }
                reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation);
            },
            changed = room_state.changed() => {
                if changed.is_ok() {
                    let state = room_state.borrow_and_update().clone();
                    // An in-process fixture without a profile must not append
                    // simulated failures to the global production log.
                    if data_dir.is_some() {
                        let code = match &state {
                            RoomState::Stopped => DiagnosticCode::RoomStopped,
                            RoomState::SessionExpired { .. } | RoomState::RoomNotFound { .. } => {
                                DiagnosticCode::RoomFailed
                            }
                            RoomState::Connecting { .. } => DiagnosticCode::RoomConnecting,
                            RoomState::Connected { .. } => DiagnosticCode::RoomConnected,
                            RoomState::Reconnecting { .. } => DiagnosticCode::RoomReconnecting,
                        };
                        let number = match &state {
                            RoomState::Reconnecting { attempt, .. } => Some(u64::from(*attempt)),
                            _ => None,
                        };
                        if matches!(&state, RoomState::Reconnecting { .. }) {
                            diagnostics::record(DiagnosticCode::RoomFailed, number);
                        }
                        diagnostics::record(code, number);
                    }
                    let terminal = matches!(
                        &state,
                        RoomState::Stopped
                            | RoomState::SessionExpired { .. }
                            | RoomState::RoomNotFound { .. }
                    );
                    updates.send_modify(|snapshot| {
                        if let RoomState::Connected { room_id, .. } = &state { snapshot.resolved_room_id = Some(*room_id); }
                        snapshot.room_state = state;
                    });
                    if room_driven && terminal {
                        room_ended = true;
                        break 'session;
                    }
                } else {
                    room_ended = room_driven;
                    break 'session;
                }
            },
            _ = tick.tick(), if pipeline.pending_gifts() > 0 => {
                if reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation) {
                    continue;
                }
                // Every arriving event reads current ingress settings. With
                // no pending gifts, the timer has nothing to flush or re-plan;
                // avoid opening SQLite every second while the room is quiet.
                if pipeline.pending_gifts() == 0 {
                    continue;
                }
                let Some(data_dir) = data_dir.as_ref() else { continue; };
                let event_generation = playback_generation;
                if !*tts_enabled.lock().await {
                    continue;
                }
                ticks = (ticks + 1) % 4;
                if ticks == 1 {
                    let refresh = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => break 'session,
                        result = load_merge_settings(data_dir) => result,
                    };
                    if reconcile_playback_generation(
                        &mut pipeline, &mut playback_changes, &mut playback_generation) {
                        continue;
                    }
                    match refresh.and_then(|merge| pipeline.set_merge_settings(merge)
                        .map_err(|_| LiveFailure::Storage)) {
                        Ok(flushed) => {
                            for event in flushed {
                                if !dispatch_event(event, data_dir, dobao_device.as_ref(),
                                    SpeechGate { scheduler: scheduler.get(), enabled: &tts_enabled,
                                        generation: &playback_changes },
                                    event_generation, &updates, &cancel).await { break 'session; }
                            }
                        },
                        Err(failure) => record_failure(&updates, failure, true),
                    }
                }
                if reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation) {
                    continue;
                }
                for event in pipeline.drain_due(event_time()) {
                    if !dispatch_event(event, data_dir, dobao_device.as_ref(),
                        SpeechGate { scheduler: scheduler.get(), enabled: &tts_enabled,
                            generation: &playback_changes },
                        event_generation, &updates, &cancel).await { break 'session; }
                }
            },
            event = events.recv() => {
                // A room task can end with or without packets buffered in the
                // bounded channel. They must not turn into new paid jobs.
                if room_driven && (event.is_none() || events.is_closed()) {
                    room_ended = true;
                    break 'session;
                }
                let Some(mut event) = event else { break; };
                if event_payload_bytes(&event) > MAX_LIVE_EVENT_BYTES {
                    updates.send_modify(|snapshot| {
                        snapshot.received = snapshot.received.saturating_add(1);
                    });
                    record_failure(&updates, LiveFailure::Rules, data_dir.is_some());
                    continue;
                }
                let requested = updates.borrow().room_id.unwrap_or_default();
                if let RoomState::Connected { room_id } = *room_state.borrow() {
                    emote_catalog.borrow().enrich_in_connected_room(&mut event, requested, room_id);
                } else {
                    emote_catalog.borrow().enrich(&mut event);
                }
                history.push(event.clone());
                if let Some(remaining) = &mut archive_remaining {
                    *remaining -= 1;
                }
                updates.send_modify(|snapshot| {
                    snapshot.received = snapshot.received.saturating_add(1);
                    push_bounded(&mut snapshot.recent_events, event.clone());
                });
                if reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation) {
                    pipeline.remember_event_id(&event, event_time());
                    record_processed(&updates, event, LiveEventOutcome::DisplayOnly);
                    continue;
                }
                let event_generation = playback_generation;
                let data_dir = match data_dir.as_ref() {
                    Some(data_dir) if *tts_enabled.lock().await => data_dir,
                    _ => {
                        pipeline.remember_event_id(&event, event_time());
                        record_processed(&updates, event, LiveEventOutcome::DisplayOnly);
                        continue;
                    }
                };
                let ingress = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => break 'session,
                    result = load_ingress_configuration(data_dir, &mut ingress_rules, event.kind == EventKind::Gift) => result,
                };
                if reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation) {
                    pipeline.remember_event_id(&event, event_time());
                    record_processed(&updates, event, LiveEventOutcome::DisplayOnly);
                    continue;
                }
                let (merge, gift_rules) = match ingress {
                    Ok(config) => config,
                    Err(failure) => {
                        record_processed(&updates, event, LiveEventOutcome::Failed(failure));
                        continue;
                    }
                };
                let flushed = match pipeline.set_merge_settings(merge) {
                    Ok(flushed) => flushed,
                    Err(_) => {
                        record_processed(&updates, event,
                            LiveEventOutcome::Failed(LiveFailure::Storage));
                        continue;
                    }
                };
                for ready in flushed {
                    if !dispatch_event(ready, data_dir, dobao_device.as_ref(),
                        SpeechGate { scheduler: scheduler.get(), enabled: &tts_enabled,
                            generation: &playback_changes },
                        event_generation, &updates, &cancel).await { break 'session; }
                }
                if reconcile_playback_generation(
                    &mut pipeline, &mut playback_changes, &mut playback_generation) {
                    pipeline.remember_event_id(&event, event_time());
                    record_processed(&updates, event, LiveEventOutcome::DisplayOnly);
                    continue;
                }
                // Legacy behavior filters each raw gift before grouping. A
                // series of individually cheap gifts cannot cross the price
                // threshold merely because it was merged.
                if gift_rules.as_ref().is_some_and(|rules| rules.filter_reason(&event).is_some()) {
                    record_processed(&updates, event, LiveEventOutcome::Filtered);
                    continue;
                }
                for ready in pipeline.ingest(event, event_time()) {
                    if !dispatch_event(ready, data_dir, dobao_device.as_ref(),
                        SpeechGate { scheduler: scheduler.get(), enabled: &tts_enabled,
                            generation: &playback_changes },
                        event_generation, &updates, &cancel).await { break 'session; }
                }
            },
        }
    }
    pipeline.clear();
    // The transport writes its terminal watch level before dropping the last
    // event sender. A biased select can still poll the watch early, then see
    // closed ingress in the same poll. Recover the level on room-driven exits
    // only, not after an explicit cancellation or a sealed archive.
    let late_terminal = room_ended
        .then(|| room_state.borrow().clone())
        .filter(|state| {
            matches!(
                state,
                RoomState::SessionExpired { .. } | RoomState::RoomNotFound { .. }
            )
        });
    if room_ended {
        let _ = stop_live_jobs(scheduler.get()).await;
    }
    updates.send_modify(|state| {
        state.running = false;
        if !room_ended || cancel.is_cancelled() {
            // An explicit stop or archive cap wins even over a terminal state
            // already published by the room watch before cleanup completed.
            state.room_state = RoomState::Stopped;
        } else if let Some(terminal) = late_terminal {
            state.room_state = terminal;
        } else if !matches!(
            &state.room_state,
            RoomState::SessionExpired { .. } | RoomState::RoomNotFound { .. }
        ) {
            // Preserve a terminal cause that the watch branch already saw.
            state.room_state = RoomState::Stopped;
        }
    });
}

fn reconcile_playback_generation(
    pipeline: &mut EventPipeline,
    playback_changes: &mut watch::Receiver<u64>,
    known_generation: &mut u64,
) -> bool {
    let current = *playback_changes.borrow_and_update();
    if current == *known_generation {
        return false;
    }
    // The watch channel coalesces a rapid off/on pair into one notification.
    // Clear gifts as soon as that new generation is observed, even if this
    // worker was already waiting for a settings read to finish.
    pipeline.discard_pending_gifts();
    *known_generation = current;
    true
}

async fn load_merge_settings(data_dir: &WorkerStorage) -> Result<GiftMergeSettings, LiveFailure> {
    let directory = data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let store = DataStore::open(directory.path()).map_err(|_| LiveFailure::Storage)?;
        store
            .load_live_settings()
            .map(|settings| settings.gift_merge)
            .map_err(|_| LiveFailure::Storage)
    })
    .await
    .map_err(|_| LiveFailure::Worker)?
}

struct CachedIngressRules {
    json: Option<Box<str>>,
    parsed: Arc<RuleSet>,
}

type IngressConfiguration = (GiftMergeSettings, Option<Arc<RuleSet>>);

fn read_ingress_configuration(
    store: &DataStore,
    cached: &mut Option<CachedIngressRules>,
    is_gift: bool,
) -> Result<IngressConfiguration, LiveFailure> {
    let (merge, changed) = store.with_read_snapshot::<_, StorageError>(|store| {
        let merge = store.load_live_settings()?.gift_merge;
        let prior_key = cached.as_ref().map(|rules| rules.json.as_deref());
        let changed = store.load_changed_rules(prior_key, |json, rules| {
            let key = json
                .is_none_or(|raw| raw.len() <= MAX_CACHED_INGRESS_RULES_BYTES)
                .then(|| json.map(Box::from));
            (key, rules)
        })?;
        Ok((merge, changed))
    })?;
    // Do not publish to the worker's reusable state until the whole read
    // snapshot succeeded. A malformed edit must fail here, before deduping
    // the event or flushing a previous group with new merge settings.
    if let Some((key, rules)) = changed {
        if let Some(json) = key {
            *cached = Some(CachedIngressRules {
                json,
                parsed: Arc::new(rules),
            });
        } else {
            *cached = None;
            return Ok((merge, is_gift.then(|| Arc::new(rules))));
        }
    }
    let gift_rules = if is_gift {
        cached.as_ref().map(|rules| Arc::clone(&rules.parsed))
    } else {
        None
    };
    Ok((merge, gift_rules))
}

async fn load_ingress_configuration(
    data_dir: &WorkerStorage,
    cache: &mut Option<CachedIngressRules>,
    is_gift: bool,
) -> Result<IngressConfiguration, LiveFailure> {
    let directory = data_dir.clone();
    // Only the single live worker owns this cache, and its reader is serial.
    // On cancellation the worker exits and the in-flight operation owns the
    // cached non-secret rule content until SQLite returns, as with the path.
    let mut working = cache.take();
    let (working, result) = tokio::task::spawn_blocking(move || {
        let result = DataStore::open(directory.path())
            .map_err(LiveFailure::from)
            .and_then(|store| read_ingress_configuration(&store, &mut working, is_gift));
        (working, result)
    })
    .await
    .map_err(|_| LiveFailure::Worker)?;
    *cache = working;
    result
}

struct SpeechGate<'a> {
    scheduler: Option<&'a SchedulerHandle>,
    enabled: &'a Mutex<bool>,
    generation: &'a watch::Receiver<u64>,
}

async fn dispatch_event(
    event: LiveEvent,
    data_dir: &WorkerStorage,
    dobao_device: Option<&DoubaoDevice>,
    speech: SpeechGate<'_>,
    expected_generation: u64,
    updates: &watch::Sender<LiveSnapshot>,
    cancel: &CancellationToken,
) -> bool {
    // Keep preparation and submission in one gate. A UI disable waits for an
    // in-flight submission, cancels it, then acknowledges with no live jobs.
    let gate = speech.enabled.lock().await;
    if !*gate || speech.scheduler.is_none() || *speech.generation.borrow() != expected_generation {
        record_processed(updates, event, LiveEventOutcome::DisplayOnly);
        return true;
    }
    let scheduler = speech.scheduler.expect("enabled playback has a scheduler");
    let directory = data_dir.clone();
    let preparation_event = event.clone();
    let device = dobao_device.cloned();
    let preparation = tokio::task::spawn_blocking(move || {
        prepare_event(directory.path(), preparation_event, device.as_ref())
    });
    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => return false,
        result = preparation => result,
    };
    if cancel.is_cancelled() {
        return false;
    }
    let result = match outcome {
        Ok(Ok(PreparedEvent::Filtered)) => LiveEventOutcome::Filtered,
        Ok(Ok(PreparedEvent::NoVoice)) => LiveEventOutcome::NoVoice,
        Ok(Ok(PreparedEvent::Ready(preview, prepared))) => {
            let submission = tokio::select! {
                biased;
                _ = cancel.cancelled() => return false,
                result = scheduler.submit_prepared(*preview, JobOrigin::Live, prepared) => result,
            };
            match submission {
                Ok(job_id) => LiveEventOutcome::Enqueued { job_id },
                Err(SubmitError::Full) => LiveEventOutcome::Failed(LiveFailure::QueueFull),
                Err(SubmitError::Stopped) => LiveEventOutcome::Failed(LiveFailure::QueueStopped),
                Err(SubmitError::Filtered) => LiveEventOutcome::Filtered,
                Err(SubmitError::NoVoice) => LiveEventOutcome::NoVoice,
            }
        }
        Ok(Err(failure)) => LiveEventOutcome::Failed(failure),
        Err(_) => LiveEventOutcome::Failed(LiveFailure::Worker),
    };
    record_processed(updates, event, result);
    true
}

fn record_processed(
    updates: &watch::Sender<LiveSnapshot>,
    event: LiveEvent,
    outcome: LiveEventOutcome,
) {
    let failure = match outcome {
        LiveEventOutcome::Failed(failure) => Some(failure),
        _ => None,
    };
    updates.send_modify(|state| {
        match outcome {
            LiveEventOutcome::DisplayOnly => {}
            LiveEventOutcome::Filtered => state.filtered = state.filtered.saturating_add(1),
            LiveEventOutcome::NoVoice => state.no_voice = state.no_voice.saturating_add(1),
            LiveEventOutcome::Enqueued { .. } => state.enqueued = state.enqueued.saturating_add(1),
            LiveEventOutcome::Failed(failure) => {
                state.errors = state.errors.saturating_add(1);
                state.last_failure = Some(failure);
            }
        }
        push_processed_bounded(
            &mut state.recent_results,
            ProcessedLiveEvent { event, outcome },
        )
    });
    if let Some(failure) = failure {
        log_failure(failure, updates.borrow().errors);
    }
}

fn push_bounded<T>(items: &mut Vec<T>, item: T) {
    if items.len() == LIVE_RECENT_EVENT_LIMIT {
        items.remove(0);
    }
    items.push(item);
}

fn push_processed_bounded(items: &mut Vec<ProcessedLiveEvent>, item: ProcessedLiveEvent) {
    let is_entry = item.event.kind == EventKind::Entry;
    let mut oldest = None;
    let mut count = 0;
    for (index, existing) in items.iter().enumerate() {
        if (existing.event.kind == EventKind::Entry) == is_entry {
            oldest.get_or_insert(index);
            count += 1;
        }
    }
    if count >= LIVE_RECENT_EVENT_LIMIT
        && let Some(index) = oldest
    {
        items.remove(index);
    }
    items.push(item);
}

pub(crate) fn event_payload_bytes(event: &LiveEvent) -> usize {
    event
        .user_name
        .len()
        .saturating_add(event.avatar_url.as_ref().map_or(0, String::len))
        .saturating_add(event.message.len())
        .saturating_add(
            event
                .emotes
                .iter()
                .map(|emote| emote.text.len().saturating_add(emote.url.len()))
                .sum::<usize>(),
        )
        .saturating_add(event.gift_name.len())
        .saturating_add(event.guard_name.len())
        .saturating_add(event.coin_type.as_ref().map_or(0, String::len))
        .saturating_add(event.platform_event_id.as_ref().map_or(0, String::len))
}

fn record_failure(
    updates: &watch::Sender<LiveSnapshot>,
    failure: LiveFailure,
    write_diagnostics: bool,
) {
    updates.send_modify(|state| {
        state.errors = state.errors.saturating_add(1);
        state.last_failure = Some(failure);
    });
    if write_diagnostics {
        log_failure(failure, updates.borrow().errors);
    }
}

fn log_failure(failure: LiveFailure, error_count: u64) {
    let code = match failure {
        LiveFailure::QueueFull | LiveFailure::QueueStopped => DiagnosticCode::EventDropped,
        LiveFailure::Storage | LiveFailure::Rules | LiveFailure::Prepare | LiveFailure::Worker => {
            DiagnosticCode::PlanFailed
        }
    };
    diagnostics::record(code, Some(error_count));
}

#[cfg(test)]
mod tests {
    use std::time::Instant;
    use std::{sync::Arc, time::Duration};

    use async_trait::async_trait;
    use tokio::{sync::mpsc, time::timeout};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::{
        model::{GiftMergeSettings, LiveSettings, Provider, VoiceBinding, VoicePreset},
        rules::{EventTemplates, RuleSet},
        scheduler::{self, JobExecutor, JobOutcome, SpeechJob},
        storage::{ConnectionSettings, ServiceConnection},
    };

    struct CaptureExecutor {
        jobs: mpsc::Sender<SpeechJob>,
        wait_for_cancel: bool,
    }

    #[async_trait]
    impl JobExecutor for CaptureExecutor {
        async fn execute(
            &self,
            job: SpeechJob,
            cancel: CancellationToken,
        ) -> Result<JobOutcome, String> {
            self.jobs
                .send(job)
                .await
                .map_err(|_| "test receiver closed".to_owned())?;
            if self.wait_for_cancel {
                cancel.cancelled().await;
            }
            Ok(JobOutcome::default())
        }
    }

    fn configure_store(path: &Path) -> DataStore {
        let mut store = DataStore::open(path).unwrap();
        store
            .save_connection(&ServiceConnection {
                id: "local".into(),
                name: "local dots".into(),
                settings: ConnectionSettings::Dots {
                    endpoint: "http://127.0.0.1:9".into(),
                    timeout_secs: 5,
                },
                has_credential: false,
            })
            .unwrap();
        for id in ["default", "bound"] {
            store
                .save_preset(&VoicePreset {
                    id: id.into(),
                    name: id.into(),
                    connection_id: "local".into(),
                    provider: Provider::Dots,
                    voice_id: format!("{id}.wav"),
                    speed: 1.0,
                    volume: 1.0,
                    sovits: None,
                })
                .unwrap();
        }
        let mut rules = RuleSet {
            default_preset_id: Some("default".into()),
            templates: EventTemplates {
                danmaku: "old:{message}".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        // Entry speech is off by default; these fixtures exercise it.
        rules.events.entry_on = true;
        store.save_rules(&rules).unwrap();
        store
            .save_binding(
                "uid-7",
                &VoiceBinding {
                    platform: "bilibili".into(),
                    user_id: Some(7),
                    user_name: None,
                    legacy_user_name: None,
                    preset_id: "bound".into(),
                    enabled: true,
                },
            )
            .unwrap();
        store
    }

    #[test]
    fn unrelated_live_voice_ignores_unreadable_dobao_identity() {
        let temp = tempfile::tempdir().unwrap();
        drop(configure_store(temp.path()));
        let db = rusqlite::Connection::open(temp.path().join("danmakuvoice.sqlite3")).unwrap();
        db.execute(
            "INSERT INTO protected_secrets(key,protected_value) VALUES('dobao_device',?1)",
            rusqlite::params![vec![1_u8, 2, 3]],
        )
        .unwrap();
        drop(db);

        let event = LiveEvent::danmaku(42, Some(7), "Alice", "hello");
        assert!(matches!(
            prepare_event(temp.path(), event, None).unwrap(),
            PreparedEvent::Ready(..)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn dobao_identity_is_created_only_when_live_plan_selects_dobao() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = DataStore::open(temp.path()).unwrap();
        store
            .save_connection(&ServiceConnection {
                id: "doubao".into(),
                name: "Doubao".into(),
                settings: ConnectionSettings::Doubao { timeout_secs: 30 },
                has_credential: false,
            })
            .unwrap();
        store
            .set_connection_credential("doubao", b"sessionid=test-secret; csrf_token=test")
            .unwrap();
        store
            .save_preset(&VoicePreset {
                id: "doubao-default".into(),
                name: "Doubao".into(),
                connection_id: "doubao".into(),
                provider: Provider::Doubao,
                voice_id: "voice".into(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            })
            .unwrap();
        let rules = RuleSet {
            default_preset_id: Some("doubao-default".into()),
            ..RuleSet::default()
        };
        store.save_rules(&rules).unwrap();
        drop(store);

        let event = LiveEvent::danmaku(42, Some(7), "Alice", "hello");
        assert!(matches!(
            prepare_event(temp.path(), event, None).unwrap(),
            PreparedEvent::Ready(..)
        ));
        let mut reopened = DataStore::open(temp.path()).unwrap();
        let first = reopened.load_or_create_dobao_device().unwrap();
        assert_eq!(reopened.load_or_create_dobao_device().unwrap(), first);
    }

    async fn wait_for_enqueued(controller: &LiveController, count: u64) {
        let mut status = controller.subscribe();
        timeout(Duration::from_secs(3), async {
            loop {
                if status.borrow().enqueued >= count {
                    break;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    fn gift(id: &str, price_yuan: f64) -> LiveEvent {
        let mut event = LiveEvent::danmaku(42, Some(7), "Alice", "");
        event.kind = EventKind::Gift;
        event.gift_name = "rose".into();
        event.quantity = 1;
        event.price_yuan = price_yuan;
        event.platform_event_id = Some(id.into());
        event
    }

    fn entry(user_id: u64, user_name: &str, event_id: &str) -> LiveEvent {
        let mut event = LiveEvent::danmaku(42, Some(user_id), user_name, "");
        event.kind = EventKind::Entry;
        event.platform_event_id = Some(event_id.into());
        event
    }

    fn numbered_event(sequence: usize, kind: EventKind) -> LiveEvent {
        let mut event = LiveEvent::danmaku(42, Some(7), "Alice", &sequence.to_string());
        event.kind = kind;
        event.observed_at_ms = sequence as u64;
        event
    }

    #[test]
    fn processed_retention_entry_flood_preserves_all_recent_non_entry_events() {
        let (updates, _) = watch::channel(LiveSnapshot::default());
        for sequence in 0..LIVE_RECENT_EVENT_LIMIT {
            record_processed(
                &updates,
                numbered_event(sequence, EventKind::Danmaku),
                LiveEventOutcome::DisplayOnly,
            );
        }
        for sequence in LIVE_RECENT_EVENT_LIMIT..11 * LIVE_RECENT_EVENT_LIMIT {
            record_processed(
                &updates,
                numbered_event(sequence, EventKind::Entry),
                LiveEventOutcome::DisplayOnly,
            );
        }
        let snapshot = updates.borrow();
        let results = &snapshot.recent_results;
        assert_eq!(results.len(), 2 * LIVE_RECENT_EVENT_LIMIT);
        assert_eq!(
            results
                .iter()
                .map(|result| result.event.observed_at_ms)
                .collect::<Vec<_>>(),
            (0..LIVE_RECENT_EVENT_LIMIT)
                .chain(10 * LIVE_RECENT_EVENT_LIMIT..11 * LIVE_RECENT_EVENT_LIMIT)
                .map(|sequence| sequence as u64)
                .collect::<Vec<_>>()
        );
        assert!(
            results[..LIVE_RECENT_EVENT_LIMIT]
                .iter()
                .all(|result| result.event.kind == EventKind::Danmaku)
        );
        assert!(
            results[LIVE_RECENT_EVENT_LIMIT..]
                .iter()
                .all(|result| result.event.kind == EventKind::Entry)
        );
    }

    #[test]
    fn processed_retention_interleaved_classes_keep_both_limits_and_global_order() {
        let (updates, _) = watch::channel(LiveSnapshot::default());
        for sequence in 0..6 * LIVE_RECENT_EVENT_LIMIT {
            let kind = match sequence % 8 {
                1 => EventKind::Danmaku,
                3 => EventKind::Gift,
                5 => EventKind::SuperChat,
                7 => EventKind::Guard,
                _ => EventKind::Entry,
            };
            record_processed(
                &updates,
                numbered_event(sequence, kind),
                LiveEventOutcome::DisplayOnly,
            );
        }
        let snapshot = updates.borrow();
        let results = &snapshot.recent_results;
        assert_eq!(results.len(), 2 * LIVE_RECENT_EVENT_LIMIT);
        assert_eq!(
            results
                .iter()
                .filter(|result| result.event.kind == EventKind::Entry)
                .count(),
            LIVE_RECENT_EVENT_LIMIT
        );
        assert_eq!(
            results
                .iter()
                .map(|result| result.event.observed_at_ms)
                .collect::<Vec<_>>(),
            (4 * LIVE_RECENT_EVENT_LIMIT..6 * LIVE_RECENT_EVENT_LIMIT)
                .map(|sequence| sequence as u64)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn processed_retention_without_entries_keeps_original_hundred_result_limit() {
        let (updates, _) = watch::channel(LiveSnapshot::default());
        for sequence in 0..3 * LIVE_RECENT_EVENT_LIMIT {
            record_processed(
                &updates,
                numbered_event(sequence, EventKind::Danmaku),
                LiveEventOutcome::DisplayOnly,
            );
        }
        let snapshot = updates.borrow();
        assert_eq!(snapshot.recent_results.len(), LIVE_RECENT_EVENT_LIMIT);
        assert_eq!(
            snapshot
                .recent_results
                .iter()
                .map(|result| result.event.observed_at_ms)
                .collect::<Vec<_>>(),
            (2 * LIVE_RECENT_EVENT_LIMIT..3 * LIVE_RECENT_EVENT_LIMIT)
                .map(|sequence| sequence as u64)
                .collect::<Vec<_>>()
        );
    }

    async fn wait_for_processed(controller: &LiveController, count: usize) {
        let mut status = controller.subscribe();
        timeout(Duration::from_secs(3), async {
            loop {
                if status.borrow().recent_results.len() >= count {
                    break;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn ordinary_entry_uses_welcome_template_and_existing_voice_selection() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        store
            .save_live_settings(&LiveSettings {
                room_id: Some(42),
                gift_merge: GiftMergeSettings {
                    enabled: true,
                    initial_seconds: 30.0,
                    increment_seconds: 0.0,
                    maximum_seconds: 30.0,
                },
            })
            .unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();

        for (uid, name, id, voice, bound) in [
            (7, "Alice", "entry-bound", "bound", true),
            (8, "Bob", "entry-default", "default", false),
        ] {
            events.send(entry(uid, name, id)).await.unwrap();
            let job = timeout(Duration::from_secs(3), jobs_rx.recv())
                .await
                .unwrap_or_else(|_| panic!("entry did not enqueue: {:?}", controller.snapshot()))
                .unwrap();
            assert_eq!(job.origin, JobOrigin::Live);
            assert_eq!(job.preview.event.kind, EventKind::Entry);
            assert_eq!(job.preview.final_text, format!("{name}进入了直播间"));
            assert_eq!(job.preview.voice.as_ref().unwrap().id, voice);
            assert_eq!(job.preview.voice_from_binding, bound);
            assert_eq!(job.preview.event.price_yuan, 0.0);
            assert!(job.preview.event.guard_name.is_empty());
            assert!(job.prepared.is_some());
        }
        wait_for_enqueued(&controller, 2).await;
        let snapshot = controller.snapshot();
        assert_eq!(
            (snapshot.received, snapshot.enqueued, snapshot.errors),
            (2, 2, 0)
        );
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn entry_switch_and_template_reload_independently_of_danmaku() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.events.entry_on = false;
        store.save_rules(&rules).unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();

        events
            .send(entry(7, "Alice", "entry-disabled"))
            .await
            .unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "still speaking"))
            .await
            .unwrap();
        let danmaku = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(danmaku.preview.event.kind, EventKind::Danmaku);
        assert_eq!(danmaku.preview.final_text, "old:still speaking");
        wait_for_processed(&controller, 2).await;
        assert_eq!(
            controller.snapshot().recent_results[0].outcome,
            LiveEventOutcome::Filtered
        );
        assert_eq!(controller.snapshot().enqueued, 1);

        rules.events.entry_on = true;
        rules.templates.entry = "欢迎回来，{user_name}".into();
        store.save_rules(&rules).unwrap();
        events.send(entry(8, "Bob", "entry-enabled")).await.unwrap();
        let welcome = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(welcome.preview.event.kind, EventKind::Entry);
        assert_eq!(welcome.preview.final_text, "欢迎回来，Bob");
        wait_for_enqueued(&controller, 2).await;
        assert_eq!(controller.snapshot().errors, 0);
        assert!(jobs_rx.try_recv().is_err());
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn entry_pause_resume_and_stop_discard_old_speech_without_replaying_entries() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: true,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler.clone(), None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        events
            .send(entry(7, "Alice", "entry-speaking"))
            .await
            .unwrap();
        let speaking = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(speaking.preview.final_text, "Alice进入了直播间");
        events.send(entry(8, "Bob", "entry-pending")).await.unwrap();
        wait_for_enqueued(&controller, 2).await;
        controller.set_tts_enabled(false).await.unwrap();
        let queue = scheduler.state().borrow().clone();
        assert!(queue.current.is_none());
        assert!(queue.pending.is_empty());
        assert!(queue.accepting);

        let silent = entry(9, "Carol", "entry-while-paused");
        events.send(silent.clone()).await.unwrap();
        wait_for_processed(&controller, 3).await;
        assert_eq!(
            controller.snapshot().recent_results[2].outcome,
            LiveEventOutcome::DisplayOnly
        );
        controller.set_tts_enabled(true).await.unwrap();
        events.send(silent).await.unwrap();
        events
            .send(entry(10, "Dave", "entry-after-resume"))
            .await
            .unwrap();
        let resumed = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resumed.preview.final_text, "Dave进入了直播间");
        wait_for_enqueued(&controller, 3).await;
        assert_eq!(controller.snapshot().received, 5);
        assert!(jobs_rx.try_recv().is_err());

        events
            .send(entry(11, "Eve", "entry-before-stop"))
            .await
            .unwrap();
        wait_for_enqueued(&controller, 4).await;
        controller.stop().await.unwrap();
        assert!(
            events
                .send(entry(12, "Frank", "entry-too-late"))
                .await
                .is_err()
        );
        let queue = scheduler.state().borrow().clone();
        assert!(queue.current.is_none());
        assert!(queue.pending.is_empty());
        let restarted = controller.start_offline(42).await.unwrap();
        restarted
            .send(entry(13, "Grace", "entry-new-session"))
            .await
            .unwrap();
        let fresh = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fresh.preview.final_text, "Grace进入了直播间");
        wait_for_enqueued(&controller, 1).await;
        assert_eq!(controller.snapshot().received, 1);
        assert!(jobs_rx.try_recv().is_err());
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn idle_speech_session_does_not_initialize_or_poll_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("uninitialized");
        let (jobs_tx, _jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(&data_dir, scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1_100)).await;
        assert!(!data_dir.exists(), "idle timer accessed configuration");
        events
            .send(LiveEvent::danmaku(42, None, "user", "first message"))
            .await
            .unwrap();
        wait_for_processed(&controller, 1).await;
        assert!(data_dir.join("danmakuvoice.sqlite3").is_file());
        assert_eq!(controller.snapshot().errors, 0);
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn pending_gift_observes_merge_setting_change_without_another_event() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut settings = LiveSettings {
            room_id: Some(42),
            gift_merge: GiftMergeSettings {
                enabled: true,
                initial_seconds: 5.0,
                increment_seconds: 0.0,
                maximum_seconds: 5.0,
            },
        };
        store.save_live_settings(&settings).unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        events.send(gift("pending-gift", 6.0)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(controller.snapshot().received, 1);
        assert_eq!(controller.snapshot().enqueued, 0);
        settings.gift_merge.enabled = false;
        store.save_live_settings(&settings).unwrap();
        let job = timeout(Duration::from_secs(2), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            job.preview.event.platform_event_id.as_deref(),
            Some("pending-gift")
        );
        assert_eq!(job.preview.event.quantity, 1);
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn private_receive_trial_rejects_other_modes_and_archives_without_a_profile() {
        let private = LiveController::new_private_receive_trial().unwrap();
        assert!(private.data_dir.is_none());
        assert!(private.scheduler.get().is_none());
        assert!(matches!(
            private.start(0, None).await,
            Err(LiveError::ReceiveTrialMode)
        ));
        assert!(matches!(
            private.set_tts_enabled(true).await,
            Err(LiveError::PlaybackUnavailable)
        ));

        let synthetic = || {
            BiliSession::from_secret_payload(
                br#"{"user_id":7,"sessdata":"local-fixture","bili_jct":"fixture-only"}"#,
            )
            .unwrap()
        };
        let profile = tempfile::tempdir().unwrap();
        let uninitialized = profile.path().join("profile-must-not-exist");
        let regular = LiveController::new_receive_only(&uninitialized).unwrap();
        assert!(matches!(
            regular.start_private_receive_trial(0, synthetic()).await,
            Err(LiveError::ReceiveTrialMode)
        ));
        assert!(matches!(
            private.start_private_receive_trial(0, synthetic()).await,
            Err(LiveError::Room(BiliError::InvalidRoom))
        ));
        assert_eq!(private.snapshot(), LiveSnapshot::default());

        // Same private controller and worker, but no transport or network.
        let events = private.start_offline(42).await.unwrap();
        let message = LiveEvent::danmaku(42, Some(9), "Fixture", "private receive only");
        events.send(message.clone()).await.unwrap();
        wait_for_processed(&private, 1).await;
        let snapshot = private.snapshot();
        assert_eq!(
            snapshot.recent_results[0].outcome,
            LiveEventOutcome::DisplayOnly
        );
        assert_eq!(
            (snapshot.received, snapshot.enqueued, snapshot.errors),
            (1, 0, 0)
        );
        let session = private.history.stats().session_id;
        let page = private.history.page(&session, None, 1, None).unwrap();
        assert_eq!(page.items[0].event, message);
        private.stop().await.unwrap();
        assert!(!private.snapshot().running);
        assert_eq!(private.history.stats().session_id, session);
        assert!(!uninitialized.exists());
    }

    #[tokio::test]
    async fn private_receive_trial_seals_the_archive_and_closes_ingress_at_the_cap() {
        let private = LiveController::new_private_receive_trial().unwrap();
        let events = private.start_offline(42).await.unwrap();
        let mut updates = private.subscribe();
        timeout(Duration::from_secs(5), async {
            // An oversized packet counts as received but cannot spend an
            // archive place or append to process-wide diagnostics.
            events
                .send(LiveEvent::danmaku(
                    42,
                    Some(9),
                    "Fixture",
                    &"x".repeat(MAX_LIVE_EVENT_BYTES),
                ))
                .await
                .unwrap();
            for n in 1..=PRIVATE_RECEIVE_TRIAL_MAX_EVENTS {
                events
                    .send(LiveEvent::danmaku(
                        42,
                        Some(9),
                        "Fixture",
                        &format!("eligible {n}"),
                    ))
                    .await
                    .unwrap();
            }
            updates
                .wait_for(|snapshot| !snapshot.running)
                .await
                .unwrap();
        })
        .await
        .expect("private worker must seal and close at the exact archive limit");
        let sealed = private.snapshot();
        assert_eq!(sealed.room_state, RoomState::Stopped);
        assert_eq!(sealed.received, PRIVATE_RECEIVE_TRIAL_MAX_EVENTS + 1);
        assert_eq!((sealed.enqueued, sealed.errors), (0, 1));
        assert!(events.is_closed());
        let stats = private.history.stats();
        assert_eq!(stats.messages, PRIVATE_RECEIVE_TRIAL_MAX_EVENTS);
        let head = private
            .history
            .page(&stats.session_id, None, 1, None)
            .unwrap();
        assert_eq!(head.items[0].sequence, PRIVATE_RECEIVE_TRIAL_MAX_EVENTS);
        assert_eq!(
            head.items[0].event.message,
            format!("eligible {PRIVATE_RECEIVE_TRIAL_MAX_EVENTS}")
        );
        private.stop().await.unwrap();
        assert_eq!(private.history.stats(), stats);
    }

    #[tokio::test]
    async fn receive_only_keeps_real_event_payloads_without_audio_or_voice_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("uninitialized");
        let controller = LiveController::new_receive_only(&data_dir).unwrap();
        assert!(matches!(
            controller.set_tts_enabled(true).await,
            Err(LiveError::PlaybackUnavailable)
        ));
        let events = controller.start_offline(42).await.unwrap();
        let danmaku = LiveEvent::danmaku(42, Some(7), "Alice", "display this");
        let present = gift("display-gift", 1.0);
        events.send(danmaku.clone()).await.unwrap();
        events.send(present.clone()).await.unwrap();
        wait_for_processed(&controller, 2).await;
        let state = controller.snapshot();
        assert_eq!(state.recent_events, vec![danmaku, present]);
        assert!(
            state
                .recent_results
                .iter()
                .all(|event| event.outcome == LiveEventOutcome::DisplayOnly)
        );
        assert_eq!((state.enqueued, state.errors, state.no_voice), (0, 0, 0));
        assert!(
            !data_dir.exists(),
            "receive-only must not initialize speech configuration"
        );
        controller.stop().await.unwrap();
    }

    // Deliberately exercise the real bounded worker/archives rather than a
    // benchmark that merely appends directly to the history vector.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "opt-in real worker soak with synthetic events (no login, network or audio)"]
    async fn synthetic_receive_only_soak() {
        use std::time::Instant;
        const BURST: u64 = 200;
        const ROOM: u64 = 42;
        let seconds = std::env::var("DANMAKUVOICE_SOAK_SECONDS")
            .ok()
            .map(|value| value.parse::<u64>().expect("soak duration must be numeric"))
            .unwrap_or(120);
        assert!((10..=1800).contains(&seconds));
        let profile = tempfile::tempdir().unwrap();
        let data_dir = profile.path().join("must-not-exist");
        let controller = LiveController::new_receive_only(&data_dir).unwrap();
        let producer = controller.start_offline(ROOM).await.unwrap();
        let mut sub = controller.subscribe();
        let start = tokio::time::Instant::now();
        let wall = Instant::now();
        let mut samples = Vec::with_capacity(seconds as usize);
        for tick in 0..seconds {
            tokio::time::sleep_until(start + Duration::from_secs(tick)).await;
            let batch_start = Instant::now();
            let last = (tick + 1) * BURST;
            timeout(Duration::from_secs(5), async {
                for index in tick * BURST..last {
                    let actor = (index % 127) + 1;
                    let label = format!("fixture-viewer-{actor}");
                    let mut event = LiveEvent::danmaku(
                        ROOM,
                        Some(actor),
                        &label,
                        &format!("fixture message {index}"),
                    );
                    event.observed_at_ms = tick * 1000 + index % BURST;
                    producer.send(event).await.unwrap();
                }
                loop {
                    let caught_up = {
                        let state = sub.borrow_and_update();
                        state.received == last
                            && state.recent_results.last().is_some_and(|entry| {
                                entry.event.message == format!("fixture message {}", last - 1)
                            })
                    };
                    if caught_up {
                        break;
                    }
                    sub.changed().await.unwrap();
                }
            })
            .await
            .expect("synthetic producer or engine stopped making progress");
            samples.push(batch_start.elapsed().as_micros());
        }
        let expected = seconds * BURST;
        let snapshot = controller.snapshot();
        let history = controller.history.stats();
        assert_eq!((snapshot.received, history.messages), (expected, expected));
        assert_eq!(history.unique_viewers, 127);
        assert_eq!(snapshot.recent_events.len(), LIVE_RECENT_EVENT_LIMIT);
        assert_eq!(snapshot.recent_results.len(), LIVE_RECENT_EVENT_LIMIT);
        assert_eq!((snapshot.enqueued, snapshot.errors), (0, 0));
        let latest = controller
            .history
            .page(&history.session_id, None, 100, None)
            .unwrap();
        assert_eq!(latest.items.first().unwrap().sequence, expected);
        let oldest = controller
            .history
            .page(&history.session_id, Some(2), 100, None)
            .unwrap();
        assert_eq!(oldest.items.first().unwrap().sequence, 1);
        controller.stop().await.unwrap();
        assert!(producer.is_closed(), "stopped worker still accepts packets");
        let second = controller.start_offline(ROOM + 1).await.unwrap();
        assert!(
            controller
                .history
                .page(&history.session_id, None, 1, None)
                .is_err()
        );
        assert_eq!(controller.history.stats().messages, 0);
        controller.stop().await.unwrap();
        assert!(second.is_closed());
        assert!(!data_dir.exists(), "synthetic receive-only touched profile");
        samples.sort_unstable();
        let p95 = (samples.len() * 95).div_ceil(100) - 1;
        eprintln!(
            "synthetic_receive_only_soak events={expected} bursts={} events_per_burst={BURST} wall_s={:.3} batch_p50_us={} batch_p95_us={} batch_max_us={}",
            samples.len(),
            wall.elapsed().as_secs_f64(),
            samples[samples.len() / 2],
            samples[p95],
            samples.last().unwrap(),
        );
    }

    #[tokio::test]
    async fn repeated_receive_only_sessions_bound_history_and_close_old_producers() {
        const SESSIONS: u64 = 16;
        const EVENTS_PER_SESSION: u64 = 256;
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("uninitialized");
        let controller = LiveController::new_receive_only(&data_dir).unwrap();

        for cycle in 0..SESSIONS {
            let room_id = 42 + cycle;
            let events = controller.start_offline(room_id).await.unwrap();
            for index in 0..EVENTS_PER_SESSION {
                events
                    .send(LiveEvent::danmaku(
                        room_id,
                        Some(7),
                        "Alice",
                        &format!("{cycle}:{index}"),
                    ))
                    .await
                    .unwrap();
            }
            let mut status = controller.subscribe();
            timeout(Duration::from_secs(5), async {
                loop {
                    if status.borrow().received == EVENTS_PER_SESSION {
                        break;
                    }
                    status.changed().await.unwrap();
                }
            })
            .await
            .expect("bounded room receiver stopped making progress");

            let snapshot = controller.snapshot();
            assert_eq!(snapshot.room_id, Some(room_id));
            assert_eq!(snapshot.recent_events.len(), LIVE_RECENT_EVENT_LIMIT);
            assert_eq!(snapshot.recent_results.len(), LIVE_RECENT_EVENT_LIMIT);
            let archived = controller.history.stats();
            assert_eq!(archived.messages, EVENTS_PER_SESSION);
            assert_eq!(archived.unique_viewers, 1);
            let oldest = controller
                .history
                .page(&archived.session_id, Some(2), 100, None)
                .unwrap();
            assert_eq!(oldest.items.len(), 1);
            assert_eq!(oldest.items[0].event.message, format!("{cycle}:0"));
            assert_eq!(
                snapshot.recent_events.last().unwrap().message,
                format!("{cycle}:255")
            );
            assert!(
                snapshot
                    .recent_results
                    .iter()
                    .all(|result| result.outcome == LiveEventOutcome::DisplayOnly)
            );
            controller.stop().await.unwrap();
            assert!(controller.running.lock().await.is_none());
            assert!(
                events
                    .send(LiveEvent::danmaku(room_id, Some(7), "Alice", "late"))
                    .await
                    .is_err(),
                "old room producer remained connected after stop"
            );
        }
        assert!(!data_dir.exists());
    }

    #[tokio::test]
    async fn disabling_speech_cancels_live_jobs_and_continues_display_without_replaying_messages() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: true,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler.clone(), None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "speaking"))
            .await
            .unwrap();
        timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        wait_for_enqueued(&controller, 1).await;
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "pending"))
            .await
            .unwrap();
        wait_for_enqueued(&controller, 2).await;
        controller.set_tts_enabled(false).await.unwrap();
        let queue = scheduler.state().borrow().clone();
        assert!(queue.current.is_none());
        assert!(queue.pending.is_empty());
        assert!(queue.accepting);
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "silent"))
            .await
            .unwrap();
        events.send(gift("silent-gift", 1.0)).await.unwrap();
        wait_for_processed(&controller, 4).await;
        assert_eq!(
            controller.snapshot().recent_results[2].outcome,
            LiveEventOutcome::DisplayOnly
        );
        assert_eq!(
            controller.snapshot().recent_results[3].outcome,
            LiveEventOutcome::DisplayOnly
        );
        controller.set_tts_enabled(true).await.unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "next"))
            .await
            .unwrap();
        let next = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(next.preview.final_text, "old:next");
        wait_for_enqueued(&controller, 3).await;
        assert_eq!(controller.snapshot().errors, 0);
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn enabling_speech_on_a_display_only_room_keeps_the_archive_and_dedup_memory() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let controller = LiveController::new_receive_only(dir.path()).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        let mut silent = LiveEvent::danmaku(42, Some(7), "Alice", "silent");
        silent.platform_event_id = Some("already-displayed".into());
        events.send(silent.clone()).await.unwrap();
        wait_for_processed(&controller, 1).await;
        let session = controller.history.stats().session_id;
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        assert!(matches!(
            LiveController::new_private_receive_trial()
                .unwrap()
                .attach_session_playback(scheduler.clone())
                .await,
            Err(LiveError::ReceiveTrialMode)
        ));
        controller
            .attach_session_playback(scheduler.clone())
            .await
            .expect("attach playback without restarting the current room");
        controller.set_tts_enabled(true).await.unwrap();
        events.send(silent).await.unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "next"))
            .await
            .unwrap();
        let first = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.preview.final_text, "old:next");
        wait_for_enqueued(&controller, 1).await;
        assert_eq!(controller.history.stats().session_id, session);
        assert_eq!(controller.snapshot().received, 3);
        assert_eq!(controller.snapshot().enqueued, 1);
        controller.stop().await.unwrap();
        assert!(controller.attach_session_playback(scheduler).await.is_err());
    }

    #[tokio::test]
    async fn speech_toggle_keeps_event_id_memory_for_reconnect_replays() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();

        let mut spoken = LiveEvent::danmaku(42, Some(7), "Alice", "spoken");
        spoken.platform_event_id = Some("spoken-id".into());
        events.send(spoken.clone()).await.unwrap();
        assert_eq!(
            timeout(Duration::from_secs(3), jobs_rx.recv())
                .await
                .unwrap()
                .unwrap()
                .preview
                .event
                .message,
            "spoken"
        );
        wait_for_enqueued(&controller, 1).await;

        controller.set_tts_enabled(false).await.unwrap();
        let mut silent = LiveEvent::danmaku(42, Some(7), "Alice", "silent");
        silent.platform_event_id = Some("silent-id".into());
        events.send(silent.clone()).await.unwrap();
        wait_for_processed(&controller, 2).await;
        controller.set_tts_enabled(true).await.unwrap();
        events.send(spoken).await.unwrap();
        events.send(silent).await.unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "new"))
            .await
            .unwrap();
        assert_eq!(
            timeout(Duration::from_secs(3), jobs_rx.recv())
                .await
                .unwrap()
                .unwrap()
                .preview
                .event
                .message,
            "new"
        );
        wait_for_enqueued(&controller, 2).await;
        assert_eq!(controller.snapshot().received, 5);
        assert!(jobs_rx.try_recv().is_err());
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn rapid_off_on_discards_pending_gifts_and_rejects_stale_submission() {
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            ..GiftMergeSettings::default()
        })
        .unwrap();
        assert!(
            pipeline
                .ingest(gift("old-gift", 1.0), Instant::now())
                .is_empty()
        );
        assert_eq!(pipeline.pending_gifts(), 1);
        let (changes, mut observed_changes) = watch::channel(0u64);
        let mut known_generation = *observed_changes.borrow_and_update();
        changes.send_modify(|value| *value += 1); // off
        changes.send_modify(|value| *value += 1); // on before the worker polls
        assert!(reconcile_playback_generation(
            &mut pipeline,
            &mut observed_changes,
            &mut known_generation,
        ));
        assert_eq!(known_generation, 2);
        assert_eq!(pipeline.pending_gifts(), 0);

        let (jobs_tx, mut jobs_rx) = mpsc::channel(1);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let (updates, _) = watch::channel(LiveSnapshot::default());
        let enabled = Mutex::new(true);
        assert!(
            dispatch_event(
                LiveEvent::danmaku(42, Some(7), "Alice", "before-toggle"),
                &WorkerStorage::Profile("unused-for-stale-generation".into()),
                None,
                SpeechGate {
                    scheduler: Some(&scheduler),
                    enabled: &enabled,
                    generation: &observed_changes,
                },
                0,
                &updates,
                &CancellationToken::new(),
            )
            .await
        );
        assert!(jobs_rx.try_recv().is_err());
        assert_eq!(
            updates.borrow().recent_results[0].outcome,
            LiveEventOutcome::DisplayOnly
        );
    }

    #[tokio::test]
    async fn room_start_cannot_reopen_a_stopped_scheduler() {
        let dir = tempfile::tempdir().unwrap();
        let (jobs_tx, _jobs_rx) = mpsc::channel(1);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        let controller = LiveController::new(dir.path(), scheduler.clone(), None).unwrap();
        assert!(matches!(
            controller.start_offline(42).await,
            Err(LiveError::Scheduler)
        ));
        scheduler.start().await.unwrap();
        let events = controller.start_offline(42).await.unwrap();
        controller.stop().await.unwrap();
        drop(events);
        scheduler.stop_all().await.unwrap();
        assert!(matches!(
            controller.start_offline(42).await,
            Err(LiveError::Scheduler)
        ));
    }

    #[tokio::test]
    async fn offline_events_use_current_rules_bindings_and_enqueue_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();

        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "one"))
            .await
            .unwrap();
        let first = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap_or_else(|_| panic!("no first job: {:?}", controller.snapshot()))
            .unwrap();
        assert_eq!(first.preview.final_text, "old:one");
        assert_eq!(first.preview.voice.as_ref().unwrap().id, "bound");
        assert!(first.prepared.is_some());
        wait_for_enqueued(&controller, 1).await;

        let mut rules = store.load_rules().unwrap();
        rules.templates.danmaku = "new:{message}".into();
        store
            .save_preset(&VoicePreset {
                id: "next-primary".into(),
                name: "next-primary".into(),
                connection_id: "local".into(),
                provider: Provider::Dots,
                voice_id: "next-primary.wav".into(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            })
            .unwrap();
        rules.default_preset_id = Some("next-primary".into());
        store.save_rules(&rules).unwrap();
        store
            .save_binding(
                "uid-7",
                &VoiceBinding {
                    platform: "bilibili".into(),
                    user_id: Some(7),
                    user_name: None,
                    legacy_user_name: None,
                    preset_id: "bound".into(),
                    enabled: false,
                },
            )
            .unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "two"))
            .await
            .unwrap();
        let second = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.preview.final_text, "new:two");
        assert_eq!(second.preview.voice.as_ref().unwrap().id, "next-primary");
        assert_eq!(first.preview.final_text, "old:one");
        assert_eq!(first.preview.voice.as_ref().unwrap().id, "bound");
        wait_for_enqueued(&controller, 2).await;
        assert_eq!(controller.snapshot().received, 2);
        assert_eq!(controller.snapshot().errors, 0);

        events
            .send(LiveEvent::danmaku(
                42,
                Some(7),
                "Alice",
                &"x".repeat(17_000),
            ))
            .await
            .unwrap();
        let mut status = controller.subscribe();
        timeout(Duration::from_secs(3), async {
            loop {
                if status.borrow().errors == 1 {
                    break;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(controller.snapshot().recent_events.len(), 2);
        assert_eq!(controller.snapshot().enqueued, 2);
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn stopping_offline_session_closes_events_and_clears_active_job() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: true,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler.clone(), None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "one"))
            .await
            .unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap_or_else(|_| panic!("no job: {:?}", controller.snapshot()))
            .unwrap();
        assert_eq!(job.origin, JobOrigin::Live);
        for index in 0..12 {
            events
                .send(LiveEvent::danmaku(
                    42,
                    Some(7),
                    "Alice",
                    &format!("queued-{index}"),
                ))
                .await
                .unwrap();
        }
        controller.stop().await.unwrap();

        assert!(!controller.snapshot().running);
        assert_eq!(controller.snapshot().room_state, RoomState::Stopped);
        assert!(
            events
                .send(LiveEvent::danmaku(42, Some(7), "Alice", "late"))
                .await
                .is_err()
        );
        let queue = scheduler.state().borrow().clone();
        assert!(queue.accepting, "试听仍共用可用的调度器");
        assert!(queue.current.is_none());
        assert!(queue.pending.is_empty());
        assert!(
            timeout(Duration::from_millis(100), jobs_rx.recv())
                .await
                .is_err()
        );
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn stop_waits_for_an_in_flight_submission_before_stopping_live_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let (jobs_tx, _jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: true,
        }));
        scheduler.start().await.unwrap();
        let controller =
            Arc::new(LiveController::new(dir.path(), scheduler.clone(), None).unwrap());
        let _events = controller.start_offline(42).await.unwrap();
        // Stand in for dispatch_event after its cancellation check: it holds
        // the speech gate until its submission has been acknowledged.
        let gate = controller.tts_enabled.clone().lock_owned().await;
        let stopping = controller.clone();
        let mut stop = tokio::spawn(async move { stopping.stop().await });
        assert!(
            timeout(Duration::from_millis(300), &mut stop)
                .await
                .is_err(),
            "stop acknowledged while a live submission held the speech gate"
        );
        let voice = VoicePreset {
            id: "voice".into(),
            name: "voice".into(),
            connection_id: "local".into(),
            provider: Provider::Dots,
            voice_id: "voice.wav".into(),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        };
        let rules = RuleSet {
            default_preset_id: Some("voice".into()),
            ..RuleSet::default()
        };
        let late = rules
            .preview(
                &LiveEvent::danmaku(42, Some(7), "Alice", "late"),
                &[voice],
                &[],
            )
            .unwrap();
        scheduler.submit(late, JobOrigin::Live).await.unwrap();
        drop(gate);
        timeout(Duration::from_secs(3), stop)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let queue = scheduler.state().borrow().clone();
        assert!(queue.current.is_none(), "a live job survived stop");
        assert!(queue.pending.is_empty(), "a live job survived stop");
        assert!(queue.accepting);
    }

    #[tokio::test]
    async fn closed_room_source_discards_buffered_late_events() {
        let dir = tempfile::tempdir().unwrap();
        let _store = configure_store(dir.path());
        let (jobs_tx, mut jobs_rx) = mpsc::channel(2);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        let controller = LiveController::new(dir.path(), scheduler.clone(), None).unwrap();
        scheduler.start().await.unwrap();

        let (sender, receiver) = mpsc::channel(2);
        sender
            .try_send(LiveEvent::danmaku(42, Some(7), "Alice", "late"))
            .unwrap();
        drop(sender);
        *controller.running.lock().await = Some(controller.spawn_worker(42, receiver, true));

        let mut status = controller.subscribe();
        timeout(Duration::from_secs(3), async {
            loop {
                if !status.borrow().running {
                    break;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(controller.snapshot().received, 0);
        assert!(jobs_rx.try_recv().is_err());
        assert!(
            scheduler.state().borrow().accepting,
            "房间结束不应停止试听调度器"
        );
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn closed_room_ingress_keeps_the_latest_terminal_cause() {
        #[derive(Clone, Copy, Debug)]
        enum Exit {
            EmptyIngress,
            BufferedIngress,
            ExplicitStop,
            ArchiveCap,
        }

        for terminal in [
            RoomState::SessionExpired { room_id: 42 },
            RoomState::RoomNotFound { room_id: 42 },
        ] {
            for exit in [
                Exit::EmptyIngress,
                Exit::BufferedIngress,
                Exit::ExplicitStop,
                Exit::ArchiveCap,
            ] {
                // The actual room task publishes the terminal watch level
                // before closing events. Give the end branch the same level
                // without a pending watch wake, deterministically modeling
                // the event poll winning after the watch poll saw Pending.
                let (_room_tx, room_rx) = watch::channel(terminal.clone());
                let (events_tx, events_rx) = mpsc::channel(1);
                if matches!(exit, Exit::BufferedIngress) {
                    events_tx
                        .try_send(LiveEvent::danmaku(42, None, "Fixture", "late"))
                        .unwrap();
                }
                drop(events_tx);
                let cancel = CancellationToken::new();
                if matches!(exit, Exit::ExplicitStop) {
                    cancel.cancel();
                }
                let history = LiveHistory::default();
                let at_cap = matches!(exit, Exit::ArchiveCap);
                if at_cap {
                    history.push(LiveEvent::danmaku(42, None, "Fixture", "already accepted"));
                }
                let published = match exit {
                    Exit::EmptyIngress | Exit::BufferedIngress => {
                        RoomState::Connected { room_id: 42 }
                    }
                    Exit::ExplicitStop | Exit::ArchiveCap => terminal.clone(),
                };
                let (updates, snapshot) = watch::channel(LiveSnapshot {
                    running: true,
                    room_id: Some(42),
                    room_state: published,
                    ..LiveSnapshot::default()
                });
                let (_playback_tx, playback_rx) = watch::channel(0u64);
                timeout(
                    Duration::from_secs(3),
                    run_events_with_archive_limit(
                        events_rx,
                        room_rx,
                        WorkerContext {
                            history: history.clone(),
                            scheduler: Default::default(),
                            tts_enabled: Arc::new(Mutex::new(false)),
                            playback_changes: playback_rx,
                            emote_catalog: watch::channel(
                                Arc::new(ReceivedEmoteCatalog::default()),
                            )
                            .1,
                            data_dir: None,
                            dobao_device: None,
                            updates,
                            cancel,
                            room_driven: true,
                        },
                        at_cap.then_some(1),
                    ),
                )
                .await
                .unwrap();
                let snapshot = snapshot.borrow();
                let expected = match exit {
                    Exit::EmptyIngress | Exit::BufferedIngress => terminal.clone(),
                    Exit::ExplicitStop | Exit::ArchiveCap => RoomState::Stopped,
                };
                assert!(!snapshot.running);
                assert_eq!(snapshot.room_state, expected, "{exit:?}");
                assert_eq!((snapshot.received, snapshot.enqueued), (0, 0));
                assert_eq!(history.stats().messages, u64::from(at_cap));
            }
        }
    }

    #[tokio::test]
    async fn saved_session_expiry_ends_room_and_remains_visible_in_snapshot() {
        // A missing room is terminal in the same way: no retry, cause kept.
        for terminal in [
            RoomState::SessionExpired { room_id: 42 },
            RoomState::RoomNotFound { room_id: 42 },
        ] {
            let (events_tx, events_rx) = mpsc::channel(1);
            let (room_tx, room_rx) = watch::channel(RoomState::Connecting { room_id: 42 });
            let (updates, snapshot) = watch::channel(LiveSnapshot {
                running: true,
                room_id: Some(42),
                room_state: RoomState::Connecting { room_id: 42 },
                ..LiveSnapshot::default()
            });
            let (_playback_tx, playback_rx) = watch::channel(0u64);
            let worker = tokio::spawn(run_events(
                events_rx,
                room_rx,
                WorkerContext {
                    history: LiveHistory::default(),
                    scheduler: Default::default(),
                    tts_enabled: Arc::new(Mutex::new(false)),
                    playback_changes: playback_rx,
                    emote_catalog: watch::channel(Arc::new(ReceivedEmoteCatalog::default())).1,
                    data_dir: Some(WorkerStorage::Profile("unused-receive-only".into())),
                    dobao_device: None,
                    updates,
                    cancel: CancellationToken::new(),
                    room_driven: true,
                },
            ));
            room_tx.send_replace(terminal.clone());
            timeout(Duration::from_secs(3), worker)
                .await
                .unwrap()
                .unwrap();
            assert!(!snapshot.borrow().running);
            assert_eq!(snapshot.borrow().room_state, terminal);
            drop(events_tx);
        }
    }

    #[tokio::test]
    async fn malformed_ingress_rules_fail_before_dedupe_and_repaired_replay_uses_current_rules() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        let mut malformed = serde_json::to_value(&rules).unwrap();
        // Syntactically valid JSON, and gift fields still correct. Checking
        // only JSON validity or the gift threshold would miss this failure.
        malformed["message_words"] = serde_json::json!([42]);
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        let chat = |id: &str| {
            let mut event = LiveEvent::danmaku(42, Some(7), "Viewer", "fixture");
            event.platform_event_id = Some(id.into());
            event
        };
        let known = chat("seen-in-warm-up");
        let fresh = chat("eligible-after-repair");
        events.send(known.clone()).await.unwrap();
        let warm = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(warm.preview.final_text, "old:fixture");
        wait_for_processed(&controller, 1).await;

        let writer = rusqlite::Connection::open(dir.path().join("danmakuvoice.sqlite3")).unwrap();
        writer
            .execute(
                "UPDATE settings SET json=?1 WHERE key='rules'",
                [malformed.to_string()],
            )
            .unwrap();
        events.send(known).await.unwrap();
        events.send(fresh.clone()).await.unwrap();
        wait_for_processed(&controller, 3).await;
        let failed = controller.snapshot();
        assert_eq!(failed.errors, 2);
        assert!(
            failed.recent_results[1..]
                .iter()
                .all(|r| { r.outcome == LiveEventOutcome::Failed(LiveFailure::Storage) })
        );
        assert!(jobs_rx.try_recv().is_err());

        rules.templates.danmaku = "new:{message}".into();
        store.save_rules(&rules).unwrap();
        events.send(fresh).await.unwrap();
        let repaired = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repaired.preview.final_text, "new:fixture");
        wait_for_enqueued(&controller, 2).await;
        controller.stop().await.unwrap();
    }

    #[test]
    fn ingress_reuses_only_exact_rules_from_the_current_wal_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let reader = configure_store(dir.path());
        let mut writer = DataStore::open(dir.path()).unwrap();
        let mut cached = None;
        let (base_merge, first) = read_ingress_configuration(&reader, &mut cached, true).unwrap();
        let first = first.unwrap();
        let (_, repeated) = read_ingress_configuration(&reader, &mut cached, true).unwrap();
        assert!(Arc::ptr_eq(&first, &repeated.unwrap()));
        assert!(first.filter_reason(&gift("sample", 6.0)).is_none());
        let mut rules = writer.load_rules().unwrap();
        rules.events.gift_threshold_yuan = 9.0;
        let mut settings = writer.load_live_settings().unwrap();
        settings.gift_merge.enabled = true;

        // Once a merge read pins the transaction, a concurrent, atomic write
        // of both keys must not mix the old merge epoch and new gift rules.
        reader
            .with_read_snapshot::<_, StorageError>(|snapshot| {
                assert_eq!(snapshot.load_live_settings()?.gift_merge, base_merge);
                writer.with_savepoint(|writer| {
                    writer.save_rules(&rules)?;
                    writer.save_live_settings(&settings)?;
                    Ok(())
                })?;
                let key = cached.as_ref().map(|rules| rules.json.as_deref());
                assert!(snapshot.load_changed_rules(key, |_, _| ())?.is_none());
                Ok(())
            })
            .unwrap();

        let (merge, changed) = read_ingress_configuration(&reader, &mut cached, true).unwrap();
        assert_eq!(merge, settings.gift_merge);
        let changed = changed.unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert!(changed.filter_reason(&gift("sample", 6.0)).is_some());
        // Changing live settings alone is visible without rebuilding an
        // unchanged rule object; a non-gift doesn't copy that object out.
        settings.gift_merge.enabled = false;
        writer.save_live_settings(&settings).unwrap();
        let (merge, without_gift_rules) =
            read_ingress_configuration(&reader, &mut cached, false).unwrap();
        assert_eq!(merge, settings.gift_merge);
        assert!(without_gift_rules.is_none());
        assert!(Arc::ptr_eq(&changed, &cached.as_ref().unwrap().parsed));

        // A row may disappear during an import/reset. Absence is not the
        // previous populated value and must select the product's defaults.
        let raw_writer =
            rusqlite::Connection::open(dir.path().join("danmakuvoice.sqlite3")).unwrap();
        raw_writer
            .execute("DELETE FROM settings WHERE key='rules'", [])
            .unwrap();
        let (_, default) = read_ingress_configuration(&reader, &mut cached, true).unwrap();
        let default = default.unwrap();
        assert_eq!(default.as_ref(), &RuleSet::default());
        let (_, repeated) = read_ingress_configuration(&reader, &mut cached, true).unwrap();
        assert!(Arc::ptr_eq(&default, &repeated.unwrap()));
    }

    #[test]
    fn oversized_ingress_rules_fall_back_to_full_current_decode_without_retention() {
        use crate::rules::Replacement;
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.message_words = (0..800)
            .map(|i| Replacement {
                from: format!("fixture-{i}"),
                to: "a".repeat(400),
            })
            .collect();
        assert!(serde_json::to_vec(&rules).unwrap().len() > MAX_CACHED_INGRESS_RULES_BYTES);
        let mut cached = None;
        read_ingress_configuration(&store, &mut cached, false).unwrap();
        assert!(cached.is_some());
        store.save_rules(&rules).unwrap();
        let (_, picked) = read_ingress_configuration(&store, &mut cached, true).unwrap();
        assert!(cached.is_none());
        assert_eq!(picked.unwrap().as_ref(), &rules);
        let (_, result) = read_ingress_configuration(&store, &mut cached, false).unwrap();
        assert!(result.is_none());
        assert!(cached.is_none());
    }

    // Exact legacy read vs the new read helper with equally fresh connections
    // and a pinned fixture on this host. Explicitly opt in; no timing assertion.
    #[test]
    #[ignore = "offline SQLite ingress A/B against a temporary synthetic profile"]
    fn synthetic_ingress_rule_decode_ab() {
        use crate::rules::Replacement;
        use std::hint::black_box;
        const EVENTS: u32 = 500;
        let dir = tempfile::tempdir().unwrap();
        let mut writer = configure_store(dir.path());
        let mut rules = writer.load_rules().unwrap();
        for count in [0, 1000] {
            rules.message_words = (0..count)
                .map(|i| Replacement {
                    from: format!("synthetic-term-{i}"),
                    to: format!("synthetic replacement for measured sample {i}"),
                })
                .collect();
            let bytes = serde_json::to_vec(&rules).unwrap().len();
            assert!(bytes <= MAX_CACHED_INGRESS_RULES_BYTES);
            writer.save_rules(&rules).unwrap();
            let mut baseline_ns = Vec::new();
            let mut candidate_ns = Vec::new();
            for pair in 0..6 {
                for candidate in if pair % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let mut cached = None;
                    let read = |cached: &mut Option<CachedIngressRules>| {
                        let store = DataStore::open(dir.path()).unwrap();
                        if candidate {
                            black_box(read_ingress_configuration(&store, cached, false).unwrap());
                        } else {
                            black_box(
                                store
                                    .with_read_snapshot::<_, StorageError>(|store| {
                                        let merge = store.load_live_settings()?.gift_merge;
                                        let rules = store.load_rules()?;
                                        Ok((merge, rules))
                                    })
                                    .unwrap(),
                            );
                        }
                    };
                    read(&mut cached);
                    let start = Instant::now();
                    for _ in 0..EVENTS {
                        read(&mut cached);
                    }
                    let samples = if candidate {
                        &mut candidate_ns
                    } else {
                        &mut baseline_ns
                    };
                    samples.push(start.elapsed().as_nanos() as u64);
                    assert_eq!(cached.is_some(), candidate);
                }
            }
            println!(
                "DV_INGRESS_AB {}",
                serde_json::json!({"events_per_sample": EVENTS, "replacements": count,
                    "rule_json_bytes": bytes, "baseline_batch_ns": baseline_ns,
                    "candidate_batch_ns": candidate_ns})
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn gifts_are_filtered_before_merge_and_qualifying_gifts_enqueue_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.events.gift_threshold_yuan = 5.0;
        rules.templates.gift = "{gift_num}".into();
        store.save_rules(&rules).unwrap();
        store
            .save_live_settings(&LiveSettings {
                room_id: Some(42),
                gift_merge: GiftMergeSettings {
                    enabled: true,
                    initial_seconds: 0.1,
                    increment_seconds: 0.0,
                    maximum_seconds: 0.1,
                },
            })
            .unwrap();

        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        events.send(gift("cheap-1", 3.0)).await.unwrap();
        events.send(gift("cheap-2", 3.0)).await.unwrap();

        let mut status = controller.subscribe();
        timeout(Duration::from_secs(3), async {
            loop {
                if status.borrow().filtered >= 2 {
                    break;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(controller.snapshot().enqueued, 0);
        assert!(jobs_rx.try_recv().is_err());

        events.send(gift("paid-1", 6.0)).await.unwrap();
        events.send(gift("paid-2", 6.0)).await.unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.preview.event.quantity, 2);
        assert_eq!(job.preview.event.price_yuan, 12.0);
        assert_eq!(job.preview.final_text, "2");
        wait_for_enqueued(&controller, 1).await;
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(controller.snapshot().enqueued, 1);
        assert!(jobs_rx.try_recv().is_err());
        let snapshot = controller.snapshot();
        assert_eq!(snapshot.recent_events.len(), 4);
        assert_eq!(snapshot.recent_results.len(), 3);
        assert!(matches!(
            snapshot.recent_results[0].outcome,
            LiveEventOutcome::Filtered
        ));
        assert!(matches!(
            snapshot.recent_results[1].outcome,
            LiveEventOutcome::Filtered
        ));
        assert!(matches!(
            snapshot.recent_results[2].outcome,
            LiveEventOutcome::Enqueued { .. }
        ));
        controller.stop().await.unwrap();
    }
    #[tokio::test]
    async fn emoji_only_danmaku_stays_visible_without_queuing_username_speech() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.templates.danmaku = "{user_name}说：{message}".into();
        rules.events.filter_bilibili_emoticons = false;
        store.save_rules(&rules).unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        let emoji = LiveEvent::danmaku(42, Some(7), "Alice", "😀");
        events.send(emoji.clone()).await.unwrap();
        wait_for_processed(&controller, 1).await;
        let state = controller.snapshot();
        assert_eq!(state.filtered, 1);
        assert_eq!(state.recent_events, vec![emoji.clone()]);
        assert_eq!(state.recent_results[0].event, emoji);
        assert_eq!(state.recent_results[0].outcome, LiveEventOutcome::Filtered);
        assert_eq!(state.enqueued, 0);
        assert!(jobs_rx.try_recv().is_err());

        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "你好😀"))
            .await
            .unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.preview.final_text, "Alice说：你好😀");
        wait_for_processed(&controller, 2).await;
        assert_eq!(controller.snapshot().enqueued, 1);
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn standalone_emote_reading_keeps_chat_and_applies_changes_without_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.events.filter_bilibili_emoticons = true;
        store.save_rules(&rules).unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        let mut metadata = vec![serde_json::Value::Null; 13];
        metadata[12] = serde_json::json!(1);
        let emote = crate::bilibili::parse_live_event(
            42,
            1,
            &serde_json::json!({"cmd":"DANMU_MSG","info":[metadata,"[表情]",[7,"Alice"]]}),
        )
        .unwrap();
        events.send(emote.clone()).await.unwrap();
        wait_for_processed(&controller, 1).await;
        let state = controller.snapshot();
        assert_eq!(state.filtered, 1);
        assert_eq!(state.recent_events, vec![emote.clone()]);
        assert_eq!(state.recent_results[0].outcome, LiveEventOutcome::Filtered);
        assert_eq!(state.enqueued, 0);
        assert!(jobs_rx.try_recv().is_err());
        events
            .send(LiveEvent::danmaku(42, Some(7), "Alice", "你好😀[表情]"))
            .await
            .unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.preview.event.message, "你好😀[表情]");
        wait_for_processed(&controller, 2).await;
        rules.emote_words.push(crate::rules::Replacement {
            from: "[表情]".into(),
            to: "笑哭了".into(),
        });
        store.save_rules(&rules).unwrap();
        events.send(emote.clone()).await.unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.preview.event, emote);
        assert!(job.preview.final_text.contains("笑哭了"));
        wait_for_processed(&controller, 3).await;
        rules.emote_words.clear();
        store.save_rules(&rules).unwrap();
        events.send(emote).await.unwrap();
        wait_for_processed(&controller, 4).await;
        assert_eq!(controller.snapshot().filtered, 2);
        assert_eq!(controller.snapshot().enqueued, 2);
        assert_eq!(controller.snapshot().recent_events.len(), 4);
        assert!(controller.snapshot().running);
        assert!(jobs_rx.try_recv().is_err());
        controller.stop().await.unwrap();
    }

    #[tokio::test]
    async fn personal_marker_catalog_enriches_before_live_filter_and_metadata_refresh_never_requeues()
     {
        use crate::chat_send::{ChatEmoticon, ChatEmoticonPack};
        const MARKER: &str = "[费可装扮表情包_爱你]";
        const IMAGE: &str =
            "https://i0.hdslb.com/bfs/garb/699dc00ce1374521842dc1bf13d5946fc5d5607e.png";
        let dir = tempfile::tempdir().unwrap();
        let mut store = configure_store(dir.path());
        let mut rules = store.load_rules().unwrap();
        rules.events.filter_bilibili_emoticons = true;
        store.save_rules(&rules).unwrap();
        let (jobs_tx, mut jobs_rx) = mpsc::channel(4);
        let scheduler = scheduler::spawn(Arc::new(CaptureExecutor {
            jobs: jobs_tx,
            wait_for_cancel: false,
        }));
        scheduler.start().await.unwrap();
        let controller = LiveController::new(dir.path(), scheduler, None).unwrap();
        let events = controller.start_offline(42).await.unwrap();
        let packs = vec![ChatEmoticonPack {
            source: "account",
            name: "费可装扮表情包".into(),
            pkg_type: Some(3),
            icon: None,
            emoticons: vec![ChatEmoticon {
                emoticon_unique: "account:3735:52234".into(),
                emoji: MARKER.into(),
                url: Some(IMAGE.into()),
                allowed: true,
                kind: "text",
                text: Some(MARKER.into()),
                description: None,
            }],
        }];
        // Reproduce the real packet: plain comment marker, dm_type=0, no URL.
        let raw = |text: &str, sequence: u64| {
            crate::bilibili::parse_live_event(42, sequence, &serde_json::json!({"cmd":"DANMU_MSG","info":[[0,1,25,16777215,0,0,0,0,0,0,0,0,0],text,[7,"虚构观众"]]})).unwrap()
        };
        // Older messages acquire only display metadata, never a new job.
        events.send(raw(MARKER, 1)).await.unwrap();
        let _ = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        wait_for_processed(&controller, 1).await;
        let before = controller.snapshot();
        assert!(before.recent_events[0].emotes.is_empty());
        controller.set_received_emoticons(42, 42, &packs);
        let after = controller.snapshot();
        assert_eq!(
            (after.received, after.enqueued, after.filtered),
            (before.received, before.enqueued, before.filtered)
        );
        assert_eq!(
            after.recent_results[0].outcome,
            before.recent_results[0].outcome
        );
        assert_eq!(after.recent_events[0].emotes[0].url, IMAGE);
        assert_eq!(after.recent_results[0].event.emotes[0].url, IMAGE);
        let archived = controller.history.stats();
        let page = controller
            .history
            .page(&archived.session_id, None, 100, None)
            .unwrap();
        assert_eq!(page.items[0].event.emotes[0].url, IMAGE);
        assert!(archived.metadata_revision > 0);
        controller.set_received_emoticons(42, 42, &packs);
        assert_eq!(
            controller.history.stats().metadata_revision,
            archived.metadata_revision
        );
        assert!(jobs_rx.try_recv().is_err());

        events.send(raw(MARKER, 2)).await.unwrap();
        wait_for_processed(&controller, 2).await;
        assert_eq!(controller.snapshot().filtered, 1);
        assert_eq!(
            controller.snapshot().recent_results[1].outcome,
            LiveEventOutcome::Filtered
        );
        assert!(controller.snapshot().recent_events[1].emotes[0].large);
        assert!(jobs_rx.try_recv().is_err());

        let mixed = format!("你好{MARKER}");
        events.send(raw(&mixed, 3)).await.unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.preview.event.message, mixed);
        assert_eq!(job.preview.event.emotes[0].url, IMAGE);
        assert!(!job.preview.event.is_bilibili_emoticon);
        wait_for_processed(&controller, 3).await;

        rules.emote_words.push(crate::rules::Replacement {
            from: MARKER.into(),
            to: "爱你".into(),
        });
        store.save_rules(&rules).unwrap();
        events.send(raw(MARKER, 4)).await.unwrap();
        let job = timeout(Duration::from_secs(3), jobs_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(job.preview.event.is_bilibili_emoticon);
        assert_eq!(job.preview.event.emotes[0].url, IMAGE);
        wait_for_processed(&controller, 4).await;
        assert_eq!(
            (
                controller.snapshot().enqueued,
                controller.snapshot().filtered
            ),
            (3, 1)
        );
        assert!(controller.snapshot().running);
        controller.stop().await.unwrap();
    }
}
