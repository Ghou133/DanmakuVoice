//! Test-only Windows regression. The installed executable is never run.
use crate::{
    audio::{AudioError, AudioWriter, test_writer},
    ffmpeg::{DecodeError, TtsPlayback, play_tts},
    tts::{AudioEncoding, MAX_CHUNK_BYTES, send_bytes, spawn_stream},
};
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::oneshot,
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

const CYCLES: u64 = 12;
const OUTPUT_RATE: u32 = 48_000;
const RING_FRAMES: usize = 512;
const CANCEL_RATE: u32 = 24_000;

// Single-threaded fixture. These are independent wait-only handles to our
// exact children, not a global process scan or a later PID string match.
thread_local! {
    static CHILDREN: RefCell<Vec<OwnedHandle>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn decoder_started(pid: u32) {
    // SAFETY: the decoder just spawned in this process and is still owned by
    // the caller. OpenProcess returns a dedicated wait-only handle or null.
    let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(!h.is_null(), "cannot observe own FFmpeg child");
    // SAFETY: success grants ownership of the newly opened handle.
    CHILDREN.with_borrow_mut(|children| children.push(unsafe { OwnedHandle::from_raw_handle(h) }));
}

fn take_children() -> Vec<OwnedHandle> {
    CHILDREN.with_borrow_mut(std::mem::take)
}

fn process_state(handle: &OwnedHandle) -> u32 {
    // SAFETY: handle stays live, with SYNCHRONIZE access; zero timeout never blocks.
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }
}

