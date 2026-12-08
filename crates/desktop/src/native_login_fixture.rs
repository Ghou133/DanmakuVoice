//! Explicit QA-only facade for the real typed controller lifecycle. Every
//! instance owns a fresh local test profile and one reserved synthetic identity.
//! No arbitrary transport, path, account, network endpoint, or QR graphic is
//! available to callers.
use super::{
    Application, BiliError, BiliSession, Instant, NativeBiliQrAttempt, NativeBiliQrError,
    NativeBiliQrStatus, NativeBiliRoomFailure, NativeQrPixels, QrPoll, ROOM_TIMEOUT,
};
use std::time::Duration;

const FIXTURE_UID: u64 = 1;
const FIXTURE_ROOM: u64 = u64::MAX;
const FIXTURE_DEADLINE: Duration = Duration::from_secs(180);
const INVENTED_SESSION: &[u8] =
    br#"{"user_id":1,"sessdata":"qa-native-login-fixture-only","bili_jct":"qa-local-only"}"#;

/// UI-readable fixture state. Scan controls are explicitly simulated and have
/// no image or QR payload. Account IDs and room IDs are fixed QA sentinels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeLoginStage {
    Idle,
    Preparing,
    WaitingForScan,
    WaitingForConfirmation,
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

/// Feature-gated simulator. No general controller handle is returned.
pub struct NativeLoginFixture {
    app: Application,
    ticket: Option<NativeBiliQrAttempt>,
    // Drop the controller/SQLite connection before removing its directory.
    _profile: tempfile::TempDir,
}

impl NativeLoginFixture {
    /// Creates an empty, network-disabled profile only for this fixture.
    pub fn open() -> Result<Self, NativeBiliQrError> {
        let profile = tempfile::Builder::new()
            .prefix("danmakuvoice-qa-controller-login-")
            .tempdir()
            .map_err(|_| NativeBiliQrError::Failed)?;
        let app = Application::new_isolated_preview(profile.path().to_path_buf())
            .map_err(|_| NativeBiliQrError::Failed)?;
        Ok(Self {
            app,
            ticket: None,
            _profile: profile,
        })
    }

    /// Reserve a new controller ticket; replaces any previous display.
    /// No launch or network operation occurs.
    pub fn begin(&mut self) -> Result<(), NativeBiliQrError> {
        let ticket = self.app.reserve_native_bili_qr(true)?;
        let issued = self.app.issue_native_bili_qr_injected(
            &ticket,
            Instant::now() + FIXTURE_DEADLINE,
            NativeQrPixels::synthetic_placeholder(),
        );
        if issued.is_err() {
            self.app.cancel_native_bili_qr(&ticket);
        }
        self.ticket = Some(ticket);
        issued
    }

    /// Deadline of the current simulated waiting phase. A worker may use
    /// it to wake once and publish Expired, without periodic polling.
    pub fn deadline(&self) -> Option<Instant> {
        match self.app.native_bili_qr_status(self.ticket.as_ref()?)? {
            NativeBiliQrStatus::WaitingForScan { expires_at, .. }
            | NativeBiliQrStatus::WaitingForConfirmation { expires_at, .. } => Some(expires_at),
            _ => None,
        }
    }

    pub fn snapshot(&self) -> NativeLoginStage {
        let Some(ticket) = &self.ticket else {
            return NativeLoginStage::Idle;
        };
        match self.app.native_bili_qr_status(ticket) {
            Some(NativeBiliQrStatus::Preparing) => NativeLoginStage::Preparing,
            Some(NativeBiliQrStatus::WaitingForScan { .. }) => NativeLoginStage::WaitingForScan,
            Some(
                NativeBiliQrStatus::WaitingForConfirmation { .. }
                | NativeBiliQrStatus::AwaitingConfirmationResult,
            ) => NativeLoginStage::WaitingForConfirmation,
            Some(NativeBiliQrStatus::AccountSavedResolvingRoom { uid }) => {
                NativeLoginStage::AccountSavedResolvingRoom { uid }
            }
            Some(NativeBiliQrStatus::OwnRoomReady { uid, room }) => {
                NativeLoginStage::OwnRoomReady { uid, room }
            }
            Some(NativeBiliQrStatus::AccountSavedWithoutRoom { uid, reason }) => {
                NativeLoginStage::AccountSavedWithoutRoom { uid, reason }
            }
            Some(NativeBiliQrStatus::Expired) => NativeLoginStage::Expired,
            Some(NativeBiliQrStatus::Canceled) => NativeLoginStage::Canceled,
            Some(NativeBiliQrStatus::Failed) | None => NativeLoginStage::Failed,
        }
    }

    /// Advances the controller only after a simulated scan click.
    pub async fn simulate_scan(&mut self) -> Result<(), NativeBiliQrError> {
        let ticket = self.ticket_at(NativeLoginStage::WaitingForScan)?;
        self.app
            .poll_native_bili_qr_injected(
                ticket,
                ROOM_TIMEOUT,
                false,
                async || Ok(QrPoll::WaitingForConfirmation),
                async |_| Err(BiliError::NoOwnRoom),
            )
            .await
    }

    /// Applies phone confirmation and the fixture's reserved room on a
    /// Tokio runtime with timers. It never contacts a platform.
    pub async fn simulate_confirm(&mut self) -> Result<(), NativeBiliQrError> {
        self.confirm(true).await
    }

    /// Applies phone confirmation but deliberately reports no personal room.
    /// The retained account does not authorize any room or incoming feed.
    pub async fn simulate_confirm_without_room(&mut self) -> Result<(), NativeBiliQrError> {
        self.confirm(false).await
    }

