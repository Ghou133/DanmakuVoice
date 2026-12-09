//! QA-only scripted room-state and message transport for the live event worker.
//!
//! No account, room ID, message text, paths, endpoints, scheduler, or device can
//! be supplied by the caller. Only the transport is simulated: room publication,
//! history, snapshot bounds, and display-only outcomes use the real worker.

use std::{sync::Arc, time::Duration};

use thiserror::Error;
use tokio::{
    runtime::Handle,
    sync::{Mutex, mpsc, watch},
    task::JoinHandle,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use super::{
    LIVE_EVENT_CHANNEL_CAPACITY, LiveEventOutcome, LiveSnapshot, WorkerContext, run_events,
    synthetic::{FIXTURE_ROOM, MAX_FIXTURE_EVENTS, SyntheticViewer},
};
use crate::{
    bilibili::RoomState,
    live_history::{HistoryPage, HistoryStats, LiveHistory},
    model::{EventKind, LiveEvent},
    received_emotes::ReceivedEmoteCatalog,
};

const PUBLICATION_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrialAction {
    /// While connected, append all five supported event kinds.
    Batch,
    /// Simulate a disconnect and keep the worker and archive alive.
    Disconnect,
    /// Complete the reconnect and append one fixed chat message.
    Reconnect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum TrialError {
    #[error("接收试用需要运行中的 Tokio 运行时")]
    NoRuntime,
    #[error("接收试用已结束")]
    Closed,
    #[error("当前接收试用状态不允许此操作")]
    InvalidTransition,
    #[error("接收试用已达到样例上限")]
    LimitReached,
    #[error("接收试用任务未在限时内发布")]
    PublicationTimeout,
    #[error("接收试用任务异常结束")]
    WorkerFailed,
}

#[derive(Clone)]
struct Publication {
    action: TrialAction,
    room_state: RoomState,
    received: u64,
}

/// Private, bounded room ingress and archive. Does not create a Bilibili
/// client or any storage/audio capability, even when QA runs on a configured PC.
pub struct TrialTransport {
    events: Option<mpsc::Sender<LiveEvent>>,
    room: watch::Sender<RoomState>,
    updates: watch::Receiver<LiveSnapshot>,
    history: LiveHistory,
    cancel: CancellationToken,
    worker: Option<JoinHandle<()>>,
    queued: u64,
    pending: Option<Publication>,
}

impl TrialTransport {
    /// Start under a running Tokio runtime with time enabled. Success waits
    /// for the worker itself to publish the simulated Connected state.
    pub async fn start() -> Result<Self, TrialError> {
        let runtime = Handle::try_current().map_err(|_| TrialError::NoRuntime)?;
        let history = LiveHistory::default();
        history.begin_room(FIXTURE_ROOM);
        let cancel = CancellationToken::new();
        let (events, event_rx) = mpsc::channel(LIVE_EVENT_CHANNEL_CAPACITY);
        let connecting = RoomState::Connecting {
            room_id: FIXTURE_ROOM,
        };
        let (room, room_rx) = watch::channel(connecting.clone());
        let (worker_updates, updates) = watch::channel(LiveSnapshot {
            running: true,
            room_id: Some(FIXTURE_ROOM),
            room_state: connecting,
            ..LiveSnapshot::default()
        });
        let worker_history = history.clone();
        let worker_cancel = cancel.clone();
        let worker = runtime.spawn(async move {
            let (_playback, playback_changes) = watch::channel(0);
            let (_catalog, emote_catalog) =
                watch::channel(Arc::new(ReceivedEmoteCatalog::default()));
            run_events(
                event_rx,
                room_rx,
                WorkerContext {
                    history: worker_history,
                    scheduler: Default::default(),
                    tts_enabled: Arc::new(Mutex::new(false)),
                    playback_changes,
                    emote_catalog,
                    data_dir: None,
                    dobao_device: None,
                    updates: worker_updates,
                    cancel: worker_cancel,
                    room_driven: true,
                },
            )
            .await;
        });
        let transport = Self {
            events: Some(events),
            room,
            updates,
            history,
            cancel,
            worker: Some(worker),
            queued: 0,
            pending: None,
        };
        let room_state = connected();
        transport
            .room
            .send(room_state.clone())
            .map_err(|_| TrialError::WorkerFailed)?;
        transport.wait_for_publication(&room_state, 0).await?;
        Ok(transport)
    }

    /// Apply a fixed command and wait for the worker's resulting phase and
    /// final display-only receipt. If the caller stops waiting after enqueue,
    /// retrying the same action acknowledges it instead of replaying it.
    pub async fn update(&mut self, action: TrialAction) -> Result<(), TrialError> {
        let events = self.events.as_ref().ok_or(TrialError::Closed)?;
        if let Some(pending) = self.pending.clone() {
            self.wait_for_publication(&pending.room_state, pending.received)
                .await?;
            self.pending = None;
            if action == pending.action {
                return Ok(());
            }
        }
        let current = self.room.borrow().clone();
        let (room_state, samples) = match (action, &current) {
            (TrialAction::Batch, RoomState::Connected { .. }) => (connected(), BATCH),
            (TrialAction::Disconnect, RoomState::Connected { .. }) => (
                RoomState::Reconnecting {
                    room_id: FIXTURE_ROOM,
                    attempt: 1,
                    delay: Duration::from_secs(1),
                    api_code: None,
                },
                &[][..],
            ),
            (TrialAction::Reconnect, RoomState::Reconnecting { .. }) => (connected(), RESUME),
            _ => return Err(TrialError::InvalidTransition),
        };
        let received = self.queued + samples.len() as u64;
        if received > MAX_FIXTURE_EVENTS {
            return Err(TrialError::LimitReached);
        }

        // Reserve the entire fixed batch before changing state. Once reservation
        // returns, publish the phase, commit all packets and retain the receipt
        // target with no intervening suspension point.
        let permits = if samples.is_empty() {
            None
        } else {
            Some(
                timeout(PUBLICATION_TIMEOUT, events.reserve_many(samples.len()))
                    .await
                    .map_err(|_| TrialError::PublicationTimeout)?
                    .map_err(|_| TrialError::WorkerFailed)?,
            )
        };
        if current != room_state {
            self.room
                .send(room_state.clone())
                .map_err(|_| TrialError::WorkerFailed)?;
        }
        if let Some(permits) = permits {
            let base_ms = self.history.stats().started_at_ms;
            for (offset, (permit, sample)) in permits.zip(samples).enumerate() {
                permit.send(sample.event(self.queued + offset as u64 + 1, base_ms));
            }
        }
        self.queued = received;
        self.pending = Some(Publication {
            action,
            room_state: room_state.clone(),
            received,
        });
        self.wait_for_publication(&room_state, received).await?;
        self.pending = None;
        Ok(())
    }

    async fn wait_for_publication(
        &self,
        room_state: &RoomState,
        received: u64,
    ) -> Result<(), TrialError> {
        let mut updates = self.subscribe();
        let event_id = (received != 0).then(|| trial_event_id(received));
        timeout(PUBLICATION_TIMEOUT, async {
            loop {
                {
                    let snapshot = updates.borrow_and_update();
                    if !snapshot.running {
                        return Err(TrialError::WorkerFailed);
                    }
                    if snapshot.room_state == *room_state
                        && snapshot.received == received
                        && event_id.as_ref().is_none_or(|id| {
                            snapshot.recent_results.last().is_some_and(|result| {
                                result.event.platform_event_id.as_ref() == Some(id)
                                    && result.outcome == LiveEventOutcome::DisplayOnly
                            })
                        })
                    {
                        return Ok(());
                    }
                }
                updates
                    .changed()
                    .await
                    .map_err(|_| TrialError::WorkerFailed)?;
            }
        })
        .await
        .map_err(|_| TrialError::PublicationTimeout)?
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
        let key = viewer.map(|viewer| match viewer {
            SyntheticViewer::A => "uid:1",
            SyntheticViewer::B => "uid:2",
            SyntheticViewer::Guest => "name:合成匿名观众",
        });
        self.history.page(session_id, before, limit, key)
    }

    /// Retire this worker without clearing the archive. A canceled waiter
    /// leaves the join handle with this transport for a subsequent stop.
    pub async fn stop(&mut self) -> Result<(), TrialError> {
        self.cancel.cancel();
        self.events.take();
        self.pending = None;
        if let Some(worker) = self.worker.as_mut() {
            let result = worker.await;
            self.worker = None;
            result.map_err(|_| TrialError::WorkerFailed)?;
        }
        Ok(())
    }
}

impl Drop for TrialTransport {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn connected() -> RoomState {
    RoomState::Connected {
        room_id: FIXTURE_ROOM,
    }
}

fn trial_event_id(sequence: u64) -> String {
    format!("trial-{sequence}")
}

struct Sample {
    viewer: SyntheticViewer,
    kind: EventKind,
    message: &'static str,
}

const BATCH: &[Sample] = &[
    Sample {
        viewer: SyntheticViewer::A,
        kind: EventKind::Danmaku,
        message: "接收试用：湖边你好",
    },
    Sample {
        viewer: SyntheticViewer::B,
        kind: EventKind::Gift,
        message: "接收试用：合成礼物",
    },
    Sample {
        viewer: SyntheticViewer::B,
        kind: EventKind::SuperChat,
        message: "接收试用：合成醒目留言",
    },
    Sample {
        viewer: SyntheticViewer::A,
        kind: EventKind::Guard,
        message: "接收试用：合成舰长",
    },
    Sample {
        viewer: SyntheticViewer::Guest,
        kind: EventKind::Entry,
        message: "接收试用：合成入场",
    },
];

const RESUME: &[Sample] = &[Sample {
    viewer: SyntheticViewer::A,
    kind: EventKind::Danmaku,
    message: "接收试用：重连后的首条弹幕",
}];

impl Sample {
    fn event(&self, sequence: u64, base_ms: u64) -> LiveEvent {
        let (uid, name) = match self.viewer {
            SyntheticViewer::A => (Some(1), "合成观众甲"),
            SyntheticViewer::B => (Some(2), "合成观众乙"),
            SyntheticViewer::Guest => (None, "合成匿名观众"),
        };
        let mut event = LiveEvent::danmaku(FIXTURE_ROOM, uid, name, self.message);
        event.kind = self.kind;
        match self.kind {
            EventKind::Gift => {
                event.gift_name = "合成花朵".into();
                event.quantity = 2;
                event.price_yuan = 1.0;
            }
            EventKind::SuperChat => event.price_yuan = 10.0,
            EventKind::Guard => {
                event.guard_name = "合成舰长".into();
                event.quantity = 1;
            }
            _ => {}
        }
        event.platform_event_id = Some(trial_event_id(sequence));
        event.observed_at_ms = base_ms.saturating_add(sequence);
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reconnect_keeps_the_same_archive_cursor_and_resumes_the_real_worker() {
        let mut trial = TrialTransport::start().await.unwrap();
        let initial = trial.snapshot();
        assert!(initial.running);
        assert_eq!(initial.room_state, connected());
        assert_eq!(initial.resolved_room_id, Some(FIXTURE_ROOM));
        assert_eq!(
            trial.update(TrialAction::Reconnect).await,
            Err(TrialError::InvalidTransition)
        );
        assert_eq!(trial.snapshot(), initial);

        trial.update(TrialAction::Batch).await.unwrap();
        let session = trial.history_stats().session_id;
        let page = trial.history_page(&session, None, 2, None).unwrap();
        assert_eq!(page.before, Some(4));
        assert_eq!(page.stats.messages, 5);
        assert_eq!(
            trial
                .snapshot()
                .recent_events
                .iter()
                .map(|e| e.kind)
                .collect::<Vec<_>>(),
            [
                EventKind::Danmaku,
                EventKind::Gift,
                EventKind::SuperChat,
                EventKind::Guard,
                EventKind::Entry
            ]
        );

        trial.update(TrialAction::Disconnect).await.unwrap();
        let down = trial.snapshot();
        assert!(down.running);
        assert_eq!(down.canonical_room_id(), Some(FIXTURE_ROOM));
        assert!(matches!(
            down.room_state,
            RoomState::Reconnecting { attempt: 1, .. }
        ));
        assert_eq!(
            trial.update(TrialAction::Batch).await,
            Err(TrialError::InvalidTransition)
        );
        assert_eq!(trial.snapshot(), down);

        trial.update(TrialAction::Reconnect).await.unwrap();
        let up = trial.snapshot();
        assert_eq!(up.room_state, connected());
        assert_eq!((up.received, up.enqueued, up.errors), (6, 0, 0));
        assert!(
            up.recent_results
                .iter()
                .all(|item| item.outcome == LiveEventOutcome::DisplayOnly)
        );
        assert_eq!(trial.history_stats().session_id, session);
        let tail = trial.history_page(&session, page.before, 10, None).unwrap();
        assert_eq!(
            tail.items
                .iter()
                .map(|item| item.sequence)
                .collect::<Vec<_>>(),
            [3, 2, 1]
        );
        let viewer = trial
            .history_page(&session, None, 10, Some(SyntheticViewer::A))
            .unwrap();
        assert_eq!(
            viewer
                .items
                .iter()
                .map(|item| item.sequence)
                .collect::<Vec<_>>(),
            [6, 1]
        );
        assert_eq!(
            viewer.items[0].event.platform_event_id.as_deref(),
            Some("trial-6")
        );
        assert_eq!(viewer.items[0].event.message, "接收试用：重连后的首条弹幕");

        trial.stop().await.unwrap();
        trial.stop().await.unwrap();
        let stopped = trial.snapshot();
        assert!(!stopped.running);
        assert_eq!(stopped.room_state, RoomState::Stopped);
        assert_eq!(stopped.received, 6);
        assert_eq!(trial.history_stats().messages, 6);
        assert_eq!(
            trial.update(TrialAction::Batch).await,
            Err(TrialError::Closed)
        );
        let mut other = TrialTransport::start().await.unwrap();
        assert!(other.history_page(&session, None, 2, None).is_err());
        other.stop().await.unwrap();
    }

    #[tokio::test]
    async fn canceled_waiter_does_not_replay_committed_fixture_messages() {
        // Current-thread Tokio: the initial poll commits all packets, but
        // the worker cannot process any until the test yields.
        let mut trial = TrialTransport::start().await.unwrap();
        let mut waiting = Box::pin(trial.update(TrialAction::Batch));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        drop(waiting);
        assert_eq!(trial.queued, 5);
        assert_eq!(trial.snapshot().received, 0);
        trial.update(TrialAction::Batch).await.unwrap();
        assert_eq!(trial.snapshot().received, 5);
        trial.update(TrialAction::Batch).await.unwrap();
        assert_eq!(trial.snapshot().received, 10);
        trial.stop().await.unwrap();
    }

    #[tokio::test]
    async fn over_cap_commands_never_publish_partial_batches_or_false_recovery() {
        let mut trial = TrialTransport::start().await.unwrap();
        for _ in 0..MAX_FIXTURE_EVENTS / BATCH.len() as u64 {
            trial.update(TrialAction::Batch).await.unwrap();
        }
        let after_batches = trial.history_stats().messages;
        assert_eq!(after_batches, 1020);
        assert_eq!(
            trial.update(TrialAction::Batch).await,
            Err(TrialError::LimitReached)
        );
        assert_eq!(trial.history_stats().messages, after_batches);
        for _ in after_batches..MAX_FIXTURE_EVENTS {
            trial.update(TrialAction::Disconnect).await.unwrap();
            trial.update(TrialAction::Reconnect).await.unwrap();
        }
        trial.update(TrialAction::Disconnect).await.unwrap();
        assert_eq!(
            trial.update(TrialAction::Reconnect).await,
            Err(TrialError::LimitReached)
        );
        assert_eq!(trial.history_stats().messages, MAX_FIXTURE_EVENTS);
        assert!(matches!(
            trial.snapshot().room_state,
            RoomState::Reconnecting { .. }
        ));
        trial.stop().await.unwrap();
    }
}
