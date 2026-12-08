//! Explicit standalone QA session: one finite script enters the actual
//! display-only live worker and one page comes back from its private archive.
//! This owns no profile path, controller, login, TTS, user data, or external I/O.
use danmakuvoice::HistoryPage;
use danmakuvoice_engine::live::{
    LiveEventOutcome,
    synthetic::{SyntheticFeed, SyntheticKind, SyntheticViewer},
};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, time::timeout};

const SCRIPT_EVENTS: u64 = 132;
const PAGE_SIZE: usize = 64;
const INTAKE_TIMEOUT: Duration = Duration::from_secs(6);
const STOP_TIMEOUT: Duration = Duration::from_millis(500);
const SCRIPT: &[(SyntheticViewer, SyntheticKind)] = &[
    (SyntheticViewer::A, SyntheticKind::Chat),
    (SyntheticViewer::B, SyntheticKind::Gift),
    (SyntheticViewer::Guest, SyntheticKind::Highlight),
    (SyntheticViewer::A, SyntheticKind::Membership),
    (SyntheticViewer::B, SyntheticKind::Entry),
    (SyntheticViewer::Guest, SyntheticKind::Chat),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    Ready,
    Failed(String),
    Closed,
}

enum Published {
    Starting,
    Ready(Arc<HistoryPage>),
    Failed(String),
    Closed,
}

pub struct LiveFixture {
    published: Arc<Mutex<Published>>,
    stop: Option<oneshot::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl LiveFixture {
    /// Called only by the opt-in QA launcher. No event source of the regular
    /// controller is constructible here, and no periodic UI polling is needed.
    pub fn open(wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let published = Arc::new(Mutex::new(Published::Starting));
        let out = published.clone();
        let (stop, cancelled) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("danmakuvoice-qa-live-fixture".into())
            .spawn(move || {
                let result = match tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(collect(cancelled)),
                    Err(_) => Err("无法启动合成事件后台".into()),
                };
                let mut current = lock(&out);
                if matches!(*current, Published::Closed) {
                    return;
                }
                *current = match result {
                    Ok(Some(page)) => Published::Ready(Arc::new(page)),
                    Ok(None) => Published::Closed,
                    Err(error) => Published::Failed(error),
                };
                drop(current);
                wake();
            })
            .map_err(|_| "无法创建合成事件后台".to_owned())?;
        Ok(Self {
            published,
            stop: Some(stop),
            worker: Some(worker),
        })
    }

    pub fn status(&self) -> Status {
        match &*lock(&self.published) {
            Published::Starting => Status::Starting,
            Published::Ready(_) => Status::Ready,
            Published::Failed(error) => Status::Failed(error.clone()),
            Published::Closed => Status::Closed,
        }
    }

    /// One read-only page with authoritative total/session/cursor from the
    /// same archive. No re-ingestion, fabricated count or placeholder rows.
    pub fn page(&self) -> Option<Arc<HistoryPage>> {
        match &*lock(&self.published) {
            Published::Ready(page) => Some(page.clone()),
            _ => None,
        }
    }

    fn close_now(&mut self) {
        *lock(&self.published) = Published::Closed;
        // The receiver treats a dropped sender as cancellation.
        drop(self.stop.take());
    }

    /// Optional bounded reap for host/test shutdown; Drop never joins.
    pub fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.close_now();
        let started = Instant::now();
        while let Some(worker) = &self.worker {
            if worker.is_finished() {
                return self
                    .worker
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| "合成事件后台异常退出".into());
            }
            let remaining = budget.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err("合成事件后台关闭超时".into());
            }
            thread::sleep(remaining.min(Duration::from_millis(8)));
        }
        Ok(())
    }
}

impl Drop for LiveFixture {
    fn drop(&mut self) {
        self.close_now();
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|error| error.into_inner())
}

