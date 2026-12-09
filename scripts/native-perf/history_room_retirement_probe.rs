// Injected only into the A/B harness. Coordinate with teardown of a known synthetic
// message buffer, not a scheduler-dependent race to acquire the archive mutex.
#[cfg(test)]
mod offline_history_perf {
    use super::*;
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        sync::{
            TryLockError,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    static WATCH: AtomicUsize = AtomicUsize::new(0);
    static IN_RETIRE: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    static TIMED_OUT: AtomicBool = AtomicBool::new(false);
    struct ProbeAllocator;
    // SAFETY: forward allocations to System without changing their layouts or
    // returned pointers. Only the designated live buffer's eventual free pauses.
    unsafe impl GlobalAlloc for ProbeAllocator {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            unsafe { System.realloc(p, l, n) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            if WATCH.load(Ordering::Acquire) == p as usize {
                WATCH.store(0, Ordering::Release);
                IN_RETIRE.store(true, Ordering::Release);
                let started = Instant::now();
                while !RELEASE.load(Ordering::Acquire)
                    && started.elapsed() < Duration::from_secs(10)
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
    static ALLOC: ProbeAllocator = ProbeAllocator;

    #[test]
    #[ignore = "explicit offline room reset contention A/B; no timing gate"]
    fn synthetic_history() {
        let n: usize = std::env::var("DV_HISTORY_N").unwrap().parse().unwrap();
        let history = LiveHistory::default();
        history.begin_room(7);
        let mut marker = 0usize;
        for i in 0..n {
            let event = LiveEvent::danmaku(7, Some(i as u64 + 1), "synthetic", "retired message");
            if i == 0 {
                marker = event.message.as_ptr() as usize;
            }
            history.push(event);
        }
        let old = history.stats();
        assert_eq!(old.messages, n as u64);
        WATCH.store(marker, Ordering::Release);
        let switching = history.clone();
        let worker = thread::spawn(move || switching.begin_room(8));
        let timeout = Instant::now() + Duration::from_secs(15);
        while !IN_RETIRE.load(Ordering::Acquire) {
            assert!(
                Instant::now() < timeout,
                "expected known retired buffer to be freed"
            );
            thread::yield_now();
        }
        let accessible = match history.0.try_lock() {
            Ok(h) => {
                assert_eq!(
                    (h.room_id, h.events.len(), h.viewers.len()),
                    (Some(8), 0, 0)
                );
                true
            }
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Poisoned(_)) => panic!("unexpected poison"),
        };
        let started = Instant::now();
        RELEASE.store(true, Ordering::Release);
        let current = history.stats();
        let stats_ns = started.elapsed().as_nanos() as u64;
        worker.join().unwrap();
        assert!(
            !TIMED_OUT.load(Ordering::Acquire),
            "retirement handshake timed out"
        );
        assert_eq!(
            (current.room_id, current.messages, current.unique_viewers),
            (Some(8), 0, 0)
        );
        assert_ne!(old.session_id, current.session_id);
        assert!(history.page(&old.session_id, None, 1, None).is_err());
        history.push(LiveEvent::danmaku(8, Some(42), "new", "new fixture"));
        history.begin_room(8);
        let page = history
            .page(&current.session_id, None, 1, Some("uid:42"))
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].sequence, 1);
        assert_eq!(page.items[0].event.message, "new fixture");
        println!(
            "DV_HISTORY_JSON {}",
            serde_json::json!({
                "events":n,"lock_available_while_first_old_message_is_retiring":u64::from(accessible),
                "reader_stats_after_releasing_retirement_ns":stats_ns,
            })
        );
    }
}
