// Injected only into the temporary offline A/B test executable, never the application.
#[cfg(test)]
mod offline_history_perf {
    use super::*;
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
        hint::black_box,
        time::Instant,
    };

    thread_local! { static CALLS: Cell<Option<u64>> = const { Cell::new(None) }; }
    struct Meter;
    fn observe(p: *mut u8) -> *mut u8 {
        if !p.is_null() {
            let _ = CALLS.try_with(|c| {
                if let Some(n) = c.get() {
                    c.set(Some(n + 1));
                }
            });
        }
        p
    }

    // SAFETY: preserve System's actual allocation, zeroing, reallocation and free
    // behavior. The const TLS counter only observes calls on the measured thread.
    unsafe impl GlobalAlloc for Meter {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            observe(unsafe { System.alloc(l) })
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            observe(unsafe { System.alloc_zeroed(l) })
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, s: usize) -> *mut u8 {
            observe(unsafe { System.realloc(p, l, s) })
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static METER: Meter = Meter;

    #[test]
    #[ignore = "explicit isolated A/B; no timing gate"]
    fn synthetic_history() {
        let n: usize = std::env::var("DV_HISTORY_N").unwrap().parse().unwrap();
        let mut result = serde_json::Map::new();
        result.insert("events_per_case".into(), n.into());
        for case in ["hot_ids", "cold_ids", "hot_names", "cold_names"] {
            let hot = case.starts_with("hot");
            let ids = case.ends_with("ids");
            let count = if hot { 64 } else { n };
            let events: Vec<_> = (0..n)
                .map(|i| {
                    let k = i % count + 1;
                    let mut e = LiveEvent::danmaku(
                        7,
                        ids.then_some(k as u64),
                        &format!("  synthetic-{k}  "),
                        "fixture",
                    );
                    e.observed_at_ms = i as u64;
                    e
                })
                .collect();
            let history = LiveHistory::default();
            history.begin_room(7);
            CALLS.with(|v| v.set(Some(0)));
            let start = Instant::now();
            for e in events {
                history.push(e);
            }
            let elapsed = start.elapsed().as_nanos() as u64;
            let calls = CALLS.with(|v| v.replace(None).unwrap());
            let stats = history.stats();
            assert_eq!(
                (stats.messages, stats.unique_viewers),
                (n as u64, count as u64)
            );
            let key = if ids { "uid:1" } else { "name:synthetic-1" };
            let page = history.page(&stats.session_id, None, 1, Some(key)).unwrap();
            let last = (n - 1) / count * count;
            assert_eq!(page.viewer_messages, Some(1 + last as u64 / count as u64));
            assert_eq!(page.items[0].sequence, last as u64 + 1);
            assert_eq!(page.items[0].event.observed_at_ms, last as u64);
            assert_eq!(history.unique_viewers_since(n as u64 - 1), 1);
            black_box(history);
            result.insert(format!("{case}_alloc_or_realloc_calls"), calls.into());
            result.insert(format!("{case}_ingest_ns"), elapsed.into());
        }
        println!("DV_HISTORY_JSON {}", serde_json::Value::Object(result));
    }
}
