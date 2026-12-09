//! One explicit, attempt-scoped login trial. No profile or provider request
//! is opened by startup, drawing, or an idle worker.
use crate::bridge::Cleanup;
use danmakuvoice::{NativeBiliQrAttempt, NativeBiliQrError, NativeBiliQrStatus, NativeLoginTrial};
use std::{
    future::{Future, poll_fn},
    sync::{Arc, Mutex, MutexGuard},
    task::Poll,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(125);

#[derive(Clone)]
pub(crate) struct AttemptId(Arc<()>);

impl AttemptId {
    pub(crate) fn new() -> Self {
        Self(Arc::new(()))
    }
}

impl PartialEq for AttemptId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for AttemptId {}

#[derive(Clone)]
pub(crate) enum Phase {
    Idle,
    Opening,
    Active(NativeBiliQrStatus),
    Canceling,
    Unavailable,
    Closed,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) owner: Option<AttemptId>,
    pub(crate) phase: Phase,
}

impl Phase {
    fn can_begin(&self) -> bool {
        match self {
            Self::Idle | Self::Unavailable => true,
            Self::Active(status) => terminal(status),
            _ => false,
        }
    }
}

struct Shared {
    visible: Mutex<Snapshot>,
    interrupt: Notify,
}

impl Shared {
    fn new() -> Self {
        Self {
            visible: Mutex::new(Snapshot {
                owner: None,
                phase: Phase::Idle,
            }),
            interrupt: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Snapshot> {
        self.visible.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn owns(&self, owner: &AttemptId) -> bool {
        let visible = self.lock();
        visible.owner.as_ref() == Some(owner)
            && !matches!(visible.phase, Phase::Canceling | Phase::Closed)
    }

    fn publish(&self, owner: &AttemptId, phase: Phase, wake: &impl Fn()) {
        let mut visible = self.lock();
        if visible.owner.as_ref() != Some(owner)
            || matches!(visible.phase, Phase::Canceling | Phase::Closed)
            || same_phase(&visible.phase, &phase)
        {
            return;
        }
        visible.phase = phase;
        drop(visible);
        wake();
    }

    fn finish_cancel(&self, owner: &AttemptId, status: NativeBiliQrStatus, wake: &impl Fn()) {
        let mut visible = self.lock();
        if visible.owner.as_ref() == Some(owner) && matches!(visible.phase, Phase::Canceling) {
            visible.phase = Phase::Active(status);
            drop(visible);
            wake();
        }
    }
}

pub(crate) struct NativeLoginTrialHost {
    shared: Arc<Shared>,
    tx: Option<mpsc::Sender<AttemptId>>,
}

impl NativeLoginTrialHost {
    pub(crate) fn open(
        wake: impl Fn() + Send + Sync + 'static,
        cleanup: Cleanup,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared::new());
        let (tx, rx) = mpsc::channel(1);
        let state = shared.clone();
        let reporter = cleanup.clone();
        let worker = thread::Builder::new()
            .name("danmakuvoice-native-login-trial".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "Could not initialize the native sign-in trial worker")
                    .and_then(|rt| rt.block_on(run(rx, &state, &wake)));
                if let Err(message) = result {
                    reporter.report_failure(message);
                    let mut visible = state.lock();
                    if !matches!(visible.phase, Phase::Closed) {
                        visible.phase = Phase::Unavailable;
                        drop(visible);
                        wake();
                    }
                }
            })
            .map_err(|_| "Could not start the native sign-in trial worker".to_owned())?;
        cleanup.register(worker)?;
        Ok(Self {
            shared,
            tx: Some(tx),
        })
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let shared = self.shared.lock();
        let phase = match &shared.phase {
            // A renderer never receives expired pixels even if the actor
            // wakes later because the UI and worker were preempted.
            Phase::Active(status) if deadline(status).is_some_and(|at| Instant::now() >= at) => {
                Phase::Active(NativeBiliQrStatus::AwaitingConfirmationResult)
            }
            current => current.clone(),
        };
        Snapshot {
            owner: shared.owner.clone(),
            phase,
        }
    }

