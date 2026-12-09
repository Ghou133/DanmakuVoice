//! End-to-end headless coverage of the mounted synthetic transport route.
use super::{ControllerTransportHost, Published, Worker, settle};
use crate::{
    ControllerLoginFrame, ControllerLoginQa, RetiredControllerBackend,
    bridge::Cleanup,
    controller_login_host::{ControllerLoginHost, RoomAuthorization},
    controller_transport_view::Phase,
};
use danmakuvoice::{EventKind, HistoryPage};
use danmakuvoice_engine::live::trial_transport::TrialAction;
use eframe::egui;
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(9);
const START: &str = "Start simulated sign-in";
const SCAN: &str = "Simulate scan";
const CONFIRM: &str = "Confirm test account";
const ROOM: &str = "Test room: 18446744073709551615";
const WITHDRAW: &str = "Withdraw test room authorization";
const CANCELED: &str = "This simulated sign-in was canceled.";
const BATCH: &str = "Submit test chat batch";
const DISCONNECT: &str = "Simulate disconnect";
const RECONNECT: &str = "Simulate reconnect";
const AWAITING: &str = "QA · Awaiting room verification";
const BATCH_SIZE: u64 = 5;

struct TransportHarness {
    ctx: egui::Context,
    mounted: ControllerLoginQa<ControllerTransportHost>,
    frame: Option<ControllerLoginFrame>,
    retired: RetiredControllerBackend<ControllerTransportHost>,
    cleanup: Cleanup,
}

impl TransportHarness {
    fn open() -> Self {
        let cleanup = Cleanup::default();
        let retired = RetiredControllerBackend::<ControllerTransportHost>::default();
        Self {
            ctx: egui::Context::default(),
            mounted: ControllerLoginQa {
                login: ControllerLoginHost::open(|| {}, cleanup.clone()).unwrap(),
                receive: Some(ControllerTransportHost::default()),
                retired: retired.clone(),
            },
            frame: None,
            retired,
            cleanup,
        }
    }

