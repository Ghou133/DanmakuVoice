use super::*;

fn settle(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let (labels, _) = scene_frame(app, ctx, vec![]);
        if app.first_snapshot && !app.bridge.as_ref().unwrap().pending {
            return labels;
        }
        assert!(Instant::now() < deadline, "{labels:?}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn key(app: &mut App, ctx: &egui::Context, key: egui::Key) {
    for pressed in [true, false] {
        scene_frame(
            app,
            ctx,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
}

#[test]
fn c10_dock_input() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open_with_output(
        ctx.clone(),
        cleanup.clone(),
        true,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(48_000, 480),
        ),
    ));
    settle(&mut app, &ctx);
    let view = app.bridge.as_ref().unwrap().view.as_ref().unwrap();
    let gain = view.volume;
    let voice = view.voices.current_name().unwrap_or("选择声音").to_owned();
    let line = egui::pos2(586., 645.);
    for pressed in [true, false] {
        scene_frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(line),
                egui::Event::PointerButton {
                    pos: line,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "已静音"));
    click_settings_control(&mut app, &ctx, "已静音");
    settle(&mut app, &ctx);
    key(&mut app, &ctx, egui::Key::Home);
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "0"));
    assert_eq!(
        app.bridge.as_ref().unwrap().view.as_ref().unwrap().volume,
        0
    );
    key(&mut app, &ctx, egui::Key::End);
    settle(&mut app, &ctx);
    assert_eq!(
        app.bridge.as_ref().unwrap().view.as_ref().unwrap().volume,
        gain
    );
    click_settings_control(&mut app, &ctx, &voice);
    assert!(app.voice_open);
    key(&mut app, &ctx, egui::Key::Escape);
    assert!(!app.voice_open);
    key(&mut app, &ctx, egui::Key::Enter);
    assert!(app.voice_open);
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}
