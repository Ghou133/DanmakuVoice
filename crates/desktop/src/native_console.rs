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
    #[cfg(feature = "qa-broadcast")]
    pub(super) fn fixture_owner(self, epoch: u64) -> bool {
        self.account_epoch == epoch && self.uid == Some(42)
    }
    /// Session expiry clears the own room and advances the console epoch.
    /// Only the expiry notice may survive that transition, never room data.
    pub fn same_login_and_selection(self, other: Self) -> bool {
        self.uid == other.uid
            && self.account_epoch == other.account_epoch
            && self.selected == other.selected
    }
    pub fn same_account_room(self, other: Self) -> bool {
        self.same_login_and_selection(other) && self.epoch == other.epoch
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

#[derive(Clone, Debug)]
pub struct FaceTicket {
    pub id: uuid::Uuid,
    pub scope: ConsoleScope,
    pub area: u64,
    pub pixels: std::sync::Arc<crate::NativeQrPixels>,
    pub expires: std::time::Instant,
    pub poll: bool,
}
pub type StreamField = Zeroizing<String>;
pub enum ConsoleOutcome {
    Updated(Value),
    Face(FaceTicket),
    Checked(bool),
    Revealed(Zeroizing<String>, Zeroizing<String>),
    Forgotten,
}

#[derive(Debug)]
pub enum ConsoleAction {
    Check(uuid::Uuid),
    Resume(uuid::Uuid),
    Reveal,
    Forget,
    Refresh,
    Update { title: String, area: u64 },
    Start(u64),
    SaveAndStart { title: String, area: u64 },
    Stop,
}
impl OfflinePreview {
    /// A background observation must not hold the changes lock, suspend
    /// reception or take the busy slot for explicit broadcast commands.
    /// False means a newer operation or a changed account superseded it.
    pub async fn observe_own_room(&self, scope: ConsoleScope) -> Result<bool, String> {
        let allowed = |state: &crate::app::Controller| {
            let b = &state.broadcast;
            state.prefs.broadcast_console
                && !b.busy
                && b.native_face.is_none()
                && b.face_challenge.is_none()
                && b.face_image.is_none()
                && scope.check(state).is_ok()
        };
        let (session, device, request, cancel, need_areas) = {
            let mut state = self.app.lock()?;
            if !allowed(&state) {
                return Ok(false);
            }
            let Some(session) = state
                .store
                .load_bili_session()
                .map_err(display)?
                .filter(|session| Some(session.user_id()) == scope.uid)
            else {
                return Ok(false);
            };
            let device = state
                .store
                .load_or_create_livehime_device()
                .map_err(display)?;
            let b = &mut state.broadcast;
            b.observation = b.observation.wrapping_add(1);
            (
                session,
                device,
                b.observation,
                b.cancel.clone(),
                b.areas.is_empty(),
            )
        };
        let client = self
            .app
            .broadcast_client(device, Some(scope), session.user_id())?
            .for_room(scope.room);
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(false),
            result = async {
                let room = client.own_room(&session).await?;
                let areas = if need_areas { Some(client.areas().await?) } else { None };
                Ok::<_, BiliError>((room, areas))
            } => result,
        };
        let mut state = self.app.lock()?;
        if state.broadcast.observation != request || !allowed(&state) {
            return Ok(false);
        }
        let (room, areas) = result.map_err(|error| {
            if matches!(error, BiliError::SessionExpired) {
                state.broadcast.invalidate();
            }
            display(error)
        })?;
        if room.live_status != 1 {
            state.broadcast.credentials = None;
            state.broadcast.native_private_scope = None;
        }
        state.broadcast.room = Some(room);
        if let Some(areas) = areas {
            state.broadcast.areas = areas;
        }
        state.observe_broadcast_room(crate::app::broadcast_sessions::observed_now())?;
        Ok(true)
    }

    pub async fn console_action(
        &self,
        scope: ConsoleScope,
        action: ConsoleAction,
    ) -> Result<ConsoleOutcome, String> {
        if !matches!(action, ConsoleAction::Refresh | ConsoleAction::Forget) && scope.room.is_none()
        {
            return Err("请先读取本人直播间".into());
        }
        let _serial = self.changes.lock().await;
        let resume = matches!(action, ConsoleAction::Resume(_));
        let checked_id = if let ConsoleAction::Check(id) = action {
            Some(id)
        } else {
            None
        };
        let check = checked_id.is_some();
        let starting = matches!(
            action,
            ConsoleAction::Start(_) | ConsoleAction::SaveAndStart { .. }
        ) || resume;
        let (command, payload) = match action {
            ConsoleAction::Check(id) | ConsoleAction::Resume(id) => {
                let mut state = self.app.lock()?;
                scope.check(&state)?;
                let ticket = state
                    .broadcast
                    .native_face
                    .as_ref()
                    .filter(|t| {
                        t.id == id
                            && t.scope == scope
                            && t.expires > std::time::Instant::now()
                            && t.poll
                            && state
                                .broadcast
                                .room
                                .as_ref()
                                .is_some_and(|r| r.area_id == t.area && r.live_status != 1)
                    })
                    .ok_or("验证已取消、过期或房间已变更，请重新开播")?;
                let area = ticket.area;
                if resume {
                    if !std::mem::take(&mut state.broadcast.native_verified) {
                        return Err("请先完成本人验证".into());
                    }
                    state.broadcast.native_face = None;
                    (
                        "bili.broadcast.start",
                        json!({"confirmed":true,"area_id":area}),
                    )
                } else {
                    ("bili.broadcast.face.check", json!({}))
                }
            }
            ConsoleAction::Forget => ("bili.broadcast.forget", json!({})),
            ConsoleAction::Reveal => ("bili.broadcast.credentials", json!({"confirmed":true})),
            ConsoleAction::Refresh => ("bili.broadcast.refresh", json!({})),
            ConsoleAction::Update { title, area } => (
                "bili.broadcast.update",
                json!({"confirmed":true,"title":title,"area_id":area}),
            ),
            ConsoleAction::SaveAndStart { title, area } => {
                self.app
                    .broadcast_scoped(
                        "bili.broadcast.update",
                        &json!({"confirmed":true,"title": title,"area_id":area}),
                        Some(scope),
                    )
                    .await?;
                (
                    "bili.broadcast.start",
                    json!({"confirmed":true,"area_id":area}),
                )
            }
            ConsoleAction::Start(area) => (
                "bili.broadcast.start",
                json!({"confirmed":true,"area_id":area}),
            ),
            ConsoleAction::Stop => ("bili.broadcast.stop", json!({"confirmed":true})),
        };
        let mut value = self
            .app
            .broadcast_scoped(command, &payload, Some(scope))
            .await?;
        if command == "bili.broadcast.forget" {
            return Ok(ConsoleOutcome::Forgotten);
        }
        if command == "bili.broadcast.credentials" {
            let take = |v: &mut Value| match v.take() {
                Value::String(s) => Ok(Zeroizing::new(s)),
                _ => Err("推流信息不可用".to_string()),
            };
            return Ok(ConsoleOutcome::Revealed(
                take(&mut value["address"])?,
                take(&mut value["stream_key"])?,
            ));
        }
        if check || starting {
            let mut state = self.app.lock()?;
            scope.check(&state)?;
            if let Some(ticket) = state.broadcast.native_face.as_mut() {
                if check {
                    if Some(ticket.id) != checked_id || ticket.expires <= std::time::Instant::now()
                    {
                        return Err("验证等待已超时，请重新开播".into());
                    }
                    state.broadcast.native_verified = value["verified"] == true;
                    return Ok(ConsoleOutcome::Checked(state.broadcast.native_verified));
                }
                if resume {
                    ticket.poll = false;
                }
                return Ok(ConsoleOutcome::Face(ticket.clone()));
            }
            if check {
                return Err("验证已取消".into());
            }
        }
        Ok(ConsoleOutcome::Updated(value))
    }

    #[cfg(all(feature = "qa-broadcast", feature = "qa-native-chat"))]
    pub fn use_resident_console_peer(&self) -> Result<(), String> {
        let mut state = self.app.lock()?;
        let Some((port, epoch)) = state.chat_fixture else {
            return Err("缺少本机测试会话".into());
        };
        if !state.isolated_preview
            || !state.network_disabled
            || !state.saved_account_qr
            || state.bili_user_id != Some(42)
            || state.bili_profile_epoch != epoch
        {
            return Err("需要隔离的合成账号 42".into());
        }
        state.broadcast_fixture = Some((port, epoch));
        Ok(())
    }

    #[cfg(feature = "qa-broadcast")]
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
        state.broadcast_fixture = Some((port, state.bili_profile_epoch));
        Ok(())
    }
}

