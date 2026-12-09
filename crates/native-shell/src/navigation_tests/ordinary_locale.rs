use super::*;
use danmakuvoice::{LanguagePreference, OfflinePreview, preview_sounds::AuditionOutput};
use danmakuvoice_engine::{audio::AudioWriter, storage::DataStore};

#[test]
fn ordinary_drawer_persists_language_without_replacing_draft() {
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        assert_eq!(std::env::var(key).as_deref(), Ok("http://127.0.0.1:1"));
    }
    assert_eq!(
        std::env::var("NO_PROXY").as_deref(),
        Ok("127.0.0.1,localhost,::1")
    );
    let parent = tempfile::tempdir().unwrap();
    let home = parent.path().to_owned();
    let db_path = home.join("DanmakuVoice-native-internal");
    drop(OfflinePreview::open_saved(Some(&home)).unwrap());
    let mut store = DataStore::open(&db_path).unwrap();
    let mut prefs = store.load_desktop_preferences().unwrap();
    prefs.native_welcome_dismissed = true;
    prefs.onboarding_done = true;
    store.save_desktop_preferences(&prefs).unwrap();
    drop(store);
    let platform = test_platform::Platform::open(|path, _| match path {
        "/x/web-interface/nav" => serde_json::json!({"code":-400}),
        "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
        other => panic!("unexpected request {other}"),
    });
    let port = platform.port;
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
        move || {
            let preview = OfflinePreview::open_account_profile(Some(&home))?;
            preview.seed_chat_fixture(port)?;
            Ok(preview)
        },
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
    let gear = egui::pos2(880., 20.);
    for pressed in [true, false] {
        scene_frame(
            &mut app,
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
    assert!(app.drawer);
    ready(&mut app, "界面语言");
    click_settings_control(&mut app, &ctx, "English");
    ready(&mut app, "Interface language");
    assert_eq!(app.bridge.as_ref().unwrap().chat.draft(), "湖🙂岸");
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(platform.finish().is_empty());
    let store = DataStore::open(&db_path).unwrap();
    assert_eq!(
        store.load_desktop_preferences().unwrap().language,
        LanguagePreference::English
    );
}
