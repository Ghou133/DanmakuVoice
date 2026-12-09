// Injected into the isolated A/B test executable, never the application.
#[cfg(test)]
mod offline_history_perf {
    use super::*;
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
        sync::{
            TryLockError,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    thread_local! { static CALLS: Cell<Option<u64>> = const { Cell::new(None) }; }
    static WATCH: AtomicUsize = AtomicUsize::new(0);
    static IN_RETIRE: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    static TIMED_OUT: AtomicBool = AtomicBool::new(false);

    fn count(p: *mut u8) -> *mut u8 {
        if !p.is_null() {
            let _ = CALLS.try_with(|v| {
                if let Some(n) = v.get() {
                    v.set(Some(n + 1));
                }
            });
        }
        p
    }

    struct Allocator;
    // SAFETY: forward to System with the unchanged layouts/pointers. TLS only
    // counts selected calls; an atomic handshake pauses one known fixture free.
    unsafe impl GlobalAlloc for Allocator {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            count(unsafe { System.alloc(l) })
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            count(unsafe { System.alloc_zeroed(l) })
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            count(unsafe { System.realloc(p, l, n) })
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            if WATCH.load(Ordering::Acquire) == p as usize {
                WATCH.store(0, Ordering::Release);
                IN_RETIRE.store(true, Ordering::Release);
                let start = Instant::now();
                while !RELEASE.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(10)
                {
                    thread::yield_now();
                }
                if !RELEASE.load(Ordering::Acquire) {
                    TIMED_OUT.store(true, Ordering::Release);
                }
            }
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static METER: Allocator = Allocator;

    #[test]
    #[ignore = "explicit offline broadcast rotation A/B; no timing gate"]
    fn synthetic_history() {
        let n: usize = std::env::var("DV_HISTORY_N").unwrap().parse().unwrap();
        let make_history = || {
            let history = LiveHistory::default();
            history.begin_room(7);
            let mut events = (0..n)
                .map(|i| {
                    let mut e =
                        LiveEvent::danmaku(7, Some(i as u64 + 1), "synthetic", "known fixture");
                    // Alternate low/high timestamps, making array endpoints insufficient.
                    e.observed_at_ms = 1 + if i % 2 == 0 { i / 2 } else { n - 1 - i / 2 } as u64;
                    e
                })
                .collect::<Vec<_>>()
                .into_iter();
            let first = events.next().unwrap();
            let marker = first.message.as_ptr() as usize;
            let start = Instant::now();
            history.push(first);
            for event in events {
                history.push(event);
            }
            let ingest_ns = start.elapsed().as_nanos() as u64;
            (history, marker, ingest_ns)
        };
        let mut result = serde_json::Map::new();
        result.insert("events".into(), n.into());
        for (case, cutoff, expected) in [("kept", 1, n), ("mixed", n as u64 / 2 + 1, n - n / 2)] {
            let (history, _, ingest_ns) = make_history();
            let old = history.stats();
            CALLS.with(|v| v.set(Some(0)));
            let start = Instant::now();
            history.begin_broadcast(cutoff);
            let elapsed = start.elapsed().as_nanos() as u64;
            let calls = CALLS.with(|v| v.replace(None).unwrap());
            let stats = history.stats();
            assert_eq!(
                (stats.room_id, stats.messages, stats.unique_viewers),
                (Some(7), expected as u64, expected as u64)
            );
            assert_ne!(old.session_id, stats.session_id);
            assert!(history.page(&old.session_id, None, 1, None).is_err());
            let p = history.page(&stats.session_id, None, 100, None).unwrap();
            assert_eq!(p.items[0].sequence, expected as u64);
            assert!(p.items.iter().all(|i| i.event.observed_at_ms >= cutoff));
            result.insert(format!("{case}_ingest_ns"), ingest_ns.into());
            result.insert(format!("{case}_rotation_ns"), elapsed.into());
            result.insert(
                format!("{case}_rotation_alloc_or_realloc_calls"),
                calls.into(),
            );
        }

        let (history, marker, _) = make_history();
        let old = history.stats();
        WATCH.store(marker, Ordering::Release);
        let switching = history.clone();
        let worker = thread::spawn(move || switching.begin_broadcast(n as u64 + 1));
        let timeout = Instant::now() + Duration::from_secs(15);
        while !IN_RETIRE.load(Ordering::Acquire) {
            assert!(
                Instant::now() < timeout,
                "expected known old buffer to be freed"
            );
            thread::yield_now();
        }
        let accessible = match history.0.try_lock() {
            Ok(h) => {
                assert_ne!(h.session_id, old.session_id);
                assert_eq!(
                    (h.room_id, h.events.len(), h.viewers.len()),
                    (Some(7), 0, 0)
                );
                true
            }
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Poisoned(_)) => panic!("unexpected poison"),
        };
        // Timestamp above the new cutoff. With an unlocked archive this append
        // is possible even before the known old message's deallocation resumes.
        if accessible {
            let mut e = LiveEvent::danmaku(7, Some(42), "new", "new fixture");
            e.observed_at_ms = n as u64 + 2;
            history.push(e);
        }
        let start = Instant::now();
        RELEASE.store(true, Ordering::Release);
        let now = history.stats();
        let elapsed = start.elapsed().as_nanos() as u64;
        worker.join().unwrap();
        assert!(
            !TIMED_OUT.load(Ordering::Acquire),
            "retirement handshake timed out"
        );
        assert_ne!(old.session_id, now.session_id);
        assert_eq!(
            (now.messages, now.unique_viewers),
            (u64::from(accessible), u64::from(accessible))
        );
        assert!(history.page(&old.session_id, None, 1, None).is_err());
        result.insert(
            "lock_available_while_first_old_message_is_retiring".into(),
            u64::from(accessible).into(),
        );
        result.insert(
            "reader_stats_after_releasing_retirement_ns".into(),
            elapsed.into(),
        );
        println!("DV_HISTORY_JSON {}", serde_json::Value::Object(result));
    }
}
