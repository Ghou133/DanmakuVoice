//! Revision-checked local connections and voice presets in the temporary SQLite profile.
//! No endpoint, provider, profile path or automation is accepted from the UI.
use super::{
    ConnectionSettings, Provider, ServiceConnection, Value, VoicePreset, display,
    validate_preset_fields,
};
use crate::OfflinePreview;
pub use crate::local_service::Kind as LocalServiceKind;

pub const DEMO_PRESET_ID: &str = "native-preview-demo-preset";
const DEMO_CONNECTION_ID: &str = "native-preview-demo-connection";
const DEMO_VOICE_ID: &str = "offline-test-voice";

#[derive(Clone, Debug)]
pub struct PresetEdit {
    pub revision: u64,
    pub name: String,
    pub speed: f32,
    pub volume: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultPresetEdit {
    pub revision: u64,
    pub id: String,
}

#[derive(Clone, Debug)]
pub struct NewDotsVoice {
    pub revision: u64,
    pub connection_id: String,
    pub name: String,
    pub audio_path: std::path::PathBuf,
    pub reference_text: String,
}

/// A reference editor is opened for one saved row. The original owner and role
/// stay private so a delayed file choice cannot redirect an edit.
#[derive(Clone, Debug)]
pub struct DotsReference {
    revision: u64,
    id: String,
    connection: String,
    role: danmakuvoice_engine::voice_library::ReferenceRole,
    original: Option<super::ReferenceProfile>,
}
impl DotsReference {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn path(&self) -> Option<&std::path::Path> {
        self.original
            .as_ref()
            .map(|p| std::path::Path::new(&p.audio_path))
    }
    pub fn text(&self) -> &str {
        self.original
            .as_ref()
            .map_or("", |p| p.reference_text.as_str())
    }
}

fn read_dots_reference(
    state: &super::Controller,
    revision: u64,
    id: &str,
) -> Result<(VoicePreset, DotsReference), String> {
    if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
        return Err("当前无法编辑隔离音色".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("声音设置已更新，请重新打开参考录音".into());
    }
    let preset = state
        .store
        .presets()
        .map_err(display)?
        .into_iter()
        .find(|p| p.id == id && p.provider == Provider::Dots)
        .ok_or("未找到选定的 dots.tts 音色")?;
    let role = danmakuvoice_engine::voice_library::ReferenceRole::Dots {
        role: preset.voice_id.clone(),
    };
    let original = state
        .store
        .reference_profile(&preset.connection_id, &role)
        .map_err(display)?;
    let reference = DotsReference {
        revision,
        id: preset.id.clone(),
        connection: preset.connection_id.clone(),
        role,
        original,
    };
    Ok((preset, reference))
}

fn is_demo(preset: &VoicePreset) -> bool {
    preset.id == DEMO_PRESET_ID
        && preset.connection_id == DEMO_CONNECTION_ID
        && preset.provider == Provider::GptSovits
        && preset.voice_id == DEMO_VOICE_ID
        && preset.sovits.is_none()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalServiceAction {
    Check,
    Start,
    Stop,
}

impl OfflinePreview {
    pub async fn close_native_services(&self) {
        self.app.close_owned_local_services().reap().await;
    }
    pub async fn control_local_service(
        &self,
        revision: u64,
        kind: LocalServiceKind,
        connection: &str,
        action: LocalServiceAction,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let endpoint = {
            let state = self.app.lock()?;
            if !state.saved_account_qr || state.shutdown.is_cancelled() {
                return Err("请从普通窗口检查或启停本地服务".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("服务设置已变化，请重新打开声音面板".into());
            }
            let endpoint = state.local_service_endpoint(kind, Some(connection))?;
            super::Endpoint::parse(kind, &endpoint)?;
            endpoint
        };
        match action {
            LocalServiceAction::Check => {
                self.app
                    .check_local_endpoint(kind, Some(connection), endpoint)
                    .await?
            }
            LocalServiceAction::Start => self.app.launch_local_service(kind, endpoint)?,
            LocalServiceAction::Stop => self.app.stop_service_at(kind, Some(&endpoint)).await?,
        }
        self.app.snapshot()
    }

    pub async fn save_local_directory(
        &self,
        revision: u64,
        kind: LocalServiceKind,
        path: Option<std::path::PathBuf>,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let directory = path
            .as_deref()
            .map(|path| crate::local_service::validate_directory(kind, path))
            .transpose()?;
        self.app
            .apply_local_directory(kind, directory, Some(revision))
            .await?;
        self.app.snapshot()
    }

    /// Register only the legacy loopback connection. Directory selection and
    /// starting or probing a service are separate user actions.
    pub async fn add_local_connection(
        &self,
        revision: u64,
        kind: LocalServiceKind,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法添加本地连接".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("服务设置已更新，请核对后重试".into());
            }
            let (name, settings) = match kind {
                LocalServiceKind::Dots => (
                    "dots.tts",
                    ConnectionSettings::Dots {
                        endpoint: "http://127.0.0.1:9881".into(),
                        timeout_secs: 30,
                    },
                ),
                LocalServiceKind::GptSovits => (
                    "GPT-SoVITS",
                    ConnectionSettings::GptSovits {
                        endpoint: "http://127.0.0.1:9880".into(),
                        timeout_secs: 30,
                    },
                ),
            };
            if state
                .store
                .connections()
                .map_err(display)?
                .iter()
                .any(|c| c.settings.provider() == settings.provider())
            {
                return Err("该服务已有连接".into());
            }
            let connection = ServiceConnection {
                id: super::Uuid::new_v4().to_string(),
                name: name.into(),
                settings,
                has_credential: false,
            };
            state
                .store
                .with_savepoint(|store| {
                    store.save_connection(&connection)?;
                    super::Controller::ensure_first_default_in(store, None)
                })
                .map_err(display)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn edit_saved_connection(
        &self,
        revision: u64,
        id: &str,
        name: &str,
        timeout: u64,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法编辑连接".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("服务设置已更新，请核对后重试".into());
            }
            let mut connection = state
                .store
                .connections()
                .map_err(display)?
                .into_iter()
                .find(|entry| entry.id == id)
                .ok_or("未找到选定的连接")?;
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
                return Err("连接名称无效".into());
            }
            match &mut connection.settings {
                ConnectionSettings::Dots { timeout_secs, .. }
                | ConnectionSettings::GptSovits { timeout_secs, .. }
                | ConnectionSettings::Doubao { timeout_secs } => *timeout_secs = timeout,
                ConnectionSettings::FishAudio { .. } => return Err("不支持编辑此服务连接".into()),
            }
            connection.name = name.to_owned();
            state.store.save_connection(&connection).map_err(display)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn add_doubao_catalog_voice(
        &self,
        revision: u64,
        connection_id: &str,
        voice_id: &str,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法添加目录音色".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("声音设置已更新，请核对后重试".into());
            }
            if !state
                .store
                .connections()
                .map_err(display)?
                .iter()
                .any(|entry| {
                    entry.id == connection_id
                        && entry.settings.provider() == Provider::Doubao
                        && entry.has_credential
                })
            {
                return Err("请先登录选定的豆包连接".into());
            }
            if state.saved_account_qr && super::dobao::DoubaoClient::login_rejected() {
                return Err("请重新登录豆包".into());
            }
            let voice = super::dobao::voice_catalog()
                .iter()
                .find(|entry| entry.id == voice_id)
                .ok_or("未找到目录音色")?;
            if state
                .store
                .presets()
                .map_err(display)?
                .iter()
                .any(|preset| {
                    preset.connection_id == connection_id
                        && super::dobao::normalize_voice_id(&preset.voice_id)
                            .ok()
                            .as_deref()
                            == Some(voice_id)
                })
            {
                return Err("已添加此音色".into());
            }
            state.save_preset(&mut VoicePreset {
                id: super::Uuid::new_v4().to_string(),
                provider: Provider::Doubao,
                connection_id: connection_id.into(),
                voice_id: voice.id.clone(),
                name: voice.name.clone(),
                speed: 1.0,
                volume: 1.0,
                sovits: None,
            })?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub fn dots_reference(&self, revision: u64, id: &str) -> Result<DotsReference, String> {
        let state = self.app.lock()?;
        read_dots_reference(&state, revision, id).map(|(_, reference)| reference)
    }

    pub async fn update_dots_reference(
        &self,
        source: DotsReference,
        path: std::path::PathBuf,
        text: String,
    ) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            let (mut preset, current) = read_dots_reference(&state, source.revision, &source.id)?;
            if current.connection != source.connection
                || current.role != source.role
                || current.original != source.original
            {
                return Err("参考录音或音色已更新，请重新打开".into());
            }
            let mut profile = current.original.unwrap_or_else(|| super::ReferenceProfile {
                connection_id: current.connection,
                role: current.role,
                audio_path: String::new(),
                reference_text: String::new(),
                reference_language: String::new(),
                text_language: String::new(),
                text_free: false,
            });
            profile.audio_path = path.to_str().ok_or("无法保存录音路径")?.into();
            profile.reference_text = text.trim().into();
            state.save_dots_preset(&mut preset, &profile, false)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn add_dots_voice(&self, edit: NewDotsVoice) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法添加隔离音色".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("服务设置已更新，请重新核对连接".into());
            }
            let voice_id = format!("dots-{}", super::Uuid::new_v4());
            let mut preset = VoicePreset {
                id: String::new(),
                name: edit.name.trim().into(),
                connection_id: edit.connection_id.clone(),
                provider: Provider::Dots,
                voice_id: voice_id.clone(),
                speed: 1.,
                volume: 1.,
                sovits: None,
            };
            let profile = super::ReferenceProfile {
                connection_id: edit.connection_id,
                role: danmakuvoice_engine::voice_library::ReferenceRole::Dots { role: voice_id },
                audio_path: edit.audio_path.to_str().ok_or("无法保存录音路径")?.into(),
                reference_text: edit.reference_text.trim().into(),
                reference_language: String::new(),
                text_language: String::new(),
                text_free: false,
            };
            state.save_dots_preset(&mut preset, &profile, false)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn remove_saved_preset(&self, revision: u64, id: &str) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法移除隔离音色".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("声音设置已更新，请重新确认移除".into());
            }
            state.remove_preset(id)?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    pub async fn select_default_preset(&self, edit: DefaultPresetEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("声音设置已更新，请核对当前选择后重试".into());
            }
            // Reuse the ordinary selection rules without scheduling service startup.
            state.set_default_preset(Some(&edit.id))?;
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }

    /// Seed a temporary QA profile, never the old desktop profile. The
    /// deliberately unreachable endpoint is neither dialed nor set as default.
    pub async fn ensure_demo_preset(&self) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            let presets = state.store.presets().map_err(display)?;
            if !presets.iter().any(is_demo) {
                if presets.iter().any(|preset| preset.id == DEMO_PRESET_ID)
                    || state
                        .store
                        .connections()
                        .map_err(display)?
                        .iter()
                        .any(|connection| connection.id == DEMO_CONNECTION_ID)
                {
                    return Err("离线测试预设与既有配置冲突".into());
                }
                let connection = ServiceConnection {
                    id: DEMO_CONNECTION_ID.into(),
                    name: "Offline QA".into(),
                    settings: ConnectionSettings::GptSovits {
                        endpoint: "http://127.0.0.1:0".into(),
                        timeout_secs: 5,
                    },
                    has_credential: false,
                };
                let preset = VoicePreset {
                    id: DEMO_PRESET_ID.into(),
                    name: "离线测试音色".into(),
                    connection_id: DEMO_CONNECTION_ID.into(),
                    provider: Provider::GptSovits,
                    voice_id: DEMO_VOICE_ID.into(),
                    speed: 1.0,
                    volume: 1.0,
                    sovits: None,
                };
                state
                    .store
                    .with_savepoint(|store| {
                        store.save_connection(&connection)?;
                        store.save_preset(&preset)
                    })
                    .map_err(display)?;
                state.config_snapshot = None;
            }
        }
        self.app.snapshot()
    }

    /// Apply only the editable attributes. A stale revision never writes, even
    /// if another operation invalidated the snapshot but has not rebuilt it yet.
    pub async fn edit_demo_preset(&self, edit: PresetEdit) -> Result<Value, String> {
        self.edit_preset(None, edit).await
    }

    pub async fn edit_saved_preset(&self, id: &str, edit: PresetEdit) -> Result<Value, String> {
        self.edit_preset(Some(id), edit).await
    }

    async fn edit_preset(&self, id: Option<&str>, edit: PresetEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("当前无法编辑隔离声音预设".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("预设配置已更新，请核对当前内容后重试".into());
            }
            let mut preset = state
                .store
                .presets()
                .map_err(display)?
                .into_iter()
                .find(|preset| id.map_or_else(|| is_demo(preset), |id| preset.id == id))
                .ok_or("未找到选定的声音预设")?;
            preset.name = edit.name.trim().to_owned();
            preset.speed = edit.speed;
            preset.volume = edit.volume;
            if id.is_some() {
                state.save_preset(&mut preset)?;
            } else {
                validate_preset_fields(&preset)?;
                state.store.save_preset(&preset).map_err(display)?;
            }
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice_engine::storage::DataStore;

    #[tokio::test]
    async fn connection_edits_and_catalog_adds_are_scoped_and_durable() {
        let parent = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
        {
            let mut state = preview.app.lock().unwrap();
            for (id, settings) in [
                ("cloud", ConnectionSettings::Doubao { timeout_secs: 30 }),
                ("other", ConnectionSettings::Doubao { timeout_secs: 30 }),
                ("fish", ConnectionSettings::FishAudio { timeout_secs: 30 }),
                (
                    "local",
                    ConnectionSettings::Dots {
                        endpoint: "http://127.0.0.1:9881".into(),
                        timeout_secs: 30,
                    },
                ),
            ] {
                state
                    .store
                    .save_connection(&ServiceConnection {
                        id: id.into(),
                        name: "same".into(),
                        settings,
                        has_credential: false,
                    })
                    .unwrap();
            }
            state
                .store
                .set_connection_credential("cloud", b"fictional-c15")
                .unwrap();
            let mut rules = state.store.load_rules().unwrap();
            rules.default_preset_explicitly_cleared = true;
            state.store.save_rules(&rules).unwrap();
            state.config_snapshot = None;
        }
        let before = preview.snapshot_since(None).unwrap();
        let revision = |snapshot: &Value| snapshot["config_revision"].as_u64().unwrap();
        let ticket = revision(&before);
        let voice = before["doubao_voices"][0]["id"].as_str().unwrap();
        for (id, name, timeout) in [
            ("fish", "new", 10),
            ("missing", "new", 10),
            ("cloud", " ", 10),
            ("cloud", "new", 121),
        ] {
            assert!(
                preview
                    .edit_saved_connection(ticket, id, name, timeout)
                    .await
                    .is_err()
            );
        }
        for (id, key) in [
            ("other", voice),
            ("local", voice),
            ("missing", voice),
            ("cloud", "unknown"),
        ] {
            assert!(
                preview
                    .add_doubao_catalog_voice(ticket, id, key)
                    .await
                    .is_err()
            );
        }
        let edited = preview
            .edit_saved_connection(ticket, "cloud", " 新连接 ", 12)
            .await
            .unwrap();
        assert!(
            preview
                .add_doubao_catalog_voice(ticket, "cloud", voice)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        assert!(
            preview
                .edit_saved_connection(ticket, "cloud", "late", 5)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let added = preview
            .add_doubao_catalog_voice(revision(&edited), "cloud", voice)
            .await
            .unwrap();
        assert!(
            preview
                .add_doubao_catalog_voice(revision(&added), "cloud", voice)
                .await
                .unwrap_err()
                .contains("已添加")
        );
        assert_eq!(added["presets"].as_array().unwrap().len(), 1);
        let preset = &added["presets"][0];
        assert_eq!(preset["name"], before["doubao_voices"][0]["name"]);
        assert_eq!(added["rules"], before["rules"]);
        assert_eq!(added["queue"], before["queue"]);
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        let entries = store.connections().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(
            store
                .connection_credential("cloud")
                .unwrap()
                .unwrap()
                .as_bytes(),
            b"fictional-c15"
        );
        for entry in entries {
            assert_eq!(entry.has_credential, entry.id == "cloud");
            assert_eq!(
                entry.name,
                if entry.id == "cloud" {
                    "新连接"
                } else {
                    "same"
                }
            );
            assert_eq!(
                serde_json::to_value(entry.settings).unwrap()["timeout_secs"],
                if entry.id == "cloud" { 12 } else { 30 }
            );
        }
        let persisted = store.presets().unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].connection_id, "cloud");
        assert_eq!(persisted[0].voice_id, voice);
        assert_eq!(persisted[0].id, preset["id"].as_str().unwrap());
    }

    #[tokio::test]
    async fn dots_reference_replacement_is_scoped_and_survives_reopen() {
        let preview = OfflinePreview::open().unwrap();
        let revision = |s: &Value| s["config_revision"].as_u64().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        let configured = preview
            .add_local_connection(revision(&initial), LocalServiceKind::Dots)
            .await
            .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("a.wav");
        let next = tmp.path().join("b.flac");
        std::fs::write(&first, b"fixture A").unwrap();
        std::fs::write(&next, b"fixture B").unwrap();
        let mut create = NewDotsVoice {
            revision: revision(&configured),
            connection_id: configured["connections"][0]["id"].as_str().unwrap().into(),
            name: "同名".into(),
            audio_path: first.clone(),
            reference_text: "旧词".into(),
        };
        let one = preview.add_dots_voice(create.clone()).await.unwrap();
        let id = one["presets"][0]["id"].as_str().unwrap();
        create.revision = revision(&one);
        let both = preview.add_dots_voice(create).await.unwrap();
        // Simulate an older saved preset without a reference profile. Its
        // remembered path must not be written back by an already-open editor.
        let other_id = both["presets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] != id)
            .unwrap()["id"]
            .as_str()
            .unwrap();
        let other = preview.dots_reference(revision(&both), other_id).unwrap();
        preview
            .app
            .lock()
            .unwrap()
            .store
            .delete_reference_profile(&other.connection, &other.role)
            .unwrap();
        assert!(
            preview
                .update_dots_reference(other, first.clone(), "丢失的旧资料".into())
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let empty = preview.dots_reference(revision(&both), other_id).unwrap();
        assert!(empty.path().is_none());
        let both = preview
            .update_dots_reference(empty, first.clone(), "旧词".into())
            .await
            .unwrap();
        let source = preview.dots_reference(revision(&both), id).unwrap();
        assert_eq!(source.path(), Some(first.as_path()));
        assert!(
            preview
                .update_dots_reference(
                    source.clone(),
                    tmp.path().join("missing.wav"),
                    "失败".into()
                )
                .await
                .is_err()
        );
        let replaced = preview
            .update_dots_reference(source.clone(), next.clone(), source.text().into())
            .await
            .unwrap();
        assert!(
            preview
                .update_dots_reference(source, first.clone(), "过期".into())
                .await
                .is_err()
        );
        let current = preview.dots_reference(revision(&replaced), id).unwrap();
        assert_eq!(current.text(), "旧词");
        let final_view = preview
            .update_dots_reference(current, next.clone(), " 新词 ".into())
            .await
            .unwrap();
        for key in ["presets", "connections", "rules", "bindings", "queue"] {
            assert_eq!(both[key], final_view[key]);
        }
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        for p in store.presets().unwrap() {
            let r = store
                .reference_profile(
                    &p.connection_id,
                    &danmakuvoice_engine::voice_library::ReferenceRole::Dots { role: p.voice_id },
                )
                .unwrap()
                .unwrap();
            let expected = if p.id == id {
                (&next, "新词")
            } else {
                (&first, "旧词")
            };
            assert_eq!(std::path::Path::new(&r.audio_path), expected.0);
            assert_eq!(r.reference_text, expected.1);
        }
        assert_eq!(std::fs::read(first).unwrap(), b"fixture A");
        assert_eq!(std::fs::read(next).unwrap(), b"fixture B");
    }

    #[tokio::test]
    async fn dots_add_saves_reference_and_first_default_atomically() {
        let preview = OfflinePreview::open().unwrap();
        let first = preview.snapshot_since(None).unwrap();
        let configured = preview
            .add_local_connection(
                first["config_revision"].as_u64().unwrap(),
                LocalServiceKind::Dots,
            )
            .await
            .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("角色_你好.wav");
        let mut edit = NewDotsVoice {
            revision: configured["config_revision"].as_u64().unwrap(),
            connection_id: configured["connections"][0]["id"].as_str().unwrap().into(),
            name: " 合成录音 ".into(),
            audio_path: path.clone(),
            reference_text: " 你好 ".into(),
        };
        assert!(preview.add_dots_voice(edit.clone()).await.is_err());
        assert_eq!(
            preview.snapshot_since(None).unwrap()["presets"],
            configured["presets"]
        );
        std::fs::write(&path, b"synthetic reference path fixture").unwrap();
        let saved = preview.add_dots_voice(edit.clone()).await.unwrap();
        let id = saved["presets"][0]["id"].as_str().unwrap();
        assert_eq!(saved["rules"]["default_preset_id"], id);
        assert_eq!(saved["queue"], configured["queue"]);
        assert!(
            preview
                .add_dots_voice(edit.clone())
                .await
                .unwrap_err()
                .contains("已更新")
        );
        edit.revision = saved["config_revision"].as_u64().unwrap();
        edit.reference_text.clear();
        let second = preview.add_dots_voice(edit).await.unwrap();
        assert_eq!(second["rules"]["default_preset_id"], id);
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let reopened = DataStore::open(_profile.path()).unwrap();
        let presets = reopened.presets().unwrap();
        assert_eq!(presets.len(), 2);
        let voice = presets.iter().find(|p| p.id == id).unwrap();
        assert_eq!(
            (&*voice.name, voice.speed, voice.volume),
            ("合成录音", 1., 1.)
        );
        let profile = reopened
            .reference_profile(
                &voice.connection_id,
                &danmakuvoice_engine::voice_library::ReferenceRole::Dots {
                    role: voice.voice_id.clone(),
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(profile.audio_path, path.to_str().unwrap());
        assert_eq!(profile.reference_text, "你好");
        assert_eq!(
            reopened.load_rules().unwrap().default_preset_id.as_deref(),
            Some(id)
        );
    }

    #[tokio::test]
    async fn local_directory_is_revision_checked_and_survives_reopen() {
        let preview = OfflinePreview::open().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("合成模型");
        for file in [
            "api_v2.py",
            "runtime/python.exe",
            "GPT_SoVITS/configs/tts_infer.yaml",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
        let kind = LocalServiceKind::GptSovits;
        let rev = |v: &Value| v["config_revision"].as_u64().unwrap();
        let first = preview.snapshot_since(None).unwrap();
        let revision = rev(&first);
        assert!(
            preview
                .save_local_directory(revision, kind, Some(temp.path().into()))
                .await
                .is_err()
        );
        assert_eq!(
            preview.snapshot_since(None).unwrap()["local_services"],
            first["local_services"]
        );
        // An existing directory at the file destination forces the real atomic rename to fail.
        let destination = preview._profile.path().join("desktop-paths.json");
        std::fs::create_dir(&destination).unwrap();
        assert!(
            preview
                .save_local_directory(revision, kind, Some(root.clone()))
                .await
                .is_err()
        );
        assert_eq!(
            preview.snapshot_since(None).unwrap()["local_services"],
            first["local_services"]
        );
        std::fs::remove_dir(destination).unwrap();
        let saved = preview
            .save_local_directory(revision, kind, Some(root.clone()))
            .await
            .unwrap();
        assert!(rev(&saved) > revision);
        assert_eq!(
            saved["local_services"]["dots"],
            first["local_services"]["dots"]
        );
        let slot = &saved["local_services"]["gpt_sovits"];
        // A Windows runner may hand tempfile an 8.3 alias for the user directory.
        // Persist the full resolved path without a device prefix, including on reopen.
        let resolved = root.canonicalize().unwrap();
        let expected = resolved.to_str().unwrap();
        #[cfg(windows)]
        let expected = expected
            .replacen(r"\\?\UNC\", r"\\", 1)
            .replacen(r"\\?\", "", 1);
        assert_eq!(slot["directory"], expected);
        assert_eq!(slot["owned"], false);
        assert_eq!(slot["state"], "unknown");
        assert_eq!(saved["queue"], first["queue"]);
        assert!(
            preview
                .save_local_directory(revision, kind, None)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let reopened =
            super::super::Application::new_isolated_preview(preview._profile.path().into())
                .unwrap();
        assert_eq!(
            reopened.snapshot().unwrap()["local_services"]["gpt_sovits"]["directory"],
            slot["directory"]
        );
        drop(reopened);
        let cleared = preview
            .save_local_directory(rev(&saved), kind, None)
            .await
            .unwrap();
        assert!(cleared["local_services"]["gpt_sovits"]["directory"].is_null());
        assert_eq!(
            cleared["local_services"]["gpt_sovits"]["state"],
            "unconfigured"
        );
    }

    #[tokio::test]
    async fn empty_profile_local_connections_survive_reopen_and_reject_stale_or_duplicate_adds() {
        let preview = OfflinePreview::open().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        let revision = |s: &Value| s["config_revision"].as_u64().unwrap();
        let dots = preview
            .add_local_connection(revision(&initial), LocalServiceKind::Dots)
            .await
            .unwrap();
        assert!(
            preview
                .add_local_connection(revision(&initial), LocalServiceKind::GptSovits)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        assert!(
            preview
                .add_local_connection(revision(&dots), LocalServiceKind::Dots)
                .await
                .unwrap_err()
                .contains("已有")
        );
        let both = preview
            .add_local_connection(revision(&dots), LocalServiceKind::GptSovits)
            .await
            .unwrap();
        assert_eq!(initial["queue"], both["queue"]);
        assert_eq!(initial["presets"], both["presets"]);
        for key in ["dots", "gpt_sovits"] {
            assert_eq!(both["local_services"][key]["owned"], false);
        }
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let connections = DataStore::open(_profile.path())
            .unwrap()
            .connections()
            .unwrap();
        assert_eq!(connections.len(), 2);
        for (name, port) in [("dots.tts", 9881), ("GPT-SoVITS", 9880)] {
            let conn = connections.iter().find(|c| c.name == name).unwrap();
            let settings = serde_json::to_value(&conn.settings).unwrap();
            assert_eq!(settings["endpoint"], format!("http://127.0.0.1:{port}"));
            assert_eq!(settings["timeout_secs"], 30);
            assert!(!conn.has_credential);
        }
    }

    #[tokio::test]
    async fn remove_saved_default_rolls_back_a_binding_and_rejects_stale_confirmation() {
        let preview = OfflinePreview::open().unwrap();
        let seeded = preview.ensure_demo_preset().await.unwrap();
        let rev = |v: &Value| v["config_revision"].as_u64().unwrap();
        let before = preview
            .select_default_preset(DefaultPresetEdit {
                revision: rev(&seeded),
                id: DEMO_PRESET_ID.into(),
            })
            .await
            .unwrap();
        let binding = danmakuvoice_engine::model::VoiceBinding {
            platform: "bilibili".into(),
            user_id: Some(77),
            user_name: None,
            legacy_user_name: None,
            preset_id: DEMO_PRESET_ID.into(),
            enabled: true,
        };
        {
            let mut state = preview.app.lock().unwrap();
            state.store.save_binding("fixture", &binding).unwrap();
            state.config_snapshot = None;
        }
        let bound = preview.snapshot_since(None).unwrap();
        assert!(
            preview
                .remove_saved_preset(rev(&before), DEMO_PRESET_ID)
                .await
                .unwrap_err()
                .contains("已更新")
        );
        assert!(
            preview
                .remove_saved_preset(rev(&bound), DEMO_PRESET_ID)
                .await
                .is_err()
        );
        let failed = preview.snapshot_since(None).unwrap();
        for key in ["presets", "rules", "bindings", "config_revision"] {
            assert_eq!(failed[key], bound[key]);
        }
        {
            let mut state = preview.app.lock().unwrap();
            state.store.delete_binding("fixture").unwrap();
            state.config_snapshot = None;
        }
        let free = preview.snapshot_since(None).unwrap();
        assert!(
            preview
                .remove_saved_preset(rev(&bound), DEMO_PRESET_ID)
                .await
                .is_err()
        );
        let removed = preview
            .remove_saved_preset(rev(&free), DEMO_PRESET_ID)
            .await
            .unwrap();
        assert!(removed["presets"].as_array().unwrap().is_empty());
        assert_eq!(removed["connections"], before["connections"]);
        assert_eq!(removed["queue"], before["queue"]);
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let store = DataStore::open(_profile.path()).unwrap();
        assert!(store.presets().unwrap().is_empty());
        let rules = store.load_rules().unwrap();
        assert!(rules.default_preset_id.is_none() && rules.default_preset_explicitly_cleared);
    }

    #[tokio::test]
    async fn native_default_selection_updates_the_legacy_fields_and_rejects_old_revisions() {
        let preview = OfflinePreview::open().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        let select = |snapshot: &Value, id: &str| DefaultPresetEdit {
            revision: snapshot["config_revision"].as_u64().unwrap(),
            id: id.into(),
        };
        assert!(
            preview
                .select_default_preset(select(&initial, DEMO_PRESET_ID))
                .await
                .is_err()
        );
        let seeded = preview.ensure_demo_preset().await.unwrap();
        let after = preview
            .select_default_preset(select(&seeded, DEMO_PRESET_ID))
            .await
            .unwrap();
        let mut expected = seeded["rules"].clone();
        expected["default_preset_id"] = DEMO_PRESET_ID.into();
        expected["preferred_presets"] = serde_json::json!({"gpt_sovits": DEMO_PRESET_ID});
        assert_eq!(after["rules"], expected);
        assert_eq!(after["queue"], seeded["queue"]);
        assert_eq!(after["local_services"], seeded["local_services"]);
        assert_eq!(after["presets"], seeded["presets"]);
        assert!(
            preview
                .select_default_preset(select(&seeded, DEMO_PRESET_ID))
                .await
                .unwrap_err()
                .contains("已更新")
        );
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let reopened = DataStore::open(_profile.path()).unwrap();
        assert_eq!(
            serde_json::to_value(reopened.load_rules().unwrap()).unwrap(),
            expected
        );
    }

    fn edit(snapshot: &Value, name: &str, speed: f32, volume: f32) -> PresetEdit {
        PresetEdit {
            revision: snapshot["config_revision"].as_u64().unwrap(),
            name: name.into(),
            speed,
            volume,
        }
    }

    #[tokio::test]
    async fn ordinary_edit_persists_only_selected_fields_after_sqlite_reopen() {
        let preview = OfflinePreview::open().unwrap();
        preview.ensure_demo_preset().await.unwrap();
        let mut other = {
            let mut state = preview.app.lock().unwrap();
            let mut restored = state
                .store
                .presets()
                .unwrap()
                .into_iter()
                .find(is_demo)
                .unwrap();
            restored.id = "ordinary-restored".into();
            state.store.save_preset(&restored).unwrap();
            state.config_snapshot = None;
            restored
        };
        let before = preview.snapshot_since(None).unwrap();
        let edit = edit(&before, " 本地编辑 ", 0.8, 0.0);
        preview
            .edit_saved_preset(&other.id, edit.clone())
            .await
            .unwrap();
        assert!(
            preview
                .edit_saved_preset(DEMO_PRESET_ID, edit)
                .await
                .is_err()
        );
        other.name = "本地编辑".into();
        other.speed = 0.8;
        other.volume = 0.0;
        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let stored = DataStore::open(_profile.path()).unwrap().presets().unwrap();
        assert!(stored.iter().any(|p| p == &other));
        assert_eq!(
            stored.iter().find(|preset| is_demo(preset)).unwrap().speed,
            1.0
        );
    }

    #[tokio::test]
    async fn seed_and_edit_persist_without_provider_or_default_mutation() {
        let preview = OfflinePreview::open().unwrap();
        let untouched = OfflinePreview::open().unwrap();
        let initial = preview.snapshot_since(None).unwrap();
        assert_eq!(initial["presets"].as_array().unwrap().len(), 0);
        assert!(
            preview
                .edit_demo_preset(edit(&initial, "missing", 1.0, 1.0))
                .await
                .is_err()
        );
        let seeded = preview.ensure_demo_preset().await.unwrap();
        assert_eq!(
            preview.ensure_demo_preset().await.unwrap()["config_revision"],
            seeded["config_revision"]
        );
        assert_eq!(seeded["rules"], initial["rules"]);
        assert_eq!(seeded["connections"][0]["has_credential"], false);
        for bad in [
            edit(&seeded, " ", 1.0, 1.0),
            edit(&seeded, "速度", 2.5, 1.0),
            edit(&seeded, "音量", 1.0, f32::NAN),
        ] {
            assert!(preview.edit_demo_preset(bad).await.is_err());
        }
        let saved = preview
            .edit_demo_preset(edit(&seeded, "  新声音  ", 1.5, 0.25))
            .await
            .unwrap();
        assert_ne!(saved["config_revision"], seeded["config_revision"]);
        assert_eq!(saved["rules"], initial["rules"]);
        assert_eq!(saved["connections"], seeded["connections"]);
        assert_eq!(saved["presets"][0]["name"], "新声音");
        assert!(
            preview
                .edit_demo_preset(edit(&seeded, "stale", 0.5, 2.0))
                .await
                .is_err()
        );
        assert_eq!(
            untouched.snapshot_since(None).unwrap()["presets"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let OfflinePreview { app, _profile, .. } = preview;
        drop(app);
        let reopened = DataStore::open(_profile.path()).unwrap();
        let presets = reopened.presets().unwrap();
        assert_eq!(presets.len(), 1);
        assert!(is_demo(&presets[0]));
        assert_eq!(
            (&*presets[0].name, presets[0].speed, presets[0].volume),
            ("新声音", 1.5, 0.25)
        );
        assert!(reopened.load_rules().unwrap().default_preset_id.is_none());
    }

    #[tokio::test]
    async fn two_edits_for_one_revision_have_a_single_winner() {
        let preview = OfflinePreview::open().unwrap();
        let seeded = preview.ensure_demo_preset().await.unwrap();
        let (one, two) = tokio::join!(
            preview.edit_demo_preset(edit(&seeded, "one", 1.0, 1.0)),
            preview.edit_demo_preset(edit(&seeded, "two", 1.0, 1.0)),
        );
        assert_ne!(one.is_ok(), two.is_ok());
    }
}
