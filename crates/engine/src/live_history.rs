//! Complete, runtime-only received history, separate from the compact UI snapshot.
//! A desktop reception session shares this archive across audio-mode restarts.
//! Text never enters configuration exports or the durable broadcast summary.
mod archive;
use crate::{
    model::{EventKind, LiveEvent},
    received_emotes::ReceivedEmoteCatalog,
};
use archive::{Archive, Record};
use serde::Serialize;
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const STALE_SESSION: &str = "直播间历史已切换，请重新打开水下历史";

#[derive(Clone, Default)]
pub struct LiveHistory(Arc<Mutex<History>>);

struct History {
    session_id: String,
    room_id: Option<u64>,
    started_at_ms: u64,
    events: Archive,
    // Arrival order is independent of wall-clock timestamps. Track exact
    // extrema to detect whole-archive rotations without scanning the events.
    event_times: Option<(u64, u64)>,
    viewers: ViewerIndex,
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
            events: Archive::default(),
            event_times: None,
            viewers: ViewerIndex::default(),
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

impl ViewerMessages {
    fn new(position: usize, observed_at_ms: u64) -> Self {
        Self {
            positions: Positions::One(position),
            last_observed_ms: observed_at_ms,
        }
    }

    fn record(&mut self, position: usize, observed_at_ms: u64) {
        self.positions.push(position);
        // Wall-clock timestamps need not be ordered by arrival.
        self.last_observed_ms = self.last_observed_ms.max(observed_at_ms);
    }
}

// Keep event ingestion in the native key domain. Only viewer-page requests
// cross the public string-key boundary; repeat senders never allocate a key.
#[derive(Default)]
struct ViewerIndex {
    ids: HashMap<u64, ViewerMessages>,
    names: HashMap<Box<str>, ViewerMessages>,
}

impl ViewerIndex {
    fn record(&mut self, position: usize, event: &Record) {
        if !matches!(event.kind, EventKind::Danmaku | EventKind::SuperChat) {
            return;
        }
        let observed = event.observed_at_ms;
        if let Some(uid) = event.user_id.filter(|id| *id != 0) {
            match self.ids.entry(uid) {
                Entry::Vacant(slot) => {
                    slot.insert(ViewerMessages::new(position, observed));
                }
                Entry::Occupied(mut slot) => slot.get_mut().record(position, observed),
            }
        } else {
            let name = event.user_name.trim();
            if !name.is_empty() {
                if let Some(viewer) = self.names.get_mut(name) {
                    viewer.record(position, observed);
                } else {
                    self.names
                        .insert(name.into(), ViewerMessages::new(position, observed));
                }
            }
        }
    }

    fn get(&self, key: &str) -> Option<&ViewerMessages> {
        if let Some(id) = key.strip_prefix("uid:") {
            // The old string-key map accepted only the canonical decimal form
            // produced by format!, not aliases like uid:0005 or uid:+5.
            if !matches!(id.as_bytes().first(), Some(b'1'..=b'9')) {
                return None;
            }
            self.ids.get(&id.parse::<u64>().ok()?)
        } else {
            self.names.get(key.strip_prefix("name:")?)
        }
    }

    fn len(&self) -> usize {
        self.ids.len() + self.names.len()
    }

    fn values(&self) -> impl Iterator<Item = &ViewerMessages> {
        self.ids.values().chain(self.names.values())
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
        let retired = {
            let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
            if history.room_id == Some(room_id) {
                return;
            }
            std::mem::replace(
                &mut *history,
                History {
                    room_id: Some(room_id),
                    started_at_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                    ..History::default()
                },
            )
        };
        // The new room is visible atomically. Free the old events, index and
        // metadata on this same thread without excluding new-room readers/writers.
        drop(retired);
    }

