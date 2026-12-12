//! One explicit native QR attempt. The controller owns the session, credential
//! and SQLite writes. The window receives only the current visual and status.
use super::*;
use crate::OfflinePreview;

/// An explicit, revision-bound sign-in; dropping it retires only this window.
pub struct WebLogin<'a> {
    profile: &'a OfflinePreview,
    generation: u64,
    revision: u64,
    cancel: CancellationToken,
    pub english: bool,
}
impl WebLogin<'_> {
    pub fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
    pub fn confirm(&self, session: &[u8]) -> Result<bool, String> {
        self.profile
            .app
            .complete_doubao_web_at(self.generation, session, Some(self.revision))
    }
    pub fn fail(&self, message: String) {
        self.profile
            .app
            .fail_doubao_web_login(self.generation, message);
    }
}
impl Drop for WebLogin<'_> {
    fn drop(&mut self) {
        self.profile
            .app
            .cancel_doubao_web_login(Some(self.generation));
    }
}
impl OfflinePreview {
    pub fn doubao_web_login(
        &self,
        revision: u64,
        cancel: &CancellationToken,
    ) -> Result<WebLogin<'_>, String> {
        self.doubao_web_login_for(revision, None, cancel)
    }

    /// A requested connection must still belong to Doubao at this revision.
    /// Only an untargeted sign-in can select or create the first connection.
    pub fn doubao_web_login_for(
        &self,
        revision: u64,
        connection: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<WebLogin<'_>, String> {
        let (generation, cancel, english) = self
            .app
            .reserve_doubao_web(connection, Some((revision, cancel)))?;
        Ok(WebLogin {
            profile: self,
            revision,
            generation,
            cancel,
            english,
        })
    }
}

pub enum ScanUpdate {
    Issued {
        png: Zeroizing<Vec<u8>>,
        expires_at: Instant,
    },
    Scanned,
}

struct Attempt<'a> {
    app: &'a Application,
    generation: u64,
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.app.lock()
            && state.qr_generation == self.generation
        {
            state.cancel_qr();
        }
    }
}

impl OfflinePreview {
    pub async fn scan_doubao(
        &self,
        revision: u64,
        cancel: CancellationToken,
        update: impl FnMut(ScanUpdate) -> Result<(), String>,
    ) -> Result<(), String> {
        self.scan_doubao_for(revision, None, cancel, update).await
    }

    /// Pass the exact saved connection ID for a re-login, including on retry.
    pub async fn scan_doubao_for(
        &self,
        revision: u64,
        connection: Option<&str>,
        cancel: CancellationToken,
        update: impl FnMut(ScanUpdate) -> Result<(), String>,
    ) -> Result<(), String> {
        let auth = DoubaoQrAuth::new().map_err(display)?;
        self.scan_doubao_with(&auth, revision, connection, cancel, update)
            .await
    }

    #[cfg(feature = "qa-native-login")]
    pub async fn scan_doubao_fixture(
        &self,
        auth: &DoubaoQrAuth,
        revision: u64,
        cancel: CancellationToken,
        update: impl FnMut(ScanUpdate) -> Result<(), String>,
    ) -> Result<(), String> {
        self.scan_doubao_fixture_for(auth, revision, None, cancel, update)
            .await
    }

    #[cfg(feature = "qa-native-login")]
    pub async fn scan_doubao_fixture_for(
        &self,
        auth: &DoubaoQrAuth,
        revision: u64,
        connection: Option<&str>,
        cancel: CancellationToken,
        update: impl FnMut(ScanUpdate) -> Result<(), String>,
    ) -> Result<(), String> {
        self.scan_doubao_with(auth, revision, connection, cancel, update)
            .await
    }

