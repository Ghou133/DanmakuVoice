use danmakuvoice::{NativeChatAction, NativeChatScope};
use eframe::egui::{self, Button, Event, ImeEvent, Key, TextEdit, Ui};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct ChatView {
    pub scope: NativeChatScope,
    message_limit: usize,
    emoticons: Vec<Pack>,
    warnings: Vec<String>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Pack {
    name: String,
    emoticons: Vec<Sticker>,
}

#[derive(Debug, Deserialize)]
struct Sticker {
    emoticon_unique: String,
    emoji: String,
    allowed: bool,
    description: Option<String>,
}

impl ChatView {
    pub fn read(value: serde_json::Value) -> Result<Option<Arc<Self>>, String> {
        if value["scope"].is_null() {
            return Ok(None);
        }
        serde_json::from_value(value)
            .map(|view| Some(Arc::new(view)))
            .map_err(|_| "无法读取弹幕发送区".into())
    }
}

#[derive(Default)]
pub struct Composer {
    scope: Option<NativeChatScope>,
    draft: String,
    composing: bool,
    restore_focus: bool,
    picker: bool,
    metadata_requested: bool,
    sent_text: Option<String>,
    sending: bool,
    status: Option<Result<(), String>>,
}

impl Composer {
    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn settle(
        &mut self,
        request: NativeChatScope,
        current: Option<NativeChatScope>,
        result: Result<(), String>,
    ) {
        if current != Some(request) || self.scope != Some(request) {
            return;
        }
        if let Some(text) = self.sent_text.take()
            && result.is_ok()
            && self.draft == text
        {
            self.draft.clear();
        }
        if self.sending || result.is_err() {
            self.status = Some(result);
        }
        self.sending = false;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        view: &ChatView,
        english: bool,
        enabled: bool,
    ) -> Option<NativeChatAction> {
        let tr = |zh, en| if english { en } else { zh };
        if self.scope != Some(view.scope) {
            *self = Self {
                scope: Some(view.scope),
                draft: std::mem::take(&mut self.draft),
                ..Self::default()
            };
        }
        let available = enabled && view.scope.uid.is_some();
        let mut action = None;
        let mut ime = self.composing;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 158.).max(48.);
            let field = ui.add_enabled(
                available,
                TextEdit::singleline(&mut self.draft)
                    .id_salt("message")
                    .return_key(None)
                    .desired_width(width)
                    .hint_text(tr("说点什么…", "Say something…")),
            );
            field.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::TextEdit,
                    available,
                    tr("发送弹幕", "Chat message"),
                )
            });
            if available
                && std::mem::take(&mut self.restore_focus)
                && ui.memory(|m| m.focused().is_none())
            {
                field.request_focus();
            }
            if field.has_focus() || field.lost_focus() {
                ui.input(|i| {
                    for event in &i.events {
                        if let Event::Ime(event) = event {
                            ime = true;
                            match event {
                                ImeEvent::Preedit { text, .. } => self.composing = !text.is_empty(),
                                ImeEvent::Commit(_) => self.composing = false,
                                _ => {}
                            }
                        }
                    }
                });
            }
            if field.lost_focus() {
                self.composing = false;
            }
            let count = self.draft.encode_utf16().count();
            if count != 0 {
                ui.label(format!("{count}/{}", view.message_limit));
            }
            let valid = available
                && !ime
                && !self.draft.trim().is_empty()
                && count <= view.message_limit
                && !self.draft.chars().any(char::is_control);
            if ui
                .add_enabled(available && !ime, Button::new(tr("表情包", "Emoticons")))
                .clicked()
            {
                self.picker = !self.picker;
                if self.picker {
                    action = Some(NativeChatAction::Refresh);
                }
            }
            let enter = field.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui
                .add_enabled(valid, Button::new(tr("发送", "Send")))
                .clicked()
                || (valid && enter)
            {
                self.sent_text = Some(self.draft.clone());
                self.sending = true;
                action = Some(NativeChatAction::SendText(self.draft.trim().to_owned()));
            } else if field.gained_focus() && !self.metadata_requested && action.is_none() {
                action = Some(NativeChatAction::Refresh);
            }
            if action.is_some() && field.has_focus() {
                self.restore_focus = true;
            }
        });
        if view.scope.uid.is_none() {
            ui.weak(tr(
                "请先扫码登录 B站账号",
                "Sign in to Bilibili to send a message",
            ));
        }
        if let Some(status) = &self.status {
            ui.label(match status {
                Ok(()) => tr("已发送", "Sent"),
                Err(error) => error.as_str(),
            });
        }
        if self.status.is_none()
            && !self.picker
            && let Some(error) = &view.error
        {
            ui.label(error);
        }
        if self.picker {
            let mut open = true;
            egui::Window::new(tr("表情包", "Emoticons"))
                .id("chat-emoticons".into())
                .open(&mut open)
                .resizable(true)
                .default_width(300.)
                .vscroll(true)
                .show(ui.ctx(), |ui| {
                    for warning in view.warnings.iter().chain(view.error.iter()) {
                        ui.label(warning);
                    }
                    if view.emoticons.is_empty() {
                        ui.label(tr("暂无可发送的表情包", "No emoticons available"));
                    }
                    for pack in &view.emoticons {
                        ui.label(&pack.name);
                        ui.horizontal_wrapped(|ui| {
                            for item in &pack.emoticons {
                                let button = ui.add_enabled(
                                    available
                                        && !ime
                                        && item.allowed
                                        && !item.emoticon_unique.is_empty(),
                                    Button::new(&item.emoji),
                                );
                                if button.clicked() {
                                    self.sending = true;
                                    action = Some(NativeChatAction::SendEmoticon(
                                        item.emoticon_unique.clone(),
                                    ));
                                }
                                if let Some(reason) = &item.description {
                                    button.on_disabled_hover_text(reason);
                                }
                            }
                        });
                    }
                });
            self.picker = open && !matches!(action, Some(NativeChatAction::SendEmoticon(_)));
        }
        if action.is_some() {
            self.status = None;
        }
        if matches!(action, Some(NativeChatAction::Refresh)) {
            self.metadata_requested = true;
        }
        action
    }
}
