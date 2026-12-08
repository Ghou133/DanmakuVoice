//! Isolated queue-to-memory latency fixture (not a device/online TTS measurement).
//! Compiled only in a temporary clone by measure-pipeline.ps1.
use crate::{
    audio::test_writer,
    model::{LiveEvent, Provider, VoicePreset},
    playback::{PlaybackExecutor, PreparedPlayback},
    rules::RuleSet,
    scheduler::{self, JobOrigin, JobState},
    storage::{ConnectionSettings, DataStore, ServiceConnection},
    tts::test_http,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    time::{MissedTickBehavior, interval, sleep, timeout},
};

const INPUT_RATE: u32 = 24_000;
const FRAMES: usize = 2_880;
const PAIRS: usize = 9;
const WARMUP_PAIRS: usize = 2;
const RESAMPLED_CASES: usize = 5;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Boundary {
    Enqueued,
    RequestReceived,
    FirstBody,
    FirstPcm,
    FirstConsumption,
    SourceEof,
    PlaybackComplete,
}
const MARKS: usize = Boundary::PlaybackComplete as usize + 1;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathUsed {
    Native,
    Child,
}
struct Trace {
    begun: Instant,
    force_child: bool,
    marks: [Option<Instant>; MARKS],
    route: Option<PathUsed>,
}

// The fixture is single-threaded and runs one live event at a time, including
// the scheduler task, synthetic HTTP server and test memory callback.
thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(crate) fn mark(boundary: Boundary) {
    TRACE.with_borrow_mut(|active| {
        if let Some(trace) = active {
            trace.marks[boundary as usize].get_or_insert_with(Instant::now);
        }
    });
}

pub(crate) fn selected(route: PathUsed) {
    TRACE.with_borrow_mut(|active| {
        if let Some(trace) = active {
            assert!(
                trace.route.replace(route).is_none(),
                "unexpected additional route"
            );
        }
    });
}

pub(crate) fn allow_native() -> bool {
    TRACE.with_borrow(|active| !active.as_ref().is_some_and(|trace| trace.force_child))
}

fn wav() -> Vec<u8> {
    let n = (FRAMES * 2) as u32;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&INPUT_RATE.to_le_bytes());
    b.extend_from_slice(&(INPUT_RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&n.to_le_bytes());
    // Constant nonzero PCM distinguishes played samples from initialized zeros
    // without opening a speaker (including in the resampled control).
    for _ in 0..FRAMES {
        b.extend_from_slice(&8192_i16.to_le_bytes());
    }
    b
}

#[derive(Clone, Copy)]
enum Scenario {
    Native,
    MatchedChild,
    ResampledChild,
}
impl Scenario {
    fn output_rate(self) -> u32 {
        match self {
            Self::Native | Self::MatchedChild => INPUT_RATE,
            Self::ResampledChild => 48_000,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::MatchedChild => "matched_ffmpeg",
            Self::ResampledChild => "resampled_ffmpeg",
        }
    }
}

