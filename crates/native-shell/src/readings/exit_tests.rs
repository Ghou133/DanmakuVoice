use super::*;
use crate::{
    Nav,
    bridge::{Bridge, Cleanup},
    navigation_tests::scene_harness,
};
use std::time::{Duration, Instant};

fn wait(mut ready: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < until, "no controller receipt");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn click(ctx: &egui::Context, label: &str, mut draw: impl FnMut(&mut Ui)) {
    let mut pos = None;
    for pressed in [None, Some(true), Some(false)] {
        let events = pressed.map_or_else(Vec::new, |pressed| {
            let pos = pos.expect("painted button");
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]
        });
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            &mut draw,
        );
        out.textures_delta.clear();
        if pressed.is_none() {
            pos = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            });
        }
    }
}

#[test]
fn saved_profile_exit_waits_for_sqlite_retry_discard_and_late_receipts() {
    for scenario in ["retry", "discard", "late", "normal"] {
        let parent = tempfile::tempdir().unwrap();
        let ctx = dictionary_test_context();
        let cleanup = Cleanup::default();
        let mut b = Bridge::open_saved(ctx.clone(), cleanup.clone(), Some(parent.path().into()));
        wait(|| b.receive().is_some());
        let revision = b.view.as_ref().unwrap().revision;
        let mut app = scene_harness(false);
        let cancel = danmakuvoice::preview_sounds::CancellationToken::new();
        b.room_cancel = Some(cancel.clone());
        app.bridge = Some(b);
        app.drawer = true;
        let mut page = ReadingsPane::default();
        // A stale baseline triggers the ordinary optimistic-concurrency UI.
        // A missing original reaches SQLite validation and returns a real rejection.
        let original = (scenario == "discard").then(|| Pair {
            from: "missing".into(),
            to: "旧读音".into(),
        });
        page.open(
            Group::Word,
            original,
            revision - u64::from(scenario == "retry"),
        );
        page.draft.as_mut().unwrap().value = Pair {
            from: "系统测试".into(),
            to: "读回验证".into(),
        };
        app.readings = Some(page);
        // A native close is intercepted in logic(), even without a visible
        // window. Then issue another close for the same outstanding request.
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let mut out = ctx.run_ui(input.clone(), |ui| {
            eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest())
        });
        out.textures_delta.clear();
        assert!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert!(cancel.is_cancelled());
        assert!(!app.exit_authorized);
        app.leave.exit_since = Some(Instant::now() - Duration::from_secs(3));
        let deadline = app.leave.exit_since;
        app.leave.request(Nav::Exit, Instant::now());
        assert_eq!(app.leave.exit_since, deadline);
        if scenario == "retry" {
            assert!(app.leave.review);
            // The user can hide the restored review and select Exit again.
            let mut out = ctx.run_ui(input, |ui| {
                eframe::App::logic(&mut app, ui.ctx(), &mut eframe::Frame::_new_kittest());
            });
            out.textures_delta.clear();
            use egui::ViewportCommand as V;
            assert_eq!(
                out.viewport_output[&egui::ViewportId::ROOT].commands,
                [
                    V::CancelClose,
                    V::Visible(true),
                    V::Minimized(false),
                    V::Focus
                ]
            );
            assert_eq!(app.leave.exit_since, deadline);
            let escape = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            ctx.run_ui(
                egui::RawInput {
                    events: vec![escape],
                    ..Default::default()
                },
                |ui| app.exit_controls(ui),
            )
            .textures_delta
            .clear();
            assert!(app.leave.dest.is_none() && !app.exit_authorized);
            let b = app.bridge.as_mut().unwrap();
            let view = &b.view.as_ref().unwrap().readings;
            let pane = app.readings.as_mut().unwrap();
            let mut edit = None;
            click(&ctx, "Retry", |ui| {
                if let Some(e) = pane.show(ui, view, true, true) {
                    edit = Some(e);
                }
            });
            b.edit_reading(edit.expect("retry emits corrected CAS"));
            app.leave.request(Nav::Exit, Instant::now());
        }
        if scenario == "late" {
            assert!(app.bridge.as_ref().unwrap().pending);
            click(&ctx, "取消退出", |ui| app.exit_controls(ui));
            wait(|| app.bridge.as_mut().unwrap().receive().is_some());
            app.navigate(&ctx);
            assert!(!app.exit_authorized && app.leave.dest.is_none());
            app.leave.request(Nav::Exit, Instant::now());
        }
        wait(|| {
            app.navigate(&ctx);
            app.exit_authorized || app.leave.review
        });
        if scenario == "discard" {
            assert!(!app.exit_authorized && app.readings.as_ref().unwrap().draft.is_some());
            click(&ctx, "放弃并退出", |ui| app.exit_controls(ui));
        }
        assert!(app.exit_authorized && app.leave.dest.is_none());
        drop(app);
        cleanup.finish(Duration::from_secs(3)).unwrap();
        let saved = danmakuvoice::OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let snapshot = saved.snapshot_since(None).unwrap();
        let rows = snapshot["rules"]["message_words"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .filter(|r| r["from"] == "系统测试" && r["to"] == "读回验证")
                .count(),
            usize::from(scenario != "discard")
        );
    }
}
