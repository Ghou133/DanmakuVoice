use super::catalog_tests::seed_catalog;
use super::*;
use danmakuvoice_engine::{playback::PreparedPlayback, storage::LanguagePreference};

#[test]
fn ordinary_inline_preset_conflict_retry_and_custom_audio() {
    for english in [false, true] {
        for viewport in [vec2(780., 580.), vec2(1040., 740.)] {
            exercise_inline(english, viewport);
        }
    }
}

fn exercise_inline(english: bool, viewport: egui::Vec2) {
    let tr = |zh, en| if english { en } else { zh };
    let parent = tempfile::tempdir().unwrap();
    let path = seed_catalog(parent.path());
    let mut db = DataStore::open(&path).unwrap();
    let mut prefs = db.load_desktop_preferences().unwrap();
    if english {
        prefs.language = LanguagePreference::English;
    }
    db.save_desktop_preferences(&prefs).unwrap();
    drop(db);
    let mut lake = Lake::with_output(parent.path().into(), false, |writer| {
        AuditionOutput::CatalogFixture(writer, |preview| {
            assert_eq!(preview.final_text, "C15 sample");
            let voice = preview.voice.as_ref().unwrap();
            assert_eq!(
                (&*voice.id, &*voice.connection_id, voice.speed, voice.volume),
                ("saved", "catalog", 1.2, 0.8)
            );
            Ok(PreparedPlayback::output_test().1)
        })
    });
    lake.viewport = viewport;
    lake.app.options.account_profile = true;
    let (login, _receiver) = crate::native_login_trial_host::NativeLoginTrialHost::saved();
    lake.app.bridge.as_mut().unwrap().login = Some(login);
    if viewport.x == 780. {
        lake.frame(vec![]);
        lake.click(pos2(viewport.x - 159., 20.));
        lake.frame(vec![]);
        lake.button(tr("声音", "Voices"), true);
    } else {
        lake.button("Saved", false);
        lake.button(tr("管理声音", "Manage voices"), false);
    }
    lake.until(|l| l.app.voice_open && l.app.drawer_page == crate::drawer::Page::Voices);
    lake.frame(vec![]);
    let sample = tr("你好，欢迎来到直播间。", "Hello, welcome to the stream.");
    lake.button(sample, false);
    let modifiers = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    lake.frame(vec![
        Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        },
        Event::Text("C15 sample".into()),
    ]);
    lake.preview_voice(
        tr("试听", "Preview"),
        "Saved",
        if english { 0.5 } else { 0.06 },
    );
    assert!(lake.audio().iter().any(|x| x.abs() > 0.01));
    // A stale displayed snapshot reaches the ordinary controller CAS.
    let bridge = lake.app.bridge.as_mut().unwrap();
    let previous = bridge.view.as_ref().unwrap().clone();
    assert!(bridge.edit_saved_preset(
        "saved",
        danmakuvoice::preview_presets::PresetEdit {
            revision: previous.revision,
            name: "Saved".into(),
            speed: 1.2,
            volume: 0.7,
        }
    ));
    lake.until(|l| !l.app.bridge.as_ref().unwrap().pending);
    lake.app.bridge.as_mut().unwrap().view = Some(previous);
    lake.button("Saved", true);
    assert_eq!(lake.app.editing_preset.as_deref(), Some("saved"));
    // The narrow panel scrolls the expanded editor into view. The inventory
    // entry and the editable name carry the same text. Only click the field
    // in between its own heading and the speed slider.
    for _ in 0..24 {
        lake.frame(vec![]);
    }
    let labels = lake.frame(vec![]);
    let y = |label: &str| {
        labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("missing {label}: {labels:?}"))
            .1
            .y
    };
    let (top, bottom) = (y(tr("名称", "Name")), y(tr("语速", "Speech speed")));
    let field = labels
        .iter()
        .find(|(s, p)| s == "Saved" && p.y > top && p.y < bottom)
        .unwrap_or_else(|| panic!("name field not in view: {labels:?}"))
        .1;
    lake.click(field);
    let names = lake.frame(vec![Event::Text(" edition".into())]);
    assert!(lake.app.voice_editor.unsaved(), "focus failed: {names:?}");
    lake.until(|l| l.app.voice_editor.save_failed());
    let saved = || DataStore::open(&path).unwrap().presets().unwrap().remove(0);
    assert_eq!(saved().name, "Saved");
    assert_eq!(saved().volume, 0.7);
    assert!(
        lake.frame(vec![])
            .iter()
            .any(|(s, _)| s.contains(" edition"))
    );
    // Inject a storage failure on the next, freshly rebased attempt.
    let faults = rusqlite::Connection::open(path.join("danmakuvoice.sqlite3")).unwrap();
    faults
        .execute_batch(
            "CREATE TRIGGER c15_abort BEFORE INSERT ON presets
        BEGIN SELECT RAISE(ABORT, 'injected storage failure'); END;",
        )
        .unwrap();
    lake.scroll_to_button(tr("重试", "Retry"));
    lake.until(|l| l.app.voice_editor.save_failed() && !l.app.voice_editor.saving());
    assert_eq!(saved().name, "Saved");
    assert_eq!(saved().volume, 0.7);
    faults.execute_batch("DROP TRIGGER c15_abort").unwrap();
    lake.scroll_to_button(tr("重试", "Retry"));
    lake.until(|l| !l.app.voice_editor.saving() && !l.app.voice_editor.unsaved());
    let preset = saved();
    assert_eq!(preset.id, "saved");
    assert!(preset.name.contains(" edition"));
    assert_eq!((preset.speed, preset.volume), (1.2, 0.7));
    assert_eq!(
        DataStore::open(&path)
            .unwrap()
            .load_rules()
            .unwrap()
            .default_preset_id
            .as_deref(),
        Some("saved")
    );
    // Click the actual tracks between their captions and numeric readouts.
    for (caption, readout, fraction) in [
        (tr("语速", "Speech speed"), "1.2×", 0.8),
        (tr("音量", "Volume"), "70", 0.3),
    ] {
        let labels = lake.frame(vec![]);
        let point = |name: &str| {
            labels
                .iter()
                .find(|(s, _)| s == name)
                .unwrap_or_else(|| panic!("missing {name}: {labels:?}"))
                .1
        };
        if readout == "70" {
            let unit = point("%");
            let number = point(readout);
            assert!((unit.y - number.y).abs() < 2. && (3.0..23.0).contains(&(unit.x - number.x)));
        }
        lake.click(point(caption).lerp(point(readout), fraction));
    }
    lake.until(|l| !l.app.voice_editor.saving() && !l.app.voice_editor.unsaved());
    let tuned = saved();
    assert!(tuned.speed > 1.2 && tuned.volume < 0.7);
    assert_eq!(tuned.name, preset.name);
    assert_eq!(tuned.voice_id, preset.voice_id);

    // Return through Settings to the ordinary room/account entry. The login
    // host has no transport worker attached, so it can present but cannot dial.
    let panel = danmaku_native_scene::panel_rect(
        lake.ctx.content_rect(),
        danmaku_native_scene::Panel::Settings,
    );
    let back = panel.min + vec2(35., 41.);
    // Back during the debounce waits for the final name to reach SQLite.
    lake.button(&preset.name, true);
    lake.frame(vec![Event::Text(" flush".into())]);
    lake.click(back);
    lake.until(|l| l.app.editing_preset.is_none());
    assert!(saved().name.contains(" flush"));
    lake.click(back);
    lake.frame(vec![]);
    lake.button(tr("直播间", "Live room"), true);
    lake.button(tr("扫码登录", "Scan to sign in"), false);
    assert!(lake.app.bridge.as_ref().unwrap().room_qr.is_some());
    lake.finish();
}

