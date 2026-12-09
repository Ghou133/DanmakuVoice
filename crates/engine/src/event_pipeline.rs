//! Bounded event de-duplication and gift grouping before rule evaluation.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::model::{EventKind, GiftMergeSettings, LiveEvent};

const MAX_RECENT_IDS: usize = 4096;
const MAX_EVENT_ID_BYTES: usize = 128;
const EVENT_ID_PREFIX_BYTES: usize = size_of::<u64>() + 1;
const RECENT_ID_LIFETIME: Duration = Duration::from_secs(120);
const MAX_GIFT_GROUPS: usize = 256;
const ENTRY_COOLDOWN: Duration = Duration::from_secs(30);

struct PendingGift {
    event: LiveEvent,
    last_update: Instant,
    window: Duration,
}

impl PendingGift {
    fn is_due(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_update) >= self.window
    }
}

/// One room/session owns this instance. `clear` discards outstanding groups on
/// stop; no pending gift can reappear after a later explicit restart.
pub struct EventPipeline {
    merge: GiftMergeSettings,
    seen_ids: HashSet<Arc<[u8]>>,
    recent_ids: VecDeque<(Instant, Arc<[u8]>)>,
    seen_entries: HashSet<(u64, u64)>,
    recent_entries: VecDeque<(Instant, (u64, u64))>,
    gifts: Vec<PendingGift>,
}

