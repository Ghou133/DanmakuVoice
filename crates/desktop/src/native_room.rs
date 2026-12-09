//! Enter a reviewed account room on the saved window's existing controller.
use super::*;
use danmakuvoice_engine::{
    live::LiveSnapshot,
    live_history::{HistoryItem, HistoryStats, LiveHistory},
};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeRoomEntry {
    pub uid: u64,
    pub room: u64,
    pub revision: u64,
    pub speech: bool,
}

/// Identifies the connection, even when a same-room reconnect retains the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeRoomSession {
    profile: uuid::Uuid,
    generation: u64,
}

/// The account and receiving session shown when the user requested sign-out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeLogout {
    pub uid: u64,
    pub revision: u64,
    pub session: Option<NativeRoomSession>,
}

impl NativeLogout {
    pub(super) fn check(&self, state: &Controller) -> Result<(), String> {
        if !state.saved_account_qr
            || state.shutdown.is_cancelled()
            || state.stopping
            || state.connecting
            || state.bili_user_id != Some(self.uid)
            || state.config_snapshot.is_none()
            || state.config_revision != self.revision
            || self.session.map(|s| s.generation)
                != state.live.as_ref().map(|_| state.live_generation)
            || state
                .native_bili_qr
                .as_ref()
                .is_some_and(|slot| !slot.status.terminal())
        {
            return Err("账号、接收会话或设置已变化，请重新确认".into());
        }
        Ok(())
    }
}

impl NativeRoomSession {
    #[cfg(feature = "qa-native-login")]
    pub fn fixture(generation: u64) -> Self {
        Self {
            profile: uuid::Uuid::nil(),
            generation,
        }
    }

    pub(super) fn matches(self, profile: uuid::Uuid, generation: u64) -> bool {
        self.profile == profile && self.generation == generation
    }
}

#[derive(Clone, Debug)]
pub struct NativeRoomFrame {
    pub session: NativeRoomSession,
    pub account_uid: u64,
    pub running: bool,
    pub status: &'static str,
    pub history: HistoryStats,
    pub latest: Option<LiveEvent>,
    pub recent_history: Vec<HistoryItem>,
    emote_urls: std::collections::HashMap<String, String>,
    speaking: Option<LiveEvent>,
    clock: Option<(u64, danmakuvoice_engine::audio::AudioProgressReader)>,
}

impl NativeRoomFrame {
    pub fn emote_url(&self, token: &str) -> Option<&str> {
        self.emote_urls.get(token).map(String::as_str)
    }

    pub fn caption_speaking(&self) -> bool {
        self.running && self.speaking.is_some() && self.clock.is_some()
    }

    pub fn caption_fraction(&self) -> Option<f32> {
        let (job, reader) = self.clock.as_ref()?;
        reader.fraction_for(*job)
    }

    pub fn featured(&self) -> Option<&LiveEvent> {
        self.speaking.as_ref().or(self.latest.as_ref())
    }
}

pub struct NativeRoomUpdates {
    session: NativeRoomSession,
    uid: u64,
    rx: watch::Receiver<LiveSnapshot>,
    history: LiveHistory,
    source: std::sync::Weak<LiveController>,
    app: std::sync::Weak<Mutex<Controller>>,
    queue: Option<watch::Receiver<QueueSnapshot>>,
}

impl NativeRoomUpdates {
    pub async fn audience_feed(&self) -> Option<danmakuvoice_engine::audience::AudienceFeed> {
        self.source.upgrade()?.audience_feed().await
    }

    pub async fn changed(&mut self) -> bool {
        if let Some(queue) = self.queue.as_mut() {
            tokio::select! {
                result = self.rx.changed() => return result.is_ok(),
                result = queue.changed() => {
                    if result.is_ok() {return true;}
                    self.queue = None;
                }
            }
        }
        self.rx.changed().await.is_ok()
    }

    fn output_reader(&self) -> Option<danmakuvoice_engine::audio::AudioProgressReader> {
        let app = self.app.upgrade()?;
        let state = app.lock().ok()?;
        let source = self.source.upgrade()?;
        if state.live_generation != self.session.generation
            || state.stopping
            || state.live_receive_only
            || state.shutdown.is_cancelled()
            || !state
                .live
                .as_ref()
                .is_some_and(|live| Arc::ptr_eq(live, &source))
        {
            return None;
        }
        Some(state.audio.as_ref()?.writer.progress_reader())
    }

    pub fn frame(&mut self) -> NativeRoomFrame {
        self.frame_with_output(Self::output_reader)
    }

