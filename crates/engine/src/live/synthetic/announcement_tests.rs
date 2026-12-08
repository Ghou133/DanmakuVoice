//! Headless acceptance of the actual synthetic worker and announcement pipeline.
//! The playback executor is real; only the dots.tts server and device callback
//! transport are replaced.
use super::{SyntheticFeed, SyntheticKind, SyntheticViewer};
use crate::{
    audio::test_writer,
    bilibili::RoomState,
    live::LiveEventOutcome,
    model::{EventKind, LiveEvent, Provider, VoiceBinding, VoicePreset},
    playback::PlaybackExecutor,
    rules::RuleSet,
    scheduler::{self, JobExecutor, JobOrigin, JobOutcome, JobState, SpeechJob},
    storage::{ConnectionSettings, DataStore, ServiceConnection, StorageError},
    tts::test_http,
};
use async_trait::async_trait;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;

const RATE: u32 = 24_000;
const FRAMES: usize = 480;
const TEXTS: [&str; 2] = ["播报：合成样例 1", "播报：合成样例 2"];
const VOICES: [&str; 2] = ["qa-bound", "qa-default"];

struct ObserveExecutor {
    real: PlaybackExecutor,
    observed: mpsc::Sender<Observed>,
}

struct Observed {
    id: u64,
    origin: JobOrigin,
    event: LiveEvent,
    text: String,
    voice_id: String,
    from_binding: bool,
}

#[async_trait]
impl JobExecutor for ObserveExecutor {
    async fn execute(
        &self,
        job: SpeechJob,
        cancel: CancellationToken,
    ) -> Result<JobOutcome, String> {
        assert!(job.prepared.is_some());
        self.observed
            .try_send(Observed {
                id: job.id,
                origin: job.origin,
                event: job.preview.event.clone(),
                text: job.preview.final_text.clone(),
                voice_id: job.preview.voice.as_ref().unwrap().id.clone(),
                from_binding: job.preview.voice_from_binding,
            })
            .expect("fixture job observer never backpressures playback");
        self.real.execute(job, cancel).await
    }

    fn invalidate(&self, id: u64) {
        self.real.invalidate(id);
    }
}

fn wav(sample: i16) -> Vec<u8> {
    let payload = (FRAMES * 2) as u32;
    let mut raw = Vec::with_capacity(44 + payload as usize);
    raw.extend_from_slice(b"RIFF");
    raw.extend_from_slice(&(36 + payload).to_le_bytes());
    raw.extend_from_slice(b"WAVEfmt ");
    raw.extend_from_slice(&16u32.to_le_bytes());
    raw.extend_from_slice(&1u16.to_le_bytes());
    raw.extend_from_slice(&1u16.to_le_bytes());
    raw.extend_from_slice(&RATE.to_le_bytes());
    raw.extend_from_slice(&(RATE * 2).to_le_bytes());
    raw.extend_from_slice(&2u16.to_le_bytes());
    raw.extend_from_slice(&16u16.to_le_bytes());
    raw.extend_from_slice(b"data");
    raw.extend_from_slice(&payload.to_le_bytes());
    for _ in 0..FRAMES {
        raw.extend_from_slice(&sample.to_le_bytes());
    }
    raw
}

