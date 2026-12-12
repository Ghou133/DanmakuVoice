use super::*;
use egui::{Event, Pos2, Rect, vec2};
use serde_json::json;

fn snapshot() -> Value {
    json!({
        "preferences": {"broadcast_console":true},
        "account": {"user_id":42, "name":"Moon"},
        "broadcast": {
            "scope":{"uid":42,"account_epoch":3,"selected":88,"room":77,"epoch":9},
            "busy":false,
            "room":{"room_id":77,"title":"Original","area_id":86,"live_status":0},
            "areas":[{"name":"A very long category name in a narrow drawer","children":[
                {"id":86,"name":"First"},{"id":87,"name":"A very long subcategory name"}
            ]}],
            "last_session":{"ended_observed_at":1791028805,"seconds":3720,"messages":15,"unique_viewers":4}
        }
    })
}

#[test]
fn console_summary_and_elapsed_time_use_only_the_observed_owner_session() {
    let mut data = snapshot();
    let read = |data: &Value| ConsoleView::read(data).unwrap();
    let room = read(&data);
    assert!(room.auto_refresh_allowed());
    assert_eq!(room.live_clock(20), None);
    let [when, counts] = room.last_session_lines(false).unwrap();
    assert!(when.starts_with("上一场 · ") && when.ends_with(" · 1 小时 2 分"));
    assert_eq!(counts, "15 句弹幕 · 4 位朋友说过话");
    let [when, counts] = room.last_session_lines(true).unwrap();
    assert!(when.starts_with("Last stream · ") && when.ends_with(" · 1h 2m"));
    assert_eq!(counts, "15 messages · 4 people chatted");

    data["broadcast"]["last_session"] = json!({"ended_observed_at":1791028805,"messages":1});
    let [when, counts] = read(&data).last_session_lines(true).unwrap();
    assert_eq!(when.matches('·').count(), 1);
    assert_eq!(counts, "1 message");
    for invalid in [
        Value::Null,
        json!({"ended_observed_at":0,"messages":12}),
        json!({"ended_observed_at":1791028805,"messages":-1}),
        json!({"ended_observed_at":1791028805,"messages":1,"seconds":-1}),
    ] {
        data["broadcast"]["last_session"] = invalid;
        assert_eq!(read(&data).last_session_lines(false), None);
    }

    let mut data = snapshot();
    data["broadcast"]["room"]["live_status"] = json!(1);
    assert!(read(&data).is_live());
    assert_eq!(read(&data).last_session_lines(true), None);
    assert_eq!(read(&data).live_clock(91062), None);
    data["broadcast"]["room"]["live_since"] = json!(1000);
    assert_eq!(read(&data).live_clock(999), None);
    assert_eq!(read(&data).live_clock(91062).as_deref(), Some("25:01:02"));
    data["broadcast"]["room"]["live_status"] = json!(2);
    assert!(!read(&data).is_live());
    assert_eq!(read(&data).live_clock(91062), None);

    for (path, value) in [
        ("/account/user_id", json!(11)),
        ("/broadcast/room/room_id", json!(88)),
        ("/broadcast/scope/room", Value::Null),
        ("/broadcast/scope/uid", Value::Null),
        ("/preferences/broadcast_console", json!(false)),
        ("/broadcast/busy", json!(true)),
        ("/broadcast/face_kind", json!("pending")),
        ("/broadcast/face_waits", json!(true)),
        ("/broadcast/face_image", json!("pending")),
    ] {
        let mut data = snapshot();
        data["broadcast"]["face_kind"] = Value::Null;
        data["broadcast"]["face_image"] = Value::Null;
        data["broadcast"]["face_waits"] = json!(false);
        *data.pointer_mut(path).unwrap() = value;
        let blocked = read(&data);
        assert!(!blocked.auto_refresh_allowed(), "{path}");
        if path.contains("user_id") || path.contains("room_id") || path.contains("scope") {
            assert_eq!(blocked.last_session_lines(true), None, "{path}");
        }
    }
}

// Paint the shipped controls and stop at their command boundary. No worker,
// account, service or window is created by this harness.
struct Drawer {
    pane: ConsolePane,
    ctx: egui::Context,
    english: bool,
}

impl Drawer {
    fn new(english: bool) -> Self {
        Self {
            pane: ConsolePane {
                open: true,
                ..Default::default()
            },
            ctx: egui::Context::default(),
            english,
        }
    }

