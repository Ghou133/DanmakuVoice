//! Offline QA worker. A verified mock attempt owns one transport and archive.
//! Dropping an authorization hides its output before asynchronously joining it.
use crate::{controller_login_host::RoomAuthorization, controller_transport_view::Phase};
use danmakuvoice::HistoryPage;
use danmakuvoice_engine::live::trial_transport::{TrialAction, TrialError, TrialTransport};
use eframe::egui;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

const WORK_BUDGET: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct ControllerTransportHost {
    authority: Option<RoomAuthorization>,
    current: Option<Worker>,
    retiring: Option<Worker>,
    retired_at: Option<Instant>,
    failed_to_start: bool,
    cleanup_failed: bool,
    closed: bool,
}

impl ControllerTransportHost {
    pub(crate) fn sync(&mut self, ctx: &egui::Context, authority: Option<RoomAuthorization>) {
        if self.closed {
            return;
        }
        if self.authority != authority {
            self.retire_current();
            self.authority = authority;
            self.failed_to_start = false;
        }
        if self.retiring.as_ref().is_some_and(Worker::finished)
            && let Some(mut previous) = self.retiring.take()
        {
            self.retired_at = None;
            // is_finished makes this a nonblocking join. If shutdown failed,
            // do not start another transport in this same fixture window.
            if previous.join().is_err() {
                self.cleanup_failed = true;
            }
        }
        if self.authority.is_some()
            && self.retiring.is_some()
            && let Some(retired_at) = self.retired_at
        {
            let remaining =
                (WORK_BUDGET + Duration::from_millis(100)).saturating_sub(retired_at.elapsed());
            if remaining.is_zero() {
                self.cleanup_failed = true;
            } else {
                // The old thread can request one final frame just before
                // JoinHandle reports finished. Recheck only while a new
                // verified authority is waiting, and only within the budget.
                ctx.request_repaint_after(remaining.min(Duration::from_millis(10)));
            }
        }
        if self.authority.is_some()
            && self.retiring.is_none()
            && self.current.is_none()
            && !self.failed_to_start
            && !self.cleanup_failed
        {
            match Worker::start(ctx.clone()) {
                Ok(worker) => self.current = Some(worker),
                Err(_) => self.failed_to_start = true,
            }
        }
    }

    pub(crate) fn presentation(&self) -> (Phase, Option<Arc<HistoryPage>>) {
        if self.closed {
            return (Phase::Closed, None);
        }
        if self.authority.is_none() {
            return (Phase::Unauthorized, None);
        }
        if self.failed_to_start || self.cleanup_failed {
            return (Phase::Failed, None);
        }
        self.current
            .as_ref()
            .map_or((Phase::Ready, None), Worker::presentation)
    }

    pub(crate) fn act(&mut self, ctx: &egui::Context, action: TrialAction) -> bool {
        if self.closed || self.authority.is_none() {
            return false;
        }
        let accepted = self
            .current
            .as_ref()
            .is_some_and(|worker| worker.act(action));
        if accepted {
            ctx.request_repaint();
        }
        accepted
    }

    pub(crate) fn request_close(&mut self) {
        self.closed = true;
        self.authority = None;
        self.retire_current();
    }

    pub(crate) fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.request_close();
        if let Some(worker) = self.retiring.as_mut() {
            let result = worker.wait(budget);
            if worker.thread.is_none() {
                self.retiring = None;
                self.retired_at = None;
                self.cleanup_failed |= result.is_err();
            }
            result?;
        }
        if self.cleanup_failed {
            return Err("上一个模拟接收线程未确认关闭".into());
        }
        Ok(())
    }

    fn retire_current(&mut self) {
        if let Some(mut worker) = self.current.take() {
            debug_assert!(self.retiring.is_none());
            worker.cancel();
            self.retiring = Some(worker);
            self.retired_at = Some(Instant::now());
        }
    }
}

struct Published {
    phase: Phase,
    page: Option<Arc<HistoryPage>>,
    busy: bool,
}

impl Published {
    fn new(phase: Phase, page: Option<Arc<HistoryPage>>) -> Self {
        Self {
            phase,
            page,
            busy: false,
        }
    }
}

struct Worker {
    published: Arc<Mutex<Published>>,
    tx: mpsc::Sender<TrialAction>,
    cancel: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

impl Worker {
    fn start(ctx: egui::Context) -> Result<Self, String> {
        let published = Arc::new(Mutex::new(Published::new(Phase::Connecting, None)));
        let out = published.clone();
        let (tx, rx) = mpsc::channel(1);
        let (cancel, cancelled) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("danmakuvoice-qa-room-transport".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .map_err(|_| "无法启动模拟接收线程".to_string())
                    .and_then(|runtime| runtime.block_on(run(rx, cancelled, &out, &ctx)));
                if result.is_err() {
                    fail(&out, &ctx);
                }
                ctx.request_repaint();
                result
            })
            .map_err(|_| "无法创建模拟接收线程".to_owned())?;
        Ok(Self {
            published,
            tx,
            cancel: Some(cancel),
            thread: Some(worker),
        })
    }

