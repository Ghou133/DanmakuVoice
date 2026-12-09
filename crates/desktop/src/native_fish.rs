use super::*;
use crate::OfflinePreview;

pub enum Request {
    Verify(Zeroizing<String>),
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
    pub async fn fish_request(
        &self,
        revision: u64,
        request: Request,
    ) -> Result<(Value, Option<String>), String> {
        let _change = self.changes.lock().await;
        check(&*self.app.lock()?, revision)?;
        let mut title = None;
        match request {
            Request::Verify(mut key) => {
                let mut payload = json!({"credential":std::mem::take(&mut *key)});
                self.app
                    .store_verified_fish(&mut payload, Some(revision), |secret| async move {
                        fish::verify_api_key(&secret, &CancellationToken::new())
                            .await
                            .map_err(display)
                    })
                    .await?;
            }
            Request::Lookup(connection, model) => {
                let result = self
                    .app
                    .read_fish_model(&json!({"connection_id":connection,"id_or_url":model}))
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