    fn frame(
        &mut self,
        view: &ConsoleView,
        events: Vec<Event>,
    ) -> (Vec<(String, Pos2)>, Option<ConsoleAction>) {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(302., 680.));
        let mut action = None;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                crate::drawer::style(ui, !self.english);
                crate::settings_ui::apply(ui);
                if let Some(next) = self.pane.show(ui, view, true, self.english).1 {
                    assert!(action.replace(next).is_none());
                }
            },
        );
        output.textures_delta.clear();
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape {
                    let center = t.pos + t.galley.size() * 0.5;
                    if bounds.intersect(shape.clip_rect).contains(center) {
                        return Some((t.galley.text().to_owned(), center));
                    }
                }
                None
            })
            .collect();
        (labels, action)
    }

    fn labels(&mut self, view: &ConsoleView) -> Vec<(String, Pos2)> {
        let (labels, action) = self.frame(view, vec![]);
        assert!(action.is_none());
        labels
    }

    fn click(&mut self, view: &ConsoleView, label: &str) -> ConsoleAction {
        let pos = locate(&self.labels(view), label);
        let button = |pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        assert!(self.frame(view, button(true)).1.is_none());
        self.frame(view, button(false))
            .1
            .unwrap_or_else(|| panic!("inactive {label}"))
    }
}

fn locate(labels: &[(String, Pos2)], text: &str) -> Pos2 {
    labels
        .iter()
        .find(|(s, _)| s == text)
        .unwrap_or_else(|| panic!("missing {text} in {labels:?}"))
        .1
}

#[test]
fn console_clock_wraps_below_a_long_owner_room_and_disappears_on_replay() {
    for english in [false, true] {
        let tr = |zh, en| if english { en } else { zh };
        let mut data = snapshot();
        data["broadcast"]["room"]["room_id"] = json!(u64::MAX);
        data["broadcast"]["scope"]["room"] = json!(u64::MAX);
        let mut drawer = Drawer::new(english);
        let offline = ConsoleView::read(&data).unwrap();
        assert!(matches!(
            drawer.click(&offline, tr("开播", "Go live")),
            ConsoleAction::Start(86)
        ));
        data["broadcast"]["room"]["live_status"] = json!(1);
        data["broadcast"]["room"]["live_since"] = json!(chrono::Utc::now().timestamp() - 3661);
        let live = ConsoleView::read(&data).unwrap();
        drawer.pane.settle(
            offline.scope,
            &live,
            Ok(ConsoleOutcome::Updated(Value::Null)),
        );
        let labels = drawer.labels(&live);
        let heading = locate(
            &labels,
            &format!(
                "{} {} · {}",
                tr("本人直播间", "My room"),
                u64::MAX,
                tr("直播中", "Live")
            ),
        );
        let clock = labels
            .iter()
            .find(|(s, _)| s.matches(':').count() == 2)
            .unwrap()
            .1;
        assert!(
            clock.y > heading.y && clock.y < locate(&labels, tr("直播标题", "Broadcast title")).y
        );
        locate(&labels, tr("已开播", "You’re live."));
        assert!(matches!(
            drawer.click(&live, tr("下播", "End stream")),
            ConsoleAction::Stop
        ));
        data["broadcast"]["room"]["live_status"] = json!(2);
        let replay = ConsoleView::read(&data).unwrap();
        drawer.pane.settle(
            live.scope,
            &replay,
            Ok(ConsoleOutcome::Updated(Value::Null)),
        );
        let labels = drawer.labels(&replay);
        locate(
            &labels,
            &format!(
                "{} {} · {}",
                tr("本人直播间", "My room"),
                u64::MAX,
                tr("轮播中", "Replay")
            ),
        );
        locate(&labels, tr("已下播", "Broadcast ended."));
        assert!(!labels.iter().any(|(s, _)| s.matches(':').count() == 2));
    }
}

