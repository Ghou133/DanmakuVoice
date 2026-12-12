use super::*;

#[test]
fn lake_remove_default_voice_rolls_back_references_and_keeps_other_settings() {
    with_clean_application_profiles(
        lake_remove_default_voice_rolls_back_references_and_keeps_other_settings_in_profile,
    );
}

async fn lake_remove_default_voice_rolls_back_references_and_keeps_other_settings_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("bindings.save", json!({"id":"bound","binding":{"platform":"bilibili","user_id":77,"legacy_user_name":null,"preset_id":"voice","enabled":true}})).await.unwrap();
    let before = app.snapshot().unwrap();
    assert!(
        app.dispatch("presets.remove", json!({"id":"voice","confirmed":true}))
            .await
            .is_err()
    );
    let failed = app.snapshot().unwrap();
    assert_eq!(failed["rules"], before["rules"]);
    assert_eq!(failed["presets"], before["presets"]);
    app.dispatch("bindings.delete", json!({"id":"bound","confirmed":true}))
        .await
        .unwrap();
    assert!(
        app.dispatch("presets.remove", json!({"id":"voice"}))
            .await
            .is_err()
    );
    let removed = app
        .dispatch("presets.remove", json!({"id":"voice","confirmed":true}))
        .await
        .unwrap();
    assert!(removed["presets"].as_array().unwrap().is_empty());
    assert!(removed["rules"]["default_preset_id"].is_null());
    assert_eq!(removed["rules"]["default_preset_explicitly_cleared"], true);
    assert_eq!(removed["connections"], before["connections"]);
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    assert!(reopened.snapshot().unwrap()["rules"]["default_preset_id"].is_null());
}

#[test]
fn lake_catalog_preview_is_ephemeral_and_validates_the_voice() {
    with_clean_application_profiles(lake_catalog_preview_in_profile);
}

async fn lake_catalog_preview_in_profile(profiles: &ApplicationTestProfiles) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    let state = app.lock().unwrap();
    let before = state.store.presets().unwrap();
    let rules = state.store.load_rules().unwrap();
    let preview = catalog_audition_preview(
        &state.store,
        &json!({"connection_id":"local","voice_id":"new-role","text":"preview only"}),
    )
    .unwrap();
    assert_eq!(preview.final_text, "preview only");
    assert_eq!(preview.voice.unwrap().voice_id, "new-role");
    assert_eq!(json!(state.store.presets().unwrap()), json!(before));
    assert_eq!(json!(state.store.load_rules().unwrap()), json!(rules));
    assert!(
        catalog_audition_preview(
            &state.store,
            &json!({"connection_id":"missing","voice_id":"new-role","text":"preview"})
        )
        .is_err()
    );
    assert!(
        catalog_audition_preview(
            &state.store,
            &json!({"connection_id":"local","voice_id":"new-role","text":""})
        )
        .is_err()
    );
}

#[test]
fn lake_setup_flag_is_opt_in_and_preserves_isolated_launch_options() {
    let normal = LaunchOptions::parse(Vec::<OsString>::new()).unwrap();
    assert!(!normal.show_setup);
    let setup = LaunchOptions::parse([
        OsString::from("--setup"),
        OsString::from("--disable-network"),
        OsString::from("--data-dir"),
        OsString::from("lake-setup-fixture"),
    ])
    .unwrap();
    assert!(setup.show_setup);
    assert!(setup.disable_network);
    assert!(setup.data_dir.ends_with("lake-setup-fixture"));
}

