//! Keyword sound settings backed by the real temporary profile.
use super::audience_viewer::{ViewerOrigin, ViewerRef};
use super::display;
use crate::OfflinePreview;
pub use danmakuvoice_engine::rules::SoundRule;
use danmakuvoice_engine::{
    model::Provider,
    playback::PreparedPlayback,
    scheduler::{JobOrigin, JobState, SchedulerHandle},
};
use serde_json::Value;
use std::path::{Path, PathBuf};
pub use tokio_util::sync::CancellationToken;

fn check_source(source: &Path) -> Result<(), String> {
    if !source.is_absolute() || !source.is_file() {
        return Err("请选择有效的音效文件".into());
    }
    Ok(())
}

pub struct SoundEdit {
    pub revision: u64,
    pub change: SoundChange,
}

pub enum SoundChange {
    Import(PathBuf),
    Replace { id: String, source: PathBuf },
    DeleteAsset(String),
    SaveRule { row: Option<usize>, rule: SoundRule },
    RemoveRule(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetAudition {
    pub revision: u64,
    pub asset_id: String,
}

/// The selected device is opened only on the explicit native audition action.
/// The QA build can instead drive the same executor with a bounded PCM writer.
#[derive(Default)]
pub enum AuditionOutput {
    #[default]
    SelectedDevice,
    #[cfg(feature = "qa-audio-output")]
    Memory(danmakuvoice_engine::audio::AudioWriter),
    #[cfg(feature = "qa-audio-output")]
    CatalogFixture(
        danmakuvoice_engine::audio::AudioWriter,
        fn(
            &danmakuvoice_engine::rules::RulePreview,
        ) -> Result<std::sync::Arc<PreparedPlayback>, String>,
    ),
}

pub enum LakeAudition {
    Catalog {
        connection: String,
        voice: String,
    },
    FishDraft {
        connection: String,
        model: String,
    },
    Tone,
    Preset(String),
    PresetText {
        id: String,
        text: String,
    },
    Viewer {
        session: String,
        origin: ViewerOrigin,
    },
}

fn viewer_sample(
    viewer: ViewerRef<'_>,
    rules: &danmakuvoice_engine::rules::RuleSet,
    records: &[crate::preview_bindings::BindingRecord],
) -> Result<(String, String), String> {
    let id = records
        .iter()
        .find(|r| r.binding.matches_confirmed_user(viewer.uid))
        .or_else(|| {
            records
                .iter()
                .find(|r| r.binding.matches_explicit_name(viewer.name))
        })
        .map(|record| record.binding.preset_id.clone())
        .or_else(|| rules.default_preset_id.clone())
        .ok_or("请先添加一个声音预设")?;
    let spoken = rules
        .spoken_viewer_identity(viewer.uid, viewer.name)
        .map_err(display)?;
    let spoken = if spoken.is_empty() {
        "访客"
    } else {
        spoken.as_str()
    };
    use danmakuvoice_engine::model::EventKind;
    let message = match viewer.event {
        Some(event) if event.kind == EventKind::Gift => format!(
            "送出 {}{}",
            if event.gift_name.is_empty() {
                "礼物"
            } else {
                &event.gift_name
            },
            if event.quantity > 1 {
                format!(" × {}", event.quantity)
            } else {
                String::new()
            }
        ),
        Some(event) if event.kind == EventKind::Guard => format!(
            "开通了{}",
            if event.guard_name.is_empty() {
                "大航海"
            } else {
                &event.guard_name
            }
        ),
        Some(event) if !event.message.is_empty() => event.message.clone(),
        _ => "你好，欢迎来到直播间。".into(),
    };
    Ok::<_, String>((id, format!("{spoken}：{message}")))
}

enum Target {
    Lake(LakeAudition),
    Asset(String),
}

#[cfg(test)]
#[test]
fn viewer_sample_uses_uid_and_selected_body_with_name_scoped_reading() {
    use danmakuvoice_engine::{
        model::{LiveEvent, VoiceBinding},
        rules::{Replacement, RuleSet},
    };
    let rules = RuleSet {
        default_preset_id: Some("default".into()),
        user_words: vec![Replacement {
            from: "同名".into(),
            to: "小星".into(),
        }],
        ..RuleSet::default()
    };
    let mut records = [crate::preview_bindings::BindingRecord {
        id: "record".into(),
        binding: VoiceBinding {
            platform: "bilibili".into(),
            user_id: Some(2),
            user_name: Some("同名".into()),
            legacy_user_name: None,
            preset_id: "special".into(),
            enabled: true,
        },
    }];
    let selected = LiveEvent::danmaku(77, Some(2), "同名", "选中的消息");
    assert_eq!(
        viewer_sample((&selected).into(), &rules, &records).unwrap(),
        ("special".into(), "小星：选中的消息".into())
    );
    let other = LiveEvent::danmaku(77, Some(1), "同名", "");
    assert_eq!(
        viewer_sample((&other).into(), &rules, &records).unwrap(),
        ("default".into(), "小星：你好，欢迎来到直播间。".into())
    );
    let mut scoped = rules.clone();
    scoped.viewer_readings.insert(
        2,
        Replacement {
            from: "同名".into(),
            to: "星辰".into(),
        },
    );
    assert_eq!(
        viewer_sample((&selected).into(), &scoped, &records).unwrap(),
        ("special".into(), "星辰：选中的消息".into())
    );
    assert_eq!(
        viewer_sample((&other).into(), &scoped, &records).unwrap(),
        ("default".into(), "小星：你好，欢迎来到直播间。".into())
    );
    let ranked = ViewerRef {
        uid: Some(2),
        name: "同名",
        event: None,
    };
    assert_eq!(
        viewer_sample(ranked, &scoped, &records).unwrap(),
        ("special".into(), "星辰：你好，欢迎来到直播间。".into())
    );
    records[0].binding.enabled = false;
    assert_eq!(
        viewer_sample((&selected).into(), &rules, &records)
            .unwrap()
            .0,
        "default"
    );
}

impl super::Controller {
    // None for the preset ID means an online catalog or an unsaved Fish model.
    // Keep the user's exact spelling and spacing. RulePreview::voice_audition
    // validates the final text on all three paths before audio is opened.
    fn voice_sample_text<'a>(
        &self,
        preset_id: Option<&str>,
        custom: Option<&'a str>,
    ) -> Result<&'a str, String> {
        const ZH: &str = "你好，欢迎来到直播间。";
        const EN: &str = "Hello, welcome to the stream.";
        if let Some(text) = custom.filter(|text| !text.trim().is_empty()) {
            return Ok(text);
        }
        if self.prefs.language != danmakuvoice_engine::storage::LanguagePreference::English {
            return Ok(ZH);
        }
        let Some(id) = preset_id else {
            return Ok(EN);
        };
        let preset = self
            .store
            .presets()
            .map_err(display)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("Voice preset was removed")?;
        if preset.provider != Provider::GptSovits {
            return Ok(EN);
        }
        let Some(settings) = preset.sovits else {
            return Ok(ZH);
        };
        let mut language = settings.text_language;
        if let (Some(gpt_weights_path), Some(sovits_weights_path)) =
            (settings.gpt_weights_path, settings.sovits_weights_path)
        {
            let role = danmakuvoice_engine::voice_library::ReferenceRole::GptSovits {
                gpt_weights_path,
                sovits_weights_path,
            };
            if let Some(reference) = self
                .store
                .reference_profile(&preset.connection_id, &role)
                .map_err(display)?
            {
                language = reference.text_language;
            }
        }
        Ok(if matches!(language.as_str(), "en" | "auto") {
            EN
        } else {
            ZH
        })
    }

