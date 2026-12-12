//! Experimental OBS overlay served to a browser source on this computer only.
//!
//! The page and its event stream listen on 127.0.0.1 and are gated by a random
//! token. Host and Origin checks keep other web pages (including DNS rebinding
//! attempts) from reading chat through the loopback port. The overlay is a
//! display copy: it never changes rules, the playback queue or credentials.

use danmakuvoice_engine::{obs::OverlayWindow, storage::OverlaySettings};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::broadcast,
    task::JoinSet,
    time::{Instant, sleep_until, timeout},
};
use tokio_util::sync::CancellationToken;

const PAGE: &str = include_str!("../overlay/overlay.html");
/// Names shared by the loopback route, the legacy WebView asset resolver
/// and the native static resolver; no user-provided file paths are accepted.
const FONTS: &[&str] = &[
    "DanmakuVoiceSerifSC-Medium.woff2",
    "DanmakuVoiceSerifSC-Bold.woff2",
    "DanmakuVoiceSerifSC-Black.woff2",
    "InstrumentSerif-Regular.woff2",
    "InstrumentSerif-Italic.woff2",
];
const PORT_ATTEMPTS: u16 = 10;
const MAX_REQUEST_HEAD: usize = 8 * 1024;
const MAX_CLIENTS: usize = 8;
const MAX_PREVIEW_CONNECTIONS: usize = MAX_CLIENTS + 8;
const PREVIEW_LIFETIME: Duration = Duration::from_secs(300);
pub(crate) const REPLAY_ITEMS: usize = 12;
pub(crate) const SPINE_REPLAY_ITEMS: usize = 12;
const KEEPALIVE: Duration = Duration::from_secs(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const PAGE_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
font-src 'self'; img-src 'self' https://*.hdslb.com data:; connect-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";
const PREVIEW_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
font-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

/// Reads an embedded WebView asset by its flat `frontendDist` name.
pub type AssetLoader = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// Static asset resolver for a host without a WebView asset bundle.
/// The overlay remains HTML, but this loader neither reads a filesystem path
/// nor interprets a font name as a URL. Only the bundled licensed fonts used
/// by that page are exposed.
pub fn bundled_overlay_assets() -> AssetLoader {
    Arc::new(|name| {
        let bytes: &'static [u8] = match name {
            "DanmakuVoiceSerifSC-Medium.woff2" => {
                include_bytes!("../ui/fonts/DanmakuVoiceSerifSC-Medium.woff2")
            }
            "DanmakuVoiceSerifSC-Bold.woff2" => {
                include_bytes!("../ui/fonts/DanmakuVoiceSerifSC-Bold.woff2")
            }
            "DanmakuVoiceSerifSC-Black.woff2" => {
                include_bytes!("../ui/fonts/DanmakuVoiceSerifSC-Black.woff2")
            }
            "InstrumentSerif-Regular.woff2" => {
                include_bytes!("../ui/fonts/InstrumentSerif-Regular.woff2")
            }
            "InstrumentSerif-Italic.woff2" => {
                include_bytes!("../ui/fonts/InstrumentSerif-Italic.woff2")
            }
            _ => return None,
        };
        Some(bytes.to_vec())
    })
}

#[derive(Clone, Debug)]
struct Frame {
    event: &'static str,
    data: Arc<str>,
}

impl Frame {
    fn new(event: &'static str, data: &Value) -> Self {
        Self {
            event,
            data: data.to_string().into(),
        }
    }

    fn encode(&self) -> String {
        format!("event: {}\ndata: {}\n\n", self.event, self.data)
    }
}

/// Browser-source size reported by a connected page.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ClientSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct HubState {
    token: String,
    /// Advances with each token change; open streams end once it moves.
    token_generation: u64,
    config: Value,
    // An explicit, process-local choice, never a saved account preference.
    // Each opening owns one channel. Closing drops the only sender and
    // invalidates outstanding OBS work, even across an immediate reopen.
    native_window: Option<tokio::sync::watch::Sender<Option<OverlayWindow>>>,
    native_artwork: OverlaySettings,
    // Shared by all animation frames until the next actual replay mutation.
    native_replay: Option<Arc<Value>>,
    status: Value,
    reading: Value,
    items: VecDeque<Value>,
    spine_items: VecDeque<Value>,
    reading_item: Option<Value>,
    seq: u64,
    session: u64,
    replay_after_ms: u64,
    clients: BTreeMap<u64, ClientSize>,
    obs_clients: BTreeMap<u64, ()>,
    obs_generation: u64,
    next_client: u64,
}

/// Shared state between the application feed and every connected page.
pub struct OverlayHub {
    state: Mutex<HubState>,
    frames: broadcast::Sender<Frame>,
    output_changed: tokio::sync::watch::Sender<()>,
    feed_changed: tokio::sync::watch::Sender<()>,
    /// Pages reset their message numbering when the app restarts.
    instance: String,
}