#[tokio::test]
async fn overlay_title_edit_preserves_options_token_and_live_queue() {
    let (directory, app) = isolated(true);
    let before = app.snapshot().unwrap();
    assert!(
        app.dispatch("overlay.title.save", json!({"title":"今晚"}))
            .await
            .is_err()
    );
    let mut settings = app.lock().unwrap().overlay_settings.clone();
    settings.enabled = true;
    settings.scale = 1.4;
    settings.offset_x = 31;
    settings.offset_y = -17;
    settings.tagline = "keep this line".into();
    settings.show_gift = false;
    app.dispatch("overlay.save", json!({"settings":settings}))
        .await
        .unwrap();
    let saved = app
        .dispatch("overlay.title.save", json!({"title":"  今晚的弹幕  "}))
        .await
        .unwrap();
    settings.title = "今晚的弹幕".into();
    assert_eq!(saved["overlay"]["settings"], json!(settings));
    for key in ["queue", "live", "rules"] {
        assert_eq!(saved[key], before[key]);
    }
    assert!(
        app.dispatch("overlay.title.save", json!({"title":""}))
            .await
            .is_err()
    );
    assert!(
        app.dispatch("overlay.title.save", json!({"title":"字".repeat(25)}))
            .await
            .is_err()
    );
    assert_eq!(
        app.snapshot().unwrap()["overlay"]["settings"]["title"],
        "今晚的弹幕"
    );
    settings.title = "字".repeat(24);
    let saved = app
        .dispatch("overlay.title.save", json!({"title":settings.title}))
        .await
        .unwrap();
    assert_eq!(saved["overlay"]["settings"], json!(settings));
    drop(app);
    let reopened = Application::new(directory.path().to_path_buf(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["overlay"]["settings"],
        json!(settings)
    );
}

#[tokio::test]
async fn overlay_offsets_persist_reach_pages_and_reject_invalid_edits() {
    let (directory, app) = isolated(true);
    let before = app.snapshot().unwrap();
    let mut settings = before["overlay"]["settings"].clone();
    settings["offset_x"] = json!(-47);
    settings["offset_y"] = json!(29);
    let saved = app
        .dispatch("overlay.save", json!({"settings":settings}))
        .await
        .unwrap();
    assert_eq!(saved["overlay"]["settings"], settings);
    for key in ["queue", "live", "rules"] {
        assert_eq!(saved[key], before[key]);
    }
    {
        let state = app.lock().unwrap();
        let config = overlay_config(&state.overlay_settings);
        assert_eq!(config["offset_x"], -47);
        assert_eq!(config["offset_y"], 29);
        assert!(config.get("token").is_none());
        assert!(config.get("port").is_none());
    }
    for invalid in [json!(-8193), json!(8193), json!(1.5), json!("2")] {
        for key in ["offset_x", "offset_y"] {
            let mut edited = settings.clone();
            edited[key] = invalid.clone();
            assert!(
                app.dispatch("overlay.save", json!({"settings":edited}))
                    .await
                    .is_err()
            );
            assert_eq!(app.snapshot().unwrap()["overlay"]["settings"], settings);
        }
    }
    drop(app);
    let reopened = Application::new(directory.path().to_path_buf(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["overlay"]["settings"],
        settings
    );
}

#[tokio::test]
async fn lake_overlay_migrates_old_style_and_previews_the_obs_feed() {
    let (directory, app) = isolated(true);
    let mut legacy = app.snapshot().unwrap()["overlay"]["settings"].clone();
    legacy["style"] = json!("card");
    legacy["vignette"] = json!(0.9);
    legacy["linger_seconds"] = json!(60);
    legacy["offset_x"] = json!(-49);
    legacy["offset_y"] = json!(83);
    legacy["scale"] = json!(1.25);
    legacy["title"] = json!("保留的刊头");
    {
        let mut state = app.lock().unwrap();
        state
            .store
            .save_overlay_settings(&serde_json::from_value(legacy).unwrap())
            .unwrap();
    }
    drop(app);
    let reopened = Application::new(directory.path().to_path_buf(), true).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    let settings = &snapshot["overlay"]["settings"];
    assert_eq!(settings["style"], "spine");
    // The vignette is a readability control again, so an earlier choice is kept.
    assert!((settings["vignette"].as_f64().unwrap() - 0.9).abs() < 0.00001);
    assert!((settings["history_opacity"].as_f64().unwrap() - 0.72).abs() < 0.00001);
    assert_eq!(settings["linger_seconds"], 14);
    assert_eq!(settings["offset_x"], -49);
    assert_eq!(settings["offset_y"], 83);
    assert_eq!(settings["scale"], 1.25);
    assert_eq!(settings["title"], "保留的刊头");
    let state = reopened.lock().unwrap();
    state
        .overlay_hub
        .publish_item(json!({"kind":"danmaku","message":"fixture live feed","at":1}));
    let feed = state.overlay_hub.replay_snapshot();
    drop(state);
    assert_eq!(reopened.snapshot().unwrap()["overlay"]["preview"], feed);
    assert!(feed["config"].get("token").is_none());
    assert!(feed["config"].get("port").is_none());
}

#[tokio::test]
async fn language_change_persists_and_preserves_playback_and_existing_configuration() {
    let (directory, app) = isolated(true);
    app.dispatch(
        "preferences.save",
        json!({"preferences":{"master_volume":0.65,"muted":true,"appearance":"dark"}}),
    )
    .await
    .unwrap();
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    scheduler.start().await.unwrap();
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    let before = app.snapshot().unwrap();
    assert_eq!(before["preferences"]["language"], "zh-CN");
    let changed = app
        .dispatch("preferences.save", json!({"preferences":{"language":"en"}}))
        .await
        .unwrap();
    assert_eq!(changed["preferences"]["language"], "en");
    for key in ["rules", "presets", "bindings", "queue", "live"] {
        assert_eq!(before[key], changed[key], "{key}");
    }
    assert_eq!(
        changed["preferences"]["master_volume"],
        before["preferences"]["master_volume"]
    );
    assert_eq!(changed["preferences"]["muted"], true);
    assert_eq!(changed["preferences"]["appearance"], "dark");
    assert!(scheduler.state().borrow().accepting);
    assert!(
        app.dispatch("preferences.save", json!({"preferences":{"language":"fr"}}))
            .await
            .is_err()
    );
    assert_eq!(app.snapshot().unwrap()["preferences"]["language"], "en");
    assert!(scheduler.state().borrow().accepting);
    app.stop(true).await.unwrap();
    drop(app);
    let reopened = Application::new(directory.path().to_path_buf(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["preferences"]["language"],
        "en"
    );
    let chinese = reopened
        .dispatch(
            "preferences.save",
            json!({"preferences":{"language":"zh-CN"}}),
        )
        .await
        .unwrap();
    assert_eq!(chinese["preferences"]["language"], "zh-CN");
}

#[tokio::test]
async fn command_failure_codes_survive_snapshot_without_overriding_typed_causes() {
    let (_directory, app) = isolated(true);
    let error = app.dispatch("connections.save", json!({"connection":{
        "id":"bad-endpoint","name":"local","settings":{"provider":"dots","endpoint":"not a URL","timeout_secs":30},"has_credential":false
    }})).await.unwrap_err();
    assert!(error.ends_with("[DV-S22]"), "{error}");
    assert!(!error.contains("DV-X08"));
    assert_eq!(app.snapshot().unwrap()["status"]["message"], error);
    let unknown = app
        .dispatch("unknown.operation", json!({}))
        .await
        .unwrap_err();
    assert!(unknown.ends_with("[DV-X00]"));
}

#[tokio::test]
async fn offline_output_test_checks_mute_without_requiring_a_cloud_account() {
    let (_directory, app) = isolated(true);
    app.dispatch("preferences.save", json!({"preferences":{"muted":true}}))
        .await
        .unwrap();
    let error = app.dispatch("audio.test", json!({})).await.unwrap_err();
    assert!(error.contains("取消静音"), "{error}");
    assert!(app.lock().unwrap().store.connections().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "plays a 600 ms local tone on the physical default output; no network or accounts"]
async fn local_output_test_reaches_physical_device_without_cloud_login() {
    let (_directory, app) = isolated(true);
    assert!(danmakuvoice_engine::audio::default_output_available());
    app.dispatch("audio.test", json!({})).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let snapshot = app.snapshot().unwrap();
            if let Some(record) = snapshot["queue"]["history"]
                .as_array()
                .and_then(|rows| rows.last())
            {
                assert_eq!(record["state"], "played", "{record}");
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    app.dispatch("queue.stop", json!({})).await.unwrap();
    assert!(app.lock().unwrap().store.connections().unwrap().is_empty());
}

#[tokio::test]
async fn muting_preserves_volume_and_survives_restart() {
    let (directory, app) = isolated(true);
    app.dispatch(
        "preferences.save",
        json!({"preferences":{"master_volume":0.65}}),
    )
    .await
    .unwrap();
    let snapshot = app
        .dispatch("preferences.save", json!({"preferences":{"muted":true}}))
        .await
        .unwrap();
    assert_eq!(snapshot["preferences"]["muted"], true);
    assert_eq!(app.lock().unwrap().prefs.playback_volume(), 0.0);
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    assert!(reopened.lock().unwrap().prefs.muted);
    assert!((reopened.lock().unwrap().prefs.master_volume - 0.65).abs() < 0.00001);
    reopened
        .dispatch("preferences.save", json!({"preferences":{"muted":false}}))
        .await
        .unwrap();
    assert!((reopened.lock().unwrap().prefs.playback_volume() - 0.65).abs() < 0.00001);
}

#[tokio::test]
async fn polling_omits_unchanged_configuration_and_refreshes_after_edits() {
    let (_directory, app) = isolated(true);
    let full = app.snapshot().unwrap();
    let revision = full["config_revision"].as_u64().unwrap();
    let delta = app.snapshot_since(Some(revision)).unwrap();
    assert_eq!(delta["config_unchanged"], true);
    assert!(delta.get("presets").is_none());
    assert!(delta.get("doubao_voices").is_none());
    let mut merged = full.clone();
    merged
        .as_object_mut()
        .unwrap()
        .extend(delta.as_object().unwrap().clone());
    merged["config_unchanged"] = json!(false);
    assert_eq!(merged, full);
    let full_size = serde_json::to_vec(&full).unwrap().len();
    let delta_size = serde_json::to_vec(&delta).unwrap().len();
    assert!(delta_size < full_size);
    println!("snapshot IPC bytes: full={full_size}, delta={delta_size}");
    app.dispatch(
        "preferences.save",
        json!({"preferences":{"master_volume":0.5}}),
    )
    .await
    .unwrap();
    let changed = app.snapshot_since(Some(revision)).unwrap();
    assert_eq!(changed["config_unchanged"], false);
    assert!(changed.get("presets").is_some());
    assert_eq!(changed["preferences"]["master_volume"], 0.5);
    assert_ne!(changed["config_revision"], revision);
    assert_eq!(
        app.snapshot_since(Some(u64::MAX)).unwrap()["config_unchanged"],
        false
    );
}

#[tokio::test]
async fn runtime_commands_keep_the_configuration_revision_and_error_status_fresh() {
    let (_directory, app) = isolated(true);
    let revision = app.snapshot().unwrap()["config_revision"].as_u64().unwrap();
    for action in [
        "queue.skip",
        "queue.clear",
        "queue.stop",
        "live.disconnect",
        "bili.qr.cancel",
        "doubao.qr.cancel",
        "migration.cancel",
    ] {
        let result = app.dispatch(action, json!({})).await.unwrap();
        assert_eq!(result["config_revision"], revision, "{action}");
        assert_eq!(
            app.snapshot_since(Some(revision)).unwrap()["config_unchanged"],
            true,
            "{action}"
        );
    }
    assert!(app.dispatch("queue.jump", json!({"id":999})).await.is_err());
    let error = app.snapshot_since(Some(revision)).unwrap();
    assert_eq!(error["config_unchanged"], true);
    assert_eq!(error["status"]["error"], true);
    let saved = app
        .dispatch(
            "preferences.save",
            json!({"preferences":{"master_volume":0.45}}),
        )
        .await
        .unwrap();
    assert_ne!(saved["config_revision"], revision);
    assert_eq!(saved["status"]["error"], false);
}

#[tokio::test]
async fn runtime_dispatch_cache_comparison_uses_identical_configuration_and_load() {
    let (_directory, app) = isolated(true);
    app.snapshot().unwrap();
    let repeats = 200;
    // This reproduces the previous unconditional invalidation path while using
    // exactly the same command, configuration, process and build as the cache.
    let previous_start = Instant::now();
    for _ in 0..repeats {
        app.lock().unwrap().config_snapshot = None;
        app.dispatch("queue.skip", json!({})).await.unwrap();
    }
    let previous = previous_start.elapsed();
    let revision = app.snapshot().unwrap()["config_revision"].as_u64().unwrap();
    let cached_start = Instant::now();
    for _ in 0..repeats {
        app.dispatch("queue.skip", json!({})).await.unwrap();
    }
    let cached = cached_start.elapsed();
    assert_eq!(app.snapshot().unwrap()["config_revision"], revision);
    println!(
        "runtime dispatch {repeats} calls: previous invalidation={}us, cache={}us",
        previous.as_micros(),
        cached.as_micros()
    );
}

#[tokio::test]
async fn pending_fish_verification_cannot_restore_credentials_after_a_clear_or_stop() {
    for action in ["connections.clear_credential", "data.clear", "queue.stop"] {
        let (_directory, app) = isolated(false);
        let connection = ServiceConnection {
            id: "review-fish".into(),
            name: "Fish Audio".into(),
            settings: ConnectionSettings::FishAudio { timeout_secs: 30 },
            has_credential: false,
        };
        app.lock()
            .unwrap()
            .store
            .save_connection(&connection)
            .unwrap();
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let pending = app.clone();
        let login = tokio::spawn(async move {
            pending
                .connect_fish_with_verify(
                    &mut json!({"connection_id":"review-fish","credential":"sk-test-only-placeholder"}),
                    |_| async move {
                        entered_tx.send(()).unwrap();
                        release_rx.await.unwrap();
                        Ok(())
                    },
                )
                .await
        });
        entered_rx.await.unwrap();
        app.dispatch(action, json!({"id":"review-fish","confirmed":true}))
            .await
            .unwrap();
        release_tx.send(()).unwrap();
        let error = tokio::time::timeout(Duration::from_secs(2), login)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert!(error.contains("登录已取消"), "{action}: {error}");
        let state = app.lock().unwrap();
        if action == "data.clear" {
            assert!(state.store.connections().unwrap().is_empty());
        } else {
            assert!(
                state
                    .store
                    .connection_credential("review-fish")
                    .unwrap()
                    .is_none(),
                "{action}"
            );
        }
    }
}

#[tokio::test]
async fn rejected_preferences_release_the_reconfiguration_guard() {
    let (_directory, app) = isolated(true);
    assert!(
        app.dispatch("preferences.save", json!({"preferences":{"scale":9}}))
            .await
            .is_err()
    );
    assert!(!app.lock().unwrap().reconfiguring);
    let saved = app
        .dispatch(
            "preferences.save",
            json!({"preferences":{"master_volume":0.35}}),
        )
        .await
        .unwrap();
    assert_eq!(saved["preferences"]["master_volume"], 0.35_f32 as f64);
}

#[tokio::test]
async fn anonymous_entry_points_reject_before_changing_room_credentials_or_pending_login() {
    for network_disabled in [false, true] {
        let (_directory, app) = isolated(network_disabled);
        install_profile_session(&app);
        app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
            .await
            .unwrap();
        let (prefs, qr_generation, qr_cancel) = {
            let mut state = app.lock().unwrap();
            state.prefs.broadcaster_uid = Some(77);
            state.save_preferences().unwrap();
            let (generation, cancel) = state.begin_qr("bilibili");
            (state.prefs.clone(), generation, cancel)
        };
        let live = app.lock().unwrap().store.load_live_settings().unwrap();
        for (action, payload) in [
            ("onboarding.anonymous", json!({"uid":"99"})),
            ("onboarding.anonymous", json!({"uid":"0"})),
            ("live.connect", json!({"authenticated":false})),
            ("live.save", json!({"room_id":999,"authenticated":false})),
            (
                "preferences.save",
                json!({"preferences":{"authenticated":false}}),
            ),
        ] {
            let error = app.dispatch(action, payload).await.unwrap_err();
            assert!(error.contains(ANONYMOUS_DISABLED), "{action}: {error}");
            let state = app.lock().unwrap();
            assert_eq!(state.store.load_live_settings().unwrap(), live);
            assert_eq!(state.prefs, prefs);
            assert_eq!(state.store.load_desktop_preferences().unwrap(), prefs);
            assert_eq!(
                state.store.load_bili_session().unwrap().unwrap().user_id(),
                42
            );
            assert_eq!(state.qr_generation, qr_generation);
            assert!(!qr_cancel.is_cancelled());
            assert!(state.live.is_none());
            assert!(!state.connecting);
            assert!(state.scheduler.is_none());
            assert!(state.audio.is_none());
        }
    }
}

#[tokio::test]
async fn legacy_anonymous_room_requires_real_credentials_for_manual_and_startup_reception() {
    let (directory, app) = isolated(false);
    let (legacy_prefs, live_settings) = {
        let mut state = app.lock().unwrap();
        let mut settings = state.store.load_live_settings().unwrap();
        settings.room_id = Some(123);
        state.store.save_live_settings(&settings).unwrap();
        state.prefs.authenticated = false;
        state.prefs.onboarding_done = true;
        state.prefs.broadcaster_uid = Some(77);
        state.prefs.tts_enabled = false;
        // Write the former format directly to exercise startup compatibility.
        let prefs = state.prefs.clone();
        state.store.save_desktop_preferences(&prefs).unwrap();
        (state.prefs.clone(), settings)
    };
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), false).unwrap();
    assert_eq!(reopened.snapshot().unwrap()["setup"]["mode"], "account");
    assert_eq!(
        reopened.snapshot().unwrap()["preferences"]["authenticated"],
        true
    );
    // A display cache is not a stored credential and cannot authorize reception.
    reopened.lock().unwrap().bili_user_id = Some(42);
    for authenticated in [None, Some(true)] {
        let error = reopened.connect(authenticated).await.unwrap_err();
        assert!(error.contains("请先扫码登录 B 站账号"), "{error}");
    }
    reopened.auto_connect_saved_room().await;
    let state = reopened.lock().unwrap();
    assert!(state.status_error);
    assert!(state.status.contains("请先扫码登录 B 站账号"));
    assert!(state.startup_connection_attempted);
    assert!(state.live.is_none());
    assert!(!state.connecting);
    assert!(state.scheduler.is_none());
    assert!(state.audio.is_none());
    assert_eq!(state.store.load_live_settings().unwrap(), live_settings);
    assert_eq!(
        state.store.load_desktop_preferences().unwrap(),
        legacy_prefs
    );
    assert_eq!(state.prefs.broadcaster_uid, Some(77));
}

#[tokio::test]
async fn legacy_anonymous_preferences_preserve_saved_account_and_other_broadcaster_room() {
    let (directory, app) = isolated(true);
    install_profile_session(&app);
    {
        let mut state = app.lock().unwrap();
        let mut settings = state.store.load_live_settings().unwrap();
        settings.room_id = Some(123);
        state.store.save_live_settings(&settings).unwrap();
        state.prefs.authenticated = false;
        state.prefs.broadcaster_uid = Some(77);
        let prefs = state.prefs.clone();
        state.store.save_desktop_preferences(&prefs).unwrap();
    }
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!(snapshot["setup"]["mode"], "account");
    assert_eq!(snapshot["setup"]["uid"], 77);
    assert_eq!(snapshot["setup"]["room_id"], 123);
    assert_eq!(snapshot["account"]["user_id"], 42);
    let saved = reopened
        .dispatch("live.save", json!({"room_id":456}))
        .await
        .unwrap();
    assert_eq!(saved["setup"]["uid"], 77);
    assert_eq!(saved["setup"]["room_id"], 456);
    assert_eq!(saved["account"]["user_id"], 42);
    assert_eq!(saved["preferences"]["authenticated"], true);
    let logged_out = reopened
        .dispatch("bili.logout", json!({"confirmed":true}))
        .await
        .unwrap();
    assert_eq!(logged_out["setup"]["mode"], "account");
    assert_eq!(logged_out["setup"]["uid"], 77);
    assert_eq!(logged_out["setup"]["room_id"], 456);
    assert!(logged_out["account"]["user_id"].is_null());
    assert!(
        reopened
            .lock()
            .unwrap()
            .store
            .load_bili_session()
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn room_resolution_without_the_same_saved_session_cannot_commit() {
    let (_directory, app) = isolated(true);
    app.dispatch("live.save", json!({"room_id":123}))
        .await
        .unwrap();
    let (generation, cancel) = {
        let state = app.lock().unwrap();
        (state.qr_generation, state.qr_cancel.clone())
    };
    assert!(
        !app.commit_room_resolution(generation, &cancel, 42, 999)
            .await
            .unwrap()
    );
    install_profile_session(&app);
    assert!(
        !app.commit_room_resolution(generation, &cancel, 77, 999)
            .await
            .unwrap()
    );
    assert_eq!(app.snapshot().unwrap()["setup"]["room_id"], 123);
    assert!(app.lock().unwrap().live.is_none());
}

#[tokio::test]
async fn startup_listener_skips_incomplete_and_offline_profiles() {
    for disabled in [false, true] {
        let (_directory, app) = isolated(disabled);
        app.auto_connect_saved_room().await;
        assert!(app.lock().unwrap().startup_connection_attempted);
        assert!(
            !app.snapshot().unwrap()["status"]["error"]
                .as_bool()
                .unwrap()
        );
        assert!(!app.lock().unwrap().connecting);
        assert!(app.lock().unwrap().live.is_none());
    }
    let (_directory, app) = isolated(true);
    {
        let mut state = app.lock().unwrap();
        state.prefs.onboarding_done = true;
        let mut live = state.store.load_live_settings().unwrap();
        live.room_id = Some(123);
        state.store.save_live_settings(&live).unwrap();
    }
    app.auto_connect_saved_room().await;
    assert!(app.lock().unwrap().live.is_none());
    assert!(!app.lock().unwrap().status_error);
}

#[tokio::test]
async fn startup_listener_attempts_once_and_exposes_validation_failure_without_network() {
    let (_directory, app) = isolated(false);
    {
        let mut state = app.lock().unwrap();
        state.prefs.onboarding_done = true;
        state.prefs.authenticated = true;
        let mut live = state.store.load_live_settings().unwrap();
        live.room_id = Some(123);
        state.store.save_live_settings(&live).unwrap();
    }
    // Missing credentials fail before any request, audio device or service startup.
    app.auto_connect_saved_room().await;
    assert!(
        app.snapshot().unwrap()["status"]["message"]
            .as_str()
            .unwrap()
            .contains("自动连接")
    );
    app.lock().unwrap().status.clear();
    app.auto_connect_saved_room().await;
    assert!(app.lock().unwrap().status.is_empty());
    assert!(app.lock().unwrap().live.is_none());
}

#[tokio::test]
async fn startup_listener_yields_to_an_explicit_stop_while_waiting_for_the_activity_gate() {
    let (_directory, app) = isolated(false);
    let gate = {
        let mut state = app.lock().unwrap();
        state.prefs.onboarding_done = true;
        state.prefs.authenticated = true;
        let mut live = state.store.load_live_settings().unwrap();
        live.room_id = Some(123);
        state.store.save_live_settings(&live).unwrap();
        state.activity_gate.clone()
    };
    let guard = gate.lock().await;
    let starting = app.clone();
    let task = tokio::spawn(async move { starting.auto_connect_saved_room().await });
    tokio::time::timeout(Duration::from_secs(2), async {
        while !app.lock().unwrap().startup_connection_attempted {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    app.lock().unwrap().explicit_stop_epoch += 1;
    drop(guard);
    task.await.unwrap();
    assert!(app.lock().unwrap().live.is_none());
    assert!(!app.lock().unwrap().status_error);
}
use danmakuvoice_engine::scheduler::{JobExecutor, JobState};
use tempfile::TempDir;

#[test]
fn default_data_directory_is_windows_appdata() {
    assert!(LaunchOptions::parse([OsString::from("--disable-network")]).is_err());
    let options = LaunchOptions::parse([]).unwrap();
    assert_eq!(
        options.data_dir,
        crate::app_data::local_app_data()
            .unwrap()
            .join("DanmakuVoice")
    );
    assert!(!options.disable_network);
}

#[test]
fn default_data_directory_desktop_probe_child() {
    let Some(report) = std::env::var_os("DV_NATIVE_APPDATA_PROBE_REPORT") else {
        return;
    };
    let options = LaunchOptions::parse([]).unwrap();
    std::fs::write(
        report,
        serde_json::to_vec(&json!({
            "default_data_dir":options.data_dir,
            "network_disabled":options.disable_network
        }))
        .unwrap(),
    )
    .unwrap();
}

// Invoked in two copies of the test binary below. It never opens daily data.
#[test]
fn user_configuration_child_process() {
    let Some(directory) = std::env::var_os("DV_USER_CONFIGURATION_TEST_DIR") else {
        return;
    };
    let report = PathBuf::from(std::env::var_os("DV_USER_CONFIGURATION_TEST_REPORT").unwrap());
    let options = LaunchOptions::parse([
        OsString::from("--data-dir"),
        directory,
        OsString::from("--disable-network"),
    ])
    .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let app = Application::new(options.data_dir.clone(), true).unwrap();
        let reference = options.data_dir.parent().unwrap().join("external-reference.wav");
        let cache_file = options.data_dir.join("cache/dots/inductor/upgrade-marker");
        if std::env::var_os("DV_USER_CONFIGURATION_TEST_WRITE").is_some() {
            save_test_voice(&app).await;
            let mut rules = app.snapshot().unwrap()["rules"].clone();
            rules["user_words"] = json!([{"from":"观众甲","to":"播报别名"}]);
            app.dispatch("rules.save", json!({"rules":rules}))
                .await
                .unwrap();
            app.dispatch(
                "bindings.save",
                json!({"id":"upgrade-user-binding","binding":{
                    "platform":"bilibili","user_id":777,"user_name":null,
                    "legacy_user_name":null,"preset_id":"voice","enabled":true
                }}),
            )
            .await
            .unwrap();
            std::fs::write(&reference, b"RIFF isolated reference fixture").unwrap();
            app.dispatch("assets.import", json!({"path":reference,"name":"upgrade sound"}))
                .await.unwrap();
            app.dispatch("connections.save", json!({"connection":{"id":"sovits-upgrade","name":"SoVITS","settings":{"provider":"gpt_sovits","endpoint":"http://127.0.0.1:9882","timeout_secs":180},"has_credential":false}}))
                .await.unwrap();
            for (connection, role) in [
                ("local", json!({"kind":"dots","role":"reference.wav"})),
                ("sovits-upgrade", json!({"kind":"gpt_sovits","gpt_weights_path":"GPT_weights/fixture.ckpt","sovits_weights_path":"SoVITS_weights/fixture.pth"})),
            ] {
                app.dispatch("references.save", json!({"profile":{
                    "connection_id":connection,"role":role,"audio_path":reference,
                    "reference_text":"fixture","reference_language":"all_zh",
                    "text_language":"all_zh","text_free":false
                }})).await.unwrap();
            }
            std::fs::create_dir_all(cache_file.parent().unwrap()).unwrap();
            std::fs::write(&cache_file, b"isolated cache marker").unwrap();
        }
        let snapshot = app.snapshot().unwrap();
        assert_eq!(
            snapshot["rules"]["user_words"],
            json!([{"from":"观众甲","to":"播报别名"}])
        );
        let bindings = snapshot["bindings"].as_array().unwrap();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0]["id"], "upgrade-user-binding");
        assert_eq!(bindings[0]["binding"]["preset_id"], "voice");
        assert_eq!(snapshot["presets"].as_array().unwrap().len(), 1);
        let asset = &snapshot["assets"].as_array().unwrap()[0];
        let asset_path = app.lock().unwrap().store.asset_path(asset["id"].as_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&asset_path).unwrap(), std::fs::read(&reference).unwrap());
        for connection in ["local", "sovits-upgrade"] {
            let profiles = app.dispatch("references.list", json!({"connection_id":connection})).await.unwrap();
            assert_eq!(profiles["result"].as_array().unwrap().len(), 1);
            assert_eq!(profiles["result"][0]["profile"]["audio_path"], json!(reference));
        }
        assert_eq!(std::fs::read(&cache_file).unwrap(), b"isolated cache marker");
        std::fs::write(
            report,
            serde_json::to_vec(&json!({
                "default_data_dir": LaunchOptions::default_data_dir().unwrap(),
                "isolated_data_dir": options.data_dir,
                "alias_count": snapshot["rules"]["user_words"].as_array().unwrap().len(),
                "binding_count": bindings.len(),
                "preset_count": snapshot["presets"].as_array().unwrap().len(),
                "asset_path": asset_path,
                "external_reference": reference,
                "dots_cache": cache_file
            }))
            .unwrap(),
        )
        .unwrap();
    });
}

#[test]
fn user_configuration_survives_replacing_and_moving_the_executable() {
    let fixture = TempDir::new().unwrap();
    let shared_data = fixture.path().join("AppData/Local/DanmakuVoice");
    let current_executable = std::env::current_exe().unwrap();
    let mut reports = Vec::new();
    for (index, name) in [
        "old-install/danmakuvoice.exe",
        "new-version/danmakuvoice-new.exe",
    ]
    .iter()
    .enumerate()
    {
        let executable = fixture.path().join(name);
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::copy(&current_executable, &executable).unwrap();
        let report = fixture.path().join(format!("report-{index}.json"));
        let alternate_environment = fixture.path().join(format!("launcher-appdata-{index}"));
        let mut command = std::process::Command::new(&executable);
        command
            .current_dir(executable.parent().unwrap())
            .args([
                "--exact",
                "app::tests::user_configuration_child_process",
                "--nocapture",
            ])
            .env("DV_USER_CONFIGURATION_TEST_DIR", &shared_data)
            .env("DV_USER_CONFIGURATION_TEST_REPORT", &report)
            .env("LOCALAPPDATA", alternate_environment);
        if index == 0 {
            command.env("DV_USER_CONFIGURATION_TEST_WRITE", "1");
        } else {
            command.env_remove("DV_USER_CONFIGURATION_TEST_WRITE");
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        reports.push(serde_json::from_slice::<Value>(&std::fs::read(report).unwrap()).unwrap());
        assert!(
            !executable
                .parent()
                .unwrap()
                .join("danmakuvoice.sqlite3")
                .exists()
        );
    }
    assert_eq!(reports[0], reports[1]);
    assert_eq!(
        reports[0]["default_data_dir"],
        json!(LaunchOptions::default_data_dir().unwrap())
    );
    assert_eq!(reports[0]["alias_count"], 1);
    assert_eq!(reports[0]["binding_count"], 1);
    assert_eq!(reports[0]["preset_count"], 1);
    assert!(shared_data.join("danmakuvoice.sqlite3").is_file());
}

fn install_profile_session(app: &Application) {
    let session = BiliSession::from_secret_payload(
        br#"{"user_id":42,"sessdata":"profile-fixture-secret","bili_jct":"csrf"}"#,
    )
    .unwrap();
    let mut state = app.lock().unwrap();
    state.store.save_bili_session(&session).unwrap();
    state.bili_user_id = Some(42);
}

fn profile_fixture() -> BiliAccountProfile {
    BiliAccountProfile {
        user_id: 42,
        name: "测试昵称".into(),
        avatar_url: Some("https://i0.hdslb.com/bfs/face/profile.jpg".into()),
    }
}

#[tokio::test]
async fn display_identity_is_cached_with_session_and_cleared_on_logout() {
    let (directory, app) = isolated(false);
    install_profile_session(&app);
    app.refresh_bili_profile_with(|_| async { Ok(profile_fixture()) })
        .await
        .unwrap();
    let reopened = Application::new(directory.path().to_owned(), false).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!(snapshot["account"]["name"], "测试昵称");
    assert_eq!(
        snapshot["account"]["avatar_url"],
        "https://i0.hdslb.com/bfs/face/profile.jpg"
    );
    assert!(!snapshot.to_string().contains("profile-fixture-secret"));
    reopened
        .refresh_bili_profile_with(|_| async { Err("temporary network failure".into()) })
        .await
        .unwrap_err();
    assert_eq!(reopened.snapshot().unwrap()["account"]["name"], "测试昵称");
    reopened
        .dispatch("bili.logout", json!({"confirmed":true}))
        .await
        .unwrap();
    assert!(reopened.snapshot().unwrap()["account"]["name"].is_null());
    assert!(
        Application::new(directory.path().to_owned(), false)
            .unwrap()
            .snapshot()
            .unwrap()["account"]["user_id"]
            .is_null()
    );
}

#[tokio::test]
async fn late_identity_reply_cannot_restore_a_logged_out_account() {
    let (_directory, app) = isolated(false);
    install_profile_session(&app);
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let cloned = app.clone();
    let task = tokio::spawn(async move {
        cloned
            .refresh_bili_profile_with(|_| async move {
                let _ = started.send(());
                let _ = wait.await;
                Ok(profile_fixture())
            })
            .await
    });
    ready.await.unwrap();
    app.dispatch("bili.logout", json!({"confirmed":true}))
        .await
        .unwrap();
    let _ = release.send(());
    task.await.unwrap().unwrap();
    assert!(app.snapshot().unwrap()["account"]["name"].is_null());
    assert!(
        app.lock()
            .unwrap()
            .store
            .load_bili_session()
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn offline_profile_does_not_fetch_identity_or_register_startup() {
    let (_directory, app) = isolated(true);
    install_profile_session(&app);
    app.refresh_bili_profile_with(|_| async { panic!("offline identity request") })
        .await
        .unwrap();
    assert!(
        app.dispatch("startup.set", json!({"enabled":true}))
            .await
            .unwrap_err()
            .contains("离线测试")
    );
}

#[test]
fn clear_data_requires_confirmation_and_preserves_unrelated_files() {
    with_clean_application_profiles(
        clear_data_requires_confirmation_and_preserves_unrelated_files_in_profile,
    );
}

async fn clear_data_requires_confirmation_and_preserves_unrelated_files_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(false);
    save_test_voice_on_owned_port(&app).await;
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    app.dispatch(
        "onboarding.finish",
        json!({"tts_enabled":false,"connect":false}),
    )
    .await
    .unwrap();
    let source_directory = tempfile::tempdir().unwrap();
    let source = source_directory.path().join("original.wav");
    std::fs::write(&source, b"RIFF test-only fixture").unwrap();
    let (asset_path, orphan_path, backup) = {
        let mut state = app.lock().unwrap();
        let asset = state.store.import_asset(&source, "sound").unwrap();
        let orphan = state.store.asset_path(&asset.id).unwrap();
        state.store.replace_asset(&asset.id, &source).unwrap();
        let asset = state.store.asset_path(&asset.id).unwrap();
        let backup = state.store.backup_before_legacy_import().unwrap();
        (asset, orphan, backup)
    };
    std::fs::create_dir_all(directory.path().join("logs")).unwrap();
    std::fs::create_dir_all(directory.path().join("webview")).unwrap();
    let sentinels = [
        "keep.txt",
        "assets/my-sound.wav",
        "backups/personal.sqlite3",
        "cache/ffmpeg/keep.txt",
        "logs/keep.txt",
        "webview/profile-cache",
    ];
    for name in sentinels {
        std::fs::write(directory.path().join(name), b"unrelated user data").unwrap();
    }
    std::fs::write(
        directory.path().join("logs/previous-1.jsonl"),
        b"test old log",
    )
    .unwrap();
    std::fs::write(directory.path().join("desktop-paths.json"), b"{}").unwrap();
    // Files created by local services and an interrupted FFmpeg extraction.
    let service_logs = [
        format!("logs/dots-stderr-{}.log", Uuid::new_v4()),
        format!("logs/gpt-sovits-stderr-{}.log", Uuid::new_v4()),
    ];
    let ffmpeg_temp = embedded_ffmpeg::path(directory.path())
        .with_file_name(format!(".ffmpeg-{}.tmp", Uuid::new_v4()));
    std::fs::create_dir_all(ffmpeg_temp.parent().unwrap()).unwrap();
    std::fs::write(&ffmpeg_temp, b"partial").unwrap();
    for name in &service_logs {
        std::fs::write(directory.path().join(name), b"service stderr").unwrap();
    }
    let near_miss_log = "logs/dots-stderr-not-a-uuid.log";
    std::fs::write(directory.path().join(near_miss_log), b"unrelated user data").unwrap();
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    app.dispatch(
        "audition",
        json!({"event":LiveEvent::danmaku(123, Some(77), "Tester", "reset fixture")}),
    )
    .await
    .unwrap();
    let cancel = app.lock().unwrap().begin_qr("bilibili").1;
    assert!(app.dispatch("data.clear", json!({})).await.is_err());
    assert!(scheduler.state().borrow().current.is_some());
    assert!(backup.exists());
    assert!(!cancel.is_cancelled());
    let result = app
        .dispatch("data.clear", json!({"confirmed":true}))
        .await
        .unwrap();
    assert!(cancel.is_cancelled());
    assert!(!scheduler.state().borrow().accepting);
    assert!(scheduler.state().borrow().current.is_none());
    assert_eq!(result["onboarding_done"], false);
    assert!(result["setup"]["room_id"].is_null());
    assert!(result["connections"].as_array().unwrap().is_empty());
    assert!(result["presets"].as_array().unwrap().is_empty());
    assert!(result["assets"].as_array().unwrap().is_empty());
    assert!(app.lock().unwrap().scheduler.is_none());
    for path in [
        asset_path,
        orphan_path,
        backup,
        embedded_ffmpeg::path(directory.path()),
        directory.path().join("desktop-paths.json"),
        directory.path().join("logs/previous-1.jsonl"),
        ffmpeg_temp,
    ]
    .into_iter()
    .chain(service_logs.iter().map(|name| directory.path().join(name)))
    {
        assert!(!path.exists(), "managed path remained: {}", path.display());
    }
    for name in sentinels.into_iter().chain([near_miss_log]) {
        assert_eq!(
            std::fs::read(directory.path().join(name)).unwrap(),
            b"unrelated user data"
        );
    }
    assert_eq!(std::fs::read(source).unwrap(), b"RIFF test-only fixture");
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true)
        .unwrap()
        .snapshot()
        .unwrap();
    assert_eq!(reopened["onboarding_done"], false);
    assert!(reopened["connections"].as_array().unwrap().is_empty());
    assert!(reopened["rules"]["default_preset_id"].is_null());
}

#[tokio::test]
async fn clear_data_issues_new_overlay_token_and_revokes_previous_address() {
    let (_directory, app) = isolated(true);
    let (previous, hub) = {
        let state = app.lock().unwrap();
        (
            state.overlay_settings.token.clone(),
            state.overlay_hub.clone(),
        )
    };
    assert!(hub.token_matches(&previous));
    app.dispatch("data.clear", json!({"confirmed":true}))
        .await
        .unwrap();
    let state = app.lock().unwrap();
    let token = state.overlay_settings.token.clone();
    assert_eq!(token.len(), 32);
    assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(token, previous);
    assert!(!hub.token_matches(&previous));
    assert!(hub.token_matches(&token));
    assert_eq!(state.store.load_overlay_settings().unwrap().token, token);
}

#[test]
fn reset_rejects_unsafe_managed_entries_before_wiping_settings() {
    with_clean_application_profiles(
        reset_rejects_unsafe_managed_entries_before_wiping_settings_in_profile,
    );
}

async fn reset_rejects_unsafe_managed_entries_before_wiping_settings_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    // A directory under an application-owned filename must never be recursed.
    let path = directory.path().join("backups").join(format!(
        "before-legacy-import-123-{}.sqlite3",
        Uuid::new_v4()
    ));
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("keep.txt"), b"must survive").unwrap();
    assert!(app.preflight_data_clear().is_err());
    assert!(
        app.dispatch("data.clear", json!({"confirmed":true}))
            .await
            .is_err()
    );
    assert_eq!(
        app.snapshot().unwrap()["connections"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        std::fs::read(path.join("keep.txt")).unwrap(),
        b"must survive"
    );
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("keep.txt");
    std::fs::write(&outside_file, b"outside").unwrap();
    assert!(
        checked_data_entry(
            &outside_file,
            &directory.path().canonicalize().unwrap(),
            false
        )
        .is_err()
    );
}

fn isolated(disable_network: bool) -> (TempDir, Application) {
    let directory = tempfile::tempdir().expect("temporary data directory");
    let app = Application::new(directory.path().to_owned(), disable_network).unwrap();
    (directory, app)
}

#[derive(Default)]
pub(super) struct ApplicationTestProfiles(std::cell::RefCell<Vec<Arc<TempDir>>>);

impl ApplicationTestProfiles {
    pub(super) fn tempdir(&self) -> Arc<TempDir> {
        let directory = Arc::new(tempfile::tempdir().expect("temporary data directory"));
        self.0.borrow_mut().push(Arc::clone(&directory));
        directory
    }

    fn isolated(&self, disable_network: bool) -> (Arc<TempDir>, Application) {
        let directory = self.tempdir();
        let app = Self::open(directory.path().to_owned(), disable_network).unwrap();
        (directory, app)
    }

    fn open(directory: PathBuf, disable_network: bool) -> Result<Application, String> {
        // Omit device/OBS discovery and the process-global diagnostics sink.
        Application::open_profile(directory, disable_network, true, false)
    }
}

pub(super) fn with_clean_application_profiles<T>(
    exercise: impl AsyncFnOnce(&ApplicationTestProfiles) -> T,
) -> T {
    let profiles = ApplicationTestProfiles::default();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("fixture runtime");
    let result = runtime.block_on(exercise(&profiles));
    // Tokio drops queued futures when the runtime shuts down. Those futures
    // can still own a cloned Application and its SQLite handle after the test
    // future returns. Close the fixtures only after releasing those owners.
    drop(runtime);
    for directory in profiles.0.into_inner() {
        Arc::try_unwrap(directory)
            .expect("the synthetic profile still has another owner")
            .close()
            .expect("remove the synthetic profile");
    }
    result
}

#[test]
fn preferred_voice_fixture_releases_queued_app_before_removing_profile() {
    let app_owner = with_clean_application_profiles(async |profiles| {
        let profile = profiles.tempdir();
        let app = Application::new_isolated_preview(profile.path().to_owned()).unwrap();
        let app_owner = Arc::downgrade(&app.0);
        // Selecting the preferred voice queues auto-start on this same
        // current-thread runtime; none of these offline operations yields.
        save_test_voice(&app).await;
        drop(app);
        assert!(
            app_owner.upgrade().is_some(),
            "queued task must still own the app"
        );
        app_owner
    });
    // No device, network service, or SQLite connection is opened after close.
    assert!(app_owner.upgrade().is_none());
}

const GPT_STANDARD_SCHEMA: &str = r#"{"paths":{"/tts":{"post":{}},"/set_gpt_weights":{"get":{}},"/set_sovits_weights":{"get":{}}}}"#;
const GPT_ATOMIC_STATUS: &str =
    r#"{"protocol":1,"atomic_model_selection":true,"resident_model_reuse":true}"#;

// Test-only HTTP listeners: random ports, GET metadata only, no model process.
async fn gpt_status_server(
    atomic: bool,
    gate: Option<tokio::sync::oneshot::Receiver<()>>,
    seen: Option<tokio::sync::oneshot::Sender<()>>,
) -> (String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut gate = gate;
        let mut seen = seen;
        let mut responses = 0;
        while responses < if atomic { 1 } else { 2 } {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 4096];
            let size = socket.read(&mut request).await.unwrap();
            if size == 0 {
                continue; // TCP occupation check.
            }
            let request = String::from_utf8_lossy(&request[..size]);
            assert!(
                request.starts_with("GET "),
                "metadata probe mutated the service"
            );
            if let Some(seen) = seen.take() {
                seen.send(()).unwrap();
            }
            if let Some(gate) = gate.take() {
                gate.await.unwrap();
            }
            let (status, body) = if request.starts_with("GET /kinoko/status ") {
                if atomic {
                    ("200 OK", GPT_ATOMIC_STATUS)
                } else {
                    ("404 Not Found", "{}")
                }
            } else {
                assert!(!atomic, "atomic identity must not require OpenAPI");
                assert!(request.starts_with("GET /openapi.json "));
                ("200 OK", GPT_STANDARD_SCHEMA)
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
            responses += 1;
        }
    });
    (endpoint, task)
}

async fn save_gpt_connection(app: &Application, endpoint: &str) {
    app.dispatch(
        "connections.save",
        json!({"connection": {
            "id":"gpt-status", "name":"GPT test", "settings": {
                "provider":"gpt_sovits", "endpoint":endpoint, "timeout_secs":30
            }, "has_credential":false
        }}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn local_service_stop_checks_queue_and_ownership_while_room_connects() {
    let (_directory, app) = isolated(true);
    app.lock().unwrap().connecting = true;
    for provider in ["dots", "gpt_sovits"] {
        let error = app
            .dispatch("local_services.stop", json!({"provider":provider}))
            .await
            .unwrap_err();
        assert!(error.contains("此服务不是本应用启动"), "{error}");
        assert!(app.lock().unwrap().connecting);
    }

    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    scheduler.start().await.unwrap();
    let preview = danmakuvoice_engine::rules::RulePreview::voice_audition(
        VoicePreset {
            id: "stop-service-test".into(),
            name: "Test".into(),
            connection_id: "dots".into(),
            provider: Provider::Dots,
            voice_id: "test".into(),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        },
        "test",
    )
    .unwrap();
    scheduler
        .submit(preview, scheduler::JobOrigin::Audition)
        .await
        .unwrap();
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    let error = app
        .dispatch("local_services.stop", json!({"provider":"dots"}))
        .await
        .unwrap_err();
    assert!(
        error.contains("请先等待播报队列结束或停止全部播报"),
        "{error}"
    );
    scheduler.stop_all().await.unwrap();
}

#[tokio::test]
async fn gpt_external_start_refresh_and_stop_are_observed_without_ownership() {
    let (_directory, app) = isolated(false);
    for atomic in [false, true] {
        let (endpoint, server) = gpt_status_server(atomic, None, None).await;
        save_gpt_connection(&app, &endpoint).await;
        let before = app.snapshot().unwrap();
        assert_eq!(before["local_services"]["gpt_sovits"]["state"], "unknown");
        let ready = app
            .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
            .await
            .unwrap();
        assert_eq!(ready["local_services"]["gpt_sovits"]["state"], "ready");
        assert_eq!(ready["local_services"]["gpt_sovits"]["endpoint"], endpoint);
        assert_eq!(ready["local_services"]["gpt_sovits"]["owned"], false);
        server.await.unwrap();
        let stopped = app
            .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
            .await
            .unwrap();
        assert_eq!(stopped["local_services"]["gpt_sovits"]["state"], "stopped");
        assert!(
            app.dispatch("local_services.stop", json!({"provider":"gpt_sovits"}))
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn gpt_late_probe_cannot_overwrite_changed_endpoint_or_manual_stop() {
    for change_address in [true, false] {
        let (_directory, app) = isolated(false);
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        let (endpoint, server) = gpt_status_server(true, Some(release_rx), Some(seen_tx)).await;
        save_gpt_connection(&app, &endpoint).await;
        let checking_app = app.clone();
        let check = tokio::spawn(async move {
            checking_app
                .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
                .await
                .unwrap()
        });
        seen_rx.await.unwrap();
        if change_address {
            save_gpt_connection(&app, "http://127.0.0.1:9").await;
        } else {
            // Emulate a lifecycle transition without starting/stopping a process.
            drop(app.lock().unwrap().local_services.gpt_sovits.stop_manual());
        }
        release_tx.send(()).unwrap();
        let result = check.await.unwrap();
        assert_eq!(
            result["local_services"]["gpt_sovits"]["state"],
            if change_address { "unknown" } else { "stopped" }
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn gpt_explicit_start_rechecks_external_service_and_stale_start_never_runs() {
    let (_directory, app) = isolated(false);
    let (endpoint, server) = gpt_status_server(true, None, None).await;
    save_gpt_connection(&app, &endpoint).await;
    app.dispatch("local_services.start", json!({"provider":"gpt_sovits"}))
        .await
        .unwrap();
    server.await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while app.snapshot().unwrap()["local_services"]["gpt_sovits"]["state"] != "ready" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        app.snapshot().unwrap()["local_services"]["gpt_sovits"]["owned"],
        false
    );
    let old_generation = app.lock().unwrap().local_services.gpt_sovits.generation;
    drop(app.lock().unwrap().local_services.gpt_sovits.stop_manual());
    app.ensure_local_service(Kind::GptSovits, &endpoint, false, Some(old_generation))
        .await;
    assert_eq!(
        app.snapshot().unwrap()["local_services"]["gpt_sovits"]["state"],
        "stopped"
    );
}

#[tokio::test]
async fn gpt_probe_timeout_is_unknown_and_never_launches_or_adopts_listener() {
    let (_directory, app) = isolated(false);
    let (_release_tx, release_rx) = tokio::sync::oneshot::channel();
    let (endpoint, server) = gpt_status_server(true, Some(release_rx), None).await;
    save_gpt_connection(&app, &endpoint).await;
    let result = app
        .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
        .await
        .unwrap();
    assert_eq!(result["local_services"]["gpt_sovits"]["state"], "unknown");
    assert!(
        result["local_services"]["gpt_sovits"]["message"]
            .as_str()
            .unwrap()
            .contains("超时")
    );
    assert_eq!(result["local_services"]["gpt_sovits"]["owned"], false);
    server.abort();
}

#[tokio::test]
async fn gpt_older_observation_cannot_replace_newer_ready_result() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (_directory, app) = isolated(false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut requests = 0;
        let mut first = None;
        let mut seen_tx = Some(seen_tx);
        let mut release_rx = Some(release_rx);
        while requests < 2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let size = socket.read(&mut request).await.unwrap();
            if size == 0 {
                continue;
            }
            assert!(request[..size].starts_with(b"GET /kinoko/status "));
            if requests == 0 {
                let release = release_rx.take().unwrap();
                first = Some(tokio::spawn(async move {
                    release.await.unwrap();
                    socket
                        .write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\n\r\n{}",
                        )
                        .await
                        .unwrap();
                }));
                seen_tx.take().unwrap().send(()).unwrap();
            } else {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{GPT_ATOMIC_STATUS}",
                    GPT_ATOMIC_STATUS.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            }
            requests += 1;
        }
        first.unwrap().await.unwrap();
    });
    save_gpt_connection(&app, &endpoint).await;
    let old_app = app.clone();
    let old_check = tokio::spawn(async move {
        old_app
            .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
            .await
            .unwrap()
    });
    seen_rx.await.unwrap();
    let newest = app
        .dispatch("local_services.check", json!({"provider":"gpt_sovits"}))
        .await
        .unwrap();
    assert_eq!(newest["local_services"]["gpt_sovits"]["state"], "ready");
    release_tx.send(()).unwrap();
    let old_result = old_check.await.unwrap();
    assert_eq!(old_result["local_services"]["gpt_sovits"]["state"], "ready");
    server.await.unwrap();
}

#[tokio::test]
async fn automatic_local_observations_preserve_unrelated_diagnostics() {
    let (_directory, app) = isolated(false);
    let (endpoint, server) = gpt_status_server(true, None, None).await;
    save_gpt_connection(&app, &endpoint).await;
    app.dispatch("unknown.operation", json!({}))
        .await
        .unwrap_err();
    let previous = app.snapshot().unwrap()["status"].clone();
    app.dispatch(
        "local_services.check",
        json!({"provider":"gpt_sovits", "connection_id":"missing", "automatic":true}),
    )
    .await
    .unwrap_err();
    assert_eq!(app.snapshot().unwrap()["status"], previous);
    let ready = app
        .dispatch(
            "local_services.check",
            json!({"provider":"gpt_sovits", "automatic":true}),
        )
        .await
        .unwrap();
    assert_eq!(ready["local_services"]["gpt_sovits"]["state"], "ready");
    assert_eq!(ready["status"], previous);
    server.await.unwrap();
}

async fn save_test_voice(app: &Application) {
    save_test_voice_on(app, "http://127.0.0.1:9881").await;
}

async fn save_test_voice_on_owned_port(app: &Application) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    // Hold this exact port until the fixture runtime is dropped. Scheduled
    // health checks and accidental connections never reach a real TTS service.
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });
    save_test_voice_on(app, &endpoint).await;
}

async fn save_test_voice_on(app: &Application, endpoint: &str) {
    app.dispatch("connections.save", json!({"connection":{"id":"local","name":"Local","settings":{"provider":"dots","endpoint":endpoint,"timeout_secs":180},"has_credential":false}})).await.unwrap();
    app.dispatch("presets.save", json!({"preset":{"id":"voice","name":"Voice","connection_id":"local","provider":"dots","voice_id":"reference.wav","speed":1.0,"volume":1.0,"sovits":null}})).await.unwrap();
    app.dispatch("presets.default", json!({"id":"voice"}))
        .await
        .unwrap();
}

#[test]
fn desktop_commands_scan_and_remember_reference_original_path() {
    with_clean_application_profiles(
        desktop_commands_scan_and_remember_reference_original_path_in_profile,
    );
}

async fn desktop_commands_scan_and_remember_reference_original_path_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    let installation = directory.path().join("GPT-SoVITS");
    std::fs::create_dir_all(installation.join("GPT_weights_v4")).unwrap();
    std::fs::create_dir_all(installation.join("SoVITS_weights_v4")).unwrap();
    std::fs::write(installation.join("api_v2.py"), b"").unwrap();
    std::fs::write(installation.join("GPT_weights_v4/Alice-e4.ckpt"), b"").unwrap();
    std::fs::write(installation.join("SoVITS_weights_v4/Alice-e4_s9.pth"), b"").unwrap();
    let scan = app
        .dispatch("models.scan", json!({"path":installation}))
        .await
        .unwrap();
    assert_eq!(scan["result"]["pairs"].as_array().unwrap().len(), 1);

    let source = directory.path().join("reference.wav");
    std::fs::write(&source, b"RIFF local reference fixture").unwrap();
    app.dispatch(
        "references.save",
        json!({"profile":{
            "connection_id":"local", "role":{"kind":"dots","role":"reference.wav"},
            "audio_path":source, "reference_text":"示例原文",
            "reference_language":"", "text_language":"", "text_free":false
        }}),
    )
    .await
    .unwrap();
    let listed = app
        .dispatch("references.list", json!({"connection_id":"local"}))
        .await
        .unwrap();
    assert_eq!(listed["result"][0]["profile"]["reference_text"], "示例原文");
    assert_eq!(
        listed["result"][0]["profile"]["audio_path"],
        source.to_string_lossy().as_ref()
    );
    assert!(source.is_file());
    assert!(!directory.path().join("references").exists());
    std::fs::remove_file(&source).unwrap();
    assert!(
        app.dispatch(
            "references.save",
            json!({"profile":{
                "connection_id":"local", "role":{"kind":"dots","role":"reference.wav"},
                "audio_path":source, "reference_text":"示例原文",
                "reference_language":"", "text_language":"", "text_free":false
            }})
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn sound_only_setup_does_not_require_a_default_tts_preset() {
    let (directory, app) = isolated(true);
    let source = directory.path().join("effect.wav");
    std::fs::write(&source, b"RIFF test-only sound fixture").unwrap();
    {
        let mut state = app.lock().unwrap();
        assert!(state.validate_default_voice().is_err());
        let asset = state.store.import_asset(&source, "effect").unwrap();
        let mut rules = state.store.load_rules().unwrap();
        rules.sounds.push(danmakuvoice_engine::rules::SoundRule {
            trigger: "ding".into(),
            asset_id: asset.id,
        });
        state.store.save_rules(&rules).unwrap();
        assert!(state.validate_default_voice().is_ok());
    }
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let snapshot = app
        .dispatch(
            "onboarding.finish",
            json!({"tts_enabled":true,"connect":false}),
        )
        .await
        .unwrap();
    assert_eq!(snapshot["onboarding_done"], true);
    assert_eq!(snapshot["preferences"]["tts_enabled"], true);
    assert!(snapshot["rules"]["default_preset_id"].is_null());
}

#[tokio::test]
async fn onboarding_preferences_only_change_after_the_corresponding_write() {
    let (dir, app) = isolated(true);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let sql = rusqlite::Connection::open(dir.path().join("danmakuvoice.sqlite3")).unwrap();
    let finish = json!({"tts_enabled":false,"connect":false});
    for (condition, action, payload, speech, done) in [
        ("1", "onboarding.finish", &finish, true, false),
        (
            "json_extract(NEW.json,'$.onboarding_done')=1",
            "onboarding.finish",
            &finish,
            false,
            false,
        ),
        ("1", "onboarding.reset", &Value::Null, false, true),
    ] {
        if action == "onboarding.reset" {
            app.dispatch("onboarding.finish", finish.clone())
                .await
                .unwrap();
        }
        sql.execute_batch(&format!("CREATE TRIGGER reject_setup BEFORE INSERT ON settings WHEN NEW.key='desktop' AND ({condition}) BEGIN SELECT RAISE(ABORT,'injected onboarding write failure'); END;")).unwrap();
        assert!(app.dispatch(action, payload.clone()).await.is_err());
        let view = app.snapshot().unwrap();
        assert_eq!(view["preferences"]["tts_enabled"], speech);
        assert_eq!(view["onboarding_done"], done);
        let stored: String = sql
            .query_row("SELECT json FROM settings WHERE key='desktop'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let prefs: DesktopPreferences = serde_json::from_str(&stored).unwrap();
        assert_eq!((prefs.tts_enabled, prefs.onboarding_done), (speech, done));
        sql.execute_batch("DROP TRIGGER reject_setup").unwrap();
    }
    app.dispatch("onboarding.reset", Value::Null).await.unwrap();
    drop(app);
    let reopened = Application::new(dir.path().to_owned(), true).unwrap();
    assert_eq!(reopened.snapshot().unwrap()["onboarding_done"], false);
}

#[tokio::test]
async fn failed_first_connection_keeps_onboarding_pending_until_finish_succeeds() {
    let (directory, app) = isolated(true);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();

    let error = app
        .dispatch(
            "onboarding.finish",
            json!({"tts_enabled":false,"connect":true}),
        )
        .await
        .unwrap_err();
    assert!(error.contains("离线测试窗口"), "{error}");
    let pending = app.snapshot().unwrap();
    assert_eq!(pending["onboarding_done"], false);
    assert_eq!(pending["preferences"]["tts_enabled"], false);
    assert_eq!(pending["setup"]["room_id"], 123);

    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    assert_eq!(reopened.snapshot().unwrap()["onboarding_done"], false);
    let completed = reopened
        .dispatch(
            "onboarding.finish",
            json!({"tts_enabled":false,"connect":false}),
        )
        .await
        .unwrap();
    assert_eq!(completed["onboarding_done"], true);
    assert_eq!(completed["preferences"]["tts_enabled"], false);
    drop(reopened);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    assert_eq!(reopened.snapshot().unwrap()["onboarding_done"], true);
}

#[test]
fn confirmed_uid_binding_can_supply_voice_without_a_default() {
    with_clean_application_profiles(
        confirmed_uid_binding_can_supply_voice_without_a_default_in_profile,
    );
}

async fn confirmed_uid_binding_can_supply_voice_without_a_default_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("presets.default", json!({"id":null}))
        .await
        .unwrap();
    assert!(app.lock().unwrap().validate_default_voice().is_err());
    app.dispatch("bindings.save", json!({"id":"bound","binding":{"platform":"bilibili","user_id":77,"legacy_user_name":null,"preset_id":"voice","enabled":true}}))
        .await
        .unwrap();
    assert!(app.lock().unwrap().validate_default_voice().is_ok());
}

#[test]
fn invalid_rule_or_duplicate_uid_command_keeps_saved_configuration() {
    with_clean_application_profiles(
        invalid_rule_or_duplicate_uid_command_keeps_saved_configuration_in_profile,
    );
}

async fn invalid_rule_or_duplicate_uid_command_keeps_saved_configuration_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    let before = app.snapshot().unwrap()["rules"].clone();
    let mut invalid = before.clone();
    invalid["templates"]["gift"] = json!("谢谢 {not_a_field}");
    let error = app
        .dispatch("rules.save", json!({"rules": invalid}))
        .await
        .unwrap_err();
    assert!(error.contains("礼物模板无效"), "{error}");
    assert_eq!(app.snapshot().unwrap()["rules"], before);

    let binding = json!({
        "platform":"bilibili", "user_id":77, "user_name":null,
        "legacy_user_name":null, "preset_id":"voice", "enabled":true
    });
    app.dispatch("bindings.save", json!({"id":"first", "binding":binding}))
        .await
        .unwrap();
    let error = app
        .dispatch("bindings.save", json!({"id":"second", "binding":binding}))
        .await
        .unwrap_err();
    assert!(error.contains("UID 已有声音绑定"), "{error}");
    assert_eq!(
        app.snapshot().unwrap()["bindings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    assert_eq!(reopened.snapshot().unwrap()["rules"], before);
    assert_eq!(
        reopened.snapshot().unwrap()["bindings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn manually_named_viewer_binding_is_live_and_legacy_name_stays_pending() {
    with_clean_application_profiles(
        manually_named_viewer_binding_is_live_and_legacy_name_stays_pending_in_profile,
    );
}

async fn manually_named_viewer_binding_is_live_and_legacy_name_stays_pending_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("presets.default", json!({"id":null}))
        .await
        .unwrap();
    app.dispatch(
        "bindings.save",
        json!({"id":"named","binding":{"platform":"bilibili","user_id":null,
            "user_name":"观众","legacy_user_name":null,"preset_id":"voice","enabled":true}}),
    )
    .await
    .unwrap();
    assert!(app.lock().unwrap().validate_default_voice().is_ok());
    let preview = app
        .dispatch(
            "rules.preview",
            json!({"event":LiveEvent::danmaku(123, Some(88), "观众", "你好")}),
        )
        .await
        .unwrap();
    assert_eq!(preview["result"]["voice"]["id"], "voice");
    assert_eq!(
        app.snapshot().unwrap()["bindings"][0]["binding"]["user_name"],
        "观众"
    );
    assert!(
        app.dispatch(
            "bindings.save",
            json!({"id":"duplicate","binding":{"platform":"bilibili","user_id":null,
                "user_name":"观众","legacy_user_name":null,"preset_id":"voice","enabled":true}}),
        )
        .await
        .unwrap_err()
        .contains("已有声音绑定")
    );
    assert!(
        app.dispatch(
            "bindings.save",
            json!({"id":"old","binding":{"platform":"bilibili","user_id":null,
                "legacy_user_name":"旧名","preset_id":"voice","enabled":true}}),
        )
        .await
        .unwrap_err()
        .contains("UID 或名称")
    );
}

#[tokio::test]
async fn successful_local_action_clears_a_previous_error_status() {
    let (_directory, app) = isolated(true);
    assert!(app.dispatch("unknown.action", json!({})).await.is_err());
    assert_eq!(app.snapshot().unwrap()["status"]["error"], true);

    let snapshot = app
        .dispatch("connections.save", json!({"connection":{"id":"local","name":"Local","settings":{"provider":"dots","endpoint":"http://127.0.0.1:9881","timeout_secs":180},"has_credential":false}}))
        .await
        .unwrap();
    assert_eq!(snapshot["result"]["id"], "local");
    assert_eq!(snapshot["status"]["error"], false);
    assert_eq!(snapshot["status"]["message"], "");
}

#[test]
fn launch_options_keep_isolated_paths_and_reject_legacy_capture_flags() {
    let options = LaunchOptions::parse([
        OsString::from("--data-dir"),
        OsString::from("relative-fixture"),
        OsString::from("--disable-network"),
    ])
    .unwrap();
    assert!(options.data_dir.is_absolute());
    assert!(options.disable_network);
    assert!(LaunchOptions::parse([OsString::from("--data-dir")]).is_err());
    assert!(
        LaunchOptions::parse([
            OsString::from("--capture-screen"),
            OsString::from("old.png")
        ])
        .is_err()
    );
}

#[tokio::test]
async fn snapshot_reuses_configuration_but_reads_fresh_runtime_state() {
    let (_directory, app) = isolated(true);
    let initial = app.snapshot().unwrap();
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    {
        let mut state = app.lock().unwrap();
        // Model a persisted change before its dispatch completes. Polling
        // retains one consistent configuration until that boundary.
        let mut settings = state.store.load_live_settings().unwrap();
        settings.room_id = Some(991);
        state.store.save_live_settings(&settings).unwrap();
        state.prefs.onboarding_done = true;
        state.prefs.broadcaster_uid = Some(42);
        state.prefs.tts_enabled = false;
        state.qr.status = "waiting";
        state.qr.message = "正在等待扫码".into();
        state.last_live.received = 1;
        state.last_live.recent_events = vec![LiveEvent::danmaku(991, Some(77), "Tester", "新弹幕")];
        state.status = "测试状态".into();
        state.scheduler = Some(scheduler.clone());
    }
    scheduler.start().await.unwrap();
    let polled = app.snapshot().unwrap();
    assert_eq!(polled["live_settings"], initial["live_settings"]);
    assert_eq!(polled["setup"]["room_id"], initial["setup"]["room_id"]);
    assert_eq!(polled["onboarding_done"], true);
    assert_eq!(polled["setup"]["uid"], 42);
    assert_eq!(polled["preferences"]["tts_enabled"], false);
    assert_eq!(polled["qr"]["status"], "waiting");
    assert_eq!(polled["live"]["received"], 1);
    assert_eq!(polled["live"]["events"].as_array().unwrap().len(), 1);
    assert_eq!(polled["queue"]["accepting"], true);
    assert_eq!(polled["status"]["message"], "测试状态");

    let cancelled = app.dispatch("bili.qr.cancel", json!({})).await.unwrap();
    assert_eq!(cancelled["qr"]["status"], "idle");
    assert_eq!(cancelled["live_settings"], initial["live_settings"]);
    // A runtime-only QR cancellation does not invalidate persisted settings.
    // The settings command is the configuration boundary being simulated.
    let updated = app
        .dispatch("live.save", json!({"room_id":991}))
        .await
        .unwrap();
    assert_eq!(updated["live_settings"]["room_id"], 991);
    assert_eq!(updated["setup"]["room_id"], 991);
    assert_eq!(updated["qr"]["status"], "idle");
    app.stop(true).await.unwrap();
}

#[tokio::test]
async fn failed_dispatch_invalidates_configuration_after_a_partial_write() {
    let (_directory, app) = isolated(true);
    app.snapshot().unwrap();
    {
        let mut state = app.lock().unwrap();
        let mut settings = state.store.load_live_settings().unwrap();
        settings.room_id = Some(992);
        state.store.save_live_settings(&settings).unwrap();
    }
    let error = app.dispatch("unknown.action", json!({})).await.unwrap_err();
    let refreshed = app.snapshot().unwrap();
    assert_eq!(refreshed["live_settings"]["room_id"], 992);
    assert_eq!(refreshed["setup"]["room_id"], 992);
    assert_eq!(refreshed["status"]["error"], true);
    assert_eq!(refreshed["status"]["message"], error);
}

#[tokio::test]
async fn offline_gate_blocks_every_provider_entry_without_mutating_setup() {
    let (_directory, app) = isolated(true);
    let before = app.snapshot().unwrap();
    for action in [
        "bili.qr.begin",
        "bili.qr.poll",
        "doubao.qr.begin",
        "doubao.qr.poll",
        "live.connect",
        "live.audience.refresh",
        "live.audience.more",
        "connections.probe",
        "audition",
    ] {
        let result = app.dispatch(action, json!({"uid":"42","id":"local"})).await;
        assert!(result.unwrap_err().contains("离线测试窗口"), "{action}");
    }
    let after = app.snapshot().unwrap();
    assert_eq!(before["setup"], after["setup"]);
    assert_eq!(after["qr"]["status"], "idle");
    assert!(!app.data_dir().unwrap().join("desktop-paths.json").exists());
    assert!(
        app.dispatch("onboarding.anonymous", json!({"uid":"0"}))
            .await
            .unwrap_err()
            .contains("匿名模式已关闭")
    );
}

#[test]
fn settings_crud_and_onboarding_persist_across_reopen() {
    with_clean_application_profiles(settings_crud_and_onboarding_persist_across_reopen_in_profile);
}

async fn settings_crud_and_onboarding_persist_across_reopen_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("live.save",json!({"room_id":123,"authenticated":true,"gift_merge":{"enabled":true,"initial_seconds":1.2,"increment_seconds":0.3,"maximum_seconds":4.0}})).await.unwrap();
    app.dispatch("bindings.save",json!({"id":"binding","binding":{"platform":"bilibili","user_id":77,"legacy_user_name":null,"preset_id":"voice","enabled":true}})).await.unwrap();
    app.dispatch(
        "preferences.save",
        json!({"preferences":{"appearance":"light","scale":1.2,"broadcaster_uid":42}}),
    )
    .await
    .unwrap();
    app.dispatch(
        "onboarding.finish",
        json!({"tts_enabled":false,"connect":false}),
    )
    .await
    .unwrap();
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    let value = reopened.snapshot().unwrap();
    assert_eq!(value["setup"]["uid"], 42);
    assert_eq!(value["setup"]["room_id"], 123);
    assert_eq!(value["setup"]["mode"], "account");
    assert_eq!(value["preferences"]["appearance"], "light");
    assert_eq!(value["rules"]["default_preset_id"], "voice");
    assert_eq!(value["live_settings"]["gift_merge"]["enabled"], true);
    assert_eq!(value["onboarding_done"], true);
    reopened
        .dispatch("bindings.delete", json!({"id":"binding","confirmed":true}))
        .await
        .unwrap();
    reopened
        .dispatch("presets.default", json!({"id":null}))
        .await
        .unwrap();
    reopened
        .dispatch("presets.delete", json!({"id":"voice","confirmed":true}))
        .await
        .unwrap();
    let result = reopened
        .dispatch("connections.delete", json!({"id":"local","confirmed":true}))
        .await
        .unwrap();
    assert!(result["presets"].as_array().unwrap().is_empty());
    assert!(result["connections"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn stale_saved_ffmpeg_path_does_not_override_embedded_audio() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("desktop-paths.json"),
        br#"{"ffmpeg_path":"C:\\old\\missing\\ffmpeg.exe"}"#,
    )
    .unwrap();
    let app = Application::new(directory.path().to_path_buf(), true).unwrap();
    let binary = embedded_ffmpeg::ensure(directory.path()).unwrap();
    assert!(binary.is_file());
    assert!(app.snapshot().unwrap().get("ffmpeg_path").is_none());
    app.dispatch(
        "preferences.save",
        json!({"preferences":{"master_volume":0.4}}),
    )
    .await
    .unwrap();
    let saved: Value = serde_json::from_slice(
        &std::fs::read(directory.path().join("desktop-paths.json")).unwrap(),
    )
    .unwrap();
    assert!(saved.get("ffmpeg_path").is_none());
    let volume = app.snapshot().unwrap()["preferences"]["master_volume"]
        .as_f64()
        .unwrap();
    assert!((volume - 0.4).abs() < 0.000001);
}

#[tokio::test]
async fn reconnecting_unchanged_missing_output_reports_failure_and_can_be_retried() {
    let (_directory, app) = isolated(true);
    let missing = format!("missing-output-{}", Uuid::new_v4());
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    {
        let mut state = app.lock().unwrap();
        state.prefs.output = audio::OutputSelection::Named(missing.clone());
        state.scheduler = Some(scheduler.clone());
    }
    scheduler.start().await.unwrap();

    // A normal save of identical values does not stop or reopen playback.
    app.dispatch("preferences.save", json!({"preferences":{}}))
        .await
        .unwrap();
    assert!(scheduler.state().borrow().accepting);
    assert!(app.lock().unwrap().scheduler.is_some());

    // The explicit reconnect still requires acknowledgement of queue stoppage.
    assert!(
        app.dispatch(
            "preferences.save",
            json!({"preferences":{},"reopen_output":true}),
        )
        .await
        .unwrap_err()
        .contains("确认")
    );
    assert!(scheduler.state().borrow().accepting);

    let retry = json!({"preferences":{},"reopen_output":true,"confirmed":true});
    let error = app
        .dispatch("preferences.save", retry.clone())
        .await
        .unwrap_err();
    assert!(error.contains("重新连接输出设备失败："), "{error}");
    assert!(!scheduler.state().borrow().accepting);
    assert!(app.lock().unwrap().scheduler.is_none());
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot["status"]["error"], true);
    assert_eq!(snapshot["status"]["message"], error);
    assert_eq!(snapshot["preferences"]["output"]["named"], missing);

    // A failed open leaves the action available for a later device recovery.
    let again = app.dispatch("preferences.save", retry).await.unwrap_err();
    assert!(again.contains("重新连接输出设备失败："), "{again}");
    if crate::isolated_unit_host() {
        let expected = display(audio::AudioError::DeviceNotFound(missing));
        assert!(error.contains(&expected), "{error}");
        assert!(again.contains(&expected), "{again}");
    }
}

#[tokio::test]
async fn exports_and_snapshots_never_contain_protected_credentials() {
    let (directory, app) = isolated(true);
    let secret = "test-only-secret-must-not-leak";
    let connection = ServiceConnection {
        id: "fish".into(),
        name: "Fish Audio".into(),
        settings: ConnectionSettings::FishAudio { timeout_secs: 30 },
        has_credential: false,
    };
    app.lock()
        .unwrap()
        .store
        .save_connection_with_credential(&connection, Some(secret.as_bytes()))
        .unwrap();
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot["connections"][0]["has_credential"], true);
    // A saved login is not reported as rejected until Doubao rejects it.
    assert_eq!(snapshot["doubao_login_expired"], false);
    assert!(!snapshot.to_string().contains(secret));
    let export = directory.path().join("configuration.json");
    app.dispatch("configuration.export", json!({"path":export}))
        .await
        .unwrap();
    let content = std::fs::read_to_string(&export).unwrap();
    assert!(!content.contains(secret));
    assert!(!content.contains("protected_credential"));
    assert!(
        app.dispatch("configuration.export", json!({"path":export}))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn configuration_restore_requires_confirmation_and_restores_exported_rules() {
    let (directory, app) = isolated(true);
    let export = directory.path().join("restore.json");
    app.dispatch("configuration.export", json!({"path":export}))
        .await
        .unwrap();
    // Desktop preferences are outside the credential-free configuration format.
    // A legacy or foreign file cannot restore a hidden output device or UI scale.
    let mut backup: Value = serde_json::from_slice(&std::fs::read(&export).unwrap()).unwrap();
    backup["preferences"] = json!({"output":{"named":"Unavailable legacy device"},"scale":1.5});
    std::fs::write(&export, serde_json::to_vec(&backup).unwrap()).unwrap();
    {
        let mut state = app.lock().unwrap();
        state.live_history.begin_room(999);
        state.last_live.room_id = Some(999);
        state.last_live.recent_events =
            vec![LiveEvent::danmaku(999, Some(77), "Old viewer", "Old room")];
    }
    let old_history_session = app.snapshot().unwrap()["live_history"]["session_id"].clone();
    let mut rules = app.snapshot().unwrap()["rules"].clone();
    rules["events"]["gift_threshold_yuan"] = json!(17);
    rules["emote_words"] = json!([{"from":"[doge]","to":"狗头"}]);
    app.dispatch("rules.save", json!({"rules":rules}))
        .await
        .unwrap();
    assert!(
        app.dispatch("configuration.import", json!({"path":export}))
            .await
            .is_err()
    );
    assert_eq!(
        app.snapshot().unwrap()["rules"]["events"]["gift_threshold_yuan"],
        17.0
    );
    let restored = app
        .dispatch(
            "configuration.import",
            json!({"path":export,"confirmed":true}),
        )
        .await
        .unwrap();
    assert_eq!(restored["rules"]["events"]["gift_threshold_yuan"], 5.0);
    assert_eq!(restored["rules"]["emote_words"], json!([]));
    assert_eq!(restored["preferences"]["scale"], 1.0);
    assert_eq!(
        app.lock().unwrap().prefs.output,
        audio::OutputSelection::Default
    );
    assert_eq!(restored["live"]["events"], json!([]));
    assert_ne!(restored["live_history"]["session_id"], old_history_session);
    assert!(
        app.dispatch("live.history", json!({"session_id":old_history_session}))
            .await
            .is_err()
    );
    assert!(Path::new(restored["result"]["backup_path"].as_str().unwrap()).is_file());
    let missing = app
        .dispatch("assets.audition", json!({"id":"missing"}))
        .await
        .unwrap_err();
    assert!(missing.contains("音效素材不存在"), "{missing}");
}

#[tokio::test]
async fn saving_gift_grouping_preserves_carried_chat_until_a_successful_room_change() {
    // This constructor neither probes devices nor starts OBS or a live connection.
    let profile = crate::OfflinePreview::open().unwrap();
    let app = &profile.app;
    app.dispatch("live.save", json!({"room_id":111}))
        .await
        .unwrap();
    let carried = vec![LiveEvent::danmaku(
        111,
        None,
        "fixture",
        "carried between speech sessions",
    )];
    let settings =
        json!({"enabled":true,"initial_seconds":1.5,"increment_seconds":0.5,"maximum_seconds":5.0});
    let mut actual = Vec::new();
    for (payload, success) in [
        (json!({"gift_merge":settings}), true),
        (
            json!({"gift_merge":{"enabled":true,"initial_seconds":2.0,"increment_seconds":0.0,"maximum_seconds":1.0}}),
            false,
        ),
        (json!({"room_id":0}), false),
        (json!({"room_id":111}), true),
        (json!({"room_id":222}), true),
    ] {
        // Materialize the narrow state produced by a speech-mode restart.
        app.lock().unwrap().carried_events = carried.clone();
        assert_eq!(
            app.snapshot().unwrap()["live"]["events"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(app.dispatch("live.save", payload).await.is_ok(), success);
        let snap = app.snapshot().unwrap();
        actual.push((
            snap["live_settings"]["room_id"].as_u64().unwrap(),
            snap["live"]["events"].as_array().unwrap().len(),
        ));
    }
    assert_eq!(actual, [(111, 1), (111, 1), (111, 1), (111, 1), (222, 0)]);
    assert!(app.lock().unwrap().carried_events.is_empty());
}

#[tokio::test]
async fn gift_merge_can_change_during_connection_without_retargeting_room() {
    let (_directory, app) = isolated(true);
    app.lock().unwrap().connecting = true;
    let merge =
        json!({"enabled":true,"initial_seconds":1.5,"increment_seconds":0.5,"maximum_seconds":5.0});
    let saved = app
        .dispatch("live.save", json!({"gift_merge":merge}))
        .await
        .unwrap();
    assert_eq!(saved["live_settings"]["gift_merge"], merge);
    assert!(
        app.dispatch("live.save", json!({"room_id":42}))
            .await
            .is_err()
    );
    app.lock().unwrap().connecting = false;
}

#[tokio::test]
async fn fish_setup_uses_verified_login_and_remembers_nonsecret_options() {
    let (_directory, app) = isolated(true);
    assert!(
        app.dispatch("fish.connect", json!({"credential":"test-only-key"}))
            .await
            .unwrap_err()
            .contains("离线")
    );
    assert!(
        app.snapshot().unwrap()["connections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(app
        .dispatch(
            "connections.save",
            json!({"connection":{"id":"fish","name":"Fish Audio","settings":{"provider":"fish_audio","timeout_secs":30},"has_credential":false},"credential":"test-only-key"}),
        )
        .await
        .unwrap_err()
        .contains("登录入口"));
    assert!(
        app.snapshot().unwrap()["connections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    app.dispatch(
        "connections.save",
        json!({"connection":{"id":"fish","name":"Fish Audio","settings":{"provider":"fish_audio","timeout_secs":30},"has_credential":false}}),
    )
    .await
    .unwrap();
    let initial = app
        .dispatch("fish.settings.get", json!({"connection_id":"fish"}))
        .await
        .unwrap();
    assert_eq!(initial["result"]["model"], "s2.1-pro-free");
    let mut settings = initial["result"].clone();
    settings["streaming"] = json!(false);
    settings["latency"] = json!("balanced");
    settings["model"] = json!("s2-pro");
    settings["temperature"] = json!(0.25);
    settings["top_p"] = json!(0.5);
    settings["volume_db"] = json!(-4.0);
    let saved = app
        .dispatch(
            "fish.settings.save",
            json!({"connection_id":"fish","settings":settings.clone()}),
        )
        .await
        .unwrap();
    assert_eq!(saved["fish_audio_settings"]["fish"], settings);
    let loaded = app
        .dispatch("fish.settings.get", json!({"connection_id":"fish"}))
        .await
        .unwrap();
    assert_eq!(loaded["result"], settings);
    assert_eq!(saved["fish_audio_settings"]["fish"]["streaming"], false);
    assert_eq!(saved["fish_audio_settings"]["fish"]["latency"], "balanced");
    let voice = app
        .dispatch(
            "fish.voice.save",
            json!({"connection_id":"fish","id_or_url":fish::DEFAULT_VOICE_ID,"name":"喜欢的声音"}),
        )
        .await
        .unwrap();
    assert_eq!(voice["result"]["name"], "喜欢的声音");
    assert_eq!(voice["presets"].as_array().unwrap().len(), 1);
    let restored = app
        .dispatch(
            "fish.voices.restore_builtin",
            json!({"connection_id":"fish"}),
        )
        .await
        .unwrap();
    assert_eq!(restored["result"].as_array().unwrap().len(), 4);
    assert_eq!(restored["presets"].as_array().unwrap().len(), 5);
    assert_eq!(
        restored["presets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|preset| preset["voice_id"] == fish::DEFAULT_VOICE_ID)
            .unwrap()["name"],
        "喜欢的声音"
    );
}

#[tokio::test]
async fn fish_voice_audition_uses_selected_preset_without_changing_default() {
    let (_directory, app) = isolated(false);
    let connection = ServiceConnection {
        id: "fish".into(),
        name: "Fish Audio".into(),
        settings: ConnectionSettings::FishAudio { timeout_secs: 30 },
        has_credential: false,
    };
    app.lock()
        .unwrap()
        .store
        .save_connection_with_credential(&connection, Some(b"sk-test-only-placeholder"))
        .unwrap();
    let preset = app
        .dispatch(
            "fish.voice.save",
            json!({"connection_id":"fish","id_or_url":fish::DEFAULT_VOICE_ID,"name":"试听音色"}),
        )
        .await
        .unwrap()["result"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = app.snapshot().unwrap()["rules"]["default_preset_id"].clone();
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    app.dispatch("audition", json!({"preset_id":preset,"text":"你好"}))
        .await
        .unwrap();
    assert!(scheduler.state().borrow().current.is_some());
    assert_eq!(
        app.snapshot().unwrap()["rules"]["default_preset_id"],
        before
    );
    app.stop(true).await.unwrap();
}

// This executor exists only in tests. Production always uses PlaybackExecutor.
struct WaitingExecutor;
#[async_trait::async_trait]
impl JobExecutor for WaitingExecutor {
    async fn execute(
        &self,
        _job: SpeechJob,
        _cancel: CancellationToken,
    ) -> Result<danmakuvoice_engine::scheduler::JobOutcome, String> {
        std::future::pending().await
    }
}

#[test]
fn stop_live_preserves_audition_and_explicit_audition_restarts_after_stop_all() {
    with_clean_application_profiles(
        stop_live_preserves_audition_and_explicit_audition_restarts_after_stop_all_in_profile,
    );
}

async fn stop_live_preserves_audition_and_explicit_audition_restarts_after_stop_all_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(false);
    save_test_voice_on_owned_port(&app).await;
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    let event = LiveEvent::danmaku(123, Some(77), "Tester", "试听");
    app.dispatch("audition", json!({"event":event}))
        .await
        .unwrap();
    let first = scheduler.state().borrow().current.as_ref().unwrap().id;
    app.dispatch("live.disconnect", json!({})).await.unwrap();
    assert_eq!(
        scheduler.state().borrow().current.as_ref().unwrap().id,
        first
    );
    app.dispatch("queue.stop", json!({})).await.unwrap();
    assert!(!scheduler.state().borrow().accepting);
    assert!(
        scheduler
            .state()
            .borrow()
            .history
            .iter()
            .any(|h| h.id == first && h.state == JobState::Stopped)
    );
    app.dispatch("audition", json!({"event":event}))
        .await
        .unwrap();
    assert!(scheduler.state().borrow().accepting);
    assert!(scheduler.state().borrow().current.as_ref().unwrap().id > first);
    app.stop(true).await.unwrap();
}

#[tokio::test]
async fn explicit_stop_cancels_pending_default_device_reconnect() {
    let (_directory, app) = isolated(true);
    app.lock().unwrap().resume_live_after_default_device_change = true;
    app.dispatch("live.disconnect", json!({})).await.unwrap();
    let state = app.lock().unwrap();
    assert!(!state.resume_live_after_default_device_change);
    assert_eq!(state.explicit_stop_epoch, 1);
}

#[tokio::test]
async fn settings_reconnect_yields_to_a_newer_explicit_stop_before_opening_the_queue() {
    let (_directory, app) = isolated(false);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let gate = app.lock().unwrap().activity_gate.clone();
    let held = gate.lock().await;
    let previous_epoch = app.lock().unwrap().explicit_stop_epoch;
    let restarting = app.clone();
    let reconnect = tokio::spawn(async move {
        restarting
            .connect_with_intent(None, None, Some(previous_epoch))
            .await
    });
    tokio::task::yield_now().await;
    let stopping = app.clone();
    let stop = tokio::spawn(async move { stopping.dispatch("queue.stop", json!({})).await });
    while !app.lock().unwrap().stopping {
        tokio::task::yield_now().await;
    }
    drop(held);
    tokio::time::timeout(Duration::from_secs(2), async {
        reconnect.await.unwrap().unwrap();
        stop.await.unwrap().unwrap();
    })
    .await
    .unwrap();
    let state = app.lock().unwrap();
    assert_eq!(state.explicit_stop_epoch, previous_epoch + 1);
    assert!(!state.connecting);
    assert!(state.live.is_none());
    assert!(state.scheduler.is_none());
}

#[tokio::test]
async fn stop_all_stays_closed_after_an_inflight_starter_reopens_queue() {
    let (_directory, app) = isolated(false);
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    let gate = app.lock().unwrap().activity_gate.clone();
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    scheduler.start().await.unwrap();
    let held = gate.lock().await;
    let stopping = app.clone();
    let stop = tokio::spawn(async move { stopping.stop(true).await });
    while !app.lock().unwrap().stopping {
        tokio::task::yield_now().await;
    }
    while scheduler.state().borrow().accepting {
        tokio::task::yield_now().await;
    }
    // Reproduce a starter that was in flight before the stop request.
    scheduler.start().await.unwrap();
    assert!(scheduler.state().borrow().accepting);
    drop(held);
    tokio::time::timeout(Duration::from_secs(2), stop)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!scheduler.state().borrow().accepting);
    assert!(!app.lock().unwrap().stopping);
}

#[tokio::test]
async fn explicit_disconnect_cancels_onboarding_finish_waiting_to_connect() {
    let dir = tempfile::tempdir().unwrap();
    let app = Application::open_profile(dir.path().into(), false, true, false).unwrap();
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let gate = app.lock().unwrap().activity_gate.clone();
    let held = gate.lock().await;
    let finish = app.dispatch("onboarding.finish", json!({"tts_enabled":false}));
    let stop = app.dispatch("live.disconnect", Value::Null);
    tokio::pin!(finish, stop);
    tokio::select! { biased; r = &mut finish => panic!("finish bypassed the gate: {r:?}"), _ = std::future::ready(()) => {} }
    tokio::select! { biased; r = &mut stop => panic!("stop bypassed the gate: {r:?}"), _ = std::future::ready(()) => {} }
    drop(held);
    let (finish, stop) = tokio::join!(finish, stop);
    stop.unwrap();
    let error = finish.unwrap_err();
    assert!(error.contains("已取消"), "{error}");
    assert_eq!(app.snapshot().unwrap()["onboarding_done"], false);
}

#[tokio::test]
async fn onboarding_finish_cannot_claim_a_successor_session_in_the_same_room() {
    let dir = tempfile::tempdir().unwrap();
    let app = Application::open_profile(dir.path().into(), false, true, false).unwrap();
    install_profile_session(&app);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let gate = app.lock().unwrap().activity_gate.clone();
    let held = gate.lock().await;
    let finish = app.dispatch("onboarding.finish", json!({"tts_enabled":false}));
    tokio::pin!(finish);
    tokio::select! { biased; r = &mut finish => panic!("finish bypassed the gate: {r:?}"), _ = std::future::ready(()) => {} }
    let successor = Arc::new(LiveController::new_receive_only(dir.path()).unwrap());
    let _feed = successor.start_offline(123).await.unwrap();
    {
        let mut state = app.lock().unwrap();
        state.live_generation = state.live_generation.wrapping_add(1);
        state.live = Some(successor.clone());
        state.live_receive_only = true;
    }
    drop(held);
    assert!(
        finish.await.is_err(),
        "old setup claimed a successor session"
    );
    assert_eq!(app.snapshot().unwrap()["onboarding_done"], false);
    assert!(successor.snapshot().running);
    app.stop(true).await.unwrap();
}

#[tokio::test]
async fn finishing_setup_updates_only_the_current_running_room() {
    let dir = tempfile::tempdir().unwrap();
    let app = Application::open_profile(dir.path().into(), false, true, false).unwrap();
    save_test_voice_on_owned_port(&app).await;
    install_profile_session(&app);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let live = Arc::new(LiveController::new_receive_only(dir.path()).unwrap());
    let events = live.start_offline(123).await.unwrap();
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    {
        let mut state = app.lock().unwrap();
        state.live = Some(live.clone());
        state.live_receive_only = true;
        state.prefs.tts_enabled = false;
        state.save_preferences().unwrap();
        state.scheduler = Some(scheduler);
    }
    let mut updates = live.subscribe();
    for (index, enabled) in [true, false].into_iter().enumerate() {
        let view = app
            .dispatch("onboarding.finish", json!({"tts_enabled":enabled}))
            .await
            .unwrap();
        assert_eq!(view["onboarding_done"], true);
        let line = format!("合成消息{index}");
        events
            .send(LiveEvent::danmaku(123, None, "合成", &line))
            .await
            .unwrap();
        tokio::time::timeout(
            Duration::from_secs(3),
            updates.wait_for(|s| s.recent_results.len() > index),
        )
        .await
        .unwrap()
        .unwrap();
        let latest = live.snapshot().recent_results.pop().unwrap();
        use danmakuvoice_engine::live::LiveEventOutcome;
        if enabled {
            assert!(
                matches!(latest.outcome, LiveEventOutcome::Enqueued { .. }),
                "{latest:?}"
            );
        } else {
            assert_eq!(latest.outcome, LiveEventOutcome::DisplayOnly);
        }
        let state = app.lock().unwrap();
        assert!(Arc::ptr_eq(state.live.as_ref().unwrap(), &live));
        assert!(state.audio.is_none());
    }
    // A user stop wins even when setup already captured this running worker.
    app.lock()
        .unwrap()
        .update_onboarding_preferences(|p| p.onboarding_done = false)
        .unwrap();
    let gate = app.lock().unwrap().activity_gate.clone();
    let held = gate.lock().await;
    let finish = app.dispatch("onboarding.finish", json!({"tts_enabled":true}));
    tokio::pin!(finish);
    tokio::select! { biased; _ = &mut finish => panic!("finish bypassed the gate"), _ = std::future::ready(()) => {} }
    let stop = app.dispatch("live.disconnect", Value::Null);
    tokio::pin!(stop);
    tokio::select! { biased; _ = &mut stop => panic!("stop bypassed the gate"), _ = std::future::ready(()) => {} }
    drop(held);
    let (result, stopped) = tokio::join!(finish, stop);
    assert!(result.unwrap_err().contains("已取消"));
    stopped.unwrap();
    let view = app.snapshot().unwrap();
    assert_eq!(view["onboarding_done"], false);
    assert_eq!(view["preferences"]["tts_enabled"], false);
    app.stop(true).await.unwrap();
}

#[tokio::test]
async fn switching_from_just_chat_to_speech_reuses_the_exact_running_controller() {
    let (dir, app) = isolated(true);
    save_test_voice(&app).await;
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    let history = app.lock().unwrap().live_history.clone();
    let live = Arc::new(
        LiveController::new_receive_only(dir.path())
            .unwrap()
            .with_history(history.clone()),
    );
    let events = live.start_offline(123).await.unwrap();
    let session = history.stats().session_id;
    {
        let mut state = app.lock().unwrap();
        state.prefs.tts_enabled = false;
        state.save_preferences().unwrap();
        state.live_receive_only = true;
        state.live = Some(live.clone());
        state.scheduler = Some(scheduler.clone());
    }
    let sql = rusqlite::Connection::open(dir.path().join("danmakuvoice.sqlite3")).unwrap();
    sql.execute_batch("CREATE TRIGGER reject_toggle BEFORE INSERT ON settings WHEN NEW.key='desktop' BEGIN SELECT RAISE(ABORT,'injected preference failure'); END;").unwrap();
    assert!(
        app.dispatch(
            "preferences.save",
            json!({"preferences":{"tts_enabled":true}})
        )
        .await
        .is_err()
    );
    assert!(!app.lock().unwrap().prefs.tts_enabled);
    let mut updates = live.subscribe();
    events
        .send(LiveEvent::danmaku(123, None, "合成", "失败后继续只看"))
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(3),
        updates.wait_for(|s| !s.recent_results.is_empty()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        live.snapshot().recent_results[0].outcome,
        danmakuvoice_engine::live::LiveEventOutcome::DisplayOnly
    );
    sql.execute_batch("DROP TRIGGER reject_toggle").unwrap();
    for enabled in [true, false, true] {
        let view = app
            .dispatch(
                "preferences.save",
                json!({"preferences":{"tts_enabled":enabled}}),
            )
            .await
            .unwrap();
        assert_eq!(view["preferences"]["tts_enabled"], enabled);
        assert_eq!(view["live"]["running"], true);
        assert_eq!(history.stats().session_id, session);
        assert!(Arc::ptr_eq(
            app.lock().unwrap().live.as_ref().unwrap(),
            &live
        ));
        assert!(!events.is_closed());
        assert!(app.lock().unwrap().audio.is_none());
    }
    app.stop(true).await.unwrap();
    assert!(events.is_closed());
}

#[tokio::test]
async fn invalid_preferences_do_not_stop_the_running_queue() {
    let (_directory, app) = isolated(false);
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    scheduler.start().await.unwrap();
    let result = app
        .dispatch(
            "preferences.save",
            json!({"preferences":{"scale":9,"tts_enabled":false},"confirmed":true}),
        )
        .await;
    assert!(result.is_err());
    assert!(scheduler.state().borrow().accepting);
    assert!(
        app.snapshot().unwrap()["setup"]["tts_enabled"]
            .as_bool()
            .unwrap()
    );
    app.stop(true).await.unwrap();
}

#[test]
fn stop_all_escalates_an_inflight_disconnect_and_silences_audition() {
    with_clean_application_profiles(
        stop_all_escalates_an_inflight_disconnect_and_silences_audition_in_profile,
    );
}

async fn stop_all_escalates_an_inflight_disconnect_and_silences_audition_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(false);
    save_test_voice_on_owned_port(&app).await;
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    let event = LiveEvent::danmaku(123, Some(77), "Tester", "试听");
    app.dispatch("audition", json!({"event":event}))
        .await
        .unwrap();
    let gate = app.lock().unwrap().activity_gate.clone();
    let held = gate.lock().await;
    let first = app.clone();
    let disconnect = tokio::spawn(async move { first.stop(false).await });
    while !app.lock().unwrap().stopping {
        tokio::task::yield_now().await;
    }
    let second = app.clone();
    let stop_all = tokio::spawn(async move { second.stop(true).await });
    while scheduler.state().borrow().accepting {
        tokio::task::yield_now().await;
    }
    assert!(scheduler.state().borrow().current.is_none());
    drop(held);
    tokio::time::timeout(Duration::from_secs(2), async {
        disconnect.await.unwrap().unwrap();
        stop_all.await.unwrap().unwrap();
    })
    .await
    .unwrap();
    assert!(!scheduler.state().borrow().accepting);
    assert!(!app.lock().unwrap().stopping);
}

#[test]
fn qr_cancel_invalidates_pending_results_and_clears_display() {
    let (_directory, app) = isolated(true);
    let mut state = app.lock().unwrap();
    let (generation, cancel) = state.begin_qr("bilibili");
    state.qr.image_data_url = Some("data:image/png;base64,fixture".into());
    state.cancel_qr();
    assert!(cancel.is_cancelled());
    assert_ne!(state.qr_generation, generation);
    assert!(state.qr.image_data_url.is_none());
    assert!(state.qr.provider.is_none());
}

#[tokio::test]
async fn cancel_after_bili_confirmation_preserves_account_but_not_late_room() {
    use tokio::{sync::oneshot, time::timeout};

    const UID: u64 = 42;
    const OLD_ROOM: u64 = 123;
    const RESOLVED_ROOM: u64 = 900;
    const TEST_BUDGET: Duration = Duration::from_secs(3);

    let (_directory, app) = isolated(true);
    app.dispatch("live.save", json!({"room_id": OLD_ROOM}))
        .await
        .unwrap();
    let (generation, cancel) = {
        let mut state = app.lock().unwrap();
        let ticket = state.begin_qr("bilibili");
        state.qr.image_data_url = Some("fixture-image-not-a-real-qr-code".into());
        ticket
    };
    // Invented material for this temporary database only. The lookup is
    // injected and network is disabled, including the account-profile task.
    let session = BiliSession::from_secret_payload(
        br#"{"user_id":42,"sessdata":"cancel-lookup-test-only","bili_jct":"fixture"}"#,
    )
    .unwrap();
    let (lookup_started, entered) = oneshot::channel();
    let (reply, resolve) = oneshot::channel();
    let worker = {
        let app = app.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let request = QrRequest::new(&app, generation);
            app.apply_bili_poll(
                request,
                &cancel,
                Ok(QrPoll::Complete(session)),
                |session| async move {
                    assert_eq!(session.user_id(), UID);
                    lookup_started.send(()).unwrap();
                    Ok(resolve.await.expect("room reply fixture dropped"))
                },
            )
            .await
        })
    };

    timeout(TEST_BUDGET, entered)
        .await
        .expect("the fixture never reached the room lookup")
        .unwrap();

    // Account commit precedes lookup. An old configured room can still
    // participate in the aggregate snapshot, but is not this login's result.
    let paused = app.snapshot().unwrap();
    assert_eq!(paused["account"]["user_id"], UID);
    assert_eq!(paused["setup"]["room_id"], OLD_ROOM);
    assert_ne!(paused["qr"]["status"], "complete");
    assert!(paused["qr"]["image_data_url"].is_null());
    {
        let state = app.lock().unwrap();
        assert_eq!(state.qr_generation, generation);
        assert!(state.qr_busy);
        assert_eq!(
            state
                .store
                .load_bili_session()
                .unwrap()
                .map(|s| s.user_id()),
            Some(UID)
        );
        assert_eq!(
            state.store.load_live_settings().unwrap().room_id,
            Some(OLD_ROOM)
        );
    }

    let cancelled = app.dispatch("bili.qr.cancel", json!({})).await.unwrap();
    assert!(cancel.is_cancelled());
    assert_eq!(cancelled["qr"]["status"], "idle");
    timeout(TEST_BUDGET, worker)
        .await
        .expect("cancel did not release the blocked room lookup")
        .unwrap()
        .unwrap();
    assert!(reply.send(RESOLVED_ROOM).is_err());
    // Even if the old lookup did reach the commit boundary, its canceled
    // generation is rejected for the very same account (not a UID mismatch).
    assert!(
        !app.commit_room_resolution(generation, &cancel, UID, RESOLVED_ROOM)
            .await
            .unwrap()
    );

    let state = app.lock().unwrap();
    assert_ne!(state.qr_generation, generation);
    assert_eq!(state.bili_user_id, Some(UID));
    assert_eq!(
        state
            .store
            .load_bili_session()
            .unwrap()
            .map(|s| s.user_id()),
        Some(UID)
    );
    assert_eq!(
        state.store.load_live_settings().unwrap().room_id,
        Some(OLD_ROOM)
    );
    assert!(!state.qr_busy);
}

const N71C_OLD_ROOM: u64 = 1901;
const N71C_OLD_BROADCASTER: u64 = 2901;
const N71C_ACCOUNT: u64 = 2902;
const N71C_FRESH_ROOM: u64 = 1902;
const N71C_STALE_ROOM: u64 = 1903;
const N71C_STEP_BUDGET: Duration = Duration::from_secs(5);
const N71C_QR_LIFETIME: Duration = Duration::from_secs(180);

fn n71c_open(directory: &TempDir) -> Application {
    Application::new_isolated_preview(directory.path().to_owned()).unwrap()
}

async fn n71c_seed_offline_profile(app: &Application) {
    assert!(app.network_disabled().unwrap());
    let generation_before = app.lock().unwrap().qr_generation;
    // The actual product entry points must refuse the isolated profile
    // before creating a client or changing the QR generation.
    assert!(matches!(
        app.start_native_bili_qr(),
        Err(crate::NativeBiliQrError::Unavailable)
    ));
    assert!(app.dispatch("bili.qr.begin", json!({})).await.is_err());
    assert!(app.dispatch("bili.qr.poll", json!({})).await.is_err());
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot["qr"]["status"], "idle");
    assert_eq!(app.lock().unwrap().qr_generation, generation_before);
    assert!(snapshot["account"]["user_id"].is_null());

    app.dispatch("live.save", json!({"room_id": N71C_OLD_ROOM}))
        .await
        .unwrap();
    let mut state = app.lock().unwrap();
    state.prefs.broadcaster_uid = Some(N71C_OLD_BROADCASTER);
    state.save_preferences().unwrap();
}

fn n71c_synthetic_session(uid: u64) -> BiliSession {
    let payload = json!({
        "user_id": uid,
        "sessdata": "n71c-test-only-synthetic-session",
        "bili_jct": "n71c-test-only-synthetic-csrf"
    });
    BiliSession::from_secret_payload(&serde_json::to_vec(&payload).unwrap()).unwrap()
}

fn n71c_assert_persisted(app: &Application, account: u64, room: u64, broadcaster: u64) {
    let state = app.lock().unwrap();
    assert!(state.isolated_preview && state.network_disabled);
    assert!(state.live.is_none() && state.audio.is_none() && state.overlay_server.is_none());
    assert!(state.qr.image_data_url.is_none());
    assert_eq!(state.bili_user_id, Some(account));
    assert_eq!(
        state
            .store
            .load_bili_session()
            .unwrap()
            .map(|s| s.user_id()),
        Some(account),
    );
    assert_eq!(
        state.store.load_live_settings().unwrap().room_id,
        Some(room)
    );
    assert_eq!(
        state
            .store
            .load_desktop_preferences()
            .unwrap()
            .broadcaster_uid,
        Some(broadcaster),
    );
}

#[tokio::test]
async fn n71c_native_bili_rejects_foreign_superseded_and_duplicate_tickets() {
    use crate::{NativeBiliQrError as Error, NativeBiliQrStatus as Status};
    use danmakuvoice_engine::bilibili::BiliError;
    use tokio::{sync::oneshot, time::timeout};

    let directory = TempDir::new().unwrap();
    let app = n71c_open(&directory);
    n71c_seed_offline_profile(&app).await;
    let earlier = app.start_native_bili_qr_for_test().unwrap();
    let (earlier_generation, earlier_cancel) = {
        let state = app.lock().unwrap();
        (state.qr_generation, state.qr_cancel.clone())
    };
    assert!(matches!(
        app.native_bili_qr_status(&earlier),
        Some(Status::Preparing)
    ));
    assert_eq!(
        app.advance_native_bili_qr(&earlier).await,
        Err(Error::Unavailable)
    );
    app.issue_native_bili_qr_for_test(&earlier, Instant::now() + N71C_QR_LIFETIME)
        .unwrap();

    // A profile with the same numeric generation is not the ticket owner.
    let other_directory = TempDir::new().unwrap();
    let other_app = n71c_open(&other_directory);
    let other = other_app.start_native_bili_qr_for_test().unwrap();
    assert_eq!(other_app.lock().unwrap().qr_generation, earlier_generation);
    assert!(other_app.native_bili_qr_status(&earlier).is_none());
    assert!(!other_app.cancel_native_bili_qr(&earlier));
    assert!(matches!(
        other_app.native_bili_qr_status(&other),
        Some(Status::Preparing)
    ));

    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let earlier_poll = {
        let app = app.clone();
        let earlier = earlier.clone();
        tokio::spawn(async move {
            app.poll_native_bili_qr_for_test(
                &earlier,
                async move || {
                    entered_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                    Ok(QrPoll::Complete(n71c_synthetic_session(
                        N71C_OLD_BROADCASTER,
                    )))
                },
                async |_| -> Result<u64, BiliError> {
                    panic!("a superseded confirmation must never ask for a room")
                },
            )
            .await
        })
    };
    timeout(N71C_STEP_BUDGET, entered_rx)
        .await
        .expect("earlier poll never reached the injected transport")
        .unwrap();

    // This overlapping poll must not call either fake transport operation.
    app.poll_native_bili_qr_for_test(
        &earlier,
        async || -> Result<QrPoll, BiliError> { panic!("duplicate poll reached transport") },
        async |_| -> Result<u64, BiliError> { panic!("duplicate poll reached room lookup") },
    )
    .await
    .unwrap();

    let current = app.start_native_bili_qr_for_test().unwrap();
    let current_generation = app.lock().unwrap().qr_generation;
    assert_eq!(current_generation, earlier_generation + 1);
    assert!(app.native_bili_qr_status(&earlier).is_none());
    assert!(!app.cancel_native_bili_qr(&earlier));
    assert_eq!(
        app.issue_native_bili_qr_for_test(&earlier, Instant::now() + N71C_QR_LIFETIME),
        Err(Error::Stale)
    );
    // The old task can drop the receiver on cancel, or be woken by its
    // already-ready reply. Neither can apply its stale confirmation.
    let _ = release_tx.send(());
    timeout(N71C_STEP_BUDGET, earlier_poll)
        .await
        .expect("superseding did not retire the earlier poll")
        .unwrap()
        .unwrap();
    // A response that already crossed transport cancellation still meets
    // the real apply boundary; it must not replace the newer generation.
    app.apply_native_bili_poll(
        QrRequest::new(&app, earlier_generation),
        &earlier_cancel,
        Ok(QrPoll::Complete(n71c_synthetic_session(
            N71C_OLD_BROADCASTER,
        ))),
        N71C_STEP_BUDGET,
        async |_| -> Result<u64, BiliError> { panic!("stale confirmation reached lookup") },
    )
    .await
    .unwrap();
    assert!(
        app.lock()
            .unwrap()
            .store
            .load_bili_session()
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        app.native_bili_qr_status(&current),
        Some(Status::Preparing)
    ));
    assert!(!app.lock().unwrap().qr_busy);

    let issued_until = Instant::now() + N71C_QR_LIFETIME;
    app.issue_native_bili_qr_for_test(&current, issued_until)
        .unwrap();
    let Some(Status::WaitingForScan { pixels, expires_at }) = app.native_bili_qr_status(&current)
    else {
        panic!("fixture pixels were not published")
    };
    assert_eq!(expires_at, issued_until);
    assert_eq!(pixels.as_gray8().len(), pixels.side() * pixels.side());
    assert!(format!("{pixels:?}").contains("<redacted>"));
    app.poll_native_bili_qr_for_test(
        &current,
        async || Ok(QrPoll::WaitingForConfirmation),
        async |_| -> Result<u64, BiliError> { panic!("scan alone cannot resolve an account room") },
    )
    .await
    .unwrap();
    assert!(matches!(
        app.native_bili_qr_status(&current),
        Some(Status::WaitingForConfirmation { pixels: scanned, expires_at })
            if expires_at == issued_until && Arc::ptr_eq(&pixels, &scanned)
    ));
    // Don't sleep for the product poll cadence; this is a distinct reply.
    app.lock().unwrap().qr_last_poll = None;
    app.poll_native_bili_qr_for_test(
        &current,
        async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
        async |account| {
            assert_eq!(account.user_id(), N71C_ACCOUNT);
            Ok(N71C_FRESH_ROOM)
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        app.native_bili_qr_status(&current),
        Some(Status::OwnRoomReady {
            uid: N71C_ACCOUNT,
            room: N71C_FRESH_ROOM
        })
    ));
    app.lock().unwrap().qr_last_poll = None;
    app.poll_native_bili_qr_for_test(
        &current,
        async || -> Result<QrPoll, BiliError> {
            panic!("completed ticket was polled a second time")
        },
        async |_| -> Result<u64, BiliError> { panic!("completed ticket resolved a second room") },
    )
    .await
    .unwrap();
    assert_eq!(app.lock().unwrap().qr_generation, current_generation);
    assert!(matches!(
        app.native_bili_qr_status(&current),
        Some(Status::OwnRoomReady {
            uid: N71C_ACCOUNT,
            room: N71C_FRESH_ROOM
        })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_FRESH_ROOM, N71C_ACCOUNT);
    drop(app);
    n71c_assert_persisted(
        &n71c_open(&directory),
        N71C_ACCOUNT,
        N71C_FRESH_ROOM,
        N71C_ACCOUNT,
    );
}

#[tokio::test]
async fn n71c_native_bili_cancel_after_confirmation_cannot_publish_late_same_uid_room() {
    use crate::{NativeBiliQrStatus as Status, NativeBiliRoomFailure as Failure};
    use tokio::{sync::oneshot, time::timeout};

    let directory = TempDir::new().unwrap();
    let app = n71c_open(&directory);
    n71c_seed_offline_profile(&app).await;
    let attempt = app.start_native_bili_qr_for_test().unwrap();
    let (generation, generation_cancel) = {
        let state = app.lock().unwrap();
        (state.qr_generation, state.qr_cancel.clone())
    };
    app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
        .unwrap();
    let (entered_tx, entered_rx) = oneshot::channel();
    let (reply_tx, reply_rx) = oneshot::channel();
    let poll = {
        let app = app.clone();
        let attempt = attempt.clone();
        tokio::spawn(async move {
            app.poll_native_bili_qr_for_test(
                &attempt,
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async move |account| {
                    assert_eq!(account.user_id(), N71C_ACCOUNT);
                    entered_tx.send(()).unwrap();
                    Ok(reply_rx.await.unwrap())
                },
            )
            .await
        })
    };
    timeout(N71C_STEP_BUDGET, entered_rx)
        .await
        .expect("confirmed fixture did not reach room lookup")
        .unwrap();

    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::AccountSavedResolvingRoom { uid: N71C_ACCOUNT })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);
    assert_eq!(app.snapshot().unwrap()["setup"]["room_id"], N71C_OLD_ROOM);

    assert!(app.cancel_native_bili_qr(&attempt));
    assert!(generation_cancel.is_cancelled());
    timeout(N71C_STEP_BUDGET, poll)
        .await
        .expect("cancel did not release the held room lookup")
        .unwrap()
        .unwrap();
    assert!(!app.cancel_native_bili_qr(&attempt));
    assert!(reply_tx.send(N71C_STALE_ROOM).is_err());
    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::AccountSavedWithoutRoom {
            uid: N71C_ACCOUNT,
            reason: Failure::Cancelled
        })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);
    n71c_assert_persisted(
        &n71c_open(&directory),
        N71C_ACCOUNT,
        N71C_OLD_ROOM,
        N71C_OLD_BROADCASTER,
    );

    // Also exercise the write barrier with already computed late results.
    // The account matches exactly: this can't pass by rejecting a foreign UID.
    assert!(
        !app.commit_room_resolution(
            generation,
            &generation_cancel,
            N71C_ACCOUNT,
            N71C_STALE_ROOM
        )
        .await
        .unwrap()
    );
    let new_attempt = app.start_native_bili_qr_for_test().unwrap();
    app.issue_native_bili_qr_for_test(&new_attempt, Instant::now() + N71C_QR_LIFETIME)
        .unwrap();
    app.poll_native_bili_qr_for_test(
        &new_attempt,
        async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
        async |_| Ok(N71C_FRESH_ROOM),
    )
    .await
    .unwrap();
    assert!(
        !app.commit_room_resolution(
            generation,
            &generation_cancel,
            N71C_ACCOUNT,
            N71C_STALE_ROOM
        )
        .await
        .unwrap()
    );
    assert!(app.native_bili_qr_status(&attempt).is_none());
    assert!(matches!(
        app.native_bili_qr_status(&new_attempt),
        Some(Status::OwnRoomReady {
            uid: N71C_ACCOUNT,
            room: N71C_FRESH_ROOM
        })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_FRESH_ROOM, N71C_ACCOUNT);
}

#[tokio::test]
async fn n71c_native_bili_room_timeout_and_missing_room_keep_only_confirmed_account() {
    use crate::{NativeBiliQrStatus as Status, NativeBiliRoomFailure as Failure};
    use danmakuvoice_engine::bilibili::BiliError;
    use tokio::time::timeout;

    for (timeout_lookup, expected) in [(true, Failure::TimedOut), (false, Failure::Missing)] {
        let directory = TempDir::new().unwrap();
        let app = n71c_open(&directory);
        n71c_seed_offline_profile(&app).await;
        let attempt = app.start_native_bili_qr_for_test().unwrap();
        app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
            .unwrap();
        let result = timeout(
            N71C_STEP_BUDGET,
            app.poll_native_bili_qr_for_test_with_timeout(
                &attempt,
                if timeout_lookup {
                    Duration::ZERO
                } else {
                    N71C_STEP_BUDGET
                },
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async |account| {
                    assert_eq!(account.user_id(), N71C_ACCOUNT);
                    if timeout_lookup {
                        std::future::pending::<Result<u64, BiliError>>().await
                    } else {
                        Err(BiliError::NoOwnRoom)
                    }
                },
            ),
        )
        .await
        .expect("in-memory room fixture did not finish");
        result.unwrap();
        assert!(matches!(
            app.native_bili_qr_status(&attempt),
            Some(Status::AccountSavedWithoutRoom { uid: N71C_ACCOUNT, reason }) if reason == expected
        ));
        n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);
        drop(app);
        n71c_assert_persisted(
            &n71c_open(&directory),
            N71C_ACCOUNT,
            N71C_OLD_ROOM,
            N71C_OLD_BROADCASTER,
        );
    }
}

#[tokio::test]
async fn n71c_native_bili_failed_sql_writes_do_not_publish_half_an_account_or_room() {
    use crate::NativeBiliQrStatus as Status;
    for fail_room in [false, true] {
        let directory = TempDir::new().unwrap();
        let app = n71c_open(&directory);
        n71c_seed_offline_profile(&app).await;
        let sql =
            rusqlite::Connection::open(directory.path().join("danmakuvoice.sqlite3")).unwrap();
        let condition = if fail_room {
            format!("json_extract(NEW.json,'$.broadcaster_uid')={N71C_ACCOUNT}")
        } else {
            "1".into()
        };
        sql.execute_batch(&format!("CREATE TRIGGER reject_qr_write BEFORE INSERT ON settings WHEN NEW.key='desktop' AND ({condition}) BEGIN SELECT RAISE(ABORT,'injected QR write failure'); END;")).unwrap();
        let attempt = app.start_native_bili_qr_for_test().unwrap();
        app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
            .unwrap();
        let result = app
            .poll_native_bili_qr_for_test(
                &attempt,
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async |_| {
                    assert!(fail_room);
                    Ok(N71C_FRESH_ROOM)
                },
            )
            .await;
        if fail_room {
            result.unwrap();
            assert!(matches!(
                app.native_bili_qr_status(&attempt),
                Some(Status::AccountSavedWithoutRoom {
                    uid: N71C_ACCOUNT,
                    ..
                })
            ));
        } else {
            assert!(result.is_err());
            assert!(matches!(
                app.native_bili_qr_status(&attempt),
                Some(Status::Failed)
            ));
        }
        let verify = |app: &Application| {
            let state = app.lock().unwrap();
            let expected = fail_room.then_some(N71C_ACCOUNT);
            assert_eq!(state.bili_user_id, expected);
            assert_eq!(
                state
                    .store
                    .load_bili_session()
                    .unwrap()
                    .map(|s| s.user_id()),
                expected
            );
            assert_eq!(
                state.store.load_live_settings().unwrap().room_id,
                Some(N71C_OLD_ROOM)
            );
            assert_eq!(state.prefs.broadcaster_uid, Some(N71C_OLD_BROADCASTER));
            assert_eq!(state.prefs.broadcast_console, fail_room);
            assert_eq!(state.prefs, state.store.load_desktop_preferences().unwrap());
        };
        verify(&app);
        drop(app);
        let retry = n71c_open(&directory);
        verify(&retry);
        sql.execute_batch("DROP TRIGGER reject_qr_write").unwrap();
        let attempt = retry.start_native_bili_qr_for_test().unwrap();
        retry
            .issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
            .unwrap();
        retry
            .poll_native_bili_qr_for_test(
                &attempt,
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async |_| Ok(N71C_FRESH_ROOM),
            )
            .await
            .unwrap();
        n71c_assert_persisted(&retry, N71C_ACCOUNT, N71C_FRESH_ROOM, N71C_ACCOUNT);
    }
}

#[tokio::test]
async fn n71c_native_bili_current_lookup_cannot_overwrite_a_later_room_setting() {
    use crate::{NativeBiliQrStatus as Status, NativeBiliRoomFailure as Failure};
    use tokio::{sync::oneshot, time::timeout};

    let directory = TempDir::new().unwrap();
    let app = n71c_open(&directory);
    n71c_seed_offline_profile(&app).await;
    let attempt = app.start_native_bili_qr_for_test().unwrap();
    let generation = app.lock().unwrap().qr_generation;
    app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
        .unwrap();
    let (entered_tx, entered_rx) = oneshot::channel();
    let (reply_tx, reply_rx) = oneshot::channel();
    let worker = {
        let app = app.clone();
        let attempt = attempt.clone();
        tokio::spawn(async move {
            app.poll_native_bili_qr_for_test(
                &attempt,
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async move |_| {
                    entered_tx.send(()).unwrap();
                    Ok(reply_rx.await.unwrap())
                },
            )
            .await
        })
    };
    timeout(N71C_STEP_BUDGET, entered_rx)
        .await
        .unwrap()
        .unwrap();
    app.dispatch("live.save", json!({"room_id": N71C_FRESH_ROOM}))
        .await
        .unwrap();
    assert_eq!(app.lock().unwrap().qr_generation, generation);
    reply_tx.send(N71C_STALE_ROOM).unwrap();
    timeout(N71C_STEP_BUDGET, worker)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::AccountSavedWithoutRoom {
            uid: N71C_ACCOUNT,
            reason: Failure::Cancelled
        })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_FRESH_ROOM, N71C_OLD_BROADCASTER);
}

