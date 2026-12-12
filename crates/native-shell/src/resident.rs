//! Opt-in, local resident-load harness. Only built by qa-resident.
//! The driver operates the real controls. The asynchronous room peer, PCM
//! sink and timing samples do not ship with the normal executable.
pub(crate) mod chat_peer;
#[cfg(windows)]
pub(crate) mod ime;
#[cfg(windows)]
mod video_memory;
use crate::bridge::{Bridge, Cleanup};
use danmakuvoice::{
    LiveEvent, NativeRoomFrame, OfflinePreview,
    preview_sounds::{AuditionOutput, CancellationToken},
};
use danmakuvoice_engine::{
    audio::AudioWriter,
    bilibili::{BiliSession, FixtureDial},
    model::{Provider, VoicePreset},
    scheduler::{self, JobExecutor, JobOutcome, SpeechJob},
    storage::{ConnectionSettings, DataStore, ServiceConnection},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{self, BufRead},
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Instant as Tick, sleep_until},
};

#[derive(Default, Serialize)]
struct Counts {
    logic: u64,
    projections: u64,
    unchanged: u64,
    projected_messages: u64,
    root: Vec<[u64; 2]>,
    child: Vec<[u64; 2]>,
    // sequence, nominal time, actual send (monotonic microseconds).
    input: Vec<[u64; 3]>,
    // sequence, send, first non-zero output, end, sample count.
    pcm: Vec<[u64; 5]>,
    cancelled: u64,
    peak_pending: usize,
    faults: u64,
}

// Kept across dump/reset so restoring a hidden window can be checked against
// the active session. Only the root scene calls this, after consuming updates.
// This is an observation of UI input, not a GPU presentation timestamp.
#[derive(Serialize, Default)]
struct UiRead {
    at_us: u64,
    session_id: String,
    room_id: Option<u64>,
    messages: u64,
    last_sequence: Option<u64>,
}
pub(crate) fn root_read(frame: Option<&NativeRoomFrame>) {
    let Some(meter) = METER.get() else { return };
    let mut last = meter.ui.lock().unwrap();
    let Some(frame) = frame else {
        *last = None;
        return;
    };
    let seen = last.get_or_insert_with(UiRead::default);
    seen.at_us = now();
    let history = &frame.history;
    if seen.session_id != history.session_id {
        seen.session_id.clone_from(&history.session_id);
    }
    seen.room_id = history.room_id;
    seen.messages = history.messages;
    seen.last_sequence = frame.recent_history.iter().map(|item| item.sequence).max();
}

struct Meter {
    ui: Mutex<Option<UiRead>>,
    start: Instant,
    data: Mutex<Counts>,
    busy: AtomicBool,
    index: AtomicU64,
}
static METER: OnceLock<Meter> = OnceLock::new();
pub(crate) fn using_owner_peer() -> bool {
    METER.get().is_some()
}
fn meter() -> &'static Meter {
    METER.get().expect("resident measurement initialized")
}
fn now() -> u64 {
    meter().start.elapsed().as_micros() as u64
}

fn record(f: impl FnOnce(&mut Counts)) {
    if let Some(meter) = METER.get() {
        f(&mut meter.data.lock().unwrap());
    }
}
pub(crate) fn wake() {
    record(|c| c.logic += 1)
}
pub(crate) fn unchanged() {
    record(|c| c.unchanged += 1)
}
pub(crate) fn projected(frame: &NativeRoomFrame) {
    record(|c| {
        c.projections += 1;
        c.projected_messages = frame.history.messages;
    });
}
pub(crate) struct Frame(Option<(bool, u64)>);
impl Frame {
    pub fn begin(child: bool) -> Self {
        Self(METER.get().map(|_| (child, now())))
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        if let Some((child, start)) = self.0 {
            let range = [start, now()];
            record(|c| {
                if child {
                    c.child.push(range)
                } else {
                    c.root.push(range)
                }
            });
        }
    }
}

// Only the picker test uses this sink. The timed room renderer drives its
// own writer and must never share a consumer with the preview measurement.
static PREVIEW_SAMPLES: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
async fn consume_preview(writer: AudioWriter) {
    let mut clock = tokio::time::interval(Duration::from_millis(10));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        clock.tick().await;
        let mut block = [0.; 240];
        writer.fill_fixture_output(&mut block);
        let n = block.iter().filter(|v| v.abs() > 0.001).count() as u64;
        PREVIEW_SAMPLES.fetch_add(n, Ordering::Relaxed);
    }
}