    /// Rotate on an observed new broadcast while retaining any packets already
    /// received after its real start. Audio reconnects do not call this method.
    pub fn begin_broadcast(&self, since_ms: u64) {
        let retired = {
            let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
            history.session_id = Uuid::new_v4().to_string();
            history.started_at_ms = history.started_at_ms.max(since_ms);
            let Some((earliest, latest)) = history.event_times else {
                return;
            };
            if earliest >= since_ms {
                // All rows keep their sequence and viewer positions. Only
                // their session changes, so former cursors remain invalid.
                return;
            }
            if latest < since_ms {
                history.event_times = None;
                (
                    Some(std::mem::take(&mut history.events)),
                    std::mem::take(&mut history.viewers),
                )
            } else {
                history.events.retain_since(since_ms);
                // Partial rotation renumbers rows in their original receive
                // order. Recompute the earliest stamp; the latest one survived.
                let mut earliest = latest;
                let mut viewers = ViewerIndex::default();
                for (position, event) in history.events.iter().enumerate() {
                    earliest = earliest.min(event.observed_at_ms);
                    viewers.record(position, event);
                }
                history.event_times = Some((earliest, latest));
                (None, std::mem::replace(&mut history.viewers, viewers))
            }
        };
        // Disposal does not block publication or ingestion into the new
        // archive, and never needs a worker or a deferred-drop queue.
        drop(retired);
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
        let event = Record::from(event);
        let mut history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let position = history.events.len();
        history.viewers.record(position, &event);
        let ts = event.observed_at_ms;
        history.event_times = Some(
            history
                .event_times
                .map_or((ts, ts), |(first, last)| (first.min(ts), last.max(ts))),
        );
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

    /// Confirm a shaped page from `selected` still belongs to this owner and
    /// current session. Call while holding the owner's lock if it can replace
    /// `self` (e.g. when the user switches accounts).
    pub fn confirm_current_session(
        &self,
        selected: &Self,
        session_id: &str,
    ) -> Result<(), &'static str> {
        if !Arc::ptr_eq(&self.0, &selected.0) {
            return Err(STALE_SESSION);
        }
        let current = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if current.session_id != session_id {
            return Err(STALE_SESSION);
        }
        Ok(())
    }