#[tokio::test]
async fn n71c_native_bili_aborted_worker_retires_poll_without_retiring_saved_account() {
    use crate::{NativeBiliQrStatus as Status, NativeBiliRoomFailure as Failure};
    use danmakuvoice_engine::bilibili::BiliError;
    use tokio::{sync::oneshot, time::timeout};

    for confirmed in [false, true] {
        let directory = TempDir::new().unwrap();
        let app = n71c_open(&directory);
        n71c_seed_offline_profile(&app).await;
        let attempt = app.start_native_bili_qr_for_test().unwrap();
        app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
            .unwrap();
        let (entered_tx, entered_rx) = oneshot::channel();
        let (reply_tx, reply_rx) = oneshot::channel();
        let worker = {
            let app = app.clone();
            let attempt = attempt.clone();
            tokio::spawn(async move {
                if confirmed {
                    app.poll_native_bili_qr_for_test(
                        &attempt,
                        async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                        async move |_| {
                            entered_tx.send(()).unwrap();
                            Ok(reply_rx.await.unwrap())
                        },
                    )
                    .await
                } else {
                    app.poll_native_bili_qr_for_test(
                        &attempt,
                        async move || {
                            entered_tx.send(()).unwrap();
                            let _room: u64 = reply_rx.await.unwrap();
                            Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT)))
                        },
                        async |_| -> Result<u64, BiliError> {
                            panic!("aborted confirmation reached room lookup")
                        },
                    )
                    .await
                }
            })
        };
        timeout(N71C_STEP_BUDGET, entered_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(app.lock().unwrap().qr_busy);
        if confirmed {
            assert!(matches!(
                app.native_bili_qr_status(&attempt),
                Some(Status::AccountSavedResolvingRoom { uid: N71C_ACCOUNT })
            ));
        }

        // No UI cancel: abort drops the in-flight future and its QrRequest.
        worker.abort();
        let error = timeout(N71C_STEP_BUDGET, worker)
            .await
            .expect("the aborted QR task did not retire")
            .unwrap_err();
        assert!(error.is_cancelled());
        assert!(reply_tx.send(N71C_STALE_ROOM).is_err());
        {
            let state = app.lock().unwrap();
            assert!(!state.qr_busy);
            assert!(state.qr.image_data_url.is_none());
            assert_eq!(
                state.store.load_live_settings().unwrap().room_id,
                Some(N71C_OLD_ROOM),
            );
        }
        if confirmed {
            assert!(matches!(
                app.native_bili_qr_status(&attempt),
                Some(Status::AccountSavedWithoutRoom {
                    uid: N71C_ACCOUNT,
                    reason: Failure::Cancelled
                })
            ));
            n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);
            n71c_assert_persisted(
                &n71c_open(&directory),
                N71C_ACCOUNT,
                N71C_OLD_ROOM,
                N71C_OLD_BROADCASTER,
            );
        } else {
            assert!(matches!(
                app.native_bili_qr_status(&attempt),
                Some(Status::Failed)
            ));
            assert!(
                app.lock()
                    .unwrap()
                    .store
                    .load_bili_session()
                    .unwrap()
                    .is_none()
            );
        }
        let replacement = app.start_native_bili_qr_for_test().unwrap();
        assert!(app.native_bili_qr_status(&attempt).is_none());
        assert!(matches!(
            app.native_bili_qr_status(&replacement),
            Some(Status::Preparing)
        ));
    }
}