#[test]
fn ordinary_provider_reference_layout() {
    for en in [false, true] {
        for viewport in [vec2(780., 580.), vec2(1040., 740.)] {
            provider_layout(en, viewport);
        }
    }
}

fn provider_layout(en: bool, viewport: egui::Vec2) {
    let parent = tempfile::tempdir().unwrap();
    let path = seed_catalog(parent.path());
    let tr = |a, b| if en { b } else { a };
    let mut db = DataStore::open(&path).unwrap();
    let mut prefs = db.load_desktop_preferences().unwrap();
    if en {
        prefs.language = danmakuvoice_engine::storage::LanguagePreference::English;
    }
    db.save_desktop_preferences(&prefs).unwrap();
    drop(db);
    let mut lake = Lake::with_output(parent.path().into(), false, |writer| {
        AuditionOutput::CatalogFixture(writer, |_| Ok(PreparedPlayback::output_test().1))
    });
    lake.viewport = viewport;
    lake.app.options.day = true;
    lake.app.options.account_profile = true;
    lake.frame(vec![]);
    lake.button("Saved", false);
    lake.button(tr("添加声音", "Add a voice"), true);
    lake.button("Fish Audio", false);
    assert!(
        lake.frame(vec![])
            .iter()
            .any(|(s, _)| s == tr("API 密钥", "API key"))
    );
    assert!(lake.app.bridge.as_ref().unwrap().fish.is_some());
    lake.button("dots.tts", false);
    lake.button(tr("添加 dots.tts 连接", "Add dots.tts connection"), false);
    lake.until(|l| !l.app.bridge.as_ref().unwrap().pending);
    lake.button(tr("添加 dots.tts 音色", "Add dots.tts voice"), false);
    assert!(
        lake.frame(vec![])
            .iter()
            .any(|(s, _)| s == tr("选择参考录音", "Choose reference audio"))
    );
    let layout = lake.frame(vec![]);
    let y = |label: &str| layout.iter().find(|(s, _)| s == label).unwrap().1.y;
    assert!(y("dots.tts") < y(tr("选择参考录音", "Choose reference audio")));
    assert!(y(tr("参考文本（可选）", "Reference transcript (optional)")) < y(tr("名字", "Name")));
    lake.button("GPT-SoVITS", false);
    lake.button(
        tr("添加 GPT-SoVITS 连接", "Add GPT-SoVITS connection"),
        false,
    );
    lake.until(|l| !l.app.bridge.as_ref().unwrap().pending);
    let root = parent.path().join("model-fixture");
    for file in [
        "api_v2.py",
        "runtime/python.exe",
        "GPT_SoVITS/configs/tts_infer.yaml",
        "GPT_weights/Star.ckpt",
        "SoVITS_weights/Star.pth",
        "GPT_weights/Amber.ckpt",
        "SoVITS_weights/Amber.pth",
    ] {
        let p = root.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"fixture").unwrap();
    }
    let b = lake.app.bridge.as_mut().unwrap();
    b.choose_local_directory(
        b.view.as_ref().unwrap().revision,
        danmakuvoice::preview_presets::LocalServiceKind::GptSovits,
        || Ok(Some(root)),
    );
    lake.until(|l| !l.app.bridge.as_ref().unwrap().pending);
    lake.button(
        tr("查看 GPT-SoVITS 模型", "Browse GPT-SoVITS models"),
        false,
    );
    lake.until(|l| !l.app.bridge.as_ref().unwrap().pending);
    lake.button("Star · v1", false);
    lake.until(|l| l.app.model_form.is_some());
    let layout = lake.frame(vec![]);
    let y = |label: &str| layout.iter().find(|(s, _)| s == label).unwrap().1.y;
    assert!(y("GPT-SoVITS") < y("Amber · v1"));
    assert!(y("Amber · v1") < y("Star · v1"));
    assert!(y("Star · v1") < y(tr("选择参考录音", "Choose reference audio")));
    assert!(y(tr("参考文本", "Reference text")) < y(tr("不用参考文本", "No reference text")));
    assert!(y(tr("不用参考文本", "No reference text")) < y(tr("名字", "Name")));
    lake.finish();
}
