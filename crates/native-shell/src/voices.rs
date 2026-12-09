//! Controller voice inventory and offline default selection.
use danmakuvoice::preview_presets::{DefaultPresetEdit, LocalServiceKind};
use eframe::egui;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Service {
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
    id: String,
    name: String,
    service: Service,
    status: Status,
    selected: bool,
    model_reference: bool,
    fields: Option<crate::voice_edit::Fields>,
}

#[derive(Clone, Debug)]
struct SavedConnection {
    id: String,
    provider: String,
    name: String,
    timeout: u64,
    catalog_available: bool,
    saved_voices: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct VoicePanel {
    catalog: Vec<(String, String)>,
    connections: Vec<SavedConnection>,
    pub fish_connection: Option<String>,
    rows: Vec<Row>,
    doubao_resume: bool,
    doubao_sign_in: bool,
    bindings: Vec<danmakuvoice::preview_bindings::BindingRecord>,
    service_status: [(String, bool, bool); 2],
    local_directories: [Option<String>; 2],
    local_connections: [Option<String>; 2],
}

pub enum VoiceAction {
    Manage,
    Add,
    AddCatalog(u64, String, String),
    EditConnection(u64, String, String, u64),
    Fish,
    ResumeDoubao(u64),
    BeginDoubao(u64),
    WebDoubao(u64),
    Audition(danmakuvoice::preview_sounds::LakeAudition),
    Edit(String),
    SavePreset(String, danmakuvoice::preview_presets::PresetEdit),
    RemovePreset(String),
    NewDots(String),
    ScanModels(String),
    Reference(String),
    ModelReference(String),
    Speech(bool),
    Service(
        u64,
        LocalServiceKind,
        String,
        danmakuvoice::preview_presets::LocalServiceAction,
    ),
    ChooseDirectory(u64, LocalServiceKind),
    ClearDirectory(u64, LocalServiceKind),
    AddConnection(u64, LocalServiceKind),
    Default(DefaultPresetEdit),
}

pub(crate) fn choose_voice<'a>(
    ui: &mut egui::Ui,
    preset: Option<&str>,
    has_binding: bool,
    choices: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    english: bool,
    ready: bool,
) -> Option<Option<String>> {
    let follow = if english {
        "Follow default"
    } else {
        "跟随默认"
    };
    let selected = choices
        .clone()
        .find(|(id, _)| Some(*id) == preset)
        .map_or(follow, |(_, label)| label);
    let mut change = None;
    ui.add_enabled_ui(ready, |ui| {
        egui::ComboBox::from_id_salt("viewer-voice")
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui.selectable_label(preset.is_none(), follow).clicked() && has_binding {
                    change = Some(None);
                }
                for (id, label) in choices {
                    let active = Some(id) == preset;
                    if ui
                        .push_id(id, |ui| ui.selectable_label(active, label))
                        .inner
                        .clicked()
                        && !active
                    {
                        change = Some(Some(id.to_owned()));
                    }
                }
            });
    });
    change
}

pub(crate) fn picker_rect(window: egui::Rect, dock: egui::Rect, rows: usize) -> egui::Rect {
    let mut panel = danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Voice);
    panel.max.y = dock.top() - 8.;
    panel.min.y = (panel.bottom() - (170. + 28. * rows.min(6) as f32)).max(window.top() + 48.);
    panel
}

pub(crate) fn audition_status(ui: &mut egui::Ui, bridge: &crate::bridge::Bridge, english: bool) {
    if let Some(error) = &bridge.error {
        ui.label(error);
    }
    if let Some(cancel) = &bridge.lake_cancel {
        if ui
            .button(if english {
                "Cancel preview"
            } else {
                "取消试听"
            })
            .clicked()
        {
            cancel.cancel();
        }
    } else if let Some(result) = &bridge.lake_result {
        ui.label(match result {
            Ok(()) => {
                if english {
                    "Preview finished"
                } else {
                    "试听完成"
                }
            }
            Err(error) => error.as_str(),
        });
    }
}
pub(crate) fn reference_file(
    ui: &mut egui::Ui,
    path: Option<&std::path::Path>,
    english: bool,
) -> egui::Response {
    let tr = |zh, en| if english { en } else { zh };
    let label = path
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or(tr("选择参考录音", "Choose reference audio"));
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 53.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let ink = ui.visuals().text_color();
    let start = rect.left() + 46.;
    let end = rect.right() - 50.;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        "┄┄",
        egui::FontId::proportional(13.),
        ink,
    );
    painter.text(
        egui::pos2(start, rect.top() + 7.),
        egui::Align2::LEFT_TOP,
        tr("参考音频", "Reference audio"),
        egui::FontId::proportional(11.),
        ui.visuals().weak_text_color(),
    );
    painter
        .with_clip_rect(
            egui::Rect::from_min_max(rect.min, egui::pos2(end.max(start), rect.bottom()))
                .intersect(ui.clip_rect()),
        )
        .text(
            egui::pos2(start, rect.bottom() - 7.),
            egui::Align2::LEFT_BOTTOM,
            label,
            egui::FontId::proportional(14.),
            ink,
        );
    painter.text(
        rect.right_center(),
        egui::Align2::RIGHT_CENTER,
        if path.is_some() {
            tr("更换", "Replace")
        } else {
            tr("选择", "Select")
        },
        egui::FontId::proportional(13.),
        ink,
    );
    painter.hline(
        rect.x_range(),
        rect.bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            2.,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    if let Some(path) = path {
        response.on_hover_text(path.display().to_string())
    } else {
        response
    }
}