struct Pcm(AudioWriter);
#[async_trait::async_trait]
impl JobExecutor for Pcm {
    async fn execute(
        &self,
        job: SpeechJob,
        cancel: CancellationToken,
    ) -> Result<JobOutcome, String> {
        let key = job
            .preview
            .event
            .platform_event_id
            .as_deref()
            .ok_or("missing event clock")?;
        let mut fields = key.split(':').map(str::parse::<u64>);
        let mut next = || {
            fields
                .next()
                .and_then(Result::ok)
                .ok_or("invalid event clock")
        };
        let (index, sent, ms) = (next()?, next()?, next()?);
        let count = (24 * ms) as usize;
        self.0.activate(job.id);
        self.0
            .push_interleaved(job.id, &vec![0.25; count], &cancel)
            .await
            .map_err(|e| e.to_string())?;
        let start = Tick::now();
        let mut first = None;
        for step in 0..ms / 20 {
            let mut block = [0.; 480];
            self.0.fill_fixture_output(&mut block);
            if first.is_none() && block.iter().any(|s| *s != 0.) {
                first = Some(now());
            }
            tokio::select! {
                _=sleep_until(start+Duration::from_millis(20*(step+1)))=>{},
                _=cancel.cancelled()=>{record(|c|c.cancelled+=1);return Ok(JobOutcome::default());}
            }
        }
        let start_pcm = first.ok_or("empty PCM")?;
        let end = now();
        record(|c| c.pcm.push([index, sent, start_pcm, end, count as u64]));
        Ok(JobOutcome::default())
    }

    fn invalidate(&self, id: u64) {
        self.0.deactivate_if(id);
    }
}

// The test server sleeps in accept, with no periodic idle poll. It reads only
// a request line. Unknown routes are refused and request data is never logged.
static OWNER_SINCE: AtomicU64 = AtomicU64::new(0);
static OWNER_READS: AtomicU64 = AtomicU64::new(0);
static AREA_READS: AtomicU64 = AtomicU64::new(0);
async fn serve(listener: TcpListener) {
    while let Ok((socket, _)) = listener.accept().await {
        tokio::spawn(async move {
            let mut io = tokio::io::BufReader::new(socket.take(8192));
            let mut line = String::new();
            use tokio::io::AsyncBufReadExt;
            if io.read_line(&mut line).await.is_err() {
                return;
            }
            let route = line.split_whitespace().nth(1).unwrap_or("");
            let payload = if let Some(room) = route
                .strip_prefix("/room/v1/Room/room_init?id=")
                .and_then(|s| s.parse::<u64>().ok())
            {
                json!({"code":0,"data":{"room_id":room,"short_id":room,"uid":901}})
            } else if route.starts_with("/x/web-interface/nav") {
                json!({"code":0,"data":{"isLogin":true,"mid":42,"wbi_img":{
                    "img_url":"https://fixture.invalid/00000000000000000000000000000000.png",
                    "sub_url":"https://fixture.invalid/11111111111111111111111111111111.png"
                }}})
            } else if route.starts_with("/room/v2/Room/room_id_by_uid") {
                OWNER_READS.fetch_add(1, Ordering::Release);
                json!({"code":0,"data":{"room_id":77}})
            } else if route.starts_with("/room/v1/Room/get_info") {
                let since = OWNER_SINCE.load(Ordering::Acquire);
                let start = chrono::DateTime::from_timestamp(since as i64, 0)
                    .map(|dt| (dt + chrono::Duration::hours(8)).format("%Y-%m-%d %H:%M:%S").to_string());
                json!({"code":0,"data":{"room_id":77,"uid":42,"live_status": u8::from(since > 0),
                        "live_time":start,"title":"湖边听雨 · 一起看星星","parent_area_id":2,"area_id":86}})
            } else if route.starts_with("/room/v1/Area/getList") {
                AREA_READS.fetch_add(1, Ordering::Release);
                json!({"code":0,"data":[
                    {"id":"2","name":"音乐","list":[
                        {"id":"86","name":"弹唱","lock_status":"0"},
                        {"id":"87","name":"演奏","lock_status":"0"}
                    ]},
                    {"id":"3","name":"单机游戏","list":[
                        {"id":"88","name":"独立游戏与很长的自定义分区名称","lock_status":"0"}
                    ]}
                ]})
            } else if route.starts_with("/xlive/web-room/v1/index/getInfoByUser") {
                json!({"code":0,"data":{"info":{"uid":42},"property":{"danmu":{"length":40}},
                        "badge":{"is_room_admin":false,"permissions":[]}}})
            } else if route.starts_with("/xlive/web-ucenter/v2/emoticon/GetEmoticons") {
                chat_peer::catalog().await
            } else if route.starts_with("/x/emote/user/panel/web") {
                chat_peer::account()
            } else if route.starts_with("/msg/send?") && line.starts_with("POST ") {
                chat_peer::post(&mut io).await
            } else {
                json!({"code":-400})
            }
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                payload.len(),
                payload
            );
            let mut socket = io.into_inner().into_inner();
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        });
    }
}

