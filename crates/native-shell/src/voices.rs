//! Safe, read-only projection of the actual controller voice inventory. No
//! provider clients, API keys, local paths or endpoints are retained by the view.
use danmakuvoice::PreviewAction;
use eframe::egui;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    Doubao,
    Fish,
    Dots,
    Sovits,
    Other,
}
impl Service {
    fn from_name(name: &str) -> Self {
        match name {
            "doubao" => Self::Doubao,
            "fish_audio" => Self::Fish,
            "dots" => Self::Dots,
            "gpt_sovits" => Self::Sovits,
            _ => Self::Other,
        }
    }
    fn label(self, english: bool) -> &'static str {
        match self {
            Self::Doubao if english => "Doubao",
            Self::Doubao => "豆包",
            Self::Fish => "Fish Audio",
            Self::Dots => "dots.tts",
            Self::Sovits => "GPT-SoVITS",
            Self::Other if english => "Other service",
            Self::Other => "其他服务",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Unconfigured,
    Configured,
    LoginExpired,
    Paused,
    LocalReady,
    Unavailable,
    Unknown,
}
impl Status {
    fn text(self, english: bool) -> &'static str {
        let (zh, en) = match self {
            Self::Unconfigured => ("未配置", "Not configured"),
            Self::Configured => ("已配置，未联网验证", "Configured, not verified online"),
            Self::LoginExpired => ("登录已失效", "Login expired"),
            Self::Paused => ("播报已暂停", "Speech paused"),
            Self::LocalReady => ("本地服务就绪", "Local service ready"),
            Self::Unavailable => ("本地服务未就绪", "Local service not ready"),
            Self::Unknown => ("状态未知", "Status unknown"),
        };
        if english { en } else { zh }
    }
}
#[derive(Clone, Debug)]
struct Row {
    name: String,
    service: Service,
    status: Status,
    selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VoicePanel {
    rows: Vec<Row>,
}

impl VoicePanel {
    /// Requires a FULL snapshot, not a delta where absent presets mean unchanged.
    pub fn read(s: &Value) -> Result<Self, String> {
        let presets = s["presets"].as_array().ok_or("完整快照缺少声音列表")?;
        let conns = s["connections"].as_array().ok_or("完整快照缺少连接列表")?;
        let index: HashMap<_, _> = conns
            .iter()
            .filter_map(|c| Some((c["id"].as_str()?, c)))
            .collect();
        let catalog: HashMap<_, _> = s["doubao_voices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some((v["id"].as_str()?, v["name"].as_str()?)))
            .collect();
        let selected = s["rules"]["default_preset_id"].as_str();
        let english = s["preferences"]["language"].as_str() == Some("en");
        let fallback = if english {
            "Saved voice"
        } else {
            "已保存的音色"
        };
        let mut rows = Vec::with_capacity(presets.len());
        for preset in presets {
            let id = preset["id"]
                .as_str()
                .filter(|x| !x.is_empty())
                .ok_or("声音缺少标识")?;
            let key = preset["provider"].as_str().ok_or("声音缺少服务类型")?;
            let service = Service::from_name(key);
            let voice_id = preset["voice_id"].as_str().unwrap_or("");
            let source = preset["name"].as_str().unwrap_or("");
            let name = match service {
                Service::Doubao
                    if source.is_empty() || (!voice_id.is_empty() && source.contains(voice_id)) =>
                {
                    catalog.get(voice_id).copied().unwrap_or(fallback)
                }
                Service::Sovits => {
                    let trimmed = source
                        .strip_prefix("GPT-SoVITS")
                        .and_then(|v| v.trim_start().strip_prefix('·'))
                        .map_or(source, str::trim_start);
                    if trimmed.is_empty() {
                        voice_id
                    } else {
                        trimmed
                    }
                }
                _ if source.is_empty() => fallback,
                _ => source,
            };
            let connection = preset["connection_id"]
                .as_str()
                .and_then(|id| index.get(id).copied());
            let status = match (service, connection) {
                (_, None) => Status::Unconfigured,
                (Service::Other, _) => Status::Unknown,
                (Service::Dots | Service::Sovits, Some(c)) => {
                    let cached = &s["local_services"][key];
                    match (
                        cached["endpoint"].as_str(),
                        c["settings"]["endpoint"].as_str(),
                    ) {
                        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && a != b => {
                            Status::Unknown
                        }
                        _ => match cached["state"].as_str() {
                            Some("ready") => Status::LocalReady,
                            Some("starting" | "stopped" | "checking" | "failed") => {
                                Status::Unavailable
                            }
                            _ => Status::Unknown,
                        },
                    }
                }
                (_, Some(c)) if c["has_credential"].as_bool() != Some(true) => Status::Unconfigured,
                (Service::Doubao, _) if s["doubao_login_expired"].as_bool() == Some(true) => {
                    Status::LoginExpired
                }
                (Service::Doubao, _) if s["doubao_pause_reason"].as_str().is_some() => {
                    Status::Paused
                }
                _ => Status::Configured,
            };
            rows.push(Row {
                name: name.to_owned(),
                service,
                status,
                selected: selected == Some(id),
            });
        }
        Ok(Self { rows })
    }
    pub fn current_name(&self) -> Option<&str> {
        self.rows
            .iter()
            .find(|r| r.selected)
            .map(|r| r.name.as_str())
    }
    /// No fabricated preview or clickable provider actions in the offline shell.
    pub fn ui(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
    ) -> Option<PreviewAction> {
        let mut value = speech;
        let changed = ui
            .add_enabled(
                enabled,
                egui::Checkbox::new(
                    &mut value,
                    if english {
                        "Read messages aloud"
                    } else {
                        "播报弹幕"
                    },
                ),
            )
            .changed();
        ui.separator();
        if self.rows.is_empty() {
            ui.label(if english {
                "No saved voices"
            } else {
                "还没有声音"
            });
        } else {
            egui::ScrollArea::vertical()
                .max_height(250.)
                .show(ui, |ui| {
                    for row in &self.rows {
                        ui.horizontal_wrapped(|ui| {
                            if row.selected {
                                ui.strong(if english { "Default" } else { "默认" });
                            }
                            ui.label(&row.name);
                            ui.weak(row.service.label(english));
                        });
                        ui.weak(row.status.text(english));
                        ui.separator();
                    }
                });
        }
        ui.weak(if english {
            "Offline preview: no audition or service start."
        } else {
            "离线预览不试听，也不启动语音服务。"
        });
        changed.then_some(PreviewAction::Speech(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn empty_is_empty_and_missing_is_not_empty() {
        let v = VoicePanel::read(&json!({"presets":[],"connections":[]})).unwrap();
        assert!(v.rows.is_empty());
        assert!(v.current_name().is_none());
        assert!(VoicePanel::read(&json!({"config_unchanged":true})).is_err());
    }
    #[test]
    fn preset_order_default_and_connection_status_are_distinct() {
        let data = json!({
            "presets":[
                {"id":"a","name":"catalog-id","voice_id":"catalog-id","provider":"doubao","connection_id":"da"},
                {"id":"b","name":"GPT-SoVITS · 示例","provider":"gpt_sovits","connection_id":"gs"},
                {"id":"c","name":"my Fish","provider":"fish_audio","connection_id":"missing"}],
            "rules":{"default_preset_id":"b"},"doubao_voices":[{"id":"catalog-id","name":"目录音色"}],
            "connections":[{"id":"da","has_credential":true},{"id":"gs","settings":{"endpoint":"local-b"}}],
            "local_services":{"gpt_sovits":{"endpoint":"local-a","state":"ready"}},"doubao_login_expired":true
        });
        let v = VoicePanel::read(&data).unwrap();
        assert_eq!(v.rows[0].name, "目录音色");
        assert_eq!(v.rows[0].status, Status::LoginExpired);
        assert_eq!(v.current_name(), Some("示例"));
        assert_eq!(v.rows[1].status, Status::Unknown);
        assert_eq!(v.rows[2].status, Status::Unconfigured);
    }
}
