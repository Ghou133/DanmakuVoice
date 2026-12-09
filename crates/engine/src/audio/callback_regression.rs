//! Invoke the same fill routine as the CPAL f32 output callback, exclusively
//! against an in-memory device queue. This does not open an audio endpoint,
//! call WASAPI ReleaseBuffer, or establish that a listener heard anything.
//! Neither reusing a running stream nor dropping/reopening it is tested here:
//! buffers already submitted to the host are outside this ownership boundary.
use super::*;
use std::cell::Cell;

#[tokio::test]
async fn callback_spanning_reactivation_credits_only_the_new_cue() {
    // Same external ID covers a format fallback; a new ID covers skip/next.
    for next_job in [17, 23] {
        let writer = test_writer(1_000, 1, 8);
        let token = CancellationToken::new();
        writer.activate_for(17, &token).unwrap();
        writer
            .push_interleaved(17, &[0.25, -0.25], &token)
            .await
            .unwrap();
        let first = Cell::new(true);
        let mut data = [9.0; 3];
        fill(&mut data, &writer.shared, |sample| {
            if first.replace(false) {
                // The callback already owns the first old frame. Reproduce a
                // switch before it accounts the block, without timing sleeps.
                writer.activate_for(next_job, &token).unwrap();
                futures_util::FutureExt::now_or_never(writer.push_interleaved(
                    next_job,
                    &[-0.75],
                    &token,
                ))
                .expect("empty ring accepts synchronously")
                .unwrap();
            }
            sample
        });
        assert_eq!(data, [0.25, -0.75, 0.0]);
        assert_eq!(
            writer.progress(),
            OutputProgress {
                job_id: next_job,
                played_ms: 1,
                queued_ms: 0,
            }
        );
        assert_eq!(
            writer.render_test_frames(2),
            [0.0; 2],
            "no stolen or replayed cue"
        );
    }
}

#[tokio::test]
async fn held_backpressured_cue_never_renders_after_revoke_and_queue_reuse() {
    let writer = test_writer(1_000, 2, 2);
    let old = CancellationToken::new();
    writer.activate_for(1, &old).unwrap();
    let mut held = Box::pin(writer.push_interleaved(1, &[0.25, -0.25, 0.5, -0.5], &old));
    assert!(
        futures_util::poll!(&mut held).is_pending(),
        "second frame must actually be backpressured"
    );
    assert_eq!(writer.render_test_frames(2), [0.25, -0.25]);
    old.cancel();
    writer.deactivate_if(1);
    let next = CancellationToken::new();
    writer.activate_for(2, &next).unwrap();
    writer
        .push_interleaved(2, &[-0.75, 0.75], &next)
        .await
        .unwrap();
    assert!(matches!(held.await, Err(AudioError::Cancelled)));
    assert_eq!(writer.render_test_frames(4), [-0.75, 0.75, 0.0, 0.0]);
    assert_eq!(writer.render_test_frames(2), [0.0; 2]);
    assert_eq!(writer.progress().played_ms, 1);
}

#[tokio::test]
async fn same_id_fallback_rejects_old_backpressured_block_even_with_live_token() {
    let writer = test_writer(1_000, 1, 1);
    let token = CancellationToken::new();
    writer.activate_for(9, &token).unwrap();
    let mut old = Box::pin(writer.push_interleaved(9, &[0.125, -0.125], &token));
    assert!(futures_util::poll!(&mut old).is_pending());
    assert_eq!(
        writer.progress().queued_ms,
        1,
        "publish before backpressure"
    );
    // A fallback can reuse both the public job ID and non-cancelled token.
    writer.activate_for(9, &token).unwrap();
    writer.push_interleaved(9, &[0.75], &token).await.unwrap();
    assert_eq!(writer.render_test_frames(1), [0.75]);
    assert!(matches!(old.await, Err(AudioError::Cancelled)));
    assert_eq!(writer.render_test_frames(1), [0.0]);
    assert_eq!(
        writer.progress(),
        OutputProgress {
            job_id: 9,
            played_ms: 1,
            queued_ms: 0
        }
    );
}

#[tokio::test]
async fn old_frame_and_late_push_count_do_not_leak_to_same_id_fallback() {
    let writer = test_writer(1_000, 1, 4);
    let token = CancellationToken::new();
    writer.activate_for(12, &token).unwrap();
    let stale = writer.shared.generation.load(Ordering::Acquire);
    let mut pending = PendingPushCount {
        shared: &writer.shared,
        generation: stale,
        samples: 1,
    };
    writer.activate_for(12, &token).unwrap();
    // The old producer passed its authority check and was preempted before
    // either the queue push or its accounting reached the shared state.
    let mut values = [0.0; MAX_FRAME_CHANNELS];
    values[0] = -0.5;
    writer
        .shared
        .samples
        .push(TaggedFrame {
            generation: stale,
            values,
        })
        .unwrap();
    pending.flush();
    writer.push_interleaved(12, &[0.625], &token).await.unwrap();
    assert_eq!(
        writer.progress(),
        OutputProgress {
            job_id: 12,
            played_ms: 0,
            queued_ms: 1
        }
    );
    assert_eq!(writer.render_test_frames(3), [0.625, 0.0, 0.0]);
    assert_eq!(
        writer.progress(),
        OutputProgress {
            job_id: 12,
            played_ms: 1,
            queued_ms: 0
        }
    );
}

#[tokio::test]
async fn old_drain_and_stall_cannot_disconnect_same_id_replacement() {
    let writer = test_writer(1_000, 1, 1);
    let token = CancellationToken::new();
    writer.activate_for(12, &token).unwrap();
    let stale = writer.shared.generation.load(Ordering::Acquire);
    writer.push_interleaved(12, &[0.125], &token).await.unwrap();
    let mut old = Box::pin(writer.wait_until_drained_with_stall_timeout(
        12,
        &token,
        Duration::from_millis(20),
    ));
    assert!(futures_util::poll!(&mut old).is_pending());
    writer.activate_for(12, &token).unwrap();
    writer.push_interleaved(12, &[0.75], &token).await.unwrap();
    assert!(matches!(
        writer.stall_for_generation(stale, &token),
        AudioError::Cancelled
    ));
    assert!(matches!(old.await, Err(AudioError::Cancelled)));
    assert!(!writer.disconnected());
    assert_eq!(writer.render_test_frames(1), [0.75]);
}
