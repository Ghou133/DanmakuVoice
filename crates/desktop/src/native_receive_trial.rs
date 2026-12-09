//! A separately granted, borrowing, receive-only scope for the native trial.
//! This feature isn't enabled in the frozen login or simulated receive packages.
use super::{NativeBiliQrAttempt, NativeLoginTrial};
use danmakuvoice_engine::{
    bilibili::{BiliSession, RoomState},
    live::{LiveController, LiveSnapshot, PRIVATE_RECEIVE_TRIAL_MAX_EVENTS},
    live_history::{HistoryPage, LiveHistory},
    model::EventKind,
};
use std::{fmt, ops::AsyncFnOnce};

const PAGE_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeReceivePhase {
    Ready,
    Connecting,
    Connected,
    Reconnecting,
    RoomUnavailable,
    SignInExpired,
    LimitReached,
    Stopped,
    Failed,
}

pub struct NativeReceiveView {
    pub phase: NativeReceivePhase,
    pub page: Option<NativeReceivePage>,
}

/// Event-driven wake only. Engine snapshots stay private; the host always
/// resamples the sanitized view for its still-current authorization.
pub struct NativeReceiveWatch(tokio::sync::watch::Receiver<LiveSnapshot>);

impl NativeReceiveWatch {
    pub fn is_closed(&self) -> bool {
        self.0.has_changed().is_err()
    }

    pub async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

/// Plain text only: platform IDs and avatar/emote links never cross this
/// preview boundary. Display this data as text, never as rich text or a URL.
pub struct NativeReceivePage {
    pub messages: u64,
    pub rows: Vec<NativeReceiveRow>,
    /// The current lake surface row when the history pane is reading an older page.
    pub latest_while_paging: Option<NativeReceiveRow>,
}

pub struct NativeReceiveRow {
    pub sequence: u64,
    pub kind: EventKind,
    pub user_name: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeReceiveError {
    Unauthorized,
    AlreadyUsed,
    Transport,
}

impl fmt::Display for NativeReceiveError {
    fn fmt(&self, text: &mut fmt::Formatter<'_>) -> fmt::Result {
        text.write_str(match self {
            Self::Unauthorized => "仅当前已核验的试用房间可开始接收",
            Self::AlreadyUsed => "此接收授权已使用，请重新开始",
            Self::Transport => "接收试用未能完成此操作",
        })
    }
}

impl std::error::Error for NativeReceiveError {}

#[must_use = "stop this exact receive authorization and let its worker finish"]
pub struct NativeReceiveTrial<'a> {
    owner: &'a mut NativeLoginTrial,
    ticket: NativeBiliQrAttempt,
    transport: Option<LiveController>,
    archive: LiveHistory,
    sealed: Option<NativeSealedHistory>,
    phase: NativeReceivePhase,
}

impl NativeLoginTrial {
    /// After explicit receive consent, validate the current, verified QR
    /// attempt against this one trial's private profile. No network or engine
    /// worker starts here. The borrow pins the isolated profile and prevents
    /// a new login or closing it while the receive scope is alive.
    pub fn authorize_receive(
        &mut self,
        ticket: &NativeBiliQrAttempt,
    ) -> Result<NativeReceiveTrial<'_>, NativeReceiveError> {
        self.receive_application()
            .verified_native_receive_inputs(ticket)
            .map_err(|_| NativeReceiveError::Unauthorized)?;
        Ok(NativeReceiveTrial {
            owner: self,
            ticket: ticket.clone(),
            transport: None,
            archive: LiveHistory::default(),
            sealed: None,
            phase: NativeReceivePhase::Ready,
        })
    }
}

impl NativeReceiveTrial<'_> {
    /// Starts this exact, single-use consent. This is the only method that
    /// can contact the platform; only the user may choose to call it.
    pub async fn start(&mut self) -> Result<(), NativeReceiveError> {
        self.start_with(async |transport, room, session| {
            transport
                .start_private_receive_trial(room, session)
                .await
                .map_err(|_| NativeReceiveError::Transport)
        })
        .await
    }

    // The private test seam substitutes the network dispatch, not scope,
    // transport construction, memory ownership, or checked cleanup.
    async fn start_with(
        &mut self,
        run: impl AsyncFnOnce(&LiveController, u64, BiliSession) -> Result<(), NativeReceiveError>,
    ) -> Result<(), NativeReceiveError> {
        if self.phase != NativeReceivePhase::Ready {
            return Err(NativeReceiveError::AlreadyUsed);
        }
        let inputs = self
            .owner
            .receive_application()
            .verified_native_receive_inputs(&self.ticket)
            .map_err(|_| NativeReceiveError::Unauthorized)?;
        self.phase = NativeReceivePhase::Connecting;
        let Ok(transport) = LiveController::new_private_receive_trial() else {
            self.phase = NativeReceivePhase::Failed;
            return Err(NativeReceiveError::Transport);
        };
        // Publish the owner before the await: abandoning this future must
        // leave the same controller available to checked stop.
        let transport = self
            .transport
            .insert(transport.with_history(self.archive.clone()));
        let result = run(transport, inputs.room, inputs.session).await;
        if result.is_err() {
            self.phase = NativeReceivePhase::Failed;
            // Even failed starts can have installed a receive task.
            if transport.stop().await.is_ok() {
                self.transport.take();
            }
        }
        result
    }

    /// Bounded page of this scope only. Closing/revoking masks it before
    /// any async cleanup, and a subsequent consent receives a new archive.
    pub fn view(&self) -> NativeReceiveView {
        self.view_before(None)
    }

    /// Read an older page from this authorization's own archive. Sequence
    /// numbers are exclusive and do not move when newer messages arrive.
    pub fn view_before(&self, before: Option<u64>) -> NativeReceiveView {
        let phase = match (self.phase, self.transport.as_ref()) {
            (NativeReceivePhase::Connecting, Some(transport)) => {
                let updates = transport.subscribe();
                let current = updates.borrow();
                transport_phase(&current, &self.archive)
            }
            (phase, _) => phase,
        };
        let page = match phase {
            NativeReceivePhase::Connected
            | NativeReceivePhase::Reconnecting
            | NativeReceivePhase::LimitReached => read_page(&self.archive, before),
            _ => None,
        };
        NativeReceiveView { phase, page }
    }

    /// Subscribe before sampling the first view so no publication is lost
    /// between opening the watch and drawing the first frame.
    pub fn watch(&self) -> Option<NativeReceiveWatch> {
        self.transport
            .as_ref()
            .map(|transport| NativeReceiveWatch(transport.subscribe()))
    }

    /// Immediately retire display, then retain the handle until joined.
    /// A canceled stop waiter may call stop again to finish this work.
    pub async fn stop(&mut self) -> Result<(), NativeReceiveError> {
        let at_limit = self.transport.as_ref().is_some_and(|transport| {
            transport_phase(&transport.subscribe().borrow(), &self.archive)
                == NativeReceivePhase::LimitReached
        });
        self.phase = NativeReceivePhase::Stopped;
        if let Some(transport) = self.transport.as_ref() {
            transport
                .stop()
                .await
                .map_err(|_| NativeReceiveError::Transport)?;
            self.transport.take();
        }
        let archive = std::mem::take(&mut self.archive);
        self.sealed = at_limit.then_some(NativeSealedHistory(archive));
        Ok(())
    }
}

