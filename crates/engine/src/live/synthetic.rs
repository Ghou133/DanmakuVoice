//! Explicit QA-only feed through the real display-only event worker.
//!
//! It cannot construct a platform client, accept a real room/user/message,
//! read a data directory, schedule audio, or attach to a production history.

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

/// A fixture may outgrow the recent snapshot without creating an unbounded
/// archive. Sustained throughput/soak remains a separate engine test.
pub const MAX_FIXTURE_EVENTS: u64 = 1024;

// Deliberately not a platform room ID.
const FIXTURE_ROOM: u64 = u64::MAX;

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
        event.platform_event_id = Some(format!("synthetic-{sequence}"));
        event.observed_at_ms = base_ms.saturating_add(sequence);
        event
    }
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

impl SyntheticFeed {
    /// Requires an active Tokio runtime with time enabled. This starts only an
    /// in-process event worker. The running flag describes that worker, not a
    /// network connection; its room state remains Stopped.
    pub fn start() -> Result<Self, SyntheticError> {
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
            run_events(
                events,
                room_state,
                WorkerContext {
                    history: worker_history,
                    scheduler: None,
                    tts_enabled: Arc::new(Mutex::new(false)),
                    playback_changes,
                    emote_catalog,
                    data_dir: None,
                    dobao_device: None,
                    updates: worker_updates,
                    cancel: worker_cancel,
                    room_driven: false,
                },
            )
            .await;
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
mod tests {
    use super::*;
    use crate::live::{LIVE_RECENT_EVENT_LIMIT, LiveEventOutcome};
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
