use super::*;

fn press(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn depth_return_keys_reach_the_rendered_surface() {
    for key in [egui::Key::PageUp, egui::Key::Escape] {
        let ctx = egui::Context::default();
        fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(true);
        let bottom = |labels: &[String]| labels.iter().any(|label| label == "湖底");
        assert!(bottom(&scene_frame(&mut app, &ctx, vec![]).0));
        scene_frame(&mut app, &ctx, vec![press(key)]);
        assert!(!bottom(&scene_frame(&mut app, &ctx, vec![]).0), "{key:?}");
    }
}

#[cfg(all(windows, feature = "qa-fixtures"))]
#[test]
fn depth_down_requires_session_messages() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let mut app = scene_harness(false);
    scene_frame(&mut app, &ctx, vec![press(egui::Key::PageDown)]);
    assert!(!app.options.deep);
    let cleanup = bridge::Cleanup::default();
    app.bridge = Some(bridge::Bridge::open_with_output(
        ctx.clone(),
        cleanup.clone(),
        true,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(48_000, 480),
        ),
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.first_snapshot {
        scene_frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(
        app.bridge
            .as_ref()
            .unwrap()
            .view
            .as_ref()
            .unwrap()
            .history
            .total(),
        3
    );
    scene_frame(&mut app, &ctx, vec![press(egui::Key::PageDown)]);
    let labels = scene_frame(&mut app, &ctx, vec![]).0;
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(labels.iter().any(|label| label == "湖底"));
}
