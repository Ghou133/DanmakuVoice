//! Deterministic rule preview. This module never calls a TTS provider.

use crate::model::{EventKind, LiveEvent, VoiceBinding, VoicePreset};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};
use thiserror::Error;

/// UTF-8 byte limit enforced by the shared template parser and storage validation.
pub const MAX_TEMPLATE_BYTES: usize = 8 * 1024;
pub(crate) const MAX_KEYWORD_BYTES: usize = 512;
pub(crate) const MAX_REPLACEMENT_BYTES: usize = 2 * 1024;
const MAX_PLAN_BYTES: usize = 64 * 1024;
const MAX_PLAN_PARTS: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SoundRule {
    pub trigger: String,
    /// Stable managed asset ID; resolution and validation happen before synthesis.
    pub asset_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventRules {
    pub danmaku_on: bool,
    /// Ordinary room entries have their own switch, off unless explicitly
    /// enabled (including for old rules saved before entries were supported):
    /// there is no settings UI for it yet.
    #[serde(default = "default_entry_on")]
    pub entry_on: bool,
    /// Retained for compatibility with old exports. Platform emote names are
    /// always suppressed unless an explicit emote_words reading is configured.
    #[serde(default = "default_filter_bilibili_emoticons")]
    pub filter_bilibili_emoticons: bool,
    pub gift_on: bool,
    pub free_gift_on: bool,
    pub super_chat_on: bool,
    pub guard_on: bool,
    pub gift_threshold_yuan: f64,
    pub super_chat_threshold_yuan: f64,
}

impl Default for EventRules {
    fn default() -> Self {
        Self {
            danmaku_on: true,
            entry_on: false,
            filter_bilibili_emoticons: true,
            gift_on: true,
            free_gift_on: false,
            super_chat_on: true,
            guard_on: true,
            gift_threshold_yuan: 5.0,
            super_chat_threshold_yuan: 30.0,
        }
    }
}

fn default_filter_bilibili_emoticons() -> bool {
    true
}

fn default_entry_on() -> bool {
    false
}

fn default_entry_template() -> String {
    "{user_name}进入了直播间".into()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EventTemplates {
    pub danmaku: String,
    #[serde(default = "default_entry_template")]
    pub entry: String,
    pub gift: String,
    pub super_chat: String,
    pub guard: String,
}

impl Default for EventTemplates {
    fn default() -> Self {
        Self {
            danmaku: "\"{user_name}\"说:\"{message}\"".into(),
            entry: default_entry_template(),
            gift: "\"{user_name}\"赠送了{gift_num}个{gift_name}".into(),
            super_chat: "\"{user_name}\"发送了一条醒目留言，他说\"{message}\"".into(),
            guard: "感谢\"{user_name}\"赠送的{guard_name}".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleSet {
    pub events: EventRules,
    pub templates: EventTemplates,
    pub user_words: Vec<Replacement>,
    /// Exact platform IDs from the viewer card. The remembered name is for
    /// finding this entry in the dictionary, never for matching another user.
    /// Older profiles only have the ordered name dictionary in user_words.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub viewer_readings: std::collections::BTreeMap<u64, Replacement>,
    pub message_words: Vec<Replacement>,
    /// Explicit readings for verified platform emotes; unconfigured emotes
    /// remain visible, but their marker names never become speech.
    #[serde(default)]
    pub emote_words: Vec<Replacement>,
    pub sounds: Vec<SoundRule>,
    pub default_preset_id: Option<String>,
    /// The most recently chosen voice for each TTS. Switching services can
    /// restore that voice without changing the single live primary rule.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub preferred_presets: BTreeMap<crate::model::Provider, String>,
    /// An explicit "no primary voice" choice must survive later service and
    /// preset additions. Older rule JSON defaults to automatic first choice.
    #[serde(default)]
    pub default_preset_explicitly_cleared: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PlanPart {
    Text(String),
    Sound { trigger: String, asset_id: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RulePreview {
    pub event: LiveEvent,
    pub filtered_reason: Option<String>,
    pub final_text: String,
    pub parts: Vec<PlanPart>,
    pub voice: Option<VoicePreset>,
    /// The default preset at preview time, frozen for a possible bound-voice
    /// fallback when this job reaches the playback queue.
    pub default_voice: Option<VoicePreset>,
    /// True only when a confirmed user binding selected `voice`.
    pub voice_from_binding: bool,
    /// A migrated name-only binding was found but deliberately not applied.
    pub pending_legacy_binding: bool,
}

impl RulePreview {
    /// Match the legacy rule that punctuation surrounding a sound trigger
    /// does not cause a separate TTS request.
    pub fn needs_tts(&self) -> bool {
        self.parts.iter().any(|part| match part {
            PlanPart::Text(text) => has_speakable_text(text),
            PlanPart::Sound { .. } => false,
        })
    }

    pub fn has_playable_audio(&self) -> bool {
        self.needs_tts()
            || self
                .parts
                .iter()
                .any(|part| matches!(part, PlanPart::Sound { .. }))
    }
}

/// Keep the existing letter/number speech gate, excluding Unicode emoji.
/// Some emoji contain letters or digits (for example, enclosed letters and
/// keycaps); a plain `is_alphanumeric` check treats those as spoken text.
/// Digits outside a complete keycap sequence remain ordinary speech.
pub(crate) fn has_speakable_text(text: &str) -> bool {
    static EMOJI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[0-9#*]\u{FE0F}?\u{20E3}|[\p{Emoji}--[0-9#*]]")
            .expect("valid Unicode emoji pattern")
    });
    EMOJI
        .split(text)
        .any(|part| part.chars().any(char::is_alphanumeric))
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum RuleError {
    #[error("模板缺少结束括号 [DV-R01]")]
    UnclosedField,
    #[error("模板中存在孤立的结束括号 [DV-R02]")]
    UnexpectedClose,
    #[error("不支持的模板字段：{0} [DV-R03]")]
    UnknownField(String),
    #[error("配置过大：{0} [DV-R04]")]
    TooLarge(&'static str),
    #[error("试听文本不能为空、不能超过 2000 字，且不能包含控制字符 [DV-R05]")]
    InvalidAuditionText,
    #[error("{event}模板无效：{reason} [DV-R06]")]
    InvalidTemplate { event: &'static str, reason: String },
    #[error("礼物与醒目留言金额阈值必须是非负有限数 [DV-R07]")]
    InvalidThreshold,
    #[error("词典关键词不能为空 [DV-R08]")]
    EmptyKeyword,
    #[error("关键词音效需要非空关键词和素材 [DV-R09]")]
    InvalidSoundRule,
    #[error("观众读法需要有效的 UID、名字与读音 [DV-R10]")]
    InvalidViewerReading,
}

impl RulePreview {
    /// A direct voice audition uses exactly the chosen persisted preset and
    /// sample text. It does not apply live filters, bindings, templates or
    /// sound substitutions, and never changes the default voice rule.
    pub fn voice_audition(preset: VoicePreset, text: &str) -> Result<Self, RuleError> {
        if text.trim().is_empty()
            || text.chars().count() > 2000
            || text.chars().any(char::is_control)
        {
            return Err(RuleError::InvalidAuditionText);
        }
        Ok(Self {
            event: LiveEvent::danmaku(0, None, "试听", text),
            filtered_reason: None,
            final_text: text.to_owned(),
            parts: vec![PlanPart::Text(text.to_owned())],
            voice: Some(preset),
            default_voice: None,
            voice_from_binding: false,
            pending_legacy_binding: false,
        })
    }
}

/// Apply case-sensitive literal replacements once, using the earliest match and
/// longest key at the same position. Newly generated words are never rescanned.
pub fn replace_words(text: &str, rules: &[Replacement]) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    let keys = rules
        .iter()
        .map(|rule| rule.from.as_str())
        .collect::<Vec<_>>();
    while let Some((index, key_index)) = leftmost_longest(rest, &keys) {
        let rule = &rules[key_index];
        output.push_str(&rest[..index]);
        output.push_str(&rule.to);
        rest = &rest[index + rule.from.len()..];
    }
    output.push_str(rest);
    output
}

fn replace_words_bounded(
    text: &str,
    rules: &[Replacement],
    remaining_bytes: usize,
) -> Result<String, RuleError> {
    let mut output = String::with_capacity(text.len().min(remaining_bytes));
    let mut rest = text;
    let keys = rules
        .iter()
        .map(|rule| rule.from.as_str())
        .collect::<Vec<_>>();
    while let Some((index, key_index)) = leftmost_longest(rest, &keys) {
        let rule = &rules[key_index];
        append_bounded(&mut output, &rest[..index], remaining_bytes)?;
        append_bounded(&mut output, &rule.to, remaining_bytes)?;
        rest = &rest[index + rule.from.len()..];
    }
    append_bounded(&mut output, rest, remaining_bytes)?;
    Ok(output)
}

fn append_bounded(output: &mut String, text: &str, limit: usize) -> Result<(), RuleError> {
    if text.len() > limit.saturating_sub(output.len()) {
        return Err(RuleError::TooLarge("生成的播报文本"));
    }
    output.push_str(text);
    Ok(())
}

fn leftmost_longest(text: &str, keys: &[&str]) -> Option<(usize, usize)> {
    // Walk each input character at most once across successive replacements.
    // Repeated `find` from every rule at every match rescans the remaining
    // suffix, which becomes quadratic for dense 2,000-character messages.
    for (index, _) in text.char_indices() {
        let mut best: Option<(usize, usize)> = None;
        for (key_index, key) in keys.iter().enumerate() {
            if !key.is_empty() && text[index..].starts_with(key) {
                let chars = key.chars().count();
                if best.is_none_or(|(_, best_chars)| chars > best_chars) {
                    best = Some((key_index, chars));
                }
            }
        }
        if let Some((key_index, _)) = best {
            return Some((index, key_index));
        }
    }
    None
}

fn plan_bytes(parts: &[PlanPart]) -> usize {
    parts
        .iter()
        .map(|part| match part {
            PlanPart::Text(text) => text.len(),
            PlanPart::Sound { trigger, .. } => trigger.len(),
        })
        .sum()
}

fn append_text(parts: &mut Vec<PlanPart>, text: &str) -> Result<(), RuleError> {
    if text.is_empty() {
        return Ok(());
    }
    if text.len() > MAX_PLAN_BYTES.saturating_sub(plan_bytes(parts)) {
        return Err(RuleError::TooLarge("生成的播报文本"));
    }
    if let Some(PlanPart::Text(last)) = parts.last_mut() {
        last.push_str(text);
    } else {
        if parts.len() >= MAX_PLAN_PARTS {
            return Err(RuleError::TooLarge("播报片段"));
        }
        parts.push(PlanPart::Text(text.to_owned()));
    }
    Ok(())
}

fn append_sound(parts: &mut Vec<PlanPart>, rule: &SoundRule) -> Result<(), RuleError> {
    if parts.len() >= MAX_PLAN_PARTS {
        return Err(RuleError::TooLarge("播报片段"));
    }
    if rule.trigger.len() > MAX_PLAN_BYTES.saturating_sub(plan_bytes(parts)) {
        return Err(RuleError::TooLarge("生成的播报文本"));
    }
    parts.push(PlanPart::Sound {
        trigger: rule.trigger.clone(),
        asset_id: rule.asset_id.clone(),
    });
    Ok(())
}

fn append_message(
    parts: &mut Vec<PlanPart>,
    original: &str,
    words: &[Replacement],
    sounds: &[SoundRule],
) -> Result<(), RuleError> {
    let mut rest = original;
    let keys = sounds
        .iter()
        .map(|rule| {
            if rule.asset_id.is_empty() {
                ""
            } else {
                rule.trigger.as_str()
            }
        })
        .collect::<Vec<_>>();
    while let Some((index, sound_index)) = leftmost_longest(rest, &keys) {
        let rule = &sounds[sound_index];
        let remaining = MAX_PLAN_BYTES.saturating_sub(plan_bytes(parts));
        append_text(
            parts,
            &replace_words_bounded(&rest[..index], words, remaining)?,
        )?;
        append_sound(parts, rule)?;
        rest = &rest[index + rule.trigger.len()..];
    }
    let remaining = MAX_PLAN_BYTES.saturating_sub(plan_bytes(parts));
    append_text(parts, &replace_words_bounded(rest, words, remaining)?)?;
    Ok(())
}

fn field_text<'a>(
    field: &str,
    event: &'a LiveEvent,
    user_name: &'a str,
) -> Result<String, RuleError> {
    let value = match field {
        "user_name" => user_name.to_owned(),
        "message" => event.message.clone(),
        "gift_name" => event.gift_name.clone(),
        "gift_num" => event.quantity.to_string(),
        "guard_name" => event.guard_name.clone(),
        "price" => event.price_yuan.to_string(),
        _ => return Err(RuleError::UnknownField(field.to_owned())),
    };
    Ok(value)
}

fn render_template(
    template: &str,
    event: &LiveEvent,
    rules: &RuleSet,
) -> Result<Vec<PlanPart>, RuleError> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut chars = template.chars().peekable();
    let user_name = rules.spoken_viewer_name(event)?;
    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '{' => {
                append_text(&mut parts, &literal)?;
                literal.clear();
                let mut field = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some('{') | None => return Err(RuleError::UnclosedField),
                        Some(ch) => field.push(ch),
                    }
                }
                let text = field_text(&field, event, &user_name)?;
                if field == "message" {
                    let message = rules.spoken_message(event)?;
                    append_message(&mut parts, &message, &rules.message_words, &rules.sounds)?;
                } else {
                    append_text(&mut parts, &text)?;
                }
            }
            '}' => return Err(RuleError::UnexpectedClose),
            _ => literal.push(ch),
        }
    }
    append_text(&mut parts, &literal)?;
    Ok(parts)
}

/// Check a legacy/user template before persisting it. A parser error at this
/// stage must not become a silent per-event failure during live playback.
pub fn validate_template(template: &str) -> Result<(), RuleError> {
    if template.len() > MAX_TEMPLATE_BYTES {
        return Err(RuleError::TooLarge("播报模板"));
    }
    let sample = LiveEvent::danmaku(0, None, "用户", "消息");
    render_template(template, &sample, &RuleSet::default()).map(|_| ())
}

impl RuleSet {
    pub fn spoken_viewer_name(&self, event: &LiveEvent) -> Result<String, RuleError> {
        self.spoken_viewer_identity(event.user_id, &event.user_name)
    }

    /// A publicly ranked viewer may have no archived message yet.
    pub fn spoken_viewer_identity(
        &self,
        uid: Option<u64>,
        name: &str,
    ) -> Result<String, RuleError> {
        if let Some(id) = uid.filter(|uid| *uid > 0)
            && let Some(row) = self.viewer_readings.get(&id)
        {
            if row.to.len() > MAX_REPLACEMENT_BYTES {
                return Err(RuleError::TooLarge("观众读法"));
            }
            return Ok(row.to.clone());
        }
        replace_words_bounded(name, &self.user_words, MAX_PLAN_BYTES)
    }

    fn validate_lengths(&self) -> Result<(), RuleError> {
        if self.user_words.len() > 1024
            || self.viewer_readings.len() > 1024
            || self.message_words.len() > 1024
            || self.emote_words.len() > 1024
            || self.sounds.len() > 1024
        {
            return Err(RuleError::TooLarge("词典或音效规则"));
        }
        if [
            &self.templates.danmaku,
            &self.templates.entry,
            &self.templates.gift,
            &self.templates.super_chat,
            &self.templates.guard,
        ]
        .iter()
        .any(|template| template.len() > MAX_TEMPLATE_BYTES)
        {
            return Err(RuleError::TooLarge("播报模板"));
        }
        if self
            .user_words
            .iter()
            .chain(self.viewer_readings.values())
            .chain(&self.message_words)
            .chain(&self.emote_words)
            .any(|rule| {
                rule.from.len() > MAX_KEYWORD_BYTES || rule.to.len() > MAX_REPLACEMENT_BYTES
            })
        {
            return Err(RuleError::TooLarge("词典词条"));
        }
        if self.sounds.iter().any(|rule| {
            rule.trigger.len() > MAX_KEYWORD_BYTES || rule.asset_id.len() > MAX_KEYWORD_BYTES
        }) {
            return Err(RuleError::TooLarge("关键词音效"));
        }
        Ok(())
    }

    /// Reject a rule set that would make every event of a kind fail during
    /// live planning. The store invokes this before replacing saved rules.
    pub fn validate(&self) -> Result<(), RuleError> {
        self.validate_lengths()?;
        if self.viewer_readings.iter().any(|(id, row)| {
            *id == 0
                || row.from.trim().is_empty()
                || row.to.trim().is_empty()
                || row.to.encode_utf16().count() > 40
                || row.to.chars().any(char::is_control)
        }) {
            return Err(RuleError::InvalidViewerReading);
        }
        if !self.events.gift_threshold_yuan.is_finite()
            || self.events.gift_threshold_yuan < 0.0
            || !self.events.super_chat_threshold_yuan.is_finite()
            || self.events.super_chat_threshold_yuan < 0.0
        {
            return Err(RuleError::InvalidThreshold);
        }
        for (event, template) in [
            ("弹幕", &self.templates.danmaku),
            ("进场", &self.templates.entry),
            ("礼物", &self.templates.gift),
            ("醒目留言", &self.templates.super_chat),
            ("舰长", &self.templates.guard),
        ] {
            validate_template(template).map_err(|error| RuleError::InvalidTemplate {
                event,
                reason: error.to_string(),
            })?;
        }
        if self
            .user_words
            .iter()
            .chain(&self.message_words)
            .chain(&self.emote_words)
            .any(|rule| rule.from.is_empty())
        {
            return Err(RuleError::EmptyKeyword);
        }
        if self
            .sounds
            .iter()
            .any(|rule| rule.trigger.is_empty() || rule.asset_id.is_empty())
        {
            return Err(RuleError::InvalidSoundRule);
        }
        Ok(())
    }

    /// Event-level filter used both before gift grouping and when previewing
    /// the final plan. A gift below the threshold is not combined into a
    /// larger gift that would otherwise cross that threshold.
    pub fn filter_reason(&self, event: &LiveEvent) -> Option<&'static str> {
        match event.kind {
            EventKind::Danmaku if !self.events.danmaku_on => Some("弹幕播报已关闭"),
            EventKind::Entry if !self.events.entry_on => Some("进场播报已关闭"),
            EventKind::Danmaku
                if event.is_bilibili_emoticon
                    && !self.emote_words.iter().any(|alias| {
                        !alias.to.trim().is_empty()
                            && (alias.from == event.message
                                || event.emotes.iter().any(|emote| emote.text == alias.from))
                    }) =>
            {
                Some("B站官方表情已过滤")
            }
            EventKind::Gift if !self.events.gift_on => Some("礼物播报已关闭"),
            EventKind::Gift
                if event.coin_type.as_deref() == Some("silver") && !self.events.free_gift_on =>
            {
                Some("免费礼物已过滤")
            }
            EventKind::Gift if event.price_yuan < self.events.gift_threshold_yuan => {
                Some("礼物未达到金额阈值")
            }
            EventKind::SuperChat if !self.events.super_chat_on => Some("醒目留言播报已关闭"),
            EventKind::SuperChat if event.price_yuan < self.events.super_chat_threshold_yuan => {
                Some("醒目留言未达到金额阈值")
            }
            EventKind::Guard if !self.events.guard_on => Some("舰长播报已关闭"),
            _ => None,
        }
    }

    fn spoken_message(&self, event: &LiveEvent) -> Result<String, RuleError> {
        if event.is_bilibili_emoticon && event.emotes.is_empty() {
            return Ok(self
                .emote_words
                .iter()
                .find(|alias| alias.from == event.message)
                .map(|alias| alias.to.clone())
                .unwrap_or_default());
        }
        let replacements = event
            .emotes
            .iter()
            .filter(|emote| !emote.text.is_empty() && (!emote.large || event.is_bilibili_emoticon))
            .map(|emote| Replacement {
                from: emote.text.clone(),
                to: self
                    .emote_words
                    .iter()
                    .find(|alias| alias.from == emote.text)
                    .map(|alias| alias.to.clone())
                    .unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        replace_words_bounded(&event.message, &replacements, MAX_PLAN_BYTES)
    }

    pub fn preview(
        &self,
        event: &LiveEvent,
        presets: &[VoicePreset],
        bindings: &[VoiceBinding],
    ) -> Result<RulePreview, RuleError> {
        if event.message.chars().take(2001).count() > 2000
            || event.user_name.chars().take(201).count() > 200
            || event.gift_name.chars().take(2001).count() > 2000
            || event.guard_name.chars().take(2001).count() > 2000
        {
            return Err(RuleError::TooLarge("消息或用户信息"));
        }
        self.validate_lengths()?;
        let mut reason = self.filter_reason(event);
        if reason.is_none() && event.kind == EventKind::Danmaku {
            // Test the message before adding the username and template words.
            // Explicit dictionary readings and sound triggers still count as
            // content; display continues to receive the original event.
            let mut message_parts = Vec::new();
            let message = self.spoken_message(event)?;
            append_message(
                &mut message_parts,
                &message,
                &self.message_words,
                &self.sounds,
            )?;
            if !message_parts.iter().any(|part| match part {
                PlanPart::Text(text) => has_speakable_text(text),
                PlanPart::Sound { .. } => true,
            }) {
                reason = Some("消息没有可播报内容");
            }
        }
        if let Some(reason) = reason {
            return Ok(RulePreview {
                event: event.clone(),
                filtered_reason: Some(reason.into()),
                final_text: String::new(),
                parts: Vec::new(),
                voice: None,
                default_voice: None,
                voice_from_binding: false,
                pending_legacy_binding: false,
            });
        }
        let template = match event.kind {
            EventKind::Danmaku => &self.templates.danmaku,
            EventKind::Entry => &self.templates.entry,
            EventKind::Gift => &self.templates.gift,
            EventKind::SuperChat => &self.templates.super_chat,
            EventKind::Guard => &self.templates.guard,
        };
        let parts = render_template(template, event, self)?;
        let final_text = parts
            .iter()
            .map(|part| match part {
                PlanPart::Text(text) => text.as_str(),
                PlanPart::Sound { trigger, .. } => trigger.as_str(),
            })
            .collect();
        let bound_id = bindings
            .iter()
            .find(|binding| binding.matches_confirmed_user(event.user_id))
            .or_else(|| {
                bindings
                    .iter()
                    .find(|binding| binding.matches_explicit_name(&event.user_name))
            })
            .map(|binding| &binding.preset_id);
        let selected_id = bound_id.or(self.default_preset_id.as_ref());
        let voice = selected_id
            .and_then(|id| presets.iter().find(|preset| &preset.id == id))
            .cloned();
        let default_voice = self
            .default_preset_id
            .as_ref()
            .and_then(|id| presets.iter().find(|preset| &preset.id == id))
            .cloned();
        let pending_legacy_binding = bindings.iter().any(|binding| {
            binding.enabled
                && binding.platform == "bilibili"
                && binding.user_id.is_none()
                && binding.legacy_user_name.as_deref() == Some(event.user_name.as_str())
        });
        Ok(RulePreview {
            event: event.clone(),
            filtered_reason: None,
            final_text,
            parts,
            voice,
            default_voice,
            voice_from_binding: bound_id.is_some(),
            pending_legacy_binding,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;

    fn sample_voice(id: &str) -> VoicePreset {
        VoicePreset {
            id: id.into(),
            name: id.into(),
            connection_id: "local".into(),
            provider: Provider::Dots,
            voice_id: "ref.wav".into(),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        }
    }

    #[test]
    fn old_rules_default_to_disabled_entry_announcements_and_the_welcome_template() {
        assert!(!RuleSet::default().events.entry_on);
        let mut json = serde_json::to_value(RuleSet::default()).unwrap();
        json["events"].as_object_mut().unwrap().remove("entry_on");
        json["templates"].as_object_mut().unwrap().remove("entry");

        let restored: RuleSet = serde_json::from_value(json).unwrap();
        assert!(!restored.events.entry_on);
        assert_eq!(restored.templates.entry, "{user_name}进入了直播间");
        restored.validate().unwrap();

        let mut configured = restored;
        configured.events.entry_on = true;
        configured.templates.entry = "{user_name}来啦".into();
        let round_trip: RuleSet =
            serde_json::from_str(&serde_json::to_string(&configured).unwrap()).unwrap();
        assert!(round_trip.events.entry_on);
        assert_eq!(round_trip.templates.entry, "{user_name}来啦");
    }

    #[test]
    fn entry_switch_is_independent_of_other_event_switches() {
        let mut rules = RuleSet::default();
        rules.events.entry_on = true;
        rules.events.danmaku_on = false;
        rules.events.gift_on = false;
        rules.events.free_gift_on = false;
        rules.events.super_chat_on = false;
        rules.events.guard_on = false;
        let mut event = LiveEvent::danmaku(1, Some(7), "普通观众", "");
        event.kind = EventKind::Entry;

        assert_eq!(rules.filter_reason(&event), None);
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert_eq!(preview.final_text, "普通观众进入了直播间");
        assert!(preview.has_playable_audio());
        assert_eq!(preview.event, event);

        rules.events.entry_on = false;
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert_eq!(preview.filtered_reason.as_deref(), Some("进场播报已关闭"));
        assert!(preview.parts.is_empty());
        assert!(!preview.has_playable_audio());
        rules.events.danmaku_on = true;
        assert_eq!(
            rules.filter_reason(&LiveEvent::danmaku(1, Some(7), "普通观众", "你好")),
            None
        );
    }

    #[test]
    fn viewer_identity_readings_use_uid_first_without_an_event() {
        let mut rules = RuleSet {
            user_words: vec![Replacement {
                from: "同名".into(),
                to: "普通读音".into(),
            }],
            ..Default::default()
        };
        rules.viewer_readings.insert(
            u64::MAX,
            Replacement {
                from: "同名".into(),
                to: "专用读音".into(),
            },
        );
        assert_eq!(
            rules
                .spoken_viewer_identity(Some(u64::MAX), "同名")
                .unwrap(),
            "专用读音"
        );
        for uid in [None, Some(0), Some(1)] {
            assert_eq!(
                rules.spoken_viewer_identity(uid, "同名").unwrap(),
                "普通读音"
            );
        }
    }

    #[test]
    fn entry_uses_username_readings_and_uid_binding_or_default_voice() {
        let mut rules = RuleSet {
            user_words: vec![Replacement {
                from: "Alice".into(),
                to: "小爱".into(),
            }],
            default_preset_id: Some("default".into()),
            ..Default::default()
        };
        rules.events.entry_on = true;
        let presets = vec![sample_voice("default"), sample_voice("uid")];
        let bindings = vec![VoiceBinding {
            platform: "bilibili".into(),
            user_id: Some(7),
            user_name: None,
            legacy_user_name: None,
            preset_id: "uid".into(),
            enabled: true,
        }];
        let mut event = LiveEvent::danmaku(1, Some(7), "Alice", "");
        event.kind = EventKind::Entry;
        let preview = rules.preview(&event, &presets, &bindings).unwrap();
        assert_eq!(preview.final_text, "小爱进入了直播间");
        assert_eq!(preview.event.user_name, "Alice");
        assert_eq!(preview.voice.as_ref().unwrap().id, "uid");
        assert_eq!(preview.default_voice.as_ref().unwrap().id, "default");
        assert!(preview.voice_from_binding);
        assert!(preview.needs_tts());

        event.user_id = Some(8);
        let preview = rules.preview(&event, &presets, &bindings).unwrap();
        assert_eq!(preview.voice.as_ref().unwrap().id, "default");
        assert!(!preview.voice_from_binding);
    }

    #[test]
    fn invalid_and_oversized_entry_templates_are_rejected_before_saving() {
        let mut rules = RuleSet::default();
        for invalid in ["欢迎{unknown}", "欢迎{user_name", "欢迎user_name}"] {
            rules.templates.entry = invalid.into();
            assert!(
                matches!(
                    rules.validate(),
                    Err(RuleError::InvalidTemplate {
                        event: "进场", ..
                    })
                ),
                "{invalid:?}"
            );
        }
        rules.templates.entry = "字".repeat(MAX_TEMPLATE_BYTES / "字".len() + 1);
        assert_eq!(rules.validate(), Err(RuleError::TooLarge("播报模板")));
    }

    #[test]
    fn legacy_literal_longest_and_nonrecursive() {
        let rules = vec![
            Replacement {
                from: "ab".into(),
                to: "abcd".into(),
            },
            Replacement {
                from: "abcd".into(),
                to: "X".into(),
            },
            Replacement {
                from: "a.b".into(),
                to: "点".into(),
            },
            Replacement {
                from: "".into(),
                to: "bad".into(),
            },
        ];
        assert_eq!(replace_words("abcd ab a.b", &rules), "X abcd 点");
    }

    #[test]
    fn multibyte_replacements_keep_longest_literal_and_nonrecursive_meaning() {
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            message_words: vec![
                Replacement {
                    from: "猫".into(),
                    to: "猫猫".into(),
                },
                Replacement {
                    from: "猫猫".into(),
                    to: "双猫".into(),
                },
            ],
            ..Default::default()
        };
        let preview = rules
            .preview(&LiveEvent::danmaku(1, None, "观众", "猫猫 猫"), &[], &[])
            .unwrap();
        assert_eq!(preview.final_text, "双猫 猫猫");
        assert_eq!(preview.parts, vec![PlanPart::Text("双猫 猫猫".into())]);
    }

    #[test]
    fn oversized_rule_fields_are_rejected_before_saving() {
        let mut rules = RuleSet::default();
        rules.templates.danmaku = "字".repeat(MAX_TEMPLATE_BYTES / "字".len() + 1);
        assert_eq!(rules.validate(), Err(RuleError::TooLarge("播报模板")));

        rules.templates.danmaku = "{message}".into();
        rules.message_words.push(Replacement {
            from: "猫".into(),
            to: "字".repeat(MAX_REPLACEMENT_BYTES / "字".len() + 1),
        });
        assert_eq!(rules.validate(), Err(RuleError::TooLarge("词典词条")));
    }

    #[test]
    fn expanded_text_and_sound_parts_fail_instead_of_truncating() {
        let event = LiveEvent::danmaku(1, None, "观众", &"猫".repeat(2000));
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            message_words: vec![Replacement {
                from: "猫".into(),
                to: "字".repeat(MAX_REPLACEMENT_BYTES / "字".len()),
            }],
            ..Default::default()
        };
        rules.validate().unwrap();
        assert_eq!(
            rules.preview(&event, &[], &[]).unwrap_err(),
            RuleError::TooLarge("生成的播报文本")
        );

        let clips = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            sounds: vec![SoundRule {
                trigger: "响".into(),
                asset_id: "clip".into(),
            }],
            ..Default::default()
        };
        clips.validate().unwrap();
        let event = LiveEvent::danmaku(1, None, "观众", &"响".repeat(MAX_PLAN_PARTS + 1));
        assert_eq!(
            clips.preview(&event, &[], &[]).unwrap_err(),
            RuleError::TooLarge("播报片段")
        );
    }

    #[test]
    fn repeated_template_fields_share_one_output_budget() {
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".repeat(24),
                ..Default::default()
            },
            ..Default::default()
        };
        rules.validate().unwrap();
        let event = LiveEvent::danmaku(1, None, "观众", &"字".repeat(1000));
        assert_eq!(
            rules.preview(&event, &[], &[]).unwrap_err(),
            RuleError::TooLarge("生成的播报文本")
        );
    }

    #[test]
    fn dense_dictionary_with_repeated_multibyte_matches_stays_literal() {
        let mut rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        rules.message_words = (0..1023)
            .map(|index| Replacement {
                from: format!("不命中{index}"),
                to: "".into(),
            })
            .collect();
        rules.message_words.push(Replacement {
            from: "猫".into(),
            to: "雪".into(),
        });
        rules.validate().unwrap();
        let event = LiveEvent::danmaku(1, None, "观众", &"猫".repeat(2000));
        assert_eq!(
            rules.preview(&event, &[], &[]).unwrap().final_text,
            "雪".repeat(2000)
        );
    }

    #[test]
    fn incoming_gift_and_guard_fields_are_bounded_before_template_cloning() {
        let rules = RuleSet::default();
        let mut event = LiveEvent::danmaku(1, None, "观众", "");
        event.kind = EventKind::Gift;
        event.gift_name = "礼".repeat(2001);
        assert_eq!(
            rules.preview(&event, &[], &[]).unwrap_err(),
            RuleError::TooLarge("消息或用户信息")
        );
        event.kind = EventKind::Guard;
        event.gift_name.clear();
        event.guard_name = "舰".repeat(2001);
        assert_eq!(
            rules.preview(&event, &[], &[]).unwrap_err(),
            RuleError::TooLarge("消息或用户信息")
        );
    }

    #[test]
    fn scopes_and_original_clip_priority() {
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{user_name}说：{message}，固定Alice".into(),
                ..Default::default()
            },
            user_words: vec![Replacement {
                from: "Alice".into(),
                to: "小爱".into(),
            }],
            message_words: vec![
                Replacement {
                    from: "Alice".into(),
                    to: "艾丽丝".into(),
                },
                Replacement {
                    from: "咕咕嘎嘎".into(),
                    to: "不应覆盖音频".into(),
                },
            ],
            sounds: vec![
                SoundRule {
                    trigger: "咕咕".into(),
                    asset_id: "short".into(),
                },
                SoundRule {
                    trigger: "咕咕嘎嘎".into(),
                    asset_id: "long".into(),
                },
            ],
            ..Default::default()
        };
        let event = LiveEvent::danmaku(1, Some(2), "Alice", "Alice咕咕嘎嘎Alice");
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert_eq!(
            preview.parts,
            vec![
                PlanPart::Text("小爱说：艾丽丝".into()),
                PlanPart::Sound {
                    trigger: "咕咕嘎嘎".into(),
                    asset_id: "long".into()
                },
                PlanPart::Text("艾丽丝，固定Alice".into()),
            ]
        );
    }

    #[test]
    fn escaping_and_repeated_message_fields() {
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{{x}}{user_name}:{message}{message}".into(),
                ..Default::default()
            },
            sounds: vec![SoundRule {
                trigger: "音".into(),
                asset_id: "x".into(),
            }],
            ..Default::default()
        };
        let preview = rules
            .preview(&LiveEvent::danmaku(1, None, "{message}", "音"), &[], &[])
            .unwrap();
        assert_eq!(
            preview.parts,
            vec![
                PlanPart::Text("{x}{message}:".into()),
                PlanPart::Sound {
                    trigger: "音".into(),
                    asset_id: "x".into()
                },
                PlanPart::Sound {
                    trigger: "音".into(),
                    asset_id: "x".into()
                },
            ]
        );
    }

    #[test]
    fn emoji_only_and_blank_danmaku_are_filtered_before_template_and_username() {
        let mut rules = RuleSet::default();
        for enabled in [true, false] {
            rules.events.filter_bilibili_emoticons = enabled;
            for text in [
                "😀",
                "😀 😂",
                "👍🏽",
                "👨‍👩‍👧‍👦",
                "🏳️‍🌈",
                "🇨🇳",
                "❤️",
                "1️⃣",
                "1\u{20e3}",
                "#️⃣ *️⃣",
                "🅰️ 🅱️ 🆎 🈁 ㊗️ ℹ️",
                "",
                " \t\n",
                "……！？",
                "\u{200b}\u{fe0f}",
            ] {
                let event = LiveEvent::danmaku(1, Some(7), "观众Alice", text);
                let preview = rules.preview(&event, &[], &[]).unwrap();
                assert_eq!(
                    preview.filtered_reason.as_deref(),
                    Some("消息没有可播报内容"),
                    "{text:?}, official filter {enabled}"
                );
                assert_eq!(preview.event, event, "display payload must stay intact");
                assert!(preview.final_text.is_empty());
                assert!(preview.parts.is_empty());
                assert!(!preview.has_playable_audio());
            }
        }
    }

    #[test]
    fn platform_emotes_require_explicit_readings_and_keep_original_display() {
        let mut rules = RuleSet::default();
        let mut event = LiveEvent::danmaku(1, Some(7), "观众", "[doge]");
        event.is_bilibili_emoticon = true;
        event.emotes.push(crate::model::LiveEmote {
            text: "[doge]".into(),
            url: "https://example.invalid/doge.png".into(),
            large: true,
        });
        // An old disabled filter does not bypass the fixed emote policy.
        rules.events.filter_bilibili_emoticons = false;
        assert!(
            rules
                .preview(&event, &[], &[])
                .unwrap()
                .filtered_reason
                .is_some()
        );
        rules.emote_words.push(Replacement {
            from: "[doge]".into(),
            to: "狗头".into(),
        });
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert!(preview.filtered_reason.is_none());
        assert!(preview.final_text.contains("狗头"));
        assert!(!preview.final_text.contains("doge"));
        assert_eq!(preview.event, event);
        event.is_bilibili_emoticon = false;
        event.message = "晚上好[doge]".into();
        event.emotes[0].large = false;
        rules.emote_words.clear();
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert!(preview.final_text.contains("晚上好"));
        assert!(!preview.final_text.contains("doge"));
    }

    #[test]
    fn words_numbers_and_text_with_emoji_keep_their_original_speech() {
        let rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        for text in [
            "你好😀",
            "😀 hello",
            "123",
            "1",
            "1️",
            "1️⃣ 2",
            "🅰️ A",
            "[普通文字]",
            "こんにちは",
            "안녕",
        ] {
            let preview = rules
                .preview(&LiveEvent::danmaku(1, None, "观众", text), &[], &[])
                .unwrap();
            assert!(preview.filtered_reason.is_none(), "{text:?}");
            assert_eq!(preview.final_text, text);
            assert!(preview.needs_tts(), "{text:?}");
        }
    }

    #[test]
    fn emoji_dictionary_readings_and_sound_triggers_remain_explicit_content() {
        let mut rules = RuleSet {
            templates: EventTemplates {
                danmaku: "{message}".into(),
                ..Default::default()
            },
            message_words: vec![Replacement {
                from: "😀".into(),
                to: "笑脸".into(),
            }],
            ..Default::default()
        };
        let event = LiveEvent::danmaku(1, None, "观众", "😀");
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert!(preview.filtered_reason.is_none());
        assert_eq!(preview.final_text, "笑脸");
        assert!(preview.needs_tts());

        rules.sounds.push(SoundRule {
            trigger: "😀".into(),
            asset_id: "laugh".into(),
        });
        let event = LiveEvent::danmaku(1, None, "观众", "😀 1️⃣ 🅰️");
        let preview = rules.preview(&event, &[], &[]).unwrap();
        assert!(preview.filtered_reason.is_none());
        assert!(preview.has_playable_audio());
        assert!(!preview.needs_tts());
        assert_eq!(
            preview.parts,
            vec![
                PlanPart::Sound {
                    trigger: "😀".into(),
                    asset_id: "laugh".into()
                },
                PlanPart::Text(" 1️⃣ 🅰️".into()),
            ]
        );
    }

    #[test]
    fn dictionary_removal_or_emoji_replacement_cannot_leave_username_only_speech() {
        for to in ["", "😀", "1️⃣"] {
            let rules = RuleSet {
                message_words: vec![Replacement {
                    from: "内容".into(),
                    to: to.into(),
                }],
                ..Default::default()
            };
            let preview = rules
                .preview(&LiveEvent::danmaku(1, None, "观众", "内容"), &[], &[])
                .unwrap();
            assert_eq!(
                preview.filtered_reason.as_deref(),
                Some("消息没有可播报内容")
            );
        }
    }

    #[test]
    fn blank_message_gate_does_not_suppress_gift_guard_or_super_chat_announcements() {
        for kind in [EventKind::Gift, EventKind::Guard, EventKind::SuperChat] {
            let mut event = LiveEvent::danmaku(1, None, "观众", "😀");
            event.kind = kind;
            event.price_yuan = 100.0;
            event.gift_name = "礼物".into();
            event.guard_name = "舰长".into();
            let preview = RuleSet::default().preview(&event, &[], &[]).unwrap();
            assert!(preview.filtered_reason.is_none());
            assert!(preview.has_playable_audio());
        }
    }

    #[test]
    fn filters_and_uid_binding() {
        let mut rules = RuleSet {
            default_preset_id: Some("default".into()),
            ..Default::default()
        };
        let presets = vec![sample_voice("default"), sample_voice("uid")];
        let bindings = vec![
            VoiceBinding {
                platform: "bilibili".into(),
                user_id: None,
                user_name: None,
                legacy_user_name: Some("A".into()),
                preset_id: "old".into(),
                enabled: true,
            },
            VoiceBinding {
                platform: "bilibili".into(),
                user_id: Some(7),
                user_name: None,
                legacy_user_name: None,
                preset_id: "uid".into(),
                enabled: true,
            },
        ];
        let event = LiveEvent::danmaku(1, Some(7), "A", "hello");
        let preview = rules.preview(&event, &presets, &bindings).unwrap();
        assert_eq!(preview.voice.as_ref().unwrap().id, "uid");
        assert_eq!(preview.default_voice.as_ref().unwrap().id, "default");
        assert!(preview.voice_from_binding);
        assert!(preview.pending_legacy_binding);
        rules.events.danmaku_on = false;
        assert_eq!(
            rules
                .preview(&event, &presets, &bindings)
                .unwrap()
                .filtered_reason
                .as_deref(),
            Some("弹幕播报已关闭")
        );
    }

    #[test]
    fn explicit_name_binding_matches_exactly_but_confirmed_uid_wins() {
        let rules = RuleSet {
            default_preset_id: Some("default".into()),
            ..Default::default()
        };
        let presets = vec![
            sample_voice("default"),
            sample_voice("name"),
            sample_voice("uid"),
            sample_voice("legacy"),
        ];
        let bindings = vec![
            VoiceBinding {
                platform: "bilibili".into(),
                user_id: None,
                user_name: None,
                legacy_user_name: Some("观众".into()),
                preset_id: "legacy".into(),
                enabled: true,
            },
            VoiceBinding {
                platform: "bilibili".into(),
                user_id: None,
                user_name: Some("观众".into()),
                legacy_user_name: None,
                preset_id: "name".into(),
                enabled: true,
            },
            VoiceBinding {
                platform: "bilibili".into(),
                user_id: Some(7),
                user_name: None,
                legacy_user_name: None,
                preset_id: "uid".into(),
                enabled: true,
            },
        ];
        let preview = |id, name: &str| {
            rules
                .preview(
                    &LiveEvent::danmaku(1, id, name, "你好"),
                    &presets,
                    &bindings,
                )
                .unwrap()
        };
        assert_eq!(preview(Some(7), "观众").voice.unwrap().id, "uid");
        assert_eq!(preview(Some(8), "观众").voice.unwrap().id, "name");
        assert_eq!(preview(None, "观众").voice.unwrap().id, "name");
        assert_eq!(preview(Some(8), "观众 ").voice.unwrap().id, "default");
        assert_eq!(preview(Some(8), "观眾").voice.unwrap().id, "default");
        let legacy_only = rules
            .preview(
                &LiveEvent::danmaku(1, Some(8), "观众", "你好"),
                &presets,
                &bindings[..1],
            )
            .unwrap();
        assert_eq!(legacy_only.voice.unwrap().id, "default");
        assert!(legacy_only.pending_legacy_binding);
    }
}