impl OverlayHub {
    pub fn new() -> Arc<Self> {
        let (frames, _) = broadcast::channel(256);
        Arc::new(Self {
            state: Mutex::new(HubState {
                config: json!({}),
                status: json!({}),
                reading: Value::Null,
                ..HubState::default()
            }),
            frames,
            output_changed: tokio::sync::watch::channel(()).0,
            feed_changed: tokio::sync::watch::channel(()).0,
            instance: uuid::Uuid::new_v4().simple().to_string(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn send(&self, event: &'static str, data: &Value) {
        // Each new browser listener subscribes before reading its hello.
        // Do not allocate an SSE serialization for a native-only audience.
        if self.frames.receiver_count() != 0 {
            let _ = self.frames.send(Frame::new(event, data));
        }
    }

    pub(crate) fn output_changes(&self) -> tokio::sync::watch::Receiver<()> {
        self.output_changed.subscribe()
    }

    fn invalidate_output(&self, state: &mut HubState) {
        state.native_replay = None;
        if state.native_window.is_some() {
            // Only signal a task. No window callbacks under the hub lock.
            let _ = self.output_changed.send(());
        }
    }

    // Input changes and painted output use separate channels. A feed tick
    // must never wake itself by updating the clock, status or current item.
    pub(crate) fn feed_changes(&self) -> tokio::sync::watch::Receiver<()> {
        self.feed_changed.subscribe()
    }

    pub(crate) fn refresh_feed(&self) {
        let _ = self.feed_changed.send(());
    }

    /// A changed token disconnects pages opened with the previous address.
    pub fn set_token(&self, token: &str) {
        let mut state = self.lock();
        if state.token == token {
            return;
        }
        let had_token = !state.token.is_empty();
        state.token = token.to_owned();
        state.token_generation = state.token_generation.wrapping_add(1);
        drop(state);
        if had_token {
            self.send("reset", &json!({}));
        }
    }

    pub(crate) fn native_active(&self) -> bool {
        self.lock().native_window.is_some()
    }

    pub(crate) fn set_native_active(&self, enabled: bool) {
        let mut state = self.lock();
        if state.native_window.is_some() != enabled {
            state.native_window = enabled.then(|| tokio::sync::watch::channel(None).0);
            self.invalidate_output(&mut state);
            self.refresh_feed();
        }
    }

    pub(crate) fn window_ready(&self, window: OverlayWindow) {
        if let Some(ready) = &self.lock().native_window {
            ready.send_if_modified(|value| {
                if value.is_some() {
                    return false;
                }
                *value = Some(window);
                true
            });
        }
    }

    pub(crate) fn capture_receiver(
        &self,
    ) -> Option<tokio::sync::watch::Receiver<Option<OverlayWindow>>> {
        Some(self.lock().native_window.as_ref()?.subscribe())
    }

    pub(crate) fn native_frame(&self) -> Option<(OverlaySettings, Arc<Value>)> {
        let mut state = self.lock();
        state.native_window.as_ref()?;
        let replay = match &state.native_replay {
            Some(replay) => replay.clone(),
            None => {
                let replay = Arc::new(self.replay_locked(&state));
                state.native_replay = Some(replay.clone());
                replay
            }
        };
        Some((state.native_artwork.clone(), replay))
    }

    #[cfg(test)]
    pub fn set_config(&self, config: Value) {
        self.update_config(config, None);
    }

    pub(crate) fn set_artwork(&self, settings: &OverlaySettings, config: Value) {
        // Keep the page address and port out of the native frame, even
        // when a saved browser source is running alongside the window.
        let artwork = OverlaySettings::default().with_edits_from(settings);
        self.update_config(config, Some(artwork));
    }

    fn update_config(&self, config: Value, artwork: Option<OverlaySettings>) {
        let mut state = self.lock();
        let changed = artwork.as_ref().is_some_and(|a| a != &state.native_artwork);
        if let Some(artwork) = artwork {
            state.native_artwork = artwork;
        }
        if state.config == config {
            if changed {
                self.invalidate_output(&mut state);
                self.refresh_feed();
            }
            return;
        }
        state.config = config.clone();
        self.invalidate_output(&mut state);
        self.refresh_feed();
        drop(state);
        self.send("config", &config);
    }

    pub fn set_status(&self, status: Value) {
        let mut state = self.lock();
        if state.status == status {
            return;
        }
        state.status = status.clone();
        self.invalidate_output(&mut state);
        drop(state);
        self.send("status", &status);
    }

    #[cfg(test)]
    pub fn set_reading(&self, reading: Value) {
        self.update_reading(reading, None);
    }

    pub(crate) fn set_session_reading(&self, reading: Value, session: u64) {
        self.update_reading(reading, Some(session));
    }

    fn update_reading(&self, mut reading: Value, session: Option<u64>) {
        let mut state = self.lock();
        if session.is_some_and(|session| session != state.session) {
            return;
        }
        if reading.is_object() {
            reading["session"] = json!(state.session);
        }
        if state.reading == reading {
            return;
        }
        state.reading_item = reading
            .get("job_id")
            .filter(|job| !job.is_null())
            .and_then(|job| {
                state
                    .spine_items
                    .iter()
                    .rev()
                    .find(|item| item.get("job_id") == Some(job))
                    .or_else(|| {
                        state
                            .reading_item
                            .as_ref()
                            .filter(|item| item.get("job_id") == Some(job))
                    })
            })
            .cloned();
        state.reading = reading.clone();
        let frame = if reading.is_null() {
            json!({"session": state.session, "job_id": Value::Null})
        } else {
            reading
        };
        self.invalidate_output(&mut state);
        self.send("reading", &frame);
    }

    /// Items carry an increasing `seq` so a page can match reading updates
    /// and ignore duplicates after a reconnect.
    pub fn publish_item(&self, item: Value) {
        self.publish_item_checked(item, None, None);
    }

    pub(crate) fn publish_session_item(
        &self,
        item: Value,
        session: u64,
        observed_at_ms: u64,
        reading_job: Option<u64>,
    ) {
        self.publish_item_checked(item, Some((session, observed_at_ms)), reading_job);
    }

    fn publish_item_checked(
        &self,
        item: Value,
        boundary: Option<(u64, u64)>,
        reading_job: Option<u64>,
    ) {
        let mut state = self.lock();
        if boundary.is_some_and(|(session, observed_at_ms)| {
            session != state.session || observed_at_ms < state.replay_after_ms
        }) {
            return;
        }
        self.publish_locked(&mut state, item, reading_job);
    }

    fn publish_locked(&self, state: &mut HubState, mut item: Value, reading_job: Option<u64>) {
        state.seq += 1;
        item["seq"] = json!(state.seq);
        item["session"] = json!(state.session);
        if item["kind"] != "super_chat" {
            if state.spine_items.len() == SPINE_REPLAY_ITEMS {
                state.spine_items.pop_front();
            }
            state.spine_items.push_back(item.clone());
            let current = reading_job.or_else(|| state.reading["job_id"].as_u64());
            if item
                .get("job_id")
                .and_then(Value::as_u64)
                .is_some_and(|job| Some(job) == current)
            {
                state.reading_item = Some(item.clone());
            }
        }
        if state.items.len() == REPLAY_ITEMS {
            state.items.pop_front();
        }
        state.items.push_back(item.clone());
        self.invalidate_output(state);
        self.send("item", &item);
    }

    pub(crate) fn ensure_session_reading_item(
        &self,
        item: Value,
        session: u64,
        observed_at_ms: u64,
        job_id: u64,
    ) {
        let mut state = self.lock();
        if state.session != session
            || observed_at_ms < state.replay_after_ms
            || item["kind"] == "super_chat"
        {
            return;
        }
        let retained = state
            .spine_items
            .iter()
            .chain(state.items.iter())
            .chain(state.reading_item.iter())
            .find(|item| item["job_id"].as_u64() == Some(job_id))
            .cloned();
        if let Some(retained) = retained {
            if state.reading_item.as_ref() != Some(&retained) {
                state.reading_item = Some(retained);
                self.invalidate_output(&mut state);
            }
        } else {
            // Restore a long queued ordinary row once without rewinding the
            // live cursor. Pages deduplicate jobs already retained locally.
            self.publish_locked(&mut state, item, Some(job_id));
        }
    }

    /// A new live session starts with an empty overlay. The generation also
    /// reaches pages that were disconnected when the clear frame was sent.
    pub fn clear_items(&self) {
        let _ = self.advance_session(None);
    }

    pub(crate) fn clear_session_items(&self, session: u64) -> Option<(u64, u64)> {
        self.advance_session(Some(session))
    }

    fn advance_session(&self, expected_session: Option<u64>) -> Option<(u64, u64)> {
        let mut state = self.lock();
        if expected_session.is_some_and(|session| state.session != session) {
            return None;
        }
        state.items.clear();
        state.spine_items.clear();
        state.reading_item = None;
        state.reading = Value::Null;
        state.session = state.session.saturating_add(1);
        state.replay_after_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        let session = state.session;
        self.invalidate_output(&mut state);
        self.refresh_feed();
        self.send("clear", &json!({"session": session}));
        Some((session, state.replay_after_ms))
    }

    pub(crate) fn replay_boundary(&self) -> (u64, u64) {
        let state = self.lock();
        (state.session, state.replay_after_ms)
    }

    pub fn clients(&self) -> Vec<ClientSize> {
        self.lock().clients.values().copied().collect()
    }

    #[cfg(test)]
    pub fn has_clients(&self) -> bool {
        !self.lock().clients.is_empty()
    }

    /// Ordinary browser previews must not hide a disconnected OBS source.
    /// The agent string is a health hint only; token/origin checks still apply.
    pub(crate) fn obs_health(&self) -> (usize, u64) {
        let state = self.lock();
        (state.obs_clients.len(), state.obs_generation)
    }

    #[cfg(test)]
    pub(crate) fn token_matches(&self, candidate: &str) -> bool {
        self.token_generation_if_matches(candidate).is_some()
    }

    /// The token generation checked together with the token, so a stream can
    /// notice a reset that happened before it subscribed or while it lagged.
    fn token_generation_if_matches(&self, candidate: &str) -> Option<u64> {
        let state = self.lock();
        let expected = state.token.as_bytes();
        let candidate = candidate.as_bytes();
        if expected.is_empty() || expected.len() != candidate.len() {
            return None;
        }
        (expected
            .iter()
            .zip(candidate)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0)
            .then_some(state.token_generation)
    }

    fn token_generation(&self) -> u64 {
        self.lock().token_generation
    }

    fn hello(&self) -> Frame {
        Frame::new("hello", &self.replay_snapshot())
    }

    pub(crate) fn replay_snapshot(&self) -> Value {
        self.replay_locked(&self.lock())
    }

    fn replay_locked(&self, state: &HubState) -> Value {
        let items: Vec<Value> = if state.config["style"] == "spine" {
            // SC traffic must not evict the ordinary rows that a spine keeps
            // on screen. These caches remain bounded (12 + 12 + one read),
            // deduplicated and ordered by the original application sequence.
            let mut retained = BTreeMap::new();
            for item in state
                .items
                .iter()
                .chain(state.spine_items.iter())
                .chain(state.reading_item.iter())
            {
                if let Some(seq) = item["seq"].as_u64() {
                    retained.insert(seq, item.clone());
                }
            }
            retained.into_values().collect()
        } else {
            state.items.iter().cloned().collect()
        };
        json!({
                "instance": self.instance,
                "session": state.session,
                "heartbeat_ms": KEEPALIVE.as_millis() as u64,
                "config": state.config,
                "status": state.status,
                "reading": state.reading,
                "items": items,
        })
    }

    fn register(&self, size: ClientSize, obs: bool) -> Option<u64> {
        let mut state = self.lock();
        if state.clients.len() >= MAX_CLIENTS {
            return None;
        }
        state.next_client += 1;
        let id = state.next_client;
        state.clients.insert(id, size);
        if obs {
            state.obs_clients.insert(id, ());
            state.obs_generation = state.obs_generation.wrapping_add(1);
        }
        Some(id)
    }

    fn unregister(&self, id: u64) {
        let mut state = self.lock();
        state.clients.remove(&id);
        state.obs_clients.remove(&id);
    }
}

struct ClientGuard {
    hub: Arc<OverlayHub>,
    id: u64,
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.hub.unregister(self.id);
    }
}

/// Opt-in, short-lived local preview of the OBS overlay page.
///
/// Construction opens nothing. An explicit start binds a fresh OS-assigned
/// IPv4 loopback port, starts a new empty hub and generates a fresh local-only
/// URL. The preview does not read a profile, load a saved token, connect to
/// OBS, or consume live messages. Stopping drops the URL and drains owned
/// connections. Dropping this handle also signals cancellation.
#[derive(Default)]
pub struct PreviewOverlay {
    active: Option<ActivePreview>,
    #[cfg(test)]
    accepted_sockets: Option<tokio::sync::watch::Sender<usize>>,
}

struct ActivePreview {
    server: OverlayServer,
    token: String,
    deadline: Instant,
}

impl PreviewOverlay {
    /// Start only in direct response to opting into the preview. A repeated
    /// start while the same instance is live does not extend its lifetime.
    pub async fn start(&mut self) -> Result<(), String> {
        self.start_for(PREVIEW_LIFETIME).await
    }

    async fn start_for(&mut self, duration: Duration) -> Result<(), String> {
        if self.port().is_some() {
            return Ok(());
        }
        self.stop().await;
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|error| format!("无法启动本地叠加层预览：{error} [DV-O01]"))?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let hub = OverlayHub::new();
        hub.set_token(&token);
        let deadline = Instant::now() + duration;
        let server = OverlayServer::serve(
            listener,
            port,
            hub,
            bundled_overlay_assets(),
            Some(deadline),
            #[cfg(test)]
            self.accepted_sockets.take(),
        );
        self.active = Some(ActivePreview {
            server,
            token,
            deadline,
        });
        Ok(())
    }

    pub fn port(&self) -> Option<u16> {
        self.running().map(|active| active.server.port())
    }

    /// Monotonic deadline for guards on already published local URLs.
    pub fn expiry_at(&self) -> Option<std::time::Instant> {
        self.running().map(|active| active.deadline.into_std())
    }

    /// Return a fresh, short-lived local URL only while the preview is open.
    /// The caller should display or copy it explicitly, never log or persist it.
    pub fn url(&self) -> Option<String> {
        self.running().map(|active| {
            format!(
                "http://127.0.0.1:{}/overlay?token={}",
                active.server.port(),
                active.token
            )
        })
    }

    fn running(&self) -> Option<&ActivePreview> {
        self.active.as_ref().filter(|active| {
            Instant::now() < active.deadline
                && !active.server.cancel.is_cancelled()
                && active
                    .server
                    .accept_task
                    .as_ref()
                    .is_some_and(|task| !task.is_finished())
        })
    }

    pub async fn stop(&mut self) {
        if let Some(active) = self.active.take() {
            active.server.stop().await;
        }
    }

    /// Await the local listener's cancellation/expiry without polling it.
    /// Call only after start; when idle there is nothing to wait for. For
    /// deterministic socket cleanup follow this with `stop().await`.
    pub async fn wait_until_stopped(&self) {
        if let Some(active) = &self.active {
            active.server.cancel.cancelled().await;
        }
    }
}

/// A running loopback listener. Dropping it stops accepting and closes the
/// event streams it served.
pub struct OverlayServer {
    cancel: CancellationToken,
    port: u16,
    accept_task: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for OverlayServer {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl OverlayServer {
    /// Try the saved port first, then the next few, so an OBS scene keeps the
    /// same address unless another program took it. `0` asks the OS (tests).
    pub async fn bind(
        preferred: u16,
        hub: Arc<OverlayHub>,
        assets: AssetLoader,
    ) -> Result<Self, String> {
        let attempts = if preferred == 0 { 1 } else { PORT_ATTEMPTS };
        let mut last_error = None;
        for offset in 0..attempts {
            let Some(port) = preferred.checked_add(offset) else {
                break;
            };
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => {
                    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
                    return Ok(Self::serve(
                        listener,
                        port,
                        hub,
                        assets,
                        None,
                        #[cfg(test)]
                        None,
                    ));
                }
                Err(error) => last_error = Some(error),
            }
        }
        let reason = last_error
            .map(|error| error.to_string())
            .unwrap_or_else(|| "端口无效".into());
        Err(format!(
            "OBS 叠加层无法使用本机端口 {preferred} 起的 {attempts} 个端口：{reason} [DV-O01]"
        ))
    }

    fn serve(
        listener: TcpListener,
        port: u16,
        hub: Arc<OverlayHub>,
        assets: AssetLoader,
        deadline: Option<Instant>,
        #[cfg(test)] accepted_sockets: Option<tokio::sync::watch::Sender<usize>>,
    ) -> Self {
        let cancel = CancellationToken::new();
        let accept_cancel = cancel.clone();
        let accept_task = tokio::spawn(async move {
            let preview = deadline.is_some();
            let _failure_cancel = preview.then(|| accept_cancel.clone().drop_guard());
            let expiry = async move {
                match deadline {
                    Some(deadline) => sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::pin!(expiry);
            let mut owned = JoinSet::new();
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = accept_cancel.cancelled() => break,
                    _ = &mut expiry => break,
                    _ = owned.join_next(), if !owned.is_empty() => continue,
                    accepted = listener.accept(), if !preview || owned.len() < MAX_PREVIEW_CONNECTIONS => accepted,
                };
                let Ok((stream, _)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let hub = hub.clone();
                let assets = assets.clone();
                let cancel = accept_cancel.clone();
                let connection = async move {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {},
                        _ = handle(stream, port, hub, assets, cancel.clone(), preview) => {},
                    }
                };
                if preview {
                    owned.spawn(connection);
                    #[cfg(test)]
                    if let Some(count) = &accepted_sockets {
                        // Cumulative: the observer cannot miss a short
                        // in-flight admission between two observations.
                        count.send_modify(|accepted| *accepted += 1);
                    }
                } else {
                    // Preserve the legacy application's connection scheduling.
                    tokio::spawn(connection);
                }
            }
            if preview {
                // Stop listening before draining bounded in-flight requests.
                drop(listener);
                accept_cancel.cancel();
                while owned.join_next().await.is_some() {}
            }
        });
        Self {
            cancel,
            port,
            accept_task: Some(accept_task),
        }
    }

    pub async fn stop(mut self) {
        self.cancel.cancel();
        if let Some(task) = self.accept_task.take() {
            let _ = task.await;
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

#[derive(Debug, Default, PartialEq)]
struct Request {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    host: Option<String>,
    origin: Option<String>,
    obs_agent: bool,
}

impl Request {
    fn parse(head: &str) -> Option<Self> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let method = first.next()?.to_owned();
        let target = first.next()?;
        if !first.next()?.starts_with("HTTP/1.") || !target.starts_with('/') {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                (key.to_owned(), value.to_owned())
            })
            .collect();
        let mut request = Self {
            method,
            path: path.to_owned(),
            query,
            ..Self::default()
        };
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim().to_owned();
            if name.eq_ignore_ascii_case("host") {
                request.host = Some(value);
            } else if name.eq_ignore_ascii_case("origin") {
                request.origin = Some(value);
            } else if name.eq_ignore_ascii_case("user-agent") {
                request.obs_agent = value.split_ascii_whitespace().any(|part| {
                    part.strip_prefix("OBS/")
                        .is_some_and(|version| !version.is_empty())
                });
            }
        }
        Some(request)
    }

    fn size(&self) -> ClientSize {
        let read = |key: &str, fallback: u32| {
            self.query
                .get(key)
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| (1..=16_384).contains(value))
                .unwrap_or(fallback)
        };
        ClientSize {
            width: read("w", 1920),
            height: read("h", 1080),
        }
    }
}

enum Route {
    Respond {
        status: &'static str,
        content_type: &'static str,
        body: Vec<u8>,
        cache: &'static str,
    },
    /// The size and the token generation that admitted the stream.
    Events(ClientSize, u64),
}

fn text(status: &'static str, message: &str) -> Route {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>超绝可爱弹幕姬</title>\
         <body style=\"margin:0;font:16px sans-serif;color:#fff;background:transparent\">\
         <p style=\"margin:24px;padding:12px 16px;background:rgba(20,18,28,.8);border-radius:10px;display:inline-block\">{message}</p>"
    );
    Route::Respond {
        status,
        content_type: "text/html; charset=utf-8",
        body: body.into_bytes(),
        cache: "no-store",
    }
}

fn route(request: &Request, port: u16, hub: &OverlayHub, assets: &AssetLoader) -> Route {
    if request.method != "GET" {
        return text("405 Method Not Allowed", "只支持 GET");
    }
    let local = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host_ok = request
        .host
        .as_deref()
        .is_some_and(|host| local.iter().any(|item| item.eq_ignore_ascii_case(host)));
    let origin_ok = request.origin.as_deref().is_none_or(|origin| {
        local
            .iter()
            .any(|item| origin.eq_ignore_ascii_case(&format!("http://{item}")))
    });
    if !host_ok || !origin_ok {
        return text("403 Forbidden", "只允许本机 OBS 直接打开");
    }
    let token_generation = request
        .query
        .get("token")
        .and_then(|token| hub.token_generation_if_matches(token));
    match (request.path.as_str(), token_generation) {
        ("/overlay", Some(_)) => Route::Respond {
            status: "200 OK",
            content_type: "text/html; charset=utf-8",
            body: PAGE.as_bytes().to_vec(),
            cache: "no-store",
        },
        ("/overlay/events", Some(generation)) => Route::Events(request.size(), generation),
        ("/overlay" | "/overlay/events", None) => text(
            "403 Forbidden",
            "叠加层地址已失效，请在弹幕姬“设置 → OBS 叠加层”中复制新地址。",
        ),
        ("/favicon.ico", _) => Route::Respond {
            status: "204 No Content",
            content_type: "text/plain",
            body: Vec::new(),
            cache: "max-age=86400",
        },
        (path, _) => match path.strip_prefix("/overlay/fonts/") {
            // Tauri answers unknown asset names with index.html, so only real
            // WOFF2 data is served as a font.
            Some(name) if FONTS.contains(&name) => match assets(name) {
                Some(body) if body.starts_with(b"wOF2") => Route::Respond {
                    status: "200 OK",
                    content_type: "font/woff2",
                    body,
                    cache: "max-age=86400",
                },
                _ => text("404 Not Found", "字体不可用"),
            },
            _ => text("404 Not Found", "页面不存在"),
        },
    }
}

async fn read_head(stream: &mut TcpStream) -> std::io::Result<Option<String>> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            buffer.truncate(end);
            return Ok(String::from_utf8(buffer).ok());
        }
        if buffer.len() > MAX_REQUEST_HEAD {
            return Ok(None);
        }
    }
}

