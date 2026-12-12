//! Public Bilibili audience data. The contribution rank is a partial list,
//! and WATCHED_CHANGE is cumulative reach, never concurrent viewership.
use std::time::Duration;

use reqwest::{Client, header::REFERER};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::bilibili::{BiliError, bili_image_url, read_json, require_api_ok};

const PAGE_SIZE: usize = 50;
const MAX_USERS: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AudienceSnapshot {
    pub active: bool,
    /// Actual broadcast status from room_init, independent of socket reception.
    pub live_status: Option<u8>,
    pub loading: bool,
    pub error: Option<String>,
    pub rank_count: Option<u64>,
    pub rank_count_text: Option<String>,
    pub watched_count: Option<u64>,
    pub updated_at_ms: Option<u64>,
    /// Identity of the currently usable ranking. Count-only notifications and
    /// identical polls keep it. It is local to the process and never part of IPC.
    #[serde(skip)]
    pub rank_revision: Uuid,
    pub users: Vec<AudienceUser>,
    pub page: usize,
    pub has_more: bool,
    pub limit_reached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AudienceUser {
    pub user_id: Option<u64>,
    pub user_name: String,
    pub avatar_url: Option<String>,
    pub rank: Option<u64>,
    pub score: Option<String>,
    pub guard_level: Option<u64>,
    pub medal_name: Option<String>,
    pub medal_level: Option<u64>,
    pub mystery: bool,
}

impl AudienceSnapshot {
    /// Single-page local data for an explicitly enabled memory room. Each
    /// request creates a separate selection lifetime, including manual refresh.
    #[cfg(feature = "qa-fixtures")]
    pub(crate) fn resident_fixture(room: u64) -> Self {
        let base = room
            .checked_mul(100)
            .filter(|n| (1200..=u64::MAX - 4).contains(n))
            .unwrap_or(9900);
        let rank = serde_json::json!({"code":0, "data":{
            "onlineNum":7,
            "OnlineRankItem":[
                {"userRank":1,"uid":base + 1,"name":format!("静默观众 {room}")},
                {"userRank":2,"uid":base + 2,"name":"同名观众"},
                {"userRank":3,"uid":base + 3,"name":"同名观众"},
                {"userRank":4,"uid":base + 4,"name":"神秘观众","is_mystery":1},
                {"userRank":5,"name":format!("无编号观众 {room}")},
                {"userRank":6,"uid":1001,"name":"拾光 1001"},
                {"userRank":7,"uid":42,"name":"本人"}
            ]
        }});
        let mut data = Self {
            active: true,
            ..Default::default()
        };
        data.apply_room_page(
            1,
            AudiencePage {
                live_status: 1,
                rank: Some(rank),
            },
            crate::bilibili::now_ms(),
        )
        .expect("valid resident ranking");
        data
    }

    /// Only a unique public row can authorize a viewer card. An error may leave
    /// old rows visible while a refresh is retried.
    pub fn public_viewer(&self, uid: u64) -> Option<&AudienceUser> {
        if uid == 0
            || !self.active
            || self.live_status != Some(1)
            || self.error.is_some()
            || self.rank_revision.is_nil()
        {
            return None;
        }
        let mut matches = self.users.iter().filter(|user| user.user_id == Some(uid));
        let row = matches.next()?;
        (!row.mystery && !row.user_name.trim().is_empty() && matches.next().is_none())
            .then_some(row)
    }

    fn apply_room_page(
        &mut self,
        page: usize,
        response: AudiencePage,
        now_ms: u64,
    ) -> Result<(), BiliError> {
        self.live_status = Some(response.live_status);
        if response.live_status != 1 {
            // A connected room is not necessarily broadcasting. Room status is
            // positive evidence for zero live viewers; no rank request is made.
            self.rank_count = Some(0);
            self.rank_count_text = Some("0".to_owned());
            self.users.clear();
            self.rank_revision = Uuid::nil();
            self.page = 1;
            self.has_more = false;
            self.limit_reached = false;
            self.updated_at_ms = Some(now_ms);
            self.error = None;
            return Ok(());
        }
        self.apply_page(
            page,
            &response.rank.ok_or(BiliError::Protocol("高能榜列表无效"))?,
            now_ms,
        )
    }

    /// Automatic polling must not discard pages loaded on demand. With later
    /// pages present, page 1 refreshes the counts but keeps the loaded list.
    fn apply_idle_refresh(
        &mut self,
        response: AudiencePage,
        now_ms: u64,
        retry_page: bool,
    ) -> Result<(), BiliError> {
        if (self.page <= 1 && !retry_page) || response.live_status != 1 {
            return self.apply_room_page(1, response, now_ms);
        }
        let rank = parse_rank_page(&response.rank.ok_or(BiliError::Protocol("高能榜列表无效"))?)?;
        self.live_status = Some(response.live_status);
        self.rank_count = Some(rank.count);
        self.rank_count_text = Some(rank.text);
        self.updated_at_ms = Some(now_ms);
        if !retry_page {
            self.error = None;
        }
        Ok(())
    }

    pub(crate) fn apply_packet(&mut self, value: &Value) {
        if value.get("cmd").and_then(Value::as_str) == Some("WATCHED_CHANGE")
            && let Some(count) = value.pointer("/data/num").and_then(Value::as_u64)
        {
            self.watched_count = Some(count);
        }
    }

    fn apply_page(&mut self, page: usize, value: &Value, now_ms: u64) -> Result<(), BiliError> {
        let rank = parse_rank_page(value)?;
        // Validate the whole envelope before discarding a previous successful page.
        let previous = (page == 1).then(|| std::mem::take(&mut self.users));
        let old_len = self.users.len();
        for user in rank.users {
            if user.user_id.is_none() || !self.users.iter().any(|old| old.user_id == user.user_id) {
                self.users.push(user);
            }
        }
        self.users.truncate(MAX_USERS);
        let changed = previous.map_or(old_len != self.users.len(), |old| old != self.users);
        if changed || self.rank_revision.is_nil() {
            self.rank_revision = Uuid::new_v4();
        }
        self.rank_count = Some(rank.count);
        self.rank_count_text = Some(rank.text);
        self.page = page;
        self.limit_reached = rank.full_page && page * PAGE_SIZE >= MAX_USERS;
        self.has_more = rank.full_page && !self.limit_reached;
        self.updated_at_ms = Some(now_ms);
        self.error = None;
        Ok(())
    }
}

struct RankPage {
    count: u64,
    text: String,
    users: Vec<AudienceUser>,
    full_page: bool,
}

fn parse_rank_page(value: &Value) -> Result<RankPage, BiliError> {
    require_api_ok(value)?;
    let count = value
        .pointer("/data/onlineNum")
        .and_then(Value::as_u64)
        .ok_or(BiliError::Protocol("缺少高能榜人数"))?;
    let empty = Vec::new();
    let items = match value.pointer("/data/OnlineRankItem") {
        Some(Value::Null) => &empty,
        Some(Value::Array(items)) if items.len() <= PAGE_SIZE => items,
        _ => return Err(BiliError::Protocol("高能榜列表无效")),
    };
    let text = value
        .pointer("/data/onlineNumText")
        .and_then(Value::as_str)
        .filter(|text| {
            !text.is_empty()
                && text.len() <= 20
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'+')
        })
        .map(str::to_owned)
        .unwrap_or_else(|| count.to_string());
    Ok(RankPage {
        count,
        text,
        users: items.iter().filter_map(parse_user).collect(),
        full_page: items.len() == PAGE_SIZE,
    })
}