#[tokio::test]
async fn n71c_native_bili_abort_after_room_reply_finishes_stop_without_writing_room() {
    use crate::{NativeBiliQrStatus as Status, NativeBiliRoomFailure as Failure};
    use tokio::time::{sleep, timeout};

    let directory = TempDir::new().unwrap();
    let app = n71c_open(&directory);
    n71c_seed_offline_profile(&app).await;
    let attempt = app.start_native_bili_qr_for_test().unwrap();
    app.issue_native_bili_qr_for_test(&attempt, Instant::now() + N71C_QR_LIFETIME)
        .unwrap();

    let gate = app.lock().unwrap().activity_gate.clone();
    let hold = gate.lock().await;
    let worker = {
        let app = app.clone();
        let attempt = attempt.clone();
        tokio::spawn(async move {
            app.poll_native_bili_qr_for_test(
                &attempt,
                async || Ok(QrPoll::Complete(n71c_synthetic_session(N71C_ACCOUNT))),
                async |_| Ok(N71C_STALE_ROOM),
            )
            .await
        })
    };
    let stop_state = || {
        let state = app.lock().unwrap();
        (state.pending_stops, state.stopping, state.reconfiguring)
    };
    timeout(N71C_STEP_BUDGET, async {
        while stop_state() != (1, true, true) {
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("room reply never reached the gated stop");
    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::AccountSavedResolvingRoom { uid: N71C_ACCOUNT })
    ));

    worker.abort();
    assert!(
        timeout(N71C_STEP_BUDGET, worker)
            .await
            .expect("aborted host poll did not retire")
            .unwrap_err()
            .is_cancelled()
    );
    assert_eq!(stop_state(), (1, true, true));
    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::AccountSavedWithoutRoom {
            uid: N71C_ACCOUNT,
            reason: Failure::Cancelled
        })
    ));
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);

    drop(hold);
    timeout(N71C_STEP_BUDGET, async {
        while stop_state() != (0, false, false) {
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("detached stop did not release stop/reconfiguration state");
    assert!(!app.lock().unwrap().qr_busy);
    n71c_assert_persisted(&app, N71C_ACCOUNT, N71C_OLD_ROOM, N71C_OLD_BROADCASTER);
}

#[tokio::test]
async fn n71c_native_bili_qr_deadline_before_poll_does_not_create_an_account() {
    use crate::NativeBiliQrStatus as Status;
    use danmakuvoice_engine::bilibili::BiliError;

    let directory = TempDir::new().unwrap();
    let app = n71c_open(&directory);
    n71c_seed_offline_profile(&app).await;
    let attempt = app.start_native_bili_qr_for_test().unwrap();
    app.issue_native_bili_qr_for_test(&attempt, Instant::now())
        .unwrap();
    app.poll_native_bili_qr_for_test(
        &attempt,
        async || -> Result<QrPoll, BiliError> { panic!("elapsed QR reached transport") },
        async |_| -> Result<u64, BiliError> { panic!("elapsed QR reached room lookup") },
    )
    .await
    .unwrap();
    assert!(matches!(
        app.native_bili_qr_status(&attempt),
        Some(Status::Expired)
    ));
    let state = app.lock().unwrap();
    assert!(state.bili_user_id.is_none());
    assert!(state.store.load_bili_session().unwrap().is_none());
    assert_eq!(
        state.store.load_live_settings().unwrap().room_id,
        Some(N71C_OLD_ROOM)
    );
}

#[tokio::test]
async fn failed_login_commit_releases_the_qr_request_and_expires_the_code() {
    let (_directory, app) = isolated(true);
    let (generation, cancel) = app.lock().unwrap().begin_qr("bilibili");
    let session = BiliSession::from_secret_payload(
        br#"{"user_id":42,"sessdata":"qr-fixture-secret","bili_jct":"csrf"}"#,
    )
    .unwrap();
    let applying = app.begin_reconfiguration().unwrap();
    let request = QrRequest::new(&app, generation);
    let error = app
        .apply_bili_poll(request, &cancel, Ok(QrPoll::Complete(session)), |_| async {
            Ok(900)
        })
        .await
        .unwrap_err();
    assert!(error.contains("正在应用设置"), "{error}");
    drop(applying);
    let mut state = app.lock().unwrap();
    assert!(!state.qr_busy);
    assert_eq!(state.qr.status, "expired");
    assert!(state.bili_qr.is_none());
    state.qr_last_poll = None;
    assert!(state.qr_poll_ready("bilibili"));
}

#[test]
fn abandoned_qr_request_expires_only_its_own_generation() {
    let (_directory, app) = isolated(true);
    let stale = app.lock().unwrap().begin_qr("doubao").0;
    let stale = QrRequest::new(&app, stale);
    let current = app.lock().unwrap().begin_qr("bilibili").0;
    drop(stale);
    {
        let state = app.lock().unwrap();
        assert!(state.qr_busy);
        assert_eq!(state.qr.status, "waiting");
    }
    drop(QrRequest::new(&app, current));
    let state = app.lock().unwrap();
    assert!(!state.qr_busy);
    assert_eq!(state.qr.status, "expired");
    assert_eq!(state.qr.provider, Some("bilibili"));
}

#[test]
fn committed_room_change_preserves_audition_and_cancelled_resolution_cannot_overwrite() {
    with_clean_application_profiles(committed_room_change_preserves_audition_and_cancelled_resolution_cannot_overwrite_in_profile);
}

async fn committed_room_change_preserves_audition_and_cancelled_resolution_cannot_overwrite_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(false);
    install_profile_session(&app);
    save_test_voice_on_owned_port(&app).await;
    let scheduler = scheduler::spawn(Arc::new(WaitingExecutor));
    app.lock().unwrap().scheduler = Some(scheduler.clone());
    let event = LiveEvent::danmaku(123, Some(77), "Tester", "试听");
    app.dispatch("audition", json!({"event":event}))
        .await
        .unwrap();
    let (generation, cancel) = {
        let state = app.lock().unwrap();
        (state.qr_generation, state.qr_cancel.clone())
    };
    assert!(
        app.commit_room_resolution(generation, &cancel, 42, 900)
            .await
            .unwrap()
    );
    assert_eq!(app.snapshot().unwrap()["setup"]["room_id"], 900);
    assert!(scheduler.state().borrow().current.is_some());
    app.lock().unwrap().cancel_qr();
    assert!(
        !app.commit_room_resolution(generation, &cancel, 99, 901)
            .await
            .unwrap()
    );
    assert_eq!(app.snapshot().unwrap()["setup"]["room_id"], 900);
    assert_eq!(app.snapshot().unwrap()["setup"]["mode"], "account");
    app.stop(true).await.unwrap();
}

#[test]
fn doubao_login_preserves_an_existing_primary_even_from_setup() {
    with_clean_application_profiles(
        doubao_login_preserves_an_existing_primary_even_from_setup_in_profile,
    );
}

async fn doubao_login_preserves_an_existing_primary_even_from_setup_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("connections.save",json!({"connection":{"id":"doubao","name":"豆包","settings":{"provider":"doubao","timeout_secs":120},"has_credential":false}})).await.unwrap();
    app.lock().unwrap().ensure_doubao_default("doubao").unwrap();
    assert_eq!(
        app.snapshot().unwrap()["rules"]["default_preset_id"],
        "voice"
    );
    app.lock().unwrap().ensure_doubao_default("doubao").unwrap();
    let state = app.snapshot().unwrap();
    let id = state["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["provider"] == "doubao")
        .unwrap()["id"]
        .clone();
    assert_eq!(state["rules"]["default_preset_id"], "voice");
    assert!(
        state["presets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == id && p["provider"] == "doubao")
    );
    app.lock().unwrap().ensure_doubao_default("doubao").unwrap();
    let repeated = app.snapshot().unwrap();
    assert_eq!(repeated["presets"].as_array().unwrap().len(), 2);
    assert_eq!(repeated["rules"]["default_preset_id"], "voice");
}

#[test]
fn switching_to_an_unconnected_cloud_voice_keeps_the_current_primary() {
    with_clean_application_profiles(
        switching_to_an_unconnected_cloud_voice_keeps_the_current_primary_in_profile,
    );
}

async fn switching_to_an_unconnected_cloud_voice_keeps_the_current_primary_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("connections.save", json!({"connection":{"id":"doubao","name":"豆包","settings":{"provider":"doubao","timeout_secs":30},"has_credential":false}})).await.unwrap();
    app.lock().unwrap().ensure_doubao_default("doubao").unwrap();
    let doubao_id = app.snapshot().unwrap()["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["provider"] == "doubao")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.dispatch("connections.save", json!({"connection":{"id":"fish","name":"Fish Audio","settings":{"provider":"fish_audio","timeout_secs":30},"has_credential":false}})).await.unwrap();
    let fish_id = app
        .dispatch(
            "fish.voice.save",
            json!({"connection_id":"fish","id_or_url":fish::DEFAULT_VOICE_ID,"name":"Fish 音色"}),
        )
        .await
        .unwrap()["result"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    for (id, provider) in [(&doubao_id, "豆包"), (&fish_id, "Fish Audio")] {
        let error = app
            .dispatch("presets.default", json!({"id":id}))
            .await
            .unwrap_err();
        assert!(error.contains(provider), "{error}");
        assert_eq!(
            app.snapshot().unwrap()["rules"]["default_preset_id"],
            "voice"
        );
    }

    {
        let mut state = app.lock().unwrap();
        state
            .store
            .set_connection_credential("doubao", b"test-only-encrypted-secret")
            .unwrap();
    }
    app.dispatch("presets.default", json!({"id":doubao_id}))
        .await
        .unwrap();
    {
        let mut state = app.lock().unwrap();
        state.store.clear_connection_credential("doubao").unwrap();
    }
    // A historical primary can remain selected after logout. Only a new
    // selection of the now-unavailable voice is rejected.
    app.dispatch("presets.default", json!({"id":doubao_id}))
        .await
        .unwrap();
    app.dispatch("presets.default", json!({"id":"voice"}))
        .await
        .unwrap();
    assert!(
        app.dispatch("presets.default", json!({"id":doubao_id}))
            .await
            .is_err()
    );
    assert_eq!(
        app.snapshot().unwrap()["rules"]["default_preset_id"],
        "voice"
    );
}

#[tokio::test]
async fn first_playable_voice_becomes_primary_without_an_extra_click() {
    let (directory, app) = isolated(true);
    app.dispatch("connections.save", json!({"connection":{"id":"local","name":"dots.tts","settings":{"provider":"dots","endpoint":"http://127.0.0.1:9881","timeout_secs":30},"has_credential":false}})).await.unwrap();
    assert!(app.snapshot().unwrap()["rules"]["default_preset_id"].is_null());
    app.dispatch("presets.save", json!({"preset":{"id":"first","name":"第一个音色","connection_id":"local","provider":"dots","voice_id":"reference.wav","speed":1.0,"volume":1.0,"sovits":null}})).await.unwrap();
    assert_eq!(
        app.snapshot().unwrap()["rules"]["default_preset_id"],
        "first"
    );
    app.dispatch("presets.save", json!({"preset":{"id":"second","name":"第二个音色","connection_id":"local","provider":"dots","voice_id":"another.wav","speed":1.0,"volume":1.0,"sovits":null}})).await.unwrap();
    assert_eq!(
        app.snapshot().unwrap()["rules"]["default_preset_id"],
        "first"
    );
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["rules"]["default_preset_id"],
        "first"
    );
}

#[test]
fn switching_tts_remembers_each_services_last_voice_after_restart() {
    with_clean_application_profiles(
        switching_tts_remembers_each_services_last_voice_after_restart_in_profile,
    );
}

async fn switching_tts_remembers_each_services_last_voice_after_restart_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch(
        "presets.save",
        json!({"preset":{
            "id":"dots-other","name":"另一个 dots 音色","connection_id":"local",
            "provider":"dots","voice_id":"other.wav","speed":1.0,"volume":1.0,"sovits":null
        }}),
    )
    .await
    .unwrap();
    app.dispatch(
        "connections.save",
        json!({"connection":{
            "id":"gpt","name":"GPT-SoVITS","settings":{"provider":"gpt_sovits",
            "endpoint":"http://127.0.0.1:19880","timeout_secs":30},"has_credential":false
        }}),
    )
    .await
    .unwrap();
    app.dispatch(
        "presets.save",
        json!({"preset":{
            "id":"gpt-voice","name":"GPT 音色","connection_id":"gpt",
            "provider":"gpt_sovits","voice_id":"role","speed":1.0,"volume":1.0,"sovits":null
        }}),
    )
    .await
    .unwrap();

    app.dispatch("presets.default", json!({"id":"dots-other"}))
        .await
        .unwrap();
    let switched = app
        .dispatch("presets.default", json!({"id":"gpt-voice"}))
        .await
        .unwrap();
    assert_eq!(switched["rules"]["default_preset_id"], "gpt-voice");
    assert_eq!(switched["rules"]["preferred_presets"]["dots"], "dots-other");
    assert_eq!(
        switched["rules"]["preferred_presets"]["gpt_sovits"],
        "gpt-voice"
    );

    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    let remembered = reopened.snapshot().unwrap();
    assert_eq!(
        remembered["rules"]["preferred_presets"]["dots"],
        "dots-other"
    );
    assert_eq!(
        remembered["rules"]["preferred_presets"]["gpt_sovits"],
        "gpt-voice"
    );
    let mut old_client_rules = remembered["rules"].clone();
    old_client_rules
        .as_object_mut()
        .unwrap()
        .remove("preferred_presets");
    let saved = reopened
        .dispatch("rules.save", json!({"rules":old_client_rules}))
        .await
        .unwrap();
    assert_eq!(saved["rules"]["preferred_presets"]["dots"], "dots-other");
    reopened
        .dispatch("presets.default", json!({"id":null}))
        .await
        .unwrap();
    let cleared = reopened.snapshot().unwrap();
    assert!(cleared["rules"]["default_preset_id"].is_null());
    assert_eq!(
        cleared["rules"]["preferred_presets"]["gpt_sovits"],
        "gpt-voice"
    );
    let deleted = reopened
        .dispatch(
            "presets.delete",
            json!({"id":"dots-other","confirmed":true}),
        )
        .await
        .unwrap();
    assert!(deleted["rules"]["preferred_presets"]["dots"].is_null());
    assert_eq!(
        deleted["rules"]["preferred_presets"]["gpt_sovits"],
        "gpt-voice"
    );
}

#[tokio::test]
async fn local_service_actions_target_the_selected_voice_connection() {
    let (_directory, app) = isolated(true);
    for (id, port) in [("first", 9881), ("selected", 19881)] {
        app.dispatch("connections.save", json!({"connection":{
            "id":id,"name":id,"settings":{"provider":"dots","endpoint":format!("http://127.0.0.1:{port}"),"timeout_secs":30},"has_credential":false
        }})).await.unwrap();
    }
    app.dispatch("presets.save", json!({"preset":{
        "id":"selected-voice","name":"目标音色","connection_id":"selected","provider":"dots","voice_id":"reference.wav","speed":1.0,"volume":1.0,"sovits":null
    }})).await.unwrap();
    assert_eq!(
        app.local_service_endpoint(Kind::Dots, None).unwrap(),
        "http://127.0.0.1:19881"
    );
}

#[test]
fn expired_bilibili_session_has_an_actionable_desktop_state() {
    assert_eq!(
        room_state(&RoomState::SessionExpired { room_id: 42 }),
        (
            "session_expired",
            "哔哩哔哩登录已失效，请重新扫码 [DV-B09]".into()
        )
    );
}

#[test]
fn missing_room_and_api_rejections_have_distinct_desktop_states() {
    assert_eq!(
        room_state(&RoomState::RoomNotFound { room_id: 42 }),
        (
            "room_not_found",
            "直播间不存在，请检查房间号 [DV-B12]".into()
        )
    );
    let reconnecting = |api_code| RoomState::Reconnecting {
        room_id: 42,
        attempt: 2,
        delay: Duration::from_secs(2),
        api_code,
    };
    assert_eq!(
        room_state(&reconnecting(Some(-352))),
        (
            "reconnecting",
            "B站拒绝了请求（代码 -352），正在重试".into()
        )
    );
    assert_eq!(reconnect_code(&reconnecting(Some(-352))), Some(-352));
    assert_eq!(
        room_state(&reconnecting(None)),
        ("reconnecting", "连接中断，正在重连".into())
    );
    assert_eq!(reconnect_code(&reconnecting(None)), None);
    assert_eq!(
        reconnect_code(&RoomState::RoomNotFound { room_id: 42 }),
        None
    );
}

#[tokio::test]
async fn stale_auto_start_does_not_restart_an_unselected_local_service() {
    let (_directory, app) = isolated(false);
    let before = app.lock().unwrap().local_services.dots.generation;
    app.ensure_local_service(Kind::Dots, "http://127.0.0.1:9881", true, None)
        .await;
    let state = app.lock().unwrap();
    assert_eq!(state.local_services.dots.generation, before);
    assert_eq!(state.local_services.dots.state, "unconfigured");
}

#[tokio::test]
async fn invalid_stale_service_task_does_not_overwrite_manual_stop_or_new_selection() {
    let (_directory, app) = isolated(false);
    let generation = app.lock().unwrap().local_services.dots.generation;
    drop(app.lock().unwrap().local_services.dots.stop_manual());
    app.ensure_local_service(Kind::Dots, "invalid old endpoint", false, Some(generation))
        .await;
    assert_eq!(app.lock().unwrap().local_services.dots.state, "stopped");

    let (_directory, app) = isolated(false);
    app.ensure_local_service(Kind::Dots, "invalid old endpoint", true, None)
        .await;
    assert_eq!(
        app.lock().unwrap().local_services.dots.state,
        "unconfigured"
    );
}

#[test]
fn switching_or_clearing_the_primary_keeps_started_local_services() {
    with_clean_application_profiles(
        switching_or_clearing_the_primary_keeps_started_local_services_in_profile,
    );
}

async fn switching_or_clearing_the_primary_keeps_started_local_services_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (_directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch(
        "connections.save",
        json!({"connection":{
            "id":"gpt","name":"GPT-SoVITS","settings":{"provider":"gpt_sovits",
            "endpoint":"http://127.0.0.1:19880","timeout_secs":30},"has_credential":false
        }}),
    )
    .await
    .unwrap();
    app.dispatch(
        "presets.save",
        json!({"preset":{
            "id":"gpt-voice","name":"GPT voice","connection_id":"gpt",
            "provider":"gpt_sovits","voice_id":"role","speed":1.0,"volume":1.0,"sovits":null
        }}),
    )
    .await
    .unwrap();
    for phase in ["checking", "starting", "ready"] {
        {
            let mut state = app.lock().unwrap();
            state
                .local_services
                .dots
                .set(phase, "Existing dots service");
            state
                .local_services
                .gpt_sovits
                .set(phase, "Existing GPT service");
        }
        let before = app.snapshot().unwrap()["local_services"].clone();
        for primary in [Some("gpt-voice"), Some("voice"), None] {
            app.dispatch("presets.default", json!({"id":primary}))
                .await
                .unwrap();
            // Exercise the same automatic-start path as dispatch/startup,
            // even after queues and bindings no longer reference either service.
            app.auto_start_preferred_service().await;
            assert_eq!(app.snapshot().unwrap()["local_services"], before);
        }
    }
    // Exit still performs the owned-service shutdown path.
    app.stop_owned_local_services();
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot["local_services"]["dots"]["state"], "stopped");
    assert_eq!(snapshot["local_services"]["gpt_sovits"]["state"], "stopped");
}

