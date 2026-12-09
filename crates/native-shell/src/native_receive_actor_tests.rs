//! Headless tests exercise shell actor ownership through fake, held work only.
use super::{
    AttemptId, Command, NativeLoginTrialHost, Phase, ReceiveId, ReceivePhase, ReceiveUpdates,
    ReceiveWork, Shared, drive_receive_with,
};
use danmakuvoice::{
    EventKind, NativeBiliQrStatus, NativeReceiveError, NativeReceivePage, NativeReceivePhase,
    NativeReceiveRow, NativeReceiveView,
};
use std::{
    future::pending,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc, oneshot, watch};

const WAIT: Duration = Duration::from_secs(7);

fn local_host() -> (NativeLoginTrialHost, mpsc::Receiver<Command>) {
    let (tx, rx) = mpsc::channel(1);
    (
        NativeLoginTrialHost {
            shared: Arc::new(Shared::new(true)),
            tx: Some(tx),
        },
        rx,
    )
}

fn make_verified(host: &NativeLoginTrialHost, owner: &AttemptId) {
    host.shared.publish(
        owner,
        Phase::Active(NativeBiliQrStatus::OwnRoomReady { uid: 17, room: 42 }),
        &|| {},
    );
    host.shared.enable_verified_receive(owner, &|| {});
}

fn verified_host() -> (NativeLoginTrialHost, mpsc::Receiver<Command>, AttemptId) {
    let (host, mut rx) = local_host();
    assert!(!host.begin_receive(&AttemptId::new()));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    assert!(host.begin());
    let Command::BeginLogin(owner) = rx.try_recv().unwrap() else {
        panic!("login intent was not queued")
    };
    assert!(!host.begin_receive(&owner)); // A reserved login is not consent.
    make_verified(&host, &owner);
    assert!(matches!(
        host.receive_snapshot().unwrap().phase,
        ReceivePhase::Ready
    ));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    (host, rx, owner)
}

fn explicit_begin(
    host: &NativeLoginTrialHost,
    rx: &mut mpsc::Receiver<Command>,
    owner: &AttemptId,
) -> ReceiveId {
    assert!(!host.begin_receive(&AttemptId::new()));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    assert!(host.begin_receive(owner));
    let Command::BeginReceive {
        owner: selected,
        epoch,
    } = rx.try_recv().unwrap()
    else {
        panic!("explicit receive intent was not queued")
    };
    assert!(selected == *owner);
    assert!(matches!(
        host.receive_snapshot().unwrap().phase,
        ReceivePhase::Starting
    ));
    assert!(!host.begin_receive(owner));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    epoch
}

fn fake_late_page() -> Arc<NativeReceiveView> {
    Arc::new(NativeReceiveView {
        phase: NativeReceivePhase::Connected,
        page: Some(NativeReceivePage {
            messages: 1,
            rows: vec![NativeReceiveRow {
                sequence: 1,
                kind: EventKind::Danmaku,
                user_name: "Synthetic viewer".into(),
                text: "Obsolete publication".into(),
            }],
        }),
    })
}

struct QuietUpdates;

impl ReceiveUpdates for QuietUpdates {
    async fn changed(&mut self) -> bool {
        pending().await
    }
}

struct HeldWork {
    _profile_lease: Arc<()>,
    start_entered: Option<oneshot::Sender<()>>,
    allow_start: Option<oneshot::Receiver<()>>,
    start_completed: Arc<AtomicBool>,
    stop_entered: Option<oneshot::Sender<()>>,
    allow_stop: Option<oneshot::Receiver<()>>,
}

impl ReceiveWork for HeldWork {
    type Updates = QuietUpdates;

    async fn start(&mut self) -> Result<(), NativeReceiveError> {
        self.start_entered.take().unwrap().send(()).unwrap();
        self.allow_start.take().unwrap().await.unwrap();
        self.start_completed.store(true, Ordering::Release);
        Ok(())
    }

    fn watch(&self) -> Option<Self::Updates> {
        Some(QuietUpdates)
    }

    fn view(&self) -> NativeReceiveView {
        NativeReceiveView {
            phase: NativeReceivePhase::Connecting,
            page: None,
        }
    }

    async fn stop(&mut self) -> Result<(), NativeReceiveError> {
        self.stop_entered.take().unwrap().send(()).unwrap();
        self.allow_stop.take().unwrap().await.unwrap();
        Ok(())
    }
}

#[test]
fn receive_requires_an_explicit_current_verified_owner_command() {
    let (mut host, mut rx, owner) = verified_host();
    let _epoch = explicit_begin(&host, &mut rx, &owner);
    assert!(!host.stop_receive(&AttemptId::new()));
    assert!(!host.begin());
    host.request_close();
    assert!(!host.begin_receive(&owner));
    assert!(matches!(host.snapshot().phase, Phase::Closed));
}

