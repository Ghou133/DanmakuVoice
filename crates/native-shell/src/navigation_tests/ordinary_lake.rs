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
            br#"{"user_id":11,"sessdata":"fixture","bili_jct":"fixture"}"#,
        )
        .unwrap(),
    )
    .unwrap();
    let mut prefs = db.load_desktop_preferences().unwrap();
    prefs.native_welcome_dismissed = true;
    prefs.onboarding_done = true;
    prefs.broadcaster_uid = Some(11);
    db.save_desktop_preferences(&prefs).unwrap();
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

#[test]
fn ordinary_lake_continuity() {
    let parent = tempfile::tempdir().unwrap();
    drop(OfflinePreview::open_saved(Some(parent.path())).unwrap());
    let mut db = DataStore::open(parent.path().join("DanmakuVoice-native-internal")).unwrap();
    prepare(&mut db);
    set_room(&mut db, 77);
    let profile = Arc::new(OfflinePreview::open_account_profile(Some(parent.path())).unwrap());
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let pcm = AudioWriter::memory_fixture(24_000, 512);
    let mut app = scene_harness(false);
    app.bridge = Some(bridge::Bridge::open_worker(
        ctx.clone(),
        cleanup.clone(),
        false,
        AuditionOutput::Memory(pcm.clone()),
        false,
        {
            let profile = profile.clone();
            move || Ok(profile)
        },
    ));
    let deadline = Instant::now() + Duration::from_secs(8);
    while !app.first_snapshot {
        scene_frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), async {
            let scheduler = scheduler::spawn(Arc::new(HeldPcm(pcm.clone())));
            let entry = |room, speech| NativeRoomEntry {
                uid: 11,
                room,
                speech,
                revision: profile.snapshot_since(None).unwrap()["config_revision"]
                    .as_u64()
                    .unwrap(),
            };
            let (mut updates, feed) = profile
                .enter_memory_room(entry(77, true), scheduler.clone())
                .await
                .unwrap();
            feed.send(LiveEvent::danmaku(77, Some(1), "viewer", "speaking"))
                .await
                .unwrap();
            while pcm.queued_samples() == 0 {
                tokio::task::yield_now().await;
            }
            let mut samples = [0.; 16];
            pcm.fill_fixture_output(&mut samples);
            assert!(samples.iter().all(|sample| *sample > 0.));
            for number in 2..=129 {
                feed.send(LiveEvent::danmaku(
                    77,
                    Some(1),
                    "viewer",
                    &format!("old-{number}"),
                ))
                .await
                .unwrap();
                if number == 2 {
                    while updates.frame().history.messages < 2 {
                        assert!(updates.changed().await);
                    }
                    app.bridge.as_mut().unwrap().room = Some(updates.frame());
                    assert!(
                        scene_frame(&mut app, &ctx, vec![])
                            .0
                            .iter()
                            .any(|label| label == "speaking")
                    );
                    profile
                        .apply(danmakuvoice::PreviewAction::Speech(false))
                        .await
                        .unwrap();
                    assert_eq!(pcm.queued_samples(), 0);
                    pcm.fill_fixture_output(&mut samples);
                    assert_eq!(samples, [0.; 16]);
                }
            }
            while updates.frame().history.messages < 129 {
                assert!(updates.changed().await);
            }
            let before = updates.frame();
            app.bridge.as_mut().unwrap().room = Some(before.clone());
            assert!(
                scene_frame(&mut app, &ctx, vec![])
                    .0
                    .iter()
                    .any(|label| label == "old-129")
            );
            let request = read_visible(&mut app, &ctx);
            let delayed = request.clone().execute(&profile);
            app.history.accept(request.execute(&profile));
            app.options.deep = true;
            scene_frame(&mut app, &ctx, vec![]);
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
            profile.stop_account_session(before.session).await.unwrap();
            let (mut again, next) = profile
                .enter_memory_room(entry(77, false), scheduler.clone())
                .await
                .unwrap();
            next.send(LiveEvent::danmaku(77, Some(1), "viewer", "after reconnect"))
                .await
                .unwrap();
            while again.frame().history.messages < 130 {
                assert!(again.changed().await);
            }
            let resumed = again.frame();
            assert_ne!(resumed.session, before.session);
            assert_eq!(resumed.history.session_id, before.history.session_id);
            app.bridge.as_mut().unwrap().room = Some(resumed.clone());
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(labels.iter().any(|label| label == "speaking"), "{labels:?}");
            assert!(
                labels.iter().any(|label| label.starts_with("1 ·")),
                "{labels:?}"
            );
            assert_eq!(pcm.queued_samples(), 0);
            profile.stop_account_session(resumed.session).await.unwrap();
            set_room(&mut db, 88);
            let (mut replacement, current) = profile
                .enter_memory_room(entry(88, false), scheduler)
                .await
                .unwrap();
            assert!(
                next.send(LiveEvent::danmaku(77, None, "late", "retired"))
                    .await
                    .is_err()
            );
            current
                .send(LiveEvent::danmaku(88, None, "viewer", "replacement"))
                .await
                .unwrap();
            while replacement.frame().history.messages == 0 {
                assert!(replacement.changed().await);
            }
            let fresh = replacement.frame();
            assert_ne!(fresh.history.session_id, before.history.session_id);
            assert_eq!(fresh.history.messages, 1);
            app.bridge.as_mut().unwrap().room = Some(fresh.clone());
            app.bridge.as_mut().unwrap().refresh_room();
            let pending = read_visible(&mut app, &ctx);
            app.history.accept(delayed);
            app.history.accept(pending.execute(&profile));
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(
                labels.iter().any(|label| label == "replacement"),
                "{labels:?}"
            );
            assert!(
                !labels
                    .iter()
                    .any(|label| label.contains("old-") || label == "retired")
            );
            assert_eq!(pcm.queued_samples(), 0);
            profile.stop_account_session(fresh.session).await.unwrap();
        })
        .await
        .unwrap();
    });
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
}