fn response_head(status: &str, content_type: &str, length: Option<usize>, cache: &str) -> String {
    response_head_with_csp(status, content_type, length, cache, PAGE_CSP)
}

fn response_head_with_csp(
    status: &str,
    content_type: &str,
    length: Option<usize>,
    cache: &str,
    csp: &str,
) -> String {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: {cache}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {csp}\r\n"
    );
    match length {
        Some(length) => head.push_str(&format!(
            "Content-Length: {length}\r\nConnection: close\r\n"
        )),
        None => head.push_str("Connection: keep-alive\r\n"),
    }
    head.push_str("\r\n");
    head
}

async fn handle(
    mut stream: TcpStream,
    port: u16,
    hub: Arc<OverlayHub>,
    assets: AssetLoader,
    cancel: CancellationToken,
    preview: bool,
) {
    let csp = if preview { PREVIEW_CSP } else { PAGE_CSP };
    let Ok(Ok(Some(head))) = timeout(Duration::from_secs(5), read_head(&mut stream)).await else {
        return;
    };
    let Some(request) = Request::parse(&head) else {
        let head =
            response_head_with_csp("400 Bad Request", "text/plain", Some(0), "no-store", csp);
        let _ = timeout(WRITE_TIMEOUT, stream.write_all(head.as_bytes())).await;
        return;
    };
    match route(&request, port, &hub, &assets) {
        Route::Respond {
            status,
            content_type,
            body,
            cache,
        } => {
            let head = response_head_with_csp(status, content_type, Some(body.len()), cache, csp);
            let _ = timeout(WRITE_TIMEOUT, async {
                stream.write_all(head.as_bytes()).await?;
                stream.write_all(&body).await?;
                stream.shutdown().await
            })
            .await;
        }
        Route::Events(size, generation) => {
            stream_events(stream, hub, size, generation, request.obs_agent, cancel).await
        }
    }
}

