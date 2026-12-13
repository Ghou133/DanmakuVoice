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
            return frame.as_ref().clone();
        }
        tokio::task::yield_now().await;
    }
}

#[test]
fn ordinary_lake_continuity() {
    exercise_lake(LakeCase::Continuity)
}

#[test]
fn current_live_job_in_history_clears_on_cancel() {
    exercise_lake(LakeCase::CurrentJob)
}

#[test]
fn installed_profile_resumes_once_without_closing_settings_or_undoing_stop() {
    exercise_lake(LakeCase::Startup)
}

enum LakeCase {
    Continuity,
    CurrentJob,
    Startup,
}

fn exercise_lake(case: LakeCase) {
    let check_current_job = matches!(case, LakeCase::CurrentJob);
    let startup = matches!(case, LakeCase::Startup);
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
    // The bridge below always owns the temporary profile, including in the
    // installed UI mode. Never open the real installation in a test.
    app.options.local_profile = Some(if startup {
        ProfileHome::Installed
    } else {
        ProfileHome::Directory(parent.path().into())
    });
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
                tokio::task::yield_now().await;
            }

            let entry = |room, speech| NativeRoomEntry {
                uid: 42,
                room,
                speech,
                revision: profile.snapshot_since(None).unwrap()["config_revision"]
                    .as_u64()
                    .unwrap(),
            };
            if !startup {
                assert!(app.bridge.as_ref().unwrap().room.is_none());
                click_settings_control(&mut app, &ctx, "直播间");
                click_settings_control(&mut app, &ctx, "连接直播间 77");
                assert!(
                    app.bridge.as_ref().unwrap().room_cancel.is_some(),
                    "entry not queued"
                );
            }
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
            if startup {
                assert!(app.drawer, "a startup reply dismissed settings");
                click_settings_control(&mut app, &ctx, "直播间");
                click_settings_control(&mut app, &ctx, "停止接收");
                for _ in 0..4 {
                    loop {
                        scene_frame(&mut app, &ctx, vec![]);
                        tokio::task::yield_now().await;
                        if !app.bridge.as_ref().unwrap().pending {
                            break;
                        }
                    }
                    let bridge = app.bridge.as_ref().unwrap();
                    assert!(bridge.error.is_none(), "{:?}", bridge.error);
                    assert!(bridge.room.is_none() && bridge.room_cancel.is_none());
                }
                assert_eq!(pcm.queued_samples(), 0);
                assert!(matches!(
                    dials.try_recv(),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty)
                ));
                return;
            }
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
            // The room button now finishes over water at 1040×740, where
            // the hover preview can veil the count. Locate the visible link
            // from land, then verify it stays visible under the real pointer.
            let (_, link) = scene_frame_at(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(egui::pos2(480., 220.))],
                Some("129 句沉在湖里"),
            );
            let (_, hover) = scene_frame_at(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(link)],
                Some("129 句沉在湖里"),
            );
            assert_eq!(link, hover);
            click_scene_at(&mut app, &ctx, hover);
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
            println!("resumed same session");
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
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(
                labels.iter().any(|label| label == "换一个"),
                "missing active room edit"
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
            println!(
                "stop requested pending={}",
                app.bridge.as_ref().unwrap().pending
            );
            while app.bridge.as_ref().unwrap().room.is_some() {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            assert!(
                tokio::time::timeout(Duration::from_millis(2300), dials.recv())
                    .await
                    .is_err()
            );
            println!("previous session closed");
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
            println!("new session, delayed history delivered");
            let labels = loop {
                let labels = scene_frame(&mut app, &ctx, vec![]).0;
                assert!(
                    !(labels.iter().any(|label| label == "本场还没有弹幕")
                        && labels.iter().any(|label| label.starts_with("1 ·"))),
                    "an empty archive cannot hold back the first packet"
                );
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

/// Drives only the Room controls. The lookup service, live feed, audio output,
/// SQLite failure and delayed reply are supplied by this isolated fixture.
#[test]
fn ordinary_receiving_room_edit() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let parent = tempfile::tempdir().unwrap();
    drop(OfflinePreview::open_saved(Some(parent.path())).unwrap());
    let dir = parent.path().join("DanmakuVoice-native-internal");
    let mut db = DataStore::open(&dir).unwrap();
    prepare(&mut db);
    set_room(&mut db, 77);
    let sql = rusqlite::Connection::open(dir.join("danmakuvoice.sqlite3")).unwrap();
    let profile = Arc::new(OfflinePreview::open_account_profile(Some(parent.path())).unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let hold = calls.clone();
    let (release, held) = std::sync::mpsc::channel();
    let platform = test_platform::Platform::open(move |path, _| match path {
        "/room/v1/Room/room_init" => {
            let n = hold.fetch_add(1, Ordering::SeqCst);
            if n == 2 {
                held.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            let (room, short) = match n {
                0 | 1 => (8800, 778),
                2 => (9900, 7789),
                3 => (5500, 7785),
                _ => panic!("unexpected room lookup"),
            };
            serde_json::json!({"code":0,"data":{"room_id":room,"short_id":short,"uid":901}})
        }
        "/x/web-interface/nav" => serde_json::json!({"code":-400}),
        "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
        other => panic!("unexpected request {other}"),
    });
    profile.inject_chat_fixture(platform.port).unwrap();
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let cleanup = bridge::Cleanup::default();
    let pcm = AudioWriter::memory_fixture(24_000, 512);
    let mut app = scene_harness(false);
    app.drawer = true;
    app.options.account_profile = true;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let exercise = async {
            let (dial, mut dials) = tokio::sync::mpsc::unbounded_channel();
            app.bridge = Some(bridge::Bridge::memory_worker(
                ctx.clone(),
                cleanup.clone(),
                AuditionOutput::Memory(pcm.clone()),
                profile.clone(),
                scheduler::spawn(Arc::new(HeldPcm(pcm.clone()))),
                dial,
            ));
            while !app.first_snapshot || app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            click_settings_control(&mut app, &ctx, "直播间");
            click_settings_control(&mut app, &ctx, "连接直播间 77");
            let initial = dials.recv().await.unwrap();
            initial
                .events
                .send(LiveEvent::danmaku(77, None, "fixture", "previous"))
                .await
                .unwrap();
            let original = wait_room(&mut app, &ctx, |r| r.history.messages == 1).await;
            click_scene_at(&mut app, &ctx, egui::pos2(881., 20.));
            click_settings_control(&mut app, &ctx, "直播间");
            let select = || {
                let id = ctx.memory(|m| m.focused()).expect("room editor focused");
                egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap()
            };
            let input = |app: &mut App, n: usize, value: &str| {
                click_settings_control(app, &ctx, "换一个");
                scene_frame(app, &ctx, vec![]);
                assert_eq!(select().as_sorted_char_range(), 0usize.into()..n.into());
                scene_frame(app, &ctx, vec![egui::Event::Text(value.into())]);
                scene_frame(app, &ctx, vec![]);
                assert!(select().is_empty(), "typing must replace the current number once");
            };
            input(&mut app, 2, "778");
            click_settings_control(&mut app,&ctx,"直播间号");
            assert_eq!(calls.load(Ordering::SeqCst),0,"a blur must not switch rooms");
            assert!(app.bridge.as_ref().unwrap().room_edit.is_some());
            scene_frame(
                &mut app,
                &ctx,
                vec![super::depth_keys::press(egui::Key::Escape)],
            );
            assert!(app.drawer && app.bridge.as_ref().unwrap().room_edit.is_none());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                profile.current_account_session().unwrap(),
                Some(original.session)
            );
            println!("Esc discarded draft, original session still receiving");
            // Cancel a pending conversion before treating Escape as a request
            // to abandon the edit. A conversion may end with an empty preedit.
            input(&mut app, 2, "778");
            let preedit = |text: &str| egui::Event::Ime(egui::ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            });
            scene_frame(&mut app, &ctx, vec![preedit("九")]);
            scene_frame(&mut app, &ctx, vec![preedit(""), super::depth_keys::press(egui::Key::Escape)]);
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(app.drawer && app.bridge.as_ref().unwrap().room_edit.is_some());
            assert!(labels.iter().any(|label| label == "778"), "{labels:?}");
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(profile.current_account_session().unwrap(), Some(original.session));
            scene_frame(&mut app, &ctx, vec![super::depth_keys::press(egui::Key::Escape)]);
            assert!(app.drawer && app.bridge.as_ref().unwrap().room_edit.is_none());
            sql.execute_batch("CREATE TRIGGER reject_edit BEFORE INSERT ON settings WHEN NEW.key='live' BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
            input(&mut app, 2, "778");
            scene_frame(
                &mut app,
                &ctx,
                vec![super::depth_keys::press(egui::Key::Enter)],
            );
            let recovered = dials.recv().await.unwrap();
            while app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(
                labels.iter().any(|s| s == "778") && labels.iter().any(|s| s == "保存直播间号失败"),
                "{labels:?}"
            );
            let old = app.bridge.as_ref().unwrap().room.as_ref().unwrap();
            assert_eq!(old.history.session_id, original.history.session_id);
            assert_ne!(old.session, original.session);
            assert!(initial.events.is_closed());
            println!(
                "save failure: old feed closed, room 77 redialed, same archive, draft 778 and error visible"
            );
            assert!(select().is_empty(), "failed draft must not be selected for replacement");
            sql.execute_batch("DROP TRIGGER reject_edit").unwrap();
            scene_frame(
                &mut app,
                &ctx,
                vec![super::depth_keys::press(egui::Key::Enter)],
            );
            let replacement = dials.recv().await.unwrap();
            replacement
                .events
                .send(LiveEvent::danmaku(8800, None, "fixture", "replacement"))
                .await
                .unwrap();
            while app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            let new = wait_room(&mut app, &ctx, |r| {
                r.history.room_id == Some(8800) && r.history.messages == 1
            })
            .await;
            assert_ne!(new.history.session_id, original.history.session_id);
            assert!(recovered.events.is_closed());
            let view = profile.snapshot_since(None).unwrap();
            assert_eq!(view["setup"]["room_id"], 778);
            assert_eq!(view["account"]["user_id"], 42);
            assert!(view["setup"]["uid"].is_null());
            assert_eq!(view["setup"]["verified_watch"], true);
            let labels = scene_frame(&mut app, &ctx, vec![]).0;
            assert!(
                labels.iter().any(|l| l == "停止接收") && labels.iter().any(|l| l == "778"),
                "{labels:?}"
            );
            println!(
                "retry Enter: canonical room 8800 receiving, displayed short number 778, account 42, no owner binding"
            );
            input(&mut app, 3, "7789");
            click_settings_control(&mut app,&ctx,"切换房间");
            while calls.load(Ordering::SeqCst) < 3 {
                tokio::task::yield_now().await;
            }
            assert!(replacement.events.is_closed());
            click_settings_control(&mut app, &ctx, "取消连接");
            release.send(()).unwrap();
            while app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            assert!(profile.current_account_session().unwrap().is_none());
            assert_eq!(db.load_live_settings().unwrap().room_id, Some(778));
            assert!(app.bridge.as_ref().unwrap().room.is_none());
            assert!(
                tokio::time::timeout(Duration::from_millis(1200), dials.recv())
                    .await
                    .is_err()
            );
            println!(
                "Cancel during verification: late reply discarded, no write or dial, old receiver stopped"
            );
            click_settings_control(&mut app, &ctx, "连接直播间 778");
            let prior = dials.recv().await.unwrap();
            while app.bridge.as_ref().unwrap().pending || app.drawer {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            click_scene_at(&mut app, &ctx, egui::pos2(881.,20.));
            click_settings_control(&mut app, &ctx, "直播间");
            input(&mut app, 3, "7785");
            // The back chevron is beside the Room title in the ordinary drawer.
            let title = scene_frame_at(&mut app, &ctx, vec![], Some("直播间")).1;
            click_scene_at(&mut app, &ctx, title - vec2(60., 0.));
            while app.drawer_page != drawer::Page::Home || app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            let last = dials.recv().await.unwrap();
            assert!(prior.events.is_closed());
            assert_eq!(db.load_live_settings().unwrap().room_id, Some(7785));
            click_settings_control(&mut app, &ctx, "直播间");
            click_settings_control(&mut app, &ctx, "停止接收");
            while app.bridge.as_ref().unwrap().pending {
                scene_frame(&mut app, &ctx, vec![]);
                tokio::task::yield_now().await;
            }
            assert!(last.events.is_closed());
            println!("Back committed 7785 and returned to settings; Stop closed its receiver");

        };
        tokio::time::timeout(Duration::from_secs(20), exercise).await.unwrap();
    });
    drop(app);
    cleanup.finish(Duration::from_secs(3)).unwrap();
    assert!(platform.finish().is_empty());
}

#[test]
fn threshold_reopened_profile_drives_live_ingress_scheduler_and_memory_pcm() {
    // The live/scheduler tasks may still own their last database reference when
    // the future returns. Finish the runtime before removing the fixture. A
    // failed Windows close must be attributed to this case, never silently lost.
    let parent = tempfile::Builder::new()
        .prefix("gift-threshold-")
        .tempdir()
        .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(exercise_gift_threshold(&parent));
    drop(runtime);
    parent
        .close()
        .expect("release the temporary gift threshold profile");
}

async fn exercise_gift_threshold(parent: &tempfile::TempDir) {
    use danmakuvoice::{
        EventKind,
        app::rule_history::RuleChange,
        preview_rule_toggles::{RulePanelAction, RulePanelEdit},
    };
    use danmakuvoice_engine::scheduler::{JobOrigin, JobState};
    struct Heard {
        pcm: AudioWriter,
        jobs: tokio::sync::mpsc::UnboundedSender<SpeechJob>,
    }
    #[async_trait::async_trait]
    impl JobExecutor for Heard {
        async fn execute(
            &self,
            job: SpeechJob,
            cancel: CancellationToken,
        ) -> Result<JobOutcome, String> {
            self.pcm.activate(job.id);
            self.pcm
                .push_interleaved(job.id, &[0.25; 64], &cancel)
                .await
                .map_err(|e| e.to_string())?;
            let mut rendered = [0.; 64];
            self.pcm.fill_fixture_output(&mut rendered);
            assert!(rendered.iter().all(|v| *v > 0.));
            self.jobs.send(job).unwrap();
            Ok(JobOutcome::default())
        }
    }
    drop(OfflinePreview::open_saved(Some(parent.path())).unwrap());
    {
        let mut db = DataStore::open(parent.path().join("DanmakuVoice-native-internal")).unwrap();
        prepare(&mut db);
        set_room(&mut db, 77);
    }
    let rev = |app: &OfflinePreview| {
        app.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap()
    };
    {
        let app = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        app.change_rules(RuleChange::Panel(RulePanelAction::Events(RulePanelEdit {
            revision: rev(&app),
            gift_minimum: Some(10.),
            ..Default::default()
        })))
        .await
        .unwrap();
    }
    let app = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    let v = app.snapshot_since(None).unwrap();
    assert_eq!(v["rules"]["events"]["gift_threshold_yuan"], 10.);
    assert_eq!(v["rules"]["events"]["free_gift_on"], false);
    let (tx, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let (dial, mut dials) = tokio::sync::mpsc::unbounded_channel();
    let queue = scheduler::spawn(Arc::new(Heard {
        pcm: AudioWriter::memory_fixture(48000, 1024),
        jobs: tx,
    }));
    let cancel = CancellationToken::new();
    tokio::time::timeout(Duration::from_secs(8), async {
        let mut updates = app
            .enter_memory_room(
                NativeRoomEntry {
                    uid: 42,
                    room: 77,
                    speech: true,
                    revision: rev(&app),
                },
                queue.clone(),
                &cancel,
                dial,
            )
            .await
            .unwrap();
        let feed = dials.recv().await.unwrap();
        for (i, price) in [9.9, 10., 10.1, 0.].into_iter().enumerate() {
            let mut gift = LiveEvent::danmaku(77, Some(i as u64 + 1), "小葵", "");
            gift.kind = EventKind::Gift;
            gift.gift_name = format!("花束{i}");
            gift.quantity = 1;
            gift.coin_type = Some(if i == 3 { "silver" } else { "gold" }.into());
            gift.price_yuan = price;
            gift.platform_event_id = Some(format!("test-{i}"));
            feed.events.send(gift).await.unwrap();
        }
        while updates.frame().history.messages < 4 {
            assert!(updates.changed().await);
        }
        let mut state = queue.state();
        let end = state
            .wait_for(|s| s.history.len() >= 2 && s.current.is_none() && s.pending.is_empty())
            .await
            .unwrap()
            .clone();
        assert_eq!(end.history.len(), 2);
        assert!(end.history.iter().all(|j| j.state == JobState::Played));
        for (i, paid) in [(1, 10.), (2, 10.1)] {
            let job = heard.recv().await.unwrap();
            assert_eq!(job.origin, JobOrigin::Live);
            assert_eq!(job.preview.event.price_yuan, paid);
            assert!(job.preview.final_text.contains(&format!("花束{i}")));
        }
        assert!(heard.try_recv().is_err());
        app.stop_account_room().await.unwrap();
    })
    .await
    .unwrap();
}
