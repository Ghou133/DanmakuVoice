use super::*;
use crate::broadcast_console::ConsoleView;
use danmakuvoice::native_console::{ConsoleAction, ConsoleOutcome, ConsoleScope};
use eframe::egui::{self, Event, Key, Modifiers};
use serde_json::json;

#[path = "lake_title_capture.rs"]
mod capture;

struct Lake {
    app: crate::App,
    ctx: egui::Context,
    size: egui::Vec2,
    focus: bool,
    capture: capture::Capture,
}
impl Lake {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let mut app = crate::navigation_tests::scene_harness(false);
        app.header.read = || "2026-10-16T20:00:00".parse().unwrap();
        Self {
            app,
            ctx,
            size: egui::vec2(1040., 740.),
            focus: true,
            capture: Default::default(),
        }
    }
    fn bridge(&mut self) -> &mut Bridge {
        self.app.bridge.as_mut().unwrap()
    }
    fn frame(&mut self, mut events: Vec<Event>) -> egui::FullOutput {
        // Every simulated keystroke is a tap. A held key becomes a repeat in egui.
        let releases: Vec<_> = events
            .iter()
            .filter_map(|event| {
                if let Event::Key { pressed: true, .. } = event {
                    let mut release = event.clone();
                    if let Event::Key { pressed, .. } = &mut release {
                        *pressed = false;
                    }
                    Some(release)
                } else {
                    None
                }
            })
            .collect();
        events.extend(releases);
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                focused: self.focus,
                events,
                ..Default::default()
            },
            |ui| eframe::App::ui(&mut self.app, ui, &mut eframe::Frame::_new_kittest()),
        );
        if std::env::var_os("LAKE_EDITOR_CAPTURES").is_some() {
            self.capture.textures(&output);
        }
        output.textures_delta.clear();
        output
    }
    fn shot(&mut self, name: &str) {
        let output = self.frame(vec![]);
        if let Some(dir) = std::env::var_os("LAKE_EDITOR_CAPTURES") {
            self.capture.save(
                &self.ctx,
                &output,
                self.size,
                &std::path::PathBuf::from(dir).join(format!("{name}.png")),
            );
        }
    }
    fn locate(&mut self, label: &str) -> Option<egui::Pos2> {
        self.frame(vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
    }
    fn click_at(&mut self, pos: egui::Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
    fn click(&mut self, label: &str) {
        let pos = self
            .locate(label)
            .unwrap_or_else(|| panic!("missing {label}"));
        self.click_at(pos);
    }
    fn replace_text(&mut self, value: &str) {
        self.frame(vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Text(value.into()),
        ]);
    }
}
fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
fn room(scope: ConsoleScope, title: &str) -> ConsoleView {
    ConsoleView::read(&json!({"account":{"user_id":42,"name":"River"},"broadcast":{"scope":scope,
        "room":{"title":title,"area_id":86}, "areas":[{"name":"Music","children":[{"id":86,"name":"Piano"}]},
        {"name":"Games","children":[{"id":91,"name":"Puzzle"},{"id":92,"name":"Chess"}]}]}})).unwrap()
}

