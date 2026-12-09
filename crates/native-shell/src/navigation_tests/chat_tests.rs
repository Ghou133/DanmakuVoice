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
            {"emoticon_unique":"locked","emoji":"受限表情","perm":0}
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
        danmakuvoice::preview_sounds::AuditionOutput::SelectedDevice,
        true,
        move || {
            let preview = danmakuvoice::OfflinePreview::open_account_profile(Some(&path))?;
            preview.seed_chat_fixture(port)?;
            Ok(preview)
        },
    ));
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "发送"));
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
    click_settings_control(&mut app, &ctx, "发送");
    settle(&mut app, &ctx);
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "星🙂");
    click_settings_control(&mut app, &ctx, "发送");
    assert!(settle(&mut app, &ctx).iter().any(|s| s == "已发送"));
    assert!(app.bridge.as_ref().unwrap().chat.draft().is_empty());
    click_settings_control(&mut app, &ctx, "说点什么…");
    scene_frame(&mut app, &ctx, vec![Event::Text("草稿".into())]);
    click_settings_control(&mut app, &ctx, "表情包");
    settle(&mut app, &ctx);
    click_settings_control(&mut app, &ctx, "受限表情");
    assert!(!app.bridge.as_ref().unwrap().pending);
    click_settings_control(&mut app, &ctx, "合成表情");
    settle(&mut app, &ctx);
    let bridge = app.bridge.as_ref().unwrap();
    assert_eq!(bridge.chat.draft(), "草稿");
    assert_eq!(bridge.view.as_ref().unwrap().history.total(), 0);
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert_eq!(platform.finish(), vec!["/msg/send"; 3]);
}
