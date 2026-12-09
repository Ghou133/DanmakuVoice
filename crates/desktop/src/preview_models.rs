//! Read the model inventory from the selected installation without running the service.
use super::{Controller, Provider, display};
use crate::OfflinePreview;
pub use danmakuvoice_engine::voice_library::{ModelIssueKind, ModelPair, ModelScan};
use danmakuvoice_engine::{
    model::{SovitsModelSelection, SovitsVoiceSettings, VoicePreset},
    voice_library::{ReferenceProfile, ReferenceRole},
};
use std::path::PathBuf;

fn check_revision(state: &Controller, revision: u64) -> Result<(), String> {
    if !state.network_disabled || !state.isolated_preview || state.shutdown.is_cancelled() {
        return Err("当前无法读取隔离模型目录".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("服务设置已更新，请重新扫描".into());
    }
    Ok(())
}

fn model_directory(state: &Controller, revision: u64, connection: &str) -> Result<PathBuf, String> {
    check_revision(state, revision)?;
    if !state
        .store
        .connections()
        .map_err(display)?
        .iter()
        .any(|c| c.id == connection && c.settings.provider() == Provider::GptSovits)
    {
        return Err("未找到 GPT-SoVITS 连接".into());
    }
    state
        .local_services
        .gpt_sovits
        .directory
        .clone()
        .ok_or_else(|| "请先选择 GPT-SoVITS 安装目录".into())
}
impl OfflinePreview {
    pub fn scan_models(&self, revision: u64, connection: &str) -> Result<ModelScan, String> {
        let root = model_directory(&*self.app.lock()?, revision, connection)?;
        let scan = super::scan_sovits_models(&root).map_err(display)?;
        if model_directory(&*self.app.lock()?, revision, connection)? != root {
            return Err("服务目录已更新，请重新扫描".into());
        }
        Ok(scan)
    }
}

/// A form is bound to a scanned pair, connection, and configuration revision.
#[derive(Clone, Debug)]
pub struct ModelVoice {
    revision: u64,
    connection: String,
    target: VoiceTarget,
    original: Option<ReferenceProfile>,
    pub name: String,
    pub audio: PathBuf,
    pub text: String,
    pub text_free: bool,
    pub reference_language: String,
    pub text_language: String,
}

#[derive(Clone, Debug)]
enum VoiceTarget {
    New(ModelPair),
    Saved { id: String, role: ReferenceRole },
}

impl ModelVoice {
    pub fn model_pair(&self) -> Option<&ModelPair> {
        match &self.target {
            VoiceTarget::New(pair) => Some(pair),
            VoiceTarget::Saved { .. } => None,
        }
    }

    pub fn saved_id(&self) -> Option<&str> {
        match &self.target {
            VoiceTarget::Saved { id, .. } => Some(id),
            VoiceTarget::New(_) => None,
        }
    }
    pub fn has_reference_changes(&self) -> bool {
        self.original.as_ref().is_none_or(|p| {
            std::path::Path::new(&p.audio_path) != self.audio
                || p.reference_text != self.text.trim()
                || p.text_free != self.text_free
                || p.reference_language != self.reference_language
                || p.text_language != self.text_language
        })
    }
    fn read(
        state: &Controller,
        revision: u64,
        connection: &str,
        target: VoiceTarget,
        role: &ReferenceRole,
        name: String,
    ) -> Result<Self, String> {
        let original = state
            .store
            .reference_profile(connection, role)
            .map_err(display)?;
        let prior = original.as_ref();
        Ok(Self {
            revision,
            connection: connection.into(),
            name,
            target,
            audio: prior.map_or_else(PathBuf::new, |p| PathBuf::from(&p.audio_path)),
            text: prior.map_or_else(String::new, |p| p.reference_text.clone()),
            text_free: prior.is_some_and(|p| p.text_free),
            reference_language: prior
                .map_or("auto", |p| p.reference_language.as_str())
                .into(),
            text_language: prior.map_or("auto", |p| p.text_language.as_str()).into(),
            original,
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

fn model_role(pair: &ModelPair) -> Result<ReferenceRole, String> {
    Ok(ReferenceRole::GptSovits {
        gpt_weights_path: pair.gpt_path.to_str().ok_or("模型路径无法保存")?.into(),
        sovits_weights_path: pair.sovits_path.to_str().ok_or("模型路径无法保存")?.into(),
    })
}

pub enum ModelSelection {
    Existing(String),
    New(Box<ModelVoice>),
}

fn saved_model(
    state: &Controller,
    revision: u64,
    id: &str,
) -> Result<(VoicePreset, ReferenceRole), String> {
    check_revision(state, revision)?;
    let preset = state
        .store
        .presets()
        .map_err(display)?
        .into_iter()
        .find(|p| p.id == id && p.provider == Provider::GptSovits)
        .ok_or("未找到 GPT-SoVITS 音色")?;
    let settings = preset
        .sovits
        .as_ref()
        .ok_or("找不到这个声音的模型，请重新添加")?;
    let role = ReferenceRole::GptSovits {
        gpt_weights_path: settings
            .gpt_weights_path
            .clone()
            .ok_or("音色缺少 GPT 模型")?,
        sovits_weights_path: settings
            .sovits_weights_path
            .clone()
            .ok_or("音色缺少 SoVITS 模型")?,
    };
    if !role.is_valid() {
        return Err("音色的模型路径无效".into());
    }
    Ok((preset, role))
}

fn existing_preset(
    state: &Controller,
    connection: &str,
    role: &ReferenceRole,
) -> Result<Option<String>, String> {
    Ok(state
        .store
        .presets()
        .map_err(display)?
        .into_iter()
        .find(|preset| {
            if preset.connection_id != connection || preset.provider != Provider::GptSovits {
                return false;
            }
            preset.sovits.as_ref().is_some_and(|s| {
                match (
                    s.gpt_weights_path.as_deref(),
                    s.sovits_weights_path.as_deref(),
                ) {
                    (Some(gpt), Some(sovits)) => role.same_model_pair(gpt, sovits),
                    _ => false,
                }
            })
        })
        .map(|p| p.id))
}

impl OfflinePreview {
    fn check_pair(&self, revision: u64, connection: &str, pair: &ModelPair) -> Result<(), String> {
        if !self.scan_models(revision, connection)?.pairs.contains(pair) {
            return Err("模型配对已改变，请重新查找".into());
        }
        Ok(())
    }

    pub fn select_model(
        &self,
        revision: u64,
        connection: &str,
        pair: ModelPair,
    ) -> Result<ModelSelection, String> {
        self.check_pair(revision, connection, &pair)?;
        let state = self.app.lock()?;
        model_directory(&state, revision, connection)?;
        let role = model_role(&pair)?;
        if let Some(id) = existing_preset(&state, connection, &role)? {
            return Ok(ModelSelection::Existing(id));
        }
        let name = pair.name.clone();
        ModelVoice::read(
            &state,
            revision,
            connection,
            VoiceTarget::New(pair),
            &role,
            name,
        )
        .map(|draft| ModelSelection::New(Box::new(draft)))
    }

    pub fn saved_model_reference(&self, revision: u64, id: &str) -> Result<ModelVoice, String> {
        let state = self.app.lock()?;
        let (preset, role) = saved_model(&state, revision, id)?;
        let mut draft = ModelVoice::read(
            &state,
            revision,
            &preset.connection_id,
            VoiceTarget::Saved {
                id: id.into(),
                role: role.clone(),
            },
            &role,
            preset.name,
        )?;
        if draft.original.is_none()
            && let Some(settings) = preset.sovits
        {
            draft.text = settings.reference_text;
        }
        Ok(draft)
    }

    pub async fn save_model_voice(&self, edit: ModelVoice) -> Result<serde_json::Value, String> {
        let _serialize = self.changes.lock().await;
        if let VoiceTarget::New(pair) = &edit.target {
            self.check_pair(edit.revision, &edit.connection, pair)?;
        }
        {
            let mut state = self.app.lock()?;
            let role = match &edit.target {
                VoiceTarget::New(pair) => {
                    model_directory(&state, edit.revision, &edit.connection)?;
                    let role = model_role(pair)?;
                    if existing_preset(&state, &edit.connection, &role)?.is_some() {
                        return Err("模型已有音色，请重新打开".into());
                    }
                    role
                }
                VoiceTarget::Saved { id, role } => {
                    let (preset, current) = saved_model(&state, edit.revision, id)?;
                    if preset.connection_id != edit.connection || &current != role {
                        return Err("声音对应的连接或模型已更新，请重新打开".into());
                    }
                    current
                }
            };
            if state
                .store
                .reference_profile(&edit.connection, &role)
                .map_err(display)?
                != edit.original
            {
                return Err("参考录音已更新，请重新打开".into());
            }
            let reference_text = if edit.text_free {
                String::new()
            } else {
                edit.text.trim().into()
            };
            let profile = ReferenceProfile {
                connection_id: edit.connection.clone(),
                role,
                audio_path: edit.audio.to_str().ok_or("参考录音路径无法保存")?.into(),
                reference_text: reference_text.clone(),
                text_free: edit.text_free,
                reference_language: edit.reference_language,
                text_language: edit.text_language,
            };
            if let VoiceTarget::New(pair) = edit.target {
                let preset = VoicePreset {
                    id: super::Uuid::new_v4().to_string(),
                    name: edit.name.trim().into(),
                    provider: Provider::GptSovits,
                    connection_id: edit.connection,
                    voice_id: pair.name,
                    volume: 1.,
                    speed: 1.,
                    sovits: Some(SovitsVoiceSettings {
                        model_selection: SovitsModelSelection::PerRequestAtomic,
                        gpt_weights_path: pair.gpt_path.into_os_string().into_string().ok(),
                        sovits_weights_path: pair.sovits_path.into_os_string().into_string().ok(),
                        reference_text,
                        reference_text_free: edit.text_free,
                        ..Default::default()
                    }),
                };
                super::validate_preset_fields(&preset)?;
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_preset(&preset)?;
                        store.save_reference_profile(&profile)?;
                        Controller::ensure_first_default_in(store, Some(&preset.id))
                    })
                    .map_err(display)?;
            } else {
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_reference_profile(&profile)?;
                        Controller::ensure_first_default_in(store, None)
                    })
                    .map_err(display)?;
            }
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_presets::LocalServiceKind;
    use danmakuvoice_engine::storage::DataStore;

    #[tokio::test]
    async fn saved_model_reference_repairs_legacy_rows_without_a_scanner_or_name_change() {
        let profile = OfflinePreview::open().unwrap();
        let rev = |s: &serde_json::Value| s["config_revision"].as_u64().unwrap();
        let start = profile.snapshot_since(None).unwrap();
        let conn = profile
            .add_local_connection(rev(&start), LocalServiceKind::GptSovits)
            .await
            .unwrap();
        let id = conn["connections"][0]["id"].as_str().unwrap();
        let preset = VoicePreset {
            id: "old".into(),
            name: "保存的名字".into(),
            connection_id: id.into(),
            provider: Provider::GptSovits,
            voice_id: "role".into(),
            speed: 1.5,
            volume: 0.75,
            sovits: Some(SovitsVoiceSettings {
                gpt_weights_path: Some("GPT_weights/Star.ckpt".into()),
                sovits_weights_path: Some("SoVITS_weights/Star.pth".into()),
                reference_text: "旧文本".into(),
                ..Default::default()
            }),
        };
        {
            let mut state = profile.app.lock().unwrap();
            state.store.save_preset(&preset).unwrap();
            state.config_snapshot = None;
        }
        let initial = profile.snapshot_since(None).unwrap();
        let revision = rev(&initial);
        let mut edit = profile.saved_model_reference(revision, &preset.id).unwrap();
        assert_eq!(edit.text, "旧文本");
        assert!(edit.audio.as_os_str().is_empty());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("原文件.wav");
        edit.audio = path.clone();
        edit.text = "新录音".into();
        edit.reference_language = "en".into();
        assert!(profile.save_model_voice(edit.clone()).await.is_err());
        std::fs::write(&path, b"reference").unwrap();
        let first = profile.save_model_voice(edit.clone()).await.unwrap();
        assert!(
            profile
                .save_model_voice(edit)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let draft = profile
            .saved_model_reference(rev(&first), &preset.id)
            .unwrap();
        let role = match &draft.target {
            VoiceTarget::Saved { role, .. } => role.clone(),
            _ => panic!(),
        };
        let mut newer = draft.original.clone().unwrap();
        newer.text_language = "all_ja".into();
        profile
            .app
            .lock()
            .unwrap()
            .store
            .save_reference_profile(&newer)
            .unwrap();
        assert!(
            profile
                .save_model_voice(draft)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let wrong = profile
            .saved_model_reference(rev(&first), &preset.id)
            .unwrap();
        let mut moved = preset.clone();
        moved.sovits.as_mut().unwrap().gpt_weights_path = Some("other.ckpt".into());
        profile
            .app
            .lock()
            .unwrap()
            .store
            .save_preset(&moved)
            .unwrap();
        assert!(
            profile
                .save_model_voice(wrong)
                .await
                .unwrap_err()
                .contains("模型已更新")
        );
        let OfflinePreview { app, _profile, .. } = profile;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        assert_eq!(store.presets().unwrap(), vec![moved]);
        assert_eq!(first["presets"], initial["presets"]);
        assert_eq!(store.reference_profile(id, &role).unwrap(), Some(newer));
        assert_eq!(std::fs::read(path).unwrap(), b"reference");
    }

    #[tokio::test]
    async fn model_voice_uses_exact_pair_and_commits_reference_and_default_together() {
        let profile = OfflinePreview::open().unwrap();
        let rev = |v: &serde_json::Value| v["config_revision"].as_u64().unwrap();
        let start = profile.snapshot_since(None).unwrap();
        let kind = LocalServiceKind::GptSovits;
        let conn = profile
            .add_local_connection(rev(&start), kind)
            .await
            .unwrap();
        let id = conn["connections"][0]["id"].as_str().unwrap();
        let temp = tempfile::tempdir().unwrap();
        for file in [
            "api_v2.py",
            "runtime/python.exe",
            "GPT_SoVITS/configs/tts_infer.yaml",
            "GPT_weights/星.ckpt",
            "SoVITS_weights/星.pth",
            "GPT_weights_v2/星.ckpt",
            "SoVITS_weights_v2/星.pth",
            "晚安.wav",
        ] {
            let path = temp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
        let config = profile
            .save_local_directory(rev(&conn), kind, Some(temp.path().into()))
            .await
            .unwrap();
        let revision = rev(&config);
        let scan = profile.scan_models(revision, id).unwrap();
        let [a, b] = &scan.pairs[..] else {
            panic!("two same-name models")
        };
        let ModelSelection::New(blank) = profile.select_model(revision, id, b.clone()).unwrap()
        else {
            panic!()
        };
        assert!(blank.audio.as_os_str().is_empty());
        assert_eq!(blank.reference_language, "auto");
        let remembered = ReferenceProfile {
            connection_id: id.into(),
            role: model_role(a).unwrap(),
            audio_path: temp.path().join("晚安.wav").to_str().unwrap().into(),
            reference_text: "晚安".into(),
            reference_language: "all_zh".into(),
            text_language: "auto".into(),
            text_free: false,
        };
        profile
            .app
            .lock()
            .unwrap()
            .store
            .save_reference_profile(&remembered)
            .unwrap();
        let ModelSelection::New(mut edit) = profile.select_model(revision, id, a.clone()).unwrap()
        else {
            panic!()
        };
        assert_eq!(edit.text, "晚安");
        assert_eq!(edit.reference_language, "all_zh");
        let mut invalid = (*edit).clone();
        invalid.reference_language = "bogus".into();
        assert!(profile.save_model_voice(invalid).await.is_err());
        let mut missing = (*edit).clone();
        missing.audio = temp.path().join("missing.wav");
        assert!(profile.save_model_voice(missing).await.is_err());
        assert!(
            profile.snapshot_since(None).unwrap()["presets"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        std::fs::remove_file(&a.sovits_path).unwrap();
        assert!(
            profile
                .save_model_voice((*edit).clone())
                .await
                .unwrap_err()
                .contains("配对")
        );
        std::fs::write(&a.sovits_path, b"fixture").unwrap();
        edit.text_free = true;
        edit.text_language = "en".into();
        let saved = profile.save_model_voice(*edit).await.unwrap();
        assert_eq!(saved["queue"], config["queue"]);
        assert!(
            profile
                .save_model_voice(*blank)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let ModelSelection::Existing(preset_id) =
            profile.select_model(rev(&saved), id, a.clone()).unwrap()
        else {
            panic!()
        };
        assert_eq!(saved["rules"]["default_preset_id"], preset_id);
        assert!(matches!(
            profile.select_model(rev(&saved), id, b.clone()).unwrap(),
            ModelSelection::New(_)
        ));
        let OfflinePreview { app, _profile, .. } = profile;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        let presets = store.presets().unwrap();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].id, preset_id);
        let settings = presets[0].sovits.as_ref().unwrap();
        assert_eq!(
            settings.model_selection,
            SovitsModelSelection::PerRequestAtomic
        );
        assert_eq!(settings.gpt_weights_path.as_deref(), a.gpt_path.to_str());
        let restored = store
            .reference_profile(id, &remembered.role)
            .unwrap()
            .unwrap();
        assert!(restored.text_free && restored.reference_text.is_empty());
        assert_eq!(restored.text_language, "en");
        assert_eq!(restored.reference_language, "all_zh");
        assert_eq!(restored.audio_path, remembered.audio_path);
        assert!(
            store
                .reference_profile(id, &model_role(b).unwrap())
                .unwrap()
                .is_none()
        );
        assert_eq!(std::fs::read(&remembered.audio_path).unwrap(), b"fixture");
    }
}
