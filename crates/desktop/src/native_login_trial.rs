//! Explicit, feature-gated Bilibili QR trial. Only the typed QR operation
//! can use network here. The controller's general dispatcher stays locked,
//! and all state (including a confirmed account) lives in a new TempDir.
use super::{Application, NativeBiliQrAttempt, NativeBiliQrError, NativeBiliQrStatus};

/// A fresh native login trial. No existing profile path or general controller
/// is accepted or exported. Keep this value on the trial's worker thread.
pub struct NativeLoginTrial {
    app: Application,
    // Drop the controller/SQLite before removing this private directory.
    profile: tempfile::TempDir,
}

impl NativeLoginTrial {
    pub fn account_qr(&self) -> crate::NativeAccountQr<'_> {
        crate::NativeAccountQr(&self.app)
    }

    #[cfg(feature = "native-receive-trial")]
    pub(super) fn receive_application(&self) -> &Application {
        &self.app
    }

    /// Creates local temporary storage; never contacts a platform.
    pub fn open() -> Result<Self, NativeBiliQrError> {
        let profile = tempfile::Builder::new()
            .prefix("danmakuvoice-native-login-trial-")
            .tempdir()
            .map_err(|_| NativeBiliQrError::Failed)?;
        let app = Application::new_native_login_trial(profile.path().to_path_buf())
            .map_err(|_| NativeBiliQrError::Failed)?;
        Ok(Self { app, profile })
    }

    /// Reserve a ticket locally. Invoke only after the user chooses Start.
    /// No platform contact occurs until advance drives this same ticket.
    pub fn start(&self) -> Result<NativeBiliQrAttempt, NativeBiliQrError> {
        self.app.start_native_bili_qr()
    }

    /// Drive one authorized QR generation/poll on a Tokio runtime with I/O
    /// and time enabled. The controller owns the fixed provider and cadence.
    /// If canceled, allow the in-flight future to settle before closing.
    pub async fn advance(&self, ticket: &NativeBiliQrAttempt) -> Result<(), NativeBiliQrError> {
        self.app.advance_native_bili_qr(ticket).await
    }

    /// Status and transient render-only QR pixels for exactly this ticket.
    /// Nothing here authorizes connecting a stream or playing audio.
    pub fn status(&self, ticket: &NativeBiliQrAttempt) -> Option<NativeBiliQrStatus> {
        self.app.native_bili_qr_status(ticket)
    }

    /// Cancel this ticket even while advance is awaiting a reply. Once the
    /// account has been saved, cancellation only stops the room lookup.
    pub fn cancel(&self, ticket: &NativeBiliQrAttempt) -> bool {
        self.app.cancel_native_bili_qr(ticket)
    }

    /// Checked worker-side teardown after the in-flight advance has settled.
    /// Close only this disposable profile; never retain a confirmed session.
    pub fn close(self) -> Result<(), NativeBiliQrError> {
        let ticket = self.app.lock().ok().and_then(|state| {
            state
                .native_bili_qr
                .as_ref()
                .map(|slot| slot.ticket.clone())
        });
        if let Some(ticket) = ticket {
            let _ = self.cancel(&ticket);
        }
        let Self { app, profile } = self;
        drop(app);
        profile.close().map_err(|_| NativeBiliQrError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OfflinePreview;

    // These tests never call advance, even with a stale ticket: regressions
    // in scope checks must not be capable of starting a network request.
    #[test]
    fn construction_start_and_cancel_are_local_and_tickets_are_profile_scoped() {
        let first = NativeLoginTrial::open().unwrap();
        let second = NativeLoginTrial::open().unwrap();
        let first_dir = first.profile.path().to_path_buf();
        let second_dir = second.profile.path().to_path_buf();
        assert_ne!(first_dir, second_dir);
        {
            let state = first.app.lock().unwrap();
            assert!(state.network_disabled && state.isolated_preview);
            assert!(state.native_login_trial);
            assert!(state.native_bili_qr.is_none());
            assert!(state.bili_user_id.is_none());
            assert!(state.obs_detected.is_none());
            assert!(state.audio.is_none() && state.scheduler.is_none() && state.live.is_none());
        }

        let old = first.start().unwrap();
        let fresh = first.start().unwrap();
        let other = second.start().unwrap();
        assert!(first.status(&old).is_none());
        assert!(first.status(&other).is_none());
        assert!(!second.cancel(&fresh));
        assert!(!first.cancel(&old));
        assert!(matches!(
            first.status(&fresh),
            Some(NativeBiliQrStatus::Preparing)
        ));
        assert!(first.cancel(&fresh));
        assert!(matches!(
            first.status(&fresh),
            Some(NativeBiliQrStatus::Canceled)
        ));
        assert!(matches!(
            second.status(&other),
            Some(NativeBiliQrStatus::Preparing)
        ));

        first.close().unwrap();
        assert!(!first_dir.exists());
        assert!(second_dir.is_dir());
        second.close().unwrap();
        assert!(!second_dir.exists());
    }

    #[cfg(windows)]
    #[test]
    fn closing_trial_removes_profile_after_synthetic_protected_session_is_persisted() {
        use danmakuvoice_engine::{bilibili::BiliSession, storage::DataStore};
        use zeroize::Zeroizing;

        const FIXTURE_UID: u64 = 39010;
        let trial = NativeLoginTrial::open().unwrap();
        let directory = trial.profile.path().to_path_buf();
        // Seed the owned store directly. This proves teardown after a local
        // account write, not a QR exchange or a provider login.
        let synthetic = BiliSession::from_secret_payload(
            br#"{"user_id":39010,"sessdata":"invented-native-trial-cleanup-only","bili_jct":"invented-fixture-csrf"}"#,
        )
        .unwrap();
        {
            let mut state = trial.app.lock().unwrap();
            assert!(state.native_login_trial && state.network_disabled && state.isolated_preview);
            assert_eq!(state.store.data_dir(), directory.as_path());
            assert!(state.native_bili_qr.is_none());
            assert!(state.store.load_bili_session().unwrap().is_none());
            state.store.save_bili_session(&synthetic).unwrap();
        }
        {
            // A fresh SQLite connection must recover the same synthetic
            // session through the actual current-user Windows DPAPI path.
            let reopened = DataStore::open(&directory).unwrap();
            let retained = reopened.load_bili_session().unwrap().unwrap();
            assert_eq!(retained.user_id(), FIXTURE_UID);
            let expected = Zeroizing::new(synthetic.secret_payload().unwrap());
            let found = Zeroizing::new(retained.secret_payload().unwrap());
            assert!(expected.as_slice() == found.as_slice());
        }

        assert!(directory.try_exists().unwrap());
        trial.close().unwrap();
        assert!(!directory.try_exists().unwrap());
    }

    #[tokio::test]
    async fn trial_dispatch_is_closed_and_ordinary_preview_remains_offline() {
        let trial = NativeLoginTrial::open().unwrap();
        let ordinary = OfflinePreview::open().unwrap();

        // Network guard stays closed for every ordinary route. The dispatch
        // test uses a local preference operation, never a real QR command.
        assert!(trial.app.require_network().is_err());
        let result = trial
            .app
            .dispatch(
                "preferences.save",
                serde_json::json!({"preferences":{"muted":true}}),
            )
            .await;
        assert!(result.is_err());
        {
            let state = trial.app.lock().unwrap();
            assert!(!state.prefs.muted);
            assert!(state.native_bili_qr.is_none());
        }
        assert!(matches!(
            ordinary.app.start_native_bili_qr(),
            Err(NativeBiliQrError::Unavailable)
        ));
        let snapshot = ordinary.snapshot_since(None).unwrap();
        assert!(snapshot["account"]["user_id"].is_null());
        assert_eq!(snapshot["network_disabled"], true);
        trial.close().unwrap();
    }
}
