//! History ownership checks for a prospective split capture/read path. The
//! real controller still holds its state lock; only the fixture clones and
//! pauses an old archive handle outside that lock. No account is configured.

use super::Application;
use danmakuvoice_engine::live_history::{HistoryPage, LiveHistory};
use std::{sync::mpsc, thread, time::Duration};

const ROOM_A: u64 = u64::MAX - 1;
const ROOM_B: u64 = u64::MAX - 2;
const VIEWS: [Option<&str>; 2] = [None, Some("uid:1501")];
const WAIT: Duration = Duration::from_secs(5);

struct ReadAfterTransition {
    detached: [Result<HistoryPage, &'static str>; 2],
    controller: [Result<HistoryPage, String>; 2],
}

/// The rendezvous puts the transition deterministically between capturing the
/// old handle and shaping any response. A timeout or dropped peer fails rather
/// than treating an unobserved race as evidence that a policy was upheld.
fn pause_after_capture(
    app: &Application,
    old_session: String,
    transition: impl FnOnce(),
) -> ReadAfterTransition {
    let (captured, capture_ack) = mpsc::sync_channel(0);
    let (resume, resumed) = mpsc::sync_channel(1);
    let app = app.clone();
    let reader = thread::spawn(move || {
        let detached = app.lock().unwrap().live_history.clone();
        captured.send(()).unwrap();
        resumed
            .recv_timeout(WAIT)
            .expect("the transition must complete");
        ReadAfterTransition {
            detached: VIEWS.map(|viewer| detached.page(&old_session, None, 3, viewer)),
            controller: VIEWS.map(|viewer| app.history_page(&old_session, None, 3, viewer)),
        }
    });
    capture_ack
        .recv_timeout(WAIT)
        .expect("archive handle was not captured");
    transition();
    resume
        .send(())
        .expect("reader stopped before transition completed");
    reader.join().expect("history reader panicked")
}

fn probe_current(app: &Application, session: &str, room: u64, started_at: u64) {
    for viewer in VIEWS {
        let page = app.history_page(session, None, 3, viewer).unwrap();
        assert_eq!(page.stats.session_id, session);
        assert_eq!(page.stats.room_id, Some(room));
        assert_eq!(page.stats.started_at_ms, started_at);
        assert!(page.items.is_empty());
        assert_eq!(page.viewer_messages, viewer.map(|_| 0));
    }
}

#[tokio::test]
async fn retired_controller_archive_handle_survives_same_room_account_epoch_replacement() {
    let dir = tempfile::tempdir().unwrap();
    // Omit host startup jobs and the process-wide diagnostics sink.
    let app = Application::new_isolated_preview(dir.path().to_owned()).unwrap();
    let before = {
        let state = app.lock().unwrap();
        state.live_history.begin_room(ROOM_A);
        state.live_history.stats()
    };
    probe_current(&app, &before.session_id, ROOM_A, before.started_at_ms);

    // A test marker above any wall-clock reading also survives suspend/resume.
    let started_at = u64::MAX;
    let reads = pause_after_capture(&app, before.session_id.clone(), || {
        // Same archive-swap step as login/logout, but no real account,
        // credentials, profile transition APIs or networking are invoked.
        let mut state = app.lock().unwrap();
        state.live_history = LiveHistory::default();
        state.live_history.begin_room(ROOM_A);
        state.live_history.begin_broadcast(started_at);
    });
    for (i, detached) in reads.detached.into_iter().enumerate() {
        let old = detached.expect("an unchecked retired handle still accepts the old cursor");
        assert_eq!(old.stats, before);
        assert_eq!(old.viewer_messages, VIEWS[i].map(|_| 0));
    }
    assert!(reads.controller.iter().all(Result::is_err));
    let after = app.lock().unwrap().live_history.stats();
    assert_ne!(before.session_id, after.session_id);
    probe_current(&app, &after.session_id, ROOM_A, started_at);
    drop(app);
    dir.close().unwrap();
}

#[tokio::test]
async fn same_archive_requires_current_session_but_same_room_restart_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = Application::new_isolated_preview(dir.path().to_owned()).unwrap();
    let current = app.lock().unwrap().live_history.clone();
    current.begin_room(ROOM_A);
    let before = current.stats();

    let restart = pause_after_capture(&app, before.session_id.clone(), || {
        current.begin_room(ROOM_A);
    });
    assert!(restart.detached.iter().all(Result::is_ok));
    assert!(restart.controller.iter().all(Result::is_ok));
    probe_current(&app, &before.session_id, ROOM_A, before.started_at_ms);

    let started_at = u64::MAX;
    let broadcasts = pause_after_capture(&app, before.session_id, || {
        current.begin_broadcast(started_at);
    });
    // This time even the captured handle rejects the cursor because it is
    // the same object whose session changed, not a retired independent Arc.
    assert!(broadcasts.detached.iter().all(Result::is_err));
    assert!(broadcasts.controller.iter().all(Result::is_err));
    let broadcast = current.stats();
    probe_current(&app, &broadcast.session_id, ROOM_A, started_at);

    let room = pause_after_capture(&app, broadcast.session_id, || {
        current.begin_room(ROOM_B);
    });
    assert!(room.detached.iter().all(Result::is_err));
    assert!(room.controller.iter().all(Result::is_err));
    let switched = current.stats();
    probe_current(&app, &switched.session_id, ROOM_B, switched.started_at_ms);
    drop(app);
    dir.close().unwrap();
}