fn seed(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir(dir)?;
    drop(OfflinePreview::open_saved(Some(dir))?);
    let mut db = DataStore::open(dir.join("DanmakuVoice-native-internal"))?;
    db.save_bili_session(&BiliSession::from_secret_payload(
        br#"{"user_id":42,"sessdata":"fixture","bili_jct":"fixture"}"#,
    )?)?;
    let mut prefs = db.load_desktop_preferences()?;
    prefs.native_welcome_dismissed = true;
    prefs.onboarding_done = true;
    prefs.tts_enabled = true;
    prefs.broadcaster_uid = Some(42);
    db.save_desktop_preferences(&prefs)?;
    db.save_connection(&ServiceConnection {
        id: "memory".into(),
        name: "本地测量".into(),
        has_credential: false,
        settings: ConnectionSettings::Dots {
            endpoint: "http://127.0.0.1:1".into(),
            timeout_secs: 5,
        },
    })?;
    db.save_preset(&VoicePreset {
        id: "memory".into(),
        connection_id: "memory".into(),
        name: "映月".into(),
        provider: Provider::Dots,
        voice_id: "fixture".into(),
        speed: 1.,
        volume: 1.,
        sovits: None,
    })?;
    let mut rules = db.load_rules()?;
    rules.default_preset_id = Some("memory".into());
    db.save_rules(&rules)?;
    let mut settings = db.load_live_settings()?;
    settings.room_id = Some(77);
    db.save_live_settings(&settings)?;
    Ok(())
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Command {
    id: u64,
    chat: Option<chat_peer::Mode>,
    // Applied to subsequent connections. Ordinary performance runs keep
    // exactly the original message-only memory transport.
    rank_fixture: Option<bool>,
    owner_live: Option<bool>,
    owner_report: bool,
    audio_report: bool,
    #[cfg(windows)]
    video_report: bool,
    reset: bool,
    dump: bool,
    // Relative milliseconds, burst size, PCM duration in milliseconds.
    timeline: Vec<[u64; 3]>,
}

fn valid(timeline: &[[u64; 3]]) -> bool {
    !timeline.is_empty()
        && timeline.len() <= 20000
        && timeline.windows(2).all(|pair| pair[0][0] <= pair[1][0])
        && timeline.iter().all(|&[at, n, ms]| {
            at <= 3_600_000 && (1..=48).contains(&n) && (20..=2600).contains(&ms) && ms % 20 == 0
        })
}

async fn play(
    events: tokio::sync::mpsc::Sender<LiveEvent>,
    room: u64,
    timeline: Vec<[u64; 3]>,
    epoch: Instant,
) {
    for [at, n, ms] in timeline {
        sleep_until((epoch + Duration::from_millis(at)).into()).await;
        let target = (epoch - meter().start).as_micros() as u64 + at * 1000;
        for _ in 0..n {
            let i = meter().index.fetch_add(1, Ordering::Relaxed);
            let uid = 1000 + i % 128;
            let mut msg = LiveEvent::danmaku(
                room,
                Some(uid),
                &format!("拾光 {uid}"),
                &format!("春江潮水连海平，海上明月共潮生 · {i}"),
            );
            msg.observed_at_ms = chrono::Utc::now().timestamp_millis() as u64;
            let sent = now();
            msg.platform_event_id = Some(format!("{i}:{sent}:{ms}"));
            if events.send(msg).await.is_err() {
                record(|c| c.faults += 1);
                break;
            }
            record(|c| c.input.push([i, target, sent]));
        }
    }
    meter().busy.store(false, Ordering::Release);
}

pub(crate) fn open(
    ctx: &eframe::egui::Context,
    cleanup: Cleanup,
    dir: &Path,
) -> Result<Bridge, String> {
    seed(dir).map_err(|e| e.to_string())?;
    let profile = Arc::new(OfflinePreview::open_account_profile(Some(dir))?);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let listener = rt
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|e| e.to_string())?;
    profile.inject_chat_fixture(listener.local_addr().map_err(|e| e.to_string())?.port())?;
    profile.use_resident_console_peer()?;
    METER
        .set(Meter {
            start: Instant::now(),
            data: Mutex::default(),
            ui: Mutex::default(),
            busy: AtomicBool::new(false),
            index: AtomicU64::new(1),
        })
        .map_err(|_| "duplicate resident instance")?;
    let guard = rt.enter();
    rt.spawn(serve(listener));
    let writer = AudioWriter::memory_fixture(24000, 65536);
    let scheduler = scheduler::spawn(Arc::new(Pcm(writer.clone())));
    let mut queue = scheduler.state();
    rt.spawn(async move {
        while queue.changed().await.is_ok() {
            let pending = queue.borrow_and_update().pending.len();
            record(|c| c.peak_pending = c.peak_pending.max(pending));
        }
    });
    let _feed = profile.start_memory_feed(writer.clone())?;
    let (dials, rx) = tokio::sync::mpsc::unbounded_channel::<FixtureDial>();
    let rank_peer = dials.downgrade();
    let weak = Arc::downgrade(&profile);
    #[cfg(windows)]
    let writer = if crate::sound_file::resident_audio_path()?.is_some() {
        let sink = AudioWriter::memory_fixture(24000, 4096);
        rt.spawn(consume_preview(sink.clone()));
        sink
    } else {
        writer
    };
    let bridge = Bridge::memory_worker(
        ctx.clone(),
        cleanup,
        AuditionOutput::Memory(writer),
        profile,
        scheduler.clone(),
        dials,
    );
    drop(guard);
    let dir = dir.to_owned();
    std::thread::Builder::new()
        .name("resident-stdin".into())
        .spawn(move || drive(rt, weak, scheduler, rx, rank_peer, &dir))
        .map_err(|e| e.to_string())?;
    Ok(bridge)
}