    async fn confirm(&mut self, has_room: bool) -> Result<(), NativeBiliQrError> {
        let ticket = self.ticket_at(NativeLoginStage::WaitingForConfirmation)?;
        let session = BiliSession::from_secret_payload(INVENTED_SESSION)
            .map_err(|_| NativeBiliQrError::Failed)?;
        if session.user_id() != FIXTURE_UID {
            return Err(NativeBiliQrError::Failed);
        }
        self.app
            .poll_native_bili_qr_injected(
                ticket,
                ROOM_TIMEOUT,
                false,
                async || Ok(QrPoll::Complete(session)),
                async move |_| {
                    if has_room {
                        Ok(FIXTURE_ROOM)
                    } else {
                        Err(BiliError::NoOwnRoom)
                    }
                },
            )
            .await
    }

    /// Cancel exactly the current ticket, not another fixture or a saved
    /// account. Reopening the fixture creates a fresh temporary profile.
    pub fn cancel(&mut self) -> bool {
        self.ticket
            .as_ref()
            .is_some_and(|ticket| self.app.cancel_native_bili_qr(ticket))
    }

    /// Checked worker-side teardown. Release the controller's SQLite
    /// connection before removing the temporary directory.
    pub fn close(mut self) -> Result<(), NativeBiliQrError> {
        let _ = self.cancel();
        let Self {
            app,
            ticket,
            _profile,
        } = self;
        drop(ticket);
        drop(app);
        _profile.close().map_err(|_| NativeBiliQrError::Failed)
    }

    fn ticket_at(
        &self,
        allowed: NativeLoginStage,
    ) -> Result<&NativeBiliQrAttempt, NativeBiliQrError> {
        if self.snapshot() != allowed {
            return Err(NativeBiliQrError::Stale);
        }
        self.ticket.as_ref().ok_or(NativeBiliQrError::Stale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OfflinePreview;

    #[tokio::test]
    async fn fixture_starts_empty_and_requires_clicked_scan_then_confirmation() {
        let ordinary = OfflinePreview::open().unwrap();
        let mut first = NativeLoginFixture::open().unwrap();
        let second = NativeLoginFixture::open().unwrap();
        assert_ne!(first._profile.path(), second._profile.path());
        assert_eq!(first.snapshot(), NativeLoginStage::Idle);
        assert!(first.deadline().is_none());
        assert_eq!(second.snapshot(), NativeLoginStage::Idle);
        assert!(matches!(
            first.app.start_native_bili_qr(),
            Err(NativeBiliQrError::Unavailable)
        ));
        assert!(first.simulate_scan().await.is_err());
        assert!(first.simulate_confirm().await.is_err());

        first.begin().unwrap();
        assert_eq!(first.snapshot(), NativeLoginStage::WaitingForScan);
        let deadline = first.deadline().unwrap();
        assert!(deadline > Instant::now());
        assert!(first.simulate_confirm().await.is_err());
        first.simulate_scan().await.unwrap();
        assert_eq!(first.snapshot(), NativeLoginStage::WaitingForConfirmation);
        assert_eq!(first.deadline(), Some(deadline));
        first.simulate_confirm().await.unwrap();
        assert!(first.deadline().is_none());
        assert_eq!(
            first.snapshot(),
            NativeLoginStage::OwnRoomReady {
                uid: FIXTURE_UID,
                room: FIXTURE_ROOM
            }
        );
        assert_eq!(second.snapshot(), NativeLoginStage::Idle);
        let snapshot = ordinary.snapshot_since(None).unwrap();
        assert!(snapshot["account"]["user_id"].is_null());
        assert!(snapshot["setup"]["room_id"].is_null());
        assert_eq!(snapshot["network_disabled"], true);
    }

    #[tokio::test]
    async fn cancel_and_no_room_never_reuse_old_room_or_authorize_readiness() {
        let mut fixture = NativeLoginFixture::open().unwrap();
        fixture.begin().unwrap();
        fixture.simulate_scan().await.unwrap();
        assert!(fixture.cancel());
        assert_eq!(fixture.snapshot(), NativeLoginStage::Canceled);
        assert!(fixture.simulate_confirm().await.is_err());

        fixture.begin().unwrap();
        fixture.simulate_scan().await.unwrap();
        fixture.simulate_confirm().await.unwrap();
        assert!(matches!(
            fixture.snapshot(),
            NativeLoginStage::OwnRoomReady { .. }
        ));

        // The same controller still has a configured room. A fresh ticket's
        // injected no-room result must not read it as this attempt's success.
        fixture.begin().unwrap();
        fixture.simulate_scan().await.unwrap();
        fixture.simulate_confirm_without_room().await.unwrap();
        assert_eq!(
            fixture.snapshot(),
            NativeLoginStage::AccountSavedWithoutRoom {
                uid: FIXTURE_UID,
                reason: NativeBiliRoomFailure::Missing,
            }
        );
        assert!(!fixture.cancel());
    }

    #[tokio::test]
    async fn temporary_profile_is_owned_and_removed_after_confirmation() {
        let mut first = NativeLoginFixture::open().unwrap();
        let second = NativeLoginFixture::open().unwrap();
        first.begin().unwrap();
        first.simulate_scan().await.unwrap();
        first.simulate_confirm().await.unwrap();
        assert!(matches!(
            first.snapshot(),
            NativeLoginStage::OwnRoomReady { .. }
        ));
        let first_root = first._profile.path().to_path_buf();
        let second_root = second._profile.path().to_path_buf();
        assert!(first_root.is_dir());
        assert!(second_root.is_dir());
        first.close().unwrap();
        assert!(!first_root.exists());
        assert!(second_root.is_dir());
        drop(second);
        assert!(!second_root.exists());
    }
}
