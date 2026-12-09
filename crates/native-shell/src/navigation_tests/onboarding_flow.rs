use super::*;
use danmakuvoice::{OfflinePreview, preview_sounds::AuditionOutput};
use danmakuvoice_engine::{audio::AudioWriter, scheduler, storage::DataStore};
use std::sync::Arc;

async fn wait_for(app: &mut App, ctx: &egui::Context, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let (labels, _) = scene_frame(app, ctx, vec![]);
        if labels.iter().any(|text| text == label) {
            return;
        }
        assert!(Instant::now() < deadline, "Missing {label} from {labels:?}");
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn onboarding_commits_the_verified_room_only_after_confirmation() {
    for english in [false, true] {
        let tr = |zh, en| if english { en } else { zh };
        let parent = tempfile::tempdir().unwrap();
        let home = parent.path().to_owned();
        let ctx = egui::Context::default();
        fonts::install(&ctx, true).unwrap();
        let cleanup = bridge::Cleanup::default();
        let mut app = scene_harness(false);
        app.options.account_profile = true;
        app.options.local_profile = Some(ProfileHome::Directory(home.clone()));
        let pcm = AudioWriter::memory_fixture(24000, 512);
        let output = || AuditionOutput::Memory(pcm.clone());
        let profile = Arc::new(OfflinePreview::open_account_profile(Some(&home)).unwrap());
        let mut initial = bridge::Bridge::open_worker(
            ctx.clone(),
            cleanup.clone(),
            false,
            output(),
            false,
            move || Ok(profile),
        );
        let (host, _worker) = native_login_trial_host::NativeLoginTrialHost::saved();
        initial.login = Some(host);
        app.bridge = Some(initial);
        wait_for(&mut app, &ctx, "开始").await;
        if english {
            click_settings_control(&mut app, &ctx, "English");
            wait_for(&mut app, &ctx, "Start").await;
        }
        click_settings_control(&mut app, &ctx, tr("开始", "Start"));
        wait_for(
            &mut app,
            &ctx,
            tr("开始哔哩哔哩登录", "Start Bilibili sign-in"),
        )
        .await;

        // Replace the credential exchange with a verified, account-bound
        // fixture in the same isolated profile. Keep the open guide and page.
        drop(app.bridge.take());
        let join = cleanup.clone();
        tokio::task::spawn_blocking(move || join.finish(Duration::from_secs(3)))
            .await
            .unwrap()
            .unwrap();
        let platform = test_platform::Platform::open(|path, _| match path {
            "/x/web-interface/nav" => serde_json::json!({"code":-400}),
            "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
            other => panic!("unexpected mock request {other}"),
        });
        let verified = OfflinePreview::open_account_profile(Some(&home)).unwrap();
        verified.seed_chat_fixture(platform.port).unwrap();
        drop(verified);
        let mut store = DataStore::open(home.join("DanmakuVoice-native-internal")).unwrap();
        let mut prefs = store.load_desktop_preferences().unwrap();
        prefs.broadcaster_uid = Some(42);
        prefs.tts_enabled = false;
        store.save_desktop_preferences(&prefs).unwrap();
        let mut live = store.load_live_settings().unwrap();
        live.room_id = Some(77);
        store.save_live_settings(&live).unwrap();
        drop(store);
        let verified = Arc::new(OfflinePreview::open_account_profile(Some(&home)).unwrap());
        verified.inject_chat_fixture(platform.port).unwrap();
        let scheduler = scheduler::spawn(Arc::new(ordinary_lake::HeldPcm(pcm.clone())));
        let (dial, mut dials) = tokio::sync::mpsc::unbounded_channel();
        app.bridge = Some(bridge::Bridge::memory_worker(
            ctx.clone(),
            cleanup.clone(),
            output(),
            verified.clone(),
            scheduler,
            dial,
        ));
        let advance = tr("继续", "Continue");
        wait_for(&mut app, &ctx, advance).await;
        click_settings_control(&mut app, &ctx, advance);
        let silent = tr("暂时只看弹幕", "View messages for now");
        click_settings_control(&mut app, &ctx, silent);
        wait_for(&mut app, &ctx, "77").await;
        click_settings_control(&mut app, &ctx, tr("返回", "Back"));
        click_settings_control(&mut app, &ctx, silent);
        assert!(dials.try_recv().is_err());
        assert_eq!(
            verified.snapshot_since(None).unwrap()["onboarding_done"],
            false
        );
        click_settings_control(&mut app, &ctx, tr("进入直播间", "Enter the room"));
        let deadline = Instant::now() + Duration::from_secs(8);
        while app.guide.is_some() {
            scene_frame(&mut app, &ctx, vec![]);
            assert!(
                Instant::now() < deadline,
                "{:?}",
                app.bridge.as_ref().unwrap().error
            );
            tokio::task::yield_now().await;
        }
        let feed = tokio::time::timeout(Duration::from_secs(3), dials.recv())
            .await
            .unwrap()
            .unwrap();
        let room = app.bridge.as_ref().unwrap().room.as_ref().unwrap();
        assert!(room.running && !app.drawer);
        assert_eq!(room.account_uid, 42);
        assert_eq!(
            verified.snapshot_since(None).unwrap()["onboarding_done"],
            true
        );
        assert_eq!(pcm.queued_samples(), 0);
        app.bridge.as_mut().unwrap().stop_room();
        drop(feed);
        drop(app);
        tokio::task::spawn_blocking(move || cleanup.finish(Duration::from_secs(3)))
            .await
            .unwrap()
            .unwrap();
        drop(verified);
        let mut store = DataStore::open(home.join("DanmakuVoice-native-internal")).unwrap();
        let saved = store.load_desktop_preferences().unwrap();
        assert!(saved.onboarding_done && !saved.tts_enabled);
        assert_eq!(store.load_live_settings().unwrap().room_id, Some(77));
        ordinary_lake::add_memory_voice(&mut store);
        drop(store);

        // Explicit replay still opens Welcome for an already completed profile.
        let verified = Arc::new(OfflinePreview::open_account_profile(Some(&home)).unwrap());
        verified.inject_chat_fixture(platform.port).unwrap();
        let mut replay = scene_harness(false);
        replay.options = Options::parse_args(
            [
                "--account-profile".into(),
                home.into_os_string(),
                "--setup".into(),
            ]
            .into_iter(),
        )
        .unwrap();
        replay.drawer = replay.options.setup;
        replay.guide = Some(Default::default());
        let cleanup = bridge::Cleanup::default();
        let (dial, mut dials) = tokio::sync::mpsc::unbounded_channel();
        replay.bridge = Some(bridge::Bridge::memory_worker(
            ctx.clone(),
            cleanup.clone(),
            output(),
            verified.clone(),
            scheduler::spawn(Arc::new(ordinary_lake::HeldPcm(pcm.clone()))),
            dial,
        ));
        let start = tr("开始", "Start");
        wait_for(&mut replay, &ctx, start).await;
        click_settings_control(&mut replay, &ctx, start);
        click_settings_control(&mut replay, &ctx, advance);
        click_settings_control(
            &mut replay,
            &ctx,
            tr("使用声音：fixture", "Use voice: fixture"),
        );
        wait_for(&mut replay, &ctx, "fixture").await;
        assert!(dials.try_recv().is_err());
        click_settings_control(&mut replay, &ctx, tr("进入直播间", "Enter the room"));
        let feed = tokio::time::timeout(Duration::from_secs(3), dials.recv())
            .await
            .unwrap()
            .unwrap();
        feed.events
            .send(danmakuvoice::LiveEvent::danmaku(
                77,
                Some(1),
                "viewer",
                "replay message",
            ))
            .await
            .unwrap();
        wait_for(&mut replay, &ctx, "replay message").await;
        tokio::time::timeout(Duration::from_secs(3), async {
            while pcm.queued_samples() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let mut samples = [0.; 16];
        pcm.fill_fixture_output(&mut samples);
        assert_eq!(samples, [0.25; 16]);
        assert!(replay.guide.is_none() && !replay.drawer);
        assert_eq!(
            verified.snapshot_since(None).unwrap()["setup"]["tts_enabled"],
            true
        );
        replay.bridge.as_mut().unwrap().stop_room();
        drop(feed);
        drop(replay);
        tokio::task::spawn_blocking(move || cleanup.finish(Duration::from_secs(3)))
            .await
            .unwrap()
            .unwrap();
        assert!(platform.finish().is_empty());
    }
}
