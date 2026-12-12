//! Typed Bilibili QR presentation for a separately authorized Application.
//! This surface never transports a challenge key, URL, session, credentials,
//! provider-supplied diagnostic strings or raw controller generations.
use super::{Application, Controller, QrRequest, display};
use crate::NativeQrPixels;
use danmakuvoice_engine::bilibili::{BiliError, BiliSession, QrChallenge, QrPoll};
use std::{
    ops::AsyncFnOnce,
    sync::Arc,
    time::{Duration, Instant},
};

const ROOM_TIMEOUT: Duration = Duration::from_secs(10);

#[cfg(feature = "qa-native-login")]
#[path = "native_login_fixture.rs"]
mod fixture;
#[cfg(feature = "qa-native-login")]
pub use fixture::{NativeLoginFixture, NativeLoginStage};

#[cfg(feature = "native-login-trial")]
#[path = "native_login_trial.rs"]
mod trial;
#[cfg(feature = "native-login-trial")]
pub use trial::NativeLoginTrial;

#[cfg(feature = "native-receive-trial")]
#[path = "native_receive_trial.rs"]
mod receive_trial;
#[cfg(feature = "native-receive-trial")]
pub use receive_trial::{
    NativeReceiveError, NativeReceivePage, NativeReceivePhase, NativeReceiveRow,
    NativeReceiveTrial, NativeReceiveView, NativeReceiveWatch, NativeSealedHistory,
};

#[derive(Clone)]
#[must_use = "retain the ticket to observe and cancel this exact QR attempt"]
pub struct NativeBiliQrAttempt {
    generation: u64,
    authority: Arc<()>,
}

