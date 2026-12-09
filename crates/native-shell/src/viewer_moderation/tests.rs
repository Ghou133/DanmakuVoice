use super::*;
use egui::{Event, Pos2};
use serde_json::json;

struct Panel {
    ctx: egui::Context,
    controls: Controls,
    target: ViewerTarget,
    labels: Vec<(String, Pos2)>,
    requests: Vec<Request>,
}

impl Panel {
    fn new() -> Self {
        let mut panel = Self {
            ctx: Default::default(),
            controls: Default::default(),
            target: ViewerTarget {
                session: danmakuvoice::NativeRoomSession::fixture(1),
                history: "archive".into(),
                sequence: 3,
                account: 10,
                uid: 20,
            },
            labels: vec![],
            requests: vec![],
        };
        panel.frame(vec![]);
        panel
    }
    fn frame(&mut self, events: Vec<Event>) {
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                if let Some(req) = self.controls.show(ui, self.target.clone(), true, true) {
                    self.requests.push(req);
                }
            },
        );
        out.textures_delta.clear();
        self.labels = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().into(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect();
    }
    fn position(&self, label: &str) -> Option<Pos2> {
        self.labels
            .iter()
            .find(|(s, _)| s == label)
            .map(|(_, p)| *p)
    }
    fn click(&mut self, label: &str) {
        let pos = self
            .position(label)
            .unwrap_or_else(|| panic!("missing {label}: {:?}", self.labels));
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]);
        }
        self.frame(vec![]);
    }
    fn take_request(&mut self) -> Request {
        assert_eq!(self.requests.len(), 1);
        self.requests.pop().unwrap()
    }
    fn inspect(&mut self, state: Value) {
        self.click("Check permissions");
        let req = self.take_request();
        assert_eq!(req.action, Action::Inspect);
        req.reply.send(Ok(state)).unwrap();
        self.frame(vec![]);
    }
    fn confirm(&mut self, label: &str) -> Request {
        self.click(label);
        assert!(self.requests.is_empty());
        self.click(&format!("Confirm · {label}"));
        self.take_request()
    }
}

fn state(permissions: [bool; 3], active: bool) -> Value {
    json!({"room_id":77,"can_moderate":permissions[0],"can_blacklist":permissions[1],"can_manage_admins":permissions[2],"muted":active,"blacklisted":active,"is_admin":active})
}
const ACTION_LABELS: [&str; 7] = [
    "Mute 1 hour",
    "Mute 1 day",
    "Unmute",
    "Blacklist",
    "Remove blacklist",
    "Appoint moderator",
    "Dismiss moderator",
];

#[test]
fn moderation_duration_confirmation_and_undo() {
    let mut p = Panel::new();
    p.inspect(state([true; 3], false));
    p.click("10 minutes");
    assert!(p.requests.is_empty());
    let req = p.confirm("Mute 1 hour");
    assert_eq!(
        (req.action, req.room, req.target.uid),
        (Action::MuteHour, Some(77), 20)
    );
    req.reply.send(Ok(state([true; 3], true))).unwrap();
    p.frame(vec![]);
    p.click("Undo");
    let undo = p.take_request();
    assert_eq!(
        (undo.action, undo.room, undo.target),
        (Action::Unmute, Some(77), req.target)
    );
    undo.reply.send(Ok(state([true; 3], false))).unwrap();
    p.frame(vec![]);
    assert!(p.position("Mute removed").is_some());
    assert!(p.position("Undo").is_none());
}

#[test]
fn moderation_blacklist_cancel_rearm_and_failure() {
    let mut p = Panel::new();
    p.inspect(state([false, true, false], false));
    p.click("Blacklist");
    assert!(p.requests.is_empty());
    p.click("Cancel");
    let req = p.confirm("Blacklist");
    assert_eq!(req.action, Action::Blacklist);
    req.reply.send(Err("fixture failure".into())).unwrap();
    for _ in 0..5 {
        p.frame(vec![]);
    }
    assert!(p.position("fixture failure").is_some());
    assert!(p.requests.is_empty());
    assert!(p.position("Blacklist").is_none());
}

#[test]
fn moderation_late_reply_cannot_unlock_reconnected_card() {
    let mut p = Panel::new();
    p.click("Check permissions");
    let old = p.take_request();
    p.target.session = danmakuvoice::NativeRoomSession::fixture(2);
    p.frame(vec![]);
    p.click("Check permissions");
    let current = p.take_request();
    assert!(old.reply.send(Ok(state([true; 3], false))).is_err());
    p.frame(vec![]);
    assert!(
        ACTION_LABELS
            .iter()
            .all(|label| p.position(label).is_none())
    );
    current
        .reply
        .send(Ok(state([false, true, false], false)))
        .unwrap();
    p.frame(vec![]);
    assert!(p.position("Blacklist").is_some());
}

#[test]
fn moderation_unknown_and_self_actions_are_unavailable() {
    let mut p = Panel::new();
    let mut unknown = state([true; 3], false);
    for key in ["muted", "blacklisted", "is_admin"] {
        unknown[key] = Value::Null;
    }
    p.inspect(unknown);
    assert!(
        ACTION_LABELS
            .iter()
            .all(|label| p.position(label).is_none())
    );
    p.target.uid = p.target.account;
    p.frame(vec![]);
    assert!(p.position("Check permissions").is_none());
}

#[test]
fn moderation_permissions_and_current_status_control_each_action() {
    for mask in 0..8 {
        let flags = [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0];
        for active in [false, true] {
            let mut p = Panel::new();
            p.inspect(state(flags, active));
            let [m, b, a] = flags;
            for ((label, applies), permitted) in ACTION_LABELS
                .into_iter()
                .zip([!active, !active, active, !active, active, !active, active])
                .zip([m, m, m, b, b, a, a])
            {
                assert_eq!(
                    p.position(label).is_some(),
                    applies,
                    "{label} mask={mask} active={active}"
                );
                if applies {
                    p.click(label);
                    assert_eq!(p.controls.armed.is_some(), permitted, "{label} mask={mask}");
                    assert!(p.requests.is_empty());
                    if permitted {
                        p.click("Cancel");
                    }
                }
            }
        }
    }
}

#[test]
fn moderation_clicked_card_reaches_worker_and_offline_controller_refuses() {
    use crate::bridge::{Bridge, Cleanup};
    let mut panel = Panel::new();
    let cleanup = Cleanup::default();
    let mut bridge = Bridge::open_with_output(
        panel.ctx.clone(),
        cleanup.clone(),
        false,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 512),
        ),
    );
    let wait = |bridge: &mut Bridge| {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while bridge.pending {
            bridge.receive();
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    };
    wait(&mut bridge);
    panel.click("Check permissions");
    bridge.moderate_viewer(panel.take_request());
    assert!(bridge.pending);
    wait(&mut bridge);
    panel.frame(vec![]);
    assert!(
        panel
            .controls
            .error
            .as_deref()
            .unwrap()
            .contains("接收会话或账号已变化")
    );
    drop(bridge);
    cleanup.finish(std::time::Duration::from_secs(4)).unwrap();
}