struct ProducerLifetime(Option<oneshot::Sender<()>>);
impl Drop for ProducerLifetime {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

async fn cancel_full_ring(decoder: &Path, writer: &AudioWriter, id: u64) -> u128 {
    writer.activate(id);
    let cancel = CancellationToken::new();
    let transport_full = Arc::new(AtomicBool::new(false));
    let detected_full = transport_full.clone();
    let (released, producer_dropped) = oneshot::channel();
    let stop_notice = ProducerLifetime(Some(released));
    let stream = spawn_stream(
        AudioEncoding::PcmS16Le {
            sample_rate: CANCEL_RATE,
            channels: 1,
        },
        &cancel,
        move |tx, child_token| async move {
            let _on_drop = stop_notice;
            // Reuse one block; there is no unbounded synthesis or storage.
            // 0x6000 PCM is intentionally different from the recovery clip.
            let mut block = [0u8; MAX_CHUNK_BYTES];
            for value in block.chunks_exact_mut(2) {
                value[1] = 0x60;
            }
            loop {
                if tx.capacity() == 0 {
                    detected_full.store(true, Ordering::Release);
                }
                if !send_bytes(&tx, &child_token, &block).await {
                    break;
                }
            }
            Ok(())
        },
    );
    let job_writer = writer.clone();
    let token = cancel.clone();
    let decoder = decoder.to_owned();
    let task = tokio::spawn(async move {
        let marker = AtomicBool::new(false);
        play_tts(
            &decoder,
            stream,
            &job_writer,
            id,
            TtsPlayback {
                speed: 1.0,
                voice_volume: 1.0,
                speech_progress: &marker,
            },
            &token,
        )
        .await
    });
    timeout(Duration::from_secs(2), async {
        while writer.queued_samples() != RING_FRAMES || !transport_full.load(Ordering::Acquire) {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("did not backpressure both bounded transport and PCM queues");
    assert!(!task.is_finished());
    let children = take_children();
    assert_eq!(children.len(), 1);
    assert_eq!(
        process_state(&children[0]),
        WAIT_TIMEOUT,
        "unbounded source reached EOF"
    );

    let start = Instant::now();
    cancel.cancel();
    let result = timeout(Duration::from_secs(2), task)
        .await
        .expect("cancel did not complete")
        .unwrap();
    assert!(matches!(
        result,
        Err(DecodeError::Cancelled | DecodeError::Output(AudioError::Cancelled))
    ));
    timeout(Duration::from_secs(1), producer_dropped)
        .await
        .expect("cancelled producer stays alive")
        .unwrap();
    assert_eq!(
        process_state(&children[0]),
        WAIT_OBJECT_0,
        "cancel left FFmpeg running"
    );
    let elapsed = start.elapsed().as_micros();

    writer.deactivate_if(id);
    let out = writer.render_test_frames(RING_FRAMES);
    assert!(
        out.iter().all(|&s| s == 0.0),
        "cancelled value was rendered"
    );
    assert_eq!(writer.queued_samples(), 0);
    assert!(
        !writer.disconnected(),
        "normal cancellation poisoned writer"
    );
    elapsed
}

async fn finish_next_clip(decoder: &Path, writer: &AudioWriter, id: u64, use_child: bool) -> usize {
    writer.activate(id);
    let source_rate = if use_child { CANCEL_RATE } else { OUTPUT_RATE };
    let frames = source_rate as usize / 20; // 50 ms real clip, memory sink only.
    let expected = OUTPUT_RATE as usize / 20;
    let mut bytes = vec![0u8; frames * 2];
    for sample in bytes.chunks_exact_mut(2) {
        sample[1] = 0x20;
    }
    let cancel = CancellationToken::new();
    let stream = spawn_stream(
        AudioEncoding::PcmS16Le {
            sample_rate: source_rate,
            channels: 1,
        },
        &cancel,
        move |tx, child_token| async move {
            assert!(send_bytes(&tx, &child_token, &bytes).await);
            Ok(())
        },
    );
    let marker = AtomicBool::new(false);
    let play = play_tts(
        decoder,
        stream,
        writer,
        id,
        TtsPlayback {
            speed: 1.0,
            voice_volume: 1.0,
            speech_progress: &marker,
        },
        &cancel,
    );
    tokio::pin!(play);
    let mut output = Vec::with_capacity(expected);
    let result = timeout(Duration::from_secs(2), async {
        loop {
            tokio::select! {
                r = &mut play => break r,
                _ = sleep(Duration::from_millis(2)) => {
                    output.extend(writer.render_test_frames(RING_FRAMES).into_iter().filter(|v| *v != 0.0));
                }
            }
        }
    }).await.expect("writer did not recover after cancellation");
    result.unwrap();
    assert!(marker.load(Ordering::Acquire));
    assert_eq!(writer.queued_samples(), 0);
    assert_eq!(output.len(), expected);
    if use_child {
        // Allow only the tiny resampler rounding difference, never a stale 0.75.
        assert!(
            output
                .iter()
                .all(|v| v.is_finite() && (v - 0.25).abs() <= 0.01)
        );
    } else {
        assert!(output.iter().all(|v| *v == 0.25));
    }
    assert_eq!(writer.progress().job_id, id);
    assert_eq!(writer.progress().played_ms, 50);
    let children = take_children();
    assert_eq!(children.len(), usize::from(use_child));
    if let Some(child) = children.first() {
        assert_eq!(
            process_state(child),
            WAIT_OBJECT_0,
            "recovery FFmpeg still running"
        );
    }
    output.len()
}

#[tokio::test(flavor = "current_thread")]
async fn repeated_backpressured_decoder_cancellations_preserve_worker_and_writer() {
    let path = PathBuf::from(
        std::env::var_os("DANMAKUVOICE_TEST_FFMPEG").expect("runner must set bundled FFmpeg"),
    );
    assert!(path.is_file());
    let writer = test_writer(OUTPUT_RATE, 1, RING_FRAMES);
    let mut observed = Vec::new();
    timeout(Duration::from_secs(15), async {
        for i in 0..CYCLES {
            let old_id = 2 * i + 1;
            let us = cancel_full_ring(&path, &writer, old_id).await;
            let fallback = i % 2 == 0;
            let frames = finish_next_clip(&path, &writer, old_id + 1, fallback).await;
            println!("cancel_recovery cycle={} cancel_exit_and_producer_us={us} recovery_frames={frames} recovery_decoder={}", i + 1, if fallback { "ffmpeg" } else { "native" });
            observed.push(us);
        }
    }).await.expect("exceeded whole-run reliability cap");
    observed.sort_unstable();
    assert!(take_children().is_empty());
    println!(
        "cancel_recovery cycles={} cancelled_real_ffmpeg={} recovered_real_ffmpeg={} recovered_native={} max_cancel_exit_and_producer_us={}",
        CYCLES,
        CYCLES,
        CYCLES / 2,
        CYCLES / 2,
        observed.last().unwrap()
    );
}
