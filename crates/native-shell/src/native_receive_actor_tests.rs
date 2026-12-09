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
            latest_while_paging: None,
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

#[test]
fn history_navigation_rejects_old_pages_and_masks_a_late_reply_after_stop() {
    let (host, mut rx, owner) = verified_host();
    let epoch = explicit_begin(&host, &mut rx, &owner);
    let page = |first: u64| {
        Arc::new(NativeReceiveView {
            phase: NativeReceivePhase::Reconnecting,
            page: Some(NativeReceivePage {
                latest_while_paging: None,
                messages: 130,
                rows: (1..=first)
                    .rev()
                    .take(64)
                    .map(|sequence| NativeReceiveRow {
                        sequence,
                        kind: EventKind::Danmaku,
                        user_name: String::new(),
                        text: format!("row {sequence}"),
                    })
                    .collect(),
            }),
        })
    };
    let latest = page(130);
    host.shared
        .publish_receive(&owner, &epoch, None, latest.clone(), &|| {});
    assert!(!host.page_receive(&AttemptId::new(), &latest, true));
    assert!(host.page_receive(&owner, &latest, true));
    assert_eq!(host.shared.lock().receive.before, Some(67));
    assert!(!host.page_receive(&owner, &latest, true));
    let late = page(130);
    host.shared
        .publish_receive(&owner, &epoch, None, late.clone(), &|| {
            panic!("stale page was published")
        });
    let middle = page(66);
    host.shared
        .publish_receive(&owner, &epoch, Some(67), middle.clone(), &|| {});
    assert!(!host.page_receive(&owner, &latest, false));
    assert!(host.page_receive(&owner, &middle, true));
    assert_eq!(host.shared.lock().receive.before, Some(3));
    let last = page(2);
    host.shared
        .publish_receive(&owner, &epoch, Some(3), last.clone(), &|| {});
    assert!(!host.page_receive(&owner, &last, true));
    assert!(host.page_receive(&owner, &last, false));
    assert!(host.stop_receive(&owner));
    host.shared
        .publish_receive(&owner, &epoch, None, late, &|| {
            panic!("stopped page was published")
        });
    assert!(!host.page_receive(&owner, &last, false));
    assert!(matches!(
        host.receive_snapshot().unwrap().phase,
        ReceivePhase::Stopping
    ));
}

#[test]
fn lake_receive_history_clicks_page_the_current_room_and_stop_hides_the_previous_page() {
    use eframe::egui;
    let (host, mut rx, owner) = verified_host();
    let epoch = explicit_begin(&host, &mut rx, &owner);
    let shared = host.shared.clone();
    let publish = |before: Option<u64>| {
        let first = before.unwrap_or(131) - 1;
        let page = NativeReceivePage {
            latest_while_paging: before.map(|_| NativeReceiveRow {
                sequence: 131,
                kind: EventKind::Danmaku,
                user_name: "fixture".into(),
                text: "new surface arrival".into(),
            }),
            messages: 130,
            rows: (1..=first)
                .rev()
                .take(64)
                .map(|sequence| NativeReceiveRow {
                    sequence,
                    kind: EventKind::Danmaku,
                    user_name: "fixture".into(),
                    text: format!("visible line {sequence}"),
                })
                .collect(),
        };
        shared.publish_receive(
            &owner,
            &epoch,
            before,
            Arc::new(NativeReceiveView {
                phase: NativeReceivePhase::Connected,
                page: Some(page),
            }),
            &|| {},
        );
    };
    publish(None);
    let mut app = crate::navigation_tests::scene_harness(false);
    app.receive_trial = Some(crate::TrialWindow {
        host,
        view: Default::default(),
    });
    let context = egui::Context::default();
    crate::fonts::install(&context, true).unwrap();
    let mut frame = eframe::Frame::_new_kittest();
    let mut render = |events| {
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1040., 740.),
                )),
                events,
                ..Default::default()
            },
            |ui| eframe::App::ui(&mut app, ui, &mut frame),
        );
        let mut labels = Vec::new();
        fn collect(shape: &egui::Shape, labels: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, labels)),
                egui::Shape::Text(t) => {
                    labels.push((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                }
                _ => {}
            }
        }
        for shape in &output.shapes {
            collect(&shape.shape, &mut labels);
        }
        output.textures_delta.clear();
        labels
    };
    let mut click = |label: &str| {
        let labels = render(vec![]);
        let pos = labels
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("missing {label}"))
            .1;
        for pressed in [true, false] {
            render(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        render(vec![])
    };
    let history = click("查看湖底历史");
    assert!(history.iter().any(|(t, _)| t == "visible line 130"));
    click("更早弹幕");
    assert_eq!(shared.lock().receive.before, Some(67));
    publish(Some(67));
    let surface = click("返回湖面");
    assert!(surface.iter().any(|(t, _)| t == "new surface arrival"));
    click("查看湖底历史");
    click("返回最新");
    assert_eq!(shared.lock().receive.before, None);
    publish(None);
    let stopped = click("停止接收弹幕");
    assert!(!stopped.iter().any(|(t, _)| t.starts_with("visible line")));
    assert!(matches!(
        shared.lock().receive.snapshot.phase,
        ReceivePhase::Stopping
    ));
}

