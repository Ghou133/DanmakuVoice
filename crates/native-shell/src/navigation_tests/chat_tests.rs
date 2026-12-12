use super::*;
use crate::test_platform::Platform;
use eframe::egui::{Event, ImeEvent, Key, Modifiers};
use serde_json::json;

fn settle(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let (labels, _) = scene_frame(app, ctx, vec![]);
        if app.first_snapshot && !app.bridge.as_ref().unwrap().pending {
            return labels;
        }
        assert!(Instant::now() < deadline, "no chat reply: {labels:?}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn click_composer_button(app: &mut App, ctx: &egui::Context, id: &str) {
    click_control(app, ctx, egui::Id::new(id), true);
}
fn click_control(app: &mut App, ctx: &egui::Context, id: egui::Id, enabled: bool) {
    scene_frame(app, ctx, vec![]);
    let response = ctx.read_response(id).expect("ordinary composer button");
    assert_eq!(response.enabled(), enabled);
    let pos = response.interact_rect.center();
    for pressed in [true, false] {
        scene_frame(
            app,
            ctx,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}
fn enter() -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn normal_archive_panel_displays_complete_session_stats() {
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(true);
    app.bridge = Some(bridge::Bridge::open_with_output(
        ctx.clone(),
        cleanup.clone(),
        true,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(48_000, 480),
        ),
    ));
    let labels = settle(&mut app, &ctx);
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
    assert!(labels.iter().any(|s| s == "句弹幕沉在湖里"), "{labels:?}");
    assert!(labels.iter().any(|s| s == "3 位朋友说过话"), "{labels:?}");
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}

#[test]
fn lake_chat_keeps_ime_and_failed_drafts_and_sends_once_to_the_owners_room() {
    let mut writes = 0;
    let platform = Platform::open(move |path, body| match path {
        "/x/web-interface/nav" => json!({"code":0,"data":{"isLogin":true,"mid":42,"wbi_img":{
            "img_url":"https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
            "sub_url":"https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png"}}}),
        "/room/v2/Room/room_id_by_uid" => json!({"code":0,"data":{"room_id":123}}),
        "/room/v1/Room/get_info" => {
            json!({"code":0,"data":{"room_id":123,"uid":42,"live_status":0}})
        }
        "/xlive/web-room/v1/index/getInfoByUser" => {
            json!({"code":0,"data":{"info":{"uid":42},"property":{"danmu":{"length":8}}}})
        }
        "/xlive/web-ucenter/v2/emoticon/GetEmoticons" => json!({"code":0,"data":{"data":[{
        "pkg_name":"平台表情","pkg_type":1,"pkg_perm":2,"emoticons":[
            {"emoticon_unique":"allowed","emoji":"合成表情","perm":1},
            {"emoticon_unique":"locked","emoji":"受限表情","perm":0},
            {"emoticon_unique":"third","emoji":"三","perm":1},
            {"emoticon_unique":"fourth","emoji":"四","perm":1},
            {"emoticon_unique":"fifth","emoji":"五","perm":1},
            {"emoticon_unique":"sixth","emoji":"六","perm":1}
        ]}]}}),
        "/x/emote/user/panel/web" => json!({"code":0,"data":{"packages":[]}}),
        "/msg/send" => {
            writes += 1;
            assert!(body.contains("name=\"roomid\"\r\n\r\n123\r\n"));
            match writes {
                1 | 2 => assert!(body.contains("name=\"msg\"\r\n\r\n星🙂\r\n")),
                3 => assert!(
                    body.contains("name=\"msg\"\r\n\r\nallowed\r\n")
                        && body.contains("name=\"dm_type\"\r\n\r\n1\r\n")
                ),
                _ => panic!("unexpected write"),
            }
            if writes == 1 {
                json!({"code":-400,"message":"fixture rejection"})
            } else {
                json!({"code":0,"data":{"msg":""}})
            }
        }
        _ => panic!("unexpected fixture path {path}"),
    });
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().to_owned();
    let port = platform.port;
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open_worker(
        ctx.clone(),
        cleanup.clone(),
        false,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(48_000, 480),
        ),
        true,
        move || {
            let preview = danmakuvoice::OfflinePreview::open_account_profile(Some(&path))?;
            preview.seed_chat_fixture(port)?;
            Ok(preview)
        },
    ));
    settle(&mut app, &ctx);
    assert!(ctx.read_response(egui::Id::new(chat::SEND_ID)).is_some());
    click_settings_control(&mut app, &ctx, "说点什么…");
    settle(&mut app, &ctx);
    click_settings_control(&mut app, &ctx, "说点什么…");
    scene_frame(
        &mut app,
        &ctx,
        vec![Event::Ime(ImeEvent::Preedit {
            text: "xing".into(),
            active_range_chars: None,
        })],
    );
    scene_frame(
        &mut app,
        &ctx,
        vec![Event::Ime(ImeEvent::Commit("星".into())), enter()],
    );
    assert!(!app.bridge.as_ref().unwrap().pending);
    scene_frame(&mut app, &ctx, vec![Event::Text("🙂".into())]);
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "星🙂");
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "3/8"));
    click_composer_button(&mut app, &ctx, chat::SEND_ID);
    settle(&mut app, &ctx);
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "星🙂");
    click_composer_button(&mut app, &ctx, chat::SEND_ID);
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "已发送"));
    assert!(app.bridge.as_ref().unwrap().chat.draft().is_empty());
    click_settings_control(&mut app, &ctx, "说点什么…");
    scene_frame(&mut app, &ctx, vec![Event::Text("草稿".into())]);
    click_composer_button(&mut app, &ctx, chat::EMOTICONS_ID);
    settle(&mut app, &ctx);
    let first = ctx
        .read_response(chat::picker::item_id("allowed"))
        .unwrap()
        .rect;
    let sixth = ctx
        .read_response(chat::picker::item_id("sixth"))
        .unwrap()
        .rect;
    // The old 104-point inset exposed only a clipped part of the voice
    // name. The bottom of the popup now clears the dock by 12 points.
    assert_eq!(first.left_top(), egui::pos2(599., 459.));
    assert_eq!(sixth.left_top(), first.left_top() + vec2(0., 62.));
    assert_eq!(first.height(), 58.);
    assert_eq!(sixth.bottom() + 15. + 12., 740. - 36. - 98.);
    for id in ["allowed", "sixth"] {
        let r = ctx.read_response(chat::picker::item_id(id)).unwrap();
        assert!(r.interact_rect.contains_rect(r.rect.shrink(1.)));
    }
    let open = ctx
        .read_response(egui::Id::new(chat::EMOTICONS_ID))
        .unwrap();
    let send = ctx.read_response(egui::Id::new(chat::SEND_ID)).unwrap();
    assert_eq!(open.rect.size(), vec2(30., 32.));
    assert_eq!(send.rect.size(), open.rect.size());
    assert!(open.rect.right() <= send.rect.left());
    click_control(&mut app, &ctx, chat::picker::item_id("locked"), false);
    assert!(!app.bridge.as_ref().unwrap().pending);
    click_control(&mut app, &ctx, chat::picker::item_id("allowed"), true);
    settle(&mut app, &ctx);
    let bridge = app.bridge.as_ref().unwrap();
    assert_eq!(bridge.chat.draft(), "草稿");
    assert_eq!(bridge.view.as_ref().unwrap().history.total(), 0);
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert_eq!(platform.finish(), vec!["/msg/send"; 3]);
}

