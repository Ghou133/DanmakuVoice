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

/// Display data only, with the source text separate from the frozen speech
/// template. No settings, provider details or audio plans leave the scheduler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeUpcomingSpeech {
    pub viewer: String,
    pub message: String,
    pub spoken: String,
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
    reading_text: Option<String>,
    pub pending_live: Vec<NativeUpcomingSpeech>,
    clock: Option<(u64, danmakuvoice_engine::audio::AudioProgressReader)>,
}

impl NativeRoomFrame {
    /// Queue notifications about pending work can leave the entire visible
    /// projection unchanged. Never compare just the message count: metadata,
    /// an output device change or a different speaking job can arrive alone.
    pub fn same_presentation(&self, other: &Self) -> bool {
        self.session == other.session
            && self.account_uid == other.account_uid
            && self.running == other.running
            && self.status == other.status
            && self.history == other.history
            && self.latest == other.latest
            && self.speaking == other.speaking
            && self.reading_text == other.reading_text
            && self.pending_live == other.pending_live
            && self.emote_urls == other.emote_urls
            && self.recent_history.len() == other.recent_history.len()
            && self
                .recent_history
                .iter()
                .zip(&other.recent_history)
                .all(|(a, b)| a.sequence == b.sequence && a.event == b.event)
            && match (&self.clock, &other.clock) {
                (None, None) => true,
                (Some((a, x)), Some((b, y))) => a == b && x.same_clock(y),
                _ => false,
            }
    }

    /// The lake history header follows the live scheduler, including synthesis before PCM.
    pub fn now_reading(&self) -> Option<(&str, &str)> {
        Some((
            &self.speaking.as_ref()?.user_name,
            self.reading_text.as_deref()?,
        ))
    }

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
    #[cfg(feature = "qa-audio-output")]
    memory_clock: Option<danmakuvoice_engine::audio::AudioProgressReader>,
}