pub(crate) fn line_field(ui: &mut egui::Ui, field: egui::TextEdit<'_>) -> egui::Response {
    let response = ui.add(
        field
            .frame(egui::Frame::NONE)
            .desired_width(ui.available_width()),
    );
    ui.painter().line_segment(
        [response.rect.left_bottom(), response.rect.right_bottom()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    response
}

pub(crate) fn style_form(ui: &mut egui::Ui) {
    let ink = ui.visuals().text_color();
    let width = ui.available_width();
    let spacing = ui.spacing_mut();
    spacing.item_spacing = egui::vec2(8., 7.);
    spacing.button_padding = egui::vec2(10., 4.);
    spacing.interact_size.y = 26.;
    spacing.slider_width = (width * 0.55).clamp(90., 220.);
    ui.style_mut().text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(20., egui::FontFamily::Name(crate::fonts::BOLD.into())),
    );
    let widgets = &mut ui.visuals_mut().widgets;
    for (visual, alpha) in [
        (&mut widgets.inactive, 0.08),
        (&mut widgets.hovered, 0.16),
        (&mut widgets.active, 0.23),
    ] {
        visual.weak_bg_fill = ink.gamma_multiply(alpha);
        visual.corner_radius = egui::CornerRadius::same(12);
    }
}

pub(crate) fn sheet_body<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt("voice-sheet-body")
        .auto_shrink([false, true])
        .show(ui, draw)
        .inner
}

