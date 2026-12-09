use super::*;
use danmakuvoice::{
    LiveEvent, NativeRoomEntry, OfflinePreview,
    preview_sounds::{AuditionOutput, CancellationToken},
};
use danmakuvoice_engine::{
    audio::AudioWriter,
    bilibili::BiliSession,
    model::{Provider, VoicePreset},
    scheduler::{self, JobExecutor, JobOutcome, SpeechJob},
    storage::{ConnectionSettings, DataStore, ServiceConnection},
};
use std::sync::Arc;

pub(super) struct HeldPcm(pub(super) AudioWriter);

#[async_trait::async_trait]
impl JobExecutor for HeldPcm {
    async fn execute(
        &self,
        job: SpeechJob,
        cancel: CancellationToken,
    ) -> Result<JobOutcome, String> {
        self.0.activate(job.id);
        self.0
            .push_interleaved(job.id, &[0.25; 128], &cancel)
            .await
            .map_err(|err| err.to_string())?;
        cancel.cancelled().await;
        Ok(JobOutcome::default())
    }
    fn invalidate(&self, job_id: u64) {
        self.0.deactivate_if(job_id);
    }
}

fn prepare(db: &mut DataStore) {
    db.save_bili_session(
        &BiliSession::from_secret_payload(
            br#"{"user_id":42,"sessdata":"fixture","bili_jct":"fixture"}"#,
        )
        .unwrap(),
    )
    .unwrap();
    let mut prefs = db.load_desktop_preferences().unwrap();
    prefs.native_welcome_dismissed = true;
    prefs.onboarding_done = true;
    prefs.tts_enabled = true;
    prefs.broadcaster_uid = Some(42);
    db.save_desktop_preferences(&prefs).unwrap();
    add_memory_voice(db);
}

pub(super) fn add_memory_voice(db: &mut DataStore) {
    db.save_connection(&ServiceConnection {
        id: "memory".into(),
        name: "fixture".into(),
        has_credential: false,
        settings: ConnectionSettings::Dots {
            endpoint: "http://127.0.0.1:1".into(),
            timeout_secs: 5,
        },
    })
    .unwrap();
    db.save_preset(&VoicePreset {
        id: "memory".into(),
        connection_id: "memory".into(),
        name: "fixture".into(),
        provider: Provider::Dots,
        voice_id: "fixture".into(),
        speed: 1.,
        volume: 1.,
        sovits: None,
    })
    .unwrap();
    let mut rules = db.load_rules().unwrap();
    rules.default_preset_id = Some("memory".into());
    db.save_rules(&rules).unwrap();
}

fn set_room(db: &mut DataStore, room: u64) {
    let mut settings = db.load_live_settings().unwrap();
    settings.room_id = Some(room);
    db.save_live_settings(&settings).unwrap();
}

fn read_visible(app: &mut App, ctx: &egui::Context) -> history::HistoryRead {
    let head = &app.bridge.as_ref().unwrap().view.as_ref().unwrap().history;
    let mut request = None;
    let _ = ctx.run_ui(Default::default(), |ui| {
        request = app.history.show(ui, head, false, false, true);
    });
    request.expect("visible archive must request a page")
}

async fn wait_room(
    app: &mut App,
    ctx: &egui::Context,
    ready: impl Fn(&danmakuvoice::NativeRoomFrame) -> bool,
) -> danmakuvoice::NativeRoomFrame {
    loop {
        scene_frame(app, ctx, vec![]);
        assert!(
            app.bridge.as_ref().unwrap().error.is_none(),
            "{:?}",
            app.bridge.as_ref().unwrap().error
        );
        if let Some(frame) = &app.bridge.as_ref().unwrap().room
            && ready(frame)
        {
            return frame.clone();
        }
        tokio::task::yield_now().await;
    }
}

#[test]
fn ordinary_lake_continuity() {
    exercise_lake(false)
}

#[test]
fn current_live_job_in_history_clears_on_cancel() {
    exercise_lake(true)
}