async fn once(exe: &Path, scenario: Scenario) -> [u128; MARKS] {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let setup = tempfile::tempdir().unwrap();
    let mut store = DataStore::open(setup.path()).unwrap();
    store
        .save_connection(&ServiceConnection {
            id: "loopback-tts".into(),
            name: "fixture only".into(),
            settings: ConnectionSettings::Dots {
                endpoint,
                timeout_secs: 5,
            },
            has_credential: false,
        })
        .unwrap();
    store
        .save_preset(&VoicePreset {
            id: "fixture".into(),
            name: "fixture only".into(),
            connection_id: "loopback-tts".into(),
            provider: Provider::Dots,
            voice_id: "fixture.wav".into(),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        })
        .unwrap();
    let mut rules = RuleSet {
        default_preset_id: Some("fixture".into()),
        ..RuleSet::default()
    };
    rules.templates.danmaku = "{message}".into();
    let preview = rules
        .preview(
            &LiveEvent::danmaku(1, Some(5), "fixture", "offline latency"),
            &store.presets().unwrap(),
            &[],
        )
        .unwrap();
    let prepared = PreparedPlayback::from_store(&store, &preview, None).unwrap();
    let rate = scenario.output_rate();
    let expected = FRAMES * (rate / INPUT_RATE) as usize;
    let writer = test_writer(rate, 1, expected * 2);
    let executor = PlaybackExecutor::new(writer.clone(), exe.to_owned()).unwrap();
    let handle = scheduler::spawn(Arc::new(executor));
    handle.start().await.unwrap();
    let mut updates = handle.state();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = test_http::read_request(&mut socket).await;
        assert!(request.starts_with(b"POST /tts/stream "));
        assert!(String::from_utf8_lossy(&request).contains("offline latency"));
        mark(Boundary::RequestReceived);
        sleep(Duration::from_millis(5)).await;
        let wav = wav();
        let split = 44 + (INPUT_RATE as usize / 20) * 2;
        test_http::chunked_start(&mut socket, "audio/wav").await;
        test_http::chunk(&mut socket, &wav[..split]).await;
        sleep(Duration::from_millis(25)).await;
        test_http::chunk(&mut socket, &wav[split..]).await;
        test_http::chunked_end(&mut socket).await;
        mark(Boundary::SourceEof);
    });

    TRACE.with_borrow_mut(|s| {
        assert!(
            s.replace(Trace {
                begun: Instant::now(),
                force_child: matches!(scenario, Scenario::MatchedChild),
                marks: [None; MARKS],
                route: None,
            })
            .is_none()
        );
    });
    let trial = async {
        let id = handle
            .submit_prepared(preview, JobOrigin::Live, prepared)
            .await
            .unwrap();
        let mut callback = interval(Duration::from_millis(5));
        callback.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut samples = Vec::with_capacity(expected);
        loop {
            // The real callback's in-memory test equivalent; zeros outside the
            // active output are underflow/padding, never part of this source.
            tokio::select! {
                _ = callback.tick() => {
                    let pcm = writer.render_test_frames(rate as usize / 200);
                    if pcm.iter().any(|sample| *sample != 0.0) {
                        mark(Boundary::FirstConsumption);
                    }
                    assert!(pcm.iter().all(|v| v.is_finite()));
                    samples.extend(pcm.into_iter().filter(|v| *v != 0.0));
                }
                update = updates.changed() => {
                    update.unwrap();
                    let record = updates.borrow_and_update().history.iter()
                        .find(|record| record.id == id).cloned();
                    if let Some(record) = record {
                        assert_eq!(record.state, JobState::Played, "{}", record.detail);
                        mark(Boundary::PlaybackComplete);
                        break;
                    }
                }
            }
        }
        assert_eq!(samples.len(), expected, "{}", scenario.label());
        match scenario {
            Scenario::ResampledChild => assert!(samples.iter().all(|&s| (s - 0.25).abs() < 0.01)),
            _ => assert!(samples.iter().all(|&s| s == 0.25)),
        }
        server.await.unwrap();
        handle.stop_all().await.unwrap();
    };
    timeout(Duration::from_secs(3), trial)
        .await
        .expect("headless latency trial timed out");

    let trace = TRACE.with_borrow_mut(|s| s.take().unwrap());
    let mark = trace
        .marks
        .map(|t| t.expect("instrumentation missed a boundary"));
    let stamp = |i: Boundary| mark[i as usize];
    assert_eq!(
        trace.route,
        Some(match scenario {
            Scenario::Native => PathUsed::Native,
            _ => PathUsed::Child,
        })
    );
    assert!(stamp(Boundary::Enqueued) <= stamp(Boundary::RequestReceived));
    assert!(stamp(Boundary::RequestReceived) <= stamp(Boundary::FirstBody));
    assert!(stamp(Boundary::FirstBody) <= stamp(Boundary::FirstPcm));
    assert!(stamp(Boundary::FirstPcm) <= stamp(Boundary::FirstConsumption));
    assert!(stamp(Boundary::FirstConsumption) <= stamp(Boundary::PlaybackComplete));
    // SourceEof is the server's last write, not the client decoder EOF; it may
    // precede or follow the first PCM callback depending on the route.
    mark.map(|instant| instant.duration_since(trace.begun).as_micros())
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_queue_to_memory_latency() {
    let ffmpeg = PathBuf::from(
        std::env::var_os("DANMAKUVOICE_TEST_FFMPEG")
            .expect("fixture runner must set the verified FFmpeg"),
    );
    assert!(ffmpeg.is_file());
    let cfg = [
        Scenario::Native,
        Scenario::MatchedChild,
        Scenario::ResampledChild,
    ];
    let mut results = [Vec::new(), Vec::new(), Vec::new()];
    timeout(Duration::from_secs(15), async {
        for i in 0..(PAIRS + WARMUP_PAIRS) {
            let cases = if i % 2 == 0 { [0, 1] } else { [1, 0] };
            for index in cases {
                let row = once(&ffmpeg, cfg[index]).await;
                if i >= WARMUP_PAIRS {
                    results[index].push(row);
                }
            }
        }
        for _ in 0..RESAMPLED_CASES {
            results[2].push(once(&ffmpeg, cfg[2]).await);
        }
    })
    .await
    .expect("latency fixture exceeded its whole-run budget");
    for (mode, rows) in cfg.into_iter().zip(results) {
        let label = mode.label();
        for (i, row) in rows.iter().enumerate() {
            println!("queue_to_memory_us {label} trial={} {row:?}", i + 1);
        }
        // Calculate interval distributions from per-trial gaps (not subtracting
        // percentiles). Index order: send→enqueue→request→body→PCM→consume.
        let m = |i: usize, start: Option<usize>| {
            let mut values: Vec<_> = rows
                .iter()
                .map(|r| r[i] - start.map_or(0, |j| r[j]))
                .collect();
            values.sort_unstable();
            (values[values.len() / 2], *values.last().unwrap())
        };
        println!(
            "queue_to_memory_us {label} n={} p50_max submit_enqueue={:?} enqueue_request={:?} request_body={:?} body_pcm={:?} pcm_consume={:?} submit_consume={:?}",
            rows.len(),
            m(Boundary::Enqueued as usize, None),
            m(
                Boundary::RequestReceived as usize,
                Some(Boundary::Enqueued as usize)
            ),
            m(
                Boundary::FirstBody as usize,
                Some(Boundary::RequestReceived as usize)
            ),
            m(
                Boundary::FirstPcm as usize,
                Some(Boundary::FirstBody as usize)
            ),
            m(
                Boundary::FirstConsumption as usize,
                Some(Boundary::FirstPcm as usize)
            ),
            m(Boundary::FirstConsumption as usize, None),
        );
    }
}