    pub(super) fn frame_with_output(
        &mut self,
        reader: impl FnOnce(&Self) -> Option<danmakuvoice_engine::audio::AudioProgressReader>,
    ) -> NativeRoomFrame {
        if self.queue.is_none() {
            self.queue = self.source.upgrade().and_then(|live| live.playback_state());
        }
        let live = self.rx.borrow_and_update();
        let speaking = self.queue.as_mut().and_then(|queue| {
            let snapshot = queue.borrow_and_update();
            let job = snapshot.current.as_ref()?;
            let event = &job.preview.event;
            (live.running && job.origin == JobOrigin::Live && live.room_id == Some(event.room_id))
                .then(|| (job.id, event.clone()))
        });
        let running = live.running;
        let status = room_state(&live.room_state).0;
        let latest = live.recent_events.last().cloned();
        // Dictionary markers use the first matching received token across the
        // bounded live snapshot, including messages outside the four-row peek.
        let mut emote_urls = std::collections::HashMap::new();
        for emote in live.recent_events.iter().flat_map(|event| &event.emotes) {
            emote_urls
                .entry(emote.text.clone())
                .or_insert_with(|| emote.url.clone());
        }
        let recent_count = live.recent_events.len().min(4);
        drop(live);
        let clock = speaking
            .as_ref()
            .and_then(|(job, _)| reader(self).map(|clock| (*job, clock)));
        let history = self.history.stats();
        let recent_history = if recent_count == 0 {
            Vec::new()
        } else {
            self.history
                .page(
                    &history.session_id,
                    history.messages.checked_add(1),
                    recent_count,
                    None,
                )
                .map(|page| page.items)
                .unwrap_or_default()
        };
        NativeRoomFrame {
            session: self.session,
            account_uid: self.uid,
            speaking: speaking.map(|(_, event)| event),
            clock,
            running,
            status,
            history,
            recent_history,
            emote_urls,
            latest,
        }
    }
}

pub(super) async fn start_transport(
    live: Arc<LiveController>,
    room: u64,
    session: Option<BiliSession>,
) -> Result<(), String> {
    live.start(room, session).await.map_err(display)
}

impl crate::OfflinePreview {
    pub fn current_account_session(&self) -> Result<Option<NativeRoomSession>, String> {
        let state = self.app.lock()?;
        Ok(state.live.as_ref().map(|_| NativeRoomSession {
            profile: self.instance_id,
            generation: state.live_generation,
        }))
    }

    pub async fn logout_account(&self, reviewed: NativeLogout) -> Result<(), String> {
        if reviewed
            .session
            .is_some_and(|s| s.profile != self.instance_id)
        {
            return Err("接收会话已变化，请重新确认".into());
        }
        let _changes = self.changes.lock().await;
        let _transition = self.app.begin_reconfiguration()?;
        self.app.logout_bili(Some(reviewed)).await
    }

