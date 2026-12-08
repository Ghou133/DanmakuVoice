//! Standalone, isolated measurement injected only into the temporary test binary.
use crate::{audio, legacy_audio};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
    time::Instant,
};
use tokio_util::sync::CancellationToken;

thread_local! {
    static ALLOCS: Cell<Option<(usize,usize)>> = const { Cell::new(None) };
}
struct Meter;
// SAFETY: delegates every allocation and deallocation to System unchanged; a
// const-initialized non-allocating thread-local counter only observes sizes.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let _ = ALLOCS.try_with(|v| {
                if let Some((a, d)) = v.get() {
                    v.set(Some((a + layout.size(), d)))
                }
            });
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = ALLOCS.try_with(|v| {
            if let Some((a, d)) = v.get() {
                v.set(Some((a, d + layout.size())))
            }
        });
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Meter = Meter;

fn measure_alloc<T>(create: impl FnOnce() -> T) -> (usize, usize) {
    ALLOCS.with(|c| c.set(Some((0, 0))));
    let item = black_box(create());
    drop(black_box(item));
    ALLOCS.with(|c| c.replace(None).unwrap())
}

#[tokio::test]
async fn paired_frame_ring() {
    for c in [1_u16, 2, 6, 16] {
        let capacity = 96_000 * usize::from(c); // samples for two seconds at 48 kHz
        let (old, old_free) = measure_alloc(|| legacy_audio::test_writer(48_000, c, capacity));
        let (new, new_free) = measure_alloc(|| audio::test_writer(48_000, c, capacity));
        assert_eq!(old, old_free);
        assert_eq!(new, new_free);
        let (old_one, _) = measure_alloc(|| legacy_audio::test_writer(48_000, c, usize::from(c)));
        let (new_one, _) = measure_alloc(|| audio::test_writer(48_000, c, usize::from(c)));
        // Subtract the fixed control/Arc metadata, including the new enum's
        // alignment. Compare heap growth exactly, not just a lower bound.
        assert_eq!(
            (old - old_one) - (new - new_one),
            (96_000 - 1) * if c <= 2 { 56 } else { 0 }
        );
        if c <= 2 {
            assert!(new < old);
        }
        println!(
            "ring_alloc channels={c} frames=96000 old_alloc={old} old_free={old_free} new_alloc={new} new_free={new_free}"
        );

        let reference = legacy_audio::test_writer(48_000, c, capacity);
        let candidate = audio::test_writer(48_000, c, capacity);
        reference.activate(7);
        candidate.activate(7);
        let cancel = CancellationToken::new();
        let input: Vec<_> = (0..usize::from(c) * 480)
            .map(|i| (i % 125) as f32 / 128.0)
            .collect();
        let old_round = || async {
            let start = Instant::now();
            reference
                .push_interleaved(7, &input, &cancel)
                .await
                .unwrap();
            let output = reference.render_test_frames(input.len());
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(output, input);
            elapsed
        };
        let new_round = || async {
            let start = Instant::now();
            candidate
                .push_interleaved(7, &input, &cancel)
                .await
                .unwrap();
            let output = candidate.render_test_frames(input.len());
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(output, input);
            elapsed
        };
        let mut before = Vec::new();
        let mut after = Vec::new();
        for i in 0..103 {
            let (b, a) = if i % 2 == 0 {
                (old_round().await, new_round().await)
            } else {
                let a = new_round().await;
                (old_round().await, a)
            };
            if i >= 4 {
                before.push(b);
                after.push(a);
            }
        }
        before.sort_unstable();
        after.sort_unstable();
        println!(
            "ring_ns channels={c} frames=480 pairs=99 median_old={} median_new={} p95_old={} p95_new={}",
            before[49], after[49], before[94], after[94]
        );
    }
}