#[cfg(windows)]
#[tokio::test]
async fn primary_switch_keeps_owned_processes_until_explicit_stop_or_exit() {
    let (_directory, app) = isolated(true);
    save_test_voice(&app).await;
    app.dispatch(
        "connections.save",
        json!({"connection":{
            "id":"gpt","name":"GPT-SoVITS","settings":{"provider":"gpt_sovits",
            "endpoint":"http://127.0.0.1:19880","timeout_secs":30},"has_credential":false
        }}),
    )
    .await
    .unwrap();
    app.dispatch(
        "presets.save",
        json!({"preset":{
            "id":"gpt-voice","name":"GPT voice","connection_id":"gpt",
            "provider":"gpt_sovits","voice_id":"role","speed":1.0,"volume":1.0,"sovits":null
        }}),
    )
    .await
    .unwrap();
    let dots_directory = tempfile::tempdir().unwrap();
    let gpt_directory = tempfile::tempdir().unwrap();
    {
        let mut state = app.lock().unwrap();
        state.local_services.dots = local_service::tests::running_owned_service_fixture(
            dots_directory.path(),
            Kind::Dots,
            "http://127.0.0.1:9881",
        );
        state.local_services.gpt_sovits = local_service::tests::running_owned_service_fixture(
            gpt_directory.path(),
            Kind::GptSovits,
            "http://127.0.0.1:19880",
        );
    }
    for primary in [Some("gpt-voice"), Some("voice"), None] {
        app.dispatch("presets.default", json!({"id":primary}))
            .await
            .unwrap();
        app.auto_start_preferred_service().await;
        let snapshot = app.snapshot().unwrap();
        for provider in ["dots", "gpt_sovits"] {
            assert_eq!(snapshot["local_services"][provider]["owned"], true);
            assert_eq!(snapshot["local_services"][provider]["state"], "ready");
        }
    }
    app.dispatch("local_services.stop", json!({"provider":"gpt_sovits"}))
        .await
        .unwrap();
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot["local_services"]["gpt_sovits"]["owned"], false);
    assert_eq!(
        snapshot["local_services"]["gpt_sovits"]["manual_stopped"],
        true
    );
    assert_eq!(snapshot["local_services"]["dots"]["owned"], true);
    app.auto_start_preferred_service().await;
    assert_eq!(
        app.snapshot().unwrap()["local_services"]["gpt_sovits"]["owned"],
        false
    );
    app.stop_owned_local_services();
    assert_eq!(
        app.snapshot().unwrap()["local_services"]["dots"]["owned"],
        false
    );
}

