//! Injected only into a temporary benchmark build by measure.ps1.
//! Single-threaded runtime: identical input, no network, device or real credentials.
use crate::{
    audio::test_writer,
    ffmpeg, legacy_ffmpeg,
    tts::{AudioEncoding, send_bytes, spawn_stream},
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

async fn first_sample(exe: &Path, reference: bool) -> u128 {
    let cancel = CancellationToken::new();
    let writer = test_writer(44_100, 1, 8192);
    writer.activate(23);
    let progress = AtomicBool::new(false);
    let encoding = AudioEncoding::PcmS16Le {
        sample_rate: 44_100,
        channels: 1,
    };
    let mut input = Vec::new();
    for i in 0..4410i16 {
        input.extend_from_slice(&(i + 1).to_le_bytes());
    }
    let stream = spawn_stream(encoding, &cancel, move |sender, token| async move {
        send_bytes(&sender, &token, &input).await;
        Ok(())
    });
    let started = Instant::now();
    let playback = async {
        if reference {
            legacy_ffmpeg::play_tts(
                exe,
                stream,
                &writer,
                23,
                legacy_ffmpeg::TtsPlayback {
                    speed: 1.0,
                    voice_volume: 1.0,
                    speech_progress: &progress,
                },
                &cancel,
            )
            .await
            .unwrap();
        } else {
            ffmpeg::play_tts(
                exe,
                stream,
                &writer,
                23,
                ffmpeg::TtsPlayback {
                    speed: 1.0,
                    voice_volume: 1.0,
                    speech_progress: &progress,
                },
                &cancel,
            )
            .await
            .unwrap();
        }
    };
    let mut samples = Vec::new();
    let mut observed = None;
    let consumer = async {
        while samples.len() < 4410 {
            if progress.load(Ordering::Acquire) && observed.is_none() {
                observed = Some(started.elapsed().as_micros());
            }
            samples.extend(writer.take_test_samples());
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(playback, consumer);
    })
    .await
    .expect("synthetic PCM timed out");
    assert_eq!(samples.len(), 4410);
    for (i, v) in samples.into_iter().enumerate() {
        assert_eq!(v, ((i + 1) as f32) / 32768.0);
    }
    observed.unwrap()
}

#[tokio::test]
async fn paired_first_pcm() {
    let exe = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG").unwrap();
    let mut baseline = Vec::new();
    let mut candidate = Vec::new();
    for i in 0..34 {
        let (old, new) = if i % 2 == 0 {
            (
                first_sample(Path::new(&exe), true).await,
                first_sample(Path::new(&exe), false).await,
            )
        } else {
            let new = first_sample(Path::new(&exe), false).await;
            (first_sample(Path::new(&exe), true).await, new)
        };
        if i >= 3 {
            println!("pcm_us trial={} baseline={} candidate={}", i - 2, old, new);
            baseline.push(old);
            candidate.push(new);
        }
    }
    baseline.sort_unstable();
    candidate.sort_unstable();
    println!(
        "pcm_us n=31 median baseline={} candidate={} p95 baseline={} candidate={}",
        baseline[15], candidate[15], baseline[29], candidate[29]
    );
}