#[test]
fn stop_and_close_preempt_held_start_but_keep_the_profile_until_checked_stop() {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            for close in [false, true] {
                let (mut host, mut rx, owner) = verified_host();
                let epoch = explicit_begin(&host, &mut rx, &owner);
                let shared = host.shared.clone();
                let profile = Arc::new(());
                let still_owned = Arc::downgrade(&profile);
                let start_completed = Arc::new(AtomicBool::new(false));
                let (start_entered, started) = oneshot::channel();
                let (_hold_start, allow_start) = oneshot::channel();
                let (stop_entered, stopping) = oneshot::channel();
                let (release_stop, allow_stop) = oneshot::channel();
                let mut work = HeldWork {
                    _profile_lease: profile,
                    start_entered: Some(start_entered),
                    allow_start: Some(allow_start),
                    start_completed: start_completed.clone(),
                    stop_entered: Some(stop_entered),
                    allow_stop: Some(allow_stop),
                };

                let controls = async {
                    started.await.unwrap();
                    assert!(matches!(
                        host.receive_snapshot().unwrap().phase,
                        ReceivePhase::Starting
                    ));
                    assert!(!host.stop_receive(&AttemptId::new()));

                    // Saturate normal command delivery with a fake old
                    // intent. Stop/Close must not go through this queue.
                    assert!(
                        host.tx
                            .as_ref()
                            .unwrap()
                            .try_send(Command::BeginLogin(AttemptId::new()))
                            .is_ok()
                    );
                    if close {
                        host.request_close();
                        assert!(matches!(host.snapshot().phase, Phase::Closed));
                    } else {
                        assert!(host.stop_receive(&owner));
                        assert!(matches!(
                            host.receive_snapshot().unwrap().phase,
                            ReceivePhase::Stopping
                        ));
                    }
                    assert!(matches!(rx.try_recv(), Ok(Command::BeginLogin(_))));

                    // Simulate the exact retired worker delivering a late
                    // connected snapshot, not just an arbitrary old ID.
                    shared.publish_receive(&owner, &epoch, fake_late_page(), &|| {});
                    assert!(host.receive_snapshot().is_none_or(|current| {
                        !matches!(current.phase, ReceivePhase::Active(_))
                    }));

                    stopping.await.unwrap();
                    assert!(!start_completed.load(Ordering::Acquire));
                    assert!(still_owned.upgrade().is_some());
                    // The queue is empty again: these are lifecycle
                    // refusals while checked stop, not channel backpressure.
                    assert!(!host.begin());
                    assert!(!host.begin_receive(&owner));
                    release_stop.send(()).unwrap();
                };
                let (result, ()) = tokio::time::timeout(WAIT, async {
                    tokio::join!(
                        drive_receive_with(&mut work, &owner, &epoch, &shared, &|| {}),
                        controls
                    )
                })
                .await
                .expect("Stop/Close did not preempt held start and reach checked stop");
                assert_eq!(result, Ok(()));
                assert!(!start_completed.load(Ordering::Acquire));
                drop(work);
                assert!(still_owned.upgrade().is_none());

                if close {
                    assert!(matches!(host.snapshot().phase, Phase::Closed));
                    assert!(!host.begin());
                    assert!(!host.begin_receive(&owner));
                } else {
                    assert!(matches!(
                        host.receive_snapshot().unwrap().phase,
                        ReceivePhase::Stopped
                    ));
                    assert!(host.can_begin_login());
                    let fresh = explicit_begin(&host, &mut rx, &owner);
                    assert!(!fresh.same(&epoch));
                    shared.publish_receive(&owner, &epoch, fake_late_page(), &|| {});
                    assert!(matches!(
                        host.receive_snapshot().unwrap().phase,
                        ReceivePhase::Starting
                    ));
                    host.request_close();
                }
            }
        });
}

struct CoalescedUpdates(watch::Receiver<NativeReceivePhase>);

impl ReceiveUpdates for CoalescedUpdates {
    async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

struct SettlingWork {
    phase: watch::Receiver<NativeReceivePhase>,
    stop_entered: Option<oneshot::Sender<()>>,
    allow_stop: Option<oneshot::Receiver<()>>,
}

impl ReceiveWork for SettlingWork {
    type Updates = CoalescedUpdates;

    async fn start(&mut self) -> Result<(), NativeReceiveError> {
        Ok(())
    }

    fn watch(&self) -> Option<Self::Updates> {
        Some(CoalescedUpdates(self.phase.clone()))
    }

    fn view(&self) -> NativeReceiveView {
        let phase = *self.phase.borrow();
        NativeReceiveView {
            phase,
            page: match phase {
                NativeReceivePhase::Connected | NativeReceivePhase::Reconnecting => {
                    Some(NativeReceivePage {
                        messages: 1,
                        rows: vec![NativeReceiveRow {
                            sequence: 1,
                            kind: EventKind::Danmaku,
                            user_name: "Synthetic viewer".into(),
                            text: "Valid active page".into(),
                        }],
                    })
                }
                NativeReceivePhase::LimitReached => Some(NativeReceivePage {
                    messages: 4096,
                    rows: vec![NativeReceiveRow {
                        sequence: 4096,
                        kind: EventKind::Danmaku,
                        user_name: "Synthetic viewer".into(),
                        text: "Final valid row".into(),
                    }],
                }),
                _ => None,
            },
        }
    }

