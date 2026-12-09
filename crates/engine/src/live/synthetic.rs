//! Explicit QA-only feed through the real display-only event worker.
//!
//! It cannot construct a platform client, accept a real room/user/message,
//! read a data directory, schedule audio, or attach to a production history.
//! The separately constructed QA announcement preview uses a built-in local
//! fixture, not caller-provided audio, settings or network addresses.

use super::{LIVE_EVENT_CHANNEL_CAPACITY, LiveSnapshot, WorkerContext, run_events};
use crate::{
    bilibili::RoomState,
    live_history::{HistoryPage, HistoryStats, LiveHistory},
    model::{EventKind, LiveEvent},
    received_emotes::ReceivedEmoteCatalog,
};
use std::sync::Arc;
use thiserror::Error;
use tokio::{
    runtime::Handle,
    sync::{Mutex, mpsc, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

#[cfg(any(test, feature = "qa-fixtures"))]
use super::{WorkerStorage, stop_live_jobs};
#[cfg(any(test, feature = "qa-fixtures"))]
use crate::{
    scheduler::SchedulerHandle,
    storage::{DataStore, StorageError},
};

#[cfg(feature = "qa-fixtures")]
mod announcement_preview;
#[cfg(feature = "qa-fixtures")]
pub use announcement_preview::{
    SyntheticAnnouncementError, SyntheticAnnouncementPreview, SyntheticAnnouncementReceipt,
    SyntheticAnnouncementTag,
};

/// A fixture may outgrow the recent snapshot without creating an unbounded
/// archive. Sustained throughput/soak remains a separate engine test.
pub const MAX_FIXTURE_EVENTS: u64 = 1024;

// Deliberately not a platform room ID.
pub(super) const FIXTURE_ROOM: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntheticViewer {
    A,
    B,
    Guest,
}

impl SyntheticViewer {
    /// Decode a canonical fixture history key. Unknown keys must not fall
    /// back to an unfiltered history query.
    pub fn from_history_key(key: &str) -> Option<Self> {
        [Self::A, Self::B, Self::Guest]
            .into_iter()
            .find(|viewer| viewer.key() == key)
    }

    fn identity(self) -> (Option<u64>, &'static str) {
        match self {
            Self::A => (Some(1), "合成观众甲"),
            Self::B => (Some(2), "合成观众乙"),
            Self::Guest => (None, "合成匿名观众"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::A => "uid:1",
            Self::B => "uid:2",
            Self::Guest => "name:合成匿名观众",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntheticKind {
    Chat,
    Gift,
    Highlight,
    Membership,
    Entry,
}

impl SyntheticKind {
    fn event(self, viewer: SyntheticViewer, sequence: u64, base_ms: u64) -> LiveEvent {
        let (uid, name) = viewer.identity();
        let mut event =
            LiveEvent::danmaku(FIXTURE_ROOM, uid, name, &format!("合成样例 {sequence}"));
        event.kind = match self {
            Self::Chat => EventKind::Danmaku,
            Self::Gift => {
                event.gift_name = "合成花朵".into();
                event.quantity = 2;
                event.price_yuan = 1.0;
                EventKind::Gift
            }
            Self::Highlight => {
                event.price_yuan = 10.0;
                EventKind::SuperChat
            }
            Self::Membership => {
                event.guard_name = "合成舰长".into();
                event.quantity = 1;
                EventKind::Guard
            }
            Self::Entry => EventKind::Entry,
        };
        event.platform_event_id = Some(fixture_event_id(sequence));
        event.observed_at_ms = base_ms.saturating_add(sequence);
        event
    }
}

fn fixture_event_id(sequence: u64) -> String {
    format!("synthetic-{sequence}")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum SyntheticError {
    #[error("合成事件需要运行中的 Tokio 运行时")]
    NoRuntime,
    #[error("合成事件接收已关闭")]
    Closed,
    #[error("合成场景已到事件上限")]
    LimitReached,
    #[error("合成事件接收任务异常结束")]
    WorkerFailed,
    #[cfg(any(test, feature = "qa-fixtures"))]
    #[error("无法初始化合成播报测试档案")]
    FixtureSetup,
}

/// Owns a bounded sender and its private archive. Neither can be exported
/// mutably or reused with a production controller.
pub struct SyntheticFeed {
    sender: Option<mpsc::Sender<LiveEvent>>,
    history: LiveHistory,
    updates: watch::Receiver<LiveSnapshot>,
    cancel: CancellationToken,
    worker: Option<JoinHandle<()>>,
    base_ms: u64,
    queued: u64,
}

#[cfg(any(test, feature = "qa-fixtures"))]
struct AnnouncementFixture {
    storage: WorkerStorage,
    scheduler: SchedulerHandle,
}

#[cfg(any(test, feature = "qa-fixtures"))]
impl AnnouncementFixture {
    fn new(
        scheduler: SchedulerHandle,
        configure: impl FnOnce(&mut DataStore) -> Result<(), StorageError>,
    ) -> Result<Self, SyntheticError> {
        let directory = tempfile::Builder::new()
            .prefix("danmakuvoice-live-announcement-fixture-")
            .tempdir()
            .map_err(|_| SyntheticError::FixtureSetup)?;
        let mut store =
            DataStore::open(directory.path()).map_err(|_| SyntheticError::FixtureSetup)?;
        configure(&mut store).map_err(|_| SyntheticError::FixtureSetup)?;
        Ok(Self {
            storage: WorkerStorage::Fixture(Arc::new(directory)),
            scheduler,
        })
    }
}

impl SyntheticFeed {
    /// Requires an active Tokio runtime with time enabled. This starts only an
    /// in-process event worker. The running flag describes that worker, not a
    /// network connection; its room state remains Stopped.
    pub fn start() -> Result<Self, SyntheticError> {
        Self::start_inner(
            #[cfg(any(test, feature = "qa-fixtures"))]
            None,
        )
    }

    /// For unit tests with a dedicated, already-started synthetic scheduler.
    /// The configure closure receives only a newly allocated isolated store.
    /// No caller-supplied profile path or application account is accepted.
    #[cfg(test)]
    pub(crate) fn start_for_announcements(
        scheduler: SchedulerHandle,
        configure: impl FnOnce(&mut DataStore) -> Result<(), StorageError>,
    ) -> Result<Self, SyntheticError> {
        Self::start_inner(Some(AnnouncementFixture::new(scheduler, configure)?))
    }

    fn start_inner(
        #[cfg(any(test, feature = "qa-fixtures"))] announcement: Option<AnnouncementFixture>,
    ) -> Result<Self, SyntheticError> {
        let runtime = Handle::try_current().map_err(|_| SyntheticError::NoRuntime)?;
        let history = LiveHistory::default();
        history.begin_room(FIXTURE_ROOM);
        let base_ms = history.stats().started_at_ms;
        let worker_history = history.clone();
        let cancel = CancellationToken::new();
        let worker_cancel = cancel.clone();
        let (sender, events) = mpsc::channel(LIVE_EVENT_CHANNEL_CAPACITY);
        let (worker_updates, updates) = watch::channel(LiveSnapshot {
            running: true,
            room_id: Some(FIXTURE_ROOM),
            ..LiveSnapshot::default()
        });
        let worker = runtime.spawn(async move {
            // These fixed channels exist only for the shared worker's inputs.
            // Keep senders alive while it runs so closure cannot simulate a
            // connection or flip the disabled speech path.
            let (_room, room_state) = watch::channel(RoomState::Stopped);
            let (_playback, playback_changes) = watch::channel(0u64);
            let (_catalog, emote_catalog) =
                watch::channel(Arc::new(ReceivedEmoteCatalog::default()));
            #[cfg(any(test, feature = "qa-fixtures"))]
            let (data_dir, scheduler) = announcement.as_ref().map_or((None, None), |fixture| {
                (
                    Some(fixture.storage.clone()),
                    Some(fixture.scheduler.clone()),
                )
            });
            #[cfg(not(any(test, feature = "qa-fixtures")))]
            let (data_dir, scheduler) = (None, None);
            let tts_enabled = Arc::new(Mutex::new(scheduler.is_some()));
            run_events(
                events,
                room_state,
                WorkerContext {
                    history: worker_history,
                    scheduler: Arc::new(
                        scheduler.map(std::sync::OnceLock::from).unwrap_or_default(),
                    ),
                    tts_enabled,
                    playback_changes,
                    emote_catalog,
                    data_dir,
                    dobao_device: None,
                    updates: worker_updates,
                    cancel: worker_cancel,
                    room_driven: false,
                },
            )
            .await;
            #[cfg(any(test, feature = "qa-fixtures"))]
            if let Some(fixture) = announcement.as_ref() {
                let _ = stop_live_jobs(Some(&fixture.scheduler)).await;
            }
        });
        Ok(Self {
            sender: Some(sender),
            history,
            updates,
            cancel,
            worker: Some(worker),
            base_ms,
            queued: 0,
        })
    }

    /// Wait for bounded channel space and return the queued fixture sequence,
    /// not an acknowledgment that the worker already published the snapshot.
    pub async fn submit(
        &mut self,
        viewer: SyntheticViewer,
        kind: SyntheticKind,
    ) -> Result<u64, SyntheticError> {
        let sender = self.sender.as_ref().ok_or(SyntheticError::Closed)?;
        if self.queued >= MAX_FIXTURE_EVENTS {
            return Err(SyntheticError::LimitReached);
        }
        let sequence = self.queued + 1;
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => return Err(SyntheticError::Closed),
            result = sender.send(kind.event(viewer, sequence, self.base_ms)) => {
                result.map_err(|_| SyntheticError::Closed)?;
            }
        }
        self.queued = sequence;
        Ok(sequence)
    }

    pub fn subscribe(&self) -> watch::Receiver<LiveSnapshot> {
        self.updates.clone()
    }

    pub fn snapshot(&self) -> LiveSnapshot {
        self.updates.borrow().clone()
    }

    pub fn history_stats(&self) -> HistoryStats {
        self.history.stats()
    }

    pub fn history_page(
        &self,
        session_id: &str,
        before: Option<u64>,
        limit: usize,
        viewer: Option<SyntheticViewer>,
    ) -> Result<HistoryPage, &'static str> {
        self.history
            .page(session_id, before, limit, viewer.map(SyntheticViewer::key))
    }

    /// Stop intake, discard any not-yet-processed messages, and wait for the
    /// worker. Completed snapshot and archive entries remain readable.
    pub async fn stop(&mut self) -> Result<(), SyntheticError> {
        self.cancel.cancel();
        self.sender.take();
        if let Some(worker) = self.worker.as_mut() {
            let result = worker.await;
            self.worker = None;
            result.map_err(|_| SyntheticError::WorkerFailed)?;
        }
        Ok(())
    }
}

impl Drop for SyntheticFeed {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[cfg(test)]
mod announcement_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{LIVE_RECENT_EVENT_LIMIT, LiveEventOutcome};
    use crate::{
        model::{Provider, VoicePreset},
        rules::{EventTemplates, RuleSet},
        scheduler::{self, JobExecutor, JobOrigin, JobOutcome, JobState, SpeechJob},
        storage::{ConnectionSettings, ServiceConnection},
    };
    use async_trait::async_trait;
    use std::time::Duration;
    use tokio::time::timeout;

    async fn received(updates: &mut watch::Receiver<LiveSnapshot>, sequence: u64) {
        let expected = format!("synthetic-{sequence}");
        timeout(Duration::from_secs(5), async {
            loop {
                {
                    let snapshot = updates.borrow_and_update();
                    if snapshot.received == sequence
                        && snapshot.recent_results.last().is_some_and(|event| {
                            event.event.platform_event_id.as_deref() == Some(expected.as_str())
                        })
                    {
                        break;
                    }
                }
                updates.changed().await.unwrap();
            }
        })
        .await
        .expect("display-only worker did not archive the synthetic event");
    }

    struct CaptureAnnouncement(mpsc::Sender<SpeechJob>);

    #[async_trait]
    impl JobExecutor for CaptureAnnouncement {
        async fn execute(
            &self,
            job: SpeechJob,
            cancel: CancellationToken,
        ) -> Result<JobOutcome, String> {
            self.0
                .send(job)
                .await
                .map_err(|_| "fixture stopped".to_string())?;
            cancel.cancelled().await;
            Ok(JobOutcome::default())
        }
    }

    #[tokio::test]
    async fn test_announcement_prepares_real_rule_job_and_removes_its_profile() {
        let (tx, mut jobs) = mpsc::channel(1);
        let scheduler = scheduler::spawn(Arc::new(CaptureAnnouncement(tx)));
        scheduler.start().await.unwrap();
        let mut setup_path = None;
        let mut feed = SyntheticFeed::start_for_announcements(scheduler.clone(), |store| {
            setup_path = Some(store.data_dir().to_owned());
            store.save_connection(&ServiceConnection {
                id: "fixture-local".into(),
                name: "Synthetic capture only".into(),
                // The capture executor has no network client.
                settings: ConnectionSettings::Dots {
                    endpoint: "http://127.0.0.1:9".into(),
                    timeout_secs: 5,
                },
                has_credential: false,
            })?;
            store.save_preset(&VoicePreset {
                id: "fixture-voice".into(),
                name: "Synthetic voice".into(),
                connection_id: "fixture-local".into(),
                provider: Provider::Dots,
                voice_id: "fixture.wav".into(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            })?;
            store.save_rules(&RuleSet {
                default_preset_id: Some("fixture-voice".into()),
                templates: EventTemplates {
                    danmaku: "测试播报：{message}".into(),
                    ..Default::default()
                },
                ..Default::default()
            })
        })
        .unwrap();
        let directory = setup_path.unwrap();
        assert!(directory.is_dir());
        let mut updates = feed.subscribe();
        assert_eq!(
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat).await,
            Ok(1)
        );
        received(&mut updates, 1).await;
        let job = timeout(Duration::from_secs(5), jobs.recv())
            .await
            .unwrap()
            .unwrap();
        let snapshot = feed.snapshot();
        assert_eq!(snapshot.enqueued, 1);
        assert!(job.prepared.is_some());
        assert_eq!(job.origin, JobOrigin::Live);
        assert_eq!(job.preview.final_text, "测试播报：合成样例 1");
        assert_eq!(job.preview.event, snapshot.recent_events[0]);
        assert_eq!(
            snapshot.recent_results[0].outcome,
            LiveEventOutcome::Enqueued { job_id: job.id }
        );
        let stats = feed.history_stats();
        let page = feed
            .history_page(&stats.session_id, None, 100, None)
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].event, job.preview.event);
        feed.stop().await.unwrap();
        assert!(
            !directory.exists(),
            "isolated test profile survived completed shutdown"
        );
        let state = scheduler.state();
        let state = state.borrow();
        assert!(state.current.is_none() && state.pending.is_empty());
        assert!(
            state
                .history
                .iter()
                .any(|record| record.id == job.id && record.state == JobState::Stopped)
        );
    }

    #[tokio::test]
    async fn fixture_storage_keeps_profile_until_in_flight_blocking_access_releases_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_owned();
        let worker_storage = WorkerStorage::Fixture(Arc::new(directory));
        let in_flight_storage = worker_storage.clone();
        let (entered, entered_rx) = tokio::sync::oneshot::channel();
        let (release, release_rx) = std::sync::mpsc::sync_channel(1);
        let task = tokio::task::spawn_blocking(move || {
            let store = DataStore::open(in_flight_storage.path()).unwrap();
            entered.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            drop(store);
        });
        timeout(Duration::from_secs(5), entered_rx)
            .await
            .unwrap()
            .unwrap();
        task.abort(); // Not effective once the blocking worker took ownership.
        drop(worker_storage);
        assert!(path.is_dir());
        release.send(()).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn fixture_history_keys_match_exactly_without_promoting_unknown_viewers() {
        for viewer in [
            SyntheticViewer::A,
            SyntheticViewer::B,
            SyntheticViewer::Guest,
        ] {
            assert_eq!(
                SyntheticViewer::from_history_key(viewer.key()),
                Some(viewer)
            );
        }
        for key in [
            "",
            "uid:0",
            "uid:01",
            "uid:3",
            "UID:1",
            "name:合成观众甲",
            "name:合成匿名观众 ",
        ] {
            assert_eq!(SyntheticViewer::from_history_key(key), None);
        }
    }

    #[tokio::test]
    async fn true_worker_snapshots_do_not_replay_into_the_archive() {
        let mut feed = SyntheticFeed::start().unwrap();
        let initial = feed.snapshot();
        let mut changes = feed.subscribe();
        assert!(initial.running);
        assert_eq!(initial.room_state, RoomState::Stopped);
        assert!(initial.recent_events.is_empty());
        let kinds = [
            SyntheticKind::Chat,
            SyntheticKind::Gift,
            SyntheticKind::Highlight,
            SyntheticKind::Membership,
            SyntheticKind::Entry,
        ];
        let viewers = [
            SyntheticViewer::A,
            SyntheticViewer::B,
            SyntheticViewer::Guest,
        ];
        let sample = |index: u64| (viewers[(index % 3) as usize], kinds[(index % 5) as usize]);
        const N: u64 = 127;
        for index in 0..N {
            let (viewer, kind) = sample(index);
            assert_eq!(feed.submit(viewer, kind).await.unwrap(), index + 1);
        }
        received(&mut changes, N).await;
        let first = feed.snapshot();
        assert_eq!(first, feed.snapshot());
        assert_eq!(first.received, N);
        assert_eq!(first.recent_events.len(), LIVE_RECENT_EVENT_LIMIT);
        assert_eq!(
            (first.enqueued, first.filtered, first.no_voice, first.errors),
            (0, 0, 0, 0)
        );
        assert!(
            first
                .recent_results
                .iter()
                .all(|r| r.outcome == LiveEventOutcome::DisplayOnly)
        );
        let stats = feed.history_stats();
        assert_eq!(stats.messages, N);
        assert_eq!(stats.unique_viewers, viewers.len() as u64);
        let head = feed.history_page(&stats.session_id, None, 9, None).unwrap();
        assert_eq!(head.items.first().unwrap().sequence, N);
        assert_eq!(head.before, Some(N - 8));

        let expected_guest: Vec<_> = (0..N)
            .rev()
            .filter(|&index| {
                let (viewer, kind) = sample(index);
                viewer == SyntheticViewer::Guest
                    && matches!(kind, SyntheticKind::Chat | SyntheticKind::Highlight)
            })
            .map(|index| index + 1)
            .collect();
        let guest = feed
            .history_page(&stats.session_id, None, 100, Some(SyntheticViewer::Guest))
            .unwrap();
        assert_eq!(
            guest.items.iter().map(|v| v.sequence).collect::<Vec<_>>(),
            expected_guest
        );

        feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
            .await
            .unwrap();
        received(&mut changes, N + 1).await;
        let next = feed
            .history_page(&stats.session_id, head.before, 100, None)
            .unwrap();
        assert_eq!(next.items[0].sequence, N - 9);
        let mut seen: Vec<_> = head
            .items
            .iter()
            .chain(next.items.iter())
            .map(|v| v.sequence)
            .collect();
        let tail = feed
            .history_page(&stats.session_id, next.before, 100, None)
            .unwrap();
        seen.extend(tail.items.iter().map(|v| v.sequence));
        assert_eq!(seen, (1..=N).rev().collect::<Vec<_>>());
        assert!(!tail.has_more);
        assert_eq!(feed.history_stats().messages, N + 1);
        feed.stop().await.unwrap();
        assert!(!feed.snapshot().running);
        assert_eq!(feed.history_stats().messages, N + 1);
    }

    #[tokio::test]
    async fn closed_or_full_fixtures_cannot_grow_or_use_another_sessions_cursor() {
        let mut feed = SyntheticFeed::start().unwrap();
        let mut updates = feed.subscribe();
        for _ in 0..MAX_FIXTURE_EVENTS {
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
                .await
                .unwrap();
        }
        assert_eq!(
            feed.submit(SyntheticViewer::B, SyntheticKind::Gift).await,
            Err(SyntheticError::LimitReached)
        );
        received(&mut updates, MAX_FIXTURE_EVENTS).await;
        let session = feed.history_stats().session_id;
        assert_eq!(feed.history_stats().messages, MAX_FIXTURE_EVENTS);
        feed.stop().await.unwrap();
        feed.stop().await.unwrap();
        assert_eq!(
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat).await,
            Err(SyntheticError::Closed)
        );

        let mut other = SyntheticFeed::start().unwrap();
        assert!(other.history_page(&session, None, 1, None).is_err());
        assert_eq!(other.history_stats().messages, 0);
        other.stop().await.unwrap();
    }

    #[tokio::test]
    async fn drop_ends_the_worker_without_a_room_client() {
        let mut feed = SyntheticFeed::start().unwrap();
        let mut updates = feed.subscribe();
        feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
            .await
            .unwrap();
        received(&mut updates, 1).await;
        drop(feed);
        timeout(Duration::from_secs(2), async {
            loop {
                if !updates.borrow_and_update().running {
                    break;
                }
                updates.changed().await.unwrap();
            }
        })
        .await
        .expect("dropping the fixture did not stop the worker");
        assert_eq!(updates.borrow().room_state, RoomState::Stopped);
    }
}