#[cfg(all(test, feature = "qa-broadcast"))]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn passive_owner_reads_do_not_block_writes_and_retire_stale_replies() {
        for change in ["same", "logout", "room", "manual", "disabled", "expired"] {
            let dir = tempfile::tempdir().unwrap();
            let preview = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
            let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            preview
                .seed_broadcast_fixture(server.local_addr().unwrap().port())
                .unwrap();
            let scope = ConsoleScope::new(&preview.app.lock().unwrap(), None);
            let peer = async {
                let fresh = json!({"code":0,"data":{"uid":42,"room_id":123,"title":"fixture","parent_area_id":2,"area_id":3,"live_status":1}});
                let responses = if change == "expired" {
                    vec![json!({"code":-101})]
                } else {
                    vec![
                        json!({"code":0,"data":{"room_id":123}}),
                        fresh,
                        json!({"code":0,"data":[{"id":"2","name":"group","list":[{"id":"3","name":"fixture","lock_status":"0"}]}]}),
                    ]
                };
                for (step, response) in responses.into_iter().enumerate() {
                    let (mut socket, _) = server.accept().await.unwrap();
                    let mut bytes = [0; 4096];
                    let n = socket.read(&mut bytes).await.unwrap();
                    assert!(bytes[..n].starts_with(b"GET "));
                    assert!(preview.changes.try_lock().is_ok());
                    if step == 1 {
                        let mut state = preview.app.lock().unwrap();
                        assert!(!state.broadcast.busy);
                        match change {
                            "logout" => state.bili_profile_epoch += 1,
                            "room" => {
                                let mut live = state.store.load_live_settings().unwrap();
                                live.room_id = Some(999);
                                state.store.save_live_settings(&live).unwrap();
                            }
                            "manual" => state.broadcast.observation += 1,
                            "disabled" => state.prefs.broadcast_console = false,
                            _ => {}
                        }
                    }
                    let body = response.to_string();
                    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
                }
            };
            let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(preview.observe_own_room(scope), peer)
            })
            .await
            .unwrap();
            let state = preview.app.lock().unwrap();
            if change == "expired" {
                assert!(result.unwrap_err().contains("[DV-B09]"));
                assert!(!scope.same_account_room(ConsoleScope::new(&state, None)));
            } else {
                assert_eq!(result.unwrap(), change == "same", "{change}");
            }
            assert_eq!(state.broadcast.room.is_some(), change == "same", "{change}");
            if change == "same" {
                assert_eq!(state.broadcast.room.as_ref().unwrap().room_id, 123);
                assert!(state.broadcast_session.active(Some(42), Some(123)));
                assert_eq!(state.broadcast.areas.len(), 1);
            }
        }
    }

    #[tokio::test]
    async fn stopping_the_platform_keeps_the_existing_receive_worker_delivering() {
        let dir = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
        let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        preview
            .seed_broadcast_fixture(server.local_addr().unwrap().port())
            .unwrap();
        let live = std::sync::Arc::new(
            danmakuvoice_engine::live::LiveController::new_receive_only(dir.path()).unwrap(),
        );
        let sender = live.start_offline(123).await.unwrap();
        let scope = {
            let mut state = preview.app.lock().unwrap();
            state.live = Some(live.clone());
            state.broadcast.room = Some(BroadcastRoom {
                room_id: 123,
                title: "fixture".into(),
                area_id: 86,
                parent_area_id: 2,
                live_status: 1,
                live_since: None,
            });
            ConsoleScope::new(&state, None)
        };
        let peer = async {
            for reply in [
                json!({"code":0,"data":{"room_id":123}}),
                json!({"code":0,"data":{"uid":42,"room_id":123,"title":"fixture","parent_area_id":2,"area_id":86,"live_status":1}}),
                json!({"code":0}),
            ] {
                let (mut stream, _) = server.accept().await.unwrap();
                let mut bytes = [0u8; 8192];
                assert!(stream.read(&mut bytes).await.unwrap() > 0);
                let body = reply.to_string();
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(preview.console_action(scope, ConsoleAction::Stop), peer)
        })
        .await
        .unwrap();
        assert!(result.is_ok());
        assert!(live.snapshot().running);
        let mut updates = live.subscribe();
        sender
            .send(danmakuvoice_engine::model::LiveEvent::danmaku(
                123,
                Some(11),
                "合成用户",
                "下播后收到",
            ))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            loop {
                if updates
                    .borrow_and_update()
                    .recent_events
                    .iter()
                    .any(|e| e.message == "下播后收到")
                {
                    break;
                }
                updates.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            preview
                .app
                .lock()
                .unwrap()
                .broadcast
                .room
                .as_ref()
                .unwrap()
                .live_status,
            0
        );
        live.stop().await.unwrap();
    }

    #[tokio::test]
    async fn expired_replaced_and_wrong_owner_face_tickets_cannot_resume_or_reveal() {
        for change in ["expired", "replaced", "account", "room"] {
            let dir = tempfile::tempdir().unwrap();
            let preview = OfflinePreview::open_account_profile(Some(dir.path())).unwrap();
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            preview
                .seed_broadcast_fixture(listener.local_addr().unwrap().port())
                .unwrap();
            let (scope, id) = {
                let mut s = preview.app.lock().unwrap();
                s.broadcast.room = Some(BroadcastRoom {
                    room_id: 123,
                    title: "fixture".into(),
                    area_id: 86,
                    parent_area_id: 2,
                    live_status: 0,
                    live_since: None,
                });
                let scope = ConsoleScope::new(&s, None);
                let id = uuid::Uuid::new_v4();
                s.broadcast.native_face = Some(FaceTicket {
                    id: if change == "replaced" {
                        uuid::Uuid::new_v4()
                    } else {
                        id
                    },
                    scope,
                    area: 86,
                    poll: true,
                    pixels: std::sync::Arc::new(
                        crate::NativeQrPixels::from_url("synthetic-only://face").unwrap(),
                    ),
                    expires: std::time::Instant::now()
                        + std::time::Duration::from_secs(if change == "expired" { 0 } else { 120 }),
                });
                s.broadcast.native_verified = true;
                s.broadcast.native_private_scope = Some(scope);
                s.broadcast.credentials = Some(PushCredentials {
                    address: "fixture-address".into(),
                    stream_key: "fixture-key".into(),
                });
                if change == "account" {
                    s.bili_profile_epoch += 1;
                }
                if change == "room" {
                    s.broadcast.room.as_mut().unwrap().room_id = 234;
                }
                (scope, id)
            };
            assert!(
                preview
                    .console_action(scope, ConsoleAction::Resume(id))
                    .await
                    .is_err()
            );
            if matches!(change, "account" | "room") {
                assert!(
                    preview
                        .console_action(scope, ConsoleAction::Reveal)
                        .await
                        .is_err()
                );
                let view = preview.snapshot_since(None).unwrap();
                assert_eq!(view["broadcast"]["has_stream_key"], false);
                assert!(preview.app.lock().unwrap().broadcast.native_face.is_none());
            }
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
    }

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
            let scope = ConsoleScope::new(&preview.app.lock().unwrap(), None);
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
            assert!(result.err().unwrap().contains("账号或房间已变化"));
            assert!(preview.app.lock().unwrap().broadcast.room.is_none());
        }
    }
}
