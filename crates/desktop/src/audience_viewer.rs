//! The public rank and the event archive are independent sources. A rank
//! selection carries no display text and never reserves an archive sequence.
use super::native_room::{NativeRoomFrame, NativeRoomSession};
use super::{Controller, DataStore, LiveEvent};
use crate::{AudienceSnapshot, HistoryPage, HistoryStats, OfflinePreview};
use uuid::Uuid;

const STALE: &str = "接收会话或观众榜已变化，请重新打开观众卡";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewerOrigin {
    History(u64),
    Audience(AudienceTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AudienceTarget {
    session: NativeRoomSession,
    account: u64,
    history: Uuid,
    room: u64,
    revision: Uuid,
    uid: u64,
}

impl AudienceTarget {
    pub fn select(frame: &NativeRoomFrame, data: &AudienceSnapshot, uid: u64) -> Option<Self> {
        if !frame.running {
            return None;
        }
        Self::from_snapshot(frame.session, frame.account_uid, &frame.history, data, uid)
    }

    fn from_snapshot(
        session: NativeRoomSession,
        account: u64,
        history: &HistoryStats,
        data: &AudienceSnapshot,
        uid: u64,
    ) -> Option<Self> {
        if account == 0 || uid == account {
            return None;
        }
        data.public_viewer(uid)?;
        Some(Self {
            session,
            account,
            history: Uuid::parse_str(&history.session_id).ok()?,
            room: history.room_id.filter(|room| *room > 0)?,
            revision: data.rank_revision,
            uid,
        })
    }

    pub fn uid(self) -> u64 {
        self.uid
    }

    pub fn same_reception(self, frame: &NativeRoomFrame) -> bool {
        frame.running
            && frame.session == self.session
            && frame.account_uid == self.account
            && frame.history.room_id == Some(self.room)
            && Uuid::parse_str(&frame.history.session_id).ok() == Some(self.history)
    }

    pub fn is_current(&self, frame: &NativeRoomFrame, data: &AudienceSnapshot) -> bool {
        Self::select(frame, data, self.uid) == Some(*self)
    }

    fn current_name<'a>(
        self,
        archive: &HistoryStats,
        data: &'a AudienceSnapshot,
    ) -> Option<&'a str> {
        if archive.room_id != Some(self.room)
            || Uuid::parse_str(&archive.session_id).ok() != Some(self.history)
            || data.rank_revision != self.revision
        {
            return None;
        }
        Some(&data.public_viewer(self.uid)?.user_name)
    }

    /// Recheck the controller's own live source at each use. Neither a UI
    /// snapshot nor a currently matching archive by itself proves membership.
    pub(super) fn resolve(
        self,
        state: &Controller,
        profile: Uuid,
        history: &str,
    ) -> Result<String, String> {
        if !state.saved_account_qr
            || state.shutdown.is_cancelled()
            || state.stopping
            || state.connecting
            || !self.session.matches(profile, state.live_generation)
            || state.bili_user_id != Some(self.account)
        {
            return Err(STALE.into());
        }
        let live = state.live.as_ref().ok_or(STALE)?;
        let frame = live.snapshot();
        let archive = state.live_history.stats();
        if !frame.running || frame.room_id != Some(self.room) || archive.session_id != history {
            return Err(STALE.into());
        }
        self.current_name(&archive, &live.audience_snapshot())
            .map(str::to_owned)
            .ok_or_else(|| STALE.into())
    }
}

impl OfflinePreview {
    pub fn audience_viewer_page(
        &self,
        history: &str,
        target: AudienceTarget,
    ) -> Result<(String, HistoryPage), String> {
        {
            let state = self.app.lock()?;
            target.resolve(&state, self.instance_id, history)?;
        }
        // History enrichment can run without holding the controller lock.
        // Confirm the connection and ranking again before returning the page.
        let key = format!("uid:{}", target.uid);
        let page = self.history_page(history, None, 3, Some(&key))?;
        let state = self.app.lock()?;
        let name = target.resolve(&state, self.instance_id, history)?;
        Ok((name, page))
    }
}

#[derive(Clone, Copy)]
pub(super) struct ViewerRef<'a> {
    pub uid: Option<u64>,
    pub name: &'a str,
    pub event: Option<&'a LiveEvent>,
}

impl<'a> From<&'a LiveEvent> for ViewerRef<'a> {
    fn from(event: &'a LiveEvent) -> Self {
        Self {
            uid: event.user_id,
            name: &event.user_name,
            event: Some(event),
        }
    }
}

impl ViewerOrigin {
    /// Preserve the archive lock around history edits. Ranked edits use the
    /// current source under the same controller lock as the store transaction.
    pub(super) fn with_viewer<T>(
        self,
        state: &mut Controller,
        profile: Uuid,
        history: &str,
        apply: impl FnOnce(&mut DataStore, ViewerRef<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        match self {
            Self::History(sequence) => state
                .live_history
                .with_event(history, sequence, |event| {
                    apply(&mut state.store, event.into())
                })
                .map_err(str::to_owned)?,
            Self::Audience(target) => {
                let name = target.resolve(state, profile, history)?;
                apply(
                    &mut state.store,
                    ViewerRef {
                        uid: Some(target.uid),
                        name: &name,
                        event: None,
                    },
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AudienceUser;
    use danmakuvoice_engine::live_history::LiveHistory;

    fn ranking() -> AudienceSnapshot {
        let row = |uid, mystery| AudienceUser {
            user_id: Some(uid),
            user_name: "同名".into(),
            avatar_url: None,
            rank: None,
            score: None,
            guard_level: None,
            medal_name: None,
            medal_level: None,
            mystery,
        };
        AudienceSnapshot {
            active: true,
            live_status: Some(1),
            users: vec![
                row(11, false),
                row(22, false),
                row(33, true),
                row(44, false),
            ],
            rank_revision: Uuid::new_v4(),
            ..Default::default()
        }
    }

    #[test]
    fn public_viewer_does_not_need_a_message_and_cannot_cross_connections_or_lists() {
        let history = LiveHistory::default();
        history.begin_room(123);
        let stats = history.stats();
        let mut data = ranking();
        let session = NativeRoomSession::fixture(1);
        let pick = |uid| AudienceTarget::from_snapshot(session, 11, &stats, &data, uid);
        for uid in [0, 11, 33, 55] {
            assert!(pick(uid).is_none());
        }
        let viewer = pick(22).unwrap();
        assert_ne!(Some(viewer), pick(44));
        assert_eq!(viewer.current_name(&stats, &data), Some("同名"));
        assert_ne!(
            Some(viewer),
            AudienceTarget::from_snapshot(NativeRoomSession::fixture(2), 11, &stats, &data, 22)
        );
        let page = history
            .page(&stats.session_id, None, 3, Some("uid:22"))
            .unwrap();
        assert_eq!(page.viewer_messages, Some(0));
        assert!(page.items.is_empty());
        assert!(history.with_event(&stats.session_id, 22, |_| ()).is_err());

        data.users[1].mystery = true;
        assert!(viewer.current_name(&stats, &data).is_none());
        data.users[1].mystery = false;
        data.rank_revision = Uuid::new_v4();
        assert!(viewer.current_name(&stats, &data).is_none());
        let fresh = AudienceTarget::from_snapshot(session, 11, &stats, &data, 22).unwrap();
        history.begin_broadcast(1);
        assert!(fresh.current_name(&history.stats(), &data).is_none());
        history.begin_room(124);
        assert!(fresh.current_name(&history.stats(), &data).is_none());
    }
}
