//! Opt-in native QA proof that one real engine event reaches verified memory
//! PCM. It never plays an audio device or accepts caller account/path/URL data.

use super::{
    AnnouncementFixture, HistoryPage, SyntheticFeed, SyntheticKind, SyntheticViewer,
    fixture_event_id,
};
use crate::live::{
    LiveEventOutcome,
    announcement::{AnnouncementOutcome, AnnouncementReceipt, FIXTURE_FRAMES, MemoryAnnouncement},
};
use crate::scheduler::JobState;
use std::time::Duration;
use thiserror::Error;
use tokio::time::{Instant, timeout_at};

const RECEIPT_DEADLINE: Duration = Duration::from_secs(8);

/// One submission in the uniquely owned preview session. Ordering by job IDs
/// alone is insufficient because each new preview has its own scheduler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntheticAnnouncementTag {
    session_id: String,
    event_id: String,
}

impl SyntheticAnnouncementTag {
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn event_id(&self) -> &str {
        &self.event_id
    }
}

/// Only constructed after joining the same processed event and scheduler job
/// to an observed, non-silent memory playback result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntheticAnnouncementReceipt {
    pub tag: SyntheticAnnouncementTag,
    pub job_id: u64,
    pub text: String,
    pub frames: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum SyntheticAnnouncementError {
    #[error("无法启动隔离播报演示")]
    StartFailed,
    #[error("这次播报演示已提交一条样例")]
    AlreadyQueued,
    #[error("无法提交合成播报样例")]
    QueueFailed,
    #[error("此播报样例不属于当前演示会话")]
    StaleTag,
    #[error("等待隔离播报结果超时")]
    ReceiptTimeout,
    #[error("隔离播报未完成内存输出验证")]
    PlaybackFailed,
    #[error("无法读取该演示会话的历史")]
    HistoryUnavailable,
    #[error("隔离播报演示已停止")]
    Closed,
    #[error("隔离播报演示未能完全关闭")]
    CleanupFailed,
}

pub struct SyntheticAnnouncementPreview {
    feed: SyntheticFeed,
    memory: Option<MemoryAnnouncement>,
    current: Option<SyntheticAnnouncementTag>,
    deadline: Option<Instant>,
    closed: bool,
}

impl SyntheticAnnouncementPreview {
    /// Requires a Tokio runtime with I/O and time enabled. The only provider
    /// is the fixture's own ephemeral loopback server; output stays in RAM.
    pub async fn start() -> Result<Self, SyntheticAnnouncementError> {
        let memory = MemoryAnnouncement::start()
            .await
            .map_err(|_| SyntheticAnnouncementError::StartFailed)?;
        Self::from_memory(memory).await
    }

    async fn from_memory(
        mut memory: MemoryAnnouncement,
    ) -> Result<Self, SyntheticAnnouncementError> {
        let result =
            AnnouncementFixture::new(memory.scheduler(), |store| memory.configure_store(store))
                .and_then(|fixture| SyntheticFeed::start_inner(Some(fixture)));
        match result {
            Ok(feed) => Ok(Self {
                feed,
                memory: Some(memory),
                current: None,
                deadline: None,
                closed: false,
            }),
            Err(_) => {
                let _ = memory.stop().await;
                Err(SyntheticAnnouncementError::StartFailed)
            }
        }
    }

    /// Queue exactly one deterministic chat in this session. Successful
    /// submission is only a queueing acknowledgment, not playback evidence.
    pub async fn enqueue_sample(
        &mut self,
    ) -> Result<SyntheticAnnouncementTag, SyntheticAnnouncementError> {
        if self.closed {
            return Err(SyntheticAnnouncementError::Closed);
        }
        if self.current.is_some() {
            return Err(SyntheticAnnouncementError::AlreadyQueued);
        }
        let sequence = self
            .feed
            .submit(SyntheticViewer::A, SyntheticKind::Chat)
            .await
            .map_err(|_| SyntheticAnnouncementError::QueueFailed)?;
        let tag = SyntheticAnnouncementTag {
            session_id: self.feed.history_stats().session_id,
            event_id: fixture_event_id(sequence),
        };
        self.current = Some(tag.clone());
        self.deadline = Some(Instant::now() + RECEIPT_DEADLINE);
        Ok(tag)
    }

