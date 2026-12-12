//! One explicit, attempt-scoped login trial. No profile or provider request
//! is opened by startup, drawing, or an idle worker.
#[cfg(feature = "native-login-trial")]
use crate::bridge::Cleanup;
#[cfg(feature = "native-login-trial")]
use danmakuvoice::NativeLoginTrial;
use danmakuvoice::{NativeAccountQr, NativeBiliQrAttempt, NativeBiliQrError, NativeBiliQrStatus};
#[cfg(feature = "native-receive-trial")]
use danmakuvoice::{
    NativeReceiveError, NativeReceivePhase, NativeReceiveTrial, NativeReceiveView,
    NativeReceiveWatch,
};
use std::{
    future::{Future, poll_fn},
    sync::{Arc, Mutex, MutexGuard},
    task::Poll,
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

#[cfg(feature = "native-receive-trial")]
#[derive(Clone)]
struct ReceiveId(Arc<()>);

#[cfg(feature = "native-receive-trial")]
impl ReceiveId {
    fn new() -> Self {
        Self(Arc::new(()))
    }

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

enum Command {
    BeginLogin(AttemptId),
    #[cfg(feature = "native-receive-trial")]
    PageTerminal {
        owner: AttemptId,
        shown: Arc<NativeReceiveView>,
        before: Option<u64>,
    },
    #[cfg(feature = "native-receive-trial")]
    BeginReceive {
        owner: AttemptId,
        epoch: ReceiveId,
    },
}

#[cfg(feature = "native-receive-trial")]
#[derive(Clone)]
pub(crate) enum ReceivePhase {
    Unavailable,
    Ready,
    Starting,
    Active(Arc<NativeReceiveView>),
    // Transport ended on its own; masked during checked stop, not user revoke.
    Settling,
    Stopping,
    Stopped,
    Terminal(Arc<NativeReceiveView>),
    NeedsVerification,
    Failed,
}

#[cfg(feature = "native-receive-trial")]
#[derive(Clone)]
pub(crate) struct ReceiveSnapshot {
    pub(crate) owner: Option<AttemptId>,
    pub(crate) phase: ReceivePhase,
}

#[cfg(feature = "native-receive-trial")]
struct ReceiveState {
    enabled: bool,
    snapshot: ReceiveSnapshot,
    epoch: Option<ReceiveId>,
    before: Option<u64>,
    published_before: Option<u64>,
}

#[cfg(feature = "native-receive-trial")]
impl ReceiveState {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            snapshot: ReceiveSnapshot {
                owner: None,
                phase: ReceivePhase::Unavailable,
            },
            epoch: None,
            before: None,
            published_before: None,
        }
    }

    fn matches(&self, owner: &AttemptId, epoch: &ReceiveId) -> bool {
        self.snapshot.owner.as_ref() == Some(owner)
            && self
                .epoch
                .as_ref()
                .is_some_and(|current| current.same(epoch))
    }

    fn busy(&self) -> bool {
        matches!(
            self.snapshot.phase,
            ReceivePhase::Starting
                | ReceivePhase::Active(_)
                | ReceivePhase::Settling
                | ReceivePhase::Stopping
        )
    }
}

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

struct Visible {
    login: Snapshot,
    #[cfg(feature = "native-receive-trial")]
    receive: ReceiveState,
}

impl std::ops::Deref for Visible {
    type Target = Snapshot;

    fn deref(&self) -> &Self::Target {
        &self.login
    }
}

impl std::ops::DerefMut for Visible {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.login
    }
}

impl Visible {
    fn can_begin_login(&self) -> bool {
        #[cfg(feature = "native-receive-trial")]
        if self.receive.busy() {
            return false;
        }
        self.phase.can_begin()
    }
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
    visible: Mutex<Visible>,
    interrupt: Notify,
}