    pub(crate) fn begin(&self) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        let mut visible = self.shared.lock();
        if !visible.phase.can_begin() {
            return false;
        }
        let owner = AttemptId::new();
        if tx.try_send(owner.clone()).is_err() {
            visible.owner = None;
            visible.phase = Phase::Unavailable;
            return false;
        }
        visible.owner = Some(owner);
        visible.phase = Phase::Opening;
        true
    }

    pub(crate) fn cancel(&self, owner: &AttemptId) -> bool {
        let mut visible = self.shared.lock();
        if visible.owner.as_ref() != Some(owner)
            || visible.phase.can_begin()
            || matches!(visible.phase, Phase::Canceling | Phase::Closed)
        {
            return false;
        }
        // This cannot wait behind a provider poll or full command queue.
        // Clearing the phase also drops the shared CPU pixel ownership now.
        visible.phase = Phase::Canceling;
        drop(visible);
        self.shared.interrupt.notify_one();
        true
    }

    pub(crate) fn request_close(&mut self) {
        {
            let mut visible = self.shared.lock();
            visible.owner = None;
            visible.phase = Phase::Closed;
        }
        drop(self.tx.take());
        self.shared.interrupt.notify_one();
    }
}

impl Drop for NativeLoginTrialHost {
    fn drop(&mut self) {
        self.request_close();
    }
}

async fn run(
    mut rx: mpsc::Receiver<AttemptId>,
    shared: &Shared,
    wake: &impl Fn(),
) -> Result<(), &'static str> {
    let mut trial = None;
    while let Some(owner) = rx.recv().await {
        if !shared.owns(&owner) {
            shared.finish_cancel(&owner, NativeBiliQrStatus::Canceled, wake);
            continue;
        }
        if trial.is_none() {
            match NativeLoginTrial::open() {
                Ok(open) => trial = Some(open),
                Err(_) => {
                    shared.publish(&owner, Phase::Unavailable, wake);
                    shared.finish_cancel(&owner, NativeBiliQrStatus::Canceled, wake);
                    continue;
                }
            }
        }
        if !shared.owns(&owner) {
            shared.finish_cancel(&owner, NativeBiliQrStatus::Canceled, wake);
            continue;
        }
        let trial = trial.as_ref().expect("trial has been initialized");
        match trial.start() {
            Ok(ticket) => drive_attempt(trial, &owner, &ticket, shared, wake).await,
            Err(_) => {
                shared.publish(&owner, Phase::Unavailable, wake);
                shared.finish_cancel(&owner, NativeBiliQrStatus::Canceled, wake);
            }
        }
    }
    if let Some(trial) = trial {
        trial
            .close()
            .map_err(|_| "Could not remove the temporary native sign-in trial profile")?;
    }
    Ok(())
}

async fn drive_attempt(
    trial: &NativeLoginTrial,
    owner: &AttemptId,
    ticket: &NativeBiliQrAttempt,
    shared: &Shared,
    wake: &impl Fn(),
) {
    let mut next_advance = Instant::now();
    loop {
        if !shared.owns(owner) {
            cancel_current(trial, owner, ticket, shared, wake);
            return;
        }
        let status = trial.status(ticket);
        let Some(status) = status else {
            shared.publish(owner, Phase::Unavailable, wake);
            if !shared.owns(owner) {
                cancel_current(trial, owner, ticket, shared, wake);
            }
            return;
        };
        let expires = deadline(&status);
        let finished = terminal(&status);
        shared.publish(owner, Phase::Active(status), wake);
        if finished {
            // Cancel can win the publication lock just after the final read.
            if !shared.owns(owner) {
                cancel_current(trial, owner, ticket, shared, wake);
            }
            return;
        }

        let now = Instant::now();
        if now < next_advance {
            let until = expires.map_or(next_advance, |at| at.min(next_advance));
            tokio::select! {
                biased;
                _ = shared.interrupt.notified() => {},
                _ = tokio::time::sleep_until(until.into()) => {},
            }
            continue;
        }
        // The controller also enforces its own cadence. This scheduler never
        // issues overlapping calls and can wake earlier only to retire pixels.
        let refresh = || {
            let status = trial.status(ticket)?;
            if terminal(&status) {
                return None;
            }
            let expires = deadline(&status);
            shared.publish(owner, Phase::Active(status), wake);
            expires
        };
        let result = settle_advance(trial.advance(ticket), owner, shared, refresh, || {
            trial.cancel(ticket);
        })
        .await;
        // Pace from completion, avoiding a poll just before the controller's
        // own strictly timed window opens.
        next_advance = Instant::now() + POLL_INTERVAL;
        if !shared.owns(owner) {
            cancel_current(trial, owner, ticket, shared, wake);
            return;
        }
        if !matches!(result, Some(Ok(()) | Err(NativeBiliQrError::Retryable))) {
            if let Some(status) = trial.status(ticket).filter(terminal) {
                shared.publish(owner, Phase::Active(status), wake);
            } else {
                trial.cancel(ticket);
                shared.publish(owner, Phase::Unavailable, wake);
            }
            if !shared.owns(owner) {
                cancel_current(trial, owner, ticket, shared, wake);
            }
            return;
        }
    }
}

