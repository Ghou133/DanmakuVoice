//! Local playback turns for the transparent surface. The editor remains a
//! five-row placement preview. The on-air spine follows the browser source's
//! three-row rhythm, advancing from the shared replay rather than networking.
use super::{OverlayNames, OverlaySettings, PreviewFeed};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::VecDeque;

const BACKLOG: usize = 12;
const ROWS: usize = 3;
const WAIT_JOB_MS: u64 = 10_000;
const READING_GAP_MS: u64 = 350;
const STALE_MS: u64 = 30_000;
pub(super) const IN_MS: u64 = 320;
pub(super) const OUT_MS: u64 = 460;

#[derive(Clone)]
struct Turn {
    item: Value,
    began: Option<u64>,
    until: u64,
}

impl Turn {
    fn new(item: Value, now: u64, linger: u64, restored_age: Option<u64>) -> Self {
        let demo = item["demo_read_ms"].as_u64().unwrap_or(0).min(60_000);
        let age = restored_age.unwrap_or_default();
        let hold = linger.saturating_add(demo).saturating_sub(age);
        Self {
            item,
            began: restored_age.is_none().then_some(now),
            until: now.saturating_add(hold),
        }
    }
}

pub(super) fn ticket_duration(price: f64) -> i64 {
    match price.round() as u64 {
        2000.. => 7_200_000,
        1000.. => 3_600_000,
        500.. => 1_800_000,
        100.. => 300_000,
        50.. => 120_000,
        _ => 60_000,
    }
}

fn visible(item: &Value, settings: &OverlaySettings) -> bool {
    match item["kind"].as_str() {
        Some("gift") => settings.show_gift,
        Some("guard") => settings.show_guard,
        Some("super_chat") => settings.show_super_chat,
        _ => settings.show_danmaku,
    }
}

fn matching_job(item: &Value, job: u64) -> bool {
    item["job_id"].as_u64() == Some(job)
}

fn redact(item: &mut Value, names: OverlayNames) {
    if names == OverlayNames::None || names == OverlayNames::Special && item["kind"] == "danmaku" {
        item["name"] = Value::Null;
    }
}

fn merge_key(item: &Value) -> Option<String> {
    if item["kind"] != "danmaku" || !item["job_id"].is_null() {
        return None;
    }
    let key = item["message"]
        .as_str()?
        .split_whitespace()
        .collect::<String>()
        .to_lowercase();
    (!key.is_empty()).then_some(key)
}

#[derive(Default, Clone)]
struct Clock {
    job: Option<u64>,
    peak: u64,
    shown: f32,
}

impl Clock {
    /// queued_ms is remaining audio, not total job duration. Do not jump to
    /// completion at the first short packet or rewind as a new packet arrives.
    fn observe(&mut self, job: u64, reading: &Value) -> f32 {
        if self.job != Some(job) {
            *self = Self {
                job: Some(job),
                ..Self::default()
            };
        }
        let played = reading["played_ms"].as_u64().unwrap_or(0);
        let queued = reading["queued_ms"].as_u64().unwrap_or(0);
        self.peak = self.peak.max(queued);
        let draining = self.peak >= 1200 && queued.saturating_add(250) < self.peak;
        let minimum = if draining {
            1
        } else {
            reading["chars"]
                .as_u64()
                .unwrap_or(1)
                .saturating_mul(260)
                .max(1200)
        };
        let total = played.saturating_add(queued).max(minimum);
        let target = (played as f32 / total as f32).min(if draining { 0.995 } else { 0.97 });
        self.shown = self.shown.max(target);
        self.shown
    }
}

#[derive(Default, Clone)]
pub(super) struct Spine {
    key: Option<(String, u64)>,
    latest: u64,
    rows: VecDeque<Turn>,
    waiting: VecDeque<(u64, Value)>,
    next_turn: u64,
    clock: Clock,
    tickets: VecDeque<Value>,
    ticket_clock: Clock,
}

