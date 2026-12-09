use super::*;
use danmakuvoice_engine::{playback::PreparedPlayback, tts::dobao::voice_catalog};

#[test]
fn c15_catalog_audition() {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let mut db = DataStore::open(&path).unwrap();
    db.save_connection(&ServiceConnection {
        id: "catalog".into(),
        name: "Fixture".into(),
        settings: ConnectionSettings::Doubao { timeout_secs: 30 },
        has_credential: false,
    })
    .unwrap();
    db.set_connection_credential("catalog", b"fictional-c15")
        .unwrap();
    db.save_preset(&VoicePreset {
        id: "saved".into(),
        name: "Saved".into(),
        connection_id: "catalog".into(),
        provider: Provider::Doubao,
        voice_id: voice_catalog()[1].id.clone(),
        speed: 1.2,
        volume: 0.8,
        sovits: None,
    })
    .unwrap();
    let mut rules = db.load_rules().unwrap();
    rules.default_preset_id = Some("saved".into());
    db.save_rules(&rules).unwrap();
    let snapshot = |db: &DataStore| {
        serde_json::json!([
            db.presets().unwrap(),
            db.load_rules().unwrap(),
            db.connections().unwrap()
        ])
    };
    drop(db);
    let mut lake = Lake::with_output(parent.path().into(), false, |writer| {
        AuditionOutput::CatalogFixture(writer, |preview| {
            let selected = preview.voice.as_ref().unwrap();
            assert_eq!(selected.connection_id, "catalog");
            if selected.voice_id == voice_catalog()[0].id {
                assert!(selected.id.starts_with("catalog-"));
            } else if selected.voice_id == voice_catalog()[1].id {
                assert_eq!(selected.id, "saved");
                assert_eq!(selected.speed, 1.2);
            } else {
                return Err("mock rejection".into());
            }
            Ok(PreparedPlayback::output_test().1)
        })
    });
    lake.button("Saved", false);
    lake.button("doubao · Fixture", false);
    for _ in 0..10 {
        lake.frame(vec![]);
    }
    lake.button("添加目录音色", false);
    let before = snapshot(&DataStore::open(&path).unwrap());
    for (index, cancel) in [(0, false), (1, false), (0, true), (2, false)] {
        for _ in 0..10 {
            lake.frame(vec![]);
        }
        if index == 2 {
            lake.button("搜索声音", false);
            lake.frame(vec![Event::Text(voice_catalog()[index].name.clone())]);
        }
        lake.button(&format!("试听 · {}", voice_catalog()[index].name), false);
        if index == 2 {
            assert_eq!(lake.result().unwrap_err(), "mock rejection");
        } else if !cancel {
            assert!(lake.audio().iter().any(|sample| sample.abs() > 0.001));
        } else {
            lake.until(|l| l.pcm.queued_samples() > 0);
            lake.button("取消试听", false);
            assert!(lake.result().unwrap_err().contains("取消"));
            assert_eq!(lake.pcm.queued_samples(), 0);
        }
    }
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    let bridge = lake.app.bridge.as_mut().unwrap();
    let revision = bridge.view.as_ref().unwrap().revision;
    bridge.audition_lake(
        LakeAudition::Catalog {
            connection: "catalog".into(),
            voice: voice_catalog()[0].id.clone(),
        },
        revision.wrapping_sub(1),
    );
    assert!(bridge.lake_cancel.is_some());
    let error = lake.result().unwrap_err();
    assert!(error.contains("Settings changed"), "{error}");
    lake.finish();
    assert_eq!(snapshot(&DataStore::open(&path).unwrap()), before);
}
