//! Test-only fixtures injected into a temporary engine clone. No network but loopback.
use crate::{
    audio::{AudioWriter, test_writer},
    ffmpeg::{TtsPlayback, play_tts},
    model::{LiveEvent, Provider, VoiceBinding, VoicePreset},
    playback::{PlaybackExecutor, PreparedPlayback},
    rules::RuleSet,
    scheduler::{JobExecutor, JobOrigin, SpeechJob},
    storage::{ConnectionSettings, DataStore, ServiceConnection},
    tts::{AudioEncoding, send_bytes, spawn_stream, test_http},
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::time::{Duration, sleep, timeout};
use tokio_util::sync::CancellationToken;

fn decoder() -> PathBuf {
    let path = PathBuf::from(
        std::env::var_os("DANMAKUVOICE_TEST_FFMPEG").expect("fixture decoder required"),
    );
    assert!(path.is_file());
    path
}

async fn drain<T>(task: impl Future<Output = T>, writer: &AudioWriter) -> (T, Vec<f32>) {
    let mut samples = Vec::new();
    tokio::pin!(task);
    let result = timeout(Duration::from_secs(10), async {
        loop {
            tokio::select! {
                r = &mut task => break r,
                _ = sleep(Duration::from_millis(2)) => samples.extend(writer.take_test_samples()),
            }
        }
    })
    .await
    .expect("audio fixture timed out");
    samples.extend(writer.take_test_samples());
    (result, samples)
}

#[tokio::test]
async fn valid_fragmented_aac_reaches_memory_through_real_ffmpeg() {
    // Hand-built AAC-LC: ADTS mono at 44.1 kHz; one single-channel raw block
    // with no spectral bands (max_sfb=0), no optional tools and ID_END.
    // Encodes 1024 silent PCM frames. No encoder, service or foreign media.
    const FRAME: [u8; 11] = [
        0xff, 0xf1, 0x50, 0x40, 0x01, 0x7f, 0xfc, 0x00, 0xc8, 0x00, 0x07,
    ];
    let cancel = CancellationToken::new();
    let writer = test_writer(48_000, 2, 8_192);
    writer.activate(41);
    let stream = spawn_stream(AudioEncoding::AacAdts, &cancel, |tx, token| async move {
        for chunk in FRAME.repeat(20).chunks(3) {
            assert!(send_bytes(&tx, &token, chunk).await);
        }
        Ok(())
    });
    let progress = AtomicBool::new(false);
    let path = decoder();
    let (result, pcm) = drain(
        play_tts(
            &path,
            stream,
            &writer,
            41,
            TtsPlayback {
                speed: 1.0,
                voice_volume: 1.0,
                speech_progress: &progress,
            },
            &cancel,
        ),
        &writer,
    )
    .await;
    result.unwrap();
    assert!(progress.load(Ordering::Acquire));
    assert_eq!(pcm.len(), 22_292 * 2);
    assert!(pcm.iter().all(|v| *v == 0.0));
}

fn pcm_wav() -> Vec<u8> {
    const FRAMES: u32 = 2400;
    const RATE: u32 = 24_000;
    let mut r = Vec::with_capacity(44 + FRAMES as usize * 2);
    r.extend_from_slice(b"RIFF");
    r.extend_from_slice(&(36 + FRAMES * 2).to_le_bytes());
    r.extend_from_slice(b"WAVEfmt ");
    r.extend_from_slice(&16u32.to_le_bytes());
    r.extend_from_slice(&1u16.to_le_bytes());
    r.extend_from_slice(&1u16.to_le_bytes());
    r.extend_from_slice(&RATE.to_le_bytes());
    r.extend_from_slice(&(RATE * 2).to_le_bytes());
    r.extend_from_slice(&2u16.to_le_bytes());
    r.extend_from_slice(&16u16.to_le_bytes());
    r.extend_from_slice(b"data");
    r.extend_from_slice(&(FRAMES * 2).to_le_bytes());
    for i in 0..FRAMES {
        r.extend_from_slice(&(if i % 2 == 0 { 8192_i16 } else { -8192 }).to_le_bytes());
    }
    r
}

#[tokio::test]
async fn unavailable_dots_binding_switches_to_local_gpt_and_outputs_exact_pcm_once() {
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target_ep = format!("http://{}", target.local_addr().unwrap());
    let fallback_ep = format!("http://{}", fallback.local_addr().unwrap());
    let target_task = tokio::spawn(async move {
        let (mut socket, _) = target.accept().await.unwrap();
        assert!(
            test_http::read_request(&mut socket)
                .await
                .starts_with(b"GET /health ")
        );
        test_http::json_response(
            &mut socket, "503 Service Unavailable",
            r#"{"status":"error","ready":false,"needs_restart":false,"model_loaded":false,"stream_requests":0}"#,
        ).await;
        target
    });
    let fallback_task = tokio::spawn(async move {
        for expected in [
            b"GET /kinoko/status ".as_slice(),
            b"GET /openapi.json ",
            b"POST /tts ",
        ] {
            let (mut socket, _) = fallback.accept().await.unwrap();
            let received = test_http::read_request(&mut socket).await;
            assert!(received.starts_with(expected));
            if expected.starts_with(b"POST") {
                assert!(String::from_utf8_lossy(&received).contains("fixture output"));
                let wav = pcm_wav();
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    wav.len()
                );
                socket.write_all(header.as_bytes()).await.unwrap();
                socket.write_all(&wav[..47]).await.unwrap();
                socket.write_all(&wav[47..]).await.unwrap();
            } else if expected.starts_with(b"GET /openapi") {
                test_http::json_response(&mut socket, "200 OK", r#"{"paths":{"/tts":{"post":{}},"/set_gpt_weights":{"get":{}},"/set_sovits_weights":{"get":{}}}}"#).await;
            } else {
                test_http::json_response(&mut socket, "404 Not Found", "{}").await;
            }
        }
        fallback
    });

    let folder = tempfile::tempdir().unwrap();
    let mut store = DataStore::open(folder.path()).unwrap();
    for (id, provider, settings) in [
        (
            "target",
            Provider::Dots,
            ConnectionSettings::Dots {
                endpoint: target_ep,
                timeout_secs: 5,
            },
        ),
        (
            "default",
            Provider::GptSovits,
            ConnectionSettings::GptSovits {
                endpoint: fallback_ep,
                timeout_secs: 5,
            },
        ),
    ] {
        store
            .save_connection(&ServiceConnection {
                id: id.into(),
                name: id.into(),
                settings,
                has_credential: false,
            })
            .unwrap();
        store
            .save_preset(&VoicePreset {
                id: id.into(),
                name: id.into(),
                connection_id: id.into(),
                provider,
                voice_id: "fixture.wav".into(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            })
            .unwrap();
    }
    let binding = VoiceBinding {
        platform: "bilibili".into(),
        user_id: Some(5),
        user_name: None,
        legacy_user_name: None,
        preset_id: "target".into(),
        enabled: true,
    };
    let mut rules = RuleSet {
        default_preset_id: Some("default".into()),
        ..Default::default()
    };
    rules.templates.danmaku = "{message}".into();
    let preview = rules
        .preview(
            &LiveEvent::danmaku(1, Some(5), "fixture", "fixture output"),
            &store.presets().unwrap(),
            &[binding],
        )
        .unwrap();
    assert!(preview.voice_from_binding);
    let prepared = PreparedPlayback::from_store(&store, &preview, None).unwrap();
    let writer = test_writer(24_000, 1, 4096);
    let executor = PlaybackExecutor::new(writer.clone(), decoder()).unwrap();
    let speech = SpeechJob {
        id: 89,
        origin: JobOrigin::Live,
        preview,
        prepared: Some(prepared),
    };
    let (result, pcm) = drain(executor.execute(speech, CancellationToken::new()), &writer).await;
    let report = result.unwrap();
    assert!(
        report.detail.contains("dots.tts"),
        "missing source in {}",
        report.detail
    );
    assert!(
        report.detail.contains("GPT-SoVITS"),
        "missing replacement in {}",
        report.detail
    );
    assert_eq!(pcm.len(), 2400);
    assert!(
        pcm.iter()
            .enumerate()
            .all(|(i, v)| *v == if i % 2 == 0 { 0.25 } else { -0.25 })
    );

    // Reject any synthesis to the failed bound provider or duplicate retry
    // to the default; listeners stay open until the entire job completes.
    for (name, task) in [("bound", target_task), ("default", fallback_task)] {
        let listener = timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap();
        while let Ok(accepted) = timeout(Duration::from_millis(30), listener.accept()).await {
            let (mut socket, _) = accepted.unwrap();
            let not_more_http = timeout(
                Duration::from_millis(30),
                tokio::io::AsyncReadExt::read(&mut socket, &mut [0; 1]),
            )
            .await;
            assert!(
                !matches!(not_more_http, Ok(Ok(1))),
                "{name} received a duplicate HTTP request"
            );
        }
    }
}