#[test]
fn console_failed_title_save_stays_by_the_operated_fields_and_can_be_retried() {
    for english in [false, true] {
        let tr = |zh, en| if english { en } else { zh };
        let mut view = ConsoleView::read(&snapshot()).unwrap();
        let mut drawer = Drawer::new(english);
        drawer.pane.draft = Some((view.scope, "Draft".into(), 87));
        let save = tr("保存标题与分区", "Save title and category");
        let error = "B站接口返回错误码 -400 [DV-B04]";
        assert!(
            matches!(drawer.click(&view, save), ConsoleAction::Update { title, area:87 } if title=="Draft")
        );
        drawer.pane.settle(view.scope, &view, Err(error.into()));
        let labels = drawer.labels(&view);
        let failure = locate(&labels, tr(error, "Bilibili returned error -400 [DV-B04]"));
        assert!(failure.y > locate(&labels, save).y);
        assert!(
            failure.y
                < locate(
                    &labels,
                    tr(
                        "开播时会一并保存标题与分区。",
                        "Going live will also save the title and category."
                    )
                )
                .y
        );
        locate(&labels, "Draft");
        locate(
            &labels,
            tr("本人直播间 77 · 未开播", "My room 77 · Offline"),
        );
        locate(&labels, tr("弹幕接收房间设为 88", "Chat room set to 88"));
        locate(
            &labels,
            tr(
                "15 句弹幕 · 4 位朋友说过话",
                "15 messages · 4 people chatted",
            ),
        );
        assert!(
            matches!(drawer.click(&view, save), ConsoleAction::Update { title, area:87 } if title=="Draft")
        );
        view.title = "Draft".into();
        view.area = 87;
        drawer
            .pane
            .settle(view.scope, &view, Ok(ConsoleOutcome::Updated(Value::Null)));
        let labels = drawer.labels(&view);
        locate(&labels, tr("已保存标题与分区", "Title and category saved."));
        assert!(
            !labels
                .iter()
                .any(|(s, _)| s.contains("DV-B04") || s == save)
        );
    }
}

#[test]
fn console_read_failure_retries_only_the_own_room_and_expiry_drops_private_state() {
    for english in [false, true] {
        let tr = |zh, en| if english { en } else { zh };
        let mut drawer = Drawer::new(english);
        let mut data = snapshot();
        let loaded = ConsoleView::read(&data).unwrap();
        data["broadcast"]["scope"]["room"] = Value::Null;
        data["broadcast"]["room"] = Value::Null;
        let initial = ConsoleView::read(&data).unwrap();
        let load = tr("读取本人直播间", "Load my room");
        let retry = tr("重试", "Retry");
        assert!(matches!(
            drawer.click(&initial, load),
            ConsoleAction::Refresh
        ));
        drawer
            .pane
            .settle(initial.scope, &initial, Err("网络请求失败 [DV-B03]".into()));
        locate(
            &drawer.labels(&initial),
            tr("读取开播状态失败", "Could not load your broadcast status."),
        );
        assert!(matches!(
            drawer.click(&initial, retry),
            ConsoleAction::Refresh
        ));
        drawer.pane.settle(
            initial.scope,
            &loaded,
            Ok(ConsoleOutcome::Updated(Value::Null)),
        );
        locate(
            &drawer.labels(&loaded),
            tr("已读取本人直播间", "Your room is up to date."),
        );
        assert!(matches!(
            drawer.click(&loaded, load),
            ConsoleAction::Refresh
        ));
        drawer
            .pane
            .settle(loaded.scope, &loaded, Err("网络请求失败 [DV-B03]".into()));
        assert!(matches!(
            drawer.click(&loaded, retry),
            ConsoleAction::Refresh
        ));

        data["broadcast"]["scope"]["epoch"] = json!(10);
        let expired = ConsoleView::read(&data).unwrap();
        let expiry = "B站登录已失效，请重新扫码 [DV-B09]";
        drawer
            .pane
            .settle(loaded.scope, &expired, Err(expiry.into()));
        assert!(drawer.pane.draft.is_none() && !drawer.pane.showing_private_content());
        let labels = drawer.labels(&expired);
        locate(&labels, tr("返回账号页", "Back to account"));
        assert!(labels.iter().any(|(s, _)| s.contains("DV-B09")));
        assert!(matches!(
            drawer.click(&expired, retry),
            ConsoleAction::Refresh
        ));

        data["broadcast"]["scope"]["account_epoch"] = json!(4);
        let changed = ConsoleView::read(&data).unwrap();
        drawer
            .pane
            .settle(expired.scope, &changed, Err(expiry.into()));
        assert!(!drawer.pane.is_open() && drawer.pane.message.original.is_empty());
    }
}
