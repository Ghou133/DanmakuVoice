//! Cross-layer coverage for the real headless login controls and receive owner.
use super::ControllerReceive;
use crate::{
    ControllerLoginFrame, ControllerLoginQa, RetiredControllerReceive,
    bridge::Cleanup,
    controller_login_host::{ControllerLoginHost, RoomAuthorization},
    core_flow_status::Stage,
    live_fixture::Status,
};
use danmakuvoice::HistoryPage;
use eframe::egui;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(9);
const ROOM: &str = "Test room: 18446744073709551615";
const START: &str = "Start simulated sign-in";
const SCAN: &str = "Simulate scan";
const CONFIRM: &str = "Confirm test account";
const NO_ROOM: &str = "Confirm account and simulate no room";
const CANCELED: &str = "This simulated sign-in was canceled.";
const AWAITING: &str = "QA · Awaiting room verification";
const RECEIVED: &str = "QA · Test chat received";
const PCM: &str = "Verified in memory: 480 PCM frames. Not played.";

struct Harness {
    ctx: egui::Context,
    mounted: ControllerLoginQa,
    presented: Option<ControllerLoginFrame>,
    retired: RetiredControllerReceive,
    cleanup: Cleanup,
}

impl Harness {
    fn open() -> Self {
        let cleanup = Cleanup::default();
        let retired = RetiredControllerReceive::default();
        Self {
            ctx: egui::Context::default(),
            mounted: ControllerLoginQa {
                login: ControllerLoginHost::open(|| {}, cleanup.clone()).unwrap(),
                receive: Some(ControllerReceive::default()),
                retired: retired.clone(),
            },
            presented: None,
            retired,
            cleanup,
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut presented = None;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360., 520.),
                )),
                events,
                ..Default::default()
            },
            |ui| presented = self.mounted.show(ui, true),
        );
        // Capture the same frame the main window feeds to its lake/history
        // projection, not a separately sampled raw publication.
        self.presented = presented;
        assert!(out.platform_output.commands.is_empty());
        out.textures_delta.clear();
        out
    }

    fn wait_label(&mut self, label: &str) -> egui::Pos2 {
        let until = Instant::now() + WAIT;
        loop {
            let out = self.frame(vec![]);
            if let Some(pos) = out
                .shapes
                .iter()
                .find_map(|shape| center(&shape.shape, label))
            {
                return pos;
            }
            assert!(
                Instant::now() < until,
                "missing login control/stage: {label}"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn press(&mut self, label: &str) -> egui::FullOutput {
        let pos = self.wait_label(label);
        let events = |pressed| {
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
        self.frame(events(true));
        self.frame(events(false))
    }

    fn receive(&self) -> &ControllerReceive {
        self.mounted.receive.as_ref().unwrap()
    }

    fn assert_unpublished(&self) {
        assert!(self.mounted.login.authorized_room().is_none());
        assert_eq!(self.receive().status(), None);
        assert_eq!(self.receive().stage(), Stage::AwaitSignIn);
        let shown = self.presented.as_ref().unwrap();
        assert!(shown.page.is_none());
        assert_eq!(shown.label, AWAITING);
    }

    fn scan_current(&mut self) {
        self.press(SCAN);
        self.wait_label(CONFIRM);
        self.assert_unpublished();
    }

    fn confirm_current(&mut self) -> RoomAuthorization {
        self.press(CONFIRM);
        self.wait_label(ROOM);
        self.mounted
            .login
            .authorized_room()
            .expect("visible own-room result requires current exact authority")
    }

    fn wait_page_and_pcm(&mut self) -> Arc<HistoryPage> {
        let until = Instant::now() + WAIT;
        loop {
            let output = self.frame(vec![]);
            let shown = self.presented.as_ref().unwrap();
            if let Some(page) = shown.page.clone() {
                assert_eq!(shown.label, RECEIVED);
                assert!(has_label(&output, "Test messages archived: 1."));
                assert!(has_label(&output, PCM));
                assert_eq!(self.receive().status(), Some(Status::Ready));
                assert_eq!(self.receive().stage(), Stage::from_verified_frames(480));
                assert_eq!(page.stats.messages, 1);
                assert_eq!(page.items.len(), 1);
                assert_eq!(page.items[0].sequence, 1);
                assert_eq!(
                    page.items[0].event.platform_event_id.as_deref(),
                    Some("synthetic-1")
                );
                return page;
            }
            assert!(
                matches!(
                    self.receive().status(),
                    Some(Status::Starting | Status::Ready)
                ),
                "the authorized synthetic receiver failed before producing a page"
            );
            assert!(
                Instant::now() < until,
                "current receive receipt did not arrive"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }
}

fn has_label(out: &egui::FullOutput, label: &str) -> bool {
    out.shapes
        .iter()
        .any(|shape| center(&shape.shape, label).is_some())
}

fn center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(text) if text.galley.text() == label => {
            Some(text.pos + text.galley.size() * 0.5)
        }
        egui::Shape::Vec(children) => children.iter().find_map(|shape| center(shape, label)),
        _ => None,
    }
}

#[test]
fn real_headless_controller_receive_retries_same_room_without_replaying_archive_or_pcm() {
    let mut test = Harness::open();
    test.frame(vec![]);
    test.assert_unpublished();

    test.press(START);
    test.scan_current();
    let first_authority = test.confirm_current();
    let first = test.wait_page_and_pcm();
    // Repaints while authorized observe one session, never re-enqueue.
    test.frame(vec![]);
    assert!(Arc::ptr_eq(
        &first,
        test.presented.as_ref().unwrap().page.as_ref().unwrap()
    ));

    // The old configured room remains inside the temporary controller,
    // but a replacement attempt hides its page and proof immediately.
    test.press(START);
    test.assert_unpublished();
    test.scan_current();
    test.press(NO_ROOM);
    test.wait_label("Test account retained; room not verified.");
    test.assert_unpublished();

    test.press(START);
    test.scan_current();
    test.press("Cancel test scan");
    test.wait_label(CANCELED);
    test.assert_unpublished();

    test.press(START);
    test.scan_current();
    let second_authority = test.confirm_current();
    assert!(first_authority != second_authority);
    let second = test.wait_page_and_pcm();
    assert_ne!(first.stats.session_id, second.stats.session_id);
    assert!(!Arc::ptr_eq(&first, &second));

    let withdrawn = test.press("Withdraw test room authorization");
    test.assert_unpublished();
    assert!(has_label(&withdrawn, AWAITING));
    assert!(!has_label(&withdrawn, ROOM));
    assert!(!has_label(&withdrawn, PCM));
    assert!(!has_label(&withdrawn, "Test messages archived: 1."));
    test.wait_label(CANCELED);
    test.assert_unpublished();

    // Close an authorized attempt outright. Even an already-captured
    // capability cannot republish a page or receipt after terminal close.
    test.press(START);
    test.scan_current();
    let closing_authority = test.confirm_current();
    assert!(second_authority != closing_authority);
    test.mounted.request_close();
    assert!(test.mounted.login.authorized_room().is_none());
    let closed = test.frame(vec![]);
    assert!(test.presented.is_none());
    assert!(!has_label(&closed, PCM));
    let mut receiver = test.retired.lock().unwrap().take().unwrap();
    assert!(receiver.page().is_none());
    assert_eq!(receiver.stage(), Stage::Closed);
    receiver.try_close(WAIT).unwrap();
    receiver.sync(&test.ctx, Some(closing_authority));
    assert!(receiver.page().is_none());
    assert_eq!(receiver.status(), Some(Status::Closed));
    assert_eq!(receiver.stage(), Stage::Closed);
    test.cleanup.finish(WAIT).unwrap();
}
