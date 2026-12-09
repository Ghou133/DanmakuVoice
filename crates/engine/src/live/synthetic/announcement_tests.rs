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
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;

const RATE: u32 = 24_000;
const FRAMES: usize = 480;
const TEXTS: [&str; 2] = ["播报：合成样例 1", "播报：合成样例 2"];
const VOICES: [&str; 2] = ["qa-bound", "qa-default"];
const TEST_LIMIT: Duration = Duration::from_secs(8);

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
    pcm_wave([sample; FRAMES])
}

fn pcm_wave(samples: [i16; FRAMES]) -> Vec<u8> {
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
    for sample in samples {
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
        real: PlaybackExecutor::new(writer.clone(), never_spawn.path()).unwrap(),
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

fn marker(amplitude: i16) -> [i16; FRAMES] {
    // Signed repeating pattern exposes truncation, shifted frame offsets and
    // stale cue leakage, not merely the existence of some nonzero output.
    std::array::from_fn(|i| {
        let a = amplitude - (i % 7) as i16;
        if (i / 11).is_multiple_of(2) { a } else { -a }
    })
}

async fn accept_health(listener: &TcpListener) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let request = test_http::read_request(&mut socket).await;
    assert!(request.starts_with(b"GET /health HTTP/1.1\r\n"));
    test_http::json_response(
        &mut socket,
        "200 OK",
        r#"{"status":"ok","ready":true,"needs_restart":false,"model_loaded":true,"stream_requests":0}"#,
    )
    .await;
}

async fn accept_speech(listener: &TcpListener, text: &str, voice: &str) -> TcpStream {
    let (mut socket, _) = listener.accept().await.unwrap();
    let request = test_http::read_request(&mut socket).await;
    assert!(request.starts_with(b"POST /tts/stream HTTP/1.1\r\n"));
    let start = request.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
    let body: Value = serde_json::from_slice(&request[start..]).unwrap();
    assert_eq!(body["text"], text);
    assert_eq!(body["voice"], format!("{voice}.wav"));
    socket
}

async fn wait_for_queued(writer: &crate::audio::AudioWriter, frames: usize) {
    while writer.queued_samples() < frames {
        sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(writer.queued_samples(), frames);
}

async fn finish_records(
    handle: &scheduler::SchedulerHandle,
    count: usize,
) -> Vec<scheduler::JobRecord> {
    let mut state = handle.state();
    let done = state
        .wait_for(|snap| snap.history.len() >= count)
        .await
        .unwrap();
    assert_eq!(done.history.len(), count);
    assert!(done.current.is_none() && done.pending.is_empty());
    done.history.clone()
}

fn assert_memory_pcm(writer: &crate::audio::AudioWriter, cue: [i16; FRAMES]) {
    let rendered = writer.render_test_frames(FRAMES + 20);
    let expected = cue.map(|value| f32::from(value) / 32768.0);
    assert_eq!(rendered[..FRAMES], expected);
    assert_eq!(rendered[FRAMES..], [0.0; 20]);
}

#[tokio::test(flavor = "current_thread")]
async fn live_bound_failure_before_pcm_reuses_job_for_exact_default_cue() {
    timeout(TEST_LIMIT, async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let fallback = marker(16_384);
        let server = tokio::spawn(async move {
            accept_health(&listener).await;
            let mut selected = accept_speech(&listener, TEXTS[0], VOICES[0]).await;
            test_http::json_response(&mut selected, "503 Service Unavailable", "{}").await;
            drop(selected);

            accept_health(&listener).await;
            let mut default = accept_speech(&listener, TEXTS[0], VOICES[1]).await;
            test_http::chunked_start(&mut default, "audio/wav").await;
            let wav = pcm_wave(fallback);
            // Separate header from complete PCM on purpose, as a local server
            // may split a connection's frames across multiple chunks.
            test_http::chunk(&mut default, &wav[..44]).await;
            test_http::chunk(&mut default, &wav[44..]).await;
            test_http::chunked_end(&mut default).await;
        });

        let writer = test_writer(RATE, 1, FRAMES * 2);
        let ffmpeg_sentinel = tempfile::NamedTempFile::new().unwrap();
        let executor = PlaybackExecutor::new(writer.clone(), ffmpeg_sentinel.path()).unwrap();
        let (observed, mut jobs) = mpsc::channel(2);
        let handle = scheduler::spawn(Arc::new(ObserveExecutor {
            real: executor,
            observed,
        }));
        handle.start().await.unwrap();
        let mut feed = SyntheticFeed::start_for_announcements(handle.clone(), |store| {
            settings(store, format!("http://{address}"))
        })
        .unwrap();

        assert_eq!(
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
                .await
                .unwrap(),
            1
        );
        let job = jobs.recv().await.unwrap();
        assert_eq!(job.origin, JobOrigin::Live);
        assert!(job.from_binding);
        assert_eq!(job.voice_id, VOICES[0]);
        wait_for_queued(&writer, FRAMES).await;
        assert_eq!(
            writer.progress().job_id,
            job.id,
            "fallback must keep the live job ID"
        );
        assert_memory_pcm(&writer, fallback);
        let history = finish_records(&handle, 1).await;
        assert_eq!(
            (history[0].id, &history[0].state),
            (job.id, &JobState::Played)
        );
        assert!(history[0].detail.contains("合成失败（尚未播放语音）"));
        assert!(history[0].detail.contains("临时使用默认 dots.tts"));
        assert_eq!(writer.render_test_frames(20), [0.0; 20]);
        assert!(
            jobs.try_recv().is_err(),
            "fallback must not submit a second job"
        );
        let live = feed.snapshot();
        assert_eq!((live.received, live.enqueued), (1, 1));
        assert_eq!(
            live.recent_results[0].outcome,
            LiveEventOutcome::Enqueued { job_id: job.id }
        );
        server.await.unwrap();
        feed.stop().await.unwrap();
        handle.stop_all().await.unwrap();
    })
    .await
    .expect("whole live fallback path exceeded test budget");
}

#[tokio::test(flavor = "current_thread")]
async fn stopping_held_live_cue_renders_only_the_replacement() {
    const PREFIX: usize = 120;
    timeout(TEST_LIMIT, async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (send_old_suffix, hold_old_suffix) = oneshot::channel();
        let held = marker(8192);
        let replacement = marker(16384);
        let server = tokio::spawn(async move {
            // A bound voice is active before skip, not a fixture that
            // short-circuited production readiness or synthesis.
            accept_health(&listener).await;
            let mut first = accept_speech(&listener, TEXTS[0], VOICES[0]).await;
            test_http::chunked_start(&mut first, "audio/wav").await;
            let old_wave = pcm_wave(held);
            const CUT: usize = 44 + PREFIX * 2;
            test_http::chunk(&mut first, &old_wave[..CUT]).await;
            // Keep the first socket open, with its tail withheld, while the
            // scheduler owns/starts the second real playback job.
            let mut second = accept_speech(&listener, TEXTS[1], VOICES[1]).await;
            test_http::chunked_start(&mut second, "audio/wav").await;
            test_http::chunk(&mut second, &pcm_wave(replacement)).await;
            test_http::chunked_end(&mut second).await;
            hold_old_suffix.await.unwrap();

            // The canceled HTTP client is allowed to have closed its socket.
            // An attempted late chunk, not delivery to that peer, is evidence.
            let suffix = &old_wave[CUT..];
            let mut chunk = format!("{:X}\r\n", suffix.len()).into_bytes();
            chunk.extend_from_slice(suffix);
            chunk.extend_from_slice(b"\r\n0\r\n\r\n");
            let _ = first.write_all(&chunk).await;
        });

        let writer = test_writer(RATE, 1, FRAMES * 2);
        let ffmpeg_sentinel = tempfile::NamedTempFile::new().unwrap();
        let executor = PlaybackExecutor::new(writer.clone(), ffmpeg_sentinel.path()).unwrap();
        let (observed, mut jobs) = mpsc::channel(3);
        let handle = scheduler::spawn(Arc::new(ObserveExecutor {
            real: executor,
            observed,
        }));
        handle.start().await.unwrap();
        let mut feed = SyntheticFeed::start_for_announcements(handle.clone(), |store| {
            settings(store, format!("http://{address}"))
        })
        .unwrap();

        assert_eq!(
            feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
                .await
                .unwrap(),
            1
        );
        let revoked = jobs.recv().await.unwrap();
        wait_for_queued(&writer, PREFIX).await;
        assert_eq!(writer.progress().job_id, revoked.id);
        assert_eq!(
            writer.progress().played_ms,
            0,
            "old cue must be queued, not rendered"
        );
        assert_eq!(writer.progress().queued_ms, 5);
        handle.stop_origin(JobOrigin::Live).await.unwrap();
        let stopped = finish_records(&handle, 1).await;
        assert_eq!(
            (stopped[0].id, stopped[0].state),
            (revoked.id, JobState::Stopped)
        );
        assert!(handle.state().borrow().accepting);
        assert_eq!(writer.progress().job_id, 0);
        assert_eq!(
            writer.render_test_frames(PREFIX),
            vec![0.0; PREFIX],
            "already queued PCM must be silent before any replacement activation"
        );
        assert_eq!(
            feed.submit(SyntheticViewer::B, SyntheticKind::Chat)
                .await
                .unwrap(),
            2
        );
        let successor = jobs.recv().await.unwrap();
        assert_ne!(successor.id, revoked.id);
        wait_for_queued(&writer, FRAMES).await;
        assert_eq!(writer.progress().job_id, successor.id);
        send_old_suffix.send(()).unwrap();
        server.await.unwrap();

        // This is the real callback's fill routine into memory. There is no
        // host/driver padding here, and no claim about sound already submitted
        // to WASAPI, device output, or a listener actually hearing a cue.
        assert_memory_pcm(&writer, replacement);
        let history = finish_records(&handle, 2).await;
        assert_eq!(
            (history[0].id, &history[0].state),
            (revoked.id, &JobState::Stopped)
        );
        assert_eq!(
            (history[1].id, &history[1].state),
            (successor.id, &JobState::Played)
        );
        assert_eq!(writer.render_test_frames(20), [0.0; 20]);
        assert!(jobs.try_recv().is_err());
        let live = feed.snapshot();
        assert_eq!((live.received, live.enqueued), (2, 2));
        assert_eq!(
            live.recent_results[0].outcome,
            LiveEventOutcome::Enqueued { job_id: revoked.id }
        );
        assert_eq!(
            live.recent_results[1].outcome,
            LiveEventOutcome::Enqueued {
                job_id: successor.id
            }
        );
        feed.stop().await.unwrap();
        handle.stop_all().await.unwrap();
    })
    .await
    .expect("whole held live cancellation path exceeded test budget");
}