    /// Keep the selected event in the same session until a viewer operation
    /// finishes. The closure must not re-enter this archive.
    pub fn with_event<T>(
        &self,
        session: &str,
        sequence: u64,
        f: impl FnOnce(&LiveEvent) -> T,
    ) -> Result<T, &'static str> {
        let history = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if session != history.session_id {
            return Err(STALE_SESSION);
        }
        let event = sequence
            .checked_sub(1)
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|index| history.events.get(index))
            .ok_or("找不到所选历史消息")?;
        Ok(f(&LiveEvent::from(event)))
    }

    #[cfg(feature = "qa-fixtures")]
    pub fn seed_viewer_room(&self, room: u64, uid: u64, name: &str) {
        self.begin_room(room);
        for text in ["匿名样例", "绑定样例"] {
            self.push(LiveEvent::danmaku(room, Some(uid), name, text));
        }
    }

    #[cfg(feature = "qa-fixtures")]
    pub fn viewer_binding_fixture() -> Self {
        let h = Self::default();
        h.begin_room(77);
        for (uid, text) in [
            (None, "匿名样例"),
            (Some(u64::MAX), "绑定样例"),
            (Some(1), "同名样例"),
        ] {
            h.push(LiveEvent::danmaku(77, uid, "同名", text));
        }
        h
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
            return Err(STALE_SESSION);
        }
        let end = before
            .and_then(|value| usize::try_from(value.saturating_sub(1)).ok())
            .unwrap_or(history.events.len())
            .min(history.events.len());
        let limit = limit.clamp(1, 100);
        let item = |position: usize| HistoryItem {
            sequence: position as u64 + 1,
            event: LiveEvent::from(
                history
                    .events
                    .get(position)
                    .expect("indexed archive position"),
            ),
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

    // Only the isolated test process talks to the sampler. No system-wide
    // counters, device, network, real profile, or working-set trim.
    #[cfg(feature = "qa-fixtures")]
    #[test]
    #[ignore = "handshakes with scripts/native-window/measure-archive.ps1"]
    fn measure_live_archive() {
        use std::io::Write;
        let history = LiveHistory::default();
        history.begin_room(7);
        let checkpoint = |phase: &str, count: usize, elapsed: std::time::Duration| {
            let row = {
                let lock = history.0.lock().unwrap();
                assert_eq!(lock.events.len(), count);
                serde_json::json!({
                    "phase": phase, "messages":count, "viewers":lock.viewers.len(),
                    "capacity":lock.events.capacity(), "slot":size_of::<Record>(),
                    "elapsedUs":elapsed.as_micros()
                })
            };
            println!("\nDV_ARCHIVE {row}");
            std::io::stdout().flush().unwrap();
            if std::env::var_os("DV_ARCHIVE_SAMPLER").is_some() {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).unwrap();
                assert_eq!(line.trim(), phase);
            }
        };
        checkpoint("empty", 0, Default::default());
        for (phase, start, end) in [("first", 0, 10_000), ("full", 10_000, 100_000)] {
            let t = std::time::Instant::now();
            for n in start..end {
                let original = event(n as u64);
                history.push(original.clone());
                std::hint::black_box(original);
            }
            checkpoint(phase, end, t.elapsed());
        }
        let t = std::time::Instant::now();
        let id = history.stats().session_id;
        let mut cursor = None;
        let mut total = 0;
        loop {
            let page = history.page(&id, cursor, 100, None).unwrap();
            for item in &page.items {
                total += 1;
                assert_eq!(item.sequence, 100_001 - total);
                assert_eq!(item.event, event(100_000 - total));
            }
            if !page.has_more {
                break;
            }
            cursor = page.before;
        }
        assert_eq!(total, 100_000);
        checkpoint("paged", 100_000, t.elapsed());
        let t = std::time::Instant::now();
        history.begin_broadcast(99_992);
        assert!(history.page(&id, None, 100, None).is_err());
        let id = history.stats().session_id;
        let page = history.page(&id, None, 100, None).unwrap();
        for (i, item) in page.items.iter().enumerate() {
            assert_eq!(item.sequence, 8 - i as u64);
            assert_eq!(item.event, event(99_999 - i as u64));
        }
        drop(page);
        checkpoint("rotated", 8, t.elapsed());
        let t = std::time::Instant::now();
        history.begin_room(8);
        assert!(history.page(&id, None, 100, None).is_err());
        checkpoint("switched", 0, t.elapsed());
    }

    #[test]
    fn mixed_pages_roundtrip_all_fields_and_pack_without_changing_receive_order() {
        use crate::model::LiveEmote;
        let history = LiveHistory::default();
        history.begin_room(7);
        let mut expected = Vec::new();
        for i in 0..archive::PAGE * 8 + 31 {
            let mut e = event(i as u64);
            e.user_id = [Some(29), None, Some(0)][i % 3];
            e.user_name = "  同名🌕  ".into();
            e.avatar_url = (i % 2 == 0).then(|| format!("https://example.invalid/{i}.png"));
            e.kind = [
                EventKind::Danmaku,
                EventKind::Gift,
                EventKind::SuperChat,
                EventKind::Guard,
                EventKind::Entry,
            ][i % 5];
            e.message = format!("湖面{i}[微笑]");
            e.emotes.push(LiveEmote {
                text: "[微笑]".into(),
                url: format!("https://example.invalid/emote-{i}"),
                large: i % 3 == 0,
            });
            e.is_bilibili_emoticon = i % 3 == 0;
            e.gift_name = "一个礼物".into();
            e.quantity = (i + 1) as u32;
            e.price_yuan = 9.9 + i as f64 * 0.1;
            e.coin_type = [None, Some(String::new()), Some("silver".into())][i % 3].clone();
            e.guard_name = "舰长".into();
            e.observed_at_ms = if i % 509 == 0 {
                3
            } else if i % 3 != 1 && i / archive::PAGE != 4 {
                2
            } else {
                1
            };
            history.push(e.clone());
            expected.push(e);
        }
        for since in [0, 2, 3, 4] {
            history.begin_broadcast(since);
            expected.retain(|e| e.observed_at_ms >= since);
            let stats = history.stats();
            assert_eq!(stats.messages as usize, expected.len());
            let capacity = history.0.lock().unwrap().events.capacity();
            assert_eq!(
                capacity,
                expected.len().div_ceil(archive::PAGE) * archive::PAGE
            );
            for (i, expected) in expected.iter().enumerate() {
                history
                    .with_event(&stats.session_id, i as u64 + 1, |event| {
                        assert_eq!(event, expected)
                    })
                    .unwrap();
            }
            assert!(
                history
                    .page(&stats.session_id, None, 37, Some("name:同名"))
                    .unwrap()
                    .items
                    .is_empty()
            );
            for key in [None, Some("uid:29"), Some("name:同名🌕")] {
                let correct: Vec<_> = expected
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, e)| {
                        key.is_none_or(|k| {
                            matches!(e.kind, EventKind::Danmaku | EventKind::SuperChat)
                                && (e.user_id == Some(29)) == (k == "uid:29")
                        })
                    })
                    .collect();
                let mut count = 0;
                let mut cursor = None;
                loop {
                    let page = history.page(&stats.session_id, cursor, 37, key).unwrap();
                    for item in page.items {
                        let (pos, e) = correct[count];
                        assert_eq!(item.sequence, pos as u64 + 1);
                        assert_eq!(&item.event, e);
                        count += 1;
                    }
                    if !page.has_more {
                        break;
                    }
                    cursor = page.before;
                }
                assert_eq!(count, correct.len());
            }
        }
        assert!(size_of::<Record>() < size_of::<LiveEvent>());
    }

    #[test]
    fn confirming_a_page_requires_both_identity_and_current_session() {
        let owner = LiveHistory::default();
        owner.begin_room(7);
        owner.push(event(1));
        let selected = owner.clone();
        let id = owner.stats().session_id;
        assert_eq!(owner.confirm_current_session(&selected, &id), Ok(()));

        // Simulate exact equality of the cursor's wire value in a distinct
        // archive. A session check by itself must not authorize this handoff.
        let detached = LiveHistory::default();
        detached.begin_room(7);
        detached.0.lock().unwrap().session_id.clone_from(&id);
        detached.push(event(999));
        assert_eq!(
            detached.page(&id, None, 1, None).unwrap().items[0].event,
            event(999)
        );
        assert_eq!(
            owner.confirm_current_session(&detached, &id),
            Err(STALE_SESSION)
        );

        // Reusing the same handle and the same room number cannot revive the
        // cursor after a room changes away and back or a broadcast rotates.
        owner.begin_room(8);
        owner.begin_room(7);
        assert_eq!(
            owner.confirm_current_session(&selected, &id),
            Err(STALE_SESSION)
        );
        let later = owner.stats().session_id;
        assert_eq!(owner.confirm_current_session(&selected, &later), Ok(()));
        owner.begin_broadcast(u64::MAX);
        assert_eq!(
            owner.confirm_current_session(&selected, &later),
            Err(STALE_SESSION)
        );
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
    fn viewer_keys_keep_exact_wire_identity_and_names_do_not_alias_ids() {
        let history = LiveHistory::default();
        history.begin_room(7);
        for (id, name) in [
            (Some(u64::MAX), "renamed"),
            (None, "  uid:18446744073709551615  "),
            (Some(0), "uid:18446744073709551615"),
            (Some(u64::MAX), "other"),
            (Some(42), "名"),
            (None, " 名 "),
            (None, "名"),
        ] {
            history.push(LiveEvent::danmaku(7, id, name, "fixture"));
        }
        let stats = history.stats();
        assert_eq!(stats.unique_viewers, 4);
        let sequences = |key: &str| {
            let page = history
                .page(&stats.session_id, None, 100, Some(key))
                .unwrap();
            assert_eq!(page.viewer_messages, Some(page.items.len() as u64));
            page.items
                .into_iter()
                .map(|row| row.sequence)
                .collect::<Vec<_>>()
        };
        assert_eq!(sequences("uid:18446744073709551615"), [4, 1]);
        assert_eq!(sequences("name:uid:18446744073709551615"), [3, 2]);
        assert_eq!(sequences("uid:42"), [5]);
        assert_eq!(sequences("name:名"), [7, 6]);
        for absent in [
            "uid:18446744073709551616",
            "uid:042",
            "uid:+42",
            "uid: 42",
            "uid:42 ",
            "uid:٤٢",
            "UID:42",
            "name: 名 ",
            "uid:0",
            "uid:",
            "42",
            "name:",
        ] {
            assert!(sequences(absent).is_empty(), "unexpected alias: {absent}");
        }
    }

    #[test]
    fn broadcast_rotation_preserves_metadata_and_exact_out_of_order_extrema() {
        let history = LiveHistory::default();
        history.begin_room(7);
        let catalog = Arc::new(ReceivedEmoteCatalog::from_packs(501, 700, &[]));
        history.set_emote_catalog(Arc::clone(&catalog), Some(700));
        let initial = history.stats();
        assert_eq!(initial.metadata_revision, 1);
        for (i, ts) in [u64::MAX, 0, 200, 100, 200].into_iter().enumerate() {
            let mut e = event(i as u64);
            e.observed_at_ms = ts;
            if ts == u64::MAX {
                // Non-speech activity still participates in the full archive.
                e.kind = EventKind::Gift;
            }
            history.push(e);
        }
        let check = |since, previous: HistoryStats, stamps: &[u64], times, viewers| {
            history.begin_broadcast(since);
            let stats = history.stats();
            assert_ne!(stats.session_id, previous.session_id);
            assert!(history.page(&previous.session_id, None, 1, None).is_err());
            assert_eq!(stats.started_at_ms, previous.started_at_ms.max(since));
            assert_eq!(stats.room_id, Some(7));
            assert_eq!(stats.metadata_revision, 1);
            assert_eq!(stats.messages, stamps.len() as u64);
            assert_eq!(stats.unique_viewers, viewers);
            let page = history.page(&stats.session_id, None, 100, None).unwrap();
            assert_eq!(
                page.items
                    .iter()
                    .map(|i| i.event.observed_at_ms)
                    .collect::<Vec<_>>(),
                stamps
            );
            assert_eq!(
                page.items.iter().map(|i| i.sequence).collect::<Vec<_>>(),
                (1..=stamps.len() as u64).rev().collect::<Vec<_>>()
            );
            let inner = history.0.lock().unwrap();
            assert_eq!(inner.event_times, times);
            assert_eq!(inner.canonical_room_id, Some(700));
            assert!(Arc::ptr_eq(inner.emote_catalog.as_ref().unwrap(), &catalog));
            stats
        };
        let kept = check(
            0,
            initial,
            &[200, 100, 200, 0, u64::MAX],
            Some((0, u64::MAX)),
            4,
        );
        let trimmed = check(
            100,
            kept,
            &[200, 100, 200, u64::MAX],
            Some((100, u64::MAX)),
            3,
        );
        let edge = check(
            u64::MAX,
            trimmed,
            &[u64::MAX],
            Some((u64::MAX, u64::MAX)),
            0,
        );
        check(u64::MAX, edge, &[u64::MAX], Some((u64::MAX, u64::MAX)), 0);

        history.begin_room(8);
        history.set_emote_catalog(catalog, Some(700));
        history.push(event(42));
        let prior = history.stats();
        history.begin_broadcast(43);
        let dropped = history.stats();
        assert_ne!(dropped.session_id, prior.session_id);
        assert_eq!(
            (dropped.room_id, dropped.messages, dropped.unique_viewers),
            (Some(8), 0, 0)
        );
        assert_eq!(dropped.metadata_revision, prior.metadata_revision);
        assert_eq!(history.0.lock().unwrap().event_times, None);
        let mut fresh = event(44);
        fresh.room_id = 8;
        history.push(fresh);
        let page = history.page(&dropped.session_id, None, 100, None).unwrap();
        assert_eq!(page.items[0].sequence, 1);
        assert_eq!(page.items[0].event.observed_at_ms, 44);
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
