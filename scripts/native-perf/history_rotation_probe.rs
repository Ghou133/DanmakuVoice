// Appended only inside run_history.py's temporary Git archive copies.
// In-memory correctness and timing with unique, deterministic viewer IDs.
#[cfg(test)]
mod offline_history_perf {
    use super::*;
    use std::{hint::black_box, time::Instant};

    #[test]
    #[ignore = "explicit offline performance experiment; never a timing-based correctness gate"]
    fn synthetic_history() {
        let n: u64 = std::env::var("DV_HISTORY_N").unwrap().parse().unwrap();
        let rounds: u64 = std::env::var("DV_HISTORY_ROUNDS").unwrap().parse().unwrap();
        assert!((10_000..=1_000_000).contains(&n) && (1..=1_000).contains(&rounds));
        let history = LiveHistory::default();
        history.begin_room(7);
        let cutoff = n * 2;
        let started = Instant::now();
        for i in 0..n {
            let mut event = LiveEvent::danmaku(7, Some(100 + i), "synthetic", "no real chat");
            // Model late packets: retained and expired observations arrive interleaved.
            event.observed_at_ms = if i % 4 == 1 { cutoff + i } else { i };
            history.push(event);
        }
        let ingest_ns = started.elapsed().as_nanos() as u64;
        let old = history.stats();
        assert_eq!((old.messages, old.unique_viewers), (n, n));

        let started = Instant::now();
        history.begin_broadcast(cutoff);
        let rotation_ns = started.elapsed().as_nanos() as u64;

        let new = history.stats();
        let retained = (n + 2) / 4;
        assert_ne!(old.session_id, new.session_id);
        assert_eq!(
            (new.room_id, new.messages, new.unique_viewers),
            (Some(7), retained, retained)
        );
        assert_eq!(history.unique_viewers_since(cutoff), retained);
        assert!(history.page(&old.session_id, None, 32, None).is_err());
        let first = history.page(&new.session_id, None, 32, None).unwrap();
        assert!(first.has_more && first.before == Some(retained - 31));
        let second = history
            .page(&new.session_id, first.before, 32, None)
            .unwrap();
        assert_eq!(first.items.len(), 32);
        assert_eq!(second.items.len(), 32);
        for (i, item) in first.items.iter().chain(&second.items).enumerate() {
            let sequence = retained - i as u64;
            assert_eq!(item.sequence, sequence);
            assert_eq!(item.event.user_id, Some(101 + 4 * (sequence - 1)));
            assert!(item.event.observed_at_ms >= cutoff);
        }
        let removed = history
            .page(&new.session_id, None, 1, Some("uid:100"))
            .unwrap();
        assert_eq!(removed.viewer_messages, Some(0));
        assert!(removed.items.is_empty());
        let query = || {
            let oldest = history
                .page(&new.session_id, None, 1, Some("uid:101"))
                .unwrap();
            assert_eq!(oldest.viewer_messages, Some(1));
            assert_eq!(oldest.items.len(), 1);
            assert_eq!(oldest.items[0].sequence, 1);
            assert_eq!(oldest.items[0].event.user_id, Some(101));
            black_box(oldest);
        };
        query();
        let started = Instant::now();
        for _ in 0..rounds {
            query();
        }
        let query_mean_ns = started.elapsed().as_nanos() as u64 / rounds;
        println!(
            "DV_HISTORY_JSON {}",
            serde_json::json!({
                "events": n, "unique_viewers_before_rotation": n,
                "ingest_including_fixture_ns": ingest_ns,
                "retained_events": retained, "rotation_wall_ns": rotation_ns,
                "post_rotation_earliest_page_mean_ns": query_mean_ns,
                "query_repetitions": rounds,
            })
        );
    }
}
