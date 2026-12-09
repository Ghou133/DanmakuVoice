use super::*;
use crate::OfflinePreview;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleScope {
    pub uid: Option<u64>,
    account_epoch: u64,
    pub selected: Option<u64>,
    pub room: Option<u64>,
    epoch: u64,
}
impl ConsoleScope {
    pub(in crate::app) fn new(state: &crate::app::Controller, selected: Option<u64>) -> Self {
        Self {
            uid: state.bili_user_id,
            account_epoch: state.bili_profile_epoch,
            selected,
            room: state.broadcast.room.as_ref().map(|r| r.room_id),
            epoch: state.broadcast.epoch,
        }
    }
    pub fn same_account_room(self, other: Self) -> bool {
        self.uid == other.uid
            && self.account_epoch == other.account_epoch
            && self.selected == other.selected
            && self.epoch == other.epoch
    }
    pub(super) fn check(self, state: &crate::app::Controller) -> Result<(), String> {
        if !state.saved_account_qr
            || state.shutdown.is_cancelled()
            || self.uid.is_none()
            || self
                != Self::new(
                    state,
                    state.store.load_live_settings().map_err(display)?.room_id,
                )
        {
            return Err("账号或房间已变化，请重新读取本人直播间".into());
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum ConsoleAction {
    Refresh,
    Update { title: String, area: u64 },
    Start(u64),
    Stop,
}
impl OfflinePreview {
    pub async fn console_action(
        &self,
        scope: ConsoleScope,
        action: ConsoleAction,
    ) -> Result<Value, String> {
        if !matches!(action, ConsoleAction::Refresh) && scope.room.is_none() {
            return Err("请先读取本人直播间".into());
        }
        let (command, payload) = match action {
            ConsoleAction::Refresh => ("bili.broadcast.refresh", json!({})),
            ConsoleAction::Update { title, area } => (
                "bili.broadcast.update",
                json!({"confirmed":true,"title":title,"area_id":area}),
            ),
            ConsoleAction::Start(area) => (
                "bili.broadcast.start",
                json!({"confirmed":true,"area_id":area}),
            ),
            ConsoleAction::Stop => ("bili.broadcast.stop", json!({"confirmed":true})),
        };
        self.app
            .broadcast_scoped(command, &payload, Some(scope))
            .await
    }

    #[cfg(feature = "qa-viewer-history")]
    pub fn seed_broadcast_fixture(&self, port: u16) -> Result<(), String> {
        let session = BiliSession::from_secret_payload(
            br#"{"user_id":42,"sessdata":"fictional-session","bili_jct":"fictional-csrf"}"#,
        )
        .map_err(display)?;
        let mut state = self.app.lock()?;
        if !state.saved_account_qr || state.bili_user_id.is_some() {
            return Err("需要新的合成档案".into());
        }
        state.store.save_bili_session(&session).map_err(display)?;
        state.bili_user_id = Some(42);
        state.prefs.broadcast_console = true;
        state.obs_activity.fixture_port = Some(port);
        Ok(())
    }
}

#[cfg(all(test, feature = "qa-viewer-history"))]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn stale_console_refresh_after_room_or_account_change_does_not_install_old_room() {
        for change_account in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let preview = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
            let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            preview
                .seed_broadcast_fixture(server.local_addr().unwrap().port())
                .unwrap();
            let scope = ConsoleScope::new(&*preview.app.lock().unwrap(), None);
            let run = preview.console_action(scope, ConsoleAction::Refresh);
            let serve = async {
                for (step,body) in [json!({"code":0,"data":{"room_id":123}}),json!({"code":0,"data":{"uid":42,"room_id":123,"title":"fixture","parent_area_id":2,"area_id":3,"live_status":0}}),json!({"code":0,"data":[{"id":"2","name":"group","list":[{"id":"3","name":"fixture","lock_status":"0"}]}]})].into_iter().enumerate() {
                    let (mut socket,_)=server.accept().await.unwrap();
                    let mut bytes=[0;4096];let n=socket.read(&mut bytes).await.unwrap();assert!(bytes[..n].starts_with(b"GET "));
                    if step==2 {
                        let mut state=preview.app.lock().unwrap();
                        if change_account {state.bili_profile_epoch+=1;} else {
                            let mut settings=state.store.load_live_settings().unwrap();
                            settings.room_id=Some(234);state.store.save_live_settings(&settings).unwrap();
                        }
                    }
                    let body=body.to_string();
                    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
                }
            };
            let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                tokio::join!(run, serve)
            })
            .await
            .unwrap();
            assert!(result.unwrap_err().contains("账号或房间已变化"));
            assert!(preview.app.lock().unwrap().broadcast.room.is_none());
        }
    }
}