async fn collect(mut cancelled: oneshot::Receiver<()>) -> Result<Option<HistoryPage>, String> {
    let mut feed = SyntheticFeed::start().map_err(|e| e.to_string())?;
    let progress = tokio::select! {
        biased;
        _=&mut cancelled=>None,
        result=timeout(INTAKE_TIMEOUT,drive_script(&mut feed))=>Some(result),
    };
    // Keep all remaining intake private; no implicit replay after deadline.
    // If stop itself exceeded its budget, dropping the feed/runtime still
    // cancels this in-process-only worker.
    timeout(STOP_TIMEOUT, feed.stop())
        .await
        .map_err(|_| "合成事件后台未能及时停止".to_string())?
        .map_err(|e| e.to_string())?;
    let Some(progress) = progress else {
        return Ok(None);
    };
    let acknowledged = progress.map_err(|_| "未在时限内收到合成事件".to_string())??;
    let stats = feed.history_stats();
    let page = feed
        .history_page(&stats.session_id, None, PAGE_SIZE, None)
        .map_err(str::to_owned)?;
    // Our script uses only valid inputs; require the completed source event
    // to be in the published page. The exported total comes from the archive.
    if page
        .items
        .first()
        .and_then(|row| row.event.platform_event_id.as_deref())
        != Some(acknowledged.as_str())
    {
        return Err("合成事件已确认但未进入同一会话的历史".into());
    }
    Ok(Some(page))
}

async fn drive_script(feed: &mut SyntheticFeed) -> Result<String, String> {
    let mut updates = feed.subscribe();
    let mut last = 0;
    for i in 0..SCRIPT_EVENTS {
        let (viewer, kind) = SCRIPT[(i as usize) % SCRIPT.len()];
        last = feed.submit(viewer, kind).await.map_err(|e| e.to_string())?;
    }
    let acknowledged = format!("synthetic-{last}");
    loop {
        {
            let view = updates.borrow_and_update();
            if view.received == last
                && view.recent_results.last().is_some_and(|event| {
                    event.outcome == LiveEventOutcome::DisplayOnly
                        && event.event.platform_event_id.as_deref() == Some(acknowledged.as_str())
                })
            {
                return Ok(acknowledged);
            }
        }
        updates
            .changed()
            .await
            .map_err(|_| "合成事件后台在确认前退出".to_string())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::EventKind;
    use std::sync::mpsc;

    #[test]
    fn fixture_publishes_actual_archive_once_and_closes_without_a_window() {
        let (ready, wakeup) = mpsc::channel();
        let mut fixture = LiveFixture::open(move || {
            let _ = ready.send(());
        })
        .unwrap();
        wakeup.recv_timeout(Duration::from_secs(9)).unwrap();
        assert_eq!(fixture.status(), Status::Ready);
        let page = fixture.page().unwrap();
        // This exercises pagination beyond the real worker's 100 recent
        // events, without teaching the shell a parallel archive.
        assert_eq!(page.stats.messages, SCRIPT_EVENTS);
        assert_eq!(page.items.len(), PAGE_SIZE);
        assert_eq!(page.stats.unique_viewers, 2);
        assert_eq!(page.items[0].sequence, SCRIPT_EVENTS);
        assert_eq!(page.items[0].event.kind, EventKind::Danmaku);
        assert!(
            page.items
                .windows(2)
                .all(|pair| pair[0].sequence == pair[1].sequence + 1)
        );
        assert!(page.has_more);
        assert_eq!(page.before, page.items.last().map(|row| row.sequence));
        assert!(Arc::ptr_eq(&page, &fixture.page().unwrap()));

        fixture.try_close(Duration::from_secs(2)).unwrap();
        assert_eq!(fixture.status(), Status::Closed);
        assert!(fixture.page().is_none());
    }

    #[test]
    fn early_close_disallows_a_late_publication() {
        let mut fixture = LiveFixture::open(|| {}).unwrap();
        fixture.try_close(Duration::from_secs(2)).unwrap();
        assert_eq!(fixture.status(), Status::Closed);
        assert!(fixture.page().is_none());
    }
}