#[test]
fn sealed_history_read_revalidates_its_owner_after_shaping_a_page() {
    let (host, mut rx, owner) = verified_host();
    let epoch = explicit_begin(&host, &mut rx, &owner);
    let view = Arc::new(NativeReceiveView {
        phase: NativeReceivePhase::LimitReached,
        page: Some(NativeReceivePage {
            messages: 4096,
            latest_while_paging: None,
            rows: vec![NativeReceiveRow {
                sequence: 4096,
                kind: EventKind::Danmaku,
                user_name: String::new(),
                text: "sealed".into(),
            }],
        }),
    });
    host.shared
        .finish_receive(&owner, &epoch, ReceivePhase::Terminal(view.clone()), &|| {});
    assert!(host.page_receive(&owner, &view, true));
    // A page request in the bounded mailbox must not invalidate the login.
    assert!(!host.begin());
    assert!(host.shared.owns(&owner));
    let Command::PageTerminal {
        owner,
        shown,
        before,
    } = rx.try_recv().unwrap()
    else {
        panic!("expected archive read")
    };
    assert_eq!(before, Some(4096));
    host.shared.read_terminal_page(
        &owner,
        &shown,
        before,
        || {
            assert!(host.begin());
            Some(NativeReceivePage {
                messages: 4096,
                latest_while_paging: None,
                rows: vec![],
            })
        },
        &|| panic!("retired terminal page reached the lake"),
    );
    assert!(!host.shared.owns(&owner));
    assert!(!host.page_receive(&owner, &view, true));
    assert!(matches!(
        host.receive_snapshot().unwrap().phase,
        ReceivePhase::Unavailable
    ));
}

struct QuietUpdates;

impl ReceiveUpdates for QuietUpdates {
    fn is_closed(&self) -> bool {
        false
    }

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