impl EventPipeline {
    pub fn new(merge: GiftMergeSettings) -> Result<Self, &'static str> {
        if !merge.is_valid() {
            return Err("礼物合并时间设置无效");
        }
        Ok(Self {
            merge,
            seen_ids: HashSet::new(),
            recent_ids: VecDeque::new(),
            seen_entries: HashSet::new(),
            recent_entries: VecDeque::new(),
            gifts: Vec::new(),
        })
    }

    pub fn ingest(&mut self, event: LiveEvent, now: Instant) -> Vec<LiveEvent> {
        if self.remember_event_id(&event, now) {
            return Vec::new();
        }
        if event.kind != EventKind::Gift || !self.merge.enabled {
            return vec![event];
        }
        let mut check_expired = self.gifts.len() >= MAX_GIFT_GROUPS;
        if let Some(group) = self
            .gifts
            .iter_mut()
            .find(|group| same_gift(&group.event, &event))
        {
            if !group.is_due(now) {
                group.event.quantity = group.event.quantity.saturating_add(event.quantity);
                group.event.price_yuan = (group.event.price_yuan + event.price_yuan).min(1.0e12);
                group.event.observed_at_ms = event.observed_at_ms;
                group.event.platform_event_id = None;
                group.last_update = now;
                group.window = (group.window
                    + Duration::from_secs_f64(self.merge.increment_seconds))
                .min(Duration::from_secs_f64(self.merge.maximum_seconds));
                return Vec::new();
            }
            // A packet can arrive between the quiet deadline and the next
            // periodic flush. It belongs to a new burst, not the expired one.
            check_expired = true;
        }
        let mut ready = if check_expired {
            self.drain_due(now)
        } else {
            Vec::new()
        };
        if self.gifts.len() >= MAX_GIFT_GROUPS {
            // Every remaining group is active. Preserve the bounded fallback.
            ready.push(self.gifts.remove(0).event);
        }
        self.gifts.push(PendingGift {
            event,
            last_update: now,
            window: Duration::from_secs_f64(self.merge.initial_seconds),
        });
        ready
    }

    /// Flush only groups whose quiet window elapsed, preserving arrival order.
    pub fn drain_due(&mut self, now: Instant) -> Vec<LiveEvent> {
        self.gifts
            .extract_if(.., |group| group.is_due(now))
            .map(|group| group.event)
            .collect()
    }

    /// A settings change starts a new grouping epoch. Flush old groups so a
    /// live edit does not silently erase a gift already received.
    pub fn set_merge_settings(
        &mut self,
        merge: GiftMergeSettings,
    ) -> Result<Vec<LiveEvent>, &'static str> {
        if !merge.is_valid() {
            return Err("礼物合并时间设置无效");
        }
        if self.merge == merge {
            return Ok(Vec::new());
        }
        let ready = self.gifts.drain(..).map(|group| group.event).collect();
        self.merge = merge;
        Ok(ready)
    }

    pub fn clear(&mut self) {
        self.gifts.clear();
        self.seen_ids.clear();
        self.recent_ids.clear();
        self.seen_entries.clear();
        self.recent_entries.clear();
    }

    /// Forget partial gift groups when speech is disabled, while retaining
    /// bounded event IDs so a reconnect cannot speak an old event again when
    /// speech is re-enabled.
    pub fn discard_pending_gifts(&mut self) {
        self.gifts.clear();
    }

    /// Display-only events still count as seen for later speech. The caller
    /// may ignore the duplicate result because raw display can show repeats.
    pub fn remember_event_id(&mut self, event: &LiveEvent, now: Instant) -> bool {
        self.expire_ids(now);
        self.is_duplicate(event, now) || self.is_repeated_entry(event, now)
    }

    pub fn pending_gifts(&self) -> usize {
        self.gifts.len()
    }

    /// Ordinary entry can be sent repeatedly (including across reconnects).
    /// Only a confirmed UID is an identity: anonymous users with identical
    /// masked names must never suppress one another. Use monotonic receipt
    /// time so platform clock changes cannot extend or bypass the cooldown.
    fn is_repeated_entry(&mut self, event: &LiveEvent, now: Instant) -> bool {
        while self
            .recent_entries
            .front()
            .is_some_and(|(seen, _)| now.saturating_duration_since(*seen) >= ENTRY_COOLDOWN)
        {
            if let Some((_, key)) = self.recent_entries.pop_front() {
                self.seen_entries.remove(&key);
            }
        }
        if event.kind != EventKind::Entry {
            return false;
        }
        let Some(uid) = event.user_id.filter(|uid| *uid > 0) else {
            return false;
        };
        let key = (event.room_id, uid);
        if !self.seen_entries.insert(key) {
            return true;
        }
        self.recent_entries.push_back((now, key));
        while self.recent_entries.len() > MAX_RECENT_IDS {
            if let Some((_, old)) = self.recent_entries.pop_front() {
                self.seen_entries.remove(&old);
            }
        }
        false
    }

    fn expire_ids(&mut self, now: Instant) {
        while self
            .recent_ids
            .front()
            .is_some_and(|(seen, _)| now.saturating_duration_since(*seen) >= RECENT_ID_LIFETIME)
        {
            if let Some((_, key)) = self.recent_ids.pop_front() {
                self.seen_ids.remove(&key);
            }
        }
    }

    fn is_duplicate(&mut self, event: &LiveEvent, now: Instant) -> bool {
        let Some(id) = event
            .platform_event_id
            .as_deref()
            .filter(|id| !id.is_empty() && id.len() <= MAX_EVENT_ID_BYTES)
        else {
            return false;
        };
        // Internal, fixed-width (room, kind) prefix followed by the exact ID
        // bytes. Replays look up a borrowed stack key; newly accepted IDs
        // share one allocation between the membership set and expiry queue.
        let mut key = [0; EVENT_ID_PREFIX_BYTES + MAX_EVENT_ID_BYTES];
        key[..size_of::<u64>()].copy_from_slice(&event.room_id.to_le_bytes());
        key[size_of::<u64>()] = match event.kind {
            EventKind::Danmaku => 0,
            EventKind::Gift => 1,
            EventKind::SuperChat => 2,
            EventKind::Guard => 3,
            EventKind::Entry => 4,
        };
        let len = EVENT_ID_PREFIX_BYTES + id.len();
        key[EVENT_ID_PREFIX_BYTES..len].copy_from_slice(id.as_bytes());
        let key = &key[..len];
        if self.seen_ids.contains(key) {
            return true;
        }
        let key = Arc::<[u8]>::from(key);
        self.seen_ids.insert(Arc::clone(&key));
        self.recent_ids.push_back((now, key));
        while self.recent_ids.len() > MAX_RECENT_IDS {
            if let Some((_, old)) = self.recent_ids.pop_front() {
                self.seen_ids.remove(&old);
            }
        }
        false
    }
}