impl Spine {
    fn show(&mut self, row: Turn) {
        if self.rows.len() >= ROWS {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
    }

    fn merge(&mut self, item: &Value, now: u64, hold: u64) -> bool {
        let Some(key) = merge_key(item) else {
            return false;
        };
        let row = if let Some(turn) = self
            .rows
            .iter_mut()
            .find(|t| merge_key(&t.item).as_ref() == Some(&key))
        {
            turn.until = turn.until.max(now.saturating_add(hold));
            &mut turn.item
        } else if let Some((received, row)) = self
            .waiting
            .iter_mut()
            .find(|(_, i)| merge_key(i).as_ref() == Some(&key))
        {
            *received = now;
            row
        } else {
            return false;
        };
        row["count"] = Value::from(row["count"].as_u64().unwrap_or(1).saturating_add(1));
        true
    }

    fn enqueue(&mut self, now: u64, item: Value) {
        if self.waiting.len() >= BACKLOG {
            let expendable = self
                .waiting
                .iter()
                .position(|(_, i)| i["job_id"].is_null())
                .unwrap_or(0);
            self.waiting.remove(expendable);
        }
        self.waiting.push_back((now, item));
    }

    pub(super) fn frame(
        &mut self,
        replay: &Value,
        settings: &OverlaySettings,
        english: bool,
        now: u64,
        wall: i64,
    ) -> PreviewFeed {
        let session = replay["session"].as_u64().unwrap_or_default();
        let instance = replay["instance"].as_str().unwrap_or_default();
        let restore = self
            .key
            .as_ref()
            .is_none_or(|(key, room)| key != instance || *room != session);
        if restore {
            *self = Self {
                key: Some((instance.to_owned(), session)),
                ..Default::default()
            };
        }
        let linger = u64::from(settings.linger_seconds) * 1_000;
        let current = &replay["reading"];
        let job = current["job_id"]
            .as_u64()
            .filter(|_| current["session"].as_u64().is_none_or(|s| s == session));
        // The display lifetime begins at presentation, not arrival. Audio has
        // priority even if the main window was minimized for the whole job.
        self.rows.retain_mut(|turn| {
            if self
                .clock
                .job
                .is_some_and(|id| matching_job(&turn.item, id))
                || job.is_some_and(|id| matching_job(&turn.item, id))
            {
                turn.until = now.saturating_add(linger);
            }
            visible(&turn.item, settings) && now < turn.until
        });
        self.waiting
            .retain(|(t, i)| visible(i, settings) && now.saturating_sub(*t) < STALE_MS);
        for i in self
            .rows
            .iter_mut()
            .map(|turn| &mut turn.item)
            .chain(self.waiting.iter_mut().map(|(_, i)| i))
        {
            redact(i, settings.names);
        }
        let mut reading_item = None;
        for item in replay["items"].as_array().into_iter().flatten() {
            if item["session"].as_u64().is_some_and(|s| s != session) {
                continue;
            }
            let Some(seq) = item["seq"].as_u64() else {
                continue;
            };
            let fresh = seq > self.latest;
            self.latest = self.latest.max(seq);
            if !visible(item, settings) {
                continue;
            }
            if item["kind"] == "super_chat" {
                if fresh && ticket_live(item, wall) {
                    if self.tickets.len() == super::ticket::LIMIT {
                        self.tickets.pop_front();
                    }
                    self.tickets.push_back(item.clone());
                }
                continue;
            }
            // The hub may reintroduce the current audio item outside the
            // twelve-row replay window, with a sequence older than latest.
            if job.is_some_and(|j| matching_job(item, j)) {
                reading_item = Some(item);
                continue;
            }
            if !fresh {
                continue;
            }
            let age = if restore {
                item["at"]
                    .as_i64()
                    .map_or(0, |at| wall.saturating_sub(at).max(0) as u64)
            } else {
                0
            };
            if age >= linger || (settings.merge_duplicates && self.merge(item, now, linger - age)) {
                continue;
            }
            let mut item = item.clone();
            redact(&mut item, settings.names);
            if restore {
                self.show(Turn::new(item, now, linger, Some(age)));
            } else {
                self.enqueue(now, item);
            }
        }
        self.tickets.retain_mut(|ticket| {
            redact(ticket, settings.names);
            settings.show_super_chat && ticket_live(ticket, wall)
        });
        let mut progress = None;
        if let Some(job) = job {
            if let Some(active) = reading_item {
                // A delayed reading has priority over both display-only
                // backlog and a turn still waiting for audio.
                if self.clock.job != Some(job)
                    || !self.rows.iter().any(|i| matching_job(&i.item, job))
                {
                    let seq = active["seq"].as_u64().unwrap_or_default();
                    self.waiting.retain(|(_, i)| {
                        i["seq"].as_u64().is_some_and(|s| s > seq) && !matching_job(i, job)
                    });
                    self.rows.retain(|i| !matching_job(&i.item, job));
                    let mut active = active.clone();
                    redact(&mut active, settings.names);
                    self.show(Turn::new(active, now, linger, None));
                }
            }
            if self.rows.iter().any(|i| matching_job(&i.item, job)) {
                progress = Some(self.clock.observe(job, current));
            }
        }
        if progress.is_none() {
            if self.clock.job.take().is_some() {
                self.next_turn = now.saturating_add(READING_GAP_MS);
            }
            if now >= self.next_turn
                && let Some((_, item)) = self.waiting.pop_front()
            {
                let duration = if item["job_id"].is_number() {
                    WAIT_JOB_MS
                } else {
                    let text = item["message"]
                        .as_str()
                        .or_else(|| item["gift"].as_str())
                        .unwrap_or_default();
                    (1000 + 120 * text.chars().take(22).count() as u64).clamp(1800, 3600)
                };
                self.show(Turn::new(item, now, linger, None));
                self.next_turn = now.saturating_add(duration);
            }
        }
        // Spoken jobs are distinct even when the words match. Only combine
        // display-only records in the queue, never again during projection.
        // Project borrowed rows directly instead of serializing all active
        // tickets and chat turns to a new JSON tree on each animation frame.
        let items = self
            .rows
            .iter()
            .map(|turn| &turn.item)
            .chain(self.tickets.iter());
        let mut feed = PreviewFeed::from_items(items, &Value::Null, settings, english, false);
        if let Some(job) = job
            && self
                .tickets
                .back()
                .is_some_and(|ticket| matching_job(ticket, job))
            && let Some(ticket) = feed.tickets.last_mut()
        {
            ticket.progress = Some(self.ticket_clock.observe(job, current));
        } else {
            self.ticket_clock = Clock::default();
        }
        if !self.waiting.is_empty() && progress.is_none() {
            feed.next_turn_ms = Some(self.next_turn.saturating_sub(now));
        }
        for (turn, row) in self.rows.iter().zip(&mut feed.rows) {
            row.elapsed = turn
                .began
                .map_or(u64::MAX, |start| now.saturating_sub(start));
            row.remaining = turn.until.saturating_sub(now);
            if let Some(ms) = turn.item["demo_read_ms"].as_u64()
                && row.elapsed < ms.min(60_000)
            {
                row.reading = Some(row.elapsed as f32 / ms as f32);
                row.demo = true;
            }
        }
        if let Some(progress) = progress
            && let Some(row) = feed.rows.last_mut()
        {
            row.reading = Some(progress);
        }
        feed
    }
}

fn ticket_live(item: &Value, wall: i64) -> bool {
    let duration = ticket_duration(item["price"].as_f64().unwrap_or_default());
    item["at"]
        .as_i64()
        .is_some_and(|at| (0..duration).contains(&wall.saturating_sub(at)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chat(seq: u64, text: &str) -> Value {
        json!({"kind":"danmaku","seq":seq,"message":text,"name":"Lin","session":1})
    }
    fn job(seq: u64, id: u64, text: &str) -> Value {
        let mut item = chat(seq, text);
        item["job_id"] = json!(id);
        item
    }
    fn snapshot(items: Vec<Value>) -> Value {
        json!({"instance":"local","session":1,"items":items})
    }
    fn draw(spine: &mut Spine, data: &Value, t: u64) -> PreviewFeed {
        spine.frame(data, &OverlaySettings::default(), true, t, t as i64)
    }
    #[test]
    fn fresh_turns_wait_and_merge_only_unspoken_rows() {
        let mut spine = Spine::default();
        draw(&mut spine, &snapshot(vec![]), 0);
        let data = snapshot(vec![
            chat(1, "Hello"),
            chat(2, "h ELLo"),
            job(3, 8, "Hello"),
            job(4, 9, "Hello"),
        ]);
        let feed = draw(&mut spine, &data, 0);
        assert_eq!(feed.rows.len(), 1);
        assert_eq!(feed.rows[0].count, 2);
        assert_eq!(spine.waiting.len(), 2);
        assert_eq!(draw(&mut spine, &data, 1799).rows.len(), 1);
        assert_eq!(draw(&mut spine, &data, 1800).rows.len(), 2);
        assert_eq!(draw(&mut spine, &data, 11_799).rows.len(), 2);
        let feed = draw(&mut spine, &data, 11_800);
        assert_eq!(feed.rows.len(), 3);
        assert_eq!(feed.rows[0].count, 2);
        assert_eq!(feed.rows[1].count, 1);
        assert_eq!(feed.rows[2].count, 1);
    }
    #[test]
    fn retained_audio_outranks_backlog_and_progress_cannot_run_backward() {
        let mut spine = Spine::default();
        let mut data = snapshot((1..=14).map(|i| chat(i, &format!("row{i}"))).collect());
        assert_eq!(draw(&mut spine, &data, 0).rows.len(), 3);
        data["items"] = json!([job(1, 9, "old job"), chat(15, "next")]);
        data["reading"] = json!({"job_id":9,"played_ms":1000,"queued_ms":1500,"session":1});
        let active = draw(&mut spine, &data, 10);
        assert_eq!(active.rows.len(), 3);
        assert_eq!(active.rows[2].text, "old job");
        assert_eq!(active.rows[2].reading, Some(0.4));
        data["reading"]["queued_ms"] = json!(3200);
        assert_eq!(draw(&mut spine, &data, 100).rows[2].reading, Some(0.4));
        data["reading"]["queued_ms"] = json!(100);
        data["reading"]["played_ms"] = json!(2400);
        assert_eq!(draw(&mut spine, &data, 200).rows[2].reading, Some(0.96));
        data["reading"] = Value::Null;
        assert_eq!(draw(&mut spine, &data, 250).rows[2].text, "old job");
        assert_eq!(draw(&mut spine, &data, 599).rows[2].text, "old job");
        assert_eq!(draw(&mut spine, &data, 600).rows[2].text, "next");
    }
    #[test]
    fn session_change_erases_stale_jobs_tickets_and_queued_items() {
        let mut spine = Spine::default();
        draw(&mut spine, &snapshot(vec![]), 0);
        let mut data = snapshot(vec![
            job(1, 2, "first"),
            chat(2, "queued"),
            json!({"seq":3,"kind":"super_chat","message":"paid","at":0,"session":1}),
        ]);
        data["reading"] = json!({"job_id":2,"session":1});
        let frame = draw(&mut spine, &data, 1);
        assert_eq!(frame.tickets.len(), 1);
        assert_eq!(spine.waiting.len(), 1);
        data["session"] = json!(2);
        let frame = draw(&mut spine, &data, 2);
        assert!(frame.rows.is_empty() && frame.tickets.is_empty());
        assert!(spine.waiting.is_empty());
        assert!(spine.clock.job.is_none());
    }
    #[test]
    fn source_filters_redact_retained_names_and_drop_disabled_rows() {
        let mut spine = Spine::default();
        let mut settings = OverlaySettings {
            names: OverlayNames::All,
            ..Default::default()
        };
        let data = snapshot(vec![
            chat(1, "one"),
            json!({"kind":"gift","name":"Ren","seq":2,"gift":"Gift"}),
        ]);
        let shown = spine.frame(&data, &settings, true, 0, 0);
        assert_eq!(shown.rows[0].name, "Lin");
        settings.names = OverlayNames::Special;
        let hidden = spine.frame(&data, &settings, true, 1, 1);
        assert!(hidden.rows[0].name.is_empty());
        assert_eq!(hidden.rows[1].name, "Ren");
        settings.names = OverlayNames::None;
        settings.show_danmaku = false;
        let hidden = spine.frame(&data, &settings, true, 2, 2);
        assert_eq!(hidden.rows.len(), 1);
        assert!(hidden.rows[0].name.is_empty());
    }
    #[test]
    fn output_fades_on_presentation_time_without_silencing_or_resurrecting_speech() {
        let mut spine = Spine::default();
        let empty = snapshot(vec![]);
        assert_eq!(draw(&mut spine, &empty, 0).next_frame_ms(true), None);
        let mut data = snapshot(vec![chat(1, "hello")]);
        let first = draw(&mut spine, &data, 100);
        assert_eq!(first.rows[0].visibility(false), (1., 0.));
        assert_eq!(first.rows[0].visibility(true), (0., 12.));
        assert_eq!(first.next_frame_ms(true), Some(0));
        let parked = draw(&mut spine, &data, 1100);
        assert_eq!(parked.next_frame_ms(true), Some(13_000 - OUT_MS));
        assert_eq!(parked.next_frame_ms(false), Some(13_000));
        assert_eq!(
            draw(&mut spine, &data, 14100 - OUT_MS / 2).rows[0]
                .visibility(true)
                .0,
            0.5
        );
        assert!(draw(&mut spine, &data, 14100).rows.is_empty());
        data["items"] = json!([job(2, 30, "before the long queue")]);
        data["reading"] = json!({"job_id":30, "played_ms":800});
        draw(&mut spine, &data, 15000);
        assert!(draw(&mut spine, &data, 60_000).rows[0].reading.is_some());
        data["reading"] = Value::Null;
        assert_eq!(draw(&mut spine, &data, 65000).rows[0].remaining, 14000);
        assert!(draw(&mut spine, &data, 79000).rows.is_empty());
        data["items"][0]["at"] = json!(12);
        assert!(draw(&mut Spine::default(), &data, 80_000).rows.is_empty());
    }

    #[test]
    fn repeated_chat_renews_one_turn_and_demo_highlighting_settles() {
        let mut spine = Spine::default();
        let mut data = snapshot(vec![chat(1, "bye")]);
        draw(&mut spine, &data, 0);
        data["items"] = json!([chat(2, "b YE")]);
        assert_eq!(draw(&mut spine, &data, 13900).rows[0].count, 2);
        assert_eq!(
            draw(&mut spine, &data, 15000).rows[0].visibility(true),
            (1., 0.)
        );
        let mut sample = chat(3, "sample");
        sample["demo_read_ms"] = json!(4200);
        data["items"] = json!([sample]);
        draw(&mut spine, &data, 16000);
        assert_eq!(draw(&mut spine, &data, 18100).rows[1].reading, Some(0.5));
        assert_eq!(draw(&mut spine, &data, 20200).rows[1].reading, None);
        assert!(draw(&mut spine, &data, 34200).rows.is_empty());
    }
    #[test]
    fn tickets_fold_with_separate_clocks_no_hidden_names_and_no_old_room() {
        let mut spine = Spine::default();
        let mut data = snapshot(
            (1..=6)
                .map(|seq| {
                    json!({
                        "kind":"super_chat","seq":seq,"session":1,"name":"Lin","job_id":seq,
                        "at":100,"price":if seq==6 {50}else{30},"message":format!("m{seq}")
                    })
                })
                .collect(),
        );
        data["reading"] = json!({"job_id":6,"session":1,"played_ms":600,"queued_ms":600});
        let feed = draw(&mut spine, &data, 100);
        assert_eq!(feed.tickets.len(), 4);
        assert_eq!(feed.tickets[0].headline(), (100, "Lin".into(), "m3".into()));
        assert_eq!(feed.tickets[3].progress, Some(0.5));
        let settings = OverlaySettings {
            names: OverlayNames::None,
            ..Default::default()
        };
        let hidden = spine.frame(&data, &settings, false, 200, 200);
        assert!(hidden.tickets.iter().all(|t| t.name == "醒目留言"));
        let feed = draw(&mut spine, &data, 60100);
        assert_eq!(feed.tickets.len(), 1);
        assert_eq!(
            feed.tickets[0].headline(),
            (100, "Super Chat".into(), "m6".into())
        );
        data["session"] = json!(2);
        assert!(draw(&mut spine, &data, 60101).tickets.is_empty());
    }

    #[test]
    fn ticket_tiers_and_stale_backlog_match_the_browser_contract() {
        for (price, seconds) in [
            (0., 60),
            (49., 60),
            (50., 120),
            (100., 300),
            (500., 1800),
            (1000., 3600),
            (2000., 7200),
        ] {
            let mut spine = Spine::default();
            let data = snapshot(vec![
                json!({"seq":1,"kind":"super_chat","message":"paid","at":0,"price":price}),
            ]);
            assert!(
                draw(&mut spine, &data, seconds * 1000 - 1)
                    .tickets
                    .last()
                    .is_some()
            );
            assert!(draw(&mut spine, &data, seconds * 1000).tickets.is_empty());
        }
        let mut spine = Spine::default();
        draw(&mut spine, &snapshot(vec![]), 0);
        let data = snapshot((1..=70).map(|i| chat(i, &format!("m{i}"))).collect());
        draw(&mut spine, &data, 1);
        assert!(spine.waiting.len() <= BACKLOG);
        draw(&mut spine, &data, STALE_MS + 1);
        assert!(spine.waiting.is_empty());
    }
}