    fn validate_tag(
        &self,
        tag: &SyntheticAnnouncementTag,
    ) -> Result<(), SyntheticAnnouncementError> {
        if self.closed {
            return Err(SyntheticAnnouncementError::Closed);
        }
        if self.current.as_ref() != Some(tag) {
            return Err(SyntheticAnnouncementError::StaleTag);
        }
        Ok(())
    }

    /// Read the real archive for this announcement session, not a second
    /// display-only feed. Once stopped, even previously valid tags are rejected.
    pub fn history_page(
        &self,
        tag: &SyntheticAnnouncementTag,
        before: Option<u64>,
        limit: usize,
    ) -> Result<HistoryPage, SyntheticAnnouncementError> {
        self.validate_tag(tag)?;
        self.feed
            .history_page(tag.session_id(), before, limit, None)
            .map_err(|_| SyntheticAnnouncementError::HistoryUnavailable)
    }

    /// Await exact event/queue/PCM correlation without polling. The caller
    /// can drop this wait on cancellation and then stop the owned preview.
    pub async fn wait_receipt(
        &self,
        tag: &SyntheticAnnouncementTag,
    ) -> Result<SyntheticAnnouncementReceipt, SyntheticAnnouncementError> {
        self.validate_tag(tag)?;
        let fixture = self
            .memory
            .as_ref()
            .ok_or(SyntheticAnnouncementError::Closed)?;
        let deadline = self.deadline.expect("a queued event has a deadline");
        if Instant::now() >= deadline {
            return Err(SyntheticAnnouncementError::ReceiptTimeout);
        }
        let mut live = self.feed.subscribe();
        let mut memory = fixture.subscribe();
        let mut queue = fixture.scheduler().state();
        timeout_at(deadline, async {
            loop {
                if Instant::now() >= deadline {
                    return Err(SyntheticAnnouncementError::ReceiptTimeout);
                }
                let job = {
                    let frame = live.borrow_and_update();
                    if !frame.running {
                        return Err(SyntheticAnnouncementError::Closed);
                    }
                    frame
                        .recent_results
                        .iter()
                        .find(|result| {
                            result.event.platform_event_id.as_deref() == Some(tag.event_id())
                        })
                        .map(|result| match result.outcome {
                            LiveEventOutcome::Enqueued { job_id } => Ok(job_id),
                            _ => Err(SyntheticAnnouncementError::PlaybackFailed),
                        })
                        .transpose()?
                };
                let terminal = queue
                    .borrow_and_update()
                    .history
                    .iter()
                    .find(|record| Some(record.id) == job)
                    .map(|record| record.state);
                if terminal.is_some_and(|state| state != JobState::Played) {
                    return Err(SyntheticAnnouncementError::PlaybackFailed);
                }
                {
                    let frame = memory.borrow_and_update();
                    if let Some(job_id) = job
                        && let Some(receipt) = frame.recent.iter().find(|receipt| {
                            receipt.event_id == tag.event_id() || receipt.job_id == job_id
                        })
                    {
                        let verified = verify_receipt(tag, job_id, receipt)?;
                        // The verifying executor reports PCM just before
                        // returning. Wait for the scheduler to record its
                        // actual completion too, rather than beating a stop.
                        if terminal == Some(JobState::Played) {
                            return Ok(verified);
                        }
                    }
                }
                tokio::select! {
                    changed = live.changed() => changed.map_err(|_| SyntheticAnnouncementError::Closed)?,
                    changed = memory.changed() => changed.map_err(|_| SyntheticAnnouncementError::Closed)?,
                    changed = queue.changed() => changed.map_err(|_| SyntheticAnnouncementError::Closed)?,
                }
            }
        })
        .await
        .map_err(|_| SyntheticAnnouncementError::ReceiptTimeout)?
    }