fn text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| {
            !text.trim().is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)
        })
        .map(str::to_owned)
}

fn positive(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|value| *value > 0)
}

fn parse_user(value: &Value) -> Option<AudienceUser> {
    // The platform can mark the nested public profile independently of the
    // outer row. Never fall through a masked profile to an original UID/face.
    let base = value.pointer("/uinfo/base");
    let risk = value.pointer("/uinfo/base/risk_ctrl_info").filter(|mask| {
        ["name", "face"].iter().any(|key| {
            mask.get(*key)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        })
    });
    let mystery = risk.is_some()
        || [
            value.get("is_mystery"),
            value.pointer("/uinfo/base/is_mystery"),
        ]
        .into_iter()
        .flatten()
        .any(|flag| {
            !flag.is_null()
                && flag.as_bool() != Some(false)
                && flag.as_u64() != Some(0)
                && !matches!(flag.as_str(), Some("0" | "false"))
        });
    let (user_id, user_name, avatar_url) = if mystery {
        let public = risk.or(base);
        (
            None,
            text(public.and_then(|p| p.get("name"))).unwrap_or_else(|| "神秘观众".into()),
            bili_image_url(public.and_then(|p| p.get("face"))),
        )
    } else {
        let uid = positive(value.get("uid"));
        let nested = positive(value.pointer("/uinfo/uid"));
        let ambiguous = matches!((uid, nested), (Some(a), Some(b)) if a != b);
        (
            uid.or(nested).filter(|_| !ambiguous),
            text(value.get("name")).or_else(|| text(value.pointer("/uinfo/base/name")))?,
            bili_image_url(value.get("face"))
                .or_else(|| bili_image_url(value.pointer("/uinfo/base/face"))),
        )
    };
    let score = text(value.get("score")).or_else(|| {
        value
            .get("score")
            .and_then(Value::as_u64)
            .map(|score| score.to_string())
    });
    Some(AudienceUser {
        user_id,
        user_name,
        avatar_url,
        rank: positive(value.get("userRank")),
        score,
        guard_level: positive(value.get("guard_level"))
            .or_else(|| positive(value.pointer("/uinfo/guard/level")))
            .filter(|level| *level <= 3),
        medal_name: text(value.pointer("/medalInfo/medal_name"))
            .or_else(|| text(value.pointer("/uinfo/medal/name"))),
        medal_level: positive(value.pointer("/medalInfo/level"))
            .or_else(|| positive(value.pointer("/uinfo/medal/level"))),
        mystery,
    })
}