    fn draw(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut frame = None;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400., 640.),
                )),
                events,
                ..Default::default()
            },
            |ui| frame = self.mounted.show(ui, true),
        );
        self.frame = frame;
        // No renderer consumes the headless frame. Clear before assertions
        // so an unexpected UI command is a normal test failure, not a nested
        // panic in TextureDelta's destructor while unwinding.
        out.textures_delta.clear();
        assert!(out.platform_output.commands.is_empty());
        for command in out.viewport_output.values().flat_map(|v| &v.commands) {
            assert!(
                matches!(command, egui::ViewportCommand::SetTheme(_)),
                "unexpected viewport command: {command:?}"
            );
        }
        out
    }

    fn wait_label(&mut self, label: &str) -> egui::Pos2 {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(point) = label_point(&self.draw(vec![]), label) {
                return point;
            }
            assert!(
                Instant::now() < deadline,
                "missing mock control/stage {label}"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn press(&mut self, label: &str) -> egui::FullOutput {
        let pos = self.wait_label(label);
        let pointer = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        self.draw(pointer(true));
        self.draw(pointer(false))
    }

    fn transport(&self) -> &ControllerTransportHost {
        self.mounted.receive.as_ref().unwrap()
    }

    fn wait_state<F>(&mut self, want: F)
    where
        F: Fn(Phase, Option<&HistoryPage>) -> bool,
    {
        let deadline = Instant::now() + WAIT;
        loop {
            self.draw(vec![]);
            let (phase, page) = self.transport().presentation();
            if want(phase, page.as_deref()) {
                return;
            }
            assert!(!matches!(phase, Phase::Failed), "mock transport failed");
            assert!(
                Instant::now() < deadline,
                "mock transport never reached target state"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn authorize(&mut self) -> RoomAuthorization {
        self.press(START);
        self.press(SCAN);
        self.wait_label(CONFIRM);
        self.assert_hidden();
        self.press(CONFIRM);
        self.wait_label(ROOM);
        self.mounted
            .login
            .authorized_room()
            .expect("visible verified fixture room must have exact authorization")
    }

    fn assert_hidden(&self) {
        assert!(self.mounted.login.authorized_room().is_none());
        let (phase, page) = self.transport().presentation();
        assert!(matches!(phase, Phase::Unauthorized));
        assert!(page.is_none());
        let shown = self.frame.as_ref().unwrap();
        assert!(shown.page.is_none());
        assert_eq!(shown.label, AWAITING);
    }

    fn wait_batch(&mut self, after: u64) -> Arc<HistoryPage> {
        self.wait_state(|phase, page| {
            matches!(phase, Phase::Connected)
                && page.is_some_and(|page| page.stats.messages > after)
        });
        // Compare the presented page, which is what the main lake consumes,
        // rather than just finding a completed worker in the background.
        let deadline = Instant::now() + WAIT;
        loop {
            self.draw(vec![]);
            if let Some(page) = self.frame.as_ref().and_then(|frame| frame.page.clone())
                && page.stats.messages > after
            {
                return page;
            }
            assert!(
                Instant::now() < deadline,
                "current archive never reached the view"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }
}

fn label_point(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    fn from_shape(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            egui::Shape::Vec(children) => {
                children.iter().find_map(|shape| from_shape(shape, label))
            }
            _ => None,
        }
    }
    out.shapes
        .iter()
        .find_map(|item| from_shape(&item.shape, label))
}

#[test]
fn mounted_transport_preserves_reconnect_archive_but_retires_it_on_same_room_retry() {
    let mut test = TransportHarness::open();
    let initial = test.draw(vec![]);
    test.assert_hidden();
    for control in [BATCH, DISCONNECT, RECONNECT] {
        assert!(label_point(&initial, control).is_none());
    }
    for action in [
        TrialAction::Batch,
        TrialAction::Disconnect,
        TrialAction::Reconnect,
    ] {
        let ctx = test.ctx.clone();
        assert!(!test.mounted.receive.as_mut().unwrap().act(&ctx, action));
    }

    let first_room = test.authorize();
    test.wait_state(|phase, page| {
        matches!(phase, Phase::Connected) && page.is_none_or(|page| page.stats.messages == 0)
    });
    test.press(BATCH);
    let first = test.wait_batch(0);
    assert_eq!(first.stats.messages, BATCH_SIZE);
    assert_eq!(first.items.len() as u64, BATCH_SIZE);
    for (item, (sequence, kind)) in first.items.iter().zip([
        (5, EventKind::Entry),
        (4, EventKind::Guard),
        (3, EventKind::SuperChat),
        (2, EventKind::Gift),
        (1, EventKind::Danmaku),
    ]) {
        assert_eq!(item.sequence, sequence);
        assert_eq!(item.event.kind, kind);
        assert_eq!(
            item.event.platform_event_id.as_deref(),
            Some(format!("trial-{sequence}").as_str())
        );
    }

    test.press(DISCONNECT);
    test.wait_state(|phase, _| matches!(phase, Phase::Reconnecting));
    let down = test.draw(vec![]);
    assert!(label_point(&down, "Keeping 5 previously archived test messages.").is_some());
    assert!(label_point(&down, BATCH).is_none());
    let reconnecting = test.frame.as_ref().unwrap().page.as_ref().unwrap();
    assert_eq!(reconnecting.stats, first.stats);
    assert_eq!(
        reconnecting.items.first().map(|item| &item.event),
        first.items.first().map(|item| &item.event)
    );

    test.press(RECONNECT);
    let appended = test.wait_batch(BATCH_SIZE); // Reconnect itself appends one chat.
    assert_eq!(appended.stats.session_id, first.stats.session_id);
    assert_eq!(appended.stats.messages, BATCH_SIZE + 1);
    assert_eq!(appended.items[0].sequence, BATCH_SIZE + 1);
    assert_eq!(appended.items[0].event.kind, EventKind::Danmaku);
    assert_eq!(
        appended.items[0].event.platform_event_id.as_deref(),
        Some("trial-6")
    );
    assert_eq!(appended.items.len(), first.items.len() + 1);
    for (survived, old) in appended.items[1..].iter().zip(&first.items) {
        assert_eq!(survived.sequence, old.sequence);
        assert_eq!(survived.event, old.event);
    }

    // The former generation may still have an accepted action while the
    // actual login control withdraws the room. Its publication cannot win.
    let ctx = test.ctx.clone();
    assert!(
        test.mounted
            .receive
            .as_mut()
            .unwrap()
            .act(&ctx, TrialAction::Batch)
    );
    let withdrawn = test.press(WITHDRAW);
    test.assert_hidden();
    assert!(label_point(&withdrawn, ROOM).is_none());
    assert!(label_point(&withdrawn, AWAITING).is_some());
    assert!(label_point(&withdrawn, BATCH).is_none());
    test.wait_label(CANCELED);
    test.assert_hidden();

    // The same numerical mock room issues a different authorization and
    // must start with no old archive, even after a completed prior batch.
    let second_room = test.authorize();
    assert!(first_room != second_room);
    test.wait_state(|phase, page| {
        matches!(phase, Phase::Connected) && page.is_none_or(|page| page.stats.messages == 0)
    });
    assert!(
        test.frame
            .as_ref()
            .unwrap()
            .page
            .as_ref()
            .is_none_or(|page| page.items.is_empty())
    );
    test.press(BATCH);
    let fresh = test.wait_batch(0);
    assert_ne!(fresh.stats.session_id, first.stats.session_id);
    assert_eq!(fresh.stats.messages, first.stats.messages);
    assert_eq!(fresh.items[0].sequence, first.items[0].sequence);

    test.mounted.request_close();
    test.draw(vec![]);
    assert!(test.frame.is_none());
    assert!(test.mounted.login.authorized_room().is_none());
    let mut retired = test.retired.lock().unwrap().take().unwrap();
    assert!(matches!(retired.presentation(), (Phase::Closed, None)));
    retired.try_close(WAIT).unwrap();
    retired.sync(&test.ctx, Some(second_room));
    assert!(matches!(retired.presentation(), (Phase::Closed, None)));
    test.cleanup.finish(WAIT).unwrap();
}

#[test]
fn timed_out_close_retains_the_mock_worker_until_checked_join() {
    // The real mounted test checks ordinary close. Hold a mock join here so
    // a zero-budget caller cannot accidentally report that stop completed.
    let (entered, ready) = std::sync::mpsc::channel();
    let (release, parked) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        entered.send(()).unwrap();
        parked
            .recv_timeout(WAIT)
            .map_err(|_| "mock transport cleanup was not released".to_owned())
    });
    ready.recv_timeout(WAIT).unwrap();
    let (tx, _unused_receiver) = tokio::sync::mpsc::channel(1);
    let history = danmakuvoice_engine::live_history::LiveHistory::default();
    history.begin_room(42);
    let page = Arc::new(
        history
            .page(&history.stats().session_id, None, 1, None)
            .unwrap(),
    );
    let published = Arc::new(Mutex::new(Published::new(
        Phase::Connected,
        Some(page.clone()),
    )));
    let mut host = ControllerTransportHost {
        current: Some(Worker {
            published: published.clone(),
            tx,
            cancel: None,
            thread: Some(worker),
        }),
        ..Default::default()
    };

    assert!(host.try_close(Duration::ZERO).is_err());
    assert!(matches!(host.presentation(), (Phase::Closed, None)));
    assert!(
        host.retiring
            .as_ref()
            .is_some_and(|slot| slot.thread.is_some())
    );
    settle(
        &published,
        Phase::Connected,
        Some(page),
        &egui::Context::default(),
    );
    {
        let old = published.lock().unwrap();
        assert_eq!(old.phase, Phase::Closed);
        assert!(old.page.is_none());
    }
    release.send(()).unwrap();
    host.try_close(WAIT).unwrap();
    assert!(host.retiring.is_none());
    assert!(matches!(host.presentation(), (Phase::Closed, None)));
}