impl NativeBiliQrAttempt {
    fn matches(&self, other: &Self) -> bool {
        self.generation == other.generation && Arc::ptr_eq(&self.authority, &other.authority)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeBiliRoomFailure {
    Missing,
    LookupFailed,
    TimedOut,
    Cancelled,
}

#[derive(Clone)]
pub enum NativeBiliQrStatus {
    Preparing,
    WaitingForScan {
        pixels: Arc<NativeQrPixels>,
        expires_at: Instant,
    },
    WaitingForConfirmation {
        pixels: Arc<NativeQrPixels>,
        expires_at: Instant,
    },
    /// The QR pixels have expired, but a poll begun in time may have received
    /// confirmation and still be exchanging that confirmation ticket.
    AwaitingConfirmationResult,
    AccountSavedResolvingRoom {
        uid: u64,
    },
    OwnRoomReady {
        uid: u64,
        room: u64,
    },
    AccountSavedWithoutRoom {
        uid: u64,
        reason: NativeBiliRoomFailure,
    },
    Expired,
    Canceled,
    Failed,
}

impl NativeBiliQrStatus {
    pub(super) fn terminal(&self) -> bool {
        matches!(
            self,
            Self::Expired
                | Self::Canceled
                | Self::Failed
                | Self::OwnRoomReady { .. }
                | Self::AccountSavedWithoutRoom { .. }
        )
    }

    fn expires_at(&self) -> Option<Instant> {
        match self {
            Self::WaitingForScan { expires_at, .. }
            | Self::WaitingForConfirmation { expires_at, .. } => Some(*expires_at),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeBiliQrError {
    Unavailable,
    Stale,
    /// The initial provider poll failed before consuming the QR key.
    Retryable,
    Failed,
}

pub(super) struct NativeAttemptState {
    ticket: NativeBiliQrAttempt,
    pub(super) status: NativeBiliQrStatus,
    room_origin: Option<(Option<u64>, Option<u64>)>,
}

/// Trusted room and session data for the receive trial's internal controller.
/// Neither the host nor this module's public status can obtain the session.
#[cfg(feature = "native-receive-trial")]
pub(super) struct VerifiedNativeReceiveInputs {
    pub(super) room: u64,
    pub(super) session: BiliSession,
}

enum Advance {
    Issue,
    Poll(Arc<tokio::sync::Mutex<QrChallenge>>),
    Idle,
}

pub(super) struct RoomLookupFailure {
    pub(super) reason: NativeBiliRoomFailure,
    pub(super) legacy_message: String,
}

impl RoomLookupFailure {
    fn engine(error: BiliError) -> Self {
        Self {
            reason: if matches!(error, BiliError::NoOwnRoom) {
                NativeBiliRoomFailure::Missing
            } else {
                NativeBiliRoomFailure::LookupFailed
            },
            legacy_message: display(error),
        }
    }

    pub(super) fn timed_out() -> Self {
        Self {
            reason: NativeBiliRoomFailure::TimedOut,
            legacy_message: "查找本人直播间超时".into(),
        }
    }
}

impl Controller {
    fn native_qr_allowed(&self) -> bool {
        self.native_bili_trial_allowed()
            || (self.saved_account_qr && self.isolated_preview && self.network_disabled)
    }

    fn native_bili_trial_allowed(&self) -> bool {
        #[cfg(feature = "native-login-trial")]
        {
            self.native_login_trial && self.network_disabled && self.isolated_preview
        }
        #[cfg(not(feature = "native-login-trial"))]
        {
            false
        }
    }

    fn matching_native(&self, ticket: &NativeBiliQrAttempt) -> Option<&NativeAttemptState> {
        self.native_bili_qr.as_ref().filter(|a| {
            a.ticket.matches(ticket)
                && (ticket.generation == self.qr_generation || a.status.terminal())
        })
    }

    pub(super) fn native_qr_status_mut(
        &mut self,
        generation: u64,
    ) -> Option<&mut NativeBiliQrStatus> {
        self.native_bili_qr
            .as_mut()
            .filter(|a| a.ticket.generation == generation && generation == self.qr_generation)
            .map(|a| &mut a.status)
    }

    pub(super) fn native_qr_issued(
        &mut self,
        generation: u64,
        pixels: NativeQrPixels,
        expires_at: Instant,
    ) {
        if let Some(status) = self.native_qr_status_mut(generation) {
            *status = NativeBiliQrStatus::WaitingForScan {
                pixels: Arc::new(pixels),
                expires_at,
            };
        }
    }

    pub(super) fn native_qr_scanned(&mut self, generation: u64, scanned: bool) {
        let Some(status) = self.native_qr_status_mut(generation) else {
            return;
        };
        let (NativeBiliQrStatus::WaitingForScan { pixels, expires_at }
        | NativeBiliQrStatus::WaitingForConfirmation { pixels, expires_at }) = status
        else {
            return;
        };
        let pixels = pixels.clone();
        let expires_at = *expires_at;
        *status = if scanned {
            NativeBiliQrStatus::WaitingForConfirmation { pixels, expires_at }
        } else {
            NativeBiliQrStatus::WaitingForScan { pixels, expires_at }
        };
    }

    pub(super) fn native_qr_expired(&mut self, generation: u64) {
        if let Some(status) = self.native_qr_status_mut(generation) {
            *status = NativeBiliQrStatus::Expired;
        }
    }

    pub(super) fn native_qr_account_saved(
        &mut self,
        generation: u64,
        uid: u64,
        room_origin: (Option<u64>, Option<u64>),
    ) {
        if let Some(slot) = self
            .native_bili_qr
            .as_mut()
            .filter(|a| a.ticket.generation == generation && generation == self.qr_generation)
        {
            slot.status = NativeBiliQrStatus::AccountSavedResolvingRoom { uid };
            slot.room_origin = Some(room_origin);
        }
    }

    pub(super) fn native_qr_room_current(&self, generation: u64) -> Result<bool, String> {
        let Some(slot) = self.native_bili_qr.as_ref().filter(|a| {
            a.ticket.generation == generation
                && generation == self.qr_generation
                && matches!(
                    a.status,
                    NativeBiliQrStatus::AccountSavedResolvingRoom { .. }
                )
        }) else {
            return Ok(false);
        };
        let current = (
            self.store.load_live_settings().map_err(display)?.room_id,
            self.prefs.broadcaster_uid,
        );
        Ok(slot.room_origin == Some(current))
    }

    pub(super) fn native_qr_room_ready(&mut self, generation: u64, uid: u64, room: u64) {
        if let Some(status @ NativeBiliQrStatus::AccountSavedResolvingRoom { .. }) =
            self.native_qr_status_mut(generation)
        {
            *status = NativeBiliQrStatus::OwnRoomReady { uid, room };
        }
    }

    pub(super) fn native_qr_room_failed(&mut self, generation: u64, reason: NativeBiliRoomFailure) {
        if let Some(status @ NativeBiliQrStatus::AccountSavedResolvingRoom { .. }) =
            self.native_qr_status_mut(generation)
            && let NativeBiliQrStatus::AccountSavedResolvingRoom { uid } = *status
        {
            *status = NativeBiliQrStatus::AccountSavedWithoutRoom { uid, reason };
        }
    }

    pub(super) fn finish_native_error(
        &mut self,
        generation: u64,
        room_reason: NativeBiliRoomFailure,
    ) {
        self.native_qr_room_failed(generation, room_reason);
        if let Some(status) = self.native_qr_status_mut(generation)
            && !status.terminal()
        {
            *status = NativeBiliQrStatus::Failed;
        }
    }

    // When no request is in flight, an expired image is also terminal. With
    // a request in flight, hide the pixels but let the engine enforce its
    // initial-response deadline and preserve timely ticket exchanges.
    fn expire_native_if_idle(&mut self, ticket: &NativeBiliQrAttempt) {
        if !self.qr_busy
            && self.qr_generation == ticket.generation
            && self
                .matching_native(ticket)
                .and_then(|slot| slot.status.expires_at())
                .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.native_qr_expired(ticket.generation);
            self.qr.status = "expired";
            self.qr.image_data_url = None;
            self.bili_qr = None;
        }
    }
}

impl Application {
    /// Reserve a capability without doing I/O. The usual offline preview
    /// cannot reserve, and only advance can start an authorized request.
    pub fn start_native_bili_qr(&self) -> Result<NativeBiliQrAttempt, NativeBiliQrError> {
        self.reserve_native_bili_qr(false)
    }

    fn reserve_native_bili_qr(
        &self,
        fixture: bool,
    ) -> Result<NativeBiliQrAttempt, NativeBiliQrError> {
        let mut state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
        if state.shutdown.is_cancelled()
            || (state.saved_account_qr && state.live.is_some())
            || state.reconfiguring
            || (fixture && (!state.network_disabled || state.native_qr_allowed()))
            || (!fixture && !state.native_qr_allowed())
        {
            return Err(NativeBiliQrError::Unavailable);
        }
        let (generation, _) = state.begin_qr("bilibili");
        // Begin reserves the generation, not a worker request.
        state.qr_busy = false;
        let ticket = NativeBiliQrAttempt {
            generation,
            authority: Arc::new(()),
        };
        state.native_bili_qr = Some(NativeAttemptState {
            ticket: ticket.clone(),
            status: NativeBiliQrStatus::Preparing,
            room_origin: None,
        });
        Ok(ticket)
    }

    /// Read only this ticket's data. Never return the successor's state.
    /// Treat pixel Arcs as transient: discard them on cancel, expiry,
    /// confirmation, display dismissal or attempt replacement.
    pub fn native_bili_qr_status(
        &self,
        ticket: &NativeBiliQrAttempt,
    ) -> Option<NativeBiliQrStatus> {
        let mut state = self.lock().ok()?;
        state.expire_native_if_idle(ticket);
        let slot = state.matching_native(ticket)?;
        if slot
            .status
            .expires_at()
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            Some(NativeBiliQrStatus::AwaitingConfirmationResult)
        } else {
            Some(slot.status.clone())
        }
    }

    /// Resolve inputs for a separate explicit receive action. The authority
    /// check and session read are under the same lock. Readable stale terminal
    /// statuses are not permission to start a new network operation.
    #[cfg(feature = "native-receive-trial")]
    pub(super) fn verified_native_receive_inputs(
        &self,
        ticket: &NativeBiliQrAttempt,
    ) -> Result<VerifiedNativeReceiveInputs, NativeBiliQrError> {
        let state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
        if !state.native_bili_trial_allowed()
            || state.shutdown.is_cancelled()
            || state.reconfiguring
            || state.qr_busy
        {
            return Err(NativeBiliQrError::Unavailable);
        }
        if ticket.generation != state.qr_generation || state.qr_cancel.is_cancelled() {
            return Err(NativeBiliQrError::Stale);
        }
        let slot = state
            .matching_native(ticket)
            .ok_or(NativeBiliQrError::Stale)?;
        let NativeBiliQrStatus::OwnRoomReady { uid, room } = slot.status else {
            return Err(NativeBiliQrError::Unavailable);
        };
        if uid == 0 || room == 0 || state.bili_user_id != Some(uid) {
            return Err(NativeBiliQrError::Stale);
        }
        let session = state
            .store
            .load_bili_session()
            .map_err(|_| NativeBiliQrError::Failed)?
            .filter(|session| session.user_id() == uid)
            .ok_or(NativeBiliQrError::Stale)?;
        Ok(VerifiedNativeReceiveInputs { room, session })
    }

    /// May be called while advance is awaiting HTTP/room resolution. It
    /// invalidates the controller generation under the same lock as writes.
    /// After account commit it cancels only the lookup, not the saved session.
    pub fn cancel_native_bili_qr(&self, ticket: &NativeBiliQrAttempt) -> bool {
        let Ok(mut state) = self.lock() else {
            return false;
        };
        let Some(slot) = state.matching_native(ticket) else {
            return false;
        };
        if slot.status.terminal() || ticket.generation != state.qr_generation {
            return false;
        }
        let terminal = match slot.status {
            NativeBiliQrStatus::AccountSavedResolvingRoom { uid } => {
                NativeBiliQrStatus::AccountSavedWithoutRoom {
                    uid,
                    reason: NativeBiliRoomFailure::Cancelled,
                }
            }
            _ => NativeBiliQrStatus::Canceled,
        };
        state.cancel_qr();
        state.native_bili_qr = Some(NativeAttemptState {
            ticket: ticket.clone(),
            status: terminal,
            room_origin: None,
        });
        true
    }

    /// Generate or poll this QR attempt. Redundant calls while busy or before
    /// the controller poll cadence elapsed do not start another request.
    pub async fn advance_native_bili_qr(
        &self,
        ticket: &NativeBiliQrAttempt,
    ) -> Result<(), NativeBiliQrError> {
        let (operation, cancel) = {
            let mut state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
            if !state.native_qr_allowed() || state.shutdown.is_cancelled() || state.reconfiguring {
                return Err(NativeBiliQrError::Unavailable);
            }
            state.expire_native_if_idle(ticket);
            let Some(slot) = state.matching_native(ticket) else {
                return Err(NativeBiliQrError::Stale);
            };
            let operation = match slot.status {
                NativeBiliQrStatus::Preparing if !state.qr_busy => {
                    state.qr_busy = true;
                    Advance::Issue
                }
                NativeBiliQrStatus::WaitingForScan { .. }
                | NativeBiliQrStatus::WaitingForConfirmation { .. } => {
                    match state.bili_qr.clone() {
                        Some(challenge) if state.qr_poll_ready("bilibili") => {
                            Advance::Poll(challenge)
                        }
                        _ => Advance::Idle,
                    }
                }
                _ => Advance::Idle,
            };
            (operation, state.qr_cancel.clone())
        };
        let result = match operation {
            Advance::Issue => self.run_bili_begin(ticket.generation, cancel).await,
            Advance::Poll(challenge) => {
                self.run_bili_poll(ticket.generation, cancel, challenge, Some(ROOM_TIMEOUT))
                    .await
            }
            Advance::Idle => return Ok(()),
        };
        self.finish_native_advance(ticket, result)
    }

    fn finish_native_advance(
        &self,
        ticket: &NativeBiliQrAttempt,
        result: Result<(), String>,
    ) -> Result<(), NativeBiliQrError> {
        if result.is_ok() {
            return Ok(());
        }
        let mut state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
        let Some(slot) = state.matching_native(ticket) else {
            return Err(NativeBiliQrError::Stale);
        };
        // The common poll worker cleared bili_qr if the engine consumed
        // the challenge or if this error requires a new one. Only a still
        // owned, nonterminal scan may retry at the ordinary cadence.
        if slot.status.expires_at().is_some() && state.bili_qr.is_some() {
            return Err(NativeBiliQrError::Retryable);
        }
        state.finish_native_error(ticket.generation, NativeBiliRoomFailure::LookupFailed);
        match state.matching_native(ticket).map(|a| &a.status) {
            Some(
                NativeBiliQrStatus::AccountSavedWithoutRoom { .. } | NativeBiliQrStatus::Canceled,
            ) => Ok(()),
            _ => Err(NativeBiliQrError::Failed),
        }
    }

    pub(super) async fn apply_native_bili_poll(
        &self,
        request: QrRequest,
        cancel: &tokio_util::sync::CancellationToken,
        result: Result<QrPoll, String>,
        room_timeout: Duration,
        own_room: impl AsyncFnOnce(BiliSession) -> Result<u64, BiliError>,
    ) -> Result<(), String> {
        self.apply_bili_poll_inner(
            request,
            cancel,
            result,
            Some(room_timeout),
            |session| async move { own_room(session).await.map_err(RoomLookupFailure::engine) },
        )
        .await
    }

    #[cfg(test)]
    pub(super) fn start_native_bili_qr_for_test(
        &self,
    ) -> Result<NativeBiliQrAttempt, NativeBiliQrError> {
        self.reserve_native_bili_qr(true)
    }

    #[cfg(test)]
    pub(super) fn issue_native_bili_qr_for_test(
        &self,
        ticket: &NativeBiliQrAttempt,
        expires_at: Instant,
    ) -> Result<(), NativeBiliQrError> {
        let pixels = NativeQrPixels::from_url("synthetic-only://fixture")
            .map_err(|_| NativeBiliQrError::Failed)?;
        self.issue_native_bili_qr_injected(ticket, expires_at, pixels)
    }

    #[cfg(any(test, feature = "qa-native-login"))]
    fn issue_native_bili_qr_injected(
        &self,
        ticket: &NativeBiliQrAttempt,
        expires_at: Instant,
        pixels: NativeQrPixels,
    ) -> Result<(), NativeBiliQrError> {
        let mut state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
        if !state.network_disabled || state.native_qr_allowed() || state.shutdown.is_cancelled() {
            return Err(NativeBiliQrError::Unavailable);
        }
        if !state
            .matching_native(ticket)
            .is_some_and(|slot| matches!(slot.status, NativeBiliQrStatus::Preparing))
        {
            return Err(NativeBiliQrError::Stale);
        }
        state.native_qr_issued(ticket.generation, pixels, expires_at);
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn poll_native_bili_qr_for_test(
        &self,
        ticket: &NativeBiliQrAttempt,
        poll: impl AsyncFnOnce() -> Result<QrPoll, BiliError>,
        own_room: impl AsyncFnOnce(BiliSession) -> Result<u64, BiliError>,
    ) -> Result<(), NativeBiliQrError> {
        self.poll_native_bili_qr_for_test_with_timeout(ticket, ROOM_TIMEOUT, poll, own_room)
            .await
    }

    #[cfg(test)]
    pub(super) async fn poll_native_bili_qr_for_test_with_timeout(
        &self,
        ticket: &NativeBiliQrAttempt,
        room_timeout: Duration,
        poll: impl AsyncFnOnce() -> Result<QrPoll, BiliError>,
        own_room: impl AsyncFnOnce(BiliSession) -> Result<u64, BiliError>,
    ) -> Result<(), NativeBiliQrError> {
        self.poll_native_bili_qr_injected(ticket, room_timeout, true, poll, own_room)
            .await
    }

    #[cfg(any(test, feature = "qa-native-login"))]
    async fn poll_native_bili_qr_injected(
        &self,
        ticket: &NativeBiliQrAttempt,
        room_timeout: Duration,
        respect_poll_cadence: bool,
        poll: impl AsyncFnOnce() -> Result<QrPoll, BiliError>,
        own_room: impl AsyncFnOnce(BiliSession) -> Result<u64, BiliError>,
    ) -> Result<(), NativeBiliQrError> {
        let cancel = {
            let mut state = self.lock().map_err(|_| NativeBiliQrError::Failed)?;
            if !state.network_disabled || state.native_qr_allowed() || state.shutdown.is_cancelled()
            {
                return Err(NativeBiliQrError::Unavailable);
            }
            state.expire_native_if_idle(ticket);
            let Some(slot) = state.matching_native(ticket) else {
                return Err(NativeBiliQrError::Stale);
            };
            if slot.status.expires_at().is_none() || state.qr_busy {
                return Ok(());
            }
            if !respect_poll_cadence {
                // Only the private offline fixture can advance per click.
                // Never relax the provider or normal unit-test cadence.
                state.qr_last_poll = None;
            }
            if !state.qr_poll_ready("bilibili") {
                return Ok(());
            }
            state.qr_cancel.clone()
        };
        let request = QrRequest::new(self, ticket.generation);
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(()),
            result = poll() => result.map_err(display),
        };
        let result = self
            .apply_native_bili_poll(request, &cancel, result, room_timeout, own_room)
            .await;
        self.finish_native_advance(ticket, result)
    }
}

#[cfg(all(test, feature = "native-receive-trial"))]
mod receive_authority_tests {
    use super::*;

    const FAKE_UID: u64 = 137;
    const FAKE_ROOM: u64 = 90210;

    fn invented_session(uid: u64) -> BiliSession {
        let payload = serde_json::json!({
            "user_id": uid,
            "sessdata": "synthetic-receive-authority-test",
            "bili_jct": "synthetic-local-only",
        });
        BiliSession::from_secret_payload(&serde_json::to_vec(&payload).unwrap()).unwrap()
    }

    // This does not simulate DPAPI or exercise the Windows success path.
    // On a host without it, even a valid fixture session must fail before
    // exposing an account, looking up its room, or authorizing transport.
    #[cfg(not(windows))]
    #[tokio::test]
    async fn unavailable_credential_protection_never_publishes_simulated_account() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let qr = profile.account_qr().start().unwrap();
        let (before, before_auth, before_console) = {
            let state = profile.app.lock().unwrap();
            (
                state.store.load_live_settings().unwrap(),
                state.prefs.authenticated,
                state.prefs.broadcast_console,
            )
        };
        let cancel = {
            let mut state = profile.app.lock().unwrap();
            state.native_qr_issued(
                qr.generation,
                NativeQrPixels::from_url("synthetic-only://unsupported-platform").unwrap(),
                Instant::now() + Duration::from_secs(180),
            );
            state.native_qr_scanned(qr.generation, true);
            assert!(state.qr_poll_ready("bilibili"));
            state.qr_cancel.clone()
        };
        let result = profile
            .app
            .apply_native_bili_poll(
                QrRequest::new(&profile.app, qr.generation),
                &cancel,
                Ok(QrPoll::Complete(invented_session(FAKE_UID))),
                ROOM_TIMEOUT,
                async |_| panic!("room lookup must not run on storage failure"),
            )
            .await;
        assert!(result.as_ref().is_err_and(|error| error.contains("DV-K06")));
        assert!(matches!(
            profile.app.finish_native_advance(&qr, result),
            Err(NativeBiliQrError::Failed)
        ));
        let state = profile.app.lock().unwrap();
        assert!(state.bili_user_id.is_none());
        assert!(state.store.load_bili_session().unwrap().is_none());
        assert_eq!(state.prefs.authenticated, before_auth);
        assert_eq!(state.prefs.broadcast_console, before_console);
        assert!(state.live.is_none());
        assert_eq!(state.store.load_live_settings().unwrap(), before);
        drop(state);
        assert!(profile.app.verified_native_receive_inputs(&qr).is_err());
    }

    async fn finish_invented_qr(
        app: &Application,
        ticket: &NativeBiliQrAttempt,
        own_room: Result<u64, BiliError>,
    ) {
        let cancel = {
            let mut state = app.lock().unwrap();
            state.native_qr_issued(
                ticket.generation,
                NativeQrPixels::from_url("synthetic-only://receive-authority-test").unwrap(),
                Instant::now() + Duration::from_secs(180),
            );
            state.native_qr_scanned(ticket.generation, true);
            assert!(state.qr_poll_ready("bilibili"));
            state.qr_cancel.clone()
        };
        let result = app
            .apply_native_bili_poll(
                QrRequest::new(app, ticket.generation),
                &cancel,
                Ok(QrPoll::Complete(invented_session(FAKE_UID))),
                ROOM_TIMEOUT,
                async move |_| own_room,
            )
            .await;
        app.finish_native_advance(ticket, result).unwrap();
    }

    #[tokio::test]
    async fn edited_room_retires_verified_owner_until_next_qr_and_rejects_stale_edits() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let qr = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &qr, Ok(FAKE_ROOM)).await;
        let revision = profile.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        assert!(profile.edit_room_number(revision, 0).await.is_err());
        let next = profile.edit_room_number(revision, 88).await.unwrap();
        assert_eq!(next["live_settings"]["room_id"], 88);
        assert_eq!(next["account"]["user_id"], FAKE_UID);
        assert!(next["setup"]["uid"].is_null());
        assert!(profile.account_qr().status(&qr).is_none());
        assert!(profile.edit_room_number(revision, 89).await.is_err());
        drop(profile);
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let reopened = profile.snapshot_since(None).unwrap();
        assert_eq!(reopened["setup"]["room_id"], 88);
        assert!(reopened["setup"]["uid"].is_null());
        let qr = profile.account_qr().start().unwrap();
        let revision = reopened["config_revision"].as_u64().unwrap();
        assert!(profile.edit_room_number(revision, 99).await.is_err());
        finish_invented_qr(&profile.app, &qr, Ok(88)).await;
        let verified = profile.snapshot_since(None).unwrap();
        assert_eq!(verified["setup"]["uid"], FAKE_UID);
        assert_eq!(verified["setup"]["room_id"], 88);
        assert_eq!(verified["live"]["running"], false);
    }