    /// Explicitly cancel and drain in dependency order: no more submissions,
    /// then no more playback jobs, local socket, or profile/fixture resources.
    pub async fn stop(&mut self) -> Result<(), SyntheticAnnouncementError> {
        self.closed = true;
        self.current = None;
        self.deadline = None;
        let ended = self.feed.stop().await.is_ok();
        // Keep the provider join and callback fence owned across a canceled
        // wait. Release fixture resources only after shutdown is acknowledged.
        let drained = match self.memory.as_mut() {
            Some(memory) => memory.stop().await.is_ok(),
            None => true,
        };
        if drained {
            self.memory = None;
        }
        if ended && drained {
            Ok(())
        } else {
            Err(SyntheticAnnouncementError::CleanupFailed)
        }
    }
}

fn verify_receipt(
    tag: &SyntheticAnnouncementTag,
    job_id: u64,
    receipt: &AnnouncementReceipt,
) -> Result<SyntheticAnnouncementReceipt, SyntheticAnnouncementError> {
    if receipt.event_id != tag.event_id()
        || receipt.job_id != job_id
        || receipt.outcome != AnnouncementOutcome::Played
        || !receipt.pcm_verified
        || receipt.frames != FIXTURE_FRAMES
    {
        return Err(SyntheticAnnouncementError::PlaybackFailed);
    }
    Ok(SyntheticAnnouncementReceipt {
        tag: tag.clone(),
        job_id,
        text: receipt.text.clone(),
        frames: receipt.frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::synthetic::SyntheticError;
    use crate::model::EventKind;
    use tokio::time::timeout;

    #[test]
    fn receipts_must_match_the_exact_event_job_and_verified_pcm() {
        let tag = SyntheticAnnouncementTag {
            session_id: "fixture-session".into(),
            event_id: "synthetic-1".into(),
        };
        let mut raw = AnnouncementReceipt {
            event_id: tag.event_id.clone(),
            job_id: 7,
            text: "synthetic".into(),
            frames: 480,
            pcm_verified: true,
            outcome: AnnouncementOutcome::Played,
        };
        assert_eq!(verify_receipt(&tag, 7, &raw).unwrap().job_id, 7);
        assert_eq!(
            verify_receipt(&tag, 8, &raw),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
        raw.event_id = "synthetic-2".into();
        assert_eq!(
            verify_receipt(&tag, 7, &raw),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
        raw.event_id = tag.event_id.clone();
        raw.pcm_verified = false;
        assert_eq!(
            verify_receipt(&tag, 7, &raw),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
        raw.pcm_verified = true;
        raw.frames -= 1;
        assert_eq!(
            verify_receipt(&tag, 7, &raw),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
        raw.frames = 480;
        raw.outcome = AnnouncementOutcome::Cancelled;
        assert_eq!(
            verify_receipt(&tag, 7, &raw),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
    }

    #[tokio::test]
    async fn queue_receipt_and_history_use_the_same_owned_session_and_reject_stale_tags() {
        let mut first = SyntheticAnnouncementPreview::start().await.unwrap();
        let old = first.enqueue_sample().await.unwrap();
        assert_eq!(
            first.enqueue_sample().await,
            Err(SyntheticAnnouncementError::AlreadyQueued)
        );
        let receipt = first.wait_receipt(&old).await.unwrap();
        assert_eq!(&receipt.tag, &old);
        assert_ne!(receipt.job_id, 0);
        assert_eq!(receipt.frames, 480);
        assert_eq!(receipt.text, "测试播报：合成样例 1");
        assert_eq!(first.feed.snapshot().enqueued, 1);
        let memory = first.memory.as_ref().unwrap();
        assert_eq!(memory.subscribe().borrow().recent.len(), 1);
        let queue = memory.scheduler().state();
        let queue = queue.borrow();
        assert_eq!(queue.history.len(), 1);
        assert_eq!(queue.history[0].id, receipt.job_id);
        assert_eq!(queue.history[0].state, JobState::Played);
        drop(queue);
        let history = first.history_page(&old, None, 5).unwrap();
        assert_eq!(history.stats.session_id, old.session_id());
        assert_eq!(history.stats.messages, 1);
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.items[0].sequence, 1);
        let event = &history.items[0].event;
        assert_eq!(event.kind, EventKind::Danmaku);
        assert_eq!(
            (event.user_id, event.user_name.as_str()),
            (Some(1), "合成观众甲")
        );
        assert_eq!(event.message, "合成样例 1");
        assert_eq!(
            history.items[0].event.platform_event_id.as_deref(),
            Some(old.event_id())
        );
        first.stop().await.unwrap();
        assert!(first.memory.is_none());
        assert_eq!(
            first.wait_receipt(&old).await,
            Err(SyntheticAnnouncementError::Closed)
        );
        assert!(matches!(
            first.history_page(&old, None, 1),
            Err(SyntheticAnnouncementError::Closed)
        ));
        assert_eq!(
            first
                .feed
                .submit(SyntheticViewer::A, SyntheticKind::Chat)
                .await,
            Err(SyntheticError::Closed)
        );

        let mut next = SyntheticAnnouncementPreview::start().await.unwrap();
        assert_eq!(
            next.wait_receipt(&old).await,
            Err(SyntheticAnnouncementError::StaleTag)
        );
        let current = next.enqueue_sample().await.unwrap();
        assert_eq!(current.event_id(), old.event_id());
        assert_ne!(current.session_id(), old.session_id());
        assert!(matches!(
            next.history_page(&old, None, 1),
            Err(SyntheticAnnouncementError::StaleTag)
        ));
        let new_receipt = next.wait_receipt(&current).await.unwrap();
        assert_eq!(new_receipt.tag, current);
        next.stop().await.unwrap();
    }

    #[tokio::test]
    async fn unconfigured_tts_leaves_the_tagged_archive_readable_without_output() {
        // Keep a loopback probe available to detect accidental requests, but
        // give the real worker a fresh profile with no connection or preset.
        let (memory, mut request_in_flight) = MemoryAnnouncement::start_held().await.unwrap();
        let fixture = AnnouncementFixture::new(memory.scheduler(), |store| {
            assert!(store.connections()?.is_empty());
            assert!(store.presets()?.is_empty());
            assert!(store.load_rules()?.events.danmaku_on);
            Ok(())
        })
        .unwrap();
        let mut preview = SyntheticAnnouncementPreview {
            feed: SyntheticFeed::start_inner(Some(fixture)).unwrap(),
            memory: Some(memory),
            current: None,
            deadline: None,
            closed: false,
        };

        let tag = preview.enqueue_sample().await.unwrap();
        assert_eq!(
            timeout(Duration::from_secs(5), preview.wait_receipt(&tag))
                .await
                .unwrap(),
            Err(SyntheticAnnouncementError::PlaybackFailed)
        );
        let snapshot = preview.feed.snapshot();
        assert!(snapshot.running);
        assert_eq!(
            (
                snapshot.received,
                snapshot.no_voice,
                snapshot.enqueued,
                snapshot.errors
            ),
            (1, 1, 0, 0)
        );
        assert_eq!(snapshot.recent_results.len(), 1);
        let processed = &snapshot.recent_results[0];
        assert_eq!(processed.outcome, LiveEventOutcome::NoVoice);
        assert_eq!(
            processed.event.platform_event_id.as_deref(),
            Some(tag.event_id())
        );
        assert_eq!(processed.event.message, "合成样例 1");

        let page = preview.history_page(&tag, None, 5).unwrap();
        assert_eq!(page.stats.session_id, tag.session_id());
        assert_eq!(page.stats.messages, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].sequence, 1);
        assert_eq!(page.items[0].event, processed.event);

        let memory = preview.memory.as_ref().unwrap();
        assert!(memory.subscribe().borrow().recent.is_empty());
        {
            let queue = memory.scheduler().state();
            let queue = queue.borrow();
            assert!(
                queue.current.is_none() && queue.pending.is_empty() && queue.history.is_empty()
            );
        }
        assert_eq!(
            request_in_flight.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        );
        timeout(Duration::from_secs(5), preview.stop())
            .await
            .unwrap()
            .unwrap();
        assert!(
            request_in_flight.await.is_err(),
            "unexpected provider request"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn dropped_stop_waiter_does_not_detach_the_loopback_provider() {
        let (memory, mut provider_probe) = MemoryAnnouncement::start_held().await.unwrap();
        let mut preview = SyntheticAnnouncementPreview::from_memory(memory)
            .await
            .unwrap();
        // Remove the first asynchronous step so the first stop reaches the
        // scheduler's StopAll acknowledgment before it yields.
        timeout(Duration::from_secs(5), preview.feed.stop())
            .await
            .unwrap()
            .unwrap();
        let mut first = Box::pin(preview.stop());
        assert!(futures_util::poll!(&mut first).is_pending());
        drop(first);
        // Neither scheduler nor provider can run between these polls on the
        // current-thread runtime. A canceled token is not a provider join.
        assert_eq!(
            provider_probe.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        );
        let mut second = Box::pin(preview.stop());
        assert!(
            futures_util::poll!(&mut second).is_pending(),
            "cleanup acknowledged while the provider was still alive"
        );
        timeout(Duration::from_secs(5), second)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            provider_probe.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        );
        assert!(preview.memory.is_none());
        preview.stop().await.unwrap();
    }

    #[tokio::test]
    async fn stops_a_proven_in_flight_request_before_a_fresh_session() {
        let (memory, request_in_flight) = MemoryAnnouncement::start_held().await.unwrap();
        let mut held = SyntheticAnnouncementPreview::from_memory(memory)
            .await
            .unwrap();
        let old = held.enqueue_sample().await.unwrap();
        timeout(Duration::from_secs(5), request_in_flight)
            .await
            .expect("the fake provider never received the exact job")
            .unwrap();
        let old_job = {
            let mut updates = held.feed.subscribe();
            let result = timeout(
                Duration::from_secs(5),
                updates.wait_for(|snapshot| snapshot.enqueued == 1),
            )
            .await
            .unwrap()
            .unwrap();
            let LiveEventOutcome::Enqueued { job_id } = result.recent_results[0].outcome else {
                panic!("held request has no accepted job");
            };
            job_id
        };
        // The harness deliberately has not returned any PCM. A completed
        // receipt here would be false, regardless of task scheduling speed.
        assert!(
            timeout(Duration::from_millis(30), held.wait_receipt(&old))
                .await
                .is_err()
        );
        held.deadline = Some(Instant::now());
        assert_eq!(
            held.wait_receipt(&old).await,
            Err(SyntheticAnnouncementError::ReceiptTimeout)
        );
        timeout(Duration::from_secs(5), held.stop())
            .await
            .expect("stopping the held local request did not drain")
            .unwrap();
        assert_eq!(
            held.wait_receipt(&old).await,
            Err(SyntheticAnnouncementError::Closed)
        );
        assert!(matches!(
            held.history_page(&old, None, 1),
            Err(SyntheticAnnouncementError::Closed)
        ));

        let mut fresh = SyntheticAnnouncementPreview::start().await.unwrap();
        assert_eq!(
            fresh.wait_receipt(&old).await,
            Err(SyntheticAnnouncementError::StaleTag)
        );
        let current = fresh.enqueue_sample().await.unwrap();
        let receipt = fresh.wait_receipt(&current).await.unwrap();
        assert_ne!(receipt.tag.session_id(), old.session_id());
        assert_eq!(receipt.tag.event_id(), old.event_id());
        assert_eq!(receipt.job_id, old_job); // Dedicated schedulers can recycle job IDs.
        fresh.stop().await.unwrap();
    }
}