#[cfg(windows)]
#[tokio::test]
async fn owned_local_services_are_reaped_outside_the_application_lock() {
    use local_service::tests::{
        exited_owned_service_fixture, on_process_reap, running_owned_service_fixture,
    };
    let (_directory, app) = isolated(true);
    let services = tempfile::tempdir().unwrap();
    let reaped = Arc::new(Mutex::new(Vec::new()));
    // Reaping can wait seconds for a process tree; the state lock must be free.
    let watch = |slot: &mut local_service::ServiceState, path: &'static str| {
        let controller = Arc::downgrade(&app.0);
        let reaped = reaped.clone();
        on_process_reap(slot, move || {
            let unlocked = controller
                .upgrade()
                .is_some_and(|controller| controller.try_lock().is_ok());
            reaped.lock().unwrap().push((path, unlocked));
        });
    };
    {
        let mut state = app.lock().unwrap();
        state.local_services.dots =
            exited_owned_service_fixture(services.path(), Kind::Dots, "http://127.0.0.1:9881");
        watch(&mut state.local_services.dots, "poll");
        state.local_services.gpt_sovits = running_owned_service_fixture(
            services.path(),
            Kind::GptSovits,
            "http://127.0.0.1:19880",
        );
        watch(&mut state.local_services.gpt_sovits, "stop");
    }
    app.snapshot().unwrap();
    app.dispatch("local_services.stop", json!({"provider":"gpt_sovits"}))
        .await
        .unwrap();
    {
        let mut state = app.lock().unwrap();
        state.local_services.dots =
            running_owned_service_fixture(services.path(), Kind::Dots, "http://127.0.0.1:9881");
        watch(&mut state.local_services.dots, "reset");
    }
    app.dispatch("data.clear", json!({"confirmed":true}))
        .await
        .unwrap();
    {
        let mut state = app.lock().unwrap();
        state.local_services.gpt_sovits = running_owned_service_fixture(
            services.path(),
            Kind::GptSovits,
            "http://127.0.0.1:19880",
        );
        watch(&mut state.local_services.gpt_sovits, "exit");
    }
    app.stop_owned_local_services();
    assert_eq!(
        *reaped.lock().unwrap(),
        [
            ("poll", true),
            ("stop", true),
            ("reset", true),
            ("exit", true)
        ]
    );
}

#[test]
fn reopening_an_older_profile_repairs_an_unset_primary_voice() {
    with_clean_application_profiles(
        reopening_an_older_profile_repairs_an_unset_primary_voice_in_profile,
    );
}

async fn reopening_an_older_profile_repairs_an_unset_primary_voice_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    {
        let mut state = app.lock().unwrap();
        let mut rules = state.store.load_rules().unwrap();
        rules.default_preset_id = None;
        rules.default_preset_explicitly_cleared = false;
        state.store.save_rules(&rules).unwrap();
    }
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["rules"]["default_preset_id"],
        "voice"
    );
}

#[test]
fn manually_cleared_primary_stays_empty_when_more_voices_are_added() {
    with_clean_application_profiles(
        manually_cleared_primary_stays_empty_when_more_voices_are_added_in_profile,
    );
}

async fn manually_cleared_primary_stays_empty_when_more_voices_are_added_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let (directory, app) = profiles.isolated(true);
    save_test_voice(&app).await;
    app.dispatch("presets.default", json!({"id":null}))
        .await
        .unwrap();
    let cleared = app.snapshot().unwrap();
    assert!(cleared["rules"]["default_preset_id"].is_null());
    assert_eq!(cleared["rules"]["default_preset_explicitly_cleared"], true);
    app.dispatch("presets.save", json!({"preset":{"id":"later","name":"另一个音色","connection_id":"local","provider":"dots","voice_id":"another.wav","speed":1.0,"volume":1.0,"sovits":null}})).await.unwrap();
    assert!(app.snapshot().unwrap()["rules"]["default_preset_id"].is_null());
    drop(app);
    let reopened = ApplicationTestProfiles::open(directory.path().to_owned(), true).unwrap();
    reopened.dispatch("presets.save", json!({"preset":{"id":"third","name":"又一个音色","connection_id":"local","provider":"dots","voice_id":"third.wav","speed":1.0,"volume":1.0,"sovits":null}})).await.unwrap();
    assert!(reopened.snapshot().unwrap()["rules"]["default_preset_id"].is_null());
}

#[tokio::test]
async fn first_fish_voice_waits_for_login_before_becoming_primary() {
    let (_directory, app) = isolated(true);
    app.dispatch("connections.save", json!({"connection":{"id":"fish","name":"Fish Audio","settings":{"provider":"fish_audio","timeout_secs":30},"has_credential":false}})).await.unwrap();
    let saved = app.dispatch("fish.voice.save", json!({"connection_id":"fish","id_or_url":fish::DEFAULT_VOICE_ID,"name":"首个 Fish 音色"})).await.unwrap();
    let id = saved["result"]["id"].as_str().unwrap().to_owned();
    assert!(saved["rules"]["default_preset_id"].is_null());
    {
        let mut state = app.lock().unwrap();
        state
            .store
            .set_connection_credential("fish", b"sk-test-only-placeholder")
            .unwrap();
        state.ensure_first_default(Some(&id)).unwrap();
        state.config_snapshot = None;
    }
    assert_eq!(app.snapshot().unwrap()["rules"]["default_preset_id"], id);
}

#[tokio::test]
async fn entered_doubao_login_creates_its_first_primary_voice() {
    let (_directory, app) = isolated(true);
    let saved = app.dispatch("connections.save", json!({
        "connection":{"id":"doubao","name":"豆包","settings":{"provider":"doubao","timeout_secs":30},"has_credential":false},
        "credential":"sessionid=offline-test-only; csrf_token=test"
    })).await.unwrap();
    let id = saved["rules"]["default_preset_id"].as_str().unwrap();
    assert!(
        saved["presets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|preset| preset["id"] == id && preset["provider"] == "doubao")
    );
}

#[tokio::test]
async fn first_doubao_login_creates_a_connection_the_playback_client_accepts() {
    let (_directory, app) = isolated(true);
    let mut state = app.lock().unwrap();
    let connection = doubao_connection_for_login(&state.store, "new-doubao").unwrap();
    assert!(matches!(
        connection.settings,
        ConnectionSettings::Doubao { timeout_secs: 30 }
    ));
    state
        .store
        .save_connection_with_credential(&connection, Some(b"sessionid=offline-test-only"))
        .unwrap();
    let device = state.store.load_or_create_dobao_device().unwrap();
    state.ensure_doubao_default(&connection.id).unwrap();
    let preview = state
        .store
        .load_rules()
        .unwrap()
        .preview(
            &LiveEvent::danmaku(42, Some(7), "Tester", "offline"),
            &state.store.presets().unwrap(),
            &[],
        )
        .unwrap();
    assert!(preview.needs_tts());
    assert_eq!(preview.voice.as_ref().unwrap().provider, Provider::Doubao);
    assert!(PreparedPlayback::from_store(&state.store, &preview, Some(&device)).is_ok());
}

#[test]
fn confirmed_doubao_login_resumes_only_after_successful_save() {
    let (_directory, app) = isolated(true);
    let mut state = app.lock().unwrap();
    let connection = doubao_connection_for_login(&state.store, "new-doubao").unwrap();
    let mut resumes = 0;

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        !save_confirmed_doubao_credential(
            &mut state.store,
            &connection,
            b"sessionid=offline-test-only",
            &cancelled,
            || resumes += 1,
        )
        .unwrap()
    );
    assert_eq!(resumes, 0);
    assert!(state.store.connections().unwrap().is_empty());

    let mut invalid = connection.clone();
    invalid.settings = ConnectionSettings::Doubao { timeout_secs: 0 };
    assert!(
        save_confirmed_doubao_credential(
            &mut state.store,
            &invalid,
            b"sessionid=offline-test-only",
            &CancellationToken::new(),
            || resumes += 1,
        )
        .is_err()
    );
    assert_eq!(resumes, 0);
    assert!(state.store.connections().unwrap().is_empty());

    assert!(
        save_confirmed_doubao_credential(
            &mut state.store,
            &connection,
            b"sessionid=offline-test-only",
            &CancellationToken::new(),
            || resumes += 1,
        )
        .unwrap()
    );
    assert_eq!(resumes, 1);
    assert!(
        state
            .store
            .connection_credential(&connection.id)
            .unwrap()
            .is_some()
    );
}

#[cfg(windows)]
#[tokio::test]
async fn saved_bili_account_can_resume_its_room_without_scanning_again() {
    let (directory, app) = isolated(false);
    app.dispatch("live.save", json!({"room_id":123,"authenticated":true}))
        .await
        .unwrap();
    let missing = app
        .dispatch("bili.use_account", json!({}))
        .await
        .unwrap_err();
    assert!(missing.contains("请先扫码登录"));
    assert_eq!(app.snapshot().unwrap()["setup"]["room_id"], 123);

    let session = BiliSession::from_secret_payload(
        br#"{"user_id":42,"sessdata":"offline-session","bili_jct":"offline-csrf","buvid3":null,"refresh_token":null}"#,
    )
    .unwrap();
    app.lock()
        .unwrap()
        .store
        .save_bili_session(&session)
        .unwrap();
    let lookup_error = app
        .use_account_with_lookup(|session| async move {
            assert_eq!(session.user_id(), 42);
            Err("离线查询失败".into())
        })
        .await
        .unwrap_err();
    assert_eq!(lookup_error, "离线查询失败");
    let before = app.snapshot().unwrap();
    assert_eq!(before["setup"]["mode"], "account");
    assert_eq!(before["setup"]["room_id"], 123);

    app.use_account_with_lookup(|session| async move {
        assert_eq!(session.user_id(), 42);
        Ok(789)
    })
    .await
    .unwrap();
    let switched = app.snapshot().unwrap();
    assert_eq!(switched["setup"]["mode"], "account");
    assert_eq!(switched["setup"]["uid"], 42);
    assert_eq!(switched["setup"]["room_id"], 789);
    assert_eq!(switched["account"]["user_id"], 42);
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true)
        .unwrap()
        .snapshot()
        .unwrap();
    assert_eq!(reopened["setup"]["mode"], "account");
    assert_eq!(reopened["setup"]["room_id"], 789);
}