fn cancel_current(
    trial: &NativeLoginTrial,
    owner: &AttemptId,
    ticket: &NativeBiliQrAttempt,
    shared: &Shared,
    wake: &impl Fn(),
) {
    trial.cancel(ticket);
    // Cancellation after the save barrier retains the account. In particular
    // don't replace a typed retained-account result with a pre-save Canceled.
    let status = trial
        .status(ticket)
        .filter(terminal)
        .unwrap_or(NativeBiliQrStatus::Canceled);
    shared.finish_cancel(owner, status, wake);
}

async fn settle_advance<F: Future>(
    future: F,
    owner: &AttemptId,
    shared: &Shared,
    mut refresh: impl FnMut() -> Option<Instant>,
    cancel: impl FnOnce(),
) -> Option<F::Output> {
    // A cancelled/closed command before this barrier must not start I/O.
    if !shared.owns(owner) {
        return None;
    }
    tokio::pin!(future);
    let mut dispatched = false;
    let mut expiration = refresh();
    loop {
        if !shared.owns(owner) {
            // Signal the exact ticket before draining work that already
            // started. A refresh may have revoked it before its first poll.
            cancel();
            return if dispatched { Some(future.await) } else { None };
        }
        let next = Instant::now() + PROGRESS_INTERVAL;
        let next = expiration.map_or(next, |at| at.min(next));
        let result = tokio::select! {
            biased;
            _ = shared.interrupt.notified() => continue,
            result = poll_fn(|cx| {
                if !dispatched {
                    // Decide dispatch at first poll, without holding the
                    // UI state lock while executing controller work.
                    if !shared.owns(owner) {
                        return Poll::Ready(None);
                    }
                    dispatched = true;
                }
                future.as_mut().poll(cx).map(Some)
            }) => result,
            _ = tokio::time::sleep_until(next.into()) => {
                expiration = refresh();
                continue;
            }
        };
        if result.is_none() {
            cancel();
        }
        return result;
    }
}

fn deadline(status: &NativeBiliQrStatus) -> Option<Instant> {
    match status {
        NativeBiliQrStatus::WaitingForScan { expires_at, .. }
        | NativeBiliQrStatus::WaitingForConfirmation { expires_at, .. } => Some(*expires_at),
        _ => None,
    }
}

fn terminal(status: &NativeBiliQrStatus) -> bool {
    matches!(
        status,
        NativeBiliQrStatus::OwnRoomReady { .. }
            | NativeBiliQrStatus::AccountSavedWithoutRoom { .. }
            | NativeBiliQrStatus::Expired
            | NativeBiliQrStatus::Canceled
            | NativeBiliQrStatus::Failed
    )
}