    fn presentation(&self) -> (Phase, Option<Arc<HistoryPage>>) {
        let state = lock(&self.published);
        if self.finished()
            && matches!(
                state.phase,
                Phase::Connecting | Phase::Connected | Phase::Reconnecting
            )
        {
            return (Phase::Failed, state.page.clone());
        }
        (state.phase, state.page.clone())
    }

    fn act(&self, action: TrialAction) -> bool {
        let mut state = lock(&self.published);
        if state.busy
            || !matches!(
                (state.phase, &action),
                (
                    Phase::Connected,
                    TrialAction::Batch | TrialAction::Disconnect
                ) | (Phase::Reconnecting, TrialAction::Reconnect)
            )
        {
            return false;
        }
        if self.tx.try_send(action).is_err() {
            return false;
        }
        state.busy = true;
        true
    }

    fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn cancel(&mut self) {
        *lock(&self.published) = Published::new(Phase::Closed, None);
        drop(self.cancel.take());
    }

    fn join(&mut self) -> Result<(), String> {
        self.thread.take().map_or(Ok(()), |worker| {
            worker
                .join()
                .map_err(|_| "模拟接收线程异常退出".to_owned())?
        })
    }

    fn wait(&mut self, budget: Duration) -> Result<(), String> {
        let began = Instant::now();
        while !self.finished() {
            let remaining = budget.saturating_sub(began.elapsed());
            if remaining.is_zero() {
                return Err("模拟接收线程关闭超时".into());
            }
            thread::sleep(remaining.min(Duration::from_millis(5)));
        }
        self.join()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn settle(
    out: &Mutex<Published>,
    phase: Phase,
    page: Option<Arc<HistoryPage>>,
    ctx: &egui::Context,
) {
    let mut current = lock(out);
    if current.phase != Phase::Closed {
        *current = Published::new(phase, page);
        drop(current);
        ctx.request_repaint();
    }
}

fn fail(out: &Mutex<Published>, ctx: &egui::Context) {
    let mut current = lock(out);
    if current.phase != Phase::Closed {
        current.phase = Phase::Failed;
        current.busy = false;
        drop(current);
        ctx.request_repaint();
    }
}

fn read_page(transport: &TrialTransport) -> Result<Arc<HistoryPage>, String> {
    let id = transport.history_stats().session_id;
    transport
        .history_page(&id, None, 64, None)
        .map(Arc::new)
        .map_err(|_| "无法读取本轮模拟历史".into())
}

async fn run(
    mut actions: mpsc::Receiver<TrialAction>,
    mut cancelled: oneshot::Receiver<()>,
    out: &Mutex<Published>,
    ctx: &egui::Context,
) -> Result<(), String> {
    let mut transport = tokio::select! {
        biased;
        _ = &mut cancelled => return Ok(()),
        result = tokio::time::timeout(WORK_BUDGET, TrialTransport::start()) => result
            .map_err(|_| "模拟接收启动超时".to_owned())?
            .map_err(|_| "模拟接收启动失败".to_owned())?,
    };
    let result: Result<(), String> = async {
        settle(out, Phase::Connected, Some(read_page(&transport)?), ctx);
        loop {
            let action = tokio::select! {
                biased;
                _ = &mut cancelled => break,
                action = actions.recv() => match action { Some(action) => action, None => break },
            };
            let phase = if matches!(&action, TrialAction::Disconnect) {
                Phase::Reconnecting
            } else {
                Phase::Connected
            };
            let update = tokio::select! {
                biased;
                _ = &mut cancelled => break,
                update = tokio::time::timeout(WORK_BUDGET, transport.update(action)) =>
                    update.map_err(|_| "模拟接收响应超时".to_owned())?,
            };
            if update == Err(TrialError::LimitReached) {
                // A capacity refusal did not mutate the archive or connection.
                let mut current = lock(out);
                current.busy = false;
                drop(current);
                ctx.request_repaint();
                continue;
            }
            update.map_err(|_| "模拟接收失败".to_owned())?;
            settle(out, phase, Some(read_page(&transport)?), ctx);
        }
        Ok(())
    }
    .await;
    let stopped = tokio::time::timeout(WORK_BUDGET, transport.stop())
        .await
        .map_err(|_| "模拟接收清理超时".to_owned())
        .and_then(|result| result.map_err(|_| "模拟接收清理失败".to_owned()));
    if result.is_err() {
        fail(out, ctx);
    }
    stopped
}

#[cfg(test)]
#[path = "controller_transport_tests.rs"]
mod tests;