    fn prepare_preset_sample(
        &mut self,
        id: &str,
        text: &str,
        _output: &AuditionOutput,
    ) -> Result<(super::RulePreview, std::sync::Arc<PreparedPlayback>), String> {
        if !self.saved_account_qr {
            return Err(
                "离线档案无法连接语音服务 / This offline profile cannot contact a voice service"
                    .into(),
            );
        }
        let preview = self
            .store
            .voice_audition_preview(id, text)
            .map_err(display)?;
        #[cfg(feature = "qa-audio-output")]
        if let AuditionOutput::CatalogFixture(_, mock) = _output {
            let plan = mock(&preview)?;
            return Ok((preview, plan));
        }
        let device = if preview
            .voice
            .as_ref()
            .is_some_and(|v| v.provider == Provider::Doubao)
        {
            Some(self.store.load_or_create_dobao_device().map_err(display)?)
        } else {
            None
        };
        let plan = PreparedPlayback::from_store(&self.store, &preview, device.as_ref())
            .map_err(display)?;
        Ok((preview, plan))
    }
}

impl OfflinePreview {
    /// A manual resume clears only a recoverable provider pause. It neither
    /// enqueues a request nor updates the credential or selected voice.
    pub async fn resume_doubao(&self, revision: u64) -> Result<Value, String> {
        let _change = self.changes.lock().await;
        {
            let state = self.app.lock()?;
            if !state.saved_account_qr || state.shutdown.is_cancelled() {
                return Err("当前档案无法恢复豆包 / Unavailable in this profile".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != revision {
                return Err("声音设置已更新 / Voice settings changed".into());
            }
            if !state
                .store
                .connections()
                .map_err(display)?
                .iter()
                .any(|c| c.settings.provider() == Provider::Doubao && c.has_credential)
            {
                return Err("请先登录豆包 / Sign in to Doubao first".into());
            }
        }
        self.app
            .dispatch("doubao.resume", serde_json::json!({}))
            .await
    }

    pub async fn audition_asset(
        &self,
        request: AssetAudition,
        output: &AuditionOutput,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        self.play_audition(
            Target::Asset(request.asset_id),
            request.revision,
            None,
            output,
            cancel,
        )
        .await
    }

    pub async fn audition_lake(
        &self,
        target: LakeAudition,
        revision: u64,
        output: &AuditionOutput,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        self.audition_lake_with_text(target, revision, None, output, cancel)
            .await
    }

    /// Reuse the current editor sample for a preset, catalog voice or Fish draft.
    /// Blank samples use the automatic language. An explicit PresetText, a
    /// viewer's message and the speaker test have their own immutable content.
    pub async fn audition_lake_with_text(
        &self,
        target: LakeAudition,
        revision: u64,
        text: Option<&str>,
        output: &AuditionOutput,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        self.play_audition(Target::Lake(target), revision, text, output, cancel)
            .await
    }

    async fn play_audition(
        &self,
        target: Target,
        revision: u64,
        custom: Option<&str>,
        output: &AuditionOutput,
        cancel: CancellationToken,
    ) -> Result<(), String> {
        let (scheduler, id) = {
            let _change = self.changes.lock().await;
            let audience = match &target {
                Target::Lake(LakeAudition::Viewer {
                    session,
                    origin: ViewerOrigin::Audience(target),
                }) => Some((session.clone(), *target)),
                _ => None,
            };
            let (scheduler, preview, plan) = {
                let mut state = self.app.lock()?;
                if !state.isolated_preview
                    || !state.network_disabled
                    || state.shutdown.is_cancelled()
                    || state.stopping
                    || state.reconfiguring
                    || state.connecting
                    || cancel.is_cancelled()
                {
                    return Err("当前状态无法试听 / Preview unavailable".into());
                }
                if state.config_snapshot.is_none() || state.config_revision != revision {
                    return Err("设置已更改，请重试 / Settings changed; retry".into());
                }
                let volume = state.prefs.playback_volume();
                if volume <= 0.0 {
                    return Err(
                        "请先取消静音并调高主音量 / Unmute and raise the volume first".into(),
                    );
                }
                let (preview, plan) = match target {
                    Target::Asset(id) => state.prepare_asset_audition(&id)?,
                    Target::Lake(LakeAudition::Tone) => PreparedPlayback::output_test(),
                    Target::Lake(LakeAudition::Catalog { connection, voice }) => {
                        if !state.saved_account_qr
                            || super::dobao::DoubaoClient::login_rejected()
                            || !state
                                .store
                                .connections()
                                .map_err(display)?
                                .iter()
                                .any(|entry| {
                                    entry.id == connection
                                        && entry.settings.provider() == Provider::Doubao
                                        && entry.has_credential
                                })
                            || !super::dobao::voice_catalog()
                                .iter()
                                .any(|entry| entry.id == voice)
                        {
                            return Err("目录声音不可用，请刷新或重新登录".into());
                        }
                        let text = state.voice_sample_text(None, custom)?;
                        let saved =
                            state
                                .store
                                .presets()
                                .map_err(display)?
                                .into_iter()
                                .find(|preset| {
                                    preset.connection_id == connection
                                        && preset.provider == Provider::Doubao
                                        && super::dobao::normalize_voice_id(&preset.voice_id)
                                            .ok()
                                            .as_deref()
                                            == Some(voice.as_str())
                                });
                        let preview = if let Some(saved) = saved {
                            state
                                .store
                                .voice_audition_preview(&saved.id, text)
                                .map_err(display)?
                        } else {
                            super::catalog_audition_preview(
                                &state.store,
                                &serde_json::json!({
                                    "connection_id": connection, "voice_id": voice, "text": text
                                }),
                            )?
                        };
                        let plan = match output {
                            #[cfg(feature = "qa-audio-output")]
                            AuditionOutput::CatalogFixture(_, mock) => mock(&preview)?,
                            _ => {
                                let device =
                                    state.store.load_or_create_dobao_device().map_err(display)?;
                                PreparedPlayback::from_store(&state.store, &preview, Some(&device))
                                    .map_err(display)?
                            }
                        };
                        (preview, plan)
                    }
                    Target::Lake(LakeAudition::FishDraft { connection, model }) => {
                        super::native_fish::check(&state, revision)?;
                        let model = super::fish::normalize_voice_id(&model).map_err(display)?;
                        if !state.store.connections().map_err(display)?.iter().any(|c| {
                            c.id == connection
                                && c.has_credential
                                && c.settings.provider() == Provider::FishAudio
                        }) {
                            return Err("请先验证 Fish Audio API Key".into());
                        }
                        let preset = danmakuvoice_engine::model::VoicePreset {
                            id: "fish-draft".into(),
                            name: "Fish Audio".into(),
                            connection_id: connection,
                            provider: Provider::FishAudio,
                            voice_id: model,
                            speed: 1.,
                            volume: 1.,
                            sovits: None,
                        };
                        let preview = danmakuvoice_engine::rules::RulePreview::voice_audition(
                            preset,
                            state.voice_sample_text(None, custom)?,
                        )
                        .map_err(display)?;
                        let plan = PreparedPlayback::from_store(&state.store, &preview, None)
                            .map_err(display)?;
                        #[cfg(feature = "qa-audio-output")]
                        let plan = if let Some(port) = self.fish_fixture {
                            std::sync::Arc::new(
                                std::sync::Arc::try_unwrap(plan)
                                    .map_err(|_| "共享的试听计划")?
                                    .fish_fixture(port)
                                    .map_err(display)?,
                            )
                        } else {
                            plan
                        };
                        (preview, plan)
                    }
                    Target::Lake(LakeAudition::Preset(id)) => {
                        let text = state.voice_sample_text(Some(&id), custom)?;
                        state.prepare_preset_sample(&id, text, output)?
                    }
                    Target::Lake(LakeAudition::PresetText { id, text }) => {
                        state.prepare_preset_sample(&id, &text, output)?
                    }
                    Target::Lake(LakeAudition::Viewer { session, origin }) => {
                        let rules = state.store.load_rules().map_err(display)?;
                        let records = state.store.binding_records().map_err(display)?;
                        let (id, text) = origin.with_viewer(
                            &mut state,
                            self.instance_id,
                            &session,
                            |_, viewer| viewer_sample(viewer, &rules, &records),
                        )?;
                        state.prepare_preset_sample(&id, &text, output)?
                    }
                };
                let scheduler = match output {
                    AuditionOutput::SelectedDevice => state.ensure_audio()?,
                    #[cfg(feature = "qa-audio-output")]
                    AuditionOutput::Memory(writer) | AuditionOutput::CatalogFixture(writer, _) => {
                        writer.set_master_volume(volume);
                        if state.scheduler.is_none() {
                            // The packaged decoder is a Windows PE. Linux headless QA
                            // uses a fixed system decoder only on this memory-output path.
                            // Do not change selected-device or Windows package validation.
                            #[cfg(target_os = "linux")]
                            let path = std::path::PathBuf::from("/usr/bin/ffmpeg");
                            #[cfg(not(target_os = "linux"))]
                            let path = crate::embedded_ffmpeg::ensure(self._profile.path())?;
                            let executor = danmakuvoice_engine::playback::PlaybackExecutor::new(
                                writer.clone(),
                                &path,
                            )
                            .map_err(display)?;
                            state.scheduler = Some(danmakuvoice_engine::scheduler::spawn(
                                std::sync::Arc::new(executor),
                            ));
                        }
                        state.scheduler.clone().ok_or("缺少内存调度器")?
                    }
                };
                (scheduler, preview, plan)
            };
            scheduler.start().await?;
            if let Some((history, target)) = audience {
                if cancel.is_cancelled() {
                    return Err("试听已取消 / Preview cancelled".into());
                }
                let state = self.app.lock()?;
                target.resolve(&state, self.instance_id, &history)?;
            }
            let id = scheduler
                .submit_prepared(preview, JobOrigin::Audition, plan)
                .await
                .map_err(|e| format!("无法排入试听队列 / Cannot queue preview: {e:?}"))?;
            (scheduler, id)
        };
        wait_audition(scheduler, id, cancel).await
    }
}

async fn wait_audition(
    scheduler: SchedulerHandle,
    id: u64,
    cancel: CancellationToken,
) -> Result<(), String> {
    let mut updates = scheduler.state();
    loop {
        if let Some(record) = updates
            .borrow_and_update()
            .history
            .iter()
            .find(|r| r.id == id)
        {
            return match record.state {
                JobState::Played => Ok(()),
                JobState::Failed => Err(record.detail.clone()),
                _ => Err("试听已取消 / Preview cancelled".into()),
            };
        }
        // A fast-running queue can evict old entries from its bounded history.
        // Once this ID is absent from all three lists there is no later receipt.
        {
            let snapshot = updates.borrow();
            if snapshot.current.as_ref().is_none_or(|j| j.id != id)
                && !snapshot.pending.iter().any(|j| j.id == id)
                && !snapshot.history.iter().any(|j| j.id == id)
            {
                return Err("试听回执已过期 / Preview receipt expired".into());
            }
        }
        tokio::select! {
            _=cancel.cancelled()=> {
                scheduler.cancel_job(id).await?;
                return Err("试听已取消 / Preview cancelled".into())
            }
            result=updates.changed()=> { result.map_err(|_|"试听队列已关闭 / Preview queue closed")?; }
        }
    }
}

impl OfflinePreview {
    pub async fn edit_sounds(&self, edit: SoundEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        {
            let mut state = self.app.lock()?;
            if !state.isolated_preview || !state.network_disabled || state.shutdown.is_cancelled() {
                return Err("关键词音效设置需要正在运行的隔离离线档案".into());
            }
            if state.config_snapshot.is_none() || state.config_revision != edit.revision {
                return Err("关键词音效设置已更新，请重读后重试".into());
            }
            match edit.change {
                SoundChange::Import(source) => {
                    check_source(&source)?;
                    let name = source
                        .file_stem()
                        .and_then(|name| name.to_str())
                        .filter(|name| !name.trim().is_empty())
                        .ok_or("音效文件名无效")?;
                    state.store.import_asset(&source, name).map_err(display)?;
                }
                SoundChange::Replace { id, source } => {
                    check_source(&source)?;
                    state.store.replace_asset(&id, &source).map_err(display)?;
                }
                SoundChange::DeleteAsset(id) => state.store.delete_asset(&id).map_err(display)?,
                SoundChange::SaveRule { row, mut rule } => {
                    rule.trigger = rule.trigger.trim().to_owned();
                    let mut rules = state.store.load_rules().map_err(display)?;
                    if let Some(index) = row {
                        let slot = rules.sounds.get_mut(index).ok_or("关键词音效规则不存在")?;
                        *slot = rule;
                    } else {
                        rules.sounds.push(rule);
                    }
                    state.store.save_rules(&rules).map_err(display)?;
                }
                SoundChange::RemoveRule(index) => {
                    let mut rules = state.store.load_rules().map_err(display)?;
                    if index >= rules.sounds.len() {
                        return Err("关键词音效规则不存在".into());
                    }
                    rules.sounds.remove(index);
                    state.store.save_rules(&rules).map_err(display)?;
                }
            }
            state.config_snapshot = None;
        }
        self.app.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LanguagePreference, preview_presets::DEMO_PRESET_ID};
    use danmakuvoice_engine::{model::LiveEvent, rules::PlanPart, storage::DataStore};

    #[tokio::test]
    async fn shared_voice_sample_uses_ui_or_reference_language_and_keeps_the_engine_limits() {
        let preview = OfflinePreview::open().unwrap();
        preview.ensure_demo_preset().await.unwrap();
        let mut state = preview.app.lock().unwrap();
        let zh = "你好，欢迎来到直播间。";
        let en = "Hello, welcome to the stream.";
        state.prefs.language = LanguagePreference::Chinese;
        assert_eq!(state.voice_sample_text(None, None).unwrap(), zh);
        state.prefs.language = LanguagePreference::English;
        for blank in [None, Some(""), Some(" \t　")] {
            // The catalog and draft have no reference language. The demo
            // GPT-SoVITS preset uses the Chinese fallback.
            assert_eq!(state.voice_sample_text(None, blank).unwrap(), en);
            assert_eq!(
                state
                    .voice_sample_text(Some(DEMO_PRESET_ID), blank)
                    .unwrap(),
                zh
            );
        }
        let custom = "  你好 hello  ";
        for id in [None, Some(DEMO_PRESET_ID)] {
            assert_eq!(state.voice_sample_text(id, Some(custom)).unwrap(), custom);
        }
        let sample = |text: &str| {
            let text = state
                .voice_sample_text(Some(DEMO_PRESET_ID), Some(text))
                .unwrap();
            state.store.voice_audition_preview(DEMO_PRESET_ID, text)
        };
        assert_eq!(sample(custom).unwrap().final_text, custom);
        assert!(sample(&"声".repeat(2000)).is_ok());
        assert!(sample(&"声".repeat(2001)).is_err());
        assert!(sample("line\nbreak").is_err());
        assert!(state.scheduler.is_none());
    }

    #[cfg(feature = "qa-audio-output")]
    #[tokio::test]
    async fn shared_voice_sample_preserves_legacy_and_explicit_preset_requests() {
        let root = tempfile::tempdir().unwrap();
        let preview = OfflinePreview::open_account_profile(Some(root.path())).unwrap();
        let snapshot = preview.ensure_demo_preset().await.unwrap();
        let revision = snapshot["config_revision"].as_u64().unwrap();
        // Inspect the prepared rule, then stop before a provider or output is opened.
        let output = AuditionOutput::CatalogFixture(
            danmakuvoice_engine::audio::AudioWriter::memory_fixture(24_000, 512),
            |rule| {
                Err(match rule.final_text.as_str() {
                    "你好，欢迎来到直播间。" => "automatic",
                    "  editor  " => "custom",
                    "explicit" => "explicit",
                    _ => "unexpected",
                }
                .to_owned())
            },
        );
        let preset = || LakeAudition::Preset(DEMO_PRESET_ID.to_owned());
        assert_eq!(
            preview
                .audition_lake(preset(), revision, &output, CancellationToken::new())
                .await
                .unwrap_err(),
            "automatic"
        );
        for (target, expected) in [
            (preset(), "custom"),
            (
                LakeAudition::PresetText {
                    id: DEMO_PRESET_ID.to_owned(),
                    text: "explicit".to_owned(),
                },
                "explicit",
            ),
        ] {
            assert_eq!(
                preview
                    .audition_lake_with_text(
                        target,
                        revision,
                        Some("  editor  "),
                        &output,
                        CancellationToken::new()
                    )
                    .await
                    .unwrap_err(),
                expected
            );
        }
        assert!(preview.app.lock().unwrap().scheduler.is_none());
    }

    #[tokio::test]
    async fn managed_sound_settings_keep_legacy_rule_and_file_lifetimes() {
        let preview = OfflinePreview::open().unwrap();
        let source = tempfile::tempdir().unwrap();
        let first = source.path().join("水花.wav");
        let replacement = source.path().join("替换.mp3");
        // Storage is format-preserving. Decoder fixtures are exercised in the engine.
        std::fs::write(&first, b"original fixture").unwrap();
        std::fs::write(&replacement, b"replacement fixture").unwrap();
        let rev = |snapshot: &Value| snapshot["config_revision"].as_u64().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let edit = |snapshot: &Value, change| SoundEdit {
            revision: rev(snapshot),
            change,
        };
        let imported = preview
            .edit_sounds(edit(&before, SoundChange::Import(first.clone())))
            .await
            .unwrap();
        assert_eq!(imported["assets"][0]["name"], "水花");
        let id = imported["assets"][0]["id"].as_str().unwrap().to_owned();
        assert!(
            preview
                .edit_sounds(edit(&before, SoundChange::Import(first)))
                .await
                .is_err()
        );
        let rule = SoundRule {
            trigger: "水花".into(),
            asset_id: id.clone(),
        };
        let bound = preview
            .edit_sounds(edit(
                &imported,
                SoundChange::SaveRule {
                    row: None,
                    rule: rule.clone(),
                },
            ))
            .await
            .unwrap();
        let old_path = preview.app.lock().unwrap().store.asset_path(&id).unwrap();
        assert!(
            preview
                .edit_sounds(edit(&bound, SoundChange::DeleteAsset(id.clone())))
                .await
                .is_err()
        );
        let wrong = SoundRule {
            trigger: "改词".into(),
            asset_id: "missing".into(),
        };
        assert!(
            preview
                .edit_sounds(edit(
                    &bound,
                    SoundChange::SaveRule {
                        row: Some(0),
                        rule: wrong
                    }
                ))
                .await
                .is_err()
        );
        assert_eq!(preview.snapshot_since(None).unwrap(), bound);
        let replaced = preview
            .edit_sounds(edit(
                &bound,
                SoundChange::Replace {
                    id: id.clone(),
                    source: replacement,
                },
            ))
            .await
            .unwrap();
        assert_eq!(replaced["assets"][0]["id"], id);
        assert_eq!(replaced["rules"], bound["rules"]);
        let new_path = preview.app.lock().unwrap().store.asset_path(&id).unwrap();
        assert_ne!(old_path, new_path);
        assert_eq!(std::fs::read(&old_path).unwrap(), b"original fixture");
        let data = preview._profile.path().to_owned();
        {
            let db = DataStore::open(&data).unwrap();
            let stored = db.load_rules().unwrap();
            assert_eq!(stored.sounds, [rule]);
            let plan = stored
                .preview(&LiveEvent::danmaku(1, None, "观众", "水花"), &[], &[])
                .unwrap();
            assert!(plan.parts.contains(&PlanPart::Sound {
                trigger: "水花".into(),
                asset_id: id.clone()
            }));
        }
        let unbound = preview
            .edit_sounds(edit(&replaced, SoundChange::RemoveRule(0)))
            .await
            .unwrap();
        assert_eq!(unbound["rules"], before["rules"]);
        assert_eq!(unbound["assets"], replaced["assets"]);
        let deleted = preview
            .edit_sounds(edit(&unbound, SoundChange::DeleteAsset(id)))
            .await
            .unwrap();
        assert_eq!(deleted["assets"], before["assets"]);
        assert_eq!(deleted["queue"], before["queue"]);
        assert_eq!(std::fs::read(&new_path).unwrap(), b"replacement fixture");
        assert!(old_path.is_file());
        drop(preview);
        assert!(!data.exists());
    }
}
