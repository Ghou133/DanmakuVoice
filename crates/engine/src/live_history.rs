//! Complete, runtime-only received history, separate from the compact UI snapshot.
//! A desktop reception session shares this archive across audio-mode restarts.
//! Text never enters configuration exports or the durable broadcast summary.
use crate::{
    model::{EventKind, LiveEvent},
    received_emotes::ReceivedEmoteCatalog,
};
use serde::Serialize;
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct LiveHistory(Arc<Mutex<History>>);

struct History {
    session_id: String,
    room_id: Option<u64>,
    started_at_ms: u64,
    events: Vec<LiveEvent>,
    viewers: HashMap<String, ViewerMessages>,
    emote_catalog: Option<Arc<ReceivedEmoteCatalog>>,
    canonical_room_id: Option<u64>,
    metadata_revision: u64,
}

impl Default for History {
    fn default() -> Self {
        Self {
            session_id: Uuid::new_v4().to_string(),
            room_id: None,
            started_at_ms: 0,
            events: Vec::new(),
            viewers: HashMap::new(),
            emote_catalog: None,
            canonical_room_id: None,
            metadata_revision: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct HistoryStats {
    pub session_id: String,
    pub room_id: Option<u64>,
    pub started_at_ms: u64,
    pub messages: u64,
    pub unique_viewers: u64,
    pub metadata_revision: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryItem {
    pub sequence: u64,
    pub event: LiveEvent,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryPage {
    #[serde(flatten)]
    pub stats: HistoryStats,
    pub items: Vec<HistoryItem>,
    pub before: Option<u64>,
    pub has_more: bool,
    pub viewer_messages: Option<u64>,
}

fn viewer_key(event: &LiveEvent) -> Option<String> {
    if let Some(uid) = event.user_id.filter(|uid| *uid > 0) {
        Some(format!("uid:{uid}"))
    } else {
        let name = event.user_name.trim();
        (!name.is_empty()).then(|| format!("name:{name}"))
    }
}

// A viewer who spoke only once needs no secondary heap allocation.
enum Positions {
    One(usize),
    Many(Vec<usize>),
}

impl Positions {
    fn slice(&self) -> &[usize] {
        match self {
            Self::One(first) => std::slice::from_ref(first),
            Self::Many(positions) => positions,
        }
    }

    fn push(&mut self, position: usize) {
        match self {
            Self::One(first) => *self = Self::Many(vec![*first, position]),
            Self::Many(positions) => positions.push(position),
        }
    }
}

struct ViewerMessages {
    positions: Positions,
    last_observed_ms: u64,
}

fn index_viewer(viewers: &mut HashMap<String, ViewerMessages>, position: usize, event: &LiveEvent) {
    if !matches!(event.kind, EventKind::Danmaku | EventKind::SuperChat) {
        return;
    }
    let Some(key) = viewer_key(event) else { return };
    match viewers.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(ViewerMessages {
                positions: Positions::One(position),
                last_observed_ms: event.observed_at_ms,
            });
        }
        Entry::Occupied(mut slot) => {
            let viewer = slot.get_mut();
            viewer.positions.push(position);
            // Wall-clock timestamps need not be ordered by arrival.
            viewer.last_observed_ms = viewer.last_observed_ms.max(event.observed_at_ms);
        }
    }
}

impl History {
    fn stats(&self) -> HistoryStats {
        HistoryStats {
            session_id: self.session_id.clone(),
            room_id: self.room_id,
            started_at_ms: self.started_at_ms,
            messages: self.events.len() as u64,
            unique_viewers: self.viewers.len() as u64,
            metadata_revision: self.metadata_revision,
        }
    }
}

impl LiveHistory {
    pub fn begin_room(&self, room_id: u64) {
        let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if history.room_id != Some(room_id) {
            *history = History {
                room_id: Some(room_id),
                started_at_ms: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                ..History::default()
            };
        }
    }

    /// Rotate on an observed new broadcast while retaining any packets already
    /// received after its real start. Audio reconnects do not call this method.
    pub fn begin_broadcast(&self, since_ms: u64) {
        let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        history.session_id = Uuid::new_v4().to_string();
        history.started_at_ms = history.started_at_ms.max(since_ms);
        history
            .events
            .retain(|event| event.observed_at_ms >= since_ms);
        // Rotation renumbers retained events. Do not reuse stale cursor positions.
        let mut viewers = HashMap::new();
        for (position, event) in history.events.iter().enumerate() {
            index_viewer(&mut viewers, position, event);
        }
        history.viewers = viewers;
    }

    pub(crate) fn set_emote_catalog(
        &self,
        catalog: Arc<ReceivedEmoteCatalog>,
        canonical_room_id: Option<u64>,
    ) {
        let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if history.emote_catalog.as_deref() != Some(catalog.as_ref())
            || history.canonical_room_id != canonical_room_id
        {
            history.emote_catalog = Some(catalog);
            history.canonical_room_id = canonical_room_id;
            history.metadata_revision = history.metadata_revision.wrapping_add(1);
        }
    }

    pub(crate) fn push(&self, event: LiveEvent) {
        let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let position = history.events.len();
        index_viewer(&mut history.viewers, position, &event);
        history.events.push(event);
    }

    pub fn stats(&self) -> HistoryStats {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stats()
    }

    pub fn unique_viewers_since(&self, since_ms: u64) -> u64 {
        let history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        history
            .viewers
            .values()
            .filter(|viewer| viewer.last_observed_ms >= since_ms)
            .count() as u64
    }

    /// Stable sequence cursors are unaffected by messages arriving at the top.
    /// A stale session is rejected instead of returning another room's history.
    pub fn page(
        &self,
        session_id: &str,
        before: Option<u64>,
        limit: usize,
        viewer: Option<&str>,
    ) -> Result<HistoryPage, &'static str> {
        let history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if session_id != history.session_id {
            return Err("直播间历史已切换，请重新打开水下历史");
        }
        let end = before
            .and_then(|value| usize::try_from(value.saturating_sub(1)).ok())
            .unwrap_or(history.events.len())
            .min(history.events.len());
        let limit = limit.clamp(1, 100);
        let item = |position: usize| HistoryItem {
            sequence: position as u64 + 1,
            event: history.events[position].clone(),
        };
        let (mut items, has_more, viewer_messages): (Vec<_>, _, _) = match viewer {
            Some(key) => {
                let all = history
                    .viewers
                    .get(key)
                    .map_or(&[][..], |v| v.positions.slice());
                let count = all.partition_point(|&position| position < end);
                let slice = &all[count.saturating_sub(limit)..count];
                (
                    slice.iter().rev().copied().map(item).collect(),
                    count > limit,
                    Some(all.len() as u64),
                )
            }
            None => (
                (end.saturating_sub(limit)..end).rev().map(item).collect(),
                end > limit,
                None,
            ),
        };
        let stats = history.stats();
        let catalog = history.emote_catalog.clone();
        let canonical_room_id = history.canonical_room_id;
        drop(history);
        // Enrichment can parse/copy metadata for an entire page. It uses the same
        // revision captured above but does not block event ingestion or other readers.
        if let Some(catalog) = catalog {
            for item in &mut items {
                if let Some(canonical) = canonical_room_id {
                    catalog.enrich_in_connected_room(
                        &mut item.event,
                        stats.room_id.unwrap_or(canonical),
                        canonical,
                    );
                } else {
                    catalog.enrich(&mut item.event);
                }
            }
        }
        Ok(HistoryPage {
            stats,
            before: items.last().map(|item| item.sequence),
            items,
            has_more,
            viewer_messages,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(index: u64) -> LiveEvent {
        let mut event = LiveEvent::danmaku(
            7,
            Some(index % 17 + 1),
            &format!("viewer-{}", index % 17),
            &format!("message {index}"),
        );
        event.platform_event_id = Some(format!("event-{index}"));
        event.observed_at_ms = index;
        event
    }

    #[test]
    fn archive_pages_every_event_past_snapshot_limit_without_duplicates_or_gaps() {
        let history = LiveHistory::default();
        history.begin_room(7);
        for index in 0..405 {
            history.push(event(index));
        }
        let stats = history.stats();
        assert_eq!(stats.messages, 405);
        assert_eq!(stats.unique_viewers, 17);
        let first = history.page(&stats.session_id, None, 100, None).unwrap();
        assert_eq!(first.items[0].sequence, 405);
        history.push(event(405));
        let mut cursor = first.before;
        let mut sequences: Vec<u64> = first.items.iter().map(|item| item.sequence).collect();
        while let Some(before) = cursor {
            let page = history
                .page(&stats.session_id, Some(before), 100, None)
                .unwrap();
            sequences.extend(page.items.iter().map(|item| item.sequence));
            cursor = page.has_more.then_some(page.before).flatten();
        }
        assert_eq!(sequences, (1..=405).rev().collect::<Vec<_>>());
        let viewer = history
            .page(&stats.session_id, None, 3, Some("uid:1"))
            .unwrap();
        assert_eq!(viewer.items.len(), 3);
        assert_eq!(viewer.viewer_messages, Some(24));
    }

    #[test]
    fn indexed_pages_and_cutoffs_match_an_independent_linear_oracle_after_rotation() {
        use std::collections::HashSet;
        let history = LiveHistory::default();
        history.begin_room(7);
        let mut all = Vec::new();
        let mut keys = Vec::new();
        for i in 0..311u64 {
            let (uid, name, key) = match i % 5 {
                0 => (Some(3), "same", Some("uid:3")),
                1 => (Some(5), "same", Some("uid:5")),
                2 => (Some(0), " same ", Some("name:same")),
                3 => (None, "另一个", Some("name:另一个")),
                _ => (None, "  ", None),
            };
            let mut e = LiveEvent::danmaku(7, uid, name, &format!("fixture-{i}"));
            e.observed_at_ms = i.wrapping_mul(47) % 211;
            e.kind = [
                EventKind::Danmaku,
                EventKind::SuperChat,
                EventKind::Entry,
                EventKind::Gift,
                EventKind::Guard,
                EventKind::Danmaku,
            ][(i % 6) as usize];
            keys.push(
                if matches!(e.kind, EventKind::Danmaku | EventKind::SuperChat) {
                    key
                } else {
                    None
                },
            );
            history.push(e.clone());
            all.push(e);
        }
        for since in [0, 155, 400] {
            let previous = history.stats().session_id;
            history.begin_broadcast(since);
            let kept: Vec<_> = all
                .iter()
                .zip(&keys)
                .filter(|(e, _)| e.observed_at_ms >= since)
                .collect();
            let id = history.stats().session_id;
            assert!(history.page(&previous, None, 1, None).is_err());
            for cutoff in [0, 25, 155, 173, 211, u64::MAX] {
                let expected: HashSet<_> = kept
                    .iter()
                    .filter(|(e, _)| e.observed_at_ms >= cutoff)
                    .filter_map(|(_, key)| **key)
                    .collect();
                assert_eq!(history.unique_viewers_since(cutoff), expected.len() as u64);
            }
            for viewer in [
                None,
                Some("uid:3"),
                Some("uid:5"),
                Some("name:same"),
                Some("name:另一个"),
                Some("uid:0"),
                Some("name:absent"),
            ] {
                let matches: Vec<_> = kept
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, (_, key))| viewer.is_none() || **key == viewer)
                    .collect();
                for before in [None, Some(0), Some(1), Some(3), Some(109), Some(u64::MAX)] {
                    let available: Vec<_> = matches
                        .iter()
                        .filter(|(i, _)| before.is_none_or(|end| (*i as u64 + 1) < end))
                        .collect();
                    for limit in [0usize, 1, 4, 101] {
                        let page = history.page(&id, before, limit, viewer).unwrap();
                        let n = limit.clamp(1, 100);
                        let expected: Vec<_> = available
                            .iter()
                            .take(n)
                            .map(|(i, (e, _))| (*i as u64 + 1, *e))
                            .collect();
                        let actual: Vec<_> =
                            page.items.iter().map(|v| (v.sequence, &v.event)).collect();
                        assert_eq!(actual, expected);
                        assert_eq!(page.has_more, available.len() > n);
                        assert_eq!(page.before, expected.last().map(|(n, _)| *n));
                        assert_eq!(page.viewer_messages, viewer.map(|_| matches.len() as u64));
                    }
                }
            }
        }
    }

    #[test]
    fn audio_restarts_share_history_but_room_changes_reject_old_cursors() {
        let history = LiveHistory::default();
        history.begin_room(7);
        history.push(event(1));
        let original = history.stats();
        let restarted = history.clone();
        restarted.begin_room(7);
        restarted.push(event(2));
        assert_eq!(restarted.stats().messages, 2);
        assert_eq!(restarted.stats().session_id, original.session_id);
        restarted.begin_broadcast(2);
        assert_eq!(history.stats().messages, 1);
        assert_eq!(history.stats().unique_viewers, 1);
        assert_eq!(history.unique_viewers_since(3), 0);
        assert!(history.page(&original.session_id, None, 100, None).is_err());
        restarted.begin_room(8);
        assert_eq!(history.stats().messages, 0);
        assert!(history.page(&original.session_id, None, 100, None).is_err());
    }
}