fn same_phase(a: &Phase, b: &Phase) -> bool {
    use NativeBiliQrStatus as S;
    match (a, b) {
        (Phase::Active(a), Phase::Active(b)) => match (a, b) {
            (
                S::WaitingForScan {
                    pixels: a,
                    expires_at: x,
                },
                S::WaitingForScan {
                    pixels: b,
                    expires_at: y,
                },
            )
            | (
                S::WaitingForConfirmation {
                    pixels: a,
                    expires_at: x,
                },
                S::WaitingForConfirmation {
                    pixels: b,
                    expires_at: y,
                },
            ) => x == y && Arc::ptr_eq(a, b),
            (S::AccountSavedResolvingRoom { uid: a }, S::AccountSavedResolvingRoom { uid: b }) => {
                a == b
            }
            (S::OwnRoomReady { uid: a, room: x }, S::OwnRoomReady { uid: b, room: y }) => {
                a == b && x == y
            }
            (
                S::AccountSavedWithoutRoom { uid: a, reason: x },
                S::AccountSavedWithoutRoom { uid: b, reason: y },
            ) => a == b && x == y,
            (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
        },
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        sync::atomic::{AtomicBool, Ordering},
    };
    use tokio::sync::oneshot;

    fn fixture() -> (NativeLoginTrialHost, mpsc::Receiver<AttemptId>) {
        let (tx, rx) = mpsc::channel(1);
        (
            NativeLoginTrialHost {
                shared: Arc::new(Shared::new()),
                tx: Some(tx),
            },
            rx,
        )
    }

    #[test]
    fn begin_is_bounded_and_old_attempt_cannot_cancel_or_publish_into_next() {
        let (host, mut rx) = fixture();
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        assert!(host.begin());
        assert!(!host.begin());
        let previous = rx.try_recv().unwrap();
        assert!(host.cancel(&previous));
        assert!(!host.cancel(&previous));
        assert!(matches!(host.snapshot().phase, Phase::Canceling));
        assert!(!host.begin());
        host.shared
            .finish_cancel(&previous, NativeBiliQrStatus::Canceled, &|| {});
        assert!(host.begin());
        let current = rx.try_recv().unwrap();
        assert!(current != previous);
        assert!(!host.cancel(&previous));
        host.shared.publish(&previous, Phase::Unavailable, &|| {
            panic!("stale publication")
        });
        assert!(matches!(host.snapshot().phase, Phase::Opening));
        assert!(host.snapshot().owner.as_ref() == Some(&current));
    }

    #[test]
    fn before_dispatch_cancel_never_polls_outgoing_future() {
        let (host, mut rx) = fixture();
        assert!(host.begin());
        let owner = rx.try_recv().unwrap();
        assert!(host.cancel(&owner));
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let result = settle_advance(
                    async {
                        panic!("work was polled without authorization");
                    },
                    &owner,
                    &host.shared,
                    || panic!("not authorized"),
                    || panic!("never started"),
                )
                .await;
                assert!(result.is_none());
            });
    }

    #[test]
    fn cancel_in_first_refresh_does_not_poll_outgoing_future() {
        let (host, mut rx) = fixture();
        assert!(host.begin());
        let owner = rx.try_recv().unwrap();
        let polled = Cell::new(false);
        let canceled = Cell::new(0);
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(settle_advance(
                async {
                    polled.set(true);
                    73
                },
                &owner,
                &host.shared,
                || {
                    assert!(host.cancel(&owner));
                    None
                },
                || canceled.set(canceled.get() + 1),
            ));
        assert_eq!(result, None);
        assert!(!polled.get());
        assert_eq!(canceled.get(), 1);
        assert!(matches!(host.snapshot().phase, Phase::Canceling));
    }

    #[test]
    fn out_of_band_cancel_drains_already_started_work() {
        let (host, mut rx) = fixture();
        assert!(host.begin());
        let owner = rx.try_recv().unwrap();
        let (started, ready) = oneshot::channel();
        let (released, release) = oneshot::channel();
        let settled = Cell::new(false);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let mutate = settle_advance(
                    async {
                        started.send(()).unwrap();
                        release.await.unwrap();
                        settled.set(true);
                        73
                    },
                    &owner,
                    &host.shared,
                    || None,
                    || {
                        released.send(()).unwrap();
                    },
                );
                let controls = async {
                    ready.await.unwrap();
                    assert!(host.cancel(&owner));
                    assert!(!settled.get());
                };
                let (result, ()) = tokio::join!(mutate, controls);
                assert_eq!(result, Some(73));
                assert!(settled.get());
            });
    }

    #[test]
    fn unstarted_worker_has_deterministic_post_loop_cleanup() {
        let cleaned = Cleanup::default();
        let woke = Arc::new(AtomicBool::new(false));
        let record = woke.clone();
        let mut host = NativeLoginTrialHost::open(
            move || record.store(true, Ordering::Release),
            cleaned.clone(),
        )
        .unwrap();
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        host.request_close();
        host.request_close();
        assert!(!host.begin());
        assert!(host.snapshot().owner.is_none());
        assert!(matches!(host.snapshot().phase, Phase::Closed));
        cleaned.finish(Duration::from_secs(1)).unwrap();
        assert!(!woke.load(Ordering::Acquire));
    }
}
