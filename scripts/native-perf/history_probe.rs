// Appended only to a *temporary copy* of the engine in run_history.py.
// Uses real production history, no accounts, I/O, audio or live network.
#[cfg(test)]
mod offline_history_perf {
    use super::*;
    use std::hint::black_box;
    use std::time::Instant;

    fn private_bytes() -> Option<usize> {
        #[cfg(windows)]
        {
            #[repr(C)]
            #[derive(Default)]
            struct Counters {
                size: u32,
                faults: u32,
                peak_working_set: usize,
                working_set: usize,
                quota_peak_paged: usize,
                quota_paged: usize,
                quota_peak_nonpaged: usize,
                quota_nonpaged: usize,
                pagefile: usize,
                peak_pagefile: usize,
                private_usage: usize,
            }
            #[link(name = "psapi")]
            unsafe extern "system" {
                fn GetProcessMemoryInfo(process: isize, out: *mut Counters, size: u32) -> i32;
            }
            let size = std::mem::size_of::<Counters>() as u32;
            let mut out = Counters {
                size,
                ..Default::default()
            };
            // SAFETY: -1 is the documented current-process pseudo-handle; out is an
            // initialized PROCESS_MEMORY_COUNTERS_EX with the Windows x64 ABI/layout.
            let ok = unsafe { GetProcessMemoryInfo(-1, &mut out, size) };
            (ok != 0).then_some(out.private_usage)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    fn batch(rounds: usize, mut op: impl FnMut()) -> u64 {
        op();
        let start = Instant::now();
        for _ in 0..rounds {
            op();
        }
        start.elapsed().as_nanos() as u64 / rounds as u64
    }

    #[test]
    #[ignore = "explicit offline performance experiment; never a timing-based correctness gate"]
    fn synthetic_history() {
        let n: usize = std::env::var("DV_HISTORY_N").unwrap().parse().unwrap();
        let rounds: usize = std::env::var("DV_HISTORY_ROUNDS").unwrap().parse().unwrap();
        assert!((10_000..=1_000_000).contains(&n) && (1..=1_000).contains(&rounds));
        let history = LiveHistory::default();
        history.begin_room(7);
        let before_bytes = private_bytes();
        let start = Instant::now();
        for i in 0..n {
            let uid = if i == 0 { 42 } else { 100 + (i % 128) as u64 };
            let mut event = LiveEvent::danmaku(7, Some(uid), "synthetic", "测试 fixture");
            event.observed_at_ms = i as u64;
            history.push(event);
        }
        let ingest_ns = start.elapsed().as_nanos() as u64;
        let after_bytes = private_bytes();
        let stats = history.stats();
        assert_eq!((stats.messages, stats.unique_viewers), (n as u64, 129));
        let case = |viewer: Option<&str>, count, latest| {
            let page = history.page(&stats.session_id, None, 32, viewer).unwrap();
            assert_eq!(page.viewer_messages, count);
            assert_eq!(page.items.first().map(|v| v.sequence), latest);
            black_box(page);
        };
        let all_ns = batch(rounds, || case(None, None, Some(n as u64)));
        let sparse_ns = batch(rounds, || case(Some("uid:42"), Some(1), Some(1)));
        let absent_ns = batch(rounds, || case(Some("uid:43"), Some(0), None));
        let since_ns = batch(rounds, || {
            assert_eq!(black_box(history.unique_viewers_since(n as u64 - 2)), 2);
        });
        println!(
            "DV_HISTORY_JSON {}",
            serde_json::json!({
                "events": n, "query_repetitions": rounds, "ingest_including_fixture_ns": ingest_ns,
                "full_page_mean_ns": all_ns, "rare_viewer_page_mean_ns": sparse_ns,
                "absent_viewer_page_mean_ns": absent_ns, "cutoff_distinct_mean_ns": since_ns,
                "process_private_bytes_empty": before_bytes, "process_private_bytes_full": after_bytes,
            })
        );
    }
}