#[tokio::test(flavor = "current_thread")]
async fn terminal_room_ingress_revokes_buffered_live_pcm_and_keeps_the_audition() {
    use crate::{live::LiveController, playback::PreparedPlayback, rules::RulePreview};

    timeout(TEST_LIMIT, async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        const TEXTS: [&str; 2] = ["live-held", "audition-kept"];
        let audition_wave = marker(16_384);
        let release = CancellationToken::new();
        let server_release = release.clone();
        let server = tokio::spawn(async move {
            // Both plans are already frozen; no readiness or real service call.
            let mut live = accept_speech(&listener, TEXTS[0], VOICES[1]).await;
            test_http::chunked_start(&mut live, "audio/wav").await;
            test_http::chunk(&mut live, &pcm_wave(marker(8_192))).await;
            // Leave live open during the next request. This fixture exercises
            // cancellation while the provider has not said it is finished.
            let mut audition = accept_speech(&listener, TEXTS[1], VOICES[1]).await;
            test_http::chunked_start(&mut audition, "audio/wav").await;
            test_http::chunk(&mut audition, &pcm_wave(audition_wave)).await;
            test_http::chunked_end(&mut audition).await;
            server_release.cancelled().await;
            drop(live);
        });

        let writer = test_writer(RATE, 1, FRAMES * 2);
        let never_spawn = tempfile::NamedTempFile::new().unwrap();
        let handle = scheduler::spawn(Arc::new(
            PlaybackExecutor::new(writer.clone(), never_spawn.path()).unwrap(),
        ));
        handle.start().await.unwrap();
        let controller = LiveController::with_playback(None, Some(handle.clone()), None).unwrap();
        let (transport, ingress) = mpsc::channel(1);
        *controller.running.lock().await = Some(controller.spawn_worker(42, ingress, true));
        let mut state = controller.subscribe();

        let dir = tempfile::tempdir().unwrap();
        let mut store = DataStore::open(dir.path()).unwrap();
        settings(&mut store, endpoint).unwrap();
        let preset = store
            .presets()
            .unwrap()
            .into_iter()
            .find(|p| p.id == VOICES[1])
            .unwrap();
        let submit = |text, origin| {
            let preview = RulePreview::voice_audition(preset.clone(), text).unwrap();
            let plan = PreparedPlayback::from_store(&store, &preview, None).unwrap();
            handle.submit_prepared(preview, origin, plan)
        };
        let held = submit(TEXTS[0], JobOrigin::Live).await.unwrap();
        wait_for_queued(&writer, FRAMES).await;
        assert_eq!(writer.progress().job_id, held);
        let audition = submit(TEXTS[1], JobOrigin::Audition).await.unwrap();

        // No explicit controller or scheduler Stop: ingress closure must run
        // the origin-scoped cleanup before publishing the terminal snapshot.
        drop(transport);
        assert_eq!(
            state.wait_for(|s| !s.running).await.unwrap().room_state,
            RoomState::Stopped
        );
        {
            let updates = handle.state();
            let terminal = updates.borrow();
            assert_eq!(
                (terminal.history[0].id, terminal.history[0].state),
                (held, JobState::Stopped)
            );
            assert_eq!(terminal.current.as_ref().map(|j| j.id), Some(audition));
            assert!(terminal.accepting);
        }
        wait_for_queued(&writer, FRAMES).await;
        assert_eq!(writer.progress().job_id, audition);
        assert_memory_pcm(&writer, audition_wave);
        let history = finish_records(&handle, 2).await;
        assert_eq!(
            (history[1].id, history[1].state),
            (audition, JobState::Played)
        );
        release.cancel();
        server.await.unwrap();
        controller.stop().await.unwrap();
        handle.stop_all().await.unwrap();
    })
    .await
    .expect("terminal ingress must revoke live PCM without waiting for the provider");
}