fn exercise_lake(check_current_job: bool) {
    let parent = tempfile::tempdir().unwrap();
    drop(OfflinePreview::open_saved(Some(parent.path())).unwrap());
    let mut db = DataStore::open(parent.path().join("DanmakuVoice-native-internal")).unwrap();
    prepare(&mut db);
    set_room(&mut db, 77);
    let profile = Arc::new(OfflinePreview::open_account_profile(Some(parent.path())).unwrap());
    let platform = test_platform::Platform::open(|path, _| match path {
        "/x/web-interface/nav" => serde_json::json!({"code":-400}),
        "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
        other => panic!("unexpected request {other}"),
    });
    profile.inject_chat_fixture(platform.port).unwrap();
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let pcm = AudioWriter::memory_fixture(1_000, 512);
    let mut app = scene_harness(false);
    app.drawer = true;
    app.options.account_profile = true;
    app.options.local_profile = Some(ProfileHome::Directory(parent.path().into()));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), async {
            let scheduler = scheduler::spawn(Arc::new(HeldPcm(pcm.clone())));
            let (dial, mut dials) = tokio::sync::mpsc::unbounded_channel();
            app.bridge = Some(bridge::Bridge::memory_worker(
                ctx.clone(),
                cleanup.clone(),
                AuditionOutput::Memory(pcm.clone()),
                profile.clone(),
                scheduler,
                dial,
            ));
            let deadline = Instant::now() + Duration::from_secs(8);
            while !app.first_snapshot || app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }

            let entry = |room, speech| NativeRoomEntry {
                uid: 42,
                room,
                speech,
                revision: profile.snapshot_since(None).unwrap()["config_revision"]
                    .as_u64()
                    .unwrap(),
            };
            click_settings_control(&mut app, &ctx, "直播间");
            click_settings_control(&mut app, &ctx, "连接直播间 77");
            assert!(
                app.bridge.as_ref().unwrap().room_cancel.is_some(),
                "entry not queued"
            );
            wait_room(&mut app, &ctx, |room| room.running).await;
            let feed = dials.recv().await.unwrap();
            println!("initial dial");
            feed.events
                .send(LiveEvent::danmaku(77, Some(1), "viewer", "speaking"))
                .await
                .unwrap();
            while pcm.queued_samples() == 0 {
                tokio::task::yield_now().await;
            }
            let mut samples = [0.; 16];
            pcm.fill_fixture_output(&mut samples);
            assert!(samples.iter().all(|sample| *sample > 0.));
            let speaking = wait_room(&mut app, &ctx, |room| room.caption_speaking()).await;
            assert_eq!(speaking.caption_fraction(), Some(0.125));
            for number in 2..=129 {
                feed.events
                    .send(LiveEvent::danmaku(
                        77,
                        Some(1),
                        "viewer",
                        &format!("old-{number}"),
                    ))
                    .await
                    .unwrap();
                if number == 2 {
                    wait_room(&mut app, &ctx, |room| room.history.messages >= 2).await;
                    assert!(
                        scene_frame(&mut app, &ctx, vec![])
                            .0
                            .iter()
                            .any(|label| label == "speaking")
                    );
                    if check_current_job {
                        scene_frame(
                            &mut app,
                            &ctx,
                            vec![
                                egui::Event::PointerMoved(egui::pos2(300., 350.)),
                                egui::Event::MouseWheel {
                                    unit: egui::MouseWheelUnit::Point,
                                    phase: egui::TouchPhase::Move,
                                    delta: vec2(0., -70.),
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                        );
                        assert!(
                            scene_frame(&mut app, &ctx, vec![])
                                .0
                                .iter()
                                .any(|label| label == "正在读 · viewer：speaking")
                        );
                    }
                    profile
                        .apply(danmakuvoice::PreviewAction::Speech(false))
                        .await
                        .unwrap();
                    if check_current_job {
                        wait_room(&mut app, &ctx, |r| r.now_reading().is_none()).await;
                        assert!(
                            !scene_frame(&mut app, &ctx, vec![])
                                .0
                                .iter()
                                .any(|label| label.starts_with("正在读 ·"))
                        );
                        assert_eq!(pcm.queued_samples(), 0);
                        app.bridge.as_mut().unwrap().stop_room();
                        return;
                    }
                    assert_eq!(pcm.queued_samples(), 0);
                    pcm.fill_fixture_output(&mut samples);
                    assert_eq!(samples, [0.; 16]);
                }
            }
            let before = wait_room(&mut app, &ctx, |room| room.history.messages == 129).await;
            println!("archive ready");
            assert!(
                scene_frame(&mut app, &ctx, vec![])
                    .0
                    .iter()
                    .any(|label| label == "old-129")
            );
            let request = read_visible(&mut app, &ctx);
            let delayed = request.clone().execute(&profile);
            app.history.accept(request.execute(&profile));
            click_settings_control(&mut app, &ctx, "129 句沉在湖里");
            scene_frame(&mut app, &ctx, vec![]);
            assert!(
                app.options.deep,
                "the count must remain clickable over the water preview"
            );
            for (key, deep) in [(egui::Key::PageUp, false), (egui::Key::Enter, true)] {
                scene_frame(&mut app, &ctx, vec![super::depth_keys::press(key)]);
                scene_frame(&mut app, &ctx, vec![]);
                assert_eq!(app.options.deep, deep, "{key:?}");
            }
            let mut bottom = false;
            for _ in 0..100 {
                let labels = scene_frame(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(egui::pos2(240., 370.)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: vec2(0., -100.),
                            phase: egui::TouchPhase::Move,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                )
                .0;
                if labels.iter().any(|label| label == "speaking") {
                    bottom = true;
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(
                bottom && app.options.deep,
                "oldest history page not reached"
            );
            let interrupted = Instant::now();
            feed.disconnect.cancel();
            wait_room(&mut app, &ctx, |room| room.status == "reconnecting").await;
            assert!(
                feed.events
                    .send(LiveEvent::danmaku(77, None, "late", "retired"))
                    .await
                    .is_err()
            );
            let next = dials.recv().await.unwrap();
            assert!(interrupted.elapsed() >= Duration::from_secs(1));
            println!("redial");
            next.events
                .send(LiveEvent::danmaku(77, Some(1), "viewer", "after reconnect"))
                .await
                .unwrap();
            let resumed = wait_room(&mut app, &ctx, |room| room.history.messages == 130).await;
            assert_eq!(resumed.session, before.session);
            assert_eq!(resumed.history.session_id, before.history.session_id);
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(labels.iter().any(|label| label == "speaking"), "{labels:?}");
            assert!(
                labels.iter().any(|label| label.starts_with("1 ·")),
                "{labels:?}"
            );
            assert_eq!(pcm.queued_samples(), 0);
            click_scene_at(&mut app, &ctx, egui::pos2(881., 20.));
            click_settings_control(&mut app, &ctx, "直播间");
            assert!(
                scene_frame(&mut app, &ctx, vec![])
                    .0
                    .iter()
                    .any(|s| s == "停止接收")
            );
            next.disconnect.cancel();
            wait_room(&mut app, &ctx, |room| room.status == "reconnecting").await;
            while app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(labels.iter().any(|s| s == "正在重连"));
            click_settings_control(&mut app, &ctx, "停止接收");
            while app.bridge.as_ref().unwrap().room.is_some() {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            assert!(
                tokio::time::timeout(Duration::from_millis(2300), dials.recv())
                    .await
                    .is_err()
            );
            set_room(&mut db, 88);
            app.bridge.as_mut().unwrap().enter_room(entry(88, false));
            let current = dials.recv().await.unwrap();
            current
                .events
                .send(LiveEvent::danmaku(88, None, "viewer", "replacement"))
                .await
                .unwrap();
            let fresh = wait_room(&mut app, &ctx, |room| room.history.messages == 1).await;
            assert_ne!(fresh.history.session_id, before.history.session_id);
            app.history.accept(delayed);
            let labels = loop {
                let labels = scene_frame(&mut app, &ctx, vec![]).0;
                if labels.iter().any(|label| label == "replacement") {
                    break labels;
                }
                tokio::task::yield_now().await;
            };
            assert!(
                !labels
                    .iter()
                    .any(|label| label.contains("old-") || label == "retired")
            );
            assert_eq!(pcm.queued_samples(), 0);
            app.bridge.as_mut().unwrap().stop_room();
        })
        .await
        .unwrap();
    });
    drop(app);
    runtime.block_on(async {
        tokio::task::spawn_blocking(move || cleanup.finish(Duration::from_secs(3)))
            .await
            .unwrap()
            .unwrap();
    });
    assert!(platform.finish().is_empty());
}