// No worker, service or audio backend. Exercise the shipped App::ui, with
// explicit reads/writes captured at its normal command/receipt boundary.
#[test]
fn ordinary_header_edits_the_lake_and_rejects_obsolete_receipts() {
    let mut lake = Lake::new();
    let (tx, mut commands) = mpsc::channel(1);
    let result = Arc::new(Mutex::new(None));
    let mut bridge = Bridge::connected(
        crate::version_row::VersionRow::new().0,
        tx,
        Some(crate::native_login_trial_host::NativeLoginTrialHost::saved().0),
        Default::default(),
        result.clone(),
        Default::default(),
    );
    let mut view = View::read(
        OfflinePreview::open()
            .unwrap()
            .snapshot_since(None)
            .unwrap(),
    )
    .unwrap();
    let mut scope = ConsoleScope::default();
    scope.uid = Some(42);
    scope.room = Some(123);
    scope.selected = Some(123);
    view.console = room(scope, "Quiet lake");
    view.moderation_enabled = true;
    view.day = Some(false);
    view.english = false;
    *result.lock().unwrap() = Some(Reply::View(Ok(view.clone())));
    bridge.pending = true;
    lake.app.bridge = Some(bridge);
    let header = view.console.lake_room.clone();
    lake.frame(vec![]);
    lake.shot("ordinary-preparation");
    lake.bridge().view.as_mut().unwrap().moderation_enabled = false;
    lake.click(&header);
    assert!(lake.bridge().lake_editor.is_none());
    assert!(commands.try_recv().is_err());
    lake.bridge().view.as_mut().unwrap().moderation_enabled = true;
    lake.frame(vec![]);
    lake.click_at(egui::pos2(114., 440.));
    assert!(lake.locate("Quiet lake").is_some());
    lake.click_at(egui::pos2(30., 245.));
    assert!(lake.bridge().lake_editor.is_none());
    lake.click(&header);
    assert!(!lake.app.drawer);
    assert!(lake.locate("Quiet lake").is_some());
    lake.shot("ordinary-open-1040");
    let focused = lake
        .ctx
        .memory(|m| m.focused())
        .expect("header focuses title");
    lake.replace_text("  ");
    lake.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    lake.click("好了");
    assert!(commands.try_recv().is_err());
    lake.click("  ");
    lake.replace_text("星".repeat(45).as_str());
    assert!(lake.locate("40 / 40").is_some());
    lake.replace_text("Edited lake");
    lake.frame(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "xing".into(),
        active_range_chars: None,
    })]);
    lake.frame(vec![
        Event::Ime(egui::ImeEvent::Commit("星".into())),
        key(Key::Enter, Modifiers::NONE),
    ]);
    assert!(commands.try_recv().is_err());
    lake.frame(vec![key(Key::A, Modifiers::COMMAND)]);
    let range = {
        egui::text_edit::TextEditState::load(&lake.ctx, focused)
            .unwrap()
            .cursor
            .char_range()
    };
    assert!(!range.unwrap().is_empty());
    lake.focus = false;
    lake.frame(vec![Event::WindowFocused(false)]);
    lake.focus = true;
    lake.frame(vec![Event::WindowFocused(true)]);
    assert_eq!(lake.ctx.memory(|m| m.focused()), Some(focused));
    assert_eq!(
        egui::text_edit::TextEditState::load(&lake.ctx, focused)
            .unwrap()
            .cursor
            .char_range(),
        range
    );
    assert!(lake.locate("Edited lake星").is_some());
    lake.click("Music");
    lake.click("Games");
    lake.click("Puzzle");
    lake.click("Chess");
    lake.click("Chess");
    for _ in 0..15 {
        lake.frame(vec![]);
    }
    lake.shot("ordinary-category");
    lake.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(lake.bridge().lake_editor.is_some());
    lake.click("好了");
    assert!(
        matches!(commands.try_recv(),Ok(Command::Console(ConsoleHost::Lake,s,ConsoleAction::Update{title,area:92})) if s==scope && title=="Edited lake星")
    );
    lake.frame(vec![]);
    assert!(commands.try_recv().is_err());
    *result.lock().unwrap() = Some(Reply::Console(
        ConsoleHost::Lake,
        scope,
        Err("Fixture rejection".into()),
        Ok(view.clone()),
    ));
    assert!(lake.locate("Fixture rejection").is_some());
    assert!(lake.locate("Chess").is_some());
    lake.shot("ordinary-failed-save");
    lake.click("好了");
    assert!(matches!(
        commands.try_recv(),
        Ok(Command::Console(
            ConsoleHost::Lake,
            _,
            ConsoleAction::Update { area: 92, .. }
        ))
    ));
    lake.click("Edited lake星");
    lake.replace_text("Next draft");
    view.console = room(scope, "Edited lake星");
    *result.lock().unwrap() = Some(Reply::Console(
        ConsoleHost::Lake,
        scope,
        Ok(ConsoleOutcome::Updated(json!({}))),
        Ok(view.clone()),
    ));
    assert!(lake.locate("Next draft").is_some());
    assert!(lake.locate("Fixture rejection").is_none());
    lake.size = egui::vec2(780., 580.);
    lake.app.options.day = true;
    lake.bridge().view.as_mut().unwrap().english = true;
    lake.shot("ordinary-light-en-780");
    lake.click("Cancel");
    assert!(lake.bridge().lake_editor.is_none());
    lake.click(&header);
    assert!(lake.locate("Edited lake星").is_some());
    lake.replace_text("Save this");
    lake.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(
        matches!(commands.try_recv(),Ok(Command::Console(ConsoleHost::Lake,_,ConsoleAction::Update{title,..})) if title=="Save this")
    );
    view.console = room(scope, "Save this");
    *result.lock().unwrap() = Some(Reply::Console(
        ConsoleHost::Lake,
        scope,
        Ok(ConsoleOutcome::Updated(json!({}))),
        Ok(view.clone()),
    ));
    lake.frame(vec![]);
    assert!(lake.bridge().lake_editor.is_none());
    lake.click(&header);
    lake.replace_text("Obsolete draft");
    lake.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(matches!(
        commands.try_recv(),
        Ok(Command::Console(
            ConsoleHost::Lake,
            _,
            ConsoleAction::Update { .. }
        ))
    ));
    let mut next = scope;
    next.uid = Some(43);
    next.room = Some(456);
    let mut current = view.clone();
    current.console = room(next, "Other room");
    *result.lock().unwrap() = Some(Reply::View(Ok(current)));
    lake.frame(vec![]);
    assert!(lake.bridge().lake_editor.is_none());
    lake.click(&header);
    lake.replace_text("Private new draft");
    *result.lock().unwrap() = Some(Reply::Console(
        ConsoleHost::Lake,
        scope,
        Err("late".into()),
        Ok(view),
    ));
    assert!(lake.locate("Private new draft").is_some());
    assert_eq!(lake.bridge().view.as_ref().unwrap().console.scope, next);
    assert!(matches!(commands.try_recv(), Ok(Command::Refresh)));
    lake.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(lake.bridge().lake_editor.is_none());
    assert!(!lake.app.drawer);
}
#[cfg(all(windows, feature = "qa-fixtures"))]
#[test]
fn loopback_owner_save_and_face_challenge_through_window_controls() {
    use std::time::{Duration, Instant};
    let mut title = String::from("Fixture rehearsal");
    let mut attempts = 0;
    let mut starts = 0;
    let (poll_started, polling) = std::sync::mpsc::channel();
    let (release_check, await_release) = std::sync::mpsc::channel();
    let platform = crate::test_platform::Platform::open(move |path, body| match path {
        "/room/v2/Room/room_id_by_uid" => json!({"code":0,"data":{"room_id":123}}),
        "/room/v1/Room/get_info" => {
            json!({"code":0,"data":{"uid":42,"room_id":123,"title":title,"parent_area_id":2,"area_id":86,"live_status":0}})
        }
        "/room/v1/Area/getList" => {
            json!({"code":0,"data":[{"id":"2","name":"Music","list":[{"id":"86","name":"Piano","lock_status":"0"}]}]})
        }
        "/room/v1/Room/update" => {
            assert!(
                body.contains("room_id=123")
                    && body.contains("area_id=86")
                    && body.contains("title=Revised")
            );
            attempts += 1;
            if attempts == 1 {
                json!({"code":-400})
            } else {
                title = "Revised".into();
                json!({"code":0})
            }
        }
        p if p.ends_with("getHomePageLiveVersion") => {
            json!({"code":0,"data":{"build":9999,"curr_version":"9.9.9"}})
        }
        "/room/v1/Room/startLive" => {
            starts += 1;
            if starts == 1 {
                json!({"code":60024,"data":{"qr":"https://live.bilibili.com/fixture-qr"}})
            } else {
                json!({"code":0,"data":{"rtmp":{"addr":"rtmp://live-push.bilivideo.com/fixture/","code":"?streamname=fixture-only&key=placeholder"}}})
            }
        }
        "/xlive/app-blink/v1/preLive/IsUserIdentifiedByFaceAuth" => {
            poll_started.send(()).unwrap();
            await_release.recv_timeout(Duration::from_secs(5)).unwrap();
            json!({"code":0,"data":{"is_identified":true}})
        }
        "/x/web-interface/nav" => json!({"code":-400}),
        "/x/emote/user/panel/web" => json!({"code":0,"data":{"packages":[]}}),
        other => panic!("unexpected fixture request {other}"),
    });
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().to_owned();
    let port = platform.port;
    let cleanup = Cleanup::default();
    let mut lake = Lake::new();
    let mut bridge = Bridge::open_worker(
        lake.ctx.clone(),
        cleanup.clone(),
        false,
        AuditionOutput::Memory(danmakuvoice_engine::audio::AudioWriter::memory_fixture(
            24000, 512,
        )),
        false,
        move || {
            let preview = OfflinePreview::open_account_profile(Some(&path))?;
            preview.seed_broadcast_fixture(port)?;
            preview.inject_chat_fixture(port)?;
            preview.inject_obs_process(|_| panic!("unexpected OBS launch"))?;
            Ok(preview)
        },
    );
    // Supply the signed-in UI boundary without launching the overlay or login worker.
    bridge.login = Some(crate::native_login_trial_host::NativeLoginTrialHost::saved().0);
    lake.app.bridge = Some(bridge);
    let wait = |lake: &mut Lake| {
        let until = Instant::now() + Duration::from_secs(10);
        while lake.bridge().pending {
            lake.frame(vec![]);
            assert!(Instant::now() < until, "fixture receipt timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(lake.bridge().error.is_none(), "{:?}", lake.bridge().error);
    };
    wait(&mut lake);
    let v = lake.bridge().view.as_ref().unwrap();
    assert!(!v.obs_settings.enabled);
    assert!(v.console.scope.room.is_none());
    let header = v.console.lake_room.clone();
    lake.click(&header);
    wait(&mut lake);
    assert!(lake.locate("Fixture rehearsal").is_some());
    assert!(!lake.app.drawer);
    lake.replace_text("Revised");
    lake.click("好了");
    wait(&mut lake);
    assert!(lake.locate("Revised").is_some());
    lake.click("好了");
    wait(&mut lake);
    assert!(lake.bridge().lake_editor.is_none());
    lake.click(&header);
    assert!(lake.locate("Revised").is_some());
    lake.click("取消");
    lake.click_at(egui::pos2(881., 20.));
    lake.click("直播间");
    lake.click("开播台");
    lake.click("开播");
    wait(&mut lake);
    assert!(lake.locate("FACE CHECK").is_some());
    lake.shot("fixture-face-console");
    let until = Instant::now() + Duration::from_secs(8);
    while polling.try_recv().is_err() {
        lake.frame(vec![]);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(15));
    }
    lake.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(lake.locate("FACE CHECK").is_none());
    release_check.send(()).unwrap();
    wait(&mut lake);
    assert!(lake.locate("FACE CHECK").is_none());
    lake.shot("fixture-face-dismissed");
    lake.click("开播");
    wait(&mut lake);
    let key = "?streamname=fixture-only&key=placeholder";
    assert!(lake.locate(key).is_none());
    lake.click("临时显示推流信息");
    wait(&mut lake);
    assert!(lake.locate(key).is_some());
    lake.app.reduced = false;
    lake.frame(vec![]);
    lake.click_at(egui::pos2(881., 20.));
    assert!(!lake.app.drawer);
    lake.shot("fixture-private-drawer-exit");
    for _ in 0..30 {
        assert!(
            lake.locate(key).is_none(),
            "closed drawer replayed the revealed key"
        );
    }
    wait(&mut lake);
    lake.app.reduced = true;
    lake.click_at(egui::pos2(881., 20.));
    lake.click("直播间");
    lake.click("开播台");
    assert!(lake.locate(key).is_none());
    assert!(lake.locate("临时显示推流信息").is_none());
    drop(lake);
    cleanup.finish(Duration::from_secs(5)).unwrap();
    let writes = platform.finish();
    println!("Synthetic platform writes: {writes:?}");
    assert_eq!(
        writes,
        [
            "/room/v1/Room/update",
            "/room/v1/Room/update",
            "/room/v1/Room/startLive",
            "/xlive/app-blink/v1/preLive/IsUserIdentifiedByFaceAuth",
            "/room/v1/Room/startLive"
        ]
    );
}