    async fn scan_doubao_with(
        &self,
        auth: &DoubaoQrAuth,
        revision: u64,
        connection: Option<&str>,
        cancel: CancellationToken,
        mut update: impl FnMut(ScanUpdate) -> Result<(), String>,
    ) -> Result<(), String> {
        if cancel.is_cancelled() {
            return Err("扫码已取消 / Sign-in cancelled".into());
        }
        let (generation, retired) = self
            .app
            .reserve_doubao(connection, Some((revision, &cancel)))?;
        let _attempt = Attempt {
            app: &self.app,
            generation,
        };
        let run = async {
            self.app
                .issue_doubao(auth, generation, retired.clone())
                .await?;
            let (session, png) = {
                let state = self.app.lock()?;
                if state.qr_generation != generation {
                    return Err("扫码已取消".into());
                }
                let png = state
                    .qr
                    .image_data_url
                    .as_deref()
                    .and_then(|url| url.strip_prefix("data:image/png;base64,"))
                    .ok_or("二维码不可用")?;
                let png = Zeroizing::new(
                    base64::engine::general_purpose::STANDARD
                        .decode(png)
                        .map_err(display)?,
                );
                (state.doubao_qr.clone().ok_or("二维码不可用")?, png)
            };
            let expires_at = Instant::now() + session.lock().await.expires_in();
            drop(session);
            update(ScanUpdate::Issued { png, expires_at })?;
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if Instant::now() >= expires_at {
                    return Err("二维码已过期 / QR code expired".into());
                }
                self.app
                    .poll_doubao_with(auth, Some((generation, revision)))
                    .await?;
                let state = self.app.lock()?;
                if state.qr_generation != generation {
                    return Err("扫码已取消".into());
                }
                match state.qr.status {
                    "complete" => return Ok(()),
                    "expired" => return Err("二维码已过期 / QR code expired".into()),
                    "scanned" => update(ScanUpdate::Scanned)?,
                    _ => {}
                }
            }
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err("扫码已取消 / Sign-in cancelled".into()),
            _ = retired.cancelled() => Err("扫码已取消 / Sign-in cancelled".into()),
            result = run => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    async fn fixture(outcomes: &[&'static str]) -> (DoubaoQrAuth, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let auth = DoubaoQrAuth::loopback_fixture(listener.local_addr().unwrap().port()).unwrap();
        let outcomes = outcomes.to_vec();
        let server = tokio::spawn(async move {
            for state in outcomes {
                let (mut socket, _) =
                    tokio::time::timeout(Duration::from_secs(8), listener.accept())
                        .await
                        .unwrap()
                        .unwrap();
                let mut lines = BufReader::new(&mut socket).lines();
                let route = lines.next_line().await.unwrap().unwrap();
                let (path, body) = if state == "issue" {
                    (
                        "get_qrcode",
                        serde_json::json!({"data":{"token":"invented","qrcode_index_url":"https://example.invalid/fixture"}}),
                    )
                } else {
                    (
                        "check_qrconnect",
                        serde_json::json!({"data":{"status":state}}),
                    )
                };
                assert!(route.starts_with(&format!("GET /passport/web/{path}/?")));
                while let Some(line) = lines.next_line().await.unwrap() {
                    if line.is_empty() {
                        break;
                    }
                }
                let cookie = if state == "confirmed" {
                    "Set-Cookie: sessionid=fixture-only; Path=/\r\n"
                } else {
                    ""
                };
                let body = body.to_string();
                socket.write_all(format!("HTTP/1.1 200 OK\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        (auth, server)
    }

    fn two_connections(parent: &tempfile::TempDir) -> OfflinePreview {
        let profile = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        {
            let mut state = profile.app.lock().unwrap();
            for id in ["a", "b"] {
                let connection = ServiceConnection {
                    id: id.into(),
                    name: "豆包".into(),
                    settings: ConnectionSettings::Doubao { timeout_secs: 15 },
                    has_credential: false,
                };
                state
                    .store
                    .save_connection_with_credential(&connection, Some(b"sessionid=synthetic"))
                    .unwrap();
            }
            state.config_snapshot = None;
        }
        profile
    }

    #[tokio::test]
    async fn targeted_doubao_sign_in_rejects_unknown_or_wrong_provider_without_fallback() {
        let parent = tempfile::tempdir().unwrap();
        let profile = two_connections(&parent);
        let snapshot = profile.ensure_demo_preset().await.unwrap();
        let rev = snapshot["config_revision"].as_u64().unwrap();
        let other_provider = snapshot["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["settings"]["provider"] == "gpt_sovits")
            .unwrap()["id"]
            .as_str()
            .unwrap();
        let cancel = CancellationToken::new();
        let first = profile.doubao_web_login(rev, &cancel).unwrap();
        assert_eq!(
            profile
                .app
                .lock()
                .unwrap()
                .doubao_web_connection
                .as_ref()
                .map(|target| target.id.as_str()),
            Some("a")
        );
        let (auth, server) = fixture(&[]).await;
        for id in ["", "not-present", other_provider] {
            assert!(
                profile
                    .doubao_web_login_for(rev, Some(id), &cancel)
                    .is_err()
            );
            let result = profile
                .scan_doubao_with(&auth, rev, Some(id), cancel.clone(), |_| {
                    panic!("invalid target issued a QR code")
                })
                .await;
            assert!(matches!(result, Err(message) if message == "豆包连接不存在"));
            assert!(!first.cancelled());
        }
        server.await.unwrap();
    }

    #[tokio::test]
    async fn targeted_doubao_sign_in_updates_only_the_requested_connection_after_confirmation() {
        let parent = tempfile::tempdir().unwrap();
        let profile = two_connections(&parent);
        let before = profile.snapshot_since(None).unwrap();
        assert_eq!(before["presets"], json!([]));
        assert!(before["rules"]["default_preset_id"].is_null());
        let rev = before["config_revision"].as_u64().unwrap();
        let check_sessions = |second: &str| {
            let state = profile.app.lock().unwrap();
            for (id, expected) in [("a", "sessionid=synthetic"), ("b", second)] {
                let value = state.store.connection_credential(id).unwrap().unwrap();
                assert!(
                    value
                        .as_str()
                        .unwrap()
                        .split(';')
                        .any(|part| part.trim() == expected)
                );
            }
        };
        let cancel = CancellationToken::new();
        let first = profile.doubao_web_login(rev, &cancel).unwrap();
        let second = profile
            .doubao_web_login_for(rev, Some("b"), &cancel)
            .unwrap();
        assert!(first.cancelled());
        drop(first);
        assert!(!second.cancelled());
        cancel.cancel();
        assert!(!second.confirm(b"sessionid=late-fixture").unwrap());
        drop(second);
        check_sessions("sessionid=synthetic");

        let cancel = CancellationToken::new();
        let (auth, server) = fixture(&["issue"]).await;
        let result = profile
            .scan_doubao_with(&auth, rev, Some("b"), cancel.clone(), |event| {
                if matches!(event, ScanUpdate::Issued { .. }) {
                    cancel.cancel();
                }
                Ok(())
            })
            .await;
        server.await.unwrap();
        assert!(cancel.is_cancelled() && result.is_err());
        check_sessions("sessionid=synthetic");

        let (auth, server) = fixture(&["issue", "confirmed"]).await;
        profile
            .scan_doubao_with(&auth, rev, Some("b"), CancellationToken::new(), |_| Ok(()))
            .await
            .unwrap();
        server.await.unwrap();
        check_sessions("sessionid=fixture-only");
        assert!(
            profile
                .doubao_web_login_for(rev, Some("b"), &CancellationToken::new())
                .is_err()
        );
        let scanned = profile.snapshot_since(None).unwrap();
        assert_eq!(scanned["presets"], before["presets"]);
        assert_eq!(scanned["rules"], before["rules"]);
        let current = scanned["config_revision"].as_u64().unwrap();
        let login = profile
            .doubao_web_login_for(current, Some("b"), &CancellationToken::new())
            .unwrap();
        assert!(login.confirm(b"sessionid=official-window-fixture").unwrap());
        check_sessions("sessionid=official-window-fixture");
        let authorized = profile.snapshot_since(None).unwrap();
        assert_eq!(authorized["presets"], before["presets"]);
        assert_eq!(authorized["rules"], before["rules"]);
    }

    #[test]
    fn targeted_doubao_web_does_not_fill_a_missing_default_for_an_existing_voice() {
        let parent = tempfile::tempdir().unwrap();
        let profile = two_connections(&parent);
        let cancel = CancellationToken::new();
        let revision = profile.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let setup = profile.doubao_web_login(revision, &cancel).unwrap();
        assert!(setup.confirm(b"sessionid=official-window-fixture").unwrap());
        drop(setup);
        {
            let mut state = profile.app.lock().unwrap();
            let mut rules = state.store.load_rules().unwrap();
            assert!(rules.default_preset_id.take().is_some());
            rules.preferred_presets.clear();
            rules.default_preset_explicitly_cleared = false;
            state.store.save_rules(&rules).unwrap();
            state.config_snapshot = None;
        }
        let before = profile.snapshot_since(None).unwrap();
        let current = before["config_revision"].as_u64().unwrap();
        let login = profile
            .doubao_web_login_for(current, Some("a"), &cancel)
            .unwrap();
        assert!(login.confirm(b"sessionid=synthetic").unwrap());
        let after = profile.snapshot_since(None).unwrap();
        assert_eq!(after["presets"], before["presets"]);
        assert_eq!(after["rules"], before["rules"]);
    }

    #[tokio::test]
    async fn native_doubao_denial_expiry_cancel_and_retry_reopen_the_expected_profile() {
        let parent = tempfile::tempdir().unwrap();
        let profile = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let snapshot = profile.snapshot_since(None).unwrap();
        let rev = snapshot["config_revision"].as_u64().unwrap();
        for outcome in ["cancel", "refused", "expired", "confirmed"] {
            let routes = if outcome == "cancel" {
                vec!["issue"]
            } else {
                vec!["issue", outcome]
            };
            let (auth, server) = fixture(&routes).await;
            let cancel = CancellationToken::new();
            let mut issued = 0;
            let result = profile
                .scan_doubao_with(&auth, rev, None, cancel.clone(), |event| {
                    if let ScanUpdate::Issued { png, expires_at } = event {
                        assert!(png.starts_with(b"\x89PNG") && expires_at > Instant::now());
                        issued += 1;
                        if outcome == "cancel" {
                            cancel.cancel();
                        }
                    }
                    Ok(())
                })
                .await;
            server.await.unwrap();
            assert_eq!(issued, 1);
            assert_eq!(
                result.is_ok(),
                outcome == "confirmed",
                "{outcome}: {result:?}"
            );
            let snapshot = profile.snapshot_since(None).unwrap();
            let connected = snapshot["connections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["settings"]["provider"] == "doubao" && c["has_credential"] == true);
            assert_eq!(connected, outcome == "confirmed");
        }
        drop(profile);
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let view = reopened.snapshot_since(None).unwrap();
        assert!(view["presets"].as_array().unwrap().iter().any(|p| p["provider"] == "doubao" && p["id"] == view["rules"]["default_preset_id"]));
        let (auth, server) = fixture(&[]).await;
        assert!(
            reopened
                .scan_doubao_with(
                    &auth,
                    view["config_revision"].as_u64().unwrap(),
                    None,
                    CancellationToken::new(),
                    |_| panic!("offline profile issued QR")
                )
                .await
                .is_err()
        );
        server.await.unwrap();
    }
}
