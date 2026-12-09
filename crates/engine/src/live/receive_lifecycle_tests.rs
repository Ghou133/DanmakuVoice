//! Regression at the real offline receive-worker and archive boundary.
use super::{LiveController, LiveError, LiveEventOutcome, LiveSnapshot};
use crate::{bilibili::RoomState, model::LiveEvent};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};

const WAIT: Duration = Duration::from_secs(7);
const ROOM_A: u64 = 42;
const ROOM_B: u64 = 68;

fn packet(room: u64, event_id: &str, message: &str) -> LiveEvent {
    let mut event = LiveEvent::danmaku(room, Some(7), "Receive fixture", message);
    event.platform_event_id = Some(event_id.to_owned());
    event
}

async fn deliver_and_observe(
    controller: &LiveController,
    sender: &mpsc::Sender<LiveEvent>,
    event: LiveEvent,
) -> LiveSnapshot {
    let mut status = controller.subscribe();
    let event_id = event.platform_event_id.clone();
    timeout(WAIT, sender.send(event)).await.unwrap().unwrap();
    timeout(
        WAIT,
        status.wait_for(|state| {
            state.recent_results.last().is_some_and(|result| {
                result.event.platform_event_id == event_id
                    && result.outcome == LiveEventOutcome::DisplayOnly
            })
        }),
    )
    .await
    .expect("offline event never reached the real display-only worker")
    .unwrap()
    .clone()
}

async fn stop_and_check_join(controller: &LiveController, sender: &mpsc::Sender<LiveEvent>) {
    timeout(WAIT, controller.stop()).await.unwrap().unwrap();
    assert!(sender.is_closed(), "worker receiver survived stop");
    assert!(controller.running.lock().await.is_none());
    let stopped = controller.snapshot();
    assert!(!stopped.running);
    assert_eq!(stopped.room_state, RoomState::Stopped);
}

#[tokio::test]
async fn delayed_room_a_sender_is_rejected_after_room_b_and_same_room_a_restart() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("receive-only-must-not-touch-profile");
    let controller = LiveController::new_receive_only(&data_dir).unwrap();

    let first_a = controller.start_offline(ROOM_A).await.unwrap();
    let first_a_history = controller.history.stats().session_id;
    let old_packet = packet(ROOM_A, "stale-held-a", "prepared before leaving first A");
    let (started_tx, started_rx) = oneshot::channel();
    let (release, ready) = oneshot::channel();
    let delayed_delivery = {
        let retained_sender = first_a.clone();
        let retained_packet = old_packet.clone();
        tokio::spawn(async move {
            started_tx.send(()).unwrap();
            ready.await.unwrap();
            retained_sender.send(retained_packet).await
        })
    };
    timeout(WAIT, started_rx).await.unwrap().unwrap();

    // Intentionally reuse this platform ID on the fresh A worker later.
    let first = deliver_and_observe(
        &controller,
        &first_a,
        packet(ROOM_A, "event-from-a", "first A only"),
    )
    .await;
    assert_eq!(first.received, 1);
    assert_eq!(controller.history.stats().messages, 1);
    stop_and_check_join(&controller, &first_a).await;

    let middle_b = controller.start_offline(ROOM_B).await.unwrap();
    let b_history = controller.history.stats().session_id;
    let middle = deliver_and_observe(
        &controller,
        &middle_b,
        packet(ROOM_B, "event-from-b", "B only"),
    )
    .await;
    assert_eq!(middle.room_id, Some(ROOM_B));
    assert_eq!(middle.received, 1);
    assert_eq!(controller.history.stats().messages, 1);
    assert_ne!(first_a_history, b_history);
    stop_and_check_join(&controller, &middle_b).await;

    let second_a = controller.start_offline(ROOM_A).await.unwrap();
    let new_a_history = controller.history.stats().session_id;
    assert_ne!(new_a_history, first_a_history);
    assert_ne!(new_a_history, b_history);

    // Delivery starts only after A's first worker and B have both joined,
    // while another active receiver exists for the same numeric room A.
    release.send(()).unwrap();
    let rejected = timeout(WAIT, delayed_delivery)
        .await
        .expect("the old producer did not finish")
        .unwrap()
        .expect_err("the first A producer reached a restarted A worker");
    assert_eq!(rejected.0, old_packet);
    let blank = controller.snapshot();
    assert!(blank.running);
    assert_eq!(blank.room_id, Some(ROOM_A));
    assert_eq!(blank.received, 0);
    assert!(blank.recent_events.is_empty() && blank.recent_results.is_empty());
    assert_eq!(controller.history.stats().messages, 0);
    assert!(
        controller
            .history
            .page(&first_a_history, None, 16, None)
            .is_err()
    );
    assert!(controller.history.page(&b_history, None, 16, None).is_err());

    let current_packet = packet(ROOM_A, "event-from-a", "current A only");
    let fresh = deliver_and_observe(&controller, &second_a, current_packet.clone()).await;
    assert_eq!((fresh.received, fresh.enqueued, fresh.errors), (1, 0, 0));
    assert_eq!(fresh.recent_events, vec![current_packet.clone()]);
    assert_eq!(fresh.recent_results.len(), 1);
    assert_eq!(fresh.recent_results[0].event, current_packet);
    let page = controller
        .history
        .page(&new_a_history, None, 16, None)
        .unwrap();
    assert_eq!(page.stats.room_id, Some(ROOM_A));
    assert_eq!(page.stats.messages, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].sequence, 1);
    assert_eq!(page.items[0].event, current_packet);

    stop_and_check_join(&controller, &second_a).await;
    assert!(
        !data_dir.exists(),
        "receive-only worker initialized a profile"
    );
}

