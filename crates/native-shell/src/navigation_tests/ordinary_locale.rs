use super::*;
use danmakuvoice::{OfflinePreview, preview_sounds::AuditionOutput};
use danmakuvoice_engine::audio::AudioWriter;
// Live fixture setup requires Windows-backed account storage. Drawer
// navigation and keyboard focus below use only blank, offline profiles.
#[cfg(windows)]
use danmakuvoice::LanguagePreference;
#[cfg(windows)]
use danmakuvoice_engine::storage::DataStore;

#[cfg(windows)]
#[test]
fn ordinary_drawer_persists_language_without_replacing_draft() {
    exercise_drawer(false, false, false);
}

#[cfg(windows)]
#[test]
fn opening_settings_releases_selected_history_viewer() {
    exercise_drawer(true, false, false);
}

#[cfg(windows)]
#[test]
fn opening_settings_saves_current_viewer_alias() {
    exercise_drawer(true, false, true);
}

#[cfg(windows)]
#[test]
fn drawer_language_change_preserves_scrolled_event_anchor() {
    exercise_drawer(false, true, false);
}

#[cfg(windows)]
fn exercise_drawer(with_viewer: bool, long_history: bool, edit_alias: bool) {
    exercise(with_viewer, long_history, edit_alias, None);
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recovery {
    Retry,
    Discard,
    SwitchRoom,
}

#[cfg(windows)]
#[test]
fn ordinary_settings_alias_failure_retry() {
    exercise(true, false, true, Some(Recovery::Retry));
}

#[cfg(windows)]
#[test]
fn ordinary_settings_alias_failure_discard() {
    exercise(true, false, true, Some(Recovery::Discard));
}

#[cfg(windows)]
#[test]
fn ordinary_settings_alias_failure_room_switch() {
    exercise(true, false, true, Some(Recovery::SwitchRoom));
}

#[cfg(windows)]
fn exercise(with_viewer: bool, long_history: bool, edit_alias: bool, recovery: Option<Recovery>) {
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
    let mut history_fixture = None;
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
        history_fixture = Some(preview.seed_viewer_fixture().unwrap());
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
        assert_eq!(
            app.history.alias_target(head),
            Some((
                danmakuvoice::ViewerOrigin::History(2),
                Some(u64::MAX),
                "同名"
            ))
        );
        if edit_alias {
            let id = egui::Id::new((
                head.session(),
                "viewer-alias",
                danmakuvoice::ViewerOrigin::History(2),
            ));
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
    let sql = recovery.map(|_| {
        let sql = rusqlite::Connection::open(db_path.join("danmakuvoice.sqlite3")).unwrap();
        sql.execute_batch("CREATE TRIGGER reject_alias BEFORE INSERT ON settings WHEN NEW.key='rules' BEGIN SELECT RAISE(ABORT,'alias fault'); END;").unwrap();
        sql
    });
    toggle(&mut app);
    if recovery == Some(Recovery::SwitchRoom) {
        let bridge = app.bridge.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        while bridge.pending {
            bridge.receive();
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let receipt = bridge.alias_reply.take().expect("SQLite worker receipt");
        assert!(receipt.as_ref().unwrap_err().contains("alias fault"));
        history_fixture.unwrap().seed_viewer_room(88, 42, "另一位");
        bridge.submit(danmakuvoice::PreviewAction::Muted(true));
        ready(&mut app, "绑定样例");
        assert!(!app.aliases.has_drafts());
        if app.drawer {
            toggle(&mut app);
        }
        click_settings_control(&mut app, &ctx, "绑定样例");
        ready(&mut app, "读作");
        let head = &app.bridge.as_ref().unwrap().view.as_ref().unwrap().history;
        assert_eq!(
            app.history.alias_target(head),
            Some((danmakuvoice::ViewerOrigin::History(2), Some(42), "另一位"))
        );
        sql.as_ref()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_alias")
            .unwrap();
        app.bridge.as_mut().unwrap().alias_reply = Some(receipt);
        let labels = scene_frame(&mut app, &ctx, vec![]).0;
        assert!(
            !labels
                .iter()
                .any(|text| text == "星岸" || text == "重试保存")
        );
        assert!(!app.aliases.has_drafts());
        toggle(&mut app);
    } else if let Some(recovery) = recovery {
        ready(&mut app, "观众读法尚未保存，请回到观众卡核对。");
        assert!(app.drawer && !app.history.viewer_open());
        let saved = DataStore::open(&db_path).unwrap().load_rules().unwrap();
        assert!(
            saved
                .user_words
                .iter()
                .chain(saved.viewer_readings.values())
                .all(|row| row.to != "星岸")
        );
        sql.as_ref()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_alias")
            .unwrap();
        toggle(&mut app);
        ready(&mut app, "绑定样例");
        click_settings_control(&mut app, &ctx, "绑定样例");
        ready(&mut app, "重试保存");
        ready(&mut app, "星岸");
        click_settings_control(
            &mut app,
            &ctx,
            if recovery == Recovery::Retry {
                "重试保存"
            } else {
                "放弃草稿"
            },
        );
        ready(&mut app, "绑定样例");
        assert!(!app.aliases.has_drafts());
        toggle(&mut app);
    } else if edit_alias {
        ready(&mut app, "通用");
        assert!(!app.aliases.has_drafts());
    }
    assert!(app.drawer);
    let retained_viewer = app.history.viewer_open();
    ready(&mut app, "通用");
    click_settings_control(&mut app, &ctx, "通用");
    ready(&mut app, "语言");
    click_settings_control(&mut app, &ctx, "English");
    ready(&mut app, "Language");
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
        assert!(rules.user_words.iter().all(|row| row.to != "星岸"));
        let names: Vec<_> = rules
            .viewer_readings
            .iter()
            .filter(|(_, row)| row.to == "星岸")
            .map(|(&uid, row)| (uid, row.from.as_str()))
            .collect();
        if matches!(recovery, Some(Recovery::Discard | Recovery::SwitchRoom)) {
            assert!(names.is_empty());
        } else {
            assert_eq!(names, [(u64::MAX, "同名")]);
        }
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

#[test]
fn drawer_home_routes_and_returns_through_the_visible_header() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open(ctx.clone(), cleanup.clone(), false));
    app.drawer = true;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.first_snapshot {
        scene_frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
    }

    let click_at = |app: &mut App, x, y| {
        let pos = egui::pos2(x, y);
        for pressed in [true, false] {
            scene_frame(
                app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    // The two primary destinations share a row. Drive each rendered node's
    // actual bounds including both edges, and verify the page after release.
    ctx.enable_accesskit();
    for (label, page, content) in [
        ("直播间", drawer::Page::Room, "查看首次引导"),
        ("声音", drawer::Page::Voices, "语音播报"),
        ("OBS 叠加层", drawer::Page::Obs, "OBS 设置"),
        (
            "观众与读法",
            drawer::Page::Readings,
            "搜名字、UID、声音、词或表情",
        ),
        ("通用", drawer::Page::General, "导出备份"),
        ("播报规则", drawer::Page::Advanced, "播报哪些消息"),
    ] {
        for fraction in [0.04, 0.5, 0.96] {
            let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
            for label in [
                "通用",
                "播报规则",
                "礼物筛选  ·  模板  ·  关键词音效",
                "外观  ·  音量  ·  备份与档案",
                "设置",
                "观众与读法",
                "专属声音  ·  人名读音  ·  词典",
                "透明窗已关  ·  仅特殊消息显示昵称",
            ] {
                assert!(labels.iter().any(|s| s == label), "{labels:?}");
            }
            assert!(!labels.iter().any(|s| s.contains("预览设置")
                || s.contains("礼物 ≥")
                || s.contains("隔离引擎")
                || s.contains("输入法试写")));
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
                ..Default::default()
            };
            let mut frame = eframe::Frame::_new_kittest();
            let out = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
            let bounds = visible_home_button(&out, label);
            if page == drawer::Page::Room {
                let voices = visible_home_button(&out, "声音");
                assert!(bounds.right() < voices.left());
                assert_eq!(bounds.y_range(), voices.y_range());
                assert!(voices.bottom() < visible_home_button(&out, "观众与读法").top());
            }
            click_at(
                &mut app,
                bounds.left() + fraction * bounds.width(),
                bounds.center().y,
            );
            let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
            assert_eq!(app.drawer_page, page);
            assert!(labels.iter().any(|s| s == content), "{page:?}: {labels:?}");
            if page == drawer::Page::Advanced {
                assert!(
                    !labels
                        .iter()
                        .any(|s| s == "每次至少" || s == "免费礼物也读")
                );
                let mut frame = eframe::Frame::_new_kittest();
                let out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
                        ..Default::default()
                    },
                    |ui| eframe::App::ui(&mut app, ui, &mut frame),
                );
                let r = visible_home_button(&out, "播报哪些消息");
                click_at(&mut app, r.left() + r.width() * fraction, r.center().y);
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                for text in ["每次至少", "元", "免费礼物也读"] {
                    assert!(labels.iter().any(|s| s == text), "{labels:?}");
                }
                assert!(
                    !labels.iter().any(|s| matches!(
                        s.as_str(),
                        "档案数据" | "清除当前档案数据" | "外观与声音"
                    ))
                );
                click_settings_control(&mut app, &ctx, "播报哪些消息");
                let (after, _) = scene_frame(&mut app, &ctx, vec![]);
                assert!(!after.iter().any(|s| s == "免费礼物也读"));
            }
            // The CSS Back button extends 8 points into the drawer padding.
            click_at(&mut app, 667., 89.);
            scene_frame(&mut app, &ctx, vec![]);
            assert!(app.drawer && !app.voice_open);
            assert_eq!(app.drawer_page, drawer::Page::Home);
        }
    }
    click_at(&mut app, 989., 89.);
    assert!(!app.drawer);
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}
fn visible_home_button(out: &egui::FullOutput, label: &str) -> Rect {
    let tree = out
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("accessible settings surface");
    let nodes = tree
        .nodes
        .iter()
        .filter_map(|(_, n)| {
            if n.role() != egui::accesskit::Role::Button
                || n.label() != Some(label)
                || n.is_disabled()
            {
                return None;
            }
            let b = n.bounds()?;
            let r = Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            );
            (r.left() >= 648. && r.right() <= 1028. && r.top() >= 100. && r.bottom() <= 728.)
                .then_some(r)
        })
        .collect::<Vec<_>>();
    assert_eq!(nodes.len(), 1, "expected one visible row for {label}");
    let rect = nodes[0];
    let (min_width, min_height) = match label {
        "直播间" | "声音" => (156., 80.),
        _ => (300., 56.),
    };
    assert!(
        rect.width() >= min_width && rect.height() >= min_height,
        "{label} {rect:?}"
    );
    assert!(out.shapes.iter().any(|item|matches!(&item.shape,egui::Shape::Text(t)
        if t.galley.text()==label && rect.intersect(item.clip_rect).contains(t.pos + t.galley.size()*0.5))));
    rect
}

#[test]
fn moving_readings_keeps_keyboard_focus_and_waits_for_pending_close() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let parent = tempfile::tempdir().unwrap();
    let preview = OfflinePreview::open_saved(Some(parent.path())).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open_worker(
        ctx.clone(),
        cleanup.clone(),
        false,
        AuditionOutput::Memory(AudioWriter::memory_fixture(24000, 512)),
        false,
        move || Ok(preview),
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.first_snapshot {
        scene_frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
    }
    app.drawer = true;
    app.reduced = false;
    let run = |app: &mut App, time, events| {
        let input = egui::RawInput {
            time: Some(time),
            events,
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
            ..Default::default()
        };
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
        out
    };
    let click = |app: &mut App, time, x, y| {
        let pos = egui::pos2(x, y);
        for pressed in [true, false] {
            let _ = run(
                app,
                time,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    ctx.enable_accesskit();
    let _ = run(&mut app, 1., vec![]);
    let home = run(&mut app, 1.3, vec![]);
    let point = visible_home_button(&home, "观众与读法").center();
    click(&mut app, 1.4, point.x, point.y);
    assert_eq!(app.drawer_page, drawer::Page::Readings);
    let _ = run(&mut app, 1.4, vec![]);
    let _ = run(&mut app, 1.45, vec![]);
    let out = run(&mut app, 1.45, vec![]);
    let position = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "搜名字、UID、声音、词或表情" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("animated readings search");
    click(&mut app, 1.45, position.x, position.y);
    let focus = ctx.memory(|m| m.focused()).expect("readings search focus");
    let _ = run(
        &mut app,
        1.75,
        vec![egui::Event::Text("motion draft".into())],
    );
    let out = run(&mut app, 1.76, vec![]);
    assert_eq!(ctx.memory(|m| m.focused()), Some(focus));
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="motion draft"))
    );
    app.bridge.as_mut().unwrap().pending = true;
    click(&mut app, 2., 200., 250.);
    assert!(app.drawer && app.readings.is_some());
    assert_eq!(app.leave.dest, Some(Nav::CloseDrawer));
    app.bridge.as_mut().unwrap().pending = false;
    let _ = run(&mut app, 2.1, vec![]);
    assert!(!app.drawer && app.readings.is_none());
    let _ = run(&mut app, 2.1, vec![]);
    let out = run(&mut app, 2.21, vec![]);
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="motion draft"))
    );
    let out = run(&mut app, 2.34, vec![]);
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="motion draft"))
    );
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}