    fn view_before(&self, _before: Option<u64>) -> NativeReceiveView {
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
                    shared.publish_receive(&owner, &epoch, Option::None, fake_late_page(), &|| {});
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
                    shared.publish_receive(&owner, &epoch, Option::None, fake_late_page(), &|| {});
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
    fn is_closed(&self) -> bool {
        self.0.has_changed().is_err()
    }

    async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

struct SettlingWork {
    cap_during_read: std::cell::Cell<Option<watch::Sender<NativeReceivePhase>>>,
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

    fn view_before(&self, _before: Option<u64>) -> NativeReceiveView {
        let phase = *self.phase.borrow();
        if let Some(last) = self.cap_during_read.take() {
            last.send_replace(NativeReceivePhase::LimitReached);
        }
        NativeReceiveView {
            phase,
            page: match phase {
                NativeReceivePhase::Connected | NativeReceivePhase::Reconnecting => {
                    Some(NativeReceivePage {
                        latest_while_paging: None,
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
                    latest_while_paging: None,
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
        StopBeforeJoin,
        Close,
    }

    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            use DuringJoin::{Close, None, Stop, StopBeforeJoin};
            use NativeReceivePhase::{LimitReached, RoomUnavailable, SignInExpired};
            for (terminal, during_join) in [
                (Some(SignInExpired), None),
                (Some(RoomUnavailable), None),
                (Some(LimitReached), None),
                (Some(LimitReached), Stop),
                (Some(LimitReached), Close),
                (Option::None, None),
                (Option::None, Stop),
                (Option::None, StopBeforeJoin),
            ] {
                let (mut host, mut rx, owner) = verified_host();
                let epoch = explicit_begin(&host, &mut rx, &owner);
                let shared = host.shared.clone();
                let (publish, phase) = watch::channel(NativeReceivePhase::Connected);
                let (stop_entered, stopping) = oneshot::channel();
                let (release_stop, allow_stop) = oneshot::channel();
                let mut work = SettlingWork {
                    cap_during_read: Default::default(),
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
                    if let Some(phase) = terminal {
                        publish.send_replace(phase);
                    }
                    drop(publish);
                    if matches!(during_join, StopBeforeJoin) {
                        assert!(host.stop_receive(&owner));
                    }
                    stopping.await.unwrap();
                    let expected_mask = |phase| match during_join {
                        StopBeforeJoin => matches!(phase, ReceivePhase::Stopping),
                        _ => matches!(phase, ReceivePhase::Settling),
                    };
                    assert!(expected_mask(host.receive_snapshot().unwrap().phase));
                    assert!(!shared.owns_receive(&owner, &epoch));
                    assert!(!host.can_begin_login());
                    assert!(!host.begin() && !host.begin_receive(&owner));
                    shared.publish_receive(&owner, &epoch, Option::None, fake_late_page(), &|| {});
                    assert!(expected_mask(host.receive_snapshot().unwrap().phase));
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
                        StopBeforeJoin | None => {}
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
                        assert_eq!(Some(view.phase), terminal);
                        if view.phase == LimitReached {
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
                    (None, ReceivePhase::Failed) if terminal.is_none() => {
                        assert!(host.can_begin_login())
                    }
                    (Stop | StopBeforeJoin, ReceivePhase::NeedsVerification) => {
                        assert!(host.can_begin_login())
                    }
                    (Close, ReceivePhase::Unavailable) => {
                        assert!(matches!(host.snapshot().phase, Phase::Closed));
                    }
                    _ => panic!("unexpected final receive phase"),
                }
                assert!(!host.begin_receive(&owner));
            }
        });
}

#[tokio::test]
async fn last_cap_notification_during_page_read_keeps_the_final_archive() {
    let (host, mut rx, owner) = verified_host();
    let epoch = explicit_begin(&host, &mut rx, &owner);
    let (publisher, phase) = watch::channel(NativeReceivePhase::Connected);
    let (stop_entered, _stopping) = oneshot::channel();
    let (release, allow_stop) = oneshot::channel();
    release.send(()).unwrap();
    let mut work = SettlingWork {
        phase,
        cap_during_read: std::cell::Cell::new(Some(publisher)),
        stop_entered: Some(stop_entered),
        allow_stop: Some(allow_stop),
    };
    tokio::time::timeout(
        WAIT,
        drive_receive_with(&mut work, &owner, &epoch, &host.shared, &|| {}),
    )
    .await
    .unwrap()
    .unwrap();
    let ReceivePhase::Terminal(view) = host.receive_snapshot().unwrap().phase else {
        panic!("the final cap was lost when the last publisher closed");
    };
    assert_eq!(view.phase, NativeReceivePhase::LimitReached);
    assert_eq!(view.page.as_ref().unwrap().rows[0].sequence, 4096);
}