#[test]
fn local_tts_directory_persists_and_reset_keeps_original_references() {
    with_clean_application_profiles(
        local_tts_directory_persists_and_reset_keeps_original_references_in_profile,
    );
}

async fn local_tts_directory_persists_and_reset_keeps_original_references_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    let directory = profiles.tempdir();
    let data = directory.path().join("app-data");
    let dots = directory.path().join("dots.tts");
    let myvoice = directory.path().join("myvoice");
    std::fs::create_dir_all(&myvoice).unwrap();
    std::fs::create_dir_all(dots.join(".venv/Scripts")).unwrap();
    std::fs::create_dir_all(dots.join("pretrained_models/dots.tts-2p")).unwrap();
    for path in [
        directory.path().join("serve_api.py"),
        dots.join("start_api_2p.bat"),
        dots.join(".venv/Scripts/python.exe"),
    ] {
        std::fs::write(path, b"offline fixture").unwrap();
    }
    let app = ApplicationTestProfiles::open(data.clone(), true).unwrap();
    let saved = app
        .dispatch(
            "local_services.save",
            json!({"provider":"dots","directory":dots}),
        )
        .await
        .unwrap();
    assert_eq!(saved["local_services"]["dots"]["owned"], false);
    assert_eq!(saved["local_services"]["dots"]["state"], "unknown");
    let original = myvoice.join("original.wav");
    let legacy_reference_dir = data.join("references");
    std::fs::create_dir_all(&legacy_reference_dir).unwrap();
    let legacy_reference = legacy_reference_dir.join(format!("{}.wav", Uuid::new_v4()));
    let owned_cache = data.join("cache/dots/inductor/kernel.bin");
    let unrelated_cache = data.join("cache/keep.txt");
    std::fs::create_dir_all(owned_cache.parent().unwrap()).unwrap();
    std::fs::write(&owned_cache, b"owned cache").unwrap();
    std::fs::write(&unrelated_cache, b"unrelated cache").unwrap();
    std::fs::write(&original, b"source fixture").unwrap();
    std::fs::write(&legacy_reference, b"older app reference fixture").unwrap();
    drop(app);
    let reopened = ApplicationTestProfiles::open(data.clone(), true).unwrap();
    assert_eq!(
        PathBuf::from(
            reopened.snapshot().unwrap()["local_services"]["dots"]["directory"]
                .as_str()
                .unwrap()
        )
        .canonicalize()
        .unwrap(),
        dots.canonicalize().unwrap()
    );
    reopened
        .dispatch("data.clear", json!({"confirmed":true}))
        .await
        .unwrap();
    assert_eq!(std::fs::read(original).unwrap(), b"source fixture");
    assert_eq!(
        std::fs::read(legacy_reference).unwrap(),
        b"older app reference fixture"
    );
    assert!(!owned_cache.exists());
    assert_eq!(std::fs::read(unrelated_cache).unwrap(), b"unrelated cache");
}

#[tokio::test]
async fn standalone_emote_filter_roundtrips_rules_ipc_and_preserves_old_client_updates() {
    let (directory, app) = isolated(true);
    let before = app.snapshot().unwrap();
    assert_eq!(before["rules"]["events"]["filter_bilibili_emoticons"], true);
    let mut rules = before["rules"].clone();
    rules["events"]["filter_bilibili_emoticons"] = json!(true);
    let changed = app
        .dispatch("rules.save", json!({"rules":rules}))
        .await
        .unwrap();
    assert_eq!(
        changed["rules"]["events"]["filter_bilibili_emoticons"],
        true
    );
    for key in ["queue", "live", "preferences", "presets", "bindings"] {
        assert_eq!(changed[key], before[key], "{key}");
    }
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let mut old = reopened.snapshot().unwrap()["rules"].clone();
    assert_eq!(old["events"]["filter_bilibili_emoticons"], true);
    old["events"]
        .as_object_mut()
        .unwrap()
        .remove("filter_bilibili_emoticons");
    let retained = reopened
        .dispatch("rules.save", json!({"rules":old}))
        .await
        .unwrap();
    assert_eq!(
        retained["rules"]["events"]["filter_bilibili_emoticons"],
        true
    );
    let mut rules = retained["rules"].clone();
    rules["events"]["filter_bilibili_emoticons"] = json!(false);
    let disabled = reopened
        .dispatch("rules.save", json!({"rules":rules}))
        .await
        .unwrap();
    assert_eq!(
        disabled["rules"]["events"]["filter_bilibili_emoticons"],
        false
    );
    drop(reopened);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let mut old = reopened.snapshot().unwrap()["rules"].clone();
    assert_eq!(old["events"]["filter_bilibili_emoticons"], false);
    old["events"]
        .as_object_mut()
        .unwrap()
        .remove("filter_bilibili_emoticons");
    let retained = reopened
        .dispatch("rules.save", json!({"rules":old}))
        .await
        .unwrap();
    assert_eq!(
        retained["rules"]["events"]["filter_bilibili_emoticons"],
        false
    );
}

#[test]
fn speech_restart_keeps_chat_in_order_and_bounded() {
    let event = |n: usize| LiveEvent::danmaku(1, Some(n as u64), "观众", &n.to_string());
    let carried: Vec<_> = (0..3).map(event).collect();
    let current: Vec<_> = (3..5).map(event).collect();
    let messages =
        |events: &[LiveEvent]| events.iter().map(|e| e.message.clone()).collect::<Vec<_>>();
    assert_eq!(
        messages(&carried_chat(&carried, &current)),
        ["0", "1", "2", "3", "4"]
    );
    let many: Vec<_> = (0..LIVE_RECENT_EVENT_LIMIT + 5).map(event).collect();
    let bounded = carried_chat(&many, &current);
    assert_eq!(bounded.len(), LIVE_RECENT_EVENT_LIMIT);
    assert_eq!(bounded.last().unwrap().message, "4");
    assert!(carried_chat(&[], &[]).is_empty());
}

#[tokio::test]
async fn entry_rules_roundtrip_and_old_clients_preserve_backend_only_settings() {
    let (directory, app) = isolated(true);
    let before = app.snapshot().unwrap();
    assert_eq!(before["rules"]["events"]["entry_on"], false);
    assert_eq!(
        before["rules"]["templates"]["entry"],
        "{user_name}进入了直播间"
    );
    let mut rules = before["rules"].clone();
    rules["events"]["entry_on"] = json!(false);
    rules["templates"]["entry"] = json!("欢迎回来，{user_name}");
    let saved = app
        .dispatch("rules.save", json!({"rules":rules}))
        .await
        .unwrap();
    assert_eq!(saved["rules"]["events"]["entry_on"], false);
    assert_eq!(
        saved["rules"]["templates"]["entry"],
        "欢迎回来，{user_name}"
    );
    assert_eq!(saved["overlay"], before["overlay"]);

    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let mut old = reopened.snapshot().unwrap()["rules"].clone();
    assert_eq!(old["events"]["entry_on"], false);
    assert_eq!(old["templates"]["entry"], "欢迎回来，{user_name}");
    old["events"].as_object_mut().unwrap().remove("entry_on");
    old["templates"].as_object_mut().unwrap().remove("entry");
    old["events"]["danmaku_on"] = json!(false);
    let retained = reopened
        .dispatch("rules.save", json!({"rules":old}))
        .await
        .unwrap();
    assert_eq!(retained["rules"]["events"]["entry_on"], false);
    assert_eq!(
        retained["rules"]["templates"]["entry"],
        "欢迎回来，{user_name}"
    );
    assert_eq!(retained["rules"]["events"]["danmaku_on"], false);

    let mut explicit = retained["rules"].clone();
    explicit["events"]["entry_on"] = json!(true);
    explicit["templates"]["entry"] = json!("{user_name}来啦");
    let enabled = reopened
        .dispatch("rules.save", json!({"rules":explicit}))
        .await
        .unwrap();
    assert_eq!(enabled["rules"]["events"]["entry_on"], true);
    assert_eq!(enabled["rules"]["templates"]["entry"], "{user_name}来啦");
    assert_eq!(enabled["rules"]["events"]["danmaku_on"], false);
    drop(reopened);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap()["rules"]["events"]["entry_on"],
        true
    );
    assert_eq!(
        reopened.snapshot().unwrap()["rules"]["templates"]["entry"],
        "{user_name}来啦"
    );
}

#[tokio::test]
async fn overlay_switch_server_items_and_token_reset_stay_local() {
    let (directory, app) = isolated(true);
    let first = app.snapshot().unwrap();
    let token = first["overlay"]["settings"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(token.len(), 32);
    assert_eq!(first["overlay"]["running"], false);
    assert!(app.overlay_tick(&mut OverlayCursor::default()).is_ok());
    assert!(
        app.dispatch("overlay.test", json!({"kind":"danmaku"}))
            .await
            .is_err()
    );

    // Edits never replace the app-owned token or port.
    let mut edited = first["overlay"]["settings"].clone();
    edited["enabled"] = json!(true);
    edited["title"] = json!("  上分夜  ");
    edited["names"] = json!("none");
    edited["token"] = json!("ffffffffffffffffffffffffffffffff");
    edited["port"] = json!(2000);
    let saved = app
        .dispatch("overlay.save", json!({"settings": edited}))
        .await
        .unwrap();
    assert_eq!(saved["overlay"]["settings"]["title"], "上分夜");
    assert_eq!(saved["overlay"]["settings"]["token"], token.as_str());
    assert_eq!(saved["overlay"]["settings"]["port"], 47823);
    // The host has not supplied fonts yet, so only the switch is saved.
    assert_eq!(saved["overlay"]["running"], false);

    app.lock().unwrap().overlay_settings.port = 0;
    app.start_overlay(Arc::new(|_: &str| None)).await;
    let running = app.snapshot().unwrap();
    assert_eq!(running["overlay"]["running"], true);
    let port = running["overlay"]["port"].as_u64().unwrap();
    assert!(port >= 1024);
    assert_eq!(running["overlay"]["settings"]["port"], port);
    assert_eq!(
        running["overlay"]["url"],
        format!("http://127.0.0.1:{port}/overlay?token={token}")
    );
    app.dispatch("overlay.test", json!({"kind":"super_chat"}))
        .await
        .unwrap();
    assert!(
        app.dispatch("overlay.test", json!({"kind":"<script>"}))
            .await
            .is_err()
    );

    let reset = app
        .dispatch("overlay.token.reset", json!({}))
        .await
        .unwrap();
    let new_token = reset["overlay"]["settings"]["token"].as_str().unwrap();
    assert_ne!(new_token, token);
    assert!(
        reset["overlay"]["url"]
            .as_str()
            .unwrap()
            .ends_with(new_token)
    );

    let mut off = reset["overlay"]["settings"].clone();
    off["enabled"] = json!(false);
    let stopped = app
        .dispatch("overlay.save", json!({"settings": off}))
        .await
        .unwrap();
    assert_eq!(stopped["overlay"]["running"], false);
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let restored = reopened.snapshot().unwrap();
    assert_eq!(restored["overlay"]["settings"]["title"], "上分夜");
    assert_eq!(restored["overlay"]["settings"]["token"], new_token);
}

#[test]
fn overlay_items_follow_switches_and_hide_names_in_the_app() {
    let settings = OverlaySettings::default();
    let read = ProcessedLiveEvent {
        event: LiveEvent::danmaku(1, Some(7), "观众甲", "你好"),
        outcome: LiveEventOutcome::Enqueued { job_id: 3 },
    };
    let item = overlay_item(&read, &settings).unwrap();
    assert_eq!(item["name"], "");
    assert_eq!(item["message"], "你好");
    assert_eq!(item["job_id"], 3);
    assert_eq!(item["viewer"].as_str().unwrap().len(), 16);
    assert!(!item.to_string().contains("观众甲"));
    let mut gift = LiveEvent::danmaku(1, Some(8), "观众乙", "");
    gift.kind = EventKind::Gift;
    gift.gift_name = "小心心".into();
    gift.quantity = 66;
    let gift = ProcessedLiveEvent {
        event: gift,
        outcome: LiveEventOutcome::DisplayOnly,
    };
    let shown = overlay_item(&gift, &settings).unwrap();
    assert_eq!(shown["name"], "观众乙");
    assert_eq!(shown["job_id"], Value::Null);
    let hidden = OverlaySettings {
        names: OverlayNames::None,
        show_danmaku: false,
        ..OverlaySettings::default()
    };
    assert!(overlay_item(&read, &hidden).is_none());
    assert_eq!(overlay_item(&gift, &hidden).unwrap()["name"], "");
    let demo = overlay_demo_item("danmaku", &settings).unwrap();
    assert_eq!(demo["demo"], true);
    assert!(demo.get("job_id").is_none());
}

#[test]
fn entry_speech_does_not_publish_obs_items_or_danmaku_reading_state() {
    let settings = OverlaySettings::default();
    let mut arrival = LiveEvent::danmaku(1, Some(7), "新观众", "");
    arrival.kind = EventKind::Entry;
    arrival.observed_at_ms = 100;
    let entry_result = ProcessedLiveEvent {
        event: arrival.clone(),
        outcome: LiveEventOutcome::Enqueued { job_id: 3 },
    };
    assert!(overlay_item(&entry_result, &settings).is_none());
    let reading = SpeechJob {
        id: 3,
        origin: JobOrigin::Live,
        preview: RulePreview {
            event: arrival,
            filtered_reason: None,
            final_text: "欢迎新观众进入直播间".into(),
            parts: Vec::new(),
            voice: None,
            default_voice: None,
            voice_from_binding: false,
            pending_legacy_binding: false,
        },
        prepared: None,
    };
    assert!(overlay_reading_job(Some(reading), 100).is_none());
    let mut chat = LiveEvent::danmaku(1, Some(7), "新观众", "真正的弹幕");
    chat.observed_at_ms = 101;
    let results = [
        entry_result,
        ProcessedLiveEvent {
            event: chat,
            outcome: LiveEventOutcome::Enqueued { job_id: 4 },
        },
    ];
    let hub = OverlayHub::new();
    publish_overlay_results(
        &hub,
        &settings,
        &mut OverlayCursor::default(),
        &results,
        102,
        (0, 0),
        Some(3),
    );
    let replay = hub.replay_snapshot();
    let items = replay["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "danmaku");
    assert_eq!(items[0]["message"], "真正的弹幕");
    assert_eq!(items[0]["job_id"], 4);
    assert!(replay["reading"].is_null());
}

#[test]
fn overlay_card_initial_replay_ignores_entries_when_selecting_three_visible_results() {
    let result = |kind, text: &str, at| {
        let mut event = LiveEvent::danmaku(1, Some(7), "观众", text);
        event.kind = kind;
        event.observed_at_ms = at;
        ProcessedLiveEvent {
            event,
            outcome: LiveEventOutcome::DisplayOnly,
        }
    };
    let mut results = vec![
        result(EventKind::Danmaku, "旧弹幕", 1_000),
        result(EventKind::Danmaku, "一", 50_000),
        result(EventKind::Danmaku, "二", 51_000),
        result(EventKind::Danmaku, "三", 52_000),
        result(EventKind::SuperChat, "新醒目留言", 53_000),
    ];
    results.extend((0..20).map(|index| result(EventKind::Entry, "进入直播间", 54_000 + index)));
    assert_eq!(overlay_feed_start(&results, None, 60_000, 14_000, false), 2);
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"card"}));
    publish_overlay_results(
        &hub,
        &OverlaySettings {
            style: OverlayStyle::Card,
            ..Default::default()
        },
        &mut OverlayCursor::default(),
        &results,
        60_000,
        (0, 0),
        None,
    );
    let replay = hub.replay_snapshot();
    let items = replay["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(
        items
            .iter()
            .map(|item| item["message"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["二", "三", "新醒目留言"]
    );
    assert_eq!(items[2]["kind"], "super_chat");
    assert!(items.iter().all(|item| item["kind"] != "entry"));
}

#[test]
fn overlay_spine_initial_replay_entries_do_not_displace_history_or_fresh_super_chat() {
    let result = |kind, text: String, at| {
        let mut event = LiveEvent::danmaku(1, Some(7), "观众", &text);
        event.kind = kind;
        event.observed_at_ms = at;
        ProcessedLiveEvent {
            event,
            outcome: LiveEventOutcome::DisplayOnly,
        }
    };
    let mut results: Vec<_> = (1..=20)
        .map(|index| result(EventKind::Danmaku, format!("弹幕{index}"), index))
        .collect();
    results.push(result(EventKind::SuperChat, "已过期".into(), 30));
    results.extend((1..=14).map(|index| {
        result(
            EventKind::SuperChat,
            format!("醒目留言{index}"),
            599_000 + index,
        )
    }));
    results.extend(
        (0..20).map(|index| result(EventKind::Entry, "进入直播间".into(), 599_100 + index)),
    );
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"spine"}));
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut OverlayCursor::default(),
        &results,
        600_000,
        (0, 0),
        None,
    );
    let replay = hub.replay_snapshot();
    let items = replay["items"].as_array().unwrap();
    let chat: Vec<_> = items
        .iter()
        .filter(|item| item["kind"] == "danmaku")
        .collect();
    let super_chat: Vec<_> = items
        .iter()
        .filter(|item| item["kind"] == "super_chat")
        .collect();
    assert_eq!(chat.len(), crate::overlay::SPINE_REPLAY_ITEMS);
    assert_eq!(chat[0]["message"], "弹幕9");
    assert_eq!(chat.last().unwrap()["message"], "弹幕20");
    assert_eq!(super_chat.len(), crate::overlay::REPLAY_ITEMS);
    assert_eq!(super_chat[0]["message"], "醒目留言3");
    assert_eq!(super_chat.last().unwrap()["message"], "醒目留言14");
    assert_eq!(items.len(), chat.len() + super_chat.len());
}

#[test]
fn overlay_feed_sends_each_result_once_and_replays_only_fresh_chat() {
    let result = |text: &str, at: u64| {
        let mut event = LiveEvent::danmaku(1, Some(9), "观众", text);
        event.observed_at_ms = at;
        ProcessedLiveEvent {
            event,
            outcome: LiveEventOutcome::DisplayOnly,
        }
    };
    let results = vec![
        result("一", 1_000),
        result("二", 50_000),
        result("三", 55_000),
        result("四", 58_000),
        result("五", 59_000),
    ];
    // A page connecting at 60 s with 14 s linger sees at most three fresh lines.
    assert_eq!(overlay_feed_start(&results, None, 60_000, 14_000, false), 2);
    assert_eq!(
        overlay_feed_start(&results, None, 600_000, 14_000, false),
        5
    );
    assert_eq!(
        overlay_feed_start(&results, Some(None), 60_000, 14_000, false),
        0
    );
    assert_eq!(
        overlay_feed_start(&results, Some(Some(&results[2])), 60_000, 14_000, false),
        3
    );
    assert_eq!(
        overlay_feed_start(&results, Some(Some(&results[4])), 60_000, 14_000, false),
        5
    );
    // The last sent line scrolled out of the bounded list: resume by time.
    let gone = result("零", 52_000);
    assert_eq!(
        overlay_feed_start(&results, Some(Some(&gone)), 60_000, 14_000, false),
        2
    );
}

#[test]
fn overlay_spine_feed_keeps_idle_history_bounded_and_deduplicated() {
    let hub = OverlayHub::new();
    let settings = OverlaySettings::default();
    let results: Vec<_> = (1..=20)
        .map(|index| {
            let mut event = LiveEvent::danmaku(8, Some(9), "观众", &index.to_string());
            event.observed_at_ms = index;
            ProcessedLiveEvent {
                event,
                outcome: LiveEventOutcome::DisplayOnly,
            }
        })
        .collect();
    let mut cursor = OverlayCursor::default();
    publish_overlay_results(
        &hub,
        &settings,
        &mut cursor,
        &results,
        600_000,
        (0, 0),
        None,
    );
    let initial = hub.replay_snapshot();
    assert_eq!(
        initial["items"].as_array().unwrap().len(),
        crate::overlay::REPLAY_ITEMS
    );
    assert_eq!(initial["items"][0]["message"], "9");
    cursor.primed = true;
    publish_overlay_results(
        &hub,
        &settings,
        &mut cursor,
        &results,
        900_000,
        (0, 0),
        None,
    );
    assert_eq!(hub.replay_snapshot(), initial);
    let card = OverlaySettings {
        style: OverlayStyle::Card,
        ..settings
    };
    let card_hub = OverlayHub::new();
    publish_overlay_results(
        &card_hub,
        &card,
        &mut OverlayCursor::default(),
        &results,
        600_000,
        (0, 0),
        None,
    );
    assert!(
        card_hub.replay_snapshot()["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn overlay_new_session_feed_never_reimports_packets_before_clear() {
    let hub = OverlayHub::new();
    hub.publish_item(json!({"kind":"danmaku","message":"旧场"}));
    hub.clear_items();
    let (session, cutoff) = hub.replay_boundary();
    let result = |message: &str, at: u64| {
        let mut event = LiveEvent::danmaku(8, Some(9), "观众", message);
        event.observed_at_ms = at;
        ProcessedLiveEvent {
            event,
            outcome: LiveEventOutcome::DisplayOnly,
        }
    };
    let results = [result("旧包", cutoff - 1), result("新包", cutoff + 1)];
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut OverlayCursor::default(),
        &results,
        cutoff + 100_000,
        (session, cutoff),
        None,
    );
    let hello = hub.replay_snapshot();
    assert_eq!(hello["session"], session);
    assert_eq!(hello["items"].as_array().unwrap().len(), 1);
    assert_eq!(hello["items"][0]["message"], "新包");
}

#[test]
fn overlay_spine_initial_feed_does_not_skip_normal_rows_before_sc_burst() {
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"spine"}));
    let results: Vec<_> = (1..=30)
        .map(|index| {
            let mut event = LiveEvent::danmaku(8, Some(9), "观众", &index.to_string());
            event.observed_at_ms = index;
            if index > 5 {
                event.kind = EventKind::SuperChat;
                event.price_yuan = 30.0;
                if index > 18 {
                    event.observed_at_ms = 599_999;
                }
            }
            ProcessedLiveEvent {
                event,
                outcome: LiveEventOutcome::DisplayOnly,
            }
        })
        .collect();
    assert_eq!(overlay_feed_start(&results, None, 600_000, 14_000, true), 0);
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut OverlayCursor::default(),
        &results,
        600_000,
        (0, 0),
        None,
    );
    let hello = hub.replay_snapshot();
    let items = hello["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .filter(|item| item["kind"] == "danmaku")
            .count(),
        5
    );
    assert_eq!(
        items
            .iter()
            .filter(|item| item["kind"] == "super_chat")
            .count(),
        crate::overlay::REPLAY_ITEMS
    );
    assert_eq!(
        overlay_feed_start(&results, None, 600_000, 14_000, false),
        results.len() - 3
    );
}

#[test]
fn overlay_spine_initial_feed_retains_an_older_current_read_beyond_normal_window() {
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"spine"}));
    let results: Vec<_> = (1..=30)
        .map(|index| {
            let mut event = LiveEvent::danmaku(8, Some(9), "观众", &index.to_string());
            event.observed_at_ms = index;
            ProcessedLiveEvent {
                event,
                outcome: if index == 1 {
                    LiveEventOutcome::Enqueued { job_id: 7 }
                } else {
                    LiveEventOutcome::DisplayOnly
                },
            }
        })
        .collect();
    let mut cursor = OverlayCursor::default();
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut cursor,
        &results,
        600_000,
        (0, 0),
        Some(7),
    );
    hub.set_session_reading(json!({"job_id":7}), 0);
    let hello = hub.replay_snapshot();
    assert_eq!(
        hello["items"].as_array().unwrap().len(),
        crate::overlay::SPINE_REPLAY_ITEMS + 1
    );
    assert_eq!(hello["items"][0]["job_id"], 7);
    assert_eq!(hello["reading"]["job_id"], 7);
    cursor.primed = true;
    for _ in 0..3 {
        publish_overlay_results(
            &hub,
            &OverlaySettings::default(),
            &mut cursor,
            &results,
            900_000,
            (0, 0),
            Some(7),
        );
        assert_eq!(hub.replay_snapshot(), hello);
    }
}

#[test]
fn overlay_spine_initial_read_does_not_restore_expired_super_chat() {
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"spine"}));
    let mut event = LiveEvent::danmaku(8, Some(9), "观众", "过期SC");
    event.kind = EventKind::SuperChat;
    event.observed_at_ms = 1;
    let results = [ProcessedLiveEvent {
        event,
        outcome: LiveEventOutcome::Enqueued { job_id: 7 },
    }];
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut OverlayCursor::default(),
        &results,
        600_000,
        (0, 0),
        Some(7),
    );
    assert!(
        hub.replay_snapshot()["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn overlay_new_session_rejects_previous_stream_audio_still_playing_locally() {
    let job = |at, origin| {
        let mut event = LiveEvent::danmaku(8, Some(9), "观众", "播报");
        event.observed_at_ms = at;
        SpeechJob {
            id: 7,
            origin,
            preview: RulePreview {
                event,
                filtered_reason: None,
                final_text: "播报".into(),
                parts: Vec::new(),
                voice: None,
                default_voice: None,
                voice_from_binding: false,
                pending_legacy_binding: false,
            },
            prepared: None,
        }
    };
    assert!(overlay_reading_job(Some(job(99, JobOrigin::Live)), 100).is_none());
    assert!(overlay_reading_job(Some(job(100, JobOrigin::Live)), 100).is_some());
    assert!(overlay_reading_job(Some(job(101, JobOrigin::Audition)), 100).is_none());
}

#[test]
fn overlay_current_new_row_is_published_once_on_initial_and_incremental_tick() {
    let hub = OverlayHub::new();
    hub.set_config(json!({"style":"spine"}));
    let result = |job_id, at| {
        let mut event = LiveEvent::danmaku(8, Some(9), "观众", "新播报");
        event.observed_at_ms = at;
        ProcessedLiveEvent {
            event,
            outcome: LiveEventOutcome::Enqueued { job_id },
        }
    };
    let mut results = vec![result(7, 1)];
    let mut cursor = OverlayCursor::default();
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut cursor,
        &results,
        60_000,
        (0, 0),
        Some(7),
    );
    hub.set_session_reading(json!({"job_id":7}), 0);
    assert_eq!(hub.replay_snapshot()["items"].as_array().unwrap().len(), 1);
    assert_eq!(hub.replay_snapshot()["items"][0]["seq"], 1);
    cursor.primed = true;
    results.push(result(8, 2));
    publish_overlay_results(
        &hub,
        &OverlaySettings::default(),
        &mut cursor,
        &results,
        60_001,
        (0, 0),
        Some(8),
    );
    hub.set_session_reading(json!({"job_id":8}), 0);
    let hello = hub.replay_snapshot();
    assert_eq!(hello["items"].as_array().unwrap().len(), 2);
    assert_eq!(hello["items"][1]["seq"], 2);
    for _ in 0..3 {
        publish_overlay_results(
            &hub,
            &OverlaySettings::default(),
            &mut cursor,
            &results,
            90_000,
            (0, 0),
            Some(8),
        );
        assert_eq!(hub.replay_snapshot(), hello);
    }
}

