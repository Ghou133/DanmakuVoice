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
    let gain = format!("{}%", view.volume);
    let voice = view
        .voices
        .current_name()
        .unwrap_or("还没有声音")
        .to_owned();
    click_settings_control(&mut app, &ctx, &gain);
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "已静音 · 0%"));
    assert!(app.bridge.as_ref().unwrap().view.as_ref().unwrap().muted);
    click_settings_control(&mut app, &ctx, "已静音 · 0%");
    assert!(settle(&mut app, &ctx).contains(&gain));
    key(&mut app, &ctx, egui::Key::Home);
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "已静音 · 0%"));
    assert_eq!(
        app.bridge.as_ref().unwrap().view.as_ref().unwrap().volume,
        0
    );
    click_settings_control(&mut app, &ctx, "已静音 · 0%");
    assert!(settle(&mut app, &ctx).contains(&gain));
    click_settings_control(&mut app, &ctx, &voice);
    assert!(app.voice_open);
    click_settings_control(&mut app, &ctx, "关闭");
    assert!(!app.voice_open);
    key(&mut app, &ctx, egui::Key::Enter);
    assert!(app.voice_open, "Enter must reactivate the dock after Close");
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}
