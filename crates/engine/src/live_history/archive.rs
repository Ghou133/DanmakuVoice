//! Immutable history slots. Keep the full normalized payload, including the
//! distinction between absent and empty fields. Readable pages and viewer
//! callbacks still receive ordinary owned LiveEvent values.
use crate::model::{EventKind, LiveEmote, LiveEvent};

// One small page per 256 arrivals. A push never moves the preceding pages,
// and a new broadcast with few survivors can return complete pages.
pub(super) const PAGE: usize = 256;

// An upper bound is enough to retire a whole page. During partial
// compaction it may include newer timestamps from the same source page,
// which can only cause another scan, never an erroneous eviction.
struct Page {
    rows: Vec<Record>,
    upper_ms: u64,
}

#[derive(Default)]
pub(super) struct Archive {
    pages: Vec<Page>,
    len: usize,
}

impl Archive {
    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn push(&mut self, event: Record) {
        if self.len.is_multiple_of(PAGE) {
            self.pages.push(Page {
                rows: Vec::with_capacity(PAGE),
                upper_ms: 0,
            });
        }
        let page = self.pages.last_mut().unwrap();
        page.upper_ms = page.upper_ms.max(event.observed_at_ms);
        page.rows.push(event);
        self.len += 1;
    }

    pub(super) fn get(&self, position: usize) -> Option<&Record> {
        self.pages.get(position / PAGE)?.rows.get(position % PAGE)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Record> {
        self.pages.iter().flat_map(|p| &p.rows)
    }

    /// Return fully expired pages to the caller to drop outside the lock.
    pub(super) fn retain_since(&mut self, since_ms: u64) -> Self {
        // Arrival order need not match the event clocks. Fill gaps from
        // the next nonempty page, keeping the same order as Vec::retain.
        let mut live = Self::default();
        let mut retired = Self::default();
        for mut page in self.pages.drain(..) {
            if page.upper_ms < since_ms {
                retired.len += page.rows.len();
                retired.pages.push(page);
                continue;
            }
            page.rows.retain(|e| e.observed_at_ms >= since_ms);
            live.len += page.rows.len();
            if let Some(tail) = live.pages.last_mut()
                && tail.rows.len() < PAGE
            {
                let take = (PAGE - tail.rows.len()).min(page.rows.len());
                tail.rows.extend(page.rows.drain(..take));
                tail.upper_ms = tail.upper_ms.max(page.upper_ms);
            }
            if !page.rows.is_empty() {
                live.pages.push(page);
            }
        }
        *self = live;
        retired
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.pages.iter().map(|p| p.rows.capacity()).sum()
    }
}

// An archived string or emote list never grows. Immutable slices avoid
// storing eight unused capacity words per message. Moving an exact-length
// clone of the received packet into the archive reuses its allocations.
pub(super) struct Record {
    room_id: u64,
    pub(super) user_id: Option<u64>,
    pub(super) user_name: Box<str>,
    avatar_url: Option<Box<str>>,
    pub(super) kind: EventKind,
    message: Box<str>,
    emotes: Box<[LiveEmote]>,
    is_bilibili_emoticon: bool,
    gift_name: Box<str>,
    quantity: u32,
    price_yuan: f64,
    coin_type: Option<Box<str>>,
    guard_name: Box<str>,
    platform_event_id: Option<Box<str>>,
    pub(super) observed_at_ms: u64,
}

impl From<LiveEvent> for Record {
    fn from(e: LiveEvent) -> Self {
        Self {
            room_id: e.room_id,
            user_id: e.user_id,
            user_name: e.user_name.into(),
            avatar_url: e.avatar_url.map(Into::into),
            kind: e.kind,
            message: e.message.into(),
            emotes: e.emotes.into(),
            is_bilibili_emoticon: e.is_bilibili_emoticon,
            gift_name: e.gift_name.into(),
            quantity: e.quantity,
            price_yuan: e.price_yuan,
            coin_type: e.coin_type.map(Into::into),
            guard_name: e.guard_name.into(),
            platform_event_id: e.platform_event_id.map(Into::into),
            observed_at_ms: e.observed_at_ms,
        }
    }
}

impl From<&Record> for LiveEvent {
    fn from(e: &Record) -> Self {
        Self {
            room_id: e.room_id,
            user_id: e.user_id,
            user_name: e.user_name.to_string(),
            avatar_url: e.avatar_url.as_deref().map(str::to_owned),
            kind: e.kind,
            message: e.message.to_string(),
            emotes: e.emotes.to_vec(),
            is_bilibili_emoticon: e.is_bilibili_emoticon,
            gift_name: e.gift_name.to_string(),
            quantity: e.quantity,
            price_yuan: e.price_yuan,
            coin_type: e.coin_type.as_deref().map(str::to_owned),
            guard_name: e.guard_name.to_string(),
            platform_event_id: e.platform_event_id.as_deref().map(str::to_owned),
            observed_at_ms: e.observed_at_ms,
        }
    }
}