impl VoicePanel {
    pub fn count(&self) -> usize {
        self.rows.len()
    }
    pub fn reading_voices(
        &self,
        aliases: &[danmakuvoice::preview_readings::ReadingPair],
    ) -> crate::readings::ReadingVoices {
        let aliases: std::collections::HashSet<_> =
            aliases.iter().map(|pair| pair.from.as_str()).collect();
        let names: HashMap<_, _> = self.rows.iter().map(|row| (&row.id, &row.name)).collect();
        let mut voices = crate::readings::ReadingVoices {
            choices: self
                .rows
                .iter()
                .map(|row| (row.id.clone(), row.name.clone()))
                .collect(),
            ..Default::default()
        };
        for record in &self.bindings {
            let binding = &record.binding;
            let voice = names
                .get(&binding.preset_id)
                .map_or("", |name| name.as_str());
            let voice = crate::readings::BoundVoice {
                id: record.id.clone(),
                preset_id: binding.preset_id.clone(),
                enabled: binding.enabled,
                label: voice.to_owned(),
            };
            if binding.user_id.is_none()
                && let Some(name) = binding.user_name.as_deref()
                && aliases.contains(name)
                && !voices.named.contains_key(name)
            {
                voices.named.insert(name.to_owned(), voice);
                continue;
            }
            let name = binding
                .user_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(binding
                    .legacy_user_name
                    .as_deref()
                    .filter(|s| !s.is_empty()));
            let label = match (name, binding.user_id) {
                (Some(name), Some(uid)) => format!("{name} · UID {uid}"),
                (Some(name), None) => name.to_owned(),
                (None, Some(uid)) => format!("UID {uid}"),
                (None, None) => continue,
            };
            voices.unmatched.push((label, voice));
        }
        voices
    }
    pub fn fields(&self, id: &str) -> Option<&crate::voice_edit::Fields> {
        self.rows.iter().find(|r| r.id == id)?.fields.as_ref()
    }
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
                fields: crate::voice_edit::Fields::from_row(preset),
                id: id.to_owned(),
                name: name.to_owned(),
                service,
                status,
                selected: selected == Some(id),
                model_reference: service == Service::Sovits
                    && ["gpt_weights_path", "sovits_weights_path"]
                        .iter()
                        .all(|key| {
                            preset["sovits"][key]
                                .as_str()
                                .is_some_and(|s| !s.trim().is_empty())
                        }),
            });
        }
        let local_connections = ["dots", "gpt_sovits"].map(|provider| {
            let preferred = s["rules"]["preferred_presets"][provider].as_str();
            let candidates = || presets.iter().filter(|p| p["provider"] == provider);
            let chosen = candidates()
                .find(|p| preferred == p["id"].as_str())
                .or_else(|| candidates().find(|p| selected == p["id"].as_str()))
                .or_else(|| candidates().next())
                .and_then(|p| p["connection_id"].as_str())
                .and_then(|id| index.get(id).copied())
                .filter(|c| c["settings"]["provider"] == provider);
            chosen
                .or_else(|| conns.iter().find(|c| c["settings"]["provider"] == provider))
                .and_then(|c| c["id"].as_str())
                .map(str::to_owned)
        });
        let bindings = s
            .get("bindings")
            .map(|b| serde_json::from_value(b.clone()))
            .transpose()
            .map_err(|_| "观众声音绑定格式无效")?
            .unwrap_or_default();
        Ok(Self {
            catalog: s["doubao_voices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|voice| {
                    Some((
                        voice["id"].as_str()?.to_owned(),
                        voice["name"].as_str()?.to_owned(),
                    ))
                })
                .collect(),
            connections: conns
                .iter()
                .filter_map(|entry| {
                    let provider = entry["settings"]["provider"].as_str()?;
                    let id = entry["id"].as_str()?;
                    matches!(provider, "dots" | "gpt_sovits" | "doubao").then_some(
                        SavedConnection {
                            id: id.to_owned(),
                            provider: provider.to_owned(),
                            name: entry["name"].as_str()?.to_owned(),
                            timeout: entry["settings"]["timeout_secs"].as_u64()?,
                            saved_voices: presets
                                .iter()
                                .filter(|preset| {
                                    preset["connection_id"] == id && preset["provider"] == "doubao"
                                })
                                .filter_map(|preset| Some(preset["voice_id"].as_str()?.to_owned()))
                                .collect(),
                            catalog_available: provider == "doubao"
                                && entry["has_credential"] == true
                                && s["doubao_login_expired"] != true,
                        },
                    )
                })
                .collect(),
            bindings,
            doubao_sign_in: s["native_doubao_sign_in"].as_bool() == Some(true),
            fish_connection: conns
                .iter()
                .find(|c| c["settings"]["provider"] == "fish_audio" && c["has_credential"] == true)
                .and_then(|c| c["id"].as_str())
                .map(str::to_owned),
            doubao_resume: matches!(
                s["doubao_pause_reason"].as_str(),
                Some("rate_limited" | "account_blocked")
            ) && s["doubao_login_expired"].as_bool() != Some(true)
                && conns
                    .iter()
                    .any(|c| c["settings"]["provider"] == "doubao" && c["has_credential"] == true),
            rows,
            service_status: ["dots", "gpt_sovits"].map(|key| {
                let slot = &s["local_services"][key];
                (
                    slot["message"].as_str().unwrap_or_default().to_owned(),
                    slot["owned"] == true,
                    matches!(slot["state"].as_str(), Some("starting" | "checking")),
                )
            }),
            local_directories: ["dots", "gpt_sovits"].map(|key| {
                s["local_services"][key]["directory"]
                    .as_str()
                    .map(str::to_owned)
            }),
            local_connections,
        })
    }
    pub fn viewer_choice(
        &self,
        ui: &mut egui::Ui,
        uid: Option<u64>,
        name: &str,
        english: bool,
        ready: bool,
    ) -> Option<Option<String>> {
        let record = danmakuvoice::preview_bindings::viewer_record(&self.bindings, uid, name);
        let preset = record
            .filter(|r| r.binding.enabled)
            .map(|r| r.binding.preset_id.as_str());
        let mut change = None;
        let width = ui.available_width().clamp(1., 304.);
        let follow = if english {
            "Follow default"
        } else {
            "跟随默认"
        };
        ui.vertical(|ui| {
            ui.set_width(width);
            // Reserve the list height in the surrounding horizontal identity row.
            ui.set_height(44. * (self.rows.len().min(3) + 1) as f32 - 2.);
            ui.visuals_mut().selection.bg_fill = ui.visuals().widgets.active.bg_fill;
            egui::ScrollArea::vertical()
                .id_salt("viewer-voice-rows")
                .max_height(174.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    let width = ui.available_width();
                    let choice = |ui: &mut egui::Ui,
                                  label: &str,
                                  service: Option<Service>,
                                  selected: bool| {
                        let mut button = egui::Button::new(label)
                            .selected(selected)
                            .frame_when_inactive(selected)
                            .min_size(egui::vec2(width, 42.))
                            .corner_radius(8)
                            .truncate();
                        if let Some(service) = service {
                            button = button.right_text(
                                egui::RichText::new(service.label(english)).small().weak(),
                            );
                        }
                        ui.add_enabled(ready, button)
                    };
                    if choice(ui, follow, None, preset.is_none()).clicked() && record.is_some() {
                        change = Some(None);
                    }
                    for row in &self.rows {
                        let selected = preset == Some(row.id.as_str());
                        let response = ui
                            .push_id(&row.id, |ui| {
                                choice(ui, &row.name, Some(row.service), selected)
                            })
                            .inner
                            .on_hover_text(format!(
                                "{} · {}",
                                row.name,
                                row.service.label(english)
                            ));
                        if response.clicked() && !selected {
                            change = Some(Some(row.id.clone()));
                        }
                    }
                });
        });
        change
    }
    pub fn service_starting(&self) -> bool {
        self.service_status.iter().any(|(_, _, starting)| *starting)
    }
    pub fn current_name(&self) -> Option<&str> {
        self.rows
            .iter()
            .find(|r| r.selected)
            .map(|r| r.name.as_str())
    }
    #[cfg(test)]
    pub fn ui(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
        revision: u64,
    ) -> Option<VoiceAction> {
        self.draw(
            ui,
            english,
            enabled,
            speech,
            revision,
            |_, _| {},
            |_, _| None,
        )
    }

    pub fn management(
        &self,
        child: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
        revision: u64,
        audition_text: &mut Option<String>,
        expanded: Option<&str>,
        editor: &mut crate::voice_edit::Editor,
    ) -> Option<VoiceAction> {
        let tr = |zh, en| if english { en } else { zh };
        let mut preview = None;
        let mut sample = audition_text.clone().unwrap_or_else(|| {
            tr("你好，欢迎来到直播间。", "Hello, welcome to the stream.").into()
        });
        if let Some(row) = self.rows.iter().find(|row| row.selected) {
            child.weak(tr("弹幕默认用", "Default chat voice"));
            child.add_space(5.);
            child.horizontal(|ui| {
                let width = (ui.available_width() - 64.).max(60.);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 68.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&row.name).font(
                                egui::FontId::new(
                                    31.,
                                    egui::FontFamily::Name(crate::fonts::BOLD.into()),
                                ),
                            ))
                            .truncate(),
                        )
                        .on_hover_text(&row.name);
                        let speed = row.fields.as_ref().map_or(1., |f| f.speed);
                        ui.weak(format!(
                            "{} · {speed:.1}× {}",
                            row.service.label(english),
                            tr("语速", "Speech speed")
                        ));
                    },
                );
                let play = ui.add_enabled(
                    enabled && !editor.unsaved() && !sample.trim().is_empty(),
                    egui::Button::new("▷")
                        .min_size(egui::vec2(51., 51.))
                        .corner_radius(26.)
                        .fill(ui.visuals().selection.stroke.color.gamma_multiply(0.5)),
                );
                play.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        play.enabled(),
                        tr("试听", "Preview"),
                    )
                });
                if play.on_hover_text(tr("试听", "Preview")).clicked() {
                    preview = Some(VoiceAction::Audition(
                        danmakuvoice::preview_sounds::LakeAudition::Preset(row.id.clone()),
                    ));
                }
            });
            child.add_space(9.);
            let (wave, _) = child.allocate_exact_size(
                egui::vec2(child.available_width(), 36.),
                egui::Sense::hover(),
            );
            for n in 0..54 {
                let i = n as f32;
                let x = wave.left() + (i + 0.5) * wave.width() / 54.;
                let h = 2.5 + (i * 0.63).sin().abs() * (i * 0.31).cos().abs() * 14.5;
                child.painter().vline(
                    x,
                    wave.center().y - h..=wave.center().y + h,
                    egui::Stroke::new(1., child.visuals().weak_text_color()),
                );
            }
            child.add_space(7.);
            if child
                .add(
                    egui::TextEdit::multiline(&mut sample)
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::new(
                            14.,
                            egui::FontFamily::Name(crate::fonts::BOLD.into()),
                        ))
                        .desired_rows(2)
                        .char_limit(2000)
                        .desired_width(child.available_width())
                        .hint_text(tr("试听文字", "Preview text")),
                )
                .changed()
            {
                *audition_text = Some(sample.clone());
            }
            child.add_space(9.);
            child.separator();
        }
        child.add_space(8.);
        let row_enabled = enabled && !editor.unsaved();
        self.draw(
            child,
            english,
            row_enabled,
            speech,
            revision,
            |_, _| {},
            |ui, id| {
                if expanded != Some(id) {
                    return None;
                }
                let fields = self.fields(id)?;
                let opening = editor.opening();
                let top = ui.cursor().min;
                if !editor.reviewing_removal(id, revision)
                    && let Some(edit) = editor.show(ui, fields, revision, english, enabled)
                {
                    return Some(VoiceAction::SavePreset(id.into(), edit));
                }
                ui.separator();
                let selected = self.rows.iter().any(|row| row.id == id && row.selected);
                let removed = ui
                    .horizontal_wrapped(|ui| {
                        if selected {
                            ui.weak(tr("这是默认声音", "This is the default voice"));
                        }
                        editor.confirm_removal(ui, id, &fields.name, revision, english, row_enabled)
                    })
                    .inner;
                if opening {
                    ui.scroll_to_rect(egui::Rect::from_two_pos(top, ui.cursor().min), None);
                }
                if removed {
                    return Some(VoiceAction::RemovePreset(id.into()));
                }
                None
            },
        )
        .or(preview)
    }

    fn draw(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
        revision: u64,
        mut witness: impl FnMut(&str, &egui::Response),
        inline: impl FnMut(&mut egui::Ui, &str) -> Option<VoiceAction>,
    ) -> Option<VoiceAction> {
        let mut action = None;
        if ui
            .horizontal(|ui| {
                ui.set_min_height(34.);
                ui.weak(format!(
                    "{}  {}",
                    if english {
                        "All voices"
                    } else {
                        "全部声音"
                    },
                    self.rows.len()
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled(
                        enabled,
                        egui::Button::new(if english { "Add voice" } else { "添加声音" })
                            .frame(false),
                    )
                })
                .inner
            })
            .inner
            .clicked()
        {
            action = Some(VoiceAction::Add);
        }
        action = self
            .rows_ui(ui, english, enabled, revision, true, &mut witness, inline)
            .or(action);
        action = Self::speech_toggle(ui, english, enabled, speech).or(action);
        for SavedConnection {
            id,
            provider,
            name,
            timeout,
            ..
        } in &self.connections
        {
            ui.push_id(("connection", id), |ui| {
                ui.collapsing(format!("{provider} · {name}"), |ui| {
                    let key = ui.id().with(("draft", revision));
                    let mut draft = ui
                        .data(|data| data.get_temp::<(String, u64)>(key))
                        .unwrap_or_else(|| (name.clone(), *timeout));
                    ui.label(if english {
                        "Connection name"
                    } else {
                        "连接名称"
                    });
                    ui.text_edit_singleline(&mut draft.0);
                    ui.label(if english {
                        "Timeout (seconds)"
                    } else {
                        "超时（秒）"
                    });
                    ui.add(
                        egui::DragValue::new(&mut draft.1).range(if provider == "doubao" {
                            1..=120
                        } else {
                            5..=600
                        }),
                    );
                    if ui
                        .add_enabled(
                            enabled
                                && !draft.0.trim().is_empty()
                                && (&draft.0 != name || draft.1 != *timeout),
                            egui::Button::new(if english {
                                "Save connection"
                            } else {
                                "保存连接"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(VoiceAction::EditConnection(
                            revision,
                            id.clone(),
                            draft.0.clone(),
                            draft.1,
                        ));
                    }
                    ui.data_mut(|data| data.insert_temp(key, draft));
                });
            });
        }
        self.services(ui, english, enabled, revision, None, witness)
            .or(action)
    }

    fn speech_toggle(
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
    ) -> Option<VoiceAction> {
        let mut value = speech;
        let changed = ui
            .horizontal_wrapped(|ui| {
                ui.weak(egui::RichText::new("NOW READING").small());
                ui.add_enabled(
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
                .changed()
            })
            .inner;

        ui.separator();
        changed.then_some(VoiceAction::Speech(value))
    }

    pub fn picker(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        speech: bool,
        revision: u64,
    ) -> Option<VoiceAction> {
        let mut action = Self::speech_toggle(ui, english, enabled, speech);
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 56.).max(36.);
        let choice = egui::ScrollArea::vertical()
            .id_salt("saved-picker")
            .max_height(height)
            .show(ui, |ui| {
                self.rows_ui(
                    ui,
                    english,
                    enabled,
                    revision,
                    false,
                    |_, _| {},
                    |_, _| None,
                )
            })
            .inner;
        action = choice.or(action);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if english {
                    "Manage voices"
                } else {
                    "管理声音"
                })
                .clicked()
            {
                action = Some(VoiceAction::Manage);
            }
            if ui
                .button(if english { "Add voice" } else { "添加声音" })
                .clicked()
            {
                action = Some(VoiceAction::Add);
            }
        });
        action
    }

    fn rows_ui(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        revision: u64,
        manage: bool,
        mut witness: impl FnMut(&str, &egui::Response),
        mut inline: impl FnMut(&mut egui::Ui, &str) -> Option<VoiceAction>,
    ) -> Option<VoiceAction> {
        let mut action = None;
        if self.rows.is_empty() {
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(if english {
                        "Play test tone"
                    } else {
                        "播放测试音"
                    }),
                )
                .clicked()
            {
                action = Some(VoiceAction::Audition(
                    danmakuvoice::preview_sounds::LakeAudition::Tone,
                ));
            }
            ui.label(if english {
                "No saved voices"
            } else {
                "还没有声音"
            });
        } else {
            for row in &self.rows {
                ui.horizontal_wrapped(|ui| {
                    if manage && row.fields.is_some() {
                        ui.set_row_height(52.);
                        let (badge, _) =
                            ui.allocate_exact_size(egui::vec2(28., 28.), egui::Sense::hover());
                        ui.painter().circle_filled(
                            badge.center(),
                            14.,
                            ui.visuals().selection.bg_fill.gamma_multiply(0.22),
                        );
                        if let Some(initial) = row.name.chars().next() {
                            ui.painter().text(
                                badge.center(),
                                egui::Align2::CENTER_CENTER,
                                initial,
                                egui::FontId::proportional(13.),
                                ui.visuals().text_color(),
                            );
                        }
                        if ui
                            .add_enabled(enabled, egui::Button::new(&row.name).frame(false))
                            .on_hover_text(row.status.text(english))
                            .clicked()
                        {
                            action = Some(VoiceAction::Edit(row.id.clone()));
                        }
                        if row.selected {
                            ui.weak(if english { "Default" } else { "默认" });
                        } else {
                            let choice = ui.add_enabled(
                                enabled,
                                egui::Button::new(if english {
                                    "Set as default"
                                } else {
                                    "设为默认"
                                }),
                            );
                            witness(&row.id, &choice);
                            if choice.clicked() {
                                action = Some(VoiceAction::Default(DefaultPresetEdit {
                                    revision,
                                    id: row.id.clone(),
                                }));
                            }
                        }
                    } else if row.selected {
                        ui.strong(if english { "Default" } else { "默认" });
                        ui.label(&row.name);
                    } else {
                        let choice = ui
                            .push_id(&row.id, |ui| {
                                ui.add_enabled(enabled, egui::Button::new(&row.name))
                            })
                            .inner
                            .on_hover_text(if english {
                                "Set as default"
                            } else {
                                "设为默认"
                            });
                        witness(&row.id, &choice);
                        if choice.clicked() {
                            action = Some(VoiceAction::Default(DefaultPresetEdit {
                                revision,
                                id: row.id.clone(),
                            }));
                        }
                    }
                    ui.weak(row.service.label(english));
                    if ui
                        .push_id(("audition", &row.id), |ui| {
                            ui.add_enabled(
                                enabled,
                                egui::Button::new(if english { "Preview" } else { "试听" }),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        action = Some(VoiceAction::Audition(
                            danmakuvoice::preview_sounds::LakeAudition::Preset(row.id.clone()),
                        ));
                    }
                    if manage
                        && (row.service == Service::Dots || row.model_reference)
                        && ui
                            .push_id(("dots-reference", &row.id), |ui| {
                                ui.add_enabled(
                                    enabled,
                                    egui::Button::new(if english {
                                        "Reference audio"
                                    } else {
                                        "参考录音"
                                    }),
                                )
                            })
                            .inner
                            .clicked()
                    {
                        action = Some(if row.model_reference {
                            VoiceAction::ModelReference(row.id.clone())
                        } else {
                            VoiceAction::Reference(row.id.clone())
                        });
                    }
                });
                if manage {
                    action = ui
                        .push_id(("inline", &row.id), |ui| inline(ui, &row.id))
                        .inner
                        .or(action);
                }
                ui.separator();
            }
        }
        action
    }

    pub fn tabs(&self, ui: &mut egui::Ui, english: bool, enabled: bool) -> (Service, bool) {
        let key = ui.id().with("voice-provider");
        let mut provider = ui
            .data(|data| data.get_temp::<Service>(key))
            .unwrap_or_else(|| {
                self.rows
                    .iter()
                    .find(|row| row.selected && row.service != Service::Other)
                    .map(|row| row.service)
                    .or_else(|| {
                        self.connections
                            .iter()
                            .find(|c| c.catalog_available)
                            .map(|_| Service::Doubao)
                    })
                    .or_else(|| self.fish_connection.as_ref().map(|_| Service::Fish))
                    .or_else(|| self.local_connections[0].as_ref().map(|_| Service::Dots))
                    .or_else(|| self.local_connections[1].as_ref().map(|_| Service::Sovits))
                    .unwrap_or(Service::Doubao)
            });
        let prior = provider;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 4.;
            ui.visuals_mut().selection.bg_fill = egui::Color32::TRANSPARENT;
            for service in [
                Service::Doubao,
                Service::Fish,
                Service::Sovits,
                Service::Dots,
            ] {
                let tab = ui.add_enabled(
                    enabled || provider == service,
                    egui::Button::selectable(provider == service, service.label(english)),
                );
                if tab.clicked() && enabled {
                    provider = service;
                }
                if provider == service {
                    let r = tab.rect.shrink2(egui::vec2(5., 0.));
                    ui.painter().line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        egui::Stroke::new(1., ui.visuals().text_color()),
                    );
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(key, provider));
        ui.separator();
        (provider, prior != provider)
    }

    pub fn add(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        revision: u64,
        provider: Service,
    ) -> Option<VoiceAction> {
        let (zh, en) = match provider {
            Service::Doubao if self.connections.iter().any(|c| c.catalog_available) => {
                ("挑一个声音", "Choose a voice")
            }
            Service::Doubao => ("连接豆包", "Connect to Doubao"),
            Service::Fish if self.fish_connection.is_some() => {
                ("收藏一个 Fish 声音", "Add a Fish voice")
            }
            Service::Fish => ("连接 Fish Audio", "Connect to Fish Audio"),
            Service::Dots if self.local_connections[0].is_some() => {
                ("用一段录音做一个声音", "Create a voice from a recording")
            }
            Service::Dots => ("连接 dots.tts", "Connect to dots.tts"),
            Service::Sovits if self.local_connections[1].is_some() => (
                "选择模型和参考录音",
                "Select a model and reference recording",
            ),
            Service::Sovits => ("连接 GPT-SoVITS", "Connect to GPT-SoVITS"),
            Service::Other => unreachable!("only supported providers have tabs"),
        };
        ui.add_space(8.);
        ui.heading(if english { en } else { zh });
        let mut action = self.services(ui, english, enabled, revision, Some(provider), |_, _| {});
        if provider == Service::Doubao {
            for connection in self.connections.iter().filter(|c| c.catalog_available) {
                ui.push_id(&connection.id, |ui| {
                    ui.strong(&connection.name);
                    ui.add_enabled_ui(enabled, |ui| {
                        let search_key = ui.id().with("catalog-search");
                        let mut search = ui
                            .data(|data| data.get_temp::<String>(search_key))
                            .unwrap_or_default();
                        ui.add(
                            egui::TextEdit::singleline(&mut search).hint_text(if english {
                                "Search voices"
                            } else {
                                "搜索声音"
                            }),
                        );
                        let query = search.trim().to_lowercase();
                        ui.data_mut(|data| data.insert_temp(search_key, search));
                        for (voice, label) in &self.catalog {
                            if !label.to_lowercase().contains(&query)
                                && !voice.to_lowercase().contains(&query)
                            {
                                continue;
                            }
                            let added = connection.saved_voices.contains(voice);
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button(format!(
                                        "{} · {label}",
                                        if english { "Preview" } else { "试听" }
                                    ))
                                    .clicked()
                                {
                                    action = Some(VoiceAction::Audition(
                                        danmakuvoice::preview_sounds::LakeAudition::Catalog {
                                            connection: connection.id.clone(),
                                            voice: voice.clone(),
                                        },
                                    ));
                                }
                                let caption = match (added, english) {
                                    (true, true) => "Added",
                                    (true, false) => "已添加",
                                    (false, true) => "Add",
                                    (false, false) => "添加",
                                };
                                if ui.add_enabled(!added, egui::Button::new(caption)).clicked() {
                                    action = Some(VoiceAction::AddCatalog(
                                        revision,
                                        connection.id.clone(),
                                        voice.clone(),
                                    ));
                                }
                            });
                            ui.separator();
                        }
                    });
                });
            }
        }
        action
    }

    fn services(
        &self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        revision: u64,
        provider: Option<Service>,
        mut witness: impl FnMut(&str, &egui::Response),
    ) -> Option<VoiceAction> {
        let accepts = |service| provider.is_none_or(|p| p == service);
        let mut action = None;
        if accepts(Service::Fish) {
            let fish = ui.add_enabled(
                enabled,
                egui::Button::new(if english {
                    "Fish Audio · API Key"
                } else {
                    "Fish Audio · API 密钥"
                }),
            );
            witness("fish", &fish);
            if fish.clicked() {
                action = Some(VoiceAction::Fish);
            }
        }
        if accepts(Service::Doubao) && self.doubao_sign_in {
            if provider.is_some() && !self.connections.iter().any(|c| c.catalog_available) {
                ui.weak(if english {
                    "Scan with the Doubao app or verify on the official sign-in page."
                } else {
                    "用豆包 App 扫码，或在官方网页中完成登录验证。"
                });
            }
            ui.horizontal_wrapped(|ui| {
                let button = ui.add_enabled(
                    enabled,
                    egui::Button::new(if english {
                        "Sign in to Doubao"
                    } else {
                        "豆包扫码登录"
                    }),
                );
                witness("doubao-sign-in", &button);
                if button.clicked() {
                    action = Some(VoiceAction::BeginDoubao(revision));
                }
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(if english {
                            "Official web sign-in"
                        } else {
                            "官方网页登录"
                        }),
                    )
                    .clicked()
                {
                    action = Some(VoiceAction::WebDoubao(revision));
                }
            });
        }
        if accepts(Service::Doubao) && self.doubao_resume {
            let resume = ui.add_enabled(
                enabled,
                egui::Button::new(if english {
                    "Resume Doubao speech"
                } else {
                    "恢复豆包播报"
                }),
            );
            witness("resume-doubao", &resume);
            if resume.clicked() {
                action = Some(VoiceAction::ResumeDoubao(revision));
            }
        }
        ui.horizontal_wrapped(|ui| {
            for ((kind, label), configured) in [
                (LocalServiceKind::Dots, "dots.tts"),
                (LocalServiceKind::GptSovits, "GPT-SoVITS"),
            ]
            .into_iter()
            .zip(&self.local_connections)
            {
                if !accepts(if kind == LocalServiceKind::Dots {
                    Service::Dots
                } else {
                    Service::Sovits
                }) {
                    continue;
                }
                if let Some(id) = configured
                    && kind == LocalServiceKind::Dots
                {
                    let add = ui.add_enabled(
                        enabled,
                        egui::Button::new(if english {
                            "Add dots.tts voice"
                        } else {
                            "添加 dots.tts 音色"
                        }),
                    );
                    witness("new-dots", &add);
                    if add.clicked() {
                        action = Some(VoiceAction::NewDots(id.clone()));
                    }
                } else if let Some(id) = configured {
                    if ui
                        .add_enabled(
                            enabled && self.local_directories[1].is_some(),
                            egui::Button::new(if english {
                                "Browse GPT-SoVITS models"
                            } else {
                                "查看 GPT-SoVITS 模型"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(VoiceAction::ScanModels(id.clone()));
                    }
                } else {
                    let text = if english {
                        format!("Add {label} connection")
                    } else {
                        format!("添加 {label} 连接")
                    };
                    let button = ui
                        .add_enabled(enabled, egui::Button::new(text))
                        .on_hover_text(if english {
                            "Save the local address without starting the service"
                        } else {
                            "保存本地地址，不启动服务"
                        });
                    witness(label, &button);
                    if button.clicked() {
                        action = Some(VoiceAction::AddConnection(revision, kind));
                    }
                }
            }
        });
        for ((kind, label), (connection, directory)) in [
            (LocalServiceKind::Dots, "dots.tts"),
            (LocalServiceKind::GptSovits, "GPT-SoVITS"),
        ]
        .into_iter()
        .zip(self.local_connections.iter().zip(&self.local_directories))
        {
            if !accepts(if kind == LocalServiceKind::Dots {
                Service::Dots
            } else {
                Service::Sovits
            }) {
                continue;
            }
            if let Some(id) = connection {
                let (message, owned, starting) =
                    &self.service_status[usize::from(kind == LocalServiceKind::GptSovits)];
                ui.horizontal_wrapped(|ui| {
                    use danmakuvoice::preview_presets::LocalServiceAction::*;
                    ui.label(label);
                    for (op, zh, en, available) in [
                        (Check, "检查", "Check", true),
                        (Start, "启动", "Start", !owned && !starting),
                        (Stop, "停止", "Stop", *owned),
                    ] {
                        let button = ui.add_enabled(
                            enabled && available,
                            egui::Button::new(if english { en } else { zh }),
                        );
                        if button.clicked() {
                            action = Some(VoiceAction::Service(revision, kind, id.clone(), op));
                        }
                    }
                    ui.weak(message);
                });
            } else if provider.is_none() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                let button = ui.add_enabled(
                    enabled,
                    egui::Button::new(if english {
                        format!("Choose {label} folder")
                    } else {
                        format!("选择 {label} 目录")
                    }),
                );
                witness(&format!("directory-{label}"), &button);
                if button.clicked() {
                    action = Some(VoiceAction::ChooseDirectory(revision, kind));
                }
                if let Some(path) = directory {
                    ui.add(egui::Label::new(egui::RichText::new(path).small()).truncate())
                        .on_hover_text(path);
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(if english {
                                "Clear folder"
                            } else {
                                "清除目录"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(VoiceAction::ClearDirectory(revision, kind));
                    }
                }
            });
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn click_frames(
        target: &str,
        revision: u64,
    ) -> impl FnMut(&VoicePanel, bool, Option<bool>) -> Option<VoiceAction> {
        let ctx = egui::Context::default();
        let mut point = egui::Pos2::ZERO;
        move |view: &VoicePanel, enabled, pressed: Option<bool>| {
            let events = pressed
                .map(|pressed| {
                    vec![
                        egui::Event::PointerMoved(point),
                        egui::Event::PointerButton {
                            pos: point,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                })
                .unwrap_or_default();
            let mut action = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(380.0, 420.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = view.draw(
                        ui,
                        true,
                        enabled,
                        true,
                        revision,
                        |id, button| {
                            if id == target {
                                point = button.rect.center();
                            }
                        },
                        |_, _| None,
                    );
                },
            );
            output.textures_delta.clear();
            action
        }
    }

    #[test]
    fn viewer_rows_fit_the_host_identity_row_and_choose_by_id() {
        let panel = VoicePanel::read(&json!({
            "connections": [],
            "presets": [
                {"id":"first", "name":"Shared", "provider":"dots"},
                {"id":"second", "name":"Shared", "provider":"fish_audio"}
            ]
        }))
        .unwrap();
        let ctx = egui::Context::default();
        let mut click = egui::Pos2::ZERO;
        let mut frame = |ready, pressed: Option<bool>| {
            let events = pressed
                .map(|pressed| {
                    vec![
                        egui::Event::PointerMoved(click),
                        egui::Event::PointerButton {
                            pos: click,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                })
                .unwrap_or_default();
            let mut result = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(330., 250.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Viewer voice");
                        result = panel.viewer_choice(ui, Some(42), "Viewer", true, ready);
                    });
                    let _ = ui.button("Preview");
                },
            );
            out.textures_delta.clear();
            if pressed.is_none() {
                let mut rows = Vec::new();
                let mut next = None;
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        let bounds = egui::Rect::from_min_size(t.pos, t.galley.size());
                        match t.galley.text() {
                            "Shared" => {
                                assert!(shape.clip_rect.contains_rect(bounds));
                                rows.push(bounds);
                            }
                            "Preview" => next = Some(bounds),
                            _ => {}
                        }
                    }
                }
                assert_eq!(rows.len(), 2);
                assert!(rows[1].bottom() < next.unwrap().top());
                click = rows[1].center();
            }
            result
        };
        for ready in [false, true] {
            assert_eq!(frame(ready, None), None);
            assert_eq!(frame(ready, Some(true)), None);
            assert_eq!(
                frame(ready, Some(false)),
                ready.then(|| Some("second".to_owned()))
            );
        }
    }

    #[test]
    fn scroll_to_fish_after_many_saved_connections() {
        let connections: Vec<_> = (0..32)
        .map(|index| json!({
            "id": format!("c{index}"), "name": format!("Long connection name 服务连接 {index}"),
            "settings": {"provider": "doubao", "timeout_secs": 15}
        }))
        .collect();
        let view = VoicePanel::read(&json!({
            "connections": connections, "presets": []
        }))
        .unwrap();
        for (width, height, english) in [(780., 580., false), (1040., 740., true)] {
            let ctx = egui::Context::default();
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let content =
                danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Voice)
                    .shrink(16.)
                    .size();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, content);
            let frame = |events: Vec<egui::Event>| {
                let mut hit = None;
                let mut action = None;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        sheet_body(ui, |ui| {
                            action = view.draw(
                                ui,
                                english,
                                true,
                                true,
                                43,
                                |id, response| {
                                    if id == "fish" {
                                        let center = response.rect.center();
                                        hit = (screen.contains(center)
                                            && response.interact_rect.contains(center))
                                        .then_some(center);
                                    }
                                },
                                |_, _| None,
                            );
                        });
                    },
                );
                output.textures_delta.clear();
                (hit, action)
            };

            assert!(frame(vec![]).0.is_none());
            let mut visible = None;
            for _ in 0..80 {
                visible = frame(vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        delta: egui::vec2(0., -32.),
                        modifiers: egui::Modifiers::NONE,
                    },
                ])
                .0;
                if visible.is_some() {
                    break;
                }
            }
            visible.expect("Fish must become reachable by scrolling");
            // 等平滑滚动停止，避免在移动中的按钮坐标上按下。
            for _ in 0..90 {
                frame(vec![]);
            }
            let point = frame(vec![]).0.expect("Fish remains in the viewport");
            let click = |pressed| {
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            assert!(frame(click(true)).1.is_none());
            assert!(matches!(frame(click(false)).1, Some(VoiceAction::Fish)));
        }
    }

    #[test]
    fn catalog_controls_follow_the_exact_saved_connection() {
        let mut snapshot = json!({"connections":[],"presets":[{"id":"voice","connection_id":"first","provider":"doubao","voice_id":"a"}],"doubao_voices":[{"id":"a","name":"Same"},{"id":"b","name":"Same"}]});
        for (id, provider, authorized) in [
            ("first", "doubao", true),
            ("second", "doubao", false),
            ("third", "dots", false),
            ("fourth", "gpt_sovits", false),
            ("fish", "fish_audio", true),
        ] {
            snapshot["connections"].as_array_mut().unwrap().push(json!({"id":id,"name":"Same","settings":{"provider":provider,"timeout_secs":15},"has_credential":authorized}));
        }
        let view = VoicePanel::read(&snapshot).unwrap();
        assert_eq!(view.catalog.len(), 2);
        assert_eq!(
            view.connections
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "third", "fourth"]
        );
        assert_eq!(
            view.connections
                .iter()
                .map(|entry| entry.catalog_available)
                .collect::<Vec<_>>(),
            [true, false, false, false]
        );
        assert_eq!(view.connections[0].saved_voices, ["a"]);
        assert!(view.connections[1].saved_voices.is_empty());
        snapshot["doubao_login_expired"] = json!(true);
        assert!(
            VoicePanel::read(&snapshot)
                .unwrap()
                .connections
                .iter()
                .all(|entry| !entry.catalog_available)
        );
    }

    #[test]
    fn only_recoverable_doubao_pauses_offer_a_revision_bound_resume() {
        for (reason, expired, authorized, expected) in [
            ("rate_limited", false, true, true),
            ("account_blocked", false, true, true),
            ("authentication", true, true, false),
            ("rate_limited", false, false, false),
        ] {
            let snapshot = json!({"presets":[], "connections":[{"settings":{"provider":"doubao"},"has_credential":authorized}],
                "doubao_pause_reason":reason,"doubao_login_expired":expired});
            let model = VoicePanel::read(&snapshot).unwrap();
            assert_eq!(model.doubao_resume, expected);
            let mut click = click_frames("resume-doubao", 57);
            click(&model, true, None);
            click(&model, true, Some(true));
            assert_eq!(
                matches!(
                    click(&model, true, Some(false)),
                    Some(VoiceAction::ResumeDoubao(57))
                ),
                expected
            );
        }
    }

    #[test]
    fn empty_voice_panel_registers_each_local_service_from_its_button() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let profile = danmakuvoice::OfflinePreview::open().unwrap();
            let mut snapshot = profile.snapshot_since(None).unwrap();
            for (label, expected) in [
                ("dots.tts", LocalServiceKind::Dots),
                ("GPT-SoVITS", LocalServiceKind::GptSovits),
            ] {
                let view = VoicePanel::read(&snapshot).unwrap();
                let revision = snapshot["config_revision"].as_u64().unwrap();
                let mut frame = click_frames(label, revision);
                assert!(frame(&view, true, None).is_none());
                assert!(frame(&view, true, Some(true)).is_none());
                let Some(VoiceAction::AddConnection(ticket, kind)) =
                    frame(&view, true, Some(false))
                else {
                    panic!("expected clicked connection");
                };
                assert_eq!((ticket, kind), (revision, expected));
                snapshot = profile.add_local_connection(ticket, kind).await.unwrap();
            }
            assert_eq!(
                VoicePanel::read(&snapshot)
                    .unwrap()
                    .local_connections
                    .map(|c| c.is_some()),
                [true, true]
            );
        });
    }

    #[test]
    fn offline_voice_click_uses_the_displayed_revision_and_waits_for_confirmation() {
        let snapshot = |selected: Option<&str>| {
            json!({
                "presets": [
                    {"id":"a","name":"Same name","provider":"dots","connection_id":"p"},
                    {"id":"b","name":"Same name","provider":"dots","connection_id":"p"}
                ],
                "connections": [{"id":"p"}],
                "rules": {"default_preset_id":selected}
            })
        };
        let view = VoicePanel::read(&snapshot(Some("a"))).unwrap();
        let mut frame = click_frames("b", 43);
        assert!(frame(&view, false, None).is_none());
        assert!(frame(&view, false, Some(true)).is_none());
        assert!(frame(&view, false, Some(false)).is_none());
        assert!(frame(&view, true, None).is_none());
        assert!(frame(&view, true, Some(true)).is_none());
        assert!(matches!(
            frame(&view, true, Some(false)),
            Some(VoiceAction::Default(edit)) if edit == (DefaultPresetEdit { revision: 43, id: "b".into() })
        ));
        assert!(view.rows[0].selected);
        assert!(!view.rows[1].selected);
        let confirmed = VoicePanel::read(&snapshot(Some("b"))).unwrap();
        assert!(confirmed.rows[1].selected);
        assert!(frame(&confirmed, true, None).is_none());
    }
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