/// A page request sender is specific to one running room task. A retained
/// subscriber cannot request pages or read a successor after its task exits.
#[derive(Clone)]
pub struct AudienceFeed {
    updates: watch::Receiver<AudienceSnapshot>,
    requests: mpsc::Sender<bool>,
}

impl AudienceFeed {
    pub(crate) fn new(
        updates: watch::Receiver<AudienceSnapshot>,
        requests: mpsc::Sender<bool>,
    ) -> Self {
        Self { updates, requests }
    }

    /// Isolated source for offscreen native tests; never opens an HTTP client.
    #[cfg(feature = "qa-fixtures")]
    #[doc(hidden)]
    pub fn test_channel(
        initial: AudienceSnapshot,
    ) -> (Self, watch::Sender<AudienceSnapshot>, mpsc::Receiver<bool>) {
        let (state, updates) = watch::channel(initial);
        let (requests, incoming) = mpsc::channel(4);
        (Self::new(updates, requests), state, incoming)
    }

    pub fn snapshot(&self) -> Option<watch::Ref<'_, AudienceSnapshot>> {
        let current = self.updates.borrow();
        (!self.requests.is_closed() && current.active).then_some(current)
    }

    pub async fn changed(&mut self) -> bool {
        tokio::select! {
            _ = self.requests.closed() => false,
            update = self.updates.changed() => update.is_ok(),
        }
    }

    pub fn request(&self, more: bool) -> Result<(), BiliError> {
        let state = self
            .snapshot()
            .ok_or(BiliError::Protocol("请先连接直播间"))?;
        if !state.loading && (!more || state.has_more) {
            enqueue_audience_request(&self.requests, more)?;
        }
        Ok(())
    }
}