    /// Editing the selected number is not proof that it belongs to the saved
    /// account. Only a successful own-room lookup can bind the owner again.
    pub async fn edit_room_number(&self, revision: u64, number: u64) -> Result<Value, String> {
        let _serial = self.changes.lock().await;
        let _transition = self.app.begin_reconfiguration()?;
        {
            let mut state = self.app.lock()?;
            if !state.saved_account_qr
                || state.shutdown.is_cancelled()
                || state.config_snapshot.is_none()
                || state.config_revision != revision
                || state.live.is_some()
                || state.connecting
                || state.stopping
                || state.qr_busy
                || state
                    .native_bili_qr
                    .as_ref()
                    .is_some_and(|qr| !qr.status.terminal())
            {
                return Err("请先结束登录或接收，再重新核对房间号".into());
            }
            if !(1..=9_007_199_254_740_991).contains(&number) {
                return Err("直播间号无效".into());
            }
            let mut live = state.store.load_live_settings().map_err(display)?;
            if live.room_id != Some(number) {
                let mut prefs = state.prefs.clone();
                prefs.broadcaster_uid = None;
                live.room_id = Some(number);
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_live_settings(&live)?;
                        store.save_desktop_preferences(&prefs)
                    })
                    .map_err(display)?;
                state.prefs = prefs;
                state.config_snapshot = None;
                state.cancel_qr();
                state.broadcast.invalidate();
                state.moderation.invalidate();
                state.chat_send.invalidate();
                state.last_live = LiveSnapshot::default();
                state.live_history = LiveHistory::default();
                state.carried_events.clear();
                state.overlay_broadcast_observation = None;
            }
        }
        self.snapshot_since(None)
    }

    pub async fn enter_account_room(
        &self,
        entry: NativeRoomEntry,
        cancel: &CancellationToken,
    ) -> Result<NativeRoomUpdates, String> {
        self.enter_account_room_with(entry, cancel, start_transport)
            .await
    }

    #[cfg(all(feature = "qa-audio-output", feature = "qa-native-login"))]
    pub async fn enter_memory_room(
        &self,
        entry: NativeRoomEntry,
        scheduler: danmakuvoice_engine::scheduler::SchedulerHandle,
        cancel: &CancellationToken,
        dials: tokio::sync::mpsc::UnboundedSender<danmakuvoice_engine::bilibili::FixtureDial>,
    ) -> Result<NativeRoomUpdates, String> {
        self.app.lock()?.scheduler = Some(scheduler);
        self.enter_account_room_with(entry, cancel, |live, room, _| async move {
            live.start_fixture(room, dials).await.map_err(display)
        })
        .await
    }

    pub(super) async fn enter_account_room_with<F>(
        &self,
        entry: NativeRoomEntry,
        cancel: &CancellationToken,
        start: impl FnOnce(Arc<LiveController>, u64, Option<BiliSession>) -> F,
    ) -> Result<NativeRoomUpdates, String>
    where
        F: std::future::Future<Output = Result<(), String>>,
    {
        let _changes = self.changes.lock().await;
        let app = &self.app;
        let _transition = app.begin_reconfiguration()?;
        let gate = app.lock()?.activity_gate.clone();
        let activity = gate.lock().await;
        let target = {
            let mut state = app.lock()?;
            if !state.saved_account_qr || state.shutdown.is_cancelled() || cancel.is_cancelled() {
                return Err("本次接收未获授权或已取消".into());
            }
            if state.live.is_some()
                || state.connecting
                || state.stopping
                || state.qr_busy
                || state
                    .native_bili_qr
                    .as_ref()
                    .is_some_and(|a| !a.status.terminal())
            {
                return Err("请先结束当前登录或接收操作".into());
            }
            if state.config_snapshot.is_none()
                || state.config_revision != entry.revision
                || state.bili_user_id != Some(entry.uid)
                || state.prefs.broadcaster_uid != Some(entry.uid)
                || state.store.load_live_settings().map_err(display)?.room_id != Some(entry.room)
                || !state
                    .store
                    .load_bili_session()
                    .map_err(display)?
                    .is_some_and(|s| s.user_id() == entry.uid)
            {
                return Err("账号、房间或设置已变化，请重新确认".into());
            }
            if entry.speech {
                state.validate_default_voice()?;
            }
            state.update_onboarding_preferences(|p| p.tts_enabled = entry.speech)?;
            state.cancel_qr();
            OnboardingRoom {
                room_id: entry.room,
                account_epoch: state.bili_profile_epoch,
                stop_epoch: state.explicit_stop_epoch,
                live_generation: state.live_generation,
            }
        };
        let result = async {
            app.connect_under_gate_with(None, None, Some(target), Some(cancel), start)
                .await?;
            let mut state = app.lock()?;
            target.check(&state, target.live_generation.wrapping_add(1))?;
            if cancel.is_cancelled() {
                return Err("直播间连接已取消".into());
            }
            let live = state.live.as_ref().ok_or("直播间未开始接收")?;
            let rx = live.subscribe();
            let source = Arc::downgrade(live);
            if !rx.borrow().running {
                return Err("直播间未开始接收".into());
            }
            state.update_onboarding_preferences(|p| p.onboarding_done = true)?;
            Ok(NativeRoomUpdates {
                session: NativeRoomSession {
                    profile: self.instance_id,
                    generation: state.live_generation,
                },
                uid: entry.uid,
                rx,
                history: state.live_history.clone(),
                source,
                app: Arc::downgrade(&app.0),
                queue: None,
            })
        }
        .await;
        drop(activity);
        if result.is_err() {
            app.stop(false).await?;
        }
        result
    }

    pub async fn stop_account_session(&self, session: NativeRoomSession) -> Result<(), String> {
        if session.profile != self.instance_id {
            return Err("接收会话已变化，请重新确认".into());
        }
        self.stop_profile_room(Some(session.generation)).await
    }

    pub async fn stop_account_room(&self) -> Result<(), String> {
        self.stop_profile_room(None).await
    }

    async fn stop_profile_room(&self, generation: Option<u64>) -> Result<(), String> {
        let _changes = self.changes.lock().await;
        let _transition = self.app.begin_reconfiguration()?;
        if !self.app.lock()?.saved_account_qr {
            return Err("当前窗口没有账号接收会话".into());
        }
        self.app.stop_if_generation(false, generation).await
    }
}

#[cfg(test)]
mod reading_marker_tests {
    use super::*;

    #[test]
    fn frame_keeps_first_emote_outside_the_peek_and_drops_expired_tokens() {
        let mut first = LiveEvent::danmaku(7, None, "viewer", "[x]");
        first.emotes = serde_json::from_value(serde_json::json!([
            {"text":"[x]","url":"https://i0.hdslb.com/bfs/emote/first.png"}
        ]))
        .unwrap();
        let mut snapshot = LiveSnapshot::default();
        snapshot.recent_events.push(first.clone());
        first.emotes[0].url = "https://i0.hdslb.com/bfs/emote/other.png".into();
        snapshot.recent_events.extend(std::iter::repeat_n(first, 5));
        let (tx, rx) = watch::channel(snapshot);
        let mut updates = NativeRoomUpdates {
            session: NativeRoomSession {
                profile: uuid::Uuid::nil(),
                generation: 1,
            },
            uid: 1,
            rx,
            history: Default::default(),
            source: Default::default(),
            app: Default::default(),
            queue: None,
        };
        assert_eq!(
            updates.frame().emote_url("[x]"),
            Some("https://i0.hdslb.com/bfs/emote/first.png")
        );
        tx.send_replace(Default::default());
        assert!(updates.frame().emote_url("[x]").is_none());
    }
}