fn same_gift(left: &LiveEvent, right: &LiveEvent) -> bool {
    left.room_id == right.room_id
        && left.kind == EventKind::Gift
        && right.kind == EventKind::Gift
        && left.user_id == right.user_id
        && (left.user_id.is_some() || left.user_name == right.user_name)
        && left.gift_name == right.gift_name
        && left.coin_type == right.coin_type
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gift(uid: u64, name: &str, quantity: u32, price: f64, id: &str) -> LiveEvent {
        let mut event = LiveEvent::danmaku(42, Some(uid), name, "");
        event.kind = EventKind::Gift;
        event.gift_name = "小心心".into();
        event.quantity = quantity;
        event.price_yuan = price;
        event.platform_event_id = Some(id.into());
        event
    }

    #[test]
    fn masked_gift_packets_only_merge_with_confirmed_identity() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            ..Default::default()
        })
        .unwrap();
        for (room, uid, tid) in [
            (42, 0, "a"),
            (42, 0, "a"),
            (42, 0, "b"),
            (42, 7, "c"),
            (42, 8, "d"),
            (42, 7, "e"),
            (43, 7, "c"),
        ] {
            let packet = serde_json::json!({"cmd":"SEND_GIFT","data":{
                "uid":uid,"uname":"viewer","giftName":"gift","num":1,"price":1000,
                "tid":tid,"batch_combo_id":"shared"
            }});
            let event = crate::bilibili::parse_live_event(room, 0, &packet).unwrap();
            assert!(pipeline.ingest(event, now).is_empty());
        }
        let groups = pipeline.set_merge_settings(Default::default()).unwrap();
        let rows: Vec<_> = groups
            .iter()
            .map(|event| (event.room_id, event.user_id, event.quantity))
            .collect();
        assert_eq!(
            rows,
            [
                (42, None, 1),
                (42, None, 1),
                (42, Some(7), 2),
                (42, Some(8), 1),
                (43, Some(7), 1)
            ]
        );
    }

    #[test]
    fn id_dedupe_is_scoped_bounded_and_expires() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        let event = gift(7, "A", 1, 1.0, "same");
        assert_eq!(pipeline.ingest(event.clone(), now).len(), 1);
        assert!(pipeline.ingest(event.clone(), now).is_empty());
        let mut other_room = event.clone();
        other_room.room_id = 43;
        assert_eq!(pipeline.ingest(other_room, now).len(), 1);
        assert_eq!(
            pipeline.ingest(event, now + Duration::from_secs(121)).len(),
            1
        );
        assert!(pipeline.recent_ids.len() <= MAX_RECENT_IDS);
    }

    #[test]
    fn id_dedupe_keeps_room_kind_exact_id_and_byte_limits() {
        use EventKind::*;
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        // Include separator/NUL characters, exact byte limits with Unicode,
        // and the extreme room IDs. Entry without a UID uses only ID dedupe.
        let ids = [
            "id:\0:gift".to_string(),
            "é".repeat(64),
            "é".repeat(65),
            String::new(),
        ];
        let mut expected = HashSet::new();
        for _ in 0..3 {
            for room in [0, 7, 255, 256, u64::MAX] {
                for (kind, scope) in [
                    (Danmaku, "danmaku"),
                    (Gift, "gift"),
                    (SuperChat, "sc"),
                    (Guard, "guard"),
                    (Entry, "entry"),
                ] {
                    for id in &ids {
                        let mut event = LiveEvent::danmaku(room, None, "Viewer", "fixture");
                        event.kind = kind;
                        event.platform_event_id = Some(id.clone());
                        let legacy_replay = (1..=128).contains(&id.len())
                            && !expected.insert(format!("{room}:{scope}:{id}"));
                        assert_eq!(pipeline.remember_event_id(&event, now), legacy_replay);
                    }
                }
            }
        }
        assert_eq!(pipeline.recent_ids.len(), expected.len());
        assert_eq!(pipeline.seen_ids.len(), expected.len());
    }

    #[test]
    fn id_dedupe_capacity_and_deadline_do_not_slide_on_replay() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        let event = |id: usize| gift(7, "Viewer", 1, 1.0, &format!("id-{id}"));
        let later = now + Duration::from_secs(1);
        assert!(!pipeline.remember_event_id(&event(0), now));
        for i in 1..MAX_RECENT_IDS {
            assert!(!pipeline.remember_event_id(&event(i), later));
        }
        assert!(pipeline.remember_event_id(&event(0), later));
        assert!(!pipeline.remember_event_id(&event(MAX_RECENT_IDS), later));
        assert!(pipeline.remember_event_id(&event(1), later));
        assert!(!pipeline.remember_event_id(&event(0), later));
        assert_eq!(pipeline.seen_ids.len(), MAX_RECENT_IDS);
        assert_eq!(pipeline.recent_ids.len(), MAX_RECENT_IDS);
        // ID 2 remains among the oldest entries. Accept it at the exact
        // deadline, without extending its lifetime on the preceding replay.
        let deadline = later + RECENT_ID_LIFETIME;
        assert!(pipeline.remember_event_id(&event(2), deadline - Duration::from_millis(1)));
        assert!(!pipeline.remember_event_id(&event(2), deadline));
        assert_eq!(pipeline.seen_ids.len(), 1);
        assert_eq!(pipeline.recent_ids.len(), 1);
        pipeline.clear();
        assert!(!pipeline.remember_event_id(&event(2), deadline));
    }

    fn entry(uid: Option<u64>, name: &str) -> LiveEvent {
        let mut event = LiveEvent::danmaku(42, uid, name, "进入直播间");
        event.kind = EventKind::Entry;
        event
    }

    #[test]
    fn entry_cooldown_is_per_uid_and_room_without_sliding_or_affecting_chat() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        let event = entry(Some(7), "Alice");
        assert_eq!(pipeline.ingest(event.clone(), now).len(), 1);
        assert!(
            pipeline
                .ingest(entry(Some(7), "renamed"), now + Duration::from_secs(29))
                .is_empty()
        );
        assert_eq!(pipeline.ingest(entry(Some(8), "Alice"), now).len(), 1);
        let mut another_room = event.clone();
        another_room.room_id = 43;
        assert_eq!(pipeline.ingest(another_room, now).len(), 1);
        assert_eq!(
            pipeline
                .ingest(LiveEvent::danmaku(42, Some(7), "Alice", "你好"), now)
                .len(),
            1
        );
        assert_eq!(
            pipeline.ingest(event.clone(), now + ENTRY_COOLDOWN).len(),
            1
        );
        pipeline.clear();
        assert_eq!(pipeline.ingest(event, now + ENTRY_COOLDOWN).len(), 1);
    }

    #[test]
    fn entry_anonymous_names_are_not_identity_and_real_ids_still_dedupe() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        for uid in [None, None, Some(0), Some(0)] {
            assert_eq!(pipeline.ingest(entry(uid, "神秘人"), now).len(), 1);
        }
        let mut event = entry(Some(7), "Alice");
        event.platform_event_id = Some("7:100".into());
        assert_eq!(pipeline.ingest(event.clone(), now).len(), 1);
        assert!(
            pipeline
                .ingest(event.clone(), now + ENTRY_COOLDOWN)
                .is_empty()
        );
        event.platform_event_id = Some("7:131".into());
        assert_eq!(pipeline.ingest(event, now + ENTRY_COOLDOWN).len(), 1);
    }

    #[test]
    fn display_only_entries_remain_seen_and_entry_state_is_bounded() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings::default()).unwrap();
        let event = entry(Some(7), "Alice");
        assert!(!pipeline.remember_event_id(&event, now));
        pipeline.discard_pending_gifts();
        assert!(pipeline.ingest(event, now).is_empty());
        for uid in 1..=MAX_RECENT_IDS as u64 + 10 {
            pipeline.ingest(entry(Some(uid), "Viewer"), now);
        }
        assert_eq!(pipeline.seen_entries.len(), MAX_RECENT_IDS);
        assert_eq!(pipeline.recent_entries.len(), MAX_RECENT_IDS);
        pipeline.ingest(entry(Some(99999), "Viewer"), now + ENTRY_COOLDOWN);
        assert_eq!(pipeline.seen_entries.len(), 1);
        assert_eq!(pipeline.recent_entries.len(), 1);
    }

    #[test]
    fn gifts_group_by_uid_type_and_quiet_window() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            initial_seconds: 1.5,
            increment_seconds: 0.5,
            maximum_seconds: 2.0,
        })
        .unwrap();
        assert!(pipeline.ingest(gift(7, "A", 1, 1.0, "one"), now).is_empty());
        assert!(
            pipeline
                .ingest(
                    gift(7, "A-renamed", 2, 2.0, "two"),
                    now + Duration::from_secs(1)
                )
                .is_empty()
        );
        assert!(
            pipeline
                .ingest(gift(8, "B", 1, 1.0, "three"), now + Duration::from_secs(1))
                .is_empty()
        );
        let ready = pipeline.drain_due(now + Duration::from_millis(2500));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].user_id, Some(8));
        let ready = pipeline.drain_due(now + Duration::from_secs(3));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].quantity, 3);
        assert_eq!(ready[0].price_yuan, 3.0);
    }

    #[test]
    fn a_gift_after_its_quiet_deadline_cannot_revive_a_previous_burst_between_ticks() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        for delay in [99, 100, 101, 225] {
            let seed = || {
                let mut pipeline = EventPipeline::new(GiftMergeSettings {
                    enabled: true,
                    initial_seconds: 0.1,
                    increment_seconds: 0.05,
                    maximum_seconds: 0.2,
                })
                .unwrap();
                assert!(pipeline.ingest(gift(1, "A", 1, 1.0, "a1"), now).is_empty());
                assert!(
                    pipeline
                        .ingest(gift(2, "B", 3, 3.0, "b1"), now + ms(30))
                        .is_empty()
                );
                pipeline
            };
            let later = gift(1, "A", 2, 2.0, "a2");
            let mut tick_first = seed();
            let mut event_first = seed();
            let arrival = now + ms(delay);
            let mut reference = tick_first.drain_due(arrival);
            reference.extend(tick_first.ingest(later.clone(), arrival));
            let mut actual = event_first.ingest(later, arrival);
            actual.extend(event_first.drain_due(arrival));
            // Both orderings at the same timestamp must leave identical groups
            // and preserve distinct ready gifts in their original arrival order.
            assert_eq!(actual, reference, "arrival at {delay} ms");
            assert_eq!(event_first.pending_gifts(), tick_first.pending_gifts());
            assert_eq!(
                event_first.drain_due(now + ms(1000)),
                tick_first.drain_due(now + ms(1000)),
                "later flush after arrival at {delay} ms"
            );
        }
    }
    #[test]
    fn a_full_gift_table_drains_elapsed_groups_before_evicting_a_still_active_sender() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            initial_seconds: 0.1,
            increment_seconds: 0.0,
            maximum_seconds: 0.1,
        })
        .unwrap();
        for uid in 1..=MAX_GIFT_GROUPS as u64 {
            assert!(
                pipeline
                    .ingest(gift(uid, "fixture", 1, 1.0, &format!("old-{uid}")), now)
                    .is_empty()
            );
        }
        assert!(
            pipeline
                .ingest(
                    gift(1, "fixture", 2, 2.0, "again"),
                    now + Duration::from_millis(99)
                )
                .is_empty()
        );
        let ready = pipeline.ingest(
            gift(1000, "fixture", 1, 1.0, "new"),
            now + Duration::from_millis(125),
        );
        assert_eq!(
            ready.iter().map(|e| e.user_id.unwrap()).collect::<Vec<_>>(),
            (2..=MAX_GIFT_GROUPS as u64).collect::<Vec<_>>()
        );
        assert_eq!(pipeline.pending_gifts(), 2);
        let remaining = pipeline.drain_due(now + Duration::from_secs(1));
        assert_eq!(
            remaining
                .iter()
                .map(|e| (e.user_id, e.quantity))
                .collect::<Vec<_>>(),
            [(Some(1), 3), (Some(1000), 1)]
        );
    }

    #[test]
    fn a_full_active_table_still_flushes_only_the_oldest_group() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            ..GiftMergeSettings::default()
        })
        .unwrap();
        for uid in 1..=MAX_GIFT_GROUPS as u64 {
            assert!(
                pipeline
                    .ingest(gift(uid, "fixture", 1, 1.0, &uid.to_string()), now)
                    .is_empty()
            );
        }
        let uid = MAX_GIFT_GROUPS as u64 + 1;
        let last = gift(uid, "fixture", 2, 2.0, &uid.to_string());
        let ready = pipeline.ingest(last.clone(), now);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].user_id, Some(1));
        assert_eq!(pipeline.pending_gifts(), MAX_GIFT_GROUPS);
        assert!(pipeline.ingest(last, now).is_empty());
        let tail = pipeline.drain_due(now + Duration::from_secs(60));
        assert_eq!(
            tail.iter().map(|e| e.user_id.unwrap()).collect::<Vec<_>>(),
            (2..=uid).collect::<Vec<_>>()
        );
        assert_eq!(tail.last().unwrap().quantity, 2);
    }

    #[test]
    fn stop_discards_and_setting_change_flushes() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            ..GiftMergeSettings::default()
        })
        .unwrap();
        pipeline.ingest(gift(1, "A", 1, 1.0, "one"), now);
        assert_eq!(
            pipeline
                .set_merge_settings(GiftMergeSettings::default())
                .unwrap()
                .len(),
            1
        );
        pipeline.ingest(gift(1, "A", 1, 1.0, "two"), now);
        pipeline
            .set_merge_settings(GiftMergeSettings {
                enabled: true,
                ..GiftMergeSettings::default()
            })
            .unwrap();
        pipeline.ingest(gift(1, "A", 1, 1.0, "three"), now);
        pipeline.clear();
        assert!(pipeline.drain_due(now + Duration::from_secs(10)).is_empty());
    }

    #[test]
    fn speech_toggle_discards_gifts_but_remembers_live_and_display_only_ids() {
        let now = Instant::now();
        let mut pipeline = EventPipeline::new(GiftMergeSettings {
            enabled: true,
            ..GiftMergeSettings::default()
        })
        .unwrap();
        let spoken = gift(1, "A", 1, 1.0, "spoken");
        let displayed = gift(1, "A", 1, 1.0, "displayed");
        assert!(pipeline.ingest(spoken.clone(), now).is_empty());
        pipeline.discard_pending_gifts();
        assert_eq!(pipeline.pending_gifts(), 0);
        assert!(!pipeline.remember_event_id(&displayed, now));
        assert!(pipeline.ingest(spoken, now).is_empty());
        assert!(pipeline.ingest(displayed, now).is_empty());
        assert_eq!(pipeline.pending_gifts(), 0);
        assert_eq!(pipeline.recent_ids.len(), 2);
    }
}