pub(crate) fn enqueue_audience_request(
    sender: &mpsc::Sender<bool>,
    more: bool,
) -> Result<(), BiliError> {
    match sender.try_send(more) {
        Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => Ok(()),
        Err(mpsc::error::TrySendError::Closed(_)) => Err(BiliError::Protocol("请先连接直播间")),
    }
}

struct AudiencePage {
    live_status: u8,
    rank: Option<Value>,
}

fn room_live_status(room: &Value) -> Result<u8, BiliError> {
    room.pointer("/data/live_status")
        .and_then(Value::as_u64)
        .filter(|status| *status <= 2)
        .map(|status| status as u8)
        .ok_or(BiliError::Protocol("缺少直播状态"))
}

async fn fetch_page(
    http: &Client,
    display_id: u64,
    page: usize,
) -> Result<AudiencePage, BiliError> {
    let room = read_json(
        http.get("https://api.live.bilibili.com/room/v1/Room/room_init")
            .query(&[("id", display_id)])
            .send()
            .await
            .map_err(|_| BiliError::Network)?,
    )
    .await?;
    require_api_ok(&room)?;
    let live_status = room_live_status(&room)?;
    if live_status != 1 {
        return Ok(AudiencePage {
            live_status,
            rank: None,
        });
    }
    let room_id =
        positive(room.pointer("/data/room_id")).ok_or(BiliError::Protocol("缺少直播间真实 ID"))?;
    let uid = positive(room.pointer("/data/uid")).ok_or(BiliError::Protocol("缺少主播 UID"))?;
    let rank = read_json(
        http.get("https://api.live.bilibili.com/xlive/general-interface/v1/rank/getOnlineGoldRank")
            .header(REFERER, format!("https://live.bilibili.com/{room_id}"))
            .query(&[
                ("roomId", room_id),
                ("ruid", uid),
                ("page", page as u64),
                ("pageSize", PAGE_SIZE as u64),
            ])
            .send()
            .await
            .map_err(|_| BiliError::Network)?,
    )
    .await?;
    Ok(AudiencePage {
        live_status,
        rank: Some(rank),
    })
}

/// The task is owned by the room session. Requests stay in memory; failures
/// neither reconnect the danmaku socket nor affect the speech scheduler.
pub(crate) async fn run_audience(
    http: Client,
    room_id: u64,
    updates: watch::Sender<AudienceSnapshot>,
    requests: mpsc::Receiver<bool>,
    cancel: CancellationToken,
) {
    run_audience_with(
        |page| {
            let http = http.clone();
            async move { fetch_page(&http, room_id, page).await }
        },
        updates,
        requests,
        cancel,
    )
    .await;
}