#[tokio::test(flavor = "current_thread")]
async fn live_stop_preserves_playing_and_queued_auditions_frame_for_frame() {
    use crate::{playback::PreparedPlayback, rules::RulePreview};

    timeout(TEST_LIMIT, async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        const TEXT: [&str; 2] = ["audition-one", "audition-two"];
        let cues = [marker(8192), marker(16384)];
        let server = tokio::spawn(async move {
            // Any accidentally started live job would send a health check or
            // a speech request with different text, not either audition.
            for (text, cue) in TEXT.into_iter().zip(cues) {
                let mut socket = accept_speech(&listener, text, VOICES[1]).await;
                test_http::chunked_start(&mut socket, "audio/wav").await;
                test_http::chunk(&mut socket, &pcm_wave(cue)).await;
                test_http::chunked_end(&mut socket).await;
            }
        });
        let writer = test_writer(RATE, 1, FRAMES * 2);
        let never_spawn = tempfile::NamedTempFile::new().unwrap();
        let handle = scheduler::spawn(Arc::new(
            PlaybackExecutor::new(writer.clone(), never_spawn.path()).unwrap(),
        ));
        handle.start().await.unwrap();
        let mut auditions = Vec::new();
        let mut feed = SyntheticFeed::start_for_announcements(handle.clone(), |store| {
            settings(store, format!("http://{address}"))?;
            let preset = store
                .presets()?
                .into_iter()
                .find(|v| v.id == VOICES[1])
                .unwrap();
            for text in TEXT {
                let preview = RulePreview::voice_audition(preset.clone(), text).unwrap();
                let plan = PreparedPlayback::from_store(store, &preview, None).unwrap();
                auditions.push((preview, plan));
            }
            Ok(())
        })
        .unwrap();
        let mut state = handle.state();
        let mut plans = auditions.into_iter();
        let (preview, plan) = plans.next().unwrap();
        let playing = handle
            .submit_prepared(preview, JobOrigin::Audition, plan)
            .await
            .unwrap();
        wait_for_queued(&writer, FRAMES).await;
        const CONSUMED: usize = FRAMES / 4;
        let first = cues[0].map(|v| f32::from(v) / 32768.0);
        assert_eq!(writer.render_test_frames(CONSUMED), first[..CONSUMED]);
        // Put one live job on each side of the second audition. Wait for the
        // worker's scheduler admission, not merely the synthetic input send.
        feed.submit(SyntheticViewer::A, SyntheticKind::Chat)
            .await
            .unwrap();
        let before = state
            .wait_for(|s| s.pending.len() == 1)
            .await
            .unwrap()
            .pending[0]
            .id;
        let (preview, plan) = plans.next().unwrap();
        let queued = handle
            .submit_prepared(preview, JobOrigin::Audition, plan)
            .await
            .unwrap();
        feed.submit(SyntheticViewer::B, SyntheticKind::Chat)
            .await
            .unwrap();
        let after = {
            let ready = state.wait_for(|s| s.pending.len() == 3).await.unwrap();
            assert_eq!(ready.current.as_ref().unwrap().id, playing);
            assert_eq!(ready.pending[0].id, before);
            assert_eq!(ready.pending[1].id, queued);
            ready.pending[2].id
        };

        // The exact origin-stop routine used by the live controller.
        crate::live::stop_live_jobs(Some(&handle)).await.unwrap();
        {
            let stopped = state.borrow();
            assert!(stopped.accepting);
            assert_eq!(stopped.current.as_ref().map(|j| j.id), Some(playing));
            assert_eq!(
                stopped.pending.iter().map(|j| j.id).collect::<Vec<_>>(),
                [queued]
            );
            assert_eq!(
                stopped
                    .history
                    .iter()
                    .map(|r| (r.id, r.state))
                    .collect::<Vec<_>>(),
                [(before, JobState::Stopped), (after, JobState::Stopped)]
            );
        }
        // Check the remaining suffix at its original sample offset, without
        // giving the executor time to replace a cleared buffer.
        assert_eq!(writer.progress().job_id, playing);
        assert_eq!(
            writer.render_test_frames(FRAMES - CONSUMED),
            first[CONSUMED..]
        );
        wait_for_queued(&writer, FRAMES).await;
        assert_eq!(writer.progress().job_id, queued);
        assert_memory_pcm(&writer, cues[1]);
        server.await.unwrap();
        let done = finish_records(&handle, 4).await;
        assert_eq!((done[2].id, done[2].state), (playing, JobState::Played));
        assert_eq!((done[3].id, done[3].state), (queued, JobState::Played));
        assert_eq!(writer.render_test_frames(20), [0.0; 20]);
        feed.stop().await.unwrap();
        handle.stop_all().await.unwrap();
    })
    .await
    .expect("mixed-origin playback did not finish within test budget");
}