#[tokio::test]
async fn interrupted_live_stop_keeps_join_ownership_until_stop_can_finish() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("receive-only-must-not-touch-profile");
    let controller = Arc::new(LiveController::new_receive_only(&data_dir).unwrap());
    let old = controller.start_offline(ROOM_A).await.unwrap();
    let old_history = controller.history.stats().session_id;
    let token = controller
        .running
        .lock()
        .await
        .as_ref()
        .unwrap()
        .cancel
        .clone();

    // The real worker archives and acknowledges receipt before taking this
    // speech gate, even with no scheduler. Hold it to prevent the worker
    // from finishing autonomously after the interrupted stop's cancel.
    let gate = controller.tts_enabled.lock().await;
    let mut status = controller.subscribe();
    timeout(
        WAIT,
        old.send(packet(ROOM_A, "held-before-stop", "first A")),
    )
    .await
    .unwrap()
    .unwrap();
    timeout(
        WAIT,
        status.wait_for(|s| s.received == 1 && s.recent_results.is_empty()),
    )
    .await
    .expect("receive worker never reached the held gate")
    .unwrap();

    let stopping = controller.clone();
    let interrupted = tokio::spawn(async move { stopping.stop().await });
    timeout(WAIT, token.cancelled())
        .await
        .expect("stop never canceled the actual worker");
    interrupted.abort();
    let error = timeout(WAIT, interrupted).await.unwrap().unwrap_err();
    assert!(error.is_cancelled());

    {
        let running = controller.running.lock().await;
        let worker = running.as_ref().expect("aborted stop orphaned the worker");
        assert!(worker.cancel.is_cancelled());
        assert!(!worker.worker.is_finished());
    }
    assert!(!old.is_closed());
    assert!(matches!(
        timeout(WAIT, controller.start_offline(ROOM_B))
            .await
            .unwrap(),
        Err(LiveError::AlreadyRunning)
    ));
    assert_eq!(controller.history.stats().session_id, old_history);
    assert_eq!(controller.snapshot().room_id, Some(ROOM_A));

    drop(gate);
    stop_and_check_join(&controller, &old).await;
    let fresh = controller.start_offline(ROOM_B).await.unwrap();
    assert_ne!(controller.history.stats().session_id, old_history);
    assert_eq!(controller.history.stats().messages, 0);
    let result = deliver_and_observe(
        &controller,
        &fresh,
        packet(ROOM_B, "after-stop-recovery", "fresh B"),
    )
    .await;
    assert_eq!(
        (result.room_id, result.received, result.enqueued),
        (Some(ROOM_B), 1, 0)
    );
    stop_and_check_join(&controller, &fresh).await;
    assert!(!data_dir.exists());
}

#[tokio::test]
async fn interrupted_live_start_keeps_offline_worker_owned_without_starting_room_transport() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("receive-only-must-not-touch-profile");
    let controller = Arc::new(LiveController::new_receive_only(&data_dir).unwrap());
    // The Bili room client must acquire this lock before it can spawn
    // network/audience work. Keep it held until the parent start is aborted.
    let transport_gate = controller.room.hold_requests_for_test().await;
    let room_status = controller.room.subscribe_state();
    let mut live_status = controller.subscribe();
    let starting = controller.clone();
    let start = tokio::spawn(async move { starting.start(ROOM_A, None).await });
    timeout(
        WAIT,
        live_status
            .wait_for(|s| s.running && s.room_state == RoomState::Connecting { room_id: ROOM_A }),
    )
    .await
    .expect("live event worker never entered its pre-transport phase")
    .unwrap();
    assert!(!start.is_finished());
    assert_eq!(*room_status.borrow(), RoomState::Stopped);
    assert!(!room_status.has_changed().unwrap());
    assert!(!controller.audience_snapshot().active);

    start.abort();
    assert!(
        timeout(WAIT, start)
            .await
            .unwrap()
            .unwrap_err()
            .is_cancelled()
    );
    // Dropping the start future also drops the unopened transport's sender;
    // the handle must stay owned even if the receive worker has now exited.
    assert!(controller.running.lock().await.is_some());
    assert_eq!(*room_status.borrow(), RoomState::Stopped);
    assert!(!room_status.has_changed().unwrap());
    assert!(!controller.audience_snapshot().active);

    drop(transport_gate);
    timeout(WAIT, controller.stop()).await.unwrap().unwrap();
    assert!(controller.running.lock().await.is_none());
    assert!(!controller.snapshot().running);
    assert_eq!(controller.snapshot().room_state, RoomState::Stopped);

    let fresh = controller.start_offline(ROOM_B).await.unwrap();
    let result = deliver_and_observe(
        &controller,
        &fresh,
        packet(ROOM_B, "after-start-recovery", "fresh offline B"),
    )
    .await;
    assert_eq!(
        (result.room_id, result.received, result.enqueued),
        (Some(ROOM_B), 1, 0)
    );
    stop_and_check_join(&controller, &fresh).await;
    assert!(!data_dir.exists());
}