async fn run_audience_with<F, Fut>(
    mut fetch: F,
    updates: watch::Sender<AudienceSnapshot>,
    mut requests: mpsc::Receiver<bool>,
    cancel: CancellationToken,
) where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = Result<AudiencePage, BiliError>>,
{
    let mut page = 1;
    let mut idle_refresh = false;
    let mut retry_page = false;
    loop {
        if cancel.is_cancelled() {
            break;
        }
        updates.send_modify(|state| state.loading = true);
        let result = tokio::select! {
            _ = cancel.cancelled() => break,
            result = fetch(page) => result,
        };
        updates.send_modify(|state| {
            let now_ms = crate::bilibili::now_ms();
            let result = result.and_then(|response| {
                if idle_refresh {
                    state.apply_idle_refresh(response, now_ms, retry_page)
                } else {
                    state.apply_room_page(page, response, now_ms)
                }
            });
            if !idle_refresh || (result.is_ok() && !state.has_more) {
                retry_page = page > 1 && result.is_err();
            }
            if let Err(error) = result {
                // Even a later recovery with identical rows cannot revive a
                // selection that predates an error.
                if state.error.is_none() && !state.rank_revision.is_nil() {
                    state.rank_revision = Uuid::new_v4();
                }
                state.error = Some(error.to_string());
            }
            state.loading = false;
        });
        // Manual refreshes are coalesced while fetching. Rate-limit repeated
        // clicks as well as automatic polling, and cancel even during cooldown.
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {},
        }
        let refresh_at = tokio::time::Instant::now() + Duration::from_secs(28);
        (page, idle_refresh) = loop {
            let request = tokio::select! {
                _ = cancel.cancelled() => return,
                request = requests.recv() => request,
                _ = tokio::time::sleep_until(refresh_at) => break (1, true),
            };
            let Some(mut more) = request else {
                return;
            };
            while let Ok(next) = requests.try_recv() {
                more &= next;
            }
            if !more {
                break (1, false);
            }
            let state = updates.borrow();
            if state.has_more {
                break (state.page + 1, false);
            }
            // Ignore a delayed scroll request after the last page.
        };
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn audience_feed_updates_and_page_requests_belong_to_the_same_room_task() {
        let (state, updates) = watch::channel(AudienceSnapshot {
            active: true,
            has_more: true,
            ..Default::default()
        });
        let (requests, mut first) = mpsc::channel(1);
        let mut feed = AudienceFeed::new(updates, requests);
        feed.request(true).unwrap();
        assert_eq!(first.recv().await, Some(true));
        state.send_modify(|v| v.loading = true);
        assert!(feed.changed().await);
        feed.request(true).unwrap();
        assert!(first.try_recv().is_err());
        state.send_modify(|v| {
            v.loading = false;
            v.has_more = false;
        });
        feed.request(true).unwrap();
        assert!(first.try_recv().is_err());
        feed.request(false).unwrap();
        assert_eq!(first.recv().await, Some(false));
        drop(first);
        state.send_modify(|v| v.rank_count_text = Some("99".into()));
        assert!(feed.snapshot().is_none());
        assert!(feed.request(true).is_err());
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn only_current_public_rows_authorize_viewers_independently_of_counts_and_clock() {
        let mut state = AudienceSnapshot {
            active: true,
            live_status: Some(1),
            ..Default::default()
        };
        let page = |uid| {
            json!({"code":0,"data":{"onlineNum":5,"OnlineRankItem":[
                {"uid":uid,"name":"同名"}, {"uid":2,"name":"同名"},
                {"uid":3,"name":"神秘人","is_mystery":1}, {"uid":0,"name":"访客"}
            ]}})
        };
        state.apply_page(1, &page(u64::MAX), 5).unwrap();
        let first = state.rank_revision;
        assert!(!first.is_nil());
        assert!(
            serde_json::to_value(&state)
                .unwrap()
                .get("rank_revision")
                .is_none()
        );
        assert_eq!(state.public_viewer(u64::MAX).unwrap().user_name, "同名");
        assert_eq!(state.public_viewer(2).unwrap().user_name, "同名");
        state.users[2].user_id = Some(3);
        for uid in [0, 1, 3] {
            assert!(state.public_viewer(uid).is_none());
        }
        state.users[2].user_id = None;
        state.apply_packet(&json!({"cmd":"WATCHED_CHANGE","data":{"num":11}}));
        state.apply_page(1, &page(u64::MAX), 5).unwrap();
        assert_eq!(state.rank_revision, first);
        state.apply_page(1, &page(1), 5).unwrap();
        assert_ne!(state.rank_revision, first);
        assert!(state.public_viewer(u64::MAX).is_none());
        let second = state.rank_revision;
        state.apply_page(2, &page(4), 5).unwrap();
        assert_ne!(state.rank_revision, second);
        assert!(state.public_viewer(4).is_some());
        state.error = Some("offline".into());
        assert!(state.public_viewer(4).is_none());
        state.error = None;
        state.active = false;
        assert!(state.public_viewer(4).is_none());
    }

    #[test]
    fn counts_keep_caps_and_watched_is_separate_from_popularity() {
        let mut state = AudienceSnapshot::default();
        state.apply_page(1, &json!({"code":0,"data":{"onlineNum":9999,"onlineNumText":"9999+","OnlineRankItem":[]}}), 5).unwrap();
        state.apply_packet(&json!({"cmd":"WATCHED_CHANGE","data":{"num":12500}}));
        state.apply_packet(&json!({"cmd":"ONLINE_RANK_COUNT","data":{"count":42}}));
        state.apply_packet(&json!({"cmd":"WATCHED_CHANGE","data":{"num":-1}}));
        assert_eq!(state.rank_count_text.as_deref(), Some("9999+"));
        assert_eq!(state.rank_count, Some(9999));
        assert_eq!(state.watched_count, Some(12500));
    }

    #[test]
    fn unbroadcast_rooms_clear_rank_data_while_socket_session_can_remain_active() {
        let mut state = AudienceSnapshot {
            active: true,
            ..AudienceSnapshot::default()
        };
        state.apply_room_page(1, AudiencePage { live_status: 1, rank: Some(json!({"code":0,"data":{"onlineNum":1,"OnlineRankItem":[{"uid":42,"name":"Viewer"}]}})) }, 1).unwrap();
        assert_eq!(state.users.len(), 1);
        state.has_more = true;
        for status in [0, 2] {
            state
                .apply_room_page(
                    2,
                    AudiencePage {
                        live_status: status,
                        rank: None,
                    },
                    2,
                )
                .unwrap();
            assert!(state.active);
            assert_eq!(state.live_status, Some(status));
            assert_eq!(state.rank_count_text.as_deref(), Some("0"));
            assert!(state.users.is_empty());
            assert!(state.rank_revision.is_nil());
            assert!(!state.has_more);
        }
        assert!(room_live_status(&json!({"data":{}})).is_err());
        assert!(room_live_status(&json!({"data":{"live_status":99}})).is_err());
        assert_eq!(room_live_status(&json!({"data":{"live_status":1}})), Ok(1));
    }

    #[test]
    fn pages_deduplicate_and_failures_preserve_previous_data() {
        let mut state = AudienceSnapshot::default();
        let user = json!({"uid":42,"name":"Viewer","userRank":1,"score":50,"face":"https://evil.example/bfs/a.png","uinfo":{"medal":{"name":"粉丝牌","level":9},"guard":{"level":3}}});
        let page = json!({"code":0,"data":{"onlineNum":90,"OnlineRankItem":vec![user.clone();50]}});
        state.apply_page(1, &page, 5).unwrap();
        state.apply_page(2, &page, 6).unwrap();
        assert_eq!(state.users.len(), 1);
        assert!(state.has_more);
        assert_eq!(state.users[0].medal_name.as_deref(), Some("粉丝牌"));
        assert_eq!(state.users[0].guard_level, Some(3));
        assert_eq!(state.users[0].avatar_url, None);
        let prior = state.clone();
        assert!(state.apply_page(1, &json!({"code":-352}), 7).is_err());
        assert_eq!(state, prior);
        assert!(
            state
                .apply_page(1, &json!({"code":0,"data":{"onlineNum":1}}), 7)
                .is_err()
        );
        assert_eq!(state, prior);
        state.apply_page(20, &page, 8).unwrap();
        assert!(state.limit_reached);
        assert!(!state.has_more);
    }

    #[test]
    fn mystery_id_is_never_exposed_and_invalid_names_are_skipped() {
        let user = parse_user(&json!({"uid":42,"name":"神秘人","is_mystery":1})).unwrap();
        assert_eq!(user.user_id, None);
        assert!(user.mystery);
        for base in [
            json!({"is_mystery": true, "name": "匿名"}),
            json!({"is_mystery": "1", "name": "匿名"}),
            json!({"name": "原名", "risk_ctrl_info": {"name": "匿名"}}),
        ] {
            let row = parse_user(&json!({
                "uid":42, "name":"原名", "is_mystery":false,
                "uinfo":{"uid":42, "base":base}
            }))
            .unwrap();
            assert!(row.mystery);
            assert_eq!(row.user_id, None);
            assert_eq!(row.user_name, "匿名");
        }
        let ambiguous = parse_user(&json!({"uid":42,"name":"同名","uinfo":{"uid":43}})).unwrap();
        assert_eq!(ambiguous.user_id, None);
        assert!(parse_user(&json!({"uid":42,"name":"bad\nname"})).is_none());
    }

    #[tokio::test]
    async fn cancellation_stops_pending_fetch_without_contacting_a_room() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let (updates, _) = watch::channel(AudienceSnapshot::default());
        let (_requests, receiver) = mpsc::channel(1);
        tokio::time::timeout(
            Duration::from_secs(1),
            run_audience(
                crate::bilibili::http_client().unwrap(),
                0,
                updates,
                receiver,
                cancel,
            ),
        )
        .await
        .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn failed_page_survives_idle_poll_until_empty_retry() {
        let (updates, mut state) = watch::channel(AudienceSnapshot::default());
        let (requests, receiver) = mpsc::channel(4);
        let cancel = CancellationToken::new();
        let mut calls = 0;
        let task = tokio::spawn(run_audience_with(
            move |page| {
                calls += 1;
                assert_eq!(page, [1, 2, 1, 2][calls - 1]);
                async move {
                    if calls == 2 {
                        return Err(BiliError::Network);
                    }
                    let items = if page == 1 {
                        vec![json!({"uid":42,"name":"Viewer"}); PAGE_SIZE]
                    } else {
                        vec![]
                    };
                    Ok(AudiencePage {
                        live_status: 1,
                        rank: Some(
                            json!({"code":0,"data":{"onlineNum":55,"OnlineRankItem":items}}),
                        ),
                    })
                }
            },
            updates,
            receiver,
            cancel.clone(),
        ));
        state.changed().await.unwrap();
        let rows = state.borrow_and_update().users.clone();
        let revision = state.borrow().rank_revision;
        assert_eq!(rows.len(), 1);
        requests.send(true).await.unwrap();
        state.changed().await.unwrap();
        assert!(state.borrow_and_update().error.is_some());
        assert_ne!(state.borrow().rank_revision, revision);
        assert_eq!(state.borrow().users, rows);
        state.changed().await.unwrap();
        assert!(
            state.borrow_and_update().error.is_some(),
            "idle poll removed page retry"
        );
        requests.send(true).await.unwrap();
        state.changed().await.unwrap();
        let result = state.borrow().clone();
        assert_eq!(result.page, 2);
        assert_eq!(result.users, rows);
        assert_ne!(result.rank_revision, revision);
        assert!(!result.has_more && result.error.is_none());
        cancel.cancel();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn idle_refresh_keeps_pages_loaded_on_demand_and_manual_refresh_resets() {
        let (updates, mut state) = watch::channel(AudienceSnapshot::default());
        let (requests, receiver) = mpsc::channel(4);
        let (fetched_tx, mut fetched) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        let mut calls = 0u64;
        let task = tokio::spawn(run_audience_with(
            move |page: usize| {
                calls += 1;
                fetched_tx.send(page).unwrap();
                // Each call reports its sequence as the count; users differ per page.
                let items: Vec<_> = (0..PAGE_SIZE)
                    .map(|index| json!({"uid":(page - 1) * PAGE_SIZE + index + 1,"name":"Viewer"}))
                    .collect();
                let rank = json!({"code":0,"data":{"onlineNum":calls,"OnlineRankItem":items}});
                async move {
                    Ok(AudiencePage {
                        live_status: 1,
                        rank: Some(rank),
                    })
                }
            },
            updates,
            receiver,
            cancel.clone(),
        ));
        let mut applied = async |count: u64| {
            assert!(fetched.recv().await.is_some());
            state
                .wait_for(|snapshot| !snapshot.loading && snapshot.rank_count == Some(count))
                .await
                .unwrap()
                .clone()
        };
        let first = applied(1).await;
        assert_eq!(
            (first.page, first.users.len(), first.has_more),
            (1, 50, true)
        );
        requests.send(true).await.unwrap();
        let more = applied(2).await;
        assert_eq!((more.page, more.users.len()), (2, 100));

        // No request: the ~30 s idle refresh updates counts only.
        let refreshed = applied(3).await;
        assert_eq!(refreshed.page, 2);
        assert_eq!(refreshed.users, more.users);
        assert!(refreshed.has_more);

        // An explicit refresh still starts again from page 1.
        requests.send(false).await.unwrap();
        let reset = applied(4).await;
        assert_eq!((reset.page, reset.users.len()), (1, 50));
        cancel.cancel();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn late_more_on_final_page_keeps_rows_and_original_refresh_deadline() {
        use tokio::time::{Instant, advance};
        let (updates, mut state) = watch::channel(AudienceSnapshot::default());
        let (requests, receiver) = mpsc::channel(4);
        let (fetch, mut fetched) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        let mut calls = 0;
        let task = tokio::spawn(run_audience_with(
            move |page| {
                calls += 1;
                fetch.send((page, Instant::now())).unwrap();
                let size = if page == 1 { PAGE_SIZE } else { 1 };
                let items: Vec<_> = (0..size)
                    .map(|index| json!({"uid":(page-1)*PAGE_SIZE+index+1,"name":"Viewer"}))
                    .collect();
                let rank = json!({"code":0,"data":{"onlineNum":calls,"OnlineRankItem":items}});
                async move {
                    Ok(AudiencePage {
                        live_status: 1,
                        rank: Some(rank),
                    })
                }
            },
            updates,
            receiver,
            cancel.clone(),
        ));
        assert_eq!(fetched.recv().await.unwrap().0, 1);
        state.wait_for(|s| !s.loading && s.has_more).await.unwrap();
        requests.send(true).await.unwrap();
        let (page, completed) = fetched.recv().await.unwrap();
        assert_eq!(page, 2);
        let rows = state
            .wait_for(|s| s.page == 2 && !s.loading && !s.has_more)
            .await
            .unwrap()
            .users
            .clone();
        assert_eq!(rows.len(), PAGE_SIZE + 1);
        requests.send(true).await.unwrap();
        advance(Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert!(matches!(
            fetched.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        advance(Duration::from_secs(12)).await;
        requests.send(true).await.unwrap();
        tokio::task::yield_now().await;
        assert_eq!(state.borrow().users, rows);
        let (page, refreshed) = fetched.recv().await.unwrap();
        assert_eq!(page, 1);
        assert_eq!(refreshed.duration_since(completed), Duration::from_secs(30));
        let refreshed = state
            .wait_for(|s| !s.loading && s.rank_count == Some(3))
            .await
            .unwrap();
        assert_eq!(refreshed.page, 2);
        assert_eq!(refreshed.users, rows);
        drop(refreshed);
        cancel.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    #[ignore = "Requires Bilibili public network and DANMAKUVOICE_TEST_AUDIENCE_ROOM"]
    async fn public_audience_endpoint_acceptance() {
        let room = std::env::var("DANMAKUVOICE_TEST_AUDIENCE_ROOM")
            .unwrap()
            .parse()
            .unwrap();
        let value = fetch_page(&crate::bilibili::http_client().unwrap(), room, 1)
            .await
            .unwrap();
        let mut state = AudienceSnapshot::default();
        state.apply_room_page(1, value, 1).unwrap();
        assert!(
            !state.users.is_empty(),
            "Choose a public room with rank participants"
        );
        assert!(state.rank_count.is_some());
        // Only aggregate evidence is printed, never viewer names or UIDs.
        println!(
            "public audience request: count={}, parsed_users={}, has_more={}",
            state.rank_count_text.unwrap(),
            state.users.len(),
            state.has_more
        );
    }

    #[test]
    fn null_rank_item_list_is_treated_as_empty_page() {
        let page = parse_rank_page(&json!({
            "code": 0,
            "data": { "onlineNum": 0, "onlineNumText": "0", "OnlineRankItem": null }
        }))
        .unwrap();
        assert_eq!(page.count, 0);
        assert!(page.users.is_empty());
        assert!(!page.full_page);
    }
}