fn drive(
    rt: tokio::runtime::Runtime,
    weak: std::sync::Weak<OfflinePreview>,
    scheduler: scheduler::SchedulerHandle,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<FixtureDial>,
    rank_peer: tokio::sync::mpsc::WeakUnboundedSender<FixtureDial>,
    dir: &Path,
) {
    let mut current: Option<FixtureDial> = None;
    let mut retired = Vec::new();
    let mut dial_count = 0;
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(cmd) = serde_json::from_str::<Command>(line.trim_start_matches('\u{feff}')) else {
            break;
        };
        if let Some(live) = cmd.owner_live {
            let since = if live {
                (chrono::Utc::now().timestamp() - 120).max(0) as u64
            } else {
                0
            };
            OWNER_SINCE.store(since, Ordering::Release);
        }
        if let Some(mode) = cmd.chat {
            chat_peer::set(mode);
        }
        let Some(profile) = weak.upgrade() else { break };
        let Ok(live) = profile.resident_counters() else {
            break;
        };
        while let Ok(next) = rx.try_recv() {
            dial_count += 1;
            if let Some(old) = current.replace(next) {
                retired.push(old.events)
            }
        }
        retired.retain(|s| !s.is_closed());
        let state = scheduler.state();
        let (pending, playing) = {
            let queue = state.borrow();
            (queue.pending.len(), queue.current.is_some())
        };
        let busy = meter().busy.load(Ordering::Acquire);
        let counters = if (cmd.dump || cmd.reset) && !busy {
            let mut counts = meter().data.lock().unwrap();
            Some(std::mem::take(&mut *counts))
        } else {
            None
        };
        let ui_read = json!(&*meter().ui.lock().unwrap());
        let epoch = Instant::now();
        let utc = chrono::Utc::now().timestamp_micros();
        let mut err = None;
        if busy && (cmd.dump || cmd.reset) {
            err = Some("sending in progress");
        } else if !cmd.timeline.is_empty() {
            if !valid(&cmd.timeline) || busy {
                err = Some("busy or invalid timeline");
            } else if let (Some(dial), Some(room)) = (&current, live["room"].as_u64()) {
                meter().busy.store(true, Ordering::Release);
                rt.spawn(play(dial.events.clone(), room, cmd.timeline, epoch));
            } else {
                err = Some("room not connected");
            }
        }
        let mut result = json!({"id":cmd.id,"utc_us":utc,"now_us":(epoch-meter().start).as_micros() as u64,"live":live,"ui":ui_read,"playing":playing,"pending":pending,"busy":busy,"dials":dial_count,"old_open":retired.len(),"error":err});
        if cmd.dump {
            result["samples"] = json!(counters);
        }
        #[cfg(windows)]
        {
            result["can_query_video"] = json!(true);
            if cmd.video_report {
                result["video"] = video_memory::read();
            }
        }
        if cmd.audio_report {
            result["nonzero_samples"] = json!(PREVIEW_SAMPLES.load(Ordering::Relaxed));
        }
        if cmd.owner_report {
            result["owner"] = json!({"reads":OWNER_READS.load(Ordering::Acquire),
                "areas":AREA_READS.load(Ordering::Acquire),"since":OWNER_SINCE.load(Ordering::Acquire)});
        }
        if cmd.chat.is_some() {
            result["posts"] = json!(chat_peer::sent());
        }
        if let Some(enabled) = cmd.rank_fixture {
            FixtureDial::set_rank_fixture(&rank_peer, enabled);
            result["rank_fixture_next_room"] = json!(enabled);
        }
        let temp = dir.join(format!("{}.tmp", cmd.id));
        let dest = dir.join(format!("{}.json", cmd.id));
        if fs::write(&temp, result.to_string())
            .and_then(|()| fs::rename(temp, dest))
            .is_err()
        {
            break;
        }
    }
}
