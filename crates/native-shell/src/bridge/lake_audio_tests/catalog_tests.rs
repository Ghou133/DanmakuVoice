use super::*;
use danmakuvoice_engine::{playback::PreparedPlayback, tts::dobao::voice_catalog};

#[test]
fn c15_catalog_audition() {
    for viewport in [vec2(1040., 740.), vec2(780., 580.)] {
        for day in [true, false] {
            catalog_workflow(viewport, day);
        }
    }
}

fn catalog_workflow(viewport: egui::Vec2, day: bool) {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let mut db = DataStore::open(&path).unwrap();
    db.save_connection(&ServiceConnection {
        id: "catalog".into(),
        name: "Fixture".into(),
        settings: ConnectionSettings::Doubao { timeout_secs: 30 },
        has_credential: false,
    })
    .unwrap();
    db.set_connection_credential("catalog", b"fictional-c15")
        .unwrap();
    db.save_preset(&VoicePreset {
        id: "saved".into(),
        name: "Saved".into(),
        connection_id: "catalog".into(),
        provider: Provider::Doubao,
        voice_id: voice_catalog()[1].id.clone(),
        speed: 1.2,
        volume: 0.8,
        sovits: None,
    })
    .unwrap();
    let mut rules = db.load_rules().unwrap();
    rules.default_preset_id = Some("saved".into());
    db.save_rules(&rules).unwrap();
    let snapshot = |db: &DataStore| {
        serde_json::json!([
            db.presets().unwrap(),
            db.load_rules().unwrap(),
            db.connections().unwrap()
        ])
    };

    drop(db);
    let mut lake = Lake::with_output(parent.path().into(), false, |writer| {
        AuditionOutput::CatalogFixture(writer, |preview| {
            let selected = preview.voice.as_ref().unwrap();
            assert_eq!(selected.connection_id, "catalog");
            if selected.voice_id == voice_catalog()[0].id {
                assert!(selected.id.starts_with("catalog-"));
            } else if selected.voice_id == voice_catalog()[1].id {
                assert_eq!(selected.id, "saved");
                assert_eq!(selected.speed, 1.2);
                assert_eq!(selected.volume, 0.8);
            } else {
                return Err("mock rejection".into());
            }
            Ok(PreparedPlayback::output_test().1)
        })
    });
    let before = snapshot(&DataStore::open(&path).unwrap());
    lake.viewport = viewport;
    lake.app.options.day = day;
    lake.button("Saved", false);
    let screen = lake.ctx.content_rect();
    let panel = danmaku_native_scene::panel_rect(screen, danmaku_native_scene::Panel::Settings);
    let back = panel.min + vec2(35., 41.);
    let close = panel.right_top() + vec2(-39., 41.);
    lake.button("管理声音", false);
    assert_eq!(lake.app.drawer_page, crate::drawer::Page::Voices);
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == "编辑"));
    lake.click(back);
    assert!(lake.app.drawer && !lake.app.voice_open);
    // The settings home Area measures itself when it first opens.
    lake.frame(vec![]);
    lake.frame(vec![]);
    lake.click(close);
    assert!(!lake.app.drawer);
    lake.frame(vec![]);
    lake.button("Saved", false);
    lake.button("添加声音", false);
    assert_eq!(lake.app.drawer_page, crate::drawer::Page::AddVoice);
    let wheel = |delta| {
        vec![
            Event::PointerMoved(panel.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: vec2(0., delta),
                modifiers: Default::default(),
            },
        ]
    };
    let late = format!("试听 · {}", voice_catalog()[20].name);
    assert!(!lake.frame(vec![]).iter().any(|(s, _)| s == &late));
    for _ in 0..80 {
        if lake
            .frame(wheel(-25.))
            .iter()
            .any(|(s, p)| s == &late && p.y < panel.bottom() - 80.)
        {
            break;
        }
    }
    lake.button(&late, false);
    assert_eq!(lake.result().unwrap_err(), "mock rejection");
    for _ in 0..80 {
        if lake.frame(wheel(25.)).iter().any(|(s, _)| s == "搜索声音") {
            break;
        }
    }
    for (index, cancel) in [(0, false), (1, false), (0, true), (2, false)] {
        for _ in 0..10 {
            lake.frame(vec![]);
        }
        if index == 2 {
            lake.button("搜索声音", false);
            lake.frame(vec![Event::Text(voice_catalog()[index].name.clone())]);
        }
        lake.button(&format!("试听 · {}", voice_catalog()[index].name), false);
        if index == 2 {
            assert_eq!(lake.result().unwrap_err(), "mock rejection");
        } else if !cancel {
            assert!(lake.audio().iter().any(|sample| sample.abs() > 0.001));
        } else {
            lake.until(|l| l.pcm.queued_samples() > 0);
            lake.button("取消试听", false);
            assert!(lake.result().unwrap_err().contains("取消"));
            assert_eq!(lake.pcm.queued_samples(), 0);
        }
    }
    assert!(
        lake.frame(vec![])
            .iter()
            .any(|(s, _)| s == "mock rejection")
    );
    lake.click(back);
    assert_eq!(lake.app.drawer_page, crate::drawer::Page::Voices);
    lake.button("添加声音", false);
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    // Simulate a stale displayed snapshot and submit it through the visible row.
    let view = lake.app.bridge.as_mut().unwrap().view.as_mut().unwrap();
    let revision = view.revision;
    view.revision = revision.wrapping_sub(1);
    lake.button(&format!("试听 · {}", voice_catalog()[2].name), false);
    let error = lake.result().unwrap_err();
    assert!(error.contains("Settings changed"), "{error}");
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == &error));
    assert_eq!(snapshot(&DataStore::open(&path).unwrap()), before);

    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    lake.app
        .bridge
        .as_mut()
        .unwrap()
        .view
        .as_mut()
        .unwrap()
        .revision = revision.wrapping_sub(1);
    lake.button("添加", false);
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    let error = "声音设置已更新，请核对后重试";
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == error));
    assert_eq!(snapshot(&DataStore::open(&path).unwrap()), before);
    lake.app
        .bridge
        .as_mut()
        .unwrap()
        .view
        .as_mut()
        .unwrap()
        .revision = revision;
    lake.button("添加", false);
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == "已添加"));
    lake.finish();
    let db = DataStore::open(&path).unwrap();
    assert!(
        db.presets()
            .unwrap()
            .iter()
            .any(|p| p.connection_id == "catalog" && p.voice_id == voice_catalog()[2].id)
    );
    assert_eq!(
        db.load_rules().unwrap().default_preset_id.as_deref(),
        Some("saved")
    );
}
