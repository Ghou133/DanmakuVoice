use super::*;
use crate::OfflinePreview;
pub use danmakuvoice_engine::tts::fish::{API_KEYS_URL, DISCOVERY_URL};

pub enum Request {
    Verify(Option<String>, Zeroizing<String>),
    /// Refresh a saved connection without creating voices or selecting a default.
    Reauthorize(String, Zeroizing<String>),
    Lookup(String, String),
    Save(String, String, String),
}

pub(super) fn check(state: &Controller, revision: u64) -> Result<(), String> {
    if !state.saved_account_qr
        || !state.isolated_preview
        || state.shutdown.is_cancelled()
        || state.stopping
        || state.reconfiguring
    {
        return Err("当前档案不允许 Fish Audio 操作".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("声音设置已更新，请重新打开 Fish Audio".into());
    }
    Ok(())
}

impl OfflinePreview {
    #[cfg(feature = "qa-audio-output")]
    pub fn open_fish_fixture(directory: tempfile::TempDir, port: u16) -> Result<Self, String> {
        let mut profile =
            Self::from_profile(crate::native_profile::Profile::Temporary(directory), true)?;
        profile.fish_fixture = Some(port);
        Ok(profile)
    }

    pub async fn fish_request(
        &self,
        revision: u64,
        request: Request,
    ) -> Result<(Value, Option<String>), String> {
        self.fish_request_with_verify(revision, request, |secret| async move {
            let cancel = self.app.shutdown_token()?;
            #[cfg(feature = "qa-audio-output")]
            if let Some(port) = self.fish_fixture {
                return fish::verify_fixture(&secret, port, &cancel)
                    .await
                    .map_err(display);
            }
            fish::verify_api_key(&secret, &cancel)
                .await
                .map_err(display)
        })
        .await
    }

    async fn fish_request_with_verify<F, Fut>(
        &self,
        revision: u64,
        request: Request,
        verify: F,
    ) -> Result<(Value, Option<String>), String>
    where
        F: FnOnce(Zeroizing<String>) -> Fut,
        Fut: std::future::Future<Output = Result<(), String>>,
    {
        let _change = self.changes.lock().await;
        check(&*self.app.lock()?, revision)?;
        let (purpose, connection, mut key) = match request {
            Request::Verify(connection, key) => (VoiceLoginPurpose::Setup, connection, key),
            Request::Reauthorize(connection, key) => {
                (VoiceLoginPurpose::Reauthorize, Some(connection), key)
            }
            Request::Lookup(connection, model) => {
                let result = self
                    .app
                    .read_fish_model(
                        &json!({"connection_id":connection,"id_or_url":model}),
                        #[cfg(feature = "qa-audio-output")]
                        self.fish_fixture,
                    )
                    .await?;
                check(&*self.app.lock()?, revision)?;
                return Ok((
                    self.app.snapshot()?,
                    result["name"].as_str().map(str::to_owned),
                ));
            }
            Request::Save(connection, model, name) => {
                let mut state = self.app.lock()?;
                check(&state, revision)?;
                if state
                    .store
                    .connection_credential(&connection)
                    .map_err(display)?
                    .is_none()
                {
                    return Err("请先验证 API Key".into());
                }
                state
                    .store
                    .with_savepoint(|store| {
                        let preset = store.save_fish_voice(&connection, &model, &name)?;
                        Controller::ensure_first_default_in(store, Some(&preset.id))
                    })
                    .map_err(display)?;
                state.config_snapshot = None;
                drop(state);
                return Ok((self.app.snapshot()?, None));
            }
        };
        let mut payload =
            json!({"connection_id":connection,"credential":std::mem::take(&mut *key)});
        self.app
            .store_verified_fish(&mut payload, Some((revision, purpose)), verify)
            .await?;
        Ok((self.app.snapshot()?, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fish_reauthorization_keeps_voices_and_missing_default_while_setup_selects_one() {
        let parent = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let revision = |snapshot: &Value| snapshot["config_revision"].as_u64().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        let setup = Request::Verify(None, String::from("offline-synthetic-fixture").into());
        let (configured, _) = preview
            .fish_request_with_verify(revision(&initial), setup, |_| async { Ok(()) })
            .await
            .unwrap();
        assert!(configured["rules"]["default_preset_id"].is_string());
        let id = configured["connections"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        {
            let mut state = preview.app.lock().unwrap();
            let mut rules = state.store.load_rules().unwrap();
            rules.default_preset_id = None;
            rules.default_preset_explicitly_cleared = false;
            rules.preferred_presets.clear();
            state.store.save_rules(&rules).unwrap();
            state.config_snapshot = None;
        }
        let before = preview.snapshot_since(None).unwrap();
        let request =
            Request::Reauthorize(id.clone(), String::from("sk-test-only-placeholder").into());
        let (after, _) = preview
            .fish_request_with_verify(revision(&before), request, |_| async { Ok(()) })
            .await
            .unwrap();
        assert_eq!(after["presets"], before["presets"]);
        assert_eq!(after["rules"], before["rules"]);
        let value = preview
            .app
            .lock()
            .unwrap()
            .store
            .connection_credential(&id)
            .unwrap()
            .unwrap();
        assert!(value.as_bytes() == b"sk-test-only-placeholder");

        let ordinary = Request::Verify(Some(id), String::from("offline-synthetic-fixture").into());
        let (restored, _) = preview
            .fish_request_with_verify(revision(&after), ordinary, |_| async { Ok(()) })
            .await
            .unwrap();
        assert_eq!(
            restored["rules"]["default_preset_id"],
            configured["rules"]["default_preset_id"]
        );
    }

    #[tokio::test]
    async fn fish_reauthorization_rejects_invalid_targets_before_verification() {
        let parent = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        let before = preview.ensure_demo_preset().await.unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let other = before["connections"][0]["id"].as_str().unwrap();
        for id in ["", "missing", other] {
            let request = Request::Reauthorize(
                id.to_owned(),
                String::from("offline-synthetic-fixture").into(),
            );
            let result = preview
                .fish_request_with_verify(rev, request, |_| async {
                    panic!("an invalid target reached verification")
                })
                .await;
            assert!(matches!(result, Err(message) if message == "Fish Audio 连接不存在"));
        }
        let after = preview.snapshot_since(None).unwrap();
        assert_eq!(after["connections"], before["connections"]);
        assert_eq!(after["presets"], before["presets"]);
        assert_eq!(after["rules"], before["rules"]);
    }

    #[tokio::test]
    async fn c12_fish_offline_profile_denies_before_http() {
        let preview = OfflinePreview::open().unwrap();
        let rev = preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        assert!(
            preview
                .fish_request(
                    rev,
                    Request::Verify(None, String::from("offline-synthetic-fixture").into())
                )
                .await
                .unwrap_err()
                .contains("不允许")
        );
        assert_eq!(
            preview.snapshot_since(None).unwrap()["connections"],
            json!([])
        );
    }
}