impl Shared {
    fn new(receive_enabled: bool) -> Self {
        #[cfg(not(feature = "native-receive-trial"))]
        debug_assert!(!receive_enabled);
        Self {
            visible: Mutex::new(Visible {
                login: Snapshot {
                    owner: None,
                    phase: Phase::Idle,
                },
                #[cfg(feature = "native-receive-trial")]
                receive: ReceiveState::new(receive_enabled),
            }),
            interrupt: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Visible> {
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

#[cfg(feature = "native-receive-trial")]
impl Shared {
    fn enable_verified_receive(&self, owner: &AttemptId, wake: &impl Fn()) -> bool {
        let mut visible = self.lock();
        if !visible.receive.enabled
            || visible.owner.as_ref() != Some(owner)
            || !matches!(
                visible.phase,
                Phase::Active(NativeBiliQrStatus::OwnRoomReady { .. })
            )
            || !matches!(visible.receive.snapshot.phase, ReceivePhase::Unavailable)
        {
            return false;
        }
        visible.receive.snapshot = ReceiveSnapshot {
            owner: Some(owner.clone()),
            phase: ReceivePhase::Ready,
        };
        drop(visible);
        wake();
        true
    }

    fn owns_receive(&self, owner: &AttemptId, epoch: &ReceiveId) -> bool {
        let visible = self.lock();
        visible.owner.as_ref() == Some(owner)
            && visible.receive.matches(owner, epoch)
            && matches!(
                visible.receive.snapshot.phase,
                ReceivePhase::Starting | ReceivePhase::Active(_)
            )
    }

    fn publish_receive(
        &self,
        owner: &AttemptId,
        epoch: &ReceiveId,
        before: Option<u64>,
        view: Arc<NativeReceiveView>,
        wake: &impl Fn(),
    ) {
        let mut visible = self.lock();
        if visible.owner.as_ref() != Some(owner)
            || visible.receive.before != before
            || !visible.receive.matches(owner, epoch)
            || !matches!(
                visible.receive.snapshot.phase,
                ReceivePhase::Starting | ReceivePhase::Active(_)
            )
        {
            return;
        }
        visible.receive.snapshot.phase = ReceivePhase::Active(view);
        visible.receive.published_before = before;
        drop(visible);
        wake();
    }

    fn read_terminal_page(
        &self,
        owner: &AttemptId,
        shown: &Arc<NativeReceiveView>,
        before: Option<u64>,
        read: impl FnOnce() -> Option<danmakuvoice::NativeReceivePage>,
        wake: &impl Fn(),
    ) {
        let owns = |visible: &Visible| {
            visible.owner.as_ref() == Some(owner)
                && visible.receive.snapshot.owner.as_ref() == Some(owner)
                && visible.receive.before == before
                && matches!(&visible.receive.snapshot.phase, ReceivePhase::Terminal(view) if Arc::ptr_eq(view, shown))
        };
        if !owns(&self.lock()) {
            return;
        }
        let page = read();
        let mut visible = self.lock();
        if !owns(&visible) {
            return;
        }
        if let Some(page) = page {
            visible.receive.snapshot.phase = ReceivePhase::Terminal(Arc::new(NativeReceiveView {
                phase: NativeReceivePhase::LimitReached,
                page: Some(page),
            }));
            visible.receive.published_before = before;
        } else {
            visible.receive.before = visible.receive.published_before;
        }
        drop(visible);
        wake();
    }

    fn mask_terminal_receive(&self, owner: &AttemptId, epoch: &ReceiveId, wake: &impl Fn()) {
        let mut visible = self.lock();
        if visible.owner.as_ref() != Some(owner)
            || !visible.receive.matches(owner, epoch)
            || !matches!(
                visible.receive.snapshot.phase,
                ReceivePhase::Starting | ReceivePhase::Active(_)
            )
        {
            return;
        }
        visible.receive.snapshot.phase = ReceivePhase::Settling;
        drop(visible);
        wake();
    }

    fn finish_receive(
        &self,
        owner: &AttemptId,
        epoch: &ReceiveId,
        outcome: ReceivePhase,
        wake: &impl Fn(),
    ) {
        let mut visible = self.lock();
        if visible.owner.as_ref() != Some(owner) || !visible.receive.matches(owner, epoch) {
            return;
        }
        let outcome = if matches!(visible.receive.snapshot.phase, ReceivePhase::Stopping) {
            // Never re-publish a page after an explicit Stop, including when
            // Stop races a terminal view that has already been observed.
            if matches!(outcome, ReceivePhase::Terminal(_) | ReceivePhase::Failed) {
                ReceivePhase::NeedsVerification
            } else {
                ReceivePhase::Stopped
            }
        } else {
            outcome
        };
        visible.receive.before = None;
        visible.receive.published_before = None;
        visible.receive.epoch = None;
        visible.receive.snapshot.phase = outcome;
        drop(visible);
        wake();
    }
}

pub(crate) struct NativeLoginTrialHost {
    shared: Arc<Shared>,
    tx: Option<mpsc::Sender<Command>>,
}

/// This worker borrows the same profile as the settings bridge through its Arc.
/// It has no route to temporary trial reception.
pub(crate) struct SavedLoginWorker {
    shared: Arc<Shared>,
    rx: mpsc::Receiver<Command>,
}

impl SavedLoginWorker {
    pub(crate) async fn run(
        mut self,
        profile: Arc<danmakuvoice::OfflinePreview>,
        wake: impl Fn(),
        changed: impl Fn(),
    ) {
        while let Some(command) = self.rx.recv().await {
            #[cfg(not(feature = "native-receive-trial"))]
            let Command::BeginLogin(owner) = command;
            #[cfg(feature = "native-receive-trial")]
            let Command::BeginLogin(owner) = command else {
                continue;
            };
            if !self.shared.owns(&owner) {
                self.shared
                    .finish_cancel(&owner, NativeBiliQrStatus::Canceled, &wake);
                continue;
            }
            let login = profile.account_qr();
            match login.start() {
                Ok(ticket) => {
                    drive_attempt(&login, &owner, &ticket, &self.shared, &wake).await;
                    changed();
                }
                Err(_) => {
                    self.shared.publish(&owner, Phase::Unavailable, &wake);
                    self.shared
                        .finish_cancel(&owner, NativeBiliQrStatus::Canceled, &wake);
                }
            }
        }
    }
}

impl NativeLoginTrialHost {
    pub(crate) fn saved() -> (Self, SavedLoginWorker) {
        let shared = Arc::new(Shared::new(false));
        let (tx, rx) = mpsc::channel(1);
        (
            Self {
                shared: shared.clone(),
                tx: Some(tx),
            },
            SavedLoginWorker { shared, rx },
        )
    }

    #[cfg(feature = "native-login-trial")]
    pub(crate) fn open(
        wake: impl Fn() + Send + Sync + 'static,
        cleanup: Cleanup,
    ) -> Result<Self, String> {
        Self::open_internal(wake, cleanup, false)
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn open_receive(
        wake: impl Fn() + Send + Sync + 'static,
        cleanup: Cleanup,
    ) -> Result<Self, String> {
        Self::open_internal(wake, cleanup, true)
    }

    #[cfg(feature = "native-login-trial")]
    fn open_internal(
        wake: impl Fn() + Send + Sync + 'static,
        cleanup: Cleanup,
        receive_enabled: bool,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared::new(receive_enabled));
        let (tx, rx) = mpsc::channel(1);
        let state = shared.clone();
        let reporter = cleanup.clone();
        let worker = std::thread::Builder::new()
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
                        #[cfg(feature = "native-receive-trial")]
                        {
                            visible.receive = ReceiveState::new(visible.receive.enabled);
                        }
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
        if !visible.can_begin_login() {
            return false;
        }
        let owner = AttemptId::new();
        match tx.try_send(Command::BeginLogin(owner.clone())) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => return false,
            Err(mpsc::error::TrySendError::Closed(_)) => {
                visible.owner = None;
                visible.phase = Phase::Unavailable;
                return false;
            }
        }
        visible.owner = Some(owner);
        visible.phase = Phase::Opening;
        #[cfg(feature = "native-receive-trial")]
        {
            visible.receive = ReceiveState::new(visible.receive.enabled);
        }
        true
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn can_begin_login(&self) -> bool {
        self.tx.is_some() && self.shared.lock().can_begin_login()
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn receive_snapshot(&self) -> Option<ReceiveSnapshot> {
        let visible = self.shared.lock();
        visible
            .receive
            .enabled
            .then(|| visible.receive.snapshot.clone())
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn begin_receive(&self, owner: &AttemptId) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        let mut visible = self.shared.lock();
        if visible.owner.as_ref() != Some(owner)
            || !matches!(
                visible.phase,
                Phase::Active(NativeBiliQrStatus::OwnRoomReady { .. })
            )
            || !visible.receive.enabled
            || visible.receive.snapshot.owner.as_ref() != Some(owner)
            || !matches!(
                visible.receive.snapshot.phase,
                ReceivePhase::Ready | ReceivePhase::Stopped
            )
        {
            return false;
        }
        let epoch = ReceiveId::new();
        if tx
            .try_send(Command::BeginReceive {
                owner: owner.clone(),
                epoch: epoch.clone(),
            })
            .is_err()
        {
            return false;
        }
        visible.receive.epoch = Some(epoch);
        visible.receive.before = None;
        visible.receive.published_before = None;
        visible.receive.snapshot.phase = ReceivePhase::Starting;
        true
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn page_receive(
        &self,
        owner: &AttemptId,
        displayed: &NativeReceiveView,
        older: bool,
    ) -> bool {
        let mut visible = self.shared.lock();
        if visible.owner.as_ref() != Some(owner)
            || visible.receive.snapshot.owner.as_ref() != Some(owner)
            || visible.receive.before != visible.receive.published_before
        {
            return false;
        }
        let (current, terminal) = match &visible.receive.snapshot.phase {
            ReceivePhase::Active(view) => (view, false),
            ReceivePhase::Terminal(view) if view.phase == NativeReceivePhase::LimitReached => {
                (view, true)
            }
            _ => return false,
        };
        if !std::ptr::eq(current.as_ref(), displayed) {
            return false;
        }
        let Some(page) = &current.page else {
            return false;
        };
        let before = if older {
            let Some(last) = page.rows.last().filter(|row| row.sequence > 1) else {
                return false;
            };
            Some(last.sequence)
        } else {
            None
        };
        if before == visible.receive.before {
            return false;
        }
        if terminal
            && self.tx.as_ref().is_none_or(|tx| {
                tx.try_send(Command::PageTerminal {
                    owner: owner.clone(),
                    shown: current.clone(),
                    before,
                })
                .is_err()
            })
        {
            return false;
        }
        visible.receive.before = before;
        drop(visible);
        if terminal {
            return true;
        }
        self.shared.interrupt.notify_one();
        true
    }

    #[cfg(feature = "native-receive-trial")]
    pub(crate) fn stop_receive(&self, owner: &AttemptId) -> bool {
        let mut visible = self.shared.lock();
        if visible.owner.as_ref() != Some(owner)
            || visible.receive.snapshot.owner.as_ref() != Some(owner)
            || !matches!(
                visible.receive.snapshot.phase,
                ReceivePhase::Starting | ReceivePhase::Active(_) | ReceivePhase::Settling
            )
        {
            return false;
        }
        // Revocation does not wait behind a full Start queue or transport
        // await. Keep the identity only so the worker can finish its join.
        visible.receive.snapshot.phase = ReceivePhase::Stopping;
        drop(visible);
        self.shared.interrupt.notify_one();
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

    pub(crate) fn dismiss(&self) {
        let mut state = self.shared.lock();
        if state.owner.take().is_some() {
            state.phase = Phase::Idle;
            drop(state);
            self.shared.interrupt.notify_one();
        }
    }

    pub(crate) fn request_close(&mut self) {
        {
            let mut visible = self.shared.lock();
            visible.owner = None;
            visible.phase = Phase::Closed;
            #[cfg(feature = "native-receive-trial")]
            {
                visible.receive = ReceiveState::new(visible.receive.enabled);
            }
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

#[cfg(feature = "native-login-trial")]
async fn run(
    mut rx: mpsc::Receiver<Command>,
    shared: &Shared,
    wake: &impl Fn(),
) -> Result<(), &'static str> {
    let mut trial: Option<NativeLoginTrial> = None;
    #[cfg(feature = "native-receive-trial")]
    let mut verified: Option<(AttemptId, NativeBiliQrAttempt)> = None;
    #[cfg(feature = "native-receive-trial")]
    let mut sealed: Option<(AttemptId, danmakuvoice::NativeSealedHistory)> = None;
    let run_result: Result<(), &'static str> = async {
        while let Some(command) = rx.recv().await {
            let owner = match command {
                Command::BeginLogin(owner) => owner,
                #[cfg(feature = "native-receive-trial")]
                Command::PageTerminal {owner, shown, before} => {
                    if let Some((authorized, archive)) = &sealed && authorized == &owner {
                        shared.read_terminal_page(&owner, &shown, before, || archive.page(before), wake);
                    }
                    continue;
                }
                #[cfg(feature = "native-receive-trial")]
                Command::BeginReceive { owner, epoch } => {
                    if !shared.owns_receive(&owner, &epoch) {
                        shared.finish_receive(&owner, &epoch, ReceivePhase::Stopped, wake);
                        continue;
                    }
                    let ticket = verified
                        .as_ref()
                        .and_then(|(current, ticket)| (current == &owner).then_some(ticket));
                    if let (Some(trial), Some(ticket)) = (trial.as_mut(), ticket) {
                        match trial.authorize_receive(ticket) {
                            Ok(mut work) => {
                                drive_receive_with(&mut work, &owner, &epoch, shared, wake).await?;
                                if matches!(shared.lock().receive.snapshot.phase, ReceivePhase::Terminal(ref view) if view.phase == NativeReceivePhase::LimitReached) {
                                    sealed = work.take_sealed_history().map(|archive| (owner.clone(), archive));
                                }
                            }
                            Err(_) => {
                                shared.finish_receive(&owner, &epoch, ReceivePhase::Failed, wake)
                            }
                        }
                    } else {
                        shared.finish_receive(&owner, &epoch, ReceivePhase::Failed, wake);
                    }
                    continue;
                }
            };
            #[cfg(feature = "native-receive-trial")]
            {
                sealed = None;
                verified = None;
            }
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
                Ok(ticket) => {
                    drive_attempt(&trial.account_qr(), &owner, &ticket, shared, wake).await;
                    #[cfg(feature = "native-receive-trial")]
                    if matches!(
                        trial.status(&ticket),
                        Some(NativeBiliQrStatus::OwnRoomReady { .. })
                    ) && shared.enable_verified_receive(&owner, wake)
                    {
                        verified = Some((owner.clone(), ticket));
                    }
                }
                Err(_) => {
                    shared.publish(&owner, Phase::Unavailable, wake);
                    shared.finish_cancel(&owner, NativeBiliQrStatus::Canceled, wake);
                }
            }
        }
        Ok(())
    }
    .await;
    let profile_result = trial.map_or(Ok(()), |trial| {
        trial
            .close()
            .map_err(|_| "Could not remove the temporary native sign-in trial profile")
    });
    run_result.and(profile_result)
}

#[cfg(feature = "native-receive-trial")]
trait ReceiveUpdates {
    fn is_closed(&self) -> bool;
    async fn changed(&mut self) -> bool;
}

#[cfg(feature = "native-receive-trial")]
impl ReceiveUpdates for NativeReceiveWatch {
    fn is_closed(&self) -> bool {
        NativeReceiveWatch::is_closed(self)
    }

    async fn changed(&mut self) -> bool {
        NativeReceiveWatch::changed(self).await
    }
}

#[cfg(feature = "native-receive-trial")]
trait ReceiveWork {
    type Updates: ReceiveUpdates;
    async fn start(&mut self) -> Result<(), NativeReceiveError>;
    fn watch(&self) -> Option<Self::Updates>;
    fn view_before(&self, before: Option<u64>) -> NativeReceiveView;
    async fn stop(&mut self) -> Result<(), NativeReceiveError>;
}

#[cfg(feature = "native-receive-trial")]
impl ReceiveWork for NativeReceiveTrial<'_> {
    type Updates = NativeReceiveWatch;

    async fn start(&mut self) -> Result<(), NativeReceiveError> {
        NativeReceiveTrial::start(self).await
    }

    fn watch(&self) -> Option<Self::Updates> {
        NativeReceiveTrial::watch(self)
    }

    fn view_before(&self, before: Option<u64>) -> NativeReceiveView {
        NativeReceiveTrial::view_before(self, before)
    }

    async fn stop(&mut self) -> Result<(), NativeReceiveError> {
        NativeReceiveTrial::stop(self).await
    }
}

#[cfg(feature = "native-receive-trial")]
async fn drive_receive_with(
    work: &mut impl ReceiveWork,
    owner: &AttemptId,
    epoch: &ReceiveId,
    shared: &Shared,
    wake: &impl Fn(),
) -> Result<(), &'static str> {
    let start = {
        let future = work.start();
        tokio::pin!(future);
        loop {
            if !shared.owns_receive(owner, epoch) {
                break None;
            }
            let result = tokio::select! {
                biased;
                _ = shared.interrupt.notified() => continue,
                result = poll_fn(|cx| {
                    if !shared.owns_receive(owner, epoch) {
                        return Poll::Ready(None);
                    }
                    future.as_mut().poll(cx).map(Some)
                }) => result,
            };
            break result;
        }
        // If revoked during start, only its waiter is abandoned. The
        // facade retains the controller, which is always stopped below.
    };
    let outcome = match start {
        None => ReceivePhase::Stopped,
        Some(Err(_)) => ReceivePhase::Failed,
        Some(Ok(())) => {
            // Subscribe before reading the projection so that a transition
            // between these operations is either read now or seen on wake.
            let mut watch = work.watch();
            loop {
                // Sample closure first. A terminal update published while a page is
                // being shaped must be read on the next watch wake, not discarded.
                let closed = watch.as_ref().is_some_and(ReceiveUpdates::is_closed);
                let before = shared.lock().receive.before;
                let view = Arc::new(work.view_before(before));
                if receive_is_terminal(view.phase) {
                    // The terminal receipt retains the most recent bounded page,
                    // independent of the live history cursor the user last read.
                    let final_view =
                        if before.is_some() && view.phase == NativeReceivePhase::LimitReached {
                            Arc::new(work.view_before(None))
                        } else {
                            view
                        };
                    break ReceivePhase::Terminal(final_view);
                }
                if closed {
                    break ReceivePhase::Failed;
                }
                if !shared.owns_receive(owner, epoch) {
                    break ReceivePhase::Stopped;
                }
                shared.publish_receive(owner, epoch, before, view, wake);
                if let Some(updates) = watch.as_mut() {
                    let changed = tokio::select! {
                        biased;
                        _ = shared.interrupt.notified() => continue,
                        changed = updates.changed() => changed,
                    };
                    if !changed {
                        let final_view = Arc::new(work.view_before(None));
                        break if receive_is_terminal(final_view.phase) {
                            ReceivePhase::Terminal(final_view)
                        } else {
                            ReceivePhase::Failed
                        };
                    }
                } else {
                    shared.interrupt.notified().await;
                }
            }
        }
    };
    if matches!(outcome, ReceivePhase::Terminal(_) | ReceivePhase::Failed) {
        // An ended or failed transport can still own a pending join. Do not leave the
        // last live page available (or paint a final cap page) during cleanup.
        // An accepted user Stop outranks this unsettled terminal outcome.
        shared.mask_terminal_receive(owner, epoch, wake);
    }
    // Do not select or timeout this future. The UI has already masked Stop
    // or Close and may not grant a successor until this actual join returns.
    work.stop()
        .await
        .map_err(|_| "Could not stop the temporary native receive trial")?;
    shared.finish_receive(owner, epoch, outcome, wake);
    Ok(())
}

#[cfg(feature = "native-receive-trial")]
fn receive_is_terminal(phase: NativeReceivePhase) -> bool {
    matches!(
        phase,
        NativeReceivePhase::RoomUnavailable
            | NativeReceivePhase::SignInExpired
            | NativeReceivePhase::LimitReached
            | NativeReceivePhase::Stopped
            | NativeReceivePhase::Failed
    )
}

#[cfg(all(test, feature = "native-receive-trial"))]
#[path = "native_receive_actor_tests.rs"]
mod receive_actor_tests;

async fn drive_attempt(
    trial: &NativeAccountQr<'_>,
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
    trial: &NativeAccountQr<'_>,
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
    use std::cell::Cell;
    #[cfg(feature = "native-login-trial")]
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::oneshot;

    fn take_login(rx: &mut mpsc::Receiver<Command>) -> AttemptId {
        match rx.try_recv().unwrap() {
            Command::BeginLogin(owner) => owner,
            #[cfg(feature = "native-receive-trial")]
            Command::BeginReceive { .. } | Command::PageTerminal { .. } => {
                panic!("expected a login command")
            }
        }
    }

    fn fixture() -> (NativeLoginTrialHost, mpsc::Receiver<Command>) {
        let (tx, rx) = mpsc::channel(1);
        (
            NativeLoginTrialHost {
                shared: Arc::new(Shared::new(false)),
                tx: Some(tx),
            },
            rx,
        )
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    #[test]
    fn ordinary_room_scan_dismisses_old_replies_and_retries_expiry() {
        use crate::bridge::{Bridge, Cleanup};
        use crate::navigation_tests::{click_settings_control, scene_frame, scene_harness};
        use danmakuvoice::preview_sounds::AuditionOutput;
        let ctx = eframe::egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let cleanup = Cleanup::default();
        let mut app = scene_harness(false);
        let mut bridge = Bridge::open_with_output(
            ctx.clone(),
            cleanup.clone(),
            false,
            AuditionOutput::Memory(danmakuvoice_engine::audio::AudioWriter::memory_fixture(
                24000, 512,
            )),
        );
        let (host, mut inbox) = fixture();
        let replies = host.shared.clone();
        bridge.login = Some(host);
        app.bridge = Some(bridge);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.first_snapshot {
            scene_frame(&mut app, &ctx, vec![]);
            assert!(Instant::now() < deadline);
        }
        // Use the title bar's ordinary settings button.
        let pos = eframe::egui::pos2(868., 22.);
        crate::navigation_tests::click_scene_at(&mut app, &ctx, pos);
        assert!(app.drawer);
        // The lake also says “直播间”. Hit the visible detail inside the
        // settings shortcut and verify its heading and primary action.
        click_settings_control(&mut app, &ctx, "登录或切换房间");
        let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
        assert!(labels.iter().any(|s| s == "未登录"), "{labels:?}");
        assert!(labels.iter().any(|s| s == "扫码登录"), "{labels:?}");
        assert!(inbox.try_recv().is_err());
        click_settings_control(&mut app, &ctx, "扫码登录");
        let first = take_login(&mut inbox);
        let pixels = Arc::new(danmakuvoice::NativeQrPixels::synthetic_placeholder());
        let expires_at = Instant::now() + Duration::from_secs(30);
        replies.publish(
            &first,
            Phase::Active(NativeBiliQrStatus::WaitingForScan {
                pixels: pixels.clone(),
                expires_at,
            }),
            &|| {},
        );
        assert!(
            scene_frame(&mut app, &ctx, vec![])
                .0
                .iter()
                .any(|s| s == "请使用哔哩哔哩手机应用扫描二维码。")
        );
        replies.publish(
            &first,
            Phase::Active(NativeBiliQrStatus::WaitingForConfirmation { pixels, expires_at }),
            &|| {},
        );
        assert!(
            scene_frame(&mut app, &ctx, vec![])
                .0
                .iter()
                .any(|s| s == "二维码已扫描。请在手机上确认登录。")
        );
        click_settings_control(&mut app, &ctx, "换一张");
        let replacement = take_login(&mut inbox);
        assert!(replacement != first);
        click_settings_control(&mut app, &ctx, "取消本次登录");
        click_settings_control(&mut app, &ctx, "扫码登录");
        let second = take_login(&mut inbox);
        replies.publish(
            &first,
            Phase::Active(NativeBiliQrStatus::OwnRoomReady { uid: 11, room: 77 }),
            &|| panic!("retired reply published"),
        );
        replies.publish(&second, Phase::Active(NativeBiliQrStatus::Expired), &|| {});
        let labels = scene_frame(&mut app, &ctx, vec![]).0;
        assert!(labels.iter().any(|s| s == "本次二维码已过期。"));
        click_settings_control(&mut app, &ctx, "换一张");
        let third = take_login(&mut inbox);
        assert!(third != second);
        replies.publish(
            &third,
            Phase::Active(NativeBiliQrStatus::AccountSavedWithoutRoom {
                uid: 22,
                reason: danmakuvoice::NativeBiliRoomFailure::Missing,
            }),
            &|| {},
        );
        let labels = scene_frame(&mut app, &ctx, vec![]).0;
        assert!(labels.iter().any(|s| s == "未找到本人房间。"));
        assert!(app.bridge.as_ref().unwrap().room_cancel.is_none());
        let back = eframe::egui::pos2(678., 87.);
        crate::navigation_tests::click_scene_at(&mut app, &ctx, back);
        let labels = scene_frame(&mut app, &ctx, vec![]).0;
        assert!(labels.iter().any(|s| s == "扫码登录"), "{labels:?}");
        assert!(
            app.bridge
                .as_ref()
                .unwrap()
                .login
                .as_ref()
                .unwrap()
                .snapshot()
                .owner
                .is_none()
        );
        click_settings_control(&mut app, &ctx, "扫码登录");
        let verified = take_login(&mut inbox);
        replies.publish(
            &verified,
            Phase::Active(NativeBiliQrStatus::OwnRoomReady { uid: 22, room: 88 }),
            &|| {},
        );
        scene_frame(&mut app, &ctx, vec![]);
        // The readback must agree with this exact attempt before returning.
        assert!(app.bridge.as_ref().unwrap().room_qr.is_some());
        let view = app.bridge.as_mut().unwrap().view.as_mut().unwrap();
        view.onboarding = crate::onboarding::OnboardingView::read(
            &serde_json::json!({
                "network_disabled":true, "onboarding_done":true, "account":{"user_id":22},
                "setup":{"mode":"account","uid":22,"room_id":88}
            }),
            None,
        )
        .unwrap();
        scene_frame(&mut app, &ctx, vec![]);
        let labels = scene_frame(&mut app, &ctx, vec![]).0;
        assert!(labels.iter().any(|s| s == "连接直播间 88"));
        let b = app.bridge.as_ref().unwrap();
        assert!(b.room_qr.is_none() && b.room_cancel.is_none() && b.room.is_none());
        drop(app);
        cleanup.finish(Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn leaving_account_settings_retires_the_old_room_receipt() {
        let (host, mut commands) = fixture();
        assert!(host.begin());
        let old = take_login(&mut commands);
        host.dismiss();
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        assert!(host.begin());
        let current = take_login(&mut commands);
        host.shared.publish(
            &old,
            Phase::Active(NativeBiliQrStatus::OwnRoomReady { uid: 11, room: 77 }),
            &|| panic!("dismissed account updated the settings page"),
        );
        assert!(host.snapshot().owner.as_ref() == Some(&current));
        assert!(matches!(host.snapshot().phase, Phase::Opening));
    }

    #[test]
    fn begin_is_bounded_and_old_attempt_cannot_cancel_or_publish_into_next() {
        let (host, mut rx) = fixture();
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        assert!(host.begin());
        assert!(!host.begin());
        let previous = take_login(&mut rx);
        assert!(host.cancel(&previous));
        assert!(!host.cancel(&previous));
        assert!(matches!(host.snapshot().phase, Phase::Canceling));
        assert!(!host.begin());
        host.shared
            .finish_cancel(&previous, NativeBiliQrStatus::Canceled, &|| {});
        assert!(host.begin());
        let current = take_login(&mut rx);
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
        let owner = take_login(&mut rx);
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
        let owner = take_login(&mut rx);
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
        let owner = take_login(&mut rx);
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

    #[cfg(feature = "native-login-trial")]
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
