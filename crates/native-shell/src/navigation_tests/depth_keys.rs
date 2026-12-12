use super::*;

pub(super) fn press(key: egui::Key) -> egui::Event {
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
    let mut release = press(egui::Key::PageDown);
    if let egui::Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    scene_frame(&mut app, &ctx, vec![release]);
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
    // The shore and sky use dark type in Mist. This link stays down in the water.
    for day in [true, false] {
        app.options.day = day;
        app.last_day = None;
        let mut frame = eframe::Frame::_new_kittest();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
                ..Default::default()
            },
            |ui| eframe::App::ui(&mut app, ui, &mut frame),
        );
        output.textures_delta.clear();
        let color = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "3 句沉在湖里" => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        });
        assert_eq!(color, Some(lake_depth::archive_ink(!day).1), "day={day}");
    }
    click_settings_control(&mut app, &ctx, "3 句沉在湖里");
    scene_frame(&mut app, &ctx, vec![]);
    assert!(
        app.options.deep,
        "the lake history count must open the archive"
    );
    assert!(
        ctx.memory(|m| m.focused()).is_some(),
        "return control must own focus"
    );
    scene_frame(&mut app, &ctx, vec![press(egui::Key::PageUp)]);
    scene_frame(&mut app, &ctx, vec![]);
    assert!(
        !app.options.deep,
        "reverse while the return button has focus"
    );
    scene_frame(&mut app, &ctx, vec![press(egui::Key::Enter)]);
    scene_frame(&mut app, &ctx, vec![]);
    assert!(
        app.options.deep,
        "Enter must reopen the focused history count"
    );
    scene_frame(&mut app, &ctx, vec![press(egui::Key::Escape)]);
    scene_frame(&mut app, &ctx, vec![]);
    assert!(!app.options.deep);
    scene_frame(&mut app, &ctx, vec![press(egui::Key::PageDown)]);
    let labels = scene_frame(&mut app, &ctx, vec![]).0;
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(labels.iter().any(|label| label == "湖底"));
}

#[test]
fn depth_keys_yield_to_ime_drawer_and_button_focus() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let mut app = scene_harness(true);
    scene_frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "湖".into(),
                active_range_chars: None,
            }),
            press(egui::Key::PageUp),
        ],
    );
    assert!(app.options.deep);
    app.drawer = true;
    scene_frame(&mut app, &ctx, vec![press(egui::Key::Escape)]);
    assert!(app.options.deep);
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let mut app = scene_harness(true);
    scene_frame(&mut app, &ctx, vec![]);
    // Tab past the depth link to an unrelated control in the title bar.
    let mut title_focus = false;
    for _ in 0..8 {
        scene_frame(&mut app, &ctx, vec![press(egui::Key::Tab)]);
        let mut release = press(egui::Key::Tab);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        scene_frame(&mut app, &ctx, vec![release]);
        title_focus = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|response| response.rect.center().y <= 40.);
        if title_focus {
            break;
        }
    }
    assert!(title_focus);
    scene_frame(&mut app, &ctx, vec![press(egui::Key::Escape)]);
    assert!(app.options.deep);
}
