//! History ownership checks in the real split capture/read path. Pause only
//! after the page is shaped and before the controller revalidates its owner.
//! No account is configured and the profile is temporary.

use super::Application;
use danmakuvoice_engine::live_history::{HistoryPage, HistoryStats, LiveHistory};
use std::{sync::mpsc, thread, time::Duration};

const ROOM_A: u64 = u64::MAX - 1;
const ROOM_B: u64 = u64::MAX - 2;
const VIEWS: [Option<&str>; 2] = [None, Some("uid:1501")];
const WAIT: Duration = Duration::from_secs(5);
const STALE: &str = "直播间历史已切换，请重新打开水下历史";

struct ReadAfterTransition {
    shaped: HistoryStats,
    detached: Result<HistoryPage, &'static str>,
    controller: Result<HistoryPage, String>,
}

/// Put the transition after actual page shaping and before the final query
/// result can escape. The fixture also probes a separate captured handle as
/// the negative control for returning a page without validating its owner.
fn pause_after_shaping(
    app: &Application,
    old_session: &str,
    viewer: Option<&'static str>,
    transition: impl FnOnce(),
) -> ReadAfterTransition {
    let (shaped, shape_ack) = mpsc::sync_channel(0);
    let (resume, resumed) = mpsc::sync_channel(1);
    let reader_app = app.clone();
    let old_session = old_session.to_owned();
    let reader = thread::spawn(move || {
        let detached = reader_app.lock().unwrap().live_history.clone();
        let controller = reader_app.history_page_impl(&old_session, None, 3, viewer, |page| {
            assert_eq!(page.viewer_messages, viewer.map(|_| 0));
            shaped.send(page.stats.clone()).unwrap();
            resumed
                .recv_timeout(WAIT)
                .expect("the transition must complete");
        });
        (detached.page(&old_session, None, 3, viewer), controller)
    });
    let shaped = shape_ack
        .recv_timeout(WAIT)
        .expect("history page was not shaped");
    // Do not block on a regression that holds the state mutex at the probe.
    drop(
        app.0
            .try_lock()
            .expect("page shaping must release the controller lock"),
    );
    transition();
    resume
        .send(())
        .expect("reader stopped before transition completed");
    let (detached, controller) = reader.join().expect("history reader panicked");
    ReadAfterTransition {
        shaped,
        detached,
        controller,
    }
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
    app.lock().unwrap().live_history.begin_room(ROOM_A);
    for viewer in VIEWS {
        let before = app.lock().unwrap().live_history.stats();
        probe_current(&app, &before.session_id, ROOM_A, before.started_at_ms);

        // A test marker above any wall-clock reading also survives suspend/resume.
        let started_at = u64::MAX;
        let reads = pause_after_shaping(&app, &before.session_id, viewer, || {
            // Same archive-swap step as login/logout, but no real accounts,
            // credentials, profile transition APIs or networking are invoked.
            let mut state = app.lock().unwrap();
            state.live_history = LiveHistory::default();
            state.live_history.begin_room(ROOM_A);
            state.live_history.begin_broadcast(started_at);
        });
        assert_eq!(reads.shaped, before);
        let old = reads
            .detached
            .expect("an unchecked retired handle still accepts the old cursor");
        assert_eq!(old.stats, before);
        assert_eq!(old.viewer_messages, viewer.map(|_| 0));
        assert_eq!(reads.controller.unwrap_err(), STALE);
        let after = app.lock().unwrap().live_history.stats();
        assert_ne!(before.session_id, after.session_id);
        probe_current(&app, &after.session_id, ROOM_A, started_at);
    }
    drop(app);
    dir.close().unwrap();
}

#[tokio::test]
async fn same_archive_requires_current_session_but_same_room_restart_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = Application::new_isolated_preview(dir.path().to_owned()).unwrap();
    let current = app.lock().unwrap().live_history.clone();
    current.begin_room(ROOM_A);
    for viewer in VIEWS {
        let before = current.stats();
        let restart = pause_after_shaping(&app, &before.session_id, viewer, || {
            current.begin_room(ROOM_A);
        });
        assert_eq!(restart.shaped, before);
        assert_eq!(restart.detached.unwrap().stats, before);
        assert_eq!(restart.controller.unwrap().stats, before);

        let started_at = u64::MAX;
        let broadcast = pause_after_shaping(&app, &before.session_id, viewer, || {
            current.begin_broadcast(started_at);
        });
        assert_eq!(broadcast.shaped, before);
        assert_eq!(broadcast.detached.unwrap_err(), STALE);
        assert_eq!(broadcast.controller.unwrap_err(), STALE);
        let broadcast = current.stats();
        probe_current(&app, &broadcast.session_id, ROOM_A, started_at);

        let room = pause_after_shaping(&app, &broadcast.session_id, viewer, || {
            current.begin_room(ROOM_B);
            current.begin_room(ROOM_A);
        });
        assert_eq!(room.shaped, broadcast);
        assert_eq!(room.detached.unwrap_err(), STALE);
        assert_eq!(room.controller.unwrap_err(), STALE);
        let switched = current.stats();
        assert_ne!(switched.session_id, broadcast.session_id);
        probe_current(&app, &switched.session_id, ROOM_A, switched.started_at_ms);
    }
    drop(app);
    dir.close().unwrap();
}