#[test]
fn viewer_mention_flushes_alias_and_focuses_the_unicode_draft_without_sending() {
    let platform = Platform::open(|path, _| {
        assert_ne!(path, "/msg/send", "mention posted the draft");
        json!({"code":-400,"message":"metadata unavailable"})
    });
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().to_owned();
    let port = platform.port;
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open_worker(
        ctx.clone(),
        cleanup.clone(),
        false,
        danmakuvoice::preview_sounds::AuditionOutput::Memory(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(48_000, 480),
        ),
        true,
        move || {
            let preview = danmakuvoice::OfflinePreview::open_account_profile(Some(&path))?;
            preview.seed_chat_fixture(port)?;
            preview.seed_viewer_fixture()?;
            Ok(preview)
        },
    ));
    settle(&mut app, &ctx);
    click_settings_control(&mut app, &ctx, "说点什么…");
    settle(&mut app, &ctx);
    click_settings_control(&mut app, &ctx, "说点什么…");
    let original = "甲乙丙丁戊己庚辛壬癸一二三四五🙂";
    scene_frame(&mut app, &ctx, vec![Event::Text(original.into())]);
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), original);
    scene_frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerMoved(egui::pos2(24., 570.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., -6.),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "绑定样例"));
    let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.));
    let column = history::stats_rect(bounds);
    let icon = |name| ctx.read_response(egui::Id::new(name));
    let send = icon(chat::SEND_ID).expect("send in session history");
    let packs = icon(chat::EMOTICONS_ID).expect("emoticons in session history");
    assert!(column.contains_rect(send.rect) && column.contains_rect(packs.rect));
    assert!(send.interact_rect.contains_rect(send.rect.shrink(1.)));
    assert!(packs.interact_rect.contains_rect(packs.rect.shrink(1.)));
    assert!(packs.rect.right() <= send.rect.left());
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), original);
    click_settings_control(&mut app, &ctx, "绑定样例");
    settle(&mut app, &ctx);
    scene_frame(&mut app, &ctx, vec![]);
    assert!(icon(chat::SEND_ID).is_none() && icon(chat::EMOTICONS_ID).is_none());
    let session = app
        .bridge
        .as_ref()
        .unwrap()
        .view
        .as_ref()
        .unwrap()
        .history
        .session();
    let alias = egui::Id::new((
        session,
        "viewer-alias",
        danmakuvoice::ViewerOrigin::History(2),
    ));
    click_control(&mut app, &ctx, alias, true);
    scene_frame(&mut app, &ctx, vec![Event::Text("小星".into())]);
    assert!(app.aliases.has_drafts());
    click_settings_control(&mut app, &ctx, "@ TA");
    settle(&mut app, &ctx);
    assert!(!app.options.deep);
    let b = app.bridge.as_ref().unwrap();
    assert_eq!(
        b.view
            .as_ref()
            .unwrap()
            .readings
            .viewer_alias(Some(u64::MAX), "同名"),
        "小星"
    );
    assert_eq!(b.chat.draft(), "@同名 甲乙丙丁戊己庚辛壬癸一二三四五");
    scene_frame(&mut app, &ctx, vec![Event::Text("！".into())]);
    assert!(app.bridge.as_ref().unwrap().chat.draft().ends_with('！'));
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(platform.finish().is_empty());
}