    #[tokio::test]
    async fn saved_account_logout_honors_review_and_rolls_back_failed_storage() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let ticket = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        let snapshot = profile.snapshot_since(None).unwrap();
        let target = crate::NativeLogout {
            uid: FAKE_UID,
            revision: snapshot["config_revision"].as_u64().unwrap(),
            session: None,
        };
        for wrong in [
            crate::NativeLogout {
                uid: FAKE_UID + 1,
                ..target
            },
            crate::NativeLogout {
                revision: 0,
                ..target
            },
        ] {
            assert!(profile.logout_account(wrong).await.is_err());
            assert!(profile.account_qr().status(&ticket).is_some());
        }
        let db = profile
            .app
            .lock()
            .unwrap()
            .store
            .data_dir()
            .join("danmakuvoice.sqlite3");
        let sql = rusqlite::Connection::open(db).unwrap();
        sql.execute_batch("CREATE TRIGGER reject_logout BEFORE INSERT ON settings WHEN NEW.key='desktop' BEGIN SELECT RAISE(ABORT,'injected logout failure'); END;").unwrap();
        assert!(
            profile
                .logout_account(target)
                .await
                .unwrap_err()
                .contains("injected logout failure")
        );
        {
            let state = profile.app.lock().unwrap();
            assert_eq!(
                state.store.load_bili_session().unwrap().unwrap().user_id(),
                FAKE_UID
            );
            assert_eq!(state.bili_user_id, Some(FAKE_UID));
        }
        sql.execute_batch("DROP TRIGGER reject_logout").unwrap();
        drop(sql);
        profile.logout_account(target).await.unwrap();
        assert!(profile.account_qr().status(&ticket).is_none());
        drop(profile);
        let reopened = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        assert!(reopened.snapshot_since(None).unwrap()["account"]["user_id"].is_null());
        assert!(
            reopened
                .app
                .lock()
                .unwrap()
                .store
                .load_bili_session()
                .unwrap()
                .is_none()
        );
        assert!(reopened.logout_account(target).await.is_err());
    }

    #[tokio::test]
    async fn logout_of_running_room_closes_intake_and_retires_chat_history() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let ticket = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        let revision = || {
            profile.snapshot_since(None).unwrap()["config_revision"]
                .as_u64()
                .unwrap()
        };
        let entry = crate::NativeRoomEntry {
            uid: FAKE_UID,
            room: FAKE_ROOM,
            revision: revision(),
            speech: false,
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut current = profile
            .enter_account_room_with(
                entry,
                &tokio_util::sync::CancellationToken::new(),
                |live, room, _| async move {
                    tx.send(live.start_offline(room).await.unwrap()).unwrap();
                    Ok(())
                },
            )
            .await
            .unwrap();
        let feed = rx.await.unwrap();
        let old = crate::NativeLogout {
            uid: FAKE_UID,
            revision: revision(),
            session: None,
        };
        assert!(profile.logout_account(old).await.is_err());
        let message = crate::LiveEvent::danmaku(FAKE_ROOM, None, "合成观众", "旧会话");
        feed.send(message.clone()).await.unwrap();
        let frame = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let frame = current.frame();
                if frame.latest.as_ref() == Some(&message) {
                    break frame;
                }
                assert!(current.changed().await);
            }
        })
        .await
        .unwrap();
        assert_eq!(
            profile.current_account_session().unwrap(),
            Some(frame.session)
        );
        profile
            .logout_account(crate::NativeLogout {
                session: Some(frame.session),
                ..old
            })
            .await
            .unwrap();
        assert!(feed.is_closed());
        assert!(profile.current_account_session().unwrap().is_none());
        assert!(
            profile
                .history_page(&frame.history.session_id, None, 10, None)
                .is_err()
        );
        let snapshot = profile.snapshot_since(None).unwrap();
        assert!(snapshot["live"]["events"].as_array().unwrap().is_empty());
        assert!(snapshot["account"]["user_id"].is_null());
    }

    #[tokio::test]
    async fn saved_room_keeps_the_speaking_card_until_its_verified_pcm_finishes() {
        verify_speaking_card(true).await;
    }

    #[tokio::test]
    async fn viewing_room_tracks_playback_after_enabling_speech() {
        verify_speaking_card(false).await;
    }

    async fn verify_speaking_card(start_with_speech: bool) {
        use danmakuvoice_engine::{
            live::announcement::{AnnouncementOutcome, MemoryAnnouncement},
            scheduler::JobState,
        };
        use tokio_util::sync::CancellationToken;
        tokio::time::timeout(Duration::from_secs(8), async {
            // The loopback fixture only accepts its fixed room, voice, text and sequence.
            let room = u64::MAX;
            let parent = tempfile::tempdir().unwrap();
            let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
            let ticket = profile.account_qr().start().unwrap();
            finish_invented_qr(&profile.app, &ticket, Ok(room)).await;
            let (mut memory, accepted, release) = MemoryAnnouncement::start_paused().await.unwrap();
            let scheduler = memory.scheduler();
            let mut queue = scheduler.state();
            let mut receipts = memory.subscribe();
            {
                let mut state = profile.app.lock().unwrap();
                memory.configure_store(&mut state.store).unwrap();
                if start_with_speech {
                    state.scheduler = Some(scheduler.clone());
                }
                state.config_snapshot = None;
            }
            let revision = profile.snapshot_since(None).unwrap()["config_revision"]
                .as_u64()
                .unwrap();
            let entry = crate::NativeRoomEntry {
                uid: FAKE_UID,
                room,
                revision,
                speech: start_with_speech,
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            let mut updates = profile
                .enter_account_room_with(
                    entry,
                    &CancellationToken::new(),
                    |worker, room, _| async move {
                        tx.send(worker.start_offline(room).await.unwrap()).unwrap();
                        Ok(())
                    },
                )
                .await
                .unwrap();
            let feed = rx.await.unwrap();
            if !start_with_speech {
                profile.app.lock().unwrap().scheduler = Some(scheduler);
                profile
                    .apply(crate::PreviewAction::Speech(true))
                    .await
                    .unwrap();
            }
            let mut first = crate::LiveEvent::danmaku(room, Some(21), "观众", "合成样例 1");
            first.platform_event_id = Some("synthetic-1".into());
            feed.send(first.clone()).await.unwrap();
            accepted.await.unwrap();
            let job_id = queue.borrow().current.as_ref().unwrap().id;

            let mut second = crate::LiveEvent::danmaku(room, Some(22), "另一位观众", "后到的进场");
            second.kind = crate::EventKind::Entry;
            feed.send(second.clone()).await.unwrap();
            let during = loop {
                let frame = updates.frame();
                if frame.latest.as_ref() == Some(&second) {
                    break frame;
                }
                assert!(updates.changed().await);
            };
            let page = profile
                .history_page(&during.history.session_id, None, 64, None)
                .unwrap();
            assert!(page.items.iter().any(|i| i.event == first));
            assert!(page.items.iter().any(|i| i.event == second));
            assert_eq!(
                during.featured(),
                Some(&first),
                "the lake replaced a speaking message"
            );
            // Exercise the normal room projection with a callback-sized memory sink.
            let writer = danmakuvoice_engine::audio::AudioWriter::memory_fixture(1000, 128);
            writer.activate(job_id);
            let speaking = updates.frame_with_output(false, |_| Some(writer.progress_reader()));
            assert_eq!(speaking.featured(), Some(&first));
            assert!(speaking.caption_speaking());
            assert_eq!(speaking.caption_fraction(), None);
            writer
                .push_interleaved(job_id, &[0.25; 90], &CancellationToken::new())
                .await
                .unwrap();
            writer.fill_fixture_output(&mut [0.; 30]);
            assert_eq!(speaking.caption_fraction(), Some(1.0 / 3.0));
            writer.fill_fixture_output(&mut [0.; 60]);
            assert_eq!(speaking.caption_fraction(), Some(1.0));
            writer.cancel_active();
            assert_eq!(speaking.caption_fraction(), None);
            release.send(()).unwrap();
            let receipt = receipts
                .wait_for(|s| !s.recent.is_empty())
                .await
                .unwrap()
                .recent[0]
                .clone();
            assert_eq!(receipt.outcome, AnnouncementOutcome::Played);
            assert_eq!(
                (receipt.job_id, receipt.frames, receipt.pcm_verified),
                (job_id, 480, true)
            );
            assert_eq!(receipt.event_id, "synthetic-1");
            assert_eq!(receipt.text, "测试播报：合成样例 1");
            let finished = queue
                .wait_for(|q| q.history.iter().any(|h| h.id == job_id))
                .await
                .unwrap();
            assert!(
                finished
                    .history
                    .iter()
                    .any(|h| h.id == job_id && h.state == JobState::Played)
            );
            drop(finished);
            assert!(updates.changed().await);
            assert_eq!(updates.frame().featured(), Some(&second));
            profile.stop_account_room().await.unwrap();
            assert!(!updates.frame().running);
            assert!(profile.app.lock().unwrap().audio.is_none());
            memory.stop().await.unwrap();
        })
        .await
        .expect("saved room did not finish its isolated announcement");
    }

    #[tokio::test]
    async fn saved_account_enters_only_the_reviewed_room() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let ticket = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        use crate::{LiveEvent, NativeRoomEntry};
        use tokio_util::sync::CancellationToken;
        let revision = profile.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let entry = NativeRoomEntry {
            uid: FAKE_UID,
            room: FAKE_ROOM,
            revision,
            speech: false,
        };
        let cancel = CancellationToken::new();
        for wrong in [
            NativeRoomEntry { room: 1, ..entry },
            NativeRoomEntry { uid: 1, ..entry },
            NativeRoomEntry {
                revision: 0,
                ..entry
            },
        ] {
            let result = profile
                .enter_account_room_with(wrong, &cancel, |_, _, _| async {
                    panic!("stale entry opened transport")
                })
                .await;
            assert!(result.is_err());
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut updates = profile
            .enter_account_room_with(entry, &cancel, |worker, room, session| async move {
                assert_eq!(session.unwrap().user_id(), FAKE_UID);
                let feed = worker.start_offline(room).await.unwrap();
                tx.send(feed).unwrap();
                Ok(())
            })
            .await
            .unwrap();
        let feed = rx.await.unwrap();
        let message = LiveEvent::danmaku(FAKE_ROOM, None, "测试", "湖面接收");
        feed.send(message.clone()).await.unwrap();
        let frame = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let frame = updates.frame();
                if frame.latest.is_some() {
                    break frame;
                }
                assert!(updates.changed().await);
            }
        })
        .await
        .unwrap();
        assert_eq!(frame.latest, Some(message.clone()));
        let page = profile
            .history_page(&frame.history.session_id, None, 64, None)
            .unwrap();
        assert_eq!(page.items[0].event, message);
        assert_eq!(
            profile.snapshot_since(None).unwrap()["onboarding_done"],
            true
        );
        assert!(profile.account_qr().start().is_err());
        assert!(profile.app.lock().unwrap().audio.is_none());
        profile.stop_account_room().await.unwrap();
        assert!(!updates.frame().running);
        assert!(feed.send(message).await.is_err());
    }

    #[tokio::test]
    async fn a_late_stop_from_a_previous_connection_cannot_stop_the_same_room_again() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let ticket = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        let mut prior = None;
        for _ in 0..2 {
            let revision = profile.snapshot_since(None).unwrap()["config_revision"]
                .as_u64()
                .unwrap();
            let entry = crate::NativeRoomEntry {
                uid: FAKE_UID,
                room: FAKE_ROOM,
                revision,
                speech: false,
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            let mut current = profile
                .enter_account_room_with(
                    entry,
                    &tokio_util::sync::CancellationToken::new(),
                    |live, room, _| async move {
                        tx.send(live.start_offline(room).await.unwrap()).unwrap();
                        Ok(())
                    },
                )
                .await
                .unwrap();
            let feed = rx.await.unwrap();
            if let Some((old_session, previous)) = prior.take() {
                // Reconnecting to the same room intentionally keeps the transcript.
                assert_eq!(current.frame().history.session_id, previous);
                assert!(
                    profile.stop_account_session(old_session).await.is_err(),
                    "old stop accepted by the replacement room"
                );
                let event = crate::LiveEvent::danmaku(FAKE_ROOM, None, "本地", "后续消息");
                feed.send(event.clone()).await.unwrap();
                tokio::time::timeout(Duration::from_secs(3), async {
                    while current.frame().latest.as_ref() != Some(&event) {
                        assert!(current.changed().await);
                    }
                })
                .await
                .unwrap();
            }
            let frame = current.frame();
            prior = Some((frame.session, frame.history.session_id));
            profile.stop_account_session(frame.session).await.unwrap();
            assert!(feed.is_closed());
        }
    }

    #[tokio::test]
    async fn retired_account_room_updates_cannot_read_the_next_archive() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let mut previous: Option<(crate::NativeRoomUpdates, String)> = None;
        for room in [FAKE_ROOM, FAKE_ROOM + 1] {
            let ticket = profile.account_qr().start().unwrap();
            finish_invented_qr(&profile.app, &ticket, Ok(room)).await;
            let revision = profile.snapshot_since(None).unwrap()["config_revision"]
                .as_u64()
                .unwrap();
            let entry = crate::NativeRoomEntry {
                uid: FAKE_UID,
                room,
                revision,
                speech: false,
            };
            let token = tokio_util::sync::CancellationToken::new();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let mut updates = profile
                .enter_account_room_with(entry, &token, |live, room, _| async move {
                    let feed = live.start_offline(room).await.unwrap();
                    tx.send(feed).unwrap();
                    Ok(())
                })
                .await
                .unwrap();
            let feed = rx.await.unwrap();
            let message = crate::LiveEvent::danmaku(room, None, "合成", &format!("房间 {room}"));
            feed.send(message.clone()).await.unwrap();
            let frame = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    let frame = updates.frame();
                    if frame.latest.is_some() {
                        break frame;
                    }
                    assert!(updates.changed().await);
                }
            })
            .await
            .unwrap();
            assert_eq!(frame.latest, Some(message));
            if let Some((mut old, session)) = previous.take() {
                let stale = old.frame();
                assert_eq!(stale.history.session_id, session);
                assert_eq!(stale.history.room_id, Some(FAKE_ROOM));
                assert!(profile.history_page(&session, None, 64, None).is_err());
            }
            profile.stop_account_room().await.unwrap();
            previous = Some((updates, frame.history.session_id));
        }
    }

    #[tokio::test]
    async fn late_room_edit_cannot_cross_stop_or_same_uid_account_replacement() {
        use crate::{NativeRoomEntry, NativeRoomRequest, OfflinePreview};
        for stop in [false, true] {
            let parent = tempfile::tempdir().unwrap();
            let profile = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
            let ticket = profile.account_qr().start().unwrap();
            finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
            let revision = || {
                profile.snapshot_since(None).unwrap()["config_revision"]
                    .as_u64()
                    .unwrap()
            };
            let token = tokio_util::sync::CancellationToken::new();
            let entry = NativeRoomEntry {
                room: FAKE_ROOM,
                uid: FAKE_UID,
                speech: false,
                revision: revision(),
            };
            let (started, feed) = tokio::sync::oneshot::channel();
            let mut old = profile
                .enter_account_room_with(entry, &token, |live, room, _| async move {
                    started
                        .send(live.start_offline(room).await.unwrap())
                        .unwrap();
                    Ok(())
                })
                .await
                .unwrap();
            let feed = feed.await.unwrap();
            let edit = NativeRoomRequest::Edit {
                revision: revision(),
                session: old.frame().session,
                number: 99,
            };
            let (pending, accepted) = tokio::sync::oneshot::channel();
            let (release, reply) = tokio::sync::oneshot::channel();
            let edit_cancel = tokio_util::sync::CancellationToken::new();
            let change = profile.receive_room_with(
                edit,
                &edit_cancel,
                |_| async {
                    pending.send(()).unwrap();
                    reply.await.unwrap();
                    Ok(99)
                },
                |_, _, _| async { panic!("stale reply must never dial") },
            );
            let interrupt = async {
                if accepted.await.is_err() {
                    return false;
                }
                assert!(feed.is_closed());
                assert!(profile.current_account_session().unwrap().is_none());
                if stop {
                    let stopping = profile.stop_account_room();
                    let unblock = async {
                        tokio::task::yield_now().await;
                        release.send(()).unwrap();
                    };
                    let (r, ()) = tokio::join!(stopping, unblock);
                    r.unwrap();
                } else {
                    // Same UID with a different account epoch, while lookup is held.
                    profile.app.lock().unwrap().bili_profile_epoch += 1;
                    release.send(()).unwrap();
                }
                true
            };
            let (r, held) = tokio::join!(change, interrupt);
            assert!(held, "operation ended before lookup: {:?}", r.err());
            assert!(r.is_err());
            assert!(profile.current_account_session().unwrap().is_none());
            let snapshot = profile.snapshot_since(None).unwrap();
            assert_eq!(snapshot["setup"]["room_id"], FAKE_ROOM);
            assert_eq!(snapshot["setup"]["uid"], FAKE_UID);
        }
    }

    #[tokio::test]
    async fn cancelled_account_room_start_releases_transport_and_allows_retry() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let ticket = profile.account_qr().start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        let revision = profile.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let entry = crate::NativeRoomEntry {
            uid: FAKE_UID,
            room: FAKE_ROOM,
            revision,
            speech: false,
        };
        let cancel = tokio_util::sync::CancellationToken::new();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let starting =
            profile.enter_account_room_with(entry, &cancel, |live, room, _| async move {
                let feed = live.start_offline(room).await.unwrap();
                tx.send(feed).unwrap();
                std::future::pending().await
            });
        let stop = async {
            let feed = rx.await.unwrap();
            cancel.cancel();
            feed
        };
        let (result, feed) = tokio::join!(starting, stop);
        assert!(result.is_err());
        assert!(feed.is_closed());
        assert!(profile.app.lock().unwrap().live.is_none());
        assert_eq!(
            profile.snapshot_since(None).unwrap()["onboarding_done"],
            false
        );
        assert!(profile.account_qr().start().is_ok());
    }

    #[tokio::test]
    async fn saved_account_confirmation_and_room_survive_window_close() {
        let parent = tempfile::tempdir().unwrap();
        let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let login = profile.account_qr();
        let ticket = login.start().unwrap();
        finish_invented_qr(&profile.app, &ticket, Ok(FAKE_ROOM)).await;
        assert!(matches!(
            login.status(&ticket),
            Some(NativeBiliQrStatus::OwnRoomReady {
                uid: FAKE_UID,
                room: FAKE_ROOM
            })
        ));
        assert!(matches!(
            profile.app.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Unavailable)
        ));
        drop(profile);
        let reopened = crate::OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let view = reopened.snapshot_since(None).unwrap();
        assert_eq!(view["account"]["user_id"], FAKE_UID);
        assert_eq!(view["setup"]["uid"], FAKE_UID);
        assert_eq!(view["setup"]["room_id"], FAKE_ROOM);
        assert_eq!(view["onboarding_done"], false);
        assert!(reopened.account_qr().status(&ticket).is_none());
    }

    #[tokio::test]
    async fn native_receive_authority_checks_exact_current_ticket_and_saved_uid() {
        let first_dir = tempfile::tempdir().unwrap();
        let other_dir = tempfile::tempdir().unwrap();
        let first = Application::new_native_login_trial(first_dir.path().to_path_buf()).unwrap();
        let other = Application::new_native_login_trial(other_dir.path().to_path_buf()).unwrap();
        let ticket = first.start_native_bili_qr().unwrap();
        let other_ticket = other.start_native_bili_qr().unwrap();
        assert_eq!(ticket.generation, other_ticket.generation);
        finish_invented_qr(&first, &ticket, Ok(FAKE_ROOM)).await;

        let inputs = first.verified_native_receive_inputs(&ticket).unwrap();
        assert_eq!(inputs.room, FAKE_ROOM);
        assert_eq!(inputs.session.user_id(), FAKE_UID);
        assert!(matches!(
            first.verified_native_receive_inputs(&other_ticket),
            Err(NativeBiliQrError::Stale)
        ));

        {
            let mut state = first.lock().unwrap();
            state
                .store
                .save_bili_session(&invented_session(FAKE_UID + 1))
                .unwrap();
        }
        assert!(matches!(
            first.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Stale)
        ));
        {
            let mut state = first.lock().unwrap();
            state
                .store
                .save_bili_session(&invented_session(FAKE_UID))
                .unwrap();
            // Exercise the distinction between read-only terminal projection
            // and mutation authority even if a stale terminal slot is retained.
            state.qr_generation = state.qr_generation.wrapping_add(1);
        }
        assert!(matches!(
            first.native_bili_qr_status(&ticket),
            Some(NativeBiliQrStatus::OwnRoomReady { .. })
        ));
        assert!(matches!(
            first.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Stale)
        ));
    }

    #[tokio::test]
    async fn native_receive_authority_requires_trial_role_and_room_verification() {
        let trial_dir = tempfile::tempdir().unwrap();
        let offline_dir = tempfile::tempdir().unwrap();
        let trial = Application::new_native_login_trial(trial_dir.path().to_path_buf()).unwrap();
        let offline = Application::new_isolated_preview(offline_dir.path().to_path_buf()).unwrap();
        let ticket = trial.start_native_bili_qr().unwrap();
        assert!(matches!(
            trial.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Unavailable)
        ));
        finish_invented_qr(&trial, &ticket, Err(BiliError::NoOwnRoom)).await;
        assert!(matches!(
            trial.native_bili_qr_status(&ticket),
            Some(NativeBiliQrStatus::AccountSavedWithoutRoom { .. })
        ));
        assert!(matches!(
            trial.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Unavailable)
        ));
        assert!(matches!(
            offline.verified_native_receive_inputs(&ticket),
            Err(NativeBiliQrError::Unavailable)
        ));
    }
}
