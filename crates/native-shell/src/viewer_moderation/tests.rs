use super::*;
use egui::{Event, Pos2};
use serde_json::json;

struct Panel {
    ctx: egui::Context,
    controls: Controls,
    target: ViewerTarget,
    toast: Option<Toast>,
    time: f64,
    open: bool,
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
                origin: danmakuvoice::ViewerOrigin::History(3),
                account: 10,
                uid: 20,
            },
            labels: vec![],
            toast: None,
            time: 1.,
            open: true,
            requests: vec![],
        };
        panel.frame(vec![]);
        panel
    }
    fn frame(&mut self, events: Vec<Event>) {
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(780., 580.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                if self.open
                    && let Some(req) = self.controls.show(
                        ui,
                        self.target.clone(),
                        "Viewer",
                        true,
                        true,
                        &mut self.toast,
                    )
                {
                    self.requests.push(req);
                }
                if let Some(req) = Toast::show(
                    &mut self.toast,
                    ui.ctx(),
                    |t| {
                        t.session == self.target.session
                            && t.account == self.target.account
                            && t.history == self.target.history
                    },
                    true,
                    false,
                    true,
                ) {
                    self.controls = Default::default();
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
        let req = self.take_request();
        assert_eq!(req.action, Action::Inspect);
        req.reply.send(Ok(state)).unwrap();
        self.frame(vec![]);
    }
}
fn state(permissions: [bool; 3], active: bool) -> Value {
    json!({"user_id":"20","room_id":77,"can_moderate":permissions[0],"can_blacklist":permissions[1],"can_manage_admins":permissions[2],"muted":active,"blacklisted":active,"is_admin":active})
}

#[test]
fn missing_status_can_be_rechecked_without_suggesting_a_retry_for_a_denied_role() {
    let mut denied = Panel::new();
    let mut view = state([false; 3], false);
    view["muted"] = Value::Null;
    view["blacklisted"] = Value::Null;
    view["is_admin"] = Value::Null;
    denied.inspect(view);
    assert!(
        denied
            .position("No moderation actions are available for this account in this room.")
            .is_some()
    );
    assert!(denied.position("Retry permission check").is_none());
    assert!(denied.requests.is_empty());

    for (grant, status) in [(0, "muted"), (1, "blacklisted"), (2, "is_admin")] {
        let mut panel = Panel::new();
        let mut flags = [false; 3];
        flags[grant] = true;
        let mut partial = state(flags, false);
        partial[status] = Value::Null;
        panel.inspect(partial);
        assert!(
            panel
                .position("Could not read all moderation details. Some actions are unavailable.")
                .is_some()
        );
        assert!(panel.requests.is_empty());
        panel.click("Retry permission check");
        panel.inspect(state(flags, false));
        assert!(panel.position("Retry permission check").is_none());
        assert!(panel.requests.is_empty());
    }
}

#[test]
fn one_duration_click_issues_a_write() {
    let mut p = Panel::new();
    p.inspect(state([true; 3], false));
    p.click("10 minutes");
    assert!(p.requests.is_empty());
    p.click("1 hour");
    let req = p.take_request();
    assert_eq!((req.action, req.room), (Action::MuteHour, Some(77)));
    req.reply.send(Ok(state([true; 3], true))).unwrap();
    p.frame(vec![]);
    p.open = false;
    p.controls = Default::default();
    p.frame(vec![]);
    p.click("Undo");
    let inspect = p.take_request();
    assert_eq!(
        (inspect.target, inspect.action),
        (req.target.clone(), Action::Inspect)
    );
    inspect.reply.send(Ok(state([true; 3], true))).unwrap();
    p.frame(vec![]);
    let undo = p.take_request();
    assert_eq!(
        (undo.target, undo.room, undo.action),
        (req.target, Some(77), Action::Unmute)
    );
    undo.reply.send(Ok(state([true; 3], false))).unwrap();
    p.frame(vec![]);
    assert!(p.position("User unmuted").is_some());
    assert!(p.position("Undo").is_none());
}

#[test]
fn stale_and_expired_toasts_cannot_submit_undo() {
    for change in 0..4 {
        let mut p = Panel::new();
        p.inspect(state([true; 3], false));
        p.click("1 day");
        p.take_request()
            .reply
            .send(Ok(state([true; 3], true)))
            .unwrap();
        p.frame(vec![]);
        p.open = false;
        p.frame(vec![]);
        assert!(p.position("Undo").is_some());
        match change {
            0 => p.target.session = danmakuvoice::NativeRoomSession::fixture(2),
            1 => p.target.account += 1,
            2 => p.target.history.push('2'),
            _ => p.time += 3.601,
        }
        p.frame(vec![]);
        assert!(p.toast.is_none());
        assert!(p.requests.is_empty());
    }
}

#[test]
fn epoch_change_retires_undo_even_if_the_same_account_and_room_return() {
    for field in ["account_epoch", "epoch", "selected"] {
        let mut p = Panel::new();
        p.inspect(state([true; 3], false));
        p.click("1 hour");
        p.take_request()
            .reply
            .send(Ok(state([true; 3], true)))
            .unwrap();
        p.frame(vec![]);
        p.open = false;
        p.frame(vec![]);
        p.click("Undo");
        let req = p.take_request();
        let mut scope = json!({"uid":10,"room":77,"selected":77,"epoch":1,"account_epoch":1});
        let mut pane = crate::history::HistoryPane::default();
        pane.observe_moderation_scope(Some(serde_json::from_value(scope.clone()).unwrap()));
        pane.moderation_toast = p.toast.take();
        scope[field] = json!(2);
        pane.observe_moderation_scope(Some(serde_json::from_value(scope).unwrap()));
        assert!(pane.moderation_toast.is_none());
        assert!(req.reply.send(Ok(state([true; 3], true))).is_err());
    }
}

#[test]
fn undo_requires_fresh_permission_room_and_mute_status() {
    for (permitted, active, room, uid) in [
        (false, true, 77, "20"),
        (true, false, 77, "20"),
        (true, true, 78, "20"),
        (true, true, 77, "21"),
    ] {
        let mut p = Panel::new();
        p.inspect(state([true; 3], false));
        p.click("1 hour");
        p.take_request()
            .reply
            .send(Ok(state([true; 3], true)))
            .unwrap();
        p.frame(vec![]);
        p.open = false;
        p.frame(vec![]);
        p.click("Undo");
        let mut view = state([permitted; 3], active);
        view["room_id"] = json!(room);
        view["user_id"] = json!(uid);
        p.take_request().reply.send(Ok(view)).unwrap();
        p.frame(vec![]);
        assert!(p.requests.is_empty());
        assert!(
            p.position("Room or moderation status changed. Undo unavailable.")
                .is_some()
        );
    }
}

#[test]
fn blacklist_requires_second_click_and_failure_can_retry_inspection() {
    let mut p = Panel::new();
    p.inspect(state([true; 3], false));
    p.click("Block");
    assert!(p.requests.is_empty());
    p.click("Confirm block");
    let req = p.take_request();
    assert_eq!(req.action, Action::Blacklist);
    req.reply.send(Err("fixture failure".into())).unwrap();
    p.frame(vec![]);
    p.time += 7.999;
    p.frame(vec![]);
    assert!(p.toast.is_some());
    p.time += 0.002;
    p.frame(vec![]);
    assert!(p.toast.is_none());
    p.click("Retry permission check");
    assert_eq!(p.take_request().action, Action::Inspect);
}

#[test]
fn late_reply_cannot_unlock_reconnected_card_or_self() {
    let mut p = Panel::new();
    let stale = p.take_request();
    p.target.session = danmakuvoice::NativeRoomSession::fixture(2);
    p.frame(vec![]);
    let current = p.take_request();
    assert!(stale.reply.send(Ok(state([true; 3], false))).is_err());
    p.target.uid = p.target.account;
    p.frame(vec![]);
    assert!(current.reply.send(Ok(state([true; 3], false))).is_err());
    assert!(p.requests.is_empty());
}

#[test]
fn only_known_and_permitted_status_enables_each_action() {
    for mask in 0..8 {
        let flags = [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0];
        for (active, label, action, flag) in [
            (false, "1 hour", Action::MuteHour, 0),
            (false, "1 day", Action::MuteDay, 0),
            (true, "Unmute", Action::Unmute, 0),
            (false, "Block", Action::Blacklist, 1),
            (true, "Unblock", Action::Unblacklist, 1),
            (false, "Moderator", Action::Appoint, 2),
            (true, "Moderator", Action::Dismiss, 2),
        ] {
            let mut p = Panel::new();
            p.inspect(state(flags, active));
            p.click(label);
            if action == Action::Blacklist && flags[flag] {
                p.click("Confirm block");
            }
            if flags[flag] {
                assert_eq!(p.take_request().action, action);
            } else {
                assert!(p.requests.is_empty());
            }
        }
    }
    let mut p = Panel::new();
    let mut unknown = state([true; 3], false);
    for k in ["muted", "blacklisted", "is_admin"] {
        unknown[k] = Value::Null;
    }
    p.inspect(unknown);
    for label in ["1 hour", "Block", "Moderator"] {
        p.click(label);
    }
    assert!(!p.controls.block_armed && p.requests.is_empty());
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