async fn write_frame(writer: &mut tokio::net::tcp::OwnedWriteHalf, data: &str) -> Result<(), ()> {
    match timeout(WRITE_TIMEOUT, writer.write_all(data.as_bytes())).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(()),
    }
}

async fn stream_events(
    stream: TcpStream,
    hub: Arc<OverlayHub>,
    size: ClientSize,
    token_generation: u64,
    obs: bool,
    cancel: CancellationToken,
) {
    // Subscribe before taking the hello snapshot so no update falls between.
    let mut frames = hub.frames.subscribe();
    let (mut reader, mut writer) = stream.into_split();
    // A reset sent before the subscription never reaches this stream.
    if hub.token_generation() != token_generation {
        let head = response_head("403 Forbidden", "text/plain", Some(0), "no-store");
        let _ = write_frame(&mut writer, &head).await;
        return;
    }
    let Some(id) = hub.register(size, obs) else {
        let head = response_head("503 Service Unavailable", "text/plain", Some(0), "no-store");
        let _ = write_frame(&mut writer, &head).await;
        return;
    };
    let _guard = ClientGuard {
        hub: hub.clone(),
        id,
    };
    let head = response_head(
        "200 OK",
        "text/event-stream; charset=utf-8",
        None,
        "no-store",
    );
    let opening = format!("{head}retry: 2000\n\n{}", hub.hello().encode());
    if write_frame(&mut writer, &opening).await.is_err() {
        return;
    }
    let mut discard = [0u8; 256];
    loop {
        // The reset frame can be skipped when this stream lags behind.
        if hub.token_generation() != token_generation {
            break;
        }
        let next = tokio::select! {
            _ = cancel.cancelled() => break,
            read = reader.read(&mut discard) => match read {
                Ok(0) | Err(_) => break,
                Ok(_) => continue,
            },
            frame = frames.recv() => match frame {
                Ok(frame) => {
                    let reset = frame.event == "reset";
                    if write_frame(&mut writer, &frame.encode()).await.is_err() || reset {
                        break;
                    }
                    continue;
                }
                Err(broadcast::error::RecvError::Lagged(_))
                    if hub.token_generation() != token_generation =>
                {
                    break;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => hub.hello().encode(),
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = tokio::time::sleep(KEEPALIVE) => Frame::new("heartbeat", &json!({})).encode(),
        };
        if write_frame(&mut writer, &next).await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_idle_reuses_replay_and_only_inputs_wake_the_feed() {
        let hub = OverlayHub::new();
        let mut paint = hub.output_changes();
        let mut interest = hub.feed_changes();
        hub.set_status(json!({"words": 0}));
        assert!(!paint.has_changed().unwrap());
        hub.set_native_active(true);
        assert!(interest.has_changed().unwrap());
        assert!(paint.has_changed().unwrap());
        interest.mark_unchanged();
        paint.mark_unchanged();
        let first = hub.native_frame().unwrap().1;
        hub.set_native_active(true);
        hub.set_status(json!({"words": 0}));
        assert!(!paint.has_changed().unwrap());
        assert!(Arc::ptr_eq(&first, &hub.native_frame().unwrap().1));
        hub.publish_item(json!({"kind":"danmaku","message":"hello","job_id":42}));
        hub.set_reading(json!({"job_id":42,"played_ms":20}));
        assert!(paint.has_changed().unwrap());
        paint.mark_unchanged();
        let next = hub.native_frame().unwrap().1;
        assert!(!Arc::ptr_eq(&first, &next));
        assert_eq!(next["reading"]["played_ms"], 20);
        assert!(first["items"].as_array().unwrap().is_empty());
        assert_eq!(next["items"][0]["message"], "hello");
        hub.set_reading(json!({"job_id":42,"played_ms":20}));
        assert!(!paint.has_changed().unwrap() && !interest.has_changed().unwrap());
        hub.clear_items();
        assert!(paint.has_changed().unwrap() && interest.has_changed().unwrap());
        let cleared = hub.native_frame().unwrap().1;
        assert_eq!(cleared["session"], 1);
        assert_eq!(cleared["items"], json!([]));
        hub.set_native_active(false);
        assert!(hub.native_frame().is_none() && hub.lock().native_replay.is_none());
    }

    #[test]
    fn overlay_session_clear_marks_empty_history_and_resets_reading() {
        let hub = OverlayHub::new();
        let mut frames = hub.frames.subscribe();
        hub.set_reading(json!({"job_id":7,"played_ms":100}));
        assert_eq!(frames.try_recv().unwrap().event, "reading");
        hub.clear_items();
        let clear = frames.try_recv().unwrap();
        assert_eq!(clear.event, "clear");
        assert_eq!(
            serde_json::from_str::<Value>(&clear.data).unwrap()["session"],
            1
        );
        let hello = hub.replay_snapshot();
        assert_eq!(hello["session"], 1);
        assert_eq!(hello["items"], json!([]));
        assert_eq!(hello["reading"], Value::Null);
        assert!(hub.replay_boundary().1 > 0);
        hub.publish_item(json!({"kind":"danmaku","message":"旧场"}));
        hub.clear_items();
        hub.publish_item(json!({"kind":"danmaku","message":"新场"}));
        let hello = hub.replay_snapshot();
        assert_eq!(hello["session"], 2);
        assert_eq!(hello["items"].as_array().unwrap().len(), 1);
        assert_eq!(hello["items"][0]["message"], "新场");
        assert_eq!(hello["items"][0]["seq"], 2);
    }

    #[test]
    fn overlay_session_replay_is_bounded_without_clients_and_has_no_age_expiry() {
        let hub = OverlayHub::new();
        assert!(!hub.has_clients());
        for index in 1..=20 {
            hub.publish_item(json!({"kind":"danmaku","at":1,"message":index.to_string()}));
        }
        let hello = hub.replay_snapshot();
        let items = hello["items"].as_array().unwrap();
        assert_eq!(items.len(), REPLAY_ITEMS);
        assert_eq!(items[0]["message"], "9");
        assert_eq!(items[REPLAY_ITEMS - 1]["seq"], 20);
        assert_eq!(hello["session"], 0);
    }

    #[test]
    fn overlay_session_rejects_delayed_packets_and_reading_from_an_old_feed() {
        let hub = OverlayHub::new();
        let old_session = hub.replay_boundary().0;
        hub.clear_items();
        let (session, cutoff) = hub.replay_boundary();
        hub.publish_session_item(
            json!({"kind":"danmaku","message":"旧读包"}),
            old_session,
            cutoff + 1,
            None,
        );
        hub.set_session_reading(json!({"job_id":7}), old_session);
        hub.publish_session_item(
            json!({"kind":"danmaku","message":"旧时间"}),
            session,
            cutoff - 1,
            None,
        );
        assert_eq!(hub.replay_snapshot()["items"], json!([]));
        assert!(hub.replay_snapshot()["reading"].is_null());
        hub.publish_session_item(
            json!({"kind":"danmaku","message":"本场"}),
            session,
            cutoff + 1,
            None,
        );
        hub.set_session_reading(json!({"job_id":8}), session);
        let hello = hub.replay_snapshot();
        assert_eq!(hello["items"][0]["session"], session);
        assert_eq!(hello["reading"]["session"], session);
        assert_eq!(hello["items"][0]["seq"], 1);
        // A receiver tick captured the old app snapshot before a clear. Its
        // conditional fallback must neither erase the new row nor advance it.
        assert!(hub.clear_session_items(old_session).is_none());
        assert_eq!(hub.replay_snapshot(), hello);
        assert_eq!(hub.replay_boundary().0, session);
    }

    #[test]
    fn overlay_spine_replay_keeps_ordinary_rows_and_current_read_when_sc_floods() {
        let hub = OverlayHub::new();
        hub.set_config(json!({"style":"spine"}));
        hub.publish_item(json!({"kind":"danmaku","job_id":7,"message":"还在播报"}));
        hub.set_reading(json!({"job_id":7}));
        for index in 2..=30 {
            hub.publish_item(json!({"kind":"danmaku","message":index.to_string()}));
        }
        for index in 31..=80 {
            hub.publish_item(json!({"kind":"super_chat","message":index.to_string()}));
        }
        let hello = hub.replay_snapshot();
        let items = hello["items"].as_array().unwrap();
        assert_eq!(items.len(), REPLAY_ITEMS + SPINE_REPLAY_ITEMS + 1);
        assert_eq!(items[0]["job_id"], 7);
        assert_eq!(
            items
                .iter()
                .filter(|item| item["kind"] == "danmaku")
                .count(),
            SPINE_REPLAY_ITEMS + 1
        );
        assert_eq!(
            items
                .iter()
                .filter(|item| item["kind"] == "super_chat")
                .count(),
            REPLAY_ITEMS
        );
        assert!(
            items
                .windows(2)
                .all(|pair| pair[0]["seq"].as_u64() < pair[1]["seq"].as_u64())
        );
        hub.set_reading(Value::Null);
        let settled = hub.replay_snapshot();
        assert_eq!(
            settled["items"].as_array().unwrap().len(),
            REPLAY_ITEMS + SPINE_REPLAY_ITEMS
        );
        hub.set_config(json!({"style":"card"}));
        assert_eq!(
            hub.replay_snapshot()["items"].as_array().unwrap().len(),
            REPLAY_ITEMS
        );
        hub.clear_items();
        hub.set_config(json!({"style":"spine"}));
        assert_eq!(hub.replay_snapshot()["items"], json!([]));
    }

    #[test]
    fn overlay_reading_pin_reuses_cached_sequence_and_emits_missing_job_only_once() {
        let hub = OverlayHub::new();
        hub.set_config(json!({"style":"spine"}));
        hub.publish_item(json!({"kind":"danmaku","job_id":7,"message":"已有"}));
        let before = hub.replay_snapshot();
        let mut frames = hub.frames.subscribe();
        hub.ensure_session_reading_item(
            json!({"kind":"danmaku","job_id":7,"message":"已有"}),
            0,
            1,
            7,
        );
        assert_eq!(hub.replay_snapshot(), before);
        assert!(frames.try_recv().is_err());
        for _ in 0..3 {
            hub.ensure_session_reading_item(
                json!({"kind":"danmaku","job_id":8,"message":"需要补回"}),
                0,
                1,
                8,
            );
        }
        assert_eq!(frames.try_recv().unwrap().event, "item");
        assert!(frames.try_recv().is_err());
        let hello = hub.replay_snapshot();
        assert_eq!(hello["items"].as_array().unwrap().len(), 2);
        assert_eq!(hello["items"][1]["seq"], 2);
    }
    use tokio::io::AsyncBufReadExt;

    #[test]
    fn native_overlay_fonts_match_the_route_allowlist_without_host_files() {
        let load = bundled_overlay_assets();
        for &name in FONTS {
            let bytes =
                load(name).expect("each overlay font must be compiled into the native loader");
            assert!(bytes.starts_with(b"wOF2"), "not a WOFF2 font: {name}");
            assert!(
                PAGE.contains(name),
                "unused font in overlay allowlist: {name}"
            );
        }
        for invalid in [
            "",
            "../InstrumentSerif-Regular.woff2",
            "fonts/InstrumentSerif-Italic.woff2",
            "app.js",
            "instrumentserif-regular.woff2",
        ] {
            assert!(load(invalid).is_none(), "unexpected alias: {invalid}");
        }
    }

    #[tokio::test]
    async fn native_overlay_loader_serves_fonts_over_the_same_loopback_route() {
        let hub = OverlayHub::new();
        hub.set_token("0123456789abcdef0123456789abcdef");
        let server = OverlayServer::bind(0, hub, bundled_overlay_assets())
            .await
            .unwrap();
        let port = server.port();
        for &name in FONTS {
            let path = format!("/overlay/fonts/{name}");
            let response = get(port, &path, "").await;
            assert!(response.starts_with("HTTP/1.1 200 OK"), "{name}");
            assert!(response.contains("Content-Type: font/woff2"), "{name}");
            assert!(response.contains("\r\n\r\nwOF2"), "{name}");
        }
        let denied = get(port, "/overlay/fonts/../app.js", "").await;
        assert!(denied.starts_with("HTTP/1.1 404"));
    }

    async fn preview_sse(port: u16, token: &str) -> (String, tokio::io::BufReader<TcpStream>) {
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        client
            .write_all(
                format!(
                    "GET /overlay/events?token={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut client = tokio::io::BufReader::new(client);
        let mut status = String::new();
        timeout(Duration::from_secs(5), client.read_line(&mut status))
            .await
            .expect("preview did not answer")
            .unwrap();
        (status, client)
    }

    async fn preview_hello(client: &mut tokio::io::BufReader<TcpStream>) -> Value {
        timeout(Duration::from_secs(5), async {
            loop {
                let mut line = String::new();
                assert_ne!(client.read_line(&mut line).await.unwrap(), 0);
                if let Some(json) = line.strip_prefix("data: ") {
                    return serde_json::from_str(json).unwrap();
                }
            }
        })
        .await
        .expect("preview never sent a hello frame")
    }

    async fn read_until_preview_socket_closes(mut socket: impl AsyncReadExt + Unpin) -> Vec<u8> {
        let mut bytes = Vec::new();
        let result = timeout(Duration::from_secs(5), socket.read_to_end(&mut bytes))
            .await
            .expect("preview retained a connection after teardown");
        if let Err(error) = result {
            // Windows may reset a local socket that still has unread input.
            assert!(
                matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ),
                "{error}"
            );
        }
        bytes
    }

    async fn assert_preview_socket_closes(socket: impl AsyncReadExt + Unpin) {
        read_until_preview_socket_closes(socket).await;
    }

    #[tokio::test]
    async fn ephemeral_preview_requires_explicit_start_and_closes_page_clients() {
        let mut preview = PreviewOverlay::default();
        assert!(preview.port().is_none() && preview.url().is_none());
        preview.stop().await;
        preview.start().await.unwrap();
        let port = preview.port().unwrap();
        let address = preview.url().unwrap();
        let prefix = format!("http://127.0.0.1:{port}/overlay?token=");
        let token = address.strip_prefix(&prefix).unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(port, 0);
        let deadline = preview.active.as_ref().unwrap().deadline;
        preview.start().await.unwrap();
        assert!(preview.url().as_deref() == Some(address.as_str()));
        assert_eq!(preview.active.as_ref().unwrap().deadline, deadline);

        assert!(get(port, "/overlay", "").await.starts_with("HTTP/1.1 403"));
        let path = format!("/overlay?token={token}");
        let page = get(port, &path, "").await;
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains(&format!("Content-Security-Policy: {PREVIEW_CSP}")));
        let (status, mut events) = preview_sse(port, token).await;
        assert!(status.starts_with("HTTP/1.1 200"));
        let hello = preview_hello(&mut events).await;
        assert_eq!(hello["items"], json!([]));
        assert_eq!(hello["reading"], Value::Null);
        assert_eq!(hello["status"], json!({}));
        let mut idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        idle.write_all(b"GET /overlay HTTP/1.1\r\n").await.unwrap();
        preview.stop().await;
        preview.stop().await;
        assert!(preview.url().is_none());
        assert_preview_socket_closes(events).await;
        assert_preview_socket_closes(idle).await;
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());

        preview.start().await.unwrap();
        let new_port = preview.port().unwrap();
        // An old URL's token cannot authorize a subsequent preview, even
        // if the OS happens to recycle the loopback port.
        assert!(get(new_port, &path, "").await.starts_with("HTTP/1.1 403"));
        preview.stop().await;
    }

    #[tokio::test]
    async fn ephemeral_preview_bounds_streams_and_drop_cancels_clients() {
        let mut preview = PreviewOverlay::default();
        preview.start().await.unwrap();
        let port = preview.port().unwrap();
        let active = preview.active.as_ref().unwrap();
        let mut streams = Vec::new();
        for _ in 0..MAX_CLIENTS {
            let (status, stream) = preview_sse(port, &active.token).await;
            assert!(status.starts_with("HTTP/1.1 200"));
            streams.push(stream);
        }
        let (status, extra) = preview_sse(port, &active.token).await;
        assert!(status.starts_with("HTTP/1.1 503"));
        assert_preview_socket_closes(extra).await;
        drop(preview);
        for stream in streams {
            assert_preview_socket_closes(stream).await;
        }
        // Drop signals cancellation; unlike stop(), it cannot wait on the
        // accept task. A stream task might observe that signal first.
        timeout(Duration::from_secs(5), async {
            loop {
                match TcpListener::bind(("127.0.0.1", port)).await {
                    Ok(_) => break,
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    Err(error) => panic!("{error}"),
                }
            }
        })
        .await
        .expect("dropped preview retained the listener");
    }

    #[tokio::test]
    async fn ephemeral_preview_bounds_incomplete_headers_and_cancels_an_excess_request() {
        async fn send(port: u16, complete: bool) -> TcpStream {
            let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let end = if complete { "\r\n" } else { "" };
            let request = format!("GET /overlay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{end}");
            socket.write_all(request.as_bytes()).await.unwrap();
            socket
        }

        async fn saw_count(observer: &mut tokio::sync::watch::Receiver<usize>, expected: usize) {
            let value = timeout(
                Duration::from_secs(3),
                observer.wait_for(|seen| *seen >= expected),
            )
            .await
            .expect("did not accept the expected loopback client")
            .unwrap();
            assert_eq!(*value, expected);
        }

        async fn remains_pending(
            observer: &mut tokio::sync::watch::Receiver<usize>,
            current: usize,
        ) {
            // This follows positive acknowledgments for each accepted socket,
            // not a blind sleep after connecting a guessed number of peers.
            assert!(
                timeout(
                    Duration::from_millis(75),
                    observer.wait_for(|seen| *seen > current),
                )
                .await
                .is_err(),
                "server admitted an extra request while all header readers were occupied",
            );
        }

        const EXPECTED_LIMIT: usize = 16;
        assert_eq!(MAX_PREVIEW_CONNECTIONS, EXPECTED_LIMIT);
        let (accepted_sockets, mut observer) = tokio::sync::watch::channel(0);
        let mut preview = PreviewOverlay {
            accepted_sockets: Some(accepted_sockets),
            ..PreviewOverlay::default()
        };
        preview.start().await.unwrap();
        let port = preview.port().unwrap();
        let mut partial = Vec::new();
        for count in 1..=EXPECTED_LIMIT {
            partial.push(send(port, false).await);
            saw_count(&mut observer, count).await;
        }
        let pending = send(port, true).await;
        remains_pending(&mut observer, EXPECTED_LIMIT).await;

        // Free exactly one slot to distinguish bounded admission from a
        // broken server or a request which never actually reached loopback.
        drop(partial.pop().unwrap());
        saw_count(&mut observer, EXPECTED_LIMIT + 1).await;
        let response = read_until_preview_socket_closes(pending).await;
        assert!(response.starts_with(b"HTTP/1.1 403 Forbidden"));

        partial.push(send(port, false).await);
        saw_count(&mut observer, EXPECTED_LIMIT + 2).await;
        let canceled = send(port, true).await;
        remains_pending(&mut observer, EXPECTED_LIMIT + 2).await;
        preview.stop().await;
        assert_eq!(*observer.borrow(), EXPECTED_LIMIT + 2);
        assert!(read_until_preview_socket_closes(canceled).await.is_empty());
        for socket in partial {
            assert!(read_until_preview_socket_closes(socket).await.is_empty());
        }
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());
    }

    #[tokio::test]
    async fn ephemeral_preview_lifetime_ends_while_a_page_is_open() {
        let mut preview = PreviewOverlay::default();
        preview.start_for(Duration::from_secs(2)).await.unwrap();
        let port = preview.port().unwrap();
        let (status, mut stream) = preview_sse(port, &preview.active.as_ref().unwrap().token).await;
        assert!(status.starts_with("HTTP/1.1 200"));
        preview_hello(&mut stream).await;
        timeout(Duration::from_secs(5), preview.wait_until_stopped())
            .await
            .expect("preview did not signal expiry");
        assert_preview_socket_closes(stream).await;
        assert!(preview.url().is_none());
        assert!(preview.expiry_at().is_none());
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());
        preview.stop().await;
    }

    fn assets() -> AssetLoader {
        Arc::new(|name: &str| match name {
            "InstrumentSerif-Regular.woff2" => Some(b"wOF2".to_vec()),
            // Tauri's fallback for a missing asset is the app page itself.
            _ => Some(b"<!doctype html>".to_vec()),
        })
    }

    async fn server() -> (OverlayServer, Arc<OverlayHub>) {
        let hub = OverlayHub::new();
        hub.set_token("0123456789abcdef0123456789abcdef");
        let server = OverlayServer::bind(0, hub.clone(), assets()).await.unwrap();
        (server, hub)
    }

    async fn get(port: u16, target: &str, extra: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra}\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8_lossy(&response).into_owned()
    }

    #[test]
    fn requests_parse_paths_queries_and_security_headers() {
        let request = Request::parse(
            "GET /overlay/events?token=abc&w=3840&h=1728 HTTP/1.1\r\nHOST: localhost:9\r\nOrigin: http://localhost:9",
        )
        .unwrap();
        assert_eq!(request.path, "/overlay/events");
        assert_eq!(request.query["token"], "abc");
        assert_eq!(request.host.as_deref(), Some("localhost:9"));
        assert_eq!(request.origin.as_deref(), Some("http://localhost:9"));
        assert_eq!(
            request.size(),
            ClientSize {
                width: 3840,
                height: 1728
            }
        );
        let odd = Request::parse("GET /x?w=0&h=99999 HTTP/1.1").unwrap();
        assert_eq!(
            odd.size(),
            ClientSize {
                width: 1920,
                height: 1080
            }
        );
        assert!(Request::parse("GET overlay HTTP/1.1").is_none());
        assert!(Request::parse("garbage").is_none());
        assert!(
            Request::parse(
                "GET /overlay/events HTTP/1.1\r\nUser-Agent: Mozilla/5.0 Chrome/126 OBS/32.2.2"
            )
            .unwrap()
            .obs_agent
        );
        assert!(
            !Request::parse("GET /overlay/events HTTP/1.1\r\nUser-Agent: browser-preview")
                .unwrap()
                .obs_agent
        );
    }

    #[tokio::test]
    async fn closing_overlay_disconnects_incomplete_http_clients() {
        let (server, _) = server().await;
        let port = server.port();
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        client
            .write_all(b"GET /overlay HTTP/1.1\r\n")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        drop(server);
        let mut byte = [0];
        assert_eq!(
            timeout(Duration::from_millis(500), client.read(&mut byte))
                .await
                .expect("closed overlay retained an HTTP client")
                .unwrap(),
            0
        );
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());
    }

    #[tokio::test]
    async fn page_requires_token_loopback_host_and_same_origin() {
        let (server, _hub) = server().await;
        let port = server.port();
        let ok = get(port, "/overlay?token=0123456789abcdef0123456789abcdef", "").await;
        assert!(ok.starts_with("HTTP/1.1 200 OK"));
        assert!(ok.contains("Content-Security-Policy: default-src 'none'"));
        assert!(ok.contains("<!doctype html>"));
        let wrong = get(port, "/overlay?token=0123456789abcdef0123456789abcdee", "").await;
        assert!(wrong.starts_with("HTTP/1.1 403"));
        assert!(!wrong.contains("EventSource"));
        let missing = get(port, "/overlay", "").await;
        assert!(missing.starts_with("HTTP/1.1 403"));
        // A rebinding page reaches the port under a foreign host name.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(
                b"GET /overlay?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: evil.example\r\n\r\n",
            )
            .await
            .unwrap();
        let mut rebinding = String::new();
        stream.read_to_string(&mut rebinding).await.unwrap();
        assert!(rebinding.starts_with("HTTP/1.1 403"));
        let cross = get(
            port,
            "/overlay/events?token=0123456789abcdef0123456789abcdef",
            "Origin: https://evil.example\r\n",
        )
        .await;
        assert!(cross.starts_with("HTTP/1.1 403"));
        let font = get(port, "/overlay/fonts/InstrumentSerif-Regular.woff2", "").await;
        assert!(font.starts_with("HTTP/1.1 200 OK") && font.ends_with("wOF2"));
        let missing = get(port, "/overlay/fonts/InstrumentSerif-Italic.woff2", "").await;
        assert!(missing.starts_with("HTTP/1.1 404") && missing.contains("字体不可用"));
        let traversal = get(port, "/overlay/fonts/../app.js", "").await;
        assert!(traversal.starts_with("HTTP/1.1 404"));
        let post = {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            stream
                .write_all(
                    format!("POST /overlay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
                )
                .await
                .unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).await.unwrap();
            text
        };
        assert!(post.starts_with("HTTP/1.1 405"));
    }

    #[tokio::test]
    async fn events_replay_state_stream_updates_and_track_clients() {
        let (server, hub) = server().await;
        let port = server.port();
        hub.set_config(json!({"style":"spine"}));
        hub.publish_item(json!({"kind":"danmaku","message":"早"}));
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (read, mut write) = stream.into_split();
        write
            .write_all(
                format!(
                    "GET /overlay/events?token=0123456789abcdef0123456789abcdef&w=2560&h=1600 HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut lines = tokio::io::BufReader::new(read).lines();
        let mut next_data = async || loop {
            let line = timeout(Duration::from_secs(5), lines.next_line())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            if let Some(data) = line.strip_prefix("data: ") {
                return serde_json::from_str::<Value>(data).unwrap();
            }
        };
        let hello = next_data().await;
        assert_eq!(hello["heartbeat_ms"], 15_000);
        assert_eq!(hello["config"]["style"], "spine");
        assert_eq!(hello["items"][0]["message"], "早");
        assert_eq!(hello["items"][0]["seq"], 1);
        assert_eq!(
            hub.clients(),
            vec![ClientSize {
                width: 2560,
                height: 1600
            }]
        );
        hub.publish_item(json!({"kind":"danmaku","message":"晚上好"}));
        let item = next_data().await;
        assert_eq!(item["message"], "晚上好");
        assert_eq!(item["seq"], 2);
        hub.set_status(json!({"connection":"connected"}));
        hub.set_status(json!({"connection":"connected"}));
        hub.set_reading(json!({"job_id":4,"played_ms":120}));
        assert_eq!(next_data().await["connection"], "connected");
        assert_eq!(next_data().await["job_id"], 4);
        // A new token closes pages opened with the old address.
        hub.set_token("ffffffffffffffffffffffffffffffff");
        assert_eq!(next_data().await, json!({}));
        timeout(Duration::from_secs(5), async {
            while hub.has_clients() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        drop(write);
    }

    #[tokio::test]
    async fn token_reset_closes_a_stream_that_missed_the_reset_frame() {
        let (server, hub) = server().await;
        let port = server.port();
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (read, mut write) = stream.into_split();
        write
            .write_all(
                format!(
                    "GET /overlay/events?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut lines = tokio::io::BufReader::new(read).lines();
        while !timeout(Duration::from_secs(5), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .starts_with("data: ")
        {}
        // Nothing below yields, so the stream task lags past the reset frame.
        hub.set_token("ffffffffffffffffffffffffffffffff");
        for index in 0..300 {
            hub.publish_item(json!({"kind":"danmaku","message":index.to_string()}));
        }
        timeout(Duration::from_secs(5), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                assert_ne!(line, "event: hello", "a revoked address received a replay");
            }
        })
        .await
        .expect("a revoked event stream stayed open");
        drop(write);
    }

    #[tokio::test]
    async fn token_reset_before_subscribe_rejects_the_stream() {
        let hub = OverlayHub::new();
        hub.set_token("0123456789abcdef0123456789abcdef");
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (accepted, _) = listener.accept().await.unwrap();
        let request = Request::parse(&format!(
            "GET /overlay/events?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1:{port}"
        ))
        .unwrap();
        let Route::Events(size, generation) = route(&request, port, &hub, &assets()) else {
            panic!("the current token was rejected");
        };
        // The address is revoked after its check but before the subscription.
        hub.set_token("ffffffffffffffffffffffffffffffff");
        timeout(
            Duration::from_secs(2),
            stream_events(
                accepted,
                hub.clone(),
                size,
                generation,
                false,
                CancellationToken::new(),
            ),
        )
        .await
        .expect("a revoked event stream stayed open");
        let mut response = String::new();
        client.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
        assert!(!response.split_once("\r\n\r\n").unwrap().1.contains("data:"));
        assert!(!hub.has_clients());
    }

    #[tokio::test]
    async fn closing_the_page_releases_its_client_slot() {
        let (server, hub) = server().await;
        let port = server.port();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(
                format!(
                    "GET /overlay/events?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut first = [0u8; 64];
        let _ = stream.read(&mut first).await.unwrap();
        assert!(hub.has_clients());
        drop(stream);
        timeout(Duration::from_secs(5), async {
            while hub.has_clients() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        drop(server);
    }

    #[tokio::test]
    async fn obs_health_distinguishes_preview_and_emits_named_heartbeat() {
        let (server, hub) = server().await;
        let port = server.port();
        let mut preview = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        preview.write_all(format!("GET /overlay/events?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: preview-browser\r\n\r\n").as_bytes()).await.unwrap();
        let mut buffer = [0; 4096];
        assert!(preview.read(&mut buffer).await.unwrap() > 0);
        assert!(hub.has_clients());
        assert_eq!(hub.obs_health(), (0, 0));
        let mut obs = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        obs.write_all(format!("GET /overlay/events?token=0123456789abcdef0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: Chrome/126 OBS/32.2.2\r\n\r\n").as_bytes()).await.unwrap();
        let mut lines = tokio::io::BufReader::new(obs).lines();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if lines
                    .next_line()
                    .await
                    .unwrap()
                    .unwrap()
                    .starts_with("data:")
                {
                    break;
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(hub.obs_health(), (1, 1));
        tokio::time::timeout(Duration::from_secs(17), async {
            loop {
                if lines.next_line().await.unwrap().unwrap() == "event: heartbeat" {
                    break;
                }
            }
        })
        .await
        .unwrap();
        drop(lines);
        tokio::time::timeout(Duration::from_secs(2), async {
            while hub.obs_health().0 > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(
            hub.has_clients(),
            "closing OBS must not close the browser preview"
        );
        assert_eq!(hub.obs_health(), (0, 1));
        drop(preview);
    }
}