impl NativeRoomUpdates {
    #[cfg(feature = "qa-audio-output")]
    pub fn with_memory_clock(
        mut self,
        clock: danmakuvoice_engine::audio::AudioProgressReader,
    ) -> Self {
        self.memory_clock = Some(clock);
        self
    }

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
        #[cfg(feature = "qa-audio-output")]
        if let Some(reader) = &self.memory_clock {
            return Some(reader.clone());
        }
        Some(state.audio.as_ref()?.writer.progress_reader())
    }

    pub fn frame(&mut self) -> NativeRoomFrame {
        self.frame_for_picker(false)
    }

    pub fn frame_for_picker(&mut self, include_queue: bool) -> NativeRoomFrame {
        self.frame_with_output(include_queue, Self::output_reader)
    }

    pub(super) fn frame_with_output(
        &mut self,
        include_queue: bool,
        reader: impl FnOnce(&Self) -> Option<danmakuvoice_engine::audio::AudioProgressReader>,
    ) -> NativeRoomFrame {
        if self.queue.is_none() {
            self.queue = self.source.upgrade().and_then(|live| live.playback_state());
        }
        let live = self.rx.borrow_and_update();
        let mut pending_live = Vec::new();
        let speaking = self.queue.as_mut().and_then(|queue| {
            let snapshot = queue.borrow_and_update();
            if include_queue && live.running {
                pending_live.extend(snapshot.pending.iter().filter_map(|job| {
                    let event = &job.preview.event;
                    if job.origin != JobOrigin::Live || Some(event.room_id) != live.room_id {
                        return None;
                    }
                    Some(NativeUpcomingSpeech {
                        viewer: event.user_name.clone(),
                        message: event.message.clone(),
                        spoken: job.preview.final_text.clone(),
                    })
                }));
            }
            let job = snapshot.current.as_ref()?;
            let event = &job.preview.event;
            (live.running && job.origin == JobOrigin::Live && live.room_id == Some(event.room_id))
                .then(|| {
                    let text = live
                        .recent_events
                        .iter()
                        .rev()
                        .filter(|e| e.user_name == event.user_name)
                        .map(|e| e.message.as_str())
                        .find(|text| !text.is_empty() && job.preview.final_text.contains(text))
                        .unwrap_or(&job.preview.final_text);
                    (job.id, event.clone(), text.to_owned())
                })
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
            .and_then(|(job, _, _)| reader(self).map(|clock| (*job, clock)));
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
        let (speaking, reading_text) = speaking.map(|(_, event, text)| (event, text)).unzip();
        NativeRoomFrame {
            session: self.session,
            account_uid: self.uid,
            speaking,
            reading_text,
            pending_live,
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

/// An authenticated receiver may watch another broadcaster. This receipt is
/// private to the current profile and never authorizes account operations.
#[derive(Clone, Copy)]
pub(super) struct VerifiedWatch {
    account_epoch: u64,
    uid: u64,
    display: u64,
    canonical: u64,
}

impl Controller {
    pub(super) fn watched_canonical(&self, room: Option<u64>) -> Option<u64> {
        let w = self.verified_watch?;
        (w.account_epoch == self.bili_profile_epoch
            && Some(w.uid) == self.bili_user_id
            && Some(w.display) == room)
            .then_some(w.canonical)
    }

    fn save_selected_room(&mut self, number: u64) -> Result<(), String> {
        let mut live = self.store.load_live_settings().map_err(display)?;
        if live.room_id != Some(number) {
            let mut prefs = self.prefs.clone();
            prefs.broadcaster_uid = None;
            live.room_id = Some(number);
            self.store
                .with_savepoint(|store| {
                    store.save_live_settings(&live)?;
                    store.save_desktop_preferences(&prefs)
                })
                .map_err(|_| "保存直播间号失败".to_owned())?;
            self.prefs = prefs;
            self.verified_watch = None;
            self.config_snapshot = None;
            self.cancel_qr();
            self.broadcast.invalidate();
            self.moderation.invalidate();
            self.chat_send.invalidate();
            self.last_live = LiveSnapshot::default();
            self.live_history = LiveHistory::default();
            self.carried_events.clear();
            self.overlay_broadcast_observation = None;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum NativeRoomRequest {
    Enter(NativeRoomEntry),
    Edit {
        revision: u64,
        session: NativeRoomSession,
        number: u64,
    },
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
            state.save_selected_room(number)?;
        }
        self.snapshot_since(None)
    }

    pub async fn receive_room(
        &self,
        request: NativeRoomRequest,
        cancel: &CancellationToken,
    ) -> Result<(NativeRoomUpdates, Option<String>), String> {
        self.receive_room_with(
            request,
            cancel,
            |number| async move {
                danmakuvoice_engine::bilibili::verified_watch_room(number)
                    .await
                    .map_err(|_| "无法核验直播间号".to_string())
            },
            start_transport,
        )
        .await
    }

    #[cfg(all(
        feature = "qa-audio-output",
        feature = "qa-native-login",
        feature = "qa-native-chat"
    ))]
    pub async fn receive_memory_room(
        &self,
        request: NativeRoomRequest,
        cancel: &CancellationToken,
        scheduler: danmakuvoice_engine::scheduler::SchedulerHandle,
        dials: tokio::sync::mpsc::UnboundedSender<danmakuvoice_engine::bilibili::FixtureDial>,
    ) -> Result<(NativeRoomUpdates, Option<String>), String> {
        self.app.lock()?.scheduler = Some(scheduler);
        self.receive_room_with(
            request,
            cancel,
            |number| async move {
                let port = {
                    let state = self.app.lock()?;
                    state
                        .chat_fixture
                        .filter(|(_, epoch)| {
                            state.bili_user_id == Some(42) && *epoch == state.bili_profile_epoch
                        })
                        .ok_or("缺少模拟房间查询")?
                        .0
                };
                danmakuvoice_engine::bilibili::verified_watch_fixture(port, number)
                    .await
                    .map_err(|_| "无法核验直播间号".to_string())
            },
            |live, room, _| async move { live.start_fixture(room, dials).await.map_err(display) },
        )
        .await
    }

    pub(super) async fn receive_room_with<F, L>(
        &self,
        request: NativeRoomRequest,
        cancel: &CancellationToken,
        lookup: impl FnOnce(u64) -> L,
        start: impl FnOnce(Arc<LiveController>, u64, Option<BiliSession>) -> F,
    ) -> Result<(NativeRoomUpdates, Option<String>), String>
    where
        F: std::future::Future<Output = Result<(), String>>,
        L: std::future::Future<Output = Result<u64, String>>,
    {
        let _serial = self.changes.lock().await;
        let _transition = self.app.begin_reconfiguration()?;
        let (revision, session, number) = match request {
            NativeRoomRequest::Edit {
                revision,
                session,
                number,
            } => (revision, session, number),
            NativeRoomRequest::Enter(entry) => {
                return self
                    .enter_reviewed_at(entry, cancel, None, start)
                    .await
                    .map(|updates| (updates, None));
            }
        };
        let stale = "账号、房间或设置已变化，请重新确认";
        let (origin, uid, shutdown) = {
            let state = self.app.lock()?;
            let uid = state.bili_user_id.ok_or(stale)?;
            let room_id = state
                .store
                .load_live_settings()
                .map_err(display)?
                .room_id
                .ok_or(stale)?;
            if !state.saved_account_qr
                || !session.matches(self.instance_id, state.live_generation)
                || !state.live.as_ref().is_some_and(|live| {
                    let snapshot = live.snapshot();
                    snapshot.running
                        && snapshot.room_id
                            == Some(state.watched_canonical(Some(room_id)).unwrap_or(room_id))
                })
                || state.config_revision != revision
                || state.config_snapshot.is_none()
                || state.connecting
                || state.stopping
                || state.shutdown.is_cancelled()
                || cancel.is_cancelled()
                || !(1..=9_007_199_254_740_991).contains(&number)
                || room_id == number
                || !state
                    .store
                    .load_bili_session()
                    .map_err(display)?
                    .is_some_and(|s| s.user_id() == uid)
            {
                return Err(stale.into());
            }
            (
                OnboardingRoom {
                    room_id,
                    account_epoch: state.bili_profile_epoch,
                    stop_epoch: state.explicit_stop_epoch,
                    live_generation: state.live_generation,
                },
                uid,
                state.shutdown.clone(),
            )
        };
        self.app
            .stop_if_generation(false, Some(session.generation))
            .await?;
        let resolved = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("直播间连接已取消".into()),
            _ = shutdown.cancelled() => return Err("直播间连接已取消".into()),
            result = lookup(number) => result,
        };
        let (room, speech, failure) = {
            let mut state = self.app.lock()?;
            origin.check(&state, origin.live_generation.wrapping_add(1))?;
            if cancel.is_cancelled()
                || state.config_revision != revision
                || state.config_snapshot.is_none()
                || state.live.is_some()
                || state.bili_user_id != Some(uid)
                || !state
                    .store
                    .load_bili_session()
                    .map_err(display)?
                    .is_some_and(|s| s.user_id() == uid)
            {
                return Err(stale.into());
            }
            let saved = resolved.and_then(|canonical| {
                state.save_selected_room(number)?;
                state.verified_watch = Some(VerifiedWatch {
                    account_epoch: origin.account_epoch,
                    uid,
                    display: number,
                    canonical,
                });
                Ok(())
            });
            (
                if saved.is_ok() {
                    number
                } else {
                    origin.room_id
                },
                state.prefs.tts_enabled,
                saved.err(),
            )
        };
        let snapshot = self.snapshot_since(None)?;
        let entry = NativeRoomEntry {
            revision: snapshot["config_revision"].as_u64().ok_or(stale)?,
            room,
            uid,
            speech,
        };
        // The stop epoch and generation must still match when the activity gate opens.
        let expected = OnboardingRoom {
            room_id: room,
            live_generation: origin.live_generation.wrapping_add(1),
            ..origin
        };
        let result = self
            .enter_reviewed_at(entry, cancel, Some(expected), start)
            .await;
        match result {
            Ok(updates) => Ok((updates, failure)),
            Err(error) => {
                Err(failure.map_or(error.clone(), |failure| format!("{failure}；{error}")))
            }
        }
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
        self.enter_reviewed_at(entry, cancel, None, start).await
    }

    async fn enter_reviewed_at<F>(
        &self,
        entry: NativeRoomEntry,
        cancel: &CancellationToken,
        expected: Option<OnboardingRoom>,
        start: impl FnOnce(Arc<LiveController>, u64, Option<BiliSession>) -> F,
    ) -> Result<NativeRoomUpdates, String>
    where
        F: std::future::Future<Output = Result<(), String>>,
    {
        let app = &self.app;
        let gate = app.lock()?.activity_gate.clone();
        let activity = gate.lock().await;
        let (target, canonical) = {
            let mut state = app.lock()?;
            if let Some(scope) = expected {
                scope.check(&state, scope.live_generation)?;
            }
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
                || (state.prefs.broadcaster_uid != Some(entry.uid)
                    && state.watched_canonical(Some(entry.room)).is_none())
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
            if state.prefs.tts_enabled != entry.speech {
                state.update_onboarding_preferences(|p| p.tts_enabled = entry.speech)?;
            }
            state.cancel_qr();
            (
                OnboardingRoom {
                    room_id: entry.room,
                    account_epoch: state.bili_profile_epoch,
                    stop_epoch: state.explicit_stop_epoch,
                    live_generation: state.live_generation,
                },
                state
                    .watched_canonical(Some(entry.room))
                    .unwrap_or(entry.room),
            )
        };
        let result = async {
            app.connect_under_gate_with(
                None,
                None,
                Some(target),
                Some(cancel),
                |live, _, session| start(live, canonical, session),
            )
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
            if !state.prefs.onboarding_done {
                state.update_onboarding_preferences(|p| p.onboarding_done = true)?;
            }
            Ok(NativeRoomUpdates {
                #[cfg(feature = "qa-audio-output")]
                memory_clock: None,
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
        // Invalidate pending automatic recovery before waiting for its edit lock.
        {
            let mut state = self.app.lock()?;
            if !state.saved_account_qr {
                return Err("当前窗口没有账号接收会话".into());
            }
            state.explicit_stop_epoch = state.explicit_stop_epoch.wrapping_add(1);
        }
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
    fn picker_only_projects_pending_live_speech_in_the_current_room() {
        let make = |id, room, origin, text: &str| {
            let event = LiveEvent::danmaku(room, Some(id), "小满", text);
            let mut preview = RuleSet::default().preview(&event, &[], &[]).unwrap();
            preview.final_text = format!("读作 {text}");
            SpeechJob {
                id,
                origin,
                preview,
                prepared: None,
            }
        };
        let (tx, rx) = watch::channel(LiveSnapshot {
            running: true,
            room_id: Some(77),
            ..Default::default()
        });
        let (_speech, queue) = watch::channel(QueueSnapshot {
            current: Some(make(1, 77, JobOrigin::Live, "开头")),
            pending: vec![
                make(2, 77, JobOrigin::Live, "第一句"),
                make(3, 78, JobOrigin::Live, "别的房间"),
                make(4, 77, JobOrigin::Audition, "试听"),
                make(5, 77, JobOrigin::Live, "第二句"),
            ],
            ..Default::default()
        });
        let mut updates = NativeRoomUpdates {
            #[cfg(feature = "qa-audio-output")]
            memory_clock: None,
            session: NativeRoomSession {
                profile: uuid::Uuid::nil(),
                generation: 1,
            },
            uid: 42,
            rx,
            history: Default::default(),
            source: Default::default(),
            app: Default::default(),
            queue: Some(queue),
        };
        let closed = updates.frame();
        assert_eq!(closed.now_reading(), Some(("小满", "读作 开头")));
        assert!(closed.pending_live.is_empty());
        let open = updates.frame_for_picker(true);
        assert!(!closed.same_presentation(&open));
        assert_eq!(
            open.pending_live,
            ["第一句", "第二句"].map(|text| NativeUpcomingSpeech {
                viewer: "小满".into(),
                message: text.into(),
                spoken: format!("读作 {text}")
            })
        );
        assert!(open.same_presentation(&updates.frame_for_picker(true)));
        assert!(updates.frame().pending_live.is_empty());
        tx.send_modify(|snapshot| snapshot.running = false);
        let stopped = updates.frame_for_picker(true);
        assert!(stopped.pending_live.is_empty());
        assert_eq!(stopped.now_reading(), None);
    }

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
            #[cfg(feature = "qa-audio-output")]
            memory_clock: None,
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
        let mut previous = updates.frame();
        assert!(previous.same_presentation(&updates.frame()));
        previous.history.metadata_revision += 1;
        assert!(!previous.same_presentation(&updates.frame()));
        let mut previous = updates.frame();
        previous.emote_urls.clear();
        assert!(!previous.same_presentation(&updates.frame()));
        let mut previous = updates.frame();
        previous.speaking = previous.latest.clone();
        assert!(!previous.same_presentation(&updates.frame()));
        let a = danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 1024);
        let b = danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 1024);
        previous.clock = Some((42, a.progress_reader()));
        let mut next = previous.clone();
        next.clock = Some((42, a.progress_reader()));
        assert!(previous.same_presentation(&next));
        next.clock = Some((43, a.progress_reader()));
        assert!(!previous.same_presentation(&next));
        next.clock = Some((42, b.progress_reader()));
        assert!(!previous.same_presentation(&next));
        tx.send_replace(Default::default());
        assert!(updates.frame().emote_url("[x]").is_none());
    }
}