/// A joined transport cannot append to this archive. Only bounded sanitized
/// pages are exposed; no transport, session IDs or user IDs leave the facade.
pub struct NativeSealedHistory(LiveHistory);

impl NativeSealedHistory {
    pub fn page(&self, before: Option<u64>) -> Option<NativeReceivePage> {
        read_page(&self.0, before)
    }
}

impl NativeReceiveTrial<'_> {
    pub fn take_sealed_history(&mut self) -> Option<NativeSealedHistory> {
        self.sealed.take()
    }
}

fn read_page(archive: &LiveHistory, before: Option<u64>) -> Option<NativeReceivePage> {
    let id = archive.stats().session_id;
    let mut page = project_page(archive.page(&id, before, PAGE_LIMIT, None).ok()?);
    if before.is_some() {
        let mut head = project_page(archive.page(&id, None, 1, None).ok()?);
        page.messages = head.messages;
        page.latest_while_paging = head.rows.pop();
    }
    Some(page)
}

fn transport_phase(current: &LiveSnapshot, archive: &LiveHistory) -> NativeReceivePhase {
    match &current.room_state {
        // run_room announces Connecting for *every* attempt. The canonical ID
        // is latched after a connection, and a valid event may reach history
        // even when a short Connected transition was coalesced by the watch.
        // Neither signal crosses receive scopes: each starts a new controller.
        RoomState::Connecting { .. }
            if current.resolved_room_id.is_some() || !current.recent_events.is_empty() =>
        {
            NativeReceivePhase::Reconnecting
        }
        RoomState::Connecting { .. } => NativeReceivePhase::Connecting,
        RoomState::Connected { .. } => NativeReceivePhase::Connected,
        RoomState::Reconnecting { .. } => NativeReceivePhase::Reconnecting,
        RoomState::RoomNotFound { .. } => NativeReceivePhase::RoomUnavailable,
        RoomState::SessionExpired { .. } => NativeReceivePhase::SignInExpired,
        // A controller starts with Stopped before transport reports.
        RoomState::Stopped if current.room_id.is_none() => NativeReceivePhase::Connecting,
        RoomState::Stopped if archive.stats().messages >= PRIVATE_RECEIVE_TRIAL_MAX_EVENTS => {
            NativeReceivePhase::LimitReached
        }
        RoomState::Stopped => NativeReceivePhase::Stopped,
    }
}

fn project_page(page: HistoryPage) -> NativeReceivePage {
    let rows = page
        .items
        .into_iter()
        .map(|row| {
            let event = row.event;
            let text = match event.kind {
                EventKind::Danmaku | EventKind::SuperChat => display_text(&event.message, 500),
                EventKind::Gift => format!(
                    "{} ×{}",
                    display_text(&event.gift_name, 120),
                    event.quantity
                ),
                EventKind::Guard => display_text(&event.guard_name, 120),
                EventKind::Entry => String::new(),
            };
            NativeReceiveRow {
                sequence: row.sequence,
                kind: event.kind,
                user_name: display_text(&event.user_name, 100),
                text,
            }
        })
        .collect();
    NativeReceivePage {
        latest_while_paging: None,
        messages: page.stats.messages,
        rows,
    }
}

fn display_text(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect()
}

#[cfg(test)]
#[path = "native_receive_trial_tests.rs"]
mod tests;

#[cfg(test)]
mod watch_tests {
    use super::*;

    #[tokio::test]
    async fn wake_does_not_expose_snapshots_and_reports_sender_closed() {
        let (sender, receiver) = tokio::sync::watch::channel(LiveSnapshot::default());
        let mut watch = NativeReceiveWatch(receiver);
        sender.send_modify(|current| current.running = true);
        assert!(watch.changed().await);
        drop(sender);
        assert!(!watch.changed().await);
    }
}