#[tokio::test]
async fn overlay_enabled_server_keeps_feeding_without_clients_and_stop_clears_synchronously() {
    let (_directory, app) = isolated(true);
    {
        let mut state = app.lock().unwrap();
        state.overlay_settings.enabled = true;
        state.overlay_settings.port = 0;
    }
    app.start_overlay(Arc::new(|_: &str| None)).await;
    let hub = app.lock().unwrap().overlay_hub.clone();
    assert!(!hub.has_clients());
    let mut cursor = OverlayCursor::default();
    app.overlay_tick(&mut cursor).unwrap();
    assert!(cursor.primed);
    assert_eq!(hub.replay_snapshot()["status"]["connection"], "stopped");
    hub.publish_item(json!({"kind":"danmaku","message":"旧接收会话"}));
    hub.set_reading(json!({"job_id":7}));
    let before = hub.replay_boundary().0;
    app.stop(false).await.unwrap();
    assert_eq!(hub.replay_boundary().0, before + 1);
    assert_eq!(hub.replay_snapshot()["items"], json!([]));
    assert!(hub.replay_snapshot()["reading"].is_null());
    app.overlay_tick(&mut cursor).unwrap();
    assert_eq!(hub.replay_boundary().0, before + 1);
}

#[tokio::test]
async fn shutdown_is_terminal_for_late_services_commands_and_overlay_feed() {
    let (_directory, app) = isolated(false);
    let feed = tokio::spawn({
        let app = app.clone();
        async move { app.run_overlay_feed().await }
    });
    let token = app.shutdown_token().unwrap();
    app.shutdown().await;
    assert!(token.is_cancelled());
    tokio::time::timeout(Duration::from_millis(500), feed)
        .await
        .unwrap()
        .unwrap();
    let before = app.lock().unwrap().local_services.gpt_sovits.generation;
    app.ensure_local_service(Kind::GptSovits, "http://127.0.0.1:1", false, None)
        .await;
    assert_eq!(
        app.lock().unwrap().local_services.gpt_sovits.generation,
        before
    );
    assert!(
        app.dispatch("local_services.start", json!({"provider":"gpt_sovits"}))
            .await
            .unwrap_err()
            .contains("退出")
    );
    assert!(app.lock().unwrap().overlay_server.is_none());
    {
        let mut state = app.lock().unwrap();
        state.resume_live_after_default_device_change = true;
        state.default_device_resume_epoch = state.explicit_stop_epoch;
        assert!(state.ensure_audio().is_err());
    }
    app.reconcile_default_output().await;
    assert!(app.lock().unwrap().audio.is_none());
    assert!(app.lock().unwrap().scheduler.is_none());
    app.shutdown().await;
}

// Explicitly invoked by test-owned-service-lifecycle.ps1; never personal data.
#[test]
fn prepare_isolated_native_lifecycle_fixture() {
    let Some(root) = std::env::var_os("DANMAKUVOICE_NATIVE_LIFECYCLE_DIR") else {
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.is_absolute() && root.join("fixture-owned.txt").is_file());
    let data = root.join("data");
    assert!(!data.exists(), "never overwrite an existing data directory");
    let app = Application::new(data, true).unwrap();
    let port: u16 = std::env::var("DANMAKUVOICE_NATIVE_LIFECYCLE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let overlay_port: u16 = std::env::var("DANMAKUVOICE_NATIVE_OVERLAY_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let mut state = app.lock().unwrap();
    state
        .store
        .save_connection(&ServiceConnection {
            id: "fixture-gpt".into(),
            name: "Isolated local fixture".into(),
            settings: ConnectionSettings::GptSovits {
                endpoint: format!("http://127.0.0.1:{port}"),
                timeout_secs: 5,
            },
            has_credential: false,
        })
        .unwrap();
    let preset: VoicePreset = serde_json::from_value(json!({"id":"fixture-voice","name":"Fixture voice","connection_id":"fixture-gpt","provider":"gpt_sovits","voice_id":"fixture","speed":1,"volume":1,"sovits":null})).unwrap();
    state.store.save_preset(&preset).unwrap();
    let mut rules = state.store.load_rules().unwrap();
    rules.default_preset_id = Some("fixture-voice".into());
    state.store.save_rules(&rules).unwrap();
    state.local_services.gpt_sovits.directory = Some(root.join("service"));
    state.save_desktop_paths().unwrap();
    let mut overlay = state.overlay_settings.clone();
    overlay.enabled = true;
    overlay.port = overlay_port;
    state.store.save_overlay_settings(&overlay).unwrap();
    assert!(state.store.load_bili_session().unwrap().is_none());
    assert!(!state.prefs.onboarding_done);
}

#[test]
fn failed_default_repair_rolls_back_save_and_import_before_safe_retry() {
    with_clean_application_profiles(
        failed_default_repair_rolls_back_save_and_import_before_safe_retry_in_profile,
    );
}

async fn failed_default_repair_rolls_back_save_and_import_before_safe_retry_in_profile(
    profiles: &ApplicationTestProfiles,
) {
    for action in ["presets.save", "dots.voice.save", "migration.apply"] {
        let (directory, app) = profiles.isolated(true);
        if action != "migration.apply" {
            app.dispatch("connections.save", json!({"connection":{"id":"dots","name":"Fixture","settings":{"provider":"dots","endpoint":"http://127.0.0.1:1","timeout_secs":30},"has_credential":false}})).await.unwrap();
        }
        let preset = json!({"id":"","name":"Fixture","connection_id":"dots","provider":"dots","voice_id":"fixture.wav","speed":1,"volume":1,"sovits":null});
        let payload = match action {
            "presets.save" => json!({"preset":preset}),
            "dots.voice.save" => {
                let audio = directory.path().join("fixture.wav");
                std::fs::write(&audio, b"RIFF test only, never played").unwrap();
                json!({"preset":preset,"make_preferred":false,"profile":{"connection_id":"dots","role":{"kind":"dots","role":"fixture.wav"},"audio_path":audio,"reference_text":"fixture","reference_language":"","text_language":"","text_free":false}})
            }
            _ => {
                let source = directory.path().join("legacy.json");
                std::fs::write(
                    &source,
                    r#"{"DotsTTSService":{"ApiUrl":"http://127.0.0.1:1","Voice":"fixture.wav"}}"#,
                )
                .unwrap();
                app.dispatch("migration.preview", json!({"path":source}))
                    .await
                    .unwrap();
                json!({"confirmed":true,"options":{"import_connections":true,"import_rules":false}})
            }
        };
        let sql =
            rusqlite::Connection::open(directory.path().join("danmakuvoice.sqlite3")).unwrap();
        sql.execute_batch("CREATE TRIGGER reject_rules BEFORE INSERT ON settings WHEN NEW.key='rules' BEGIN SELECT RAISE(ABORT,'injected rules failure'); END;").unwrap();
        for _ in 0..2 {
            assert!(
                app.dispatch(action, payload.clone())
                    .await
                    .unwrap_err()
                    .contains("DV-S02"),
                "{action}"
            );
            assert!(
                app.lock().unwrap().store.presets().unwrap().is_empty(),
                "{action}"
            );
            assert!(
                app.lock()
                    .unwrap()
                    .store
                    .reference_profiles("dots")
                    .unwrap()
                    .is_empty(),
                "{action}"
            );
            if action == "migration.apply" {
                assert!(app.lock().unwrap().store.connections().unwrap().is_empty());
                assert!(app.lock().unwrap().migration.is_some());
            }
        }
        sql.execute_batch("DROP TRIGGER reject_rules").unwrap();
        app.dispatch(action, payload.clone()).await.unwrap();
        let state = app.lock().unwrap();
        let saved = state.store.presets().unwrap();
        assert_eq!(saved.len(), 1, "{action}");
        assert_eq!(
            state
                .store
                .load_rules()
                .unwrap()
                .default_preset_id
                .as_deref(),
            Some(saved[0].id.as_str())
        );
        if action == "migration.apply" {
            assert!(state.migration.is_none());
        }
    }
}

#[tokio::test]
async fn full_live_history_ipc_is_read_only_and_rejects_stale_room_cursors() {
    let (_directory, app) = isolated(true);
    app.lock().unwrap().live_history.begin_room(999);
    let before = app.snapshot().unwrap();
    let session = before["live_history"]["session_id"].as_str().unwrap();
    let page = app
        .dispatch(
            "live.history",
            json!({"session_id":session,"limit":3,"viewer":"uid:501"}),
        )
        .await
        .unwrap();
    assert_eq!(page["config_revision"], before["config_revision"]);
    assert_eq!(page["result"]["messages"], 0);
    assert_eq!(page["result"]["viewer_messages"], 0);
    assert_eq!(page["result"]["items"], json!([]));
    assert!(
        app.dispatch("live.history", json!({"session_id":session,"before":-1}))
            .await
            .is_err()
    );
    assert!(
        app.dispatch("live.history", json!({"session_id":session,"before":"2"}))
            .await
            .is_err()
    );
    app.lock().unwrap().live_history.begin_room(1000);
    assert!(
        app.dispatch("live.history", json!({"session_id":session}))
            .await
            .is_err()
    );
    assert_eq!(app.snapshot().unwrap()["live_history"]["room_id"], 1000);
}

#[test]
fn lake_existing_account_migrates_retired_console_switch_without_broadcast_actions() {
    let (directory, app) = isolated(true);
    install_profile_session(&app);
    {
        let mut state = app.lock().unwrap();
        state.prefs.broadcast_console = false;
        state.save_preferences().unwrap();
    }
    drop(app);
    let reopened = Application::new(directory.path().to_owned(), true).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!(snapshot["preferences"]["broadcast_console"], true);
    assert_eq!(snapshot["account"]["user_id"], 42);
    assert!(snapshot["broadcast"]["room"].is_null());
    assert_eq!(snapshot["broadcast"]["busy"], false);
    assert_eq!(snapshot["obs"]["settings"]["enabled"], false);
    assert!(
        reopened
            .lock()
            .unwrap()
            .store
            .load_desktop_preferences()
            .unwrap()
            .broadcast_console
    );
}

#[test]
fn unreadable_saved_bili_session_surfaces_startup_status_error() {
    let directory = tempfile::tempdir().unwrap();
    {
        let _store = DataStore::open(directory.path()).unwrap();
        let sql =
            rusqlite::Connection::open(directory.path().join("danmakuvoice.sqlite3")).unwrap();
        sql.execute(
            "INSERT INTO protected_secrets(key,protected_value) VALUES('bilibili',?1)",
            rusqlite::params![b"not-valid-dpapi".as_slice()],
        )
        .unwrap();
    }
    let app = Application::new(directory.path().to_owned(), true).unwrap();
    let snapshot = app.snapshot().unwrap();
    assert!(snapshot["account"]["user_id"].is_null());
    assert_eq!(snapshot["status"]["error"], true);
    let message = snapshot["status"]["message"].as_str().unwrap();
    assert!(
        message.contains("无法读取") && message.contains("DV-K04"),
        "{message}"
    );
}

#[tokio::test]
async fn doubao_resume_command_succeeds_and_snapshot_exposes_pause_reason() {
    let (_directory, app) = isolated(true);
    let snapshot = app.snapshot().unwrap();
    assert!(snapshot["doubao_pause_reason"].is_null());
    let next = app.dispatch("doubao.resume", json!({})).await.unwrap();
    assert!(next["doubao_pause_reason"].is_null());
}

#[test]
fn retired_doubao_web_attempt_cannot_replace_cancelled_or_newer_feedback() {
    let (_dir, app) = isolated(false);
    let before = app.snapshot().unwrap()["connections"].clone();
    let (first, _, _) = app.begin_doubao_web_login(None).unwrap();
    assert!(app.cancel_doubao_web_login(Some(first)));
    app.fail_doubao_web_login(first, "late failure".into());
    assert_eq!(
        app.snapshot().unwrap()["doubao_web_login"]["status"],
        "cancelled"
    );
    let (retry, _, _) = app.begin_doubao_web_login(None).unwrap();
    assert!(!app.cancel_doubao_web_login(Some(first)));
    app.fail_doubao_web_login(first, "old failure".into());
    assert_eq!(
        app.snapshot().unwrap()["doubao_web_login"]["status"],
        "waiting"
    );
    app.fail_doubao_web_login(retry, "fixture window unavailable".into());
    assert_eq!(
        app.snapshot().unwrap()["doubao_web_login"]["status"],
        "failed"
    );
    let (next, _, _) = app.begin_doubao_web_login(None).unwrap();
    app.stop_owned_local_services();
    assert!(
        !app.complete_doubao_web_login(next, b"sessionid=synthetic")
            .unwrap()
    );
    assert_eq!(app.snapshot().unwrap()["connections"], before);
}

#[test]
fn doubao_web_login_lifecycle_saves_cookie_and_updates_snapshot() {
    let (_directory, app) = isolated(false);
    let initial = app.snapshot().unwrap();
    assert_eq!(initial["doubao_web_login"]["active"], false);
    assert_eq!(initial["doubao_web_login"]["status"], "idle");

    let (generation, _cancel, english) = app.begin_doubao_web_login(None).unwrap();
    assert!(!english);
    let waiting = app.snapshot().unwrap();
    assert_eq!(waiting["doubao_web_login"]["active"], true);
    assert_eq!(waiting["doubao_web_login"]["status"], "waiting");

    // Stale generation is ignored.
    assert!(
        !app.complete_doubao_web_login(generation + 1, b"sessionid=stale-123")
            .unwrap()
    );
    // Valid completion saves the encrypted credential and sets the default Doubao voice.
    assert!(
        app.complete_doubao_web_login(generation, b"sessionid=web-login-token; sid_guard=g1")
            .unwrap()
    );
    let done = app.snapshot().unwrap();
    assert_eq!(done["doubao_web_login"]["active"], false);
    assert_eq!(done["doubao_web_login"]["status"], "complete");
    assert!(
        done["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["settings"]["provider"] == "doubao" && c["has_credential"] == true)
    );
    // Cancel after completion does not overwrite complete status.
    assert!(!app.cancel_doubao_web_login(Some(generation)));
}

#[tokio::test]
async fn diagnostics_report_returns_sanitized_summary_without_secrets() {
    let (directory, app) = isolated(true);
    {
        let mut log = diagnostics::DiagnosticLog::open(directory.path()).unwrap();
        log.record(diagnostics::DiagnosticCode::UiActivity, Some(1))
            .unwrap();
        log.record(diagnostics::DiagnosticCode::UiMemoryTarget, Some(0))
            .unwrap();
        log.record(diagnostics::DiagnosticCode::PlaybackFailed, Some(7))
            .unwrap();
    }
    {
        let mut state = app.lock().unwrap();
        state.prefs.master_volume = 0.65;
        state.prefs.muted = true;
        state.status = "豆包扫码登录响应无效：请求校验未通过（2035） [DV-TQ08]".into();
        state.status_error = true;
    }
    let response = app.dispatch("diagnostics.report", json!({})).await.unwrap();
    let text = response["result"]["text"].as_str().unwrap();
    assert!(text.contains("App Version:"));
    assert!(text.contains("Audio: master_volume=65% muted=true effective_volume=0%"));
    assert!(text.contains("[DV-TQ08]"));
    assert!(text.contains("code:2035"));
    assert!(text.contains("Recent Playback:"));
    assert!(text.contains("playback_failed  (7)"));
    assert!(!text.contains("ui_activity"));
    assert!(!text.contains("ui_memory_target"));
    assert!(!text.contains("sessionid"));
    assert!(!text.contains("SESSDATA"));
}

#[test]
fn native_account_diagnostics_show_the_authentication_or_service_pause_without_claiming_offline() {
    use dobao::DoubaoPauseReason::{AccountBlocked, Authentication, RateLimited};

    let parent = tempfile::tempdir().unwrap();
    let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    let dir = profile.app.data_dir().unwrap();
    let before = profile.snapshot_since(None).unwrap();
    assert_eq!(before["network_disabled"], true);
    assert_eq!(before["native_doubao_sign_in"], true);
    let report = profile.diagnostics_report().unwrap();
    assert!(report.contains("Profile Mode: Account"));
    assert!(report.contains("Account Signed In: false"));
    assert!(!report.contains("Network Disabled:"));
    assert!(!report.contains(dir.to_string_lossy().as_ref()));

    {
        let state = profile.app.lock().unwrap();
        for (reason, expired, name) in [
            (None, false, "none"),
            (Some(Authentication), true, "authentication"),
            (Some(AccountBlocked), false, "account_blocked"),
            (Some(RateLimited), false, "rate_limited"),
        ] {
            let report = build_diagnostics_report(&state, || reason);
            assert!(report.contains(&format!("doubao_expired={expired} doubao_pause={name} ")));
        }
    }
    let after = profile.snapshot_since(None).unwrap();
    assert_eq!(after["config_revision"], before["config_revision"]);
    assert_eq!(after["network_disabled"], true);
    assert!(!dir.join("logs/current.jsonl").exists());
}

#[test]
fn native_offline_diagnostics_never_read_the_process_doubao_status() {
    let parent = tempfile::tempdir().unwrap();
    for profile in [
        crate::OfflinePreview::open().unwrap(),
        crate::OfflinePreview::open_saved(Some(parent.path())).unwrap(),
    ] {
        let state = profile.app.lock().unwrap();
        let report =
            build_diagnostics_report(&state, || panic!("offline profile read process pause"));
        assert!(report.contains("Network Disabled: true"));
        assert!(!report.contains("Profile Mode: Account"));
        assert!(report.contains("doubao_expired=false doubao_pause=none "));
        assert!(!state.store.data_dir().join("logs/current.jsonl").exists());
    }
}

#[test]
fn isolated_diagnostics_report_projects_only_status_codes() {
    let preview = crate::OfflinePreview::open().unwrap();
    let dir = preview.app.data_dir().unwrap();
    let mut log = diagnostics::DiagnosticLog::open(&dir).unwrap();
    log.record(diagnostics::DiagnosticCode::PlaybackFailed, Some(7))
        .unwrap();
    drop(log);
    use std::io::Write as _;
    writeln!(
        std::fs::OpenOptions::new()
            .append(true)
            .open(dir.join("logs/current.jsonl"))
            .unwrap(),
        r#"{{"at_unix_ms":1,"code":"private-secret-marker","number":null}}"#
    )
    .unwrap();
    {
        let mut state = preview.app.lock().unwrap();
        state.status =
            "private-viewer-marker private-message-marker cookie=private-secret-marker [DV-TQ08]"
                .into();
        state.status_error = true;
    }
    let before = preview.snapshot_since(None).unwrap();
    let report = preview.diagnostics_report().unwrap();
    assert!(report.contains("Network Disabled: true"));
    assert!(report.contains("Active Error Codes: [DV-TQ08]"));
    assert!(report.contains("playback_failed  (7)"));
    assert!(!report.contains("private-"));
    assert!(!report.contains("cookie="));
    assert_eq!(preview.snapshot_since(None).unwrap(), before);
}

#[tokio::test]
async fn c22_reviewed_profile_clear() {
    let parent = tempfile::tempdir().unwrap();
    let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    let external = parent.path().join("external-original.wav");
    std::fs::write(&external, b"external").unwrap();
    let dir = profile.app.data_dir().unwrap();
    let db = rusqlite::Connection::open(dir.join("danmakuvoice.sqlite3")).unwrap();
    db.execute_batch("INSERT INTO protected_secrets VALUES ('c22',x'434D');")
        .unwrap();
    std::fs::write(dir.join("unknown"), b"keep").unwrap();
    let rev = profile.snapshot_since(None).unwrap()["config_revision"]
        .as_u64()
        .unwrap();
    let count = || {
        db.query_row(
            "SELECT count(*) FROM protected_secrets WHERE key='c22'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert!(
        profile
            .clear_reviewed_profile_with(rev.wrapping_add(1), |_| panic!("stale"))
            .await
            .is_err()
    );
    std::fs::create_dir(dir.join("webview")).unwrap();
    assert!(
        profile
            .clear_reviewed_profile_with(rev, |_| panic!("webview"))
            .await
            .is_err()
    );
    assert_eq!(count(), 1);
    std::fs::remove_dir(dir.join("webview")).unwrap();
    db.execute_batch("CREATE TRIGGER c22_fault BEFORE DELETE ON protected_secrets BEGIN SELECT RAISE(ABORT,'fixture-only'); END;").unwrap();
    assert!(
        profile
            .clear_reviewed_profile_with(rev, |_| panic!("rollback"))
            .await
            .is_err()
    );
    assert_eq!(count(), 1);
    db.execute_batch("DROP TRIGGER c22_fault").unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let managed = dir.join("desktop-paths.json");
        std::fs::write(&managed, b"{}").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&managed)
            .unwrap();
        let error = profile
            .clear_reviewed_profile_with(rev, |_| Err("fake registry unavailable".into()))
            .await
            .unwrap_err();
        assert!(!error.contains(dir.to_str().unwrap()));
        assert_eq!(count(), 0);
        assert!(managed.exists());
        drop(held);
    }
    let rev = profile.snapshot_since(None).unwrap()["config_revision"]
        .as_u64()
        .unwrap();
    assert!(
        profile
            .clear_reviewed_profile_with(rev, |_| Err("fake transaction conflict".into()))
            .await
            .is_err()
    );
    let cleared = std::sync::atomic::AtomicBool::new(false);
    profile
        .clear_reviewed_profile_with(rev, |home| {
            assert_eq!(home, Some(parent.path()));
            cleared.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        })
        .await
        .unwrap();
    assert!(cleared.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(count(), 0);
    assert_eq!(std::fs::read(dir.join("unknown")).unwrap(), b"keep");
    assert_eq!(std::fs::read(external).unwrap(), b"external");
    assert!(!dir.join("desktop-paths.json").exists());
    drop(db);
    drop(profile);
    let reopened = crate::OfflinePreview::open_saved(Some(parent.path())).unwrap();
    assert_eq!(
        reopened.snapshot_since(None).unwrap()["onboarding_done"],
        false
    );
}

#[tokio::test]
async fn c22_temporary_clear_never_probes_startup() {
    let preview = crate::OfflinePreview::open().unwrap();
    let revision = preview.snapshot_since(None).unwrap()["config_revision"]
        .as_u64()
        .unwrap();
    preview
        .clear_reviewed_profile_with(revision, |_| panic!("offline probe"))
        .await
        .unwrap();
}

#[tokio::test]
async fn advanced_reset_rolls_back_rejects_stale_review_and_persists_only_reviewed_fields() {
    let parent = tempfile::tempdir().unwrap();
    let profile = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    let app = &profile.app;
    save_test_voice_on_owned_port(app).await;
    app.dispatch("bindings.save", json!({"id":"bound","binding":{"platform":"bilibili","user_id":77,"preset_id":"voice","enabled":true}})).await.unwrap();
    let source = parent.path().join("bell.wav");
    std::fs::write(&source, b"storage fixture").unwrap();
    let defaults = app.snapshot().unwrap();
    let asset = app
        .lock()
        .unwrap()
        .store
        .import_asset(&source, "bell")
        .unwrap();
    let mut rules = defaults["rules"].clone();
    for value in rules["events"].as_object_mut().unwrap().values_mut() {
        *value = value.as_bool().map_or(json!(88.5), |b| json!(!b));
    }
    for value in rules["templates"].as_object_mut().unwrap().values_mut() {
        *value = json!("fixture {user_name}");
    }
    for (key, from) in [
        ("user_words", "viewer"),
        ("message_words", "word"),
        ("emote_words", "[emote]"),
    ] {
        rules[key] = json!([{"from":from, "to":"reading"}]);
    }
    rules["sounds"] = json!([{"trigger":"bell","asset_id":asset.id}]);
    app.dispatch("rules.save", json!({"rules":rules}))
        .await
        .unwrap();
    let before = app.dispatch("live.save",json!({"room_id":777,"gift_merge":{"enabled":true,"initial_seconds":3.0,"increment_seconds":2.0,"maximum_seconds":12.0}})).await.unwrap();
    let revision = before["config_revision"].as_u64().unwrap();
    let export =
        || -> Value { serde_json::from_slice(&app.configuration_export_bytes().unwrap()).unwrap() };
    let original = export();
    assert!(profile.reset_advanced(revision - 1).await.is_err());
    let db =
        rusqlite::Connection::open(app.data_dir().unwrap().join("danmakuvoice.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_merge BEFORE INSERT ON settings WHEN NEW.key='live' BEGIN SELECT RAISE(ABORT,'injected second write'); END;").unwrap();
    assert!(
        profile
            .reset_advanced(revision)
            .await
            .unwrap_err()
            .contains("injected second write")
    );
    assert_eq!(export(), original);
    assert_eq!(app.snapshot().unwrap()["config_revision"], revision);
    db.execute_batch("DROP TRIGGER fail_merge").unwrap();
    let after = profile.reset_advanced(revision).await.unwrap();
    assert_eq!(after["config_revision"], revision + 1);
    assert!(profile.reset_advanced(revision).await.is_err());
    let mut expected = original;
    expected["rules"]["events"] = defaults["rules"]["events"].clone();
    expected["rules"]["templates"] = defaults["rules"]["templates"].clone();
    expected["rules"]["sounds"] = json!([]);
    expected["live_settings"]["gift_merge"] = defaults["live_settings"]["gift_merge"].clone();
    // Export reads SQLite directly. Repeat after the profile lock and cache are gone.
    assert_eq!(export(), expected);
    drop(profile);
    let reopened = crate::OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    let data: Value =
        serde_json::from_slice(&reopened.app.configuration_export_bytes().unwrap()).unwrap();
    assert_eq!(data, expected);
    let reopened = reopened.app.snapshot().unwrap();
    assert_eq!(reopened["assets"], before["assets"]);
    assert_eq!(reopened["preferences"], before["preferences"]);
}