fn settings(store: &mut DataStore, loopback_endpoint: String) -> Result<(), StorageError> {
    let id = "fixture-loopback";
    store.save_connection(&ServiceConnection {
        id: id.into(),
        name: "isolated QA only".into(),
        has_credential: false,
        settings: ConnectionSettings::Dots {
            endpoint: loopback_endpoint,
            timeout_secs: 5,
        },
    })?;
    for voice in VOICES {
        store.save_preset(&VoicePreset {
            id: voice.into(),
            name: voice.into(),
            connection_id: id.into(),
            provider: Provider::Dots,
            voice_id: format!("{voice}.wav"),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        })?;
    }
    let mut rules = RuleSet {
        default_preset_id: Some(VOICES[1].into()),
        ..RuleSet::default()
    };
    rules.events.entry_on = false;
    rules.templates.danmaku = "播报：{message}".into();
    store.save_rules(&rules)?;
    store.save_binding(
        "fixture-bound-user",
        &VoiceBinding {
            platform: "bilibili".into(),
            user_id: Some(1),
            user_name: None,
            legacy_user_name: None,
            preset_id: VOICES[0].into(),
            enabled: true,
        },
    )?;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn tagged_synthetic_events_use_readiness_and_whole_announcement_path() {
    // Only synthesize from the exact ephemeral local socket. It never contacts
    // a Bilibili room, cloud TTS endpoint or installed service.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        // Bound voice checks readiness; the next default voice does not
        // preflight or change route. Assert exactly what each request sends.
        let (mut socket, _) = listener.accept().await.unwrap();
        assert!(
            test_http::read_request(&mut socket)
                .await
                .starts_with(b"GET /health ")
        );
        test_http::json_response(&mut socket, "200 OK",
            r#"{"status":"ok","ready":true,"needs_restart":false,"model_loaded":true,"stream_requests":0}"#
        ).await;
        drop(socket);

        for ((text, voice), sample) in TEXTS.into_iter().zip(VOICES).zip([8192, 16384]) {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = test_http::read_request(&mut socket).await;
            assert!(request.starts_with(b"POST /tts/stream "));
            let start = request.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
            let body: Value = serde_json::from_slice(&request[start..]).unwrap();
            assert_eq!(body["text"], text);
            assert_eq!(body["voice"], format!("{voice}.wav"));
            let wav = wav(sample);
            test_http::chunked_start(&mut socket, "audio/wav").await;
            test_http::chunk(&mut socket, &wav[..47]).await;
            test_http::chunk(&mut socket, &wav[47..]).await;
            test_http::chunked_end(&mut socket).await;
        }
        listener
    });

    let writer = test_writer(RATE, 1, 2048);
    let (observed, mut job_notices) = mpsc::channel(4);
    // Component preflight needs a file, but the native PCM path must never
    // execute this non-executable temporary file. Accidental fallback fails.
    let never_spawn = tempfile::NamedTempFile::new().unwrap();
    let scheduler = scheduler::spawn(Arc::new(ObserveExecutor {
        real: PlaybackExecutor::new(writer.clone(), never_spawn.path().to_owned()).unwrap(),
        observed,
    }));
    scheduler.start().await.unwrap();
    let mut feed = SyntheticFeed::start_for_announcements(scheduler.clone(), |store| {
        settings(store, format!("http://{address}"))
    })
    .unwrap();

    let completed = timeout(Duration::from_secs(5), async {
        assert_eq!(
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            feed.submit(SyntheticViewer::B, SyntheticKind::Chat)
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            feed.submit(SyntheticViewer::Guest, SyntheticKind::Entry)
                .await
                .unwrap(),
            3
        );
        let mut snapshots = feed.subscribe();
        let mut samples = BTreeMap::<u64, Vec<f32>>::new();
        loop {
            let id = writer.progress().job_id;
            let block = writer.render_test_frames(256);
            for value in block.into_iter().filter(|&v| v != 0.0) {
                assert_ne!(id, 0, "memory callback emitted untagged PCM");
                samples.entry(id).or_default().push(value);
            }
            if snapshots.borrow_and_update().recent_results.len() == 3
                && scheduler.state().borrow().history.len() >= 2
            {
                break;
            }
            sleep(Duration::from_millis(2)).await;
        }
        let listener = server.await.unwrap();
        assert!(
            timeout(Duration::from_millis(30), listener.accept())
                .await
                .is_err(),
            "a filtered or duplicate event contacted the fake provider"
        );
        let snap = feed.snapshot();
        assert_eq!(snap.room_state, RoomState::Stopped); // never connected
        assert_eq!(
            (snap.received, snap.enqueued, snap.filtered, snap.errors),
            (3, 2, 1, 0)
        );
        let queued = scheduler.state().borrow().history.clone();
        assert_eq!(queued.len(), 2);
        let mut ids = Vec::new();
        for (i, amplitude) in [0.25, 0.5].into_iter().enumerate() {
            let row = &snap.recent_results[i];
            assert_eq!(
                row.event.platform_event_id.as_deref(),
                Some(format!("synthetic-{}", i + 1).as_str())
            );
            assert_eq!(row.event.kind, EventKind::Danmaku);
            let LiveEventOutcome::Enqueued { job_id } = row.outcome else {
                panic!(
                    "expected enqueued for exact tagged input: {:?}",
                    row.outcome
                );
            };
            let job = job_notices.try_recv().unwrap();
            assert_eq!(
                (job.id, job.origin, job.from_binding),
                (job_id, JobOrigin::Live, i == 0)
            );
            assert_eq!(job.event, row.event);
            assert_eq!(job.text, TEXTS[i]);
            assert_eq!(job.voice_id, VOICES[i]);
            assert_eq!(queued[i].id, job_id);
            assert_eq!(queued[i].state, JobState::Played);
            let pcm = samples
                .remove(&job_id)
                .expect("actual played samples for this job");
            assert_eq!(pcm, vec![amplitude; FRAMES]);
            ids.push(job_id);
        }
        assert!(ids[0] < ids[1]);
        assert!(samples.is_empty() && job_notices.try_recv().is_err());
        assert_eq!(
            snap.recent_results[2].event.platform_event_id.as_deref(),
            Some("synthetic-3")
        );
        assert_eq!(snap.recent_results[2].outcome, LiveEventOutcome::Filtered);
        let history = feed.history_stats();
        assert_eq!(history.messages, 3);
        assert_eq!(
            feed.history_page(&history.session_id, None, 3, None)
                .unwrap()
                .items[1]
                .event,
            snap.recent_results[1].event
        );
        feed.stop().await.unwrap();
        assert!(!feed.snapshot().running);
        scheduler.stop_all().await.unwrap();
    })
    .await;
    completed.expect("bounded normalized event → rule → queue → playback acceptance timed out");
}
