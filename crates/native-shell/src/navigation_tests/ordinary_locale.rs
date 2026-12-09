use super::*;
use danmakuvoice::{LanguagePreference, OfflinePreview, preview_sounds::AuditionOutput};
use danmakuvoice_engine::{audio::AudioWriter, storage::DataStore};

#[test]
fn ordinary_drawer_persists_language_without_replacing_draft() {
    exercise_drawer(false, false, false);
}

#[test]
fn opening_settings_releases_selected_history_viewer() {
    exercise_drawer(true, false, false);
}

#[test]
fn opening_settings_saves_current_viewer_alias() {
    exercise_drawer(true, false, true);
}

#[test]
fn drawer_language_change_preserves_scrolled_event_anchor() {
    exercise_drawer(false, true, false);
}

fn exercise_drawer(with_viewer: bool, long_history: bool, edit_alias: bool) {
    let parent = tempfile::tempdir().unwrap();
    let home = parent.path().to_owned();
    let db_path = home.join("DanmakuVoice-native-internal");
    drop(OfflinePreview::open_saved(Some(&home)).unwrap());
    let mut store = DataStore::open(&db_path).unwrap();
    let mut prefs = store.load_desktop_preferences().unwrap();
    prefs.native_welcome_dismissed = true;
    prefs.onboarding_done = true;
    prefs.broadcaster_uid = Some(42);
    if long_history {
        let mut live = store.load_live_settings().unwrap();
        live.room_id = Some(77);
        store.save_live_settings(&live).unwrap();
    }
    store.save_desktop_preferences(&prefs).unwrap();
    drop(store);
    let platform = test_platform::Platform::open(|path, _| match path {
        "/x/web-interface/nav" => serde_json::json!({"code":-400}),
        "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
        other => panic!("unexpected request {other}"),
    });
    let port = platform.port;
    let preview = OfflinePreview::open_account_profile(Some(&home)).unwrap();
    preview.seed_chat_fixture(port).unwrap();
    if long_history {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(10), async {
                let executor = ordinary_lake::HeldPcm(AudioWriter::memory_fixture(24000, 512));
                let scheduler =
                    danmakuvoice_engine::scheduler::spawn(std::sync::Arc::new(executor));
                let revision = preview.snapshot_since(None).unwrap()["config_revision"]
                    .as_u64()
                    .unwrap();
                let (dial_tx, mut dials) = tokio::sync::mpsc::unbounded_channel();
                let mut updates = preview
                    .enter_memory_room(
                        danmakuvoice::NativeRoomEntry {
                            uid: 42,
                            room: 77,
                            revision,
                            speech: false,
                        },
                        scheduler,
                        &danmakuvoice::preview_sounds::CancellationToken::new(),
                        dial_tx,
                    )
                    .await
                    .unwrap();
                let feed = dials.recv().await.unwrap();
                for seq in 1..=96 {
                    feed.events
                        .send(danmakuvoice::LiveEvent::danmaku(
                            77,
                            Some(1),
                            "同名",
                            &format!("event-{seq:03}"),
                        ))
                        .await
                        .unwrap();
                }
                while updates.frame().history.messages < 96 {
                    assert!(updates.changed().await);
                }
                preview
                    .stop_account_session(updates.frame().session)
                    .await
                    .unwrap();
            })
            .await
            .unwrap();
        });
    } else {
        preview.seed_viewer_fixture().unwrap();
    }
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.options.local_profile = Some(ProfileHome::Directory(home.clone()));
    app.options.account_profile = true;
    app.bridge = Some(bridge::Bridge::open_worker(
        ctx.clone(),
        cleanup.clone(),
        false,
        AuditionOutput::Memory(AudioWriter::memory_fixture(24000, 512)),
        true,
        move || Ok(preview),
    ));
    let ready = |app: &mut App, label: &str| {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let labels = scene_frame(app, &ctx, vec![]).0;
            if labels.iter().any(|text| text == label) && !app.bridge.as_ref().unwrap().pending {
                break;
            }
            assert!(Instant::now() < deadline, "{label}: {labels:?}");
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    ready(&mut app, "说点什么…");
    click_settings_control(&mut app, &ctx, "说点什么…");
    scene_frame(&mut app, &ctx, vec![egui::Event::Text("湖🙂岸".into())]);
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "湖🙂岸");
    if with_viewer {
        scene_frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(egui::pos2(24., 570.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0., -6.),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        ready(&mut app, "绑定样例");
        click_settings_control(&mut app, &ctx, "绑定样例");
        let head = &app.bridge.as_ref().unwrap().view.as_ref().unwrap().history;
        assert_eq!(app.history.alias_target(head), Some((2, "同名")));
        if edit_alias {
            let id = egui::Id::new((head.session(), "viewer-alias", 2_u64));
            scene_frame(&mut app, &ctx, vec![]);
            ctx.memory_mut(|memory| memory.request_focus(id));
            scene_frame(&mut app, &ctx, vec![egui::Event::Text("星岸".into())]);
            assert!(app.aliases.has_drafts());
            assert!(!app.bridge.as_ref().unwrap().pending);
        }
    }
    let gear = egui::pos2(880., 20.);
    let toggle = |app: &mut App| {
        for pressed in [true, false] {
            scene_frame(
                app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(gear),
                    egui::Event::PointerButton {
                        pos: gear,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    };
    let anchor = if long_history {
        app.options.deep = true;
        ready(&mut app, "event-096");
        let mut labels = vec![];
        for _ in 0..16 {
            labels = scene_frame(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(egui::pos2(240., 370.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0., -10.),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .0;
            if labels.iter().any(|label| label == "event-001") {
                break;
            }
        }
        ready(&mut app, "event-001");
        assert!(!labels.iter().any(|s| s == "event-096"));
        for _ in 0..60 {
            scene_frame(&mut app, &ctx, vec![]);
        }
        let (_, pos) = scene_frame_at(&mut app, &ctx, vec![], Some("event-001"));
        Some(pos.y)
    } else {
        None
    };
    toggle(&mut app);
    if edit_alias {
        ready(&mut app, "界面语言");
        assert!(!app.aliases.has_drafts());
    }
    assert!(app.drawer);
    let retained_viewer = app.history.viewer_open();
    ready(&mut app, "界面语言");
    click_settings_control(&mut app, &ctx, "English");
    ready(&mut app, "Interface language");
    toggle(&mut app);
    assert!(!app.drawer);
    if let Some(y) = anchor {
        let (_, pos) = scene_frame_at(&mut app, &ctx, vec![], Some("event-001"));
        assert!(
            (pos.y - y).abs() <= 1.,
            "event anchor moved from {y} to {}",
            pos.y
        );
    }
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "湖🙂岸");
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(platform.finish().is_empty());
    let store = DataStore::open(&db_path).unwrap();
    if edit_alias {
        let rules = store.load_rules().unwrap();
        let names: Vec<_> = rules
            .user_words
            .iter()
            .filter(|row| row.to == "星岸")
            .map(|row| row.from.as_str())
            .collect();
        assert_eq!(names, ["同名"]);
    }
    assert_eq!(
        store.load_desktop_preferences().unwrap().language,
        LanguagePreference::English
    );
    assert!(
        !retained_viewer,
        "opening settings must release the previous viewer identity"
    );
}