    async fn stop(&mut self) -> Result<(), NativeReceiveError> {
        self.stop_entered.take().unwrap().send(()).unwrap();
        self.allow_stop.take().unwrap().await.unwrap();
        Ok(())
    }
}

#[test]
fn terminal_transport_masks_active_rows_before_join_and_user_stop_beats_cap_page() {
    #[derive(Clone, Copy)]
    enum DuringJoin {
        None,
        Stop,
        Close,
    }

    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            use DuringJoin::{Close, None, Stop};
            use NativeReceivePhase::{LimitReached, RoomUnavailable, SignInExpired};
            for (terminal, during_join) in [
                (SignInExpired, None),
                (RoomUnavailable, None),
                (LimitReached, None),
                (LimitReached, Stop),
                (LimitReached, Close),
            ] {
                let (mut host, mut rx, owner) = verified_host();
                let epoch = explicit_begin(&host, &mut rx, &owner);
                let shared = host.shared.clone();
                let (publish, phase) = watch::channel(NativeReceivePhase::Connected);
                let (stop_entered, stopping) = oneshot::channel();
                let (release_stop, allow_stop) = oneshot::channel();
                let mut work = SettlingWork {
                    phase,
                    stop_entered: Some(stop_entered),
                    allow_stop: Some(allow_stop),
                };
                let wake = Notify::new();
                let signal_wake = || wake.notify_one();
                let controls = async {
                    wake.notified().await;
                    let ReceivePhase::Active(view) = host.receive_snapshot().unwrap().phase else {
                        panic!("the active scope didn't publish its first snapshot")
                    };
                    assert_eq!(view.phase, NativeReceivePhase::Connected);
                    assert_eq!(
                        view.page.as_ref().unwrap().rows[0].text,
                        "Valid active page"
                    );
                    drop(view);

                    // A reconnect and terminal report may coalesce before the
                    // actor polls its watch again. Terminal must win without
                    // leaving the previously published page visible.
                    publish.send_replace(NativeReceivePhase::Reconnecting);
                    publish.send_replace(terminal);
                    stopping.await.unwrap();
                    assert!(matches!(
                        host.receive_snapshot().unwrap().phase,
                        ReceivePhase::Settling
                    ));
                    assert!(!shared.owns_receive(&owner, &epoch));
                    assert!(!host.can_begin_login());
                    assert!(!host.begin() && !host.begin_receive(&owner));
                    shared.publish_receive(&owner, &epoch, fake_late_page(), &|| {});
                    assert!(matches!(
                        host.receive_snapshot().unwrap().phase,
                        ReceivePhase::Settling
                    ));
                    match during_join {
                        Stop => {
                            // Stop may come from the last drawn active frame.
                            assert!(!host.stop_receive(&AttemptId::new()));
                            assert!(host.stop_receive(&owner));
                            assert!(!host.stop_receive(&owner));
                            assert!(matches!(
                                host.receive_snapshot().unwrap().phase,
                                ReceivePhase::Stopping
                            ));
                        }
                        Close => {
                            host.request_close();
                            assert!(matches!(host.snapshot().phase, Phase::Closed));
                        }
                        None => {}
                    }
                    release_stop.send(()).unwrap();
                };
                let (result, ()) = tokio::time::timeout(WAIT, async {
                    tokio::join!(
                        drive_receive_with(&mut work, &owner, &epoch, &shared, &signal_wake),
                        controls
                    )
                })
                .await
                .expect("terminal receive did not settle");
                assert_eq!(result, Ok(()));
                match (during_join, host.receive_snapshot().unwrap().phase) {
                    (None, ReceivePhase::Terminal(view)) => {
                        assert_eq!(view.phase, terminal);
                        if terminal == LimitReached {
                            let page = view.page.as_ref().expect("natural cap retains history");
                            assert_eq!(page.messages, 4096);
                            assert_eq!(page.rows[0].text, "Final valid row");
                        } else {
                            assert!(
                                view.page.is_none(),
                                "expired/unavailable history resurfaced"
                            );
                        }
                        assert!(host.can_begin_login());
                    }
                    (Stop, ReceivePhase::NeedsVerification) => assert!(host.can_begin_login()),
                    (Close, ReceivePhase::Unavailable) => {
                        assert!(matches!(host.snapshot().phase, Phase::Closed));
                    }
                    _ => panic!("unexpected final receive phase"),
                }
                assert!(!host.begin_receive(&owner));
            }
        });
}
