use super::*;
use crate::OfflinePreview;
pub use danmakuvoice_engine::tts::fish::{API_KEYS_URL, DISCOVERY_URL};

pub enum Request {
    Verify(Option<String>, Zeroizing<String>),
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
        let _change = self.changes.lock().await;
        check(&*self.app.lock()?, revision)?;
        let mut title = None;
        match request {
            Request::Verify(connection, mut key) => {
                let cancel = self.app.shutdown_token()?;
                let mut payload =
                    json!({"connection_id":connection,"credential":std::mem::take(&mut *key)});
                self.app
                    .store_verified_fish(&mut payload, Some(revision), |secret| async move {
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
                    .await?;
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
                title = result["name"].as_str().map(str::to_owned);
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
            }
        }
        Ok((self.app.snapshot()?, title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
