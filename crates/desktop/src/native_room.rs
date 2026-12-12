//! Enter a reviewed account room on the saved window's existing controller.
use super::*;
use danmakuvoice_engine::{
    live::{LiveFailure, LiveSnapshot},
    live_history::{HistoryItem, HistoryStats, LiveHistory},
    scheduler::{JobRecord, JobState},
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    #[cfg(any(test, feature = "qa-native-login"))]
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

// A notice can outlive the queue row. Store only local labels, never an
// executor's detail string (which can contain a service response).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpeechIssue {
    NoVoice,
    Prepare,
    QueueFull,
    Processing,
    Unavailable,
    Playback,
    Output,
    Fallback(&'static str, &'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSpeechNotice {
    issue: SpeechIssue,
    shown: Instant,
}

impl NativeSpeechNotice {
    pub fn remaining(&self) -> Duration {
        Duration::from_secs(8).saturating_sub(self.shown.elapsed())
    }

    pub fn text(&self, english: bool) -> String {
        let tr = |zh, en| if english { en } else { zh };
        match self.issue {
            SpeechIssue::NoVoice => tr(
                "没有可用声音，请检查默认声音和观众绑定 [DV-P02]",
                "No voice available. Check the default voice and viewer assignments. [DV-P02]",
            ),
            SpeechIssue::Prepare => tr(
                "声音准备失败，请检查声音预设和服务连接",
                "Could not prepare speech. Check the voice preset and its service connection.",
            ),
            SpeechIssue::QueueFull => tr(
                "待播队列已满，有消息未能加入 [DV-V05]",
                "The speech queue was full. Some messages could not be added. [DV-V05]",
            ),
            SpeechIssue::Processing => tr(
                "有消息未能处理，请检查直播间和播报设置 [DV-V05]",
                "Some messages could not be processed. Check room and speech settings. [DV-V05]",
            ),
            SpeechIssue::Unavailable => tr(
                "指定声音不可用，本条播报失败。请检查观众绑定与默认声音",
                "The assigned voice was unavailable. Playback failed. Check the assignment and default voice.",
            ),
            SpeechIssue::Playback => tr(
                "播报失败，请检查声音服务和输出设备",
                "Playback failed. Check the voice service and audio output.",
            ),
            SpeechIssue::Output => tr(
                "输出设备已断开，请检查音频输出",
                "The audio device disconnected. Check your output device.",
            ),
            SpeechIssue::Fallback(from, to) => {
                if english {
                    let name = |s| if s == "豆包" { "Doubao" } else { s };
                    return format!("The assigned {} voice was unavailable. The default voice ({}) played instead.", name(from), name(to));
                }
                return format!("指定的 {from} 声音不可用，本条已临时使用默认声音（{to}）");
            }
        }
        .into()
    }
}

fn speech_issue(receipt: &JobRecord) -> Option<SpeechIssue> {
    match receipt.state {
        JobState::Failed if receipt.detail.starts_with("输出设备已断开") => {
            Some(SpeechIssue::Output)
        }
        JobState::Failed
            if receipt.detail.starts_with("指定的 ") && receipt.detail.contains(" 不可用") =>
        {
            Some(SpeechIssue::Unavailable)
        }
        JobState::Failed => Some(SpeechIssue::Playback),
        JobState::Played => {
            // Only a completed fallback recorded by PlaybackExecutor qualifies.
            // Both labels come from a fixed list; discard the reason entirely.
            const PROVIDERS: [&str; 4] = ["dots.tts", "GPT-SoVITS", "Fish Audio", "豆包"];
            let (reason, to) = receipt
                .detail
                .strip_prefix("指定的 ")?
                .strip_suffix("；播报完成")?
                .split_once("，本条临时使用默认 ")?;
            let (from, _) = reason
                .split_once(" 不可用（")
                .or_else(|| reason.split_once(" 合成失败（"))?;
            let provider = |label: &str| PROVIDERS.into_iter().find(|&p| p == label);
            Some(SpeechIssue::Fallback(provider(from)?, provider(to)?))
        }
        _ => None,
    }
}

#[derive(Default)]
struct SpeechFeedback {
    errors: u64,
    no_voice: u64,
    enqueued: u64,
    last_receipt: Option<u64>,
    last_completed: u64,
    current: Option<u64>,
    notice: Option<NativeSpeechNotice>,
}

impl SpeechFeedback {
    fn observe(
        &mut self,
        live: &LiveSnapshot,
        queue: Option<&QueueSnapshot>,
        current: Option<u64>,
    ) {
        if !live.running {
            *self = Self::default();
            return;
        }
        let mut issue = if live.errors > self.errors {
            Some(match live.last_failure {
                Some(LiveFailure::QueueFull) => SpeechIssue::QueueFull,
                Some(LiveFailure::Prepare) => SpeechIssue::Prepare,
                _ => SpeechIssue::Processing,
            })
        } else if live.no_voice > self.no_voice {
            Some(SpeechIssue::NoVoice)
        } else {
            None
        };
        self.errors = live.errors;
        self.no_voice = live.no_voice;
        if let Some(queue) = queue {
            let tail = queue.history.last().map(|r| r.id);
            if tail != self.last_receipt || live.enqueued != self.enqueued {
                // The FIFO is shared with auditions and retained across rooms.
                // Only accept terminal playback receipts joined to this live
                // controller. A fast job can finish before Enqueued is published.
                let completed = self.last_completed;
                for row in queue.history.iter().rev() {
                    if !matches!(row.state, JobState::Played | JobState::Failed) {
                        continue;
                    }
                    if row.id <= completed {
                        break;
                    }
                    if Some(row.id) == self.current || live.recent_results.iter().rev().any(|result| {
                        matches!(result.outcome, LiveEventOutcome::Enqueued { job_id } if job_id == row.id)
                            && in_room(live, &result.event)
                    }) {
                        self.last_completed = self.last_completed.max(row.id);
                        // Coalesced notifications can include a normal completion
                        // after a failure. Keep the newest actionable receipt.
                        if let Some(problem) = speech_issue(row) {
                            issue = Some(problem);
                            break;
                        }
                    }
                }
                self.last_receipt = tail;
                self.enqueued = live.enqueued;
            }
        }
        self.current = current;
        if let Some(issue) = issue
            && self
                .notice
                .is_none_or(|n| n.issue != issue || n.remaining().is_zero())
        {
            self.notice = Some(NativeSpeechNotice {
                issue,
                shown: Instant::now(),
            });
        }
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
    speaking_item: Option<Arc<HistoryItem>>,
    speech_notice: Option<NativeSpeechNotice>,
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
            && self.speaking_item.as_ref().map(|item| item.sequence)
                == other.speaking_item.as_ref().map(|item| item.sequence)
            && self.speech_notice == other.speech_notice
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

    pub fn featured_item(&self) -> Option<&HistoryItem> {
        if self.speaking.is_some() {
            // Never route an unresolved speaking event to the latest viewer.
            return self.speaking_item.as_deref();
        }
        let latest = self.latest.as_ref()?;
        self.recent_history
            .iter()
            .find(|item| same_message(&item.event, latest))
    }

    /// The last issue in this receiving session. Transient UI uses remaining().
    pub fn speech_notice(&self) -> Option<NativeSpeechNotice> {
        self.speech_notice
    }
}

fn in_room(live: &LiveSnapshot, event: &LiveEvent) -> bool {
    Some(event.room_id) == live.room_id || Some(event.room_id) == live.canonical_room_id()
}

// History pages can have newer emote metadata than the frozen speech plan.
// Match the received event itself, including its exact sender and timestamp.
fn same_message(left: &LiveEvent, right: &LiveEvent) -> bool {
    left.room_id == right.room_id
        && left.user_id == right.user_id
        && left.observed_at_ms == right.observed_at_ms
        && left.platform_event_id == right.platform_event_id
        && left.kind == right.kind
        && left.user_name == right.user_name
        && left.message == right.message
        && left.gift_name == right.gift_name
        && left.quantity == right.quantity
        && left.price_yuan == right.price_yuan
        && left.coin_type == right.coin_type
        && left.guard_name == right.guard_name
}

struct SpeakingItem {
    job: u64,
    session: String,
    item: Option<Arc<HistoryItem>>,
}

impl SpeakingItem {
    fn find(
        history: &LiveHistory,
        stats: &HistoryStats,
        peek: &[HistoryItem],
        event: &LiveEvent,
    ) -> Option<HistoryItem> {
        if let Some(item) = peek.iter().find(|item| same_message(&item.event, event)) {
            return Some(item.clone());
        }
        let mut before = peek
            .last()
            .map(|item| item.sequence)
            .or_else(|| stats.messages.checked_add(1));
        if matches!(event.kind, EventKind::Danmaku | EventKind::SuperChat) {
            // The per-viewer archive survives both the four-row peek and the
            // bounded live snapshot. Run this lookup just once per speaking job.
            let key = match event.user_id.filter(|&uid| uid != 0) {
                Some(uid) => format!("uid:{uid}"),
                None => format!("name:{}", event.user_name.trim()),
            };
            loop {
                let page = history
                    .page(&stats.session_id, before, 16, Some(&key))
                    .ok()?;
                if let Some(item) = page
                    .items
                    .into_iter()
                    .find(|item| same_message(&item.event, event))
                {
                    return Some(item);
                }
                if !page.has_more {
                    return None;
                }
                before = page.before;
            }
        }
        // Other event types have no viewer index. Check raw rows without
        // cloning or enriching pages. A merged gift has no packet ID or
        // corresponding single row. Bound those potential misses to the
        // live window instead of scanning the whole archive for each burst.
        let end = before?.checked_sub(1)?;
        let start = if event.kind == EventKind::Gift
            && event.platform_event_id.is_none()
            && event.quantity > 1
        {
            stats
                .messages
                .saturating_sub(LIVE_RECENT_EVENT_LIMIT as u64)
                + 1
        } else {
            1
        };
        for sequence in (start..=end).rev() {
            if let Some(item) = history
                .with_event(&stats.session_id, sequence, |raw| {
                    same_message(raw, event).then(|| HistoryItem {
                        sequence,
                        event: raw.clone(),
                    })
                })
                .ok()?
            {
                return Some(item);
            }
        }
        None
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
    feedback: SpeechFeedback,
    speaking_item: Option<SpeakingItem>,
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
        let snapshot = self.queue.as_mut().map(|queue| queue.borrow_and_update());
        let speaking = snapshot.as_deref().and_then(|snapshot| {
            if include_queue && live.running {
                pending_live.extend(snapshot.pending.iter().filter_map(|job| {
                    let event = &job.preview.event;
                    if job.origin != JobOrigin::Live || !in_room(&live, event) {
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
            (live.running && job.origin == JobOrigin::Live && in_room(&live, event))
                .then(|| (job.id, event.clone(), job.preview.final_text.clone()))
        });
        self.feedback
            .observe(&live, snapshot.as_deref(), speaking.as_ref().map(|v| v.0));
        drop(snapshot);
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
        if let Some((job, event, _)) = &speaking {
            if self
                .speaking_item
                .as_ref()
                .is_none_or(|cached| cached.job != *job || cached.session != history.session_id)
            {
                self.speaking_item = Some(SpeakingItem {
                    job: *job,
                    session: history.session_id.clone(),
                    item: SpeakingItem::find(&self.history, &history, &recent_history, event)
                        .map(Arc::new),
                });
            }
        } else {
            self.speaking_item = None;
        }
        let speaking_item = self
            .speaking_item
            .as_ref()
            .and_then(|cached| cached.item.clone());
        let (speaking, reading_text) = speaking
            .map(|(_, event, text)| {
                let reading = if speaking_item.is_some()
                    && !event.message.is_empty()
                    && text.contains(&event.message)
                {
                    event.message.clone()
                } else {
                    text
                };
                (event, reading)
            })
            .unzip();
        NativeRoomFrame {
            session: self.session,
            account_uid: self.uid,
            speaking,
            speaking_item,
            speech_notice: self.feedback.notice,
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
                feedback: Default::default(),
                speaking_item: None,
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
    fn featured_speech_keeps_the_original_viewer_beyond_the_peek_and_snapshot() {
        let history = LiveHistory::default();
        history.seed_viewer_room(77, 42, "同名");
        let original = LiveEvent::danmaku(77, Some(42), "同名", "匿名样例");
        let mut preview = RuleSet::default().preview(&original, &[], &[]).unwrap();
        preview.final_text = format!("读作 {}", original.message);
        let (_jobs, queue) = watch::channel(QueueSnapshot {
            current: Some(SpeechJob {
                id: 13,
                origin: JobOrigin::Live,
                preview,
                prepared: None,
            }),
            ..Default::default()
        });
        let (events, rx) = watch::channel(LiveSnapshot {
            running: true,
            room_id: Some(77),
            ..Default::default()
        });
        let mut updates = NativeRoomUpdates {
            #[cfg(feature = "qa-audio-output")]
            memory_clock: None,
            session: NativeRoomSession {
                profile: uuid::Uuid::nil(),
                generation: 1,
            },
            uid: 1,
            rx,
            history: history.clone(),
            source: Default::default(),
            app: Default::default(),
            queue: Some(queue),
            feedback: Default::default(),
            speaking_item: None,
        };
        // The job first appears after its source has left both display buffers.
        for uid in 100..=100 + LIVE_RECENT_EVENT_LIMIT as u64 {
            history.seed_viewer_room(77, uid, "同名");
        }
        let session = history.stats().session_id;
        let page = history
            .page(&session, None, LIVE_RECENT_EVENT_LIMIT, None)
            .unwrap();
        events.send_modify(|live| {
            live.recent_events = page
                .items
                .into_iter()
                .rev()
                .map(|item| item.event)
                .collect();
        });
        let frame = updates.frame();
        assert_eq!(frame.recent_history.len(), 4);
        assert!(
            frame
                .recent_history
                .iter()
                .all(|item| item.event.user_id != Some(42))
        );
        assert_eq!(frame.now_reading(), Some(("同名", "匿名样例")));
        let item = frame.featured_item().unwrap();
        assert_eq!(item.sequence, 1);
        assert_eq!(item.event, original);
        assert_eq!(frame.history.session_id, session);
        assert!(frame.same_presentation(&updates.frame()));
        let mut changed = frame.clone();
        changed.speaking_item = None;
        assert!(!frame.same_presentation(&changed));
        assert!(changed.featured_item().is_none());
        events.send_modify(|live| live.no_voice += 1);
        let notified = updates.frame();
        assert_eq!(
            notified.speech_notice().unwrap().issue,
            SpeechIssue::NoVoice
        );
        assert!(!frame.same_presentation(&notified));
        assert!(notified.same_presentation(&updates.frame()));

        // A rotated archive can reuse sequence 1 for a different sender.
        history.begin_broadcast(1);
        history.seed_viewer_room(77, 88, "同名");
        events.send_modify(|live| {
            live.recent_events = vec![LiveEvent::danmaku(77, Some(88), "同名", "匿名样例")];
        });
        let rotated = updates.frame();
        assert_ne!(rotated.history.session_id, session);
        assert!(rotated.featured_item().is_none());
    }

    #[test]
    fn feedback_uses_only_confirmed_playback_and_fixed_labels() {
        let mut row = JobRecord {
            id: 9,
            state: JobState::Played,
            detail: "指定的 Fish Audio 不可用（private-response），本条临时使用默认 豆包；播报完成"
                .into(),
        };
        let notice = NativeSpeechNotice {
            issue: speech_issue(&row).unwrap(),
            shown: Instant::now(),
        };
        assert_eq!(notice.issue, SpeechIssue::Fallback("Fish Audio", "豆包"));
        assert!(notice.text(false).contains("临时使用默认声音"));
        assert!(notice.text(true).contains("Doubao"));
        for english in [false, true] {
            assert!(!notice.text(english).contains("private-response"));
        }
        row.detail =
            "指定的 GPT-SoVITS 合成失败（尚未播放语音），本条临时使用默认 dots.tts；播报完成"
                .into();
        assert_eq!(
            speech_issue(&row),
            Some(SpeechIssue::Fallback("GPT-SoVITS", "dots.tts"))
        );
        row.detail =
            "指定的 private-response 不可用（原因），本条临时使用默认 豆包；播报完成".into();
        assert_eq!(speech_issue(&row), None);
        row.detail = "指定的 Fish Audio 不可用（原因），本条临时使用默认 豆包；默认服务播放失败：private-response".into();
        row.state = JobState::Failed;
        assert_eq!(speech_issue(&row), Some(SpeechIssue::Unavailable));
        row.detail = "输出设备已断开，请重新选择输出设备".into();
        assert_eq!(speech_issue(&row), Some(SpeechIssue::Output));
        for state in [JobState::Skipped, JobState::Stopped, JobState::Cleared] {
            row.state = state;
            assert_eq!(speech_issue(&row), None);
        }
    }

    #[test]
    fn feedback_matches_receipts_to_the_live_session_even_when_watches_coalesce() {
        let mut feedback = SpeechFeedback::default();
        let mut live = LiveSnapshot {
            running: true,
            room_id: Some(77),
            ..Default::default()
        };
        let mut queue = QueueSnapshot::default();
        let pushed = |id, room| ProcessedLiveEvent {
            event: LiveEvent::danmaku(room, Some(1), "viewer", "private-message"),
            outcome: LiveEventOutcome::Enqueued { job_id: id },
        };
        let failed = |id| JobRecord {
            id,
            state: JobState::Failed,
            detail: "private-response".into(),
        };
        queue.history.extend([failed(1), failed(2)]);
        live.recent_results.push(pushed(2, 78));
        live.enqueued = 1;
        feedback.observe(&live, Some(&queue), None);
        assert!(feedback.notice.is_none());
        // Both jobs completed before their live submission notifications.
        queue.history.push(failed(3));
        queue.history.push(JobRecord {
            id: 4,
            state: JobState::Played,
            detail: "播报完成".into(),
        });
        feedback.observe(&live, Some(&queue), None);
        assert!(feedback.notice.is_none());
        live.recent_results.extend([pushed(3, 77), pushed(4, 77)]);
        live.enqueued += 2;
        feedback.observe(&live, Some(&queue), None);
        let problem = feedback.notice.unwrap();
        assert_eq!(problem.issue, SpeechIssue::Playback);
        assert!(!problem.text(false).contains("private-"));
        assert!(!problem.text(true).contains("private-"));
        feedback.observe(&live, Some(&queue), Some(5));
        assert_eq!(feedback.notice, Some(problem));
        // A long-running job can outlive the recent results buffer.
        live.recent_results.clear();
        queue.history.push(JobRecord {
            id: 5,
            state: JobState::Failed,
            detail: "输出设备已断开".into(),
        });
        feedback.observe(&live, Some(&queue), None);
        assert_eq!(feedback.notice.unwrap().issue, SpeechIssue::Output);
        live.running = false;
        feedback.observe(&live, Some(&queue), None);
        assert!(feedback.notice.is_none());
    }

    #[test]
    fn feedback_deduplicates_counter_bursts_without_replaying_stale_issues() {
        let mut feedback = SpeechFeedback::default();
        let mut live = LiveSnapshot {
            running: true,
            no_voice: 1,
            ..Default::default()
        };
        feedback.observe(&live, None, None);
        let notice = feedback.notice.unwrap();
        assert_eq!(notice.issue, SpeechIssue::NoVoice);
        live.no_voice += 1;
        feedback.observe(&live, None, None);
        assert_eq!(feedback.notice, Some(notice));
        feedback.notice.as_mut().unwrap().shown -= Duration::from_secs(9);
        feedback.observe(&live, None, None);
        assert!(feedback.notice.unwrap().remaining().is_zero());
        live.no_voice += 1;
        feedback.observe(&live, None, None);
        assert!(!feedback.notice.unwrap().remaining().is_zero());
        live.errors += 1;
        live.last_failure = Some(LiveFailure::QueueFull);
        feedback.observe(&live, None, None);
        assert_eq!(feedback.notice.unwrap().issue, SpeechIssue::QueueFull);
        live.errors += 1;
        live.last_failure = Some(LiveFailure::Prepare);
        feedback.observe(&live, None, None);
        assert_eq!(feedback.notice.unwrap().issue, SpeechIssue::Prepare);
        live.errors += 1;
        live.last_failure = Some(LiveFailure::Rules);
        feedback.observe(&live, None, None);
        assert_eq!(feedback.notice.unwrap().issue, SpeechIssue::Processing);
    }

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
            feedback: Default::default(),
            speaking_item: None,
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
            feedback: Default::default(),
            speaking_item: None,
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
