use danmakuvoice::{NativeChatAction, NativeChatScope};
use eframe::egui::{self, Button, Event, Key, TextEdit, Ui};
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct ChatView {
    pub scope: NativeChatScope,
    account_id: Option<u64>,
    room_id: Option<u64>,
    message_limit: usize,
    emoticons: Vec<Pack>,
    warnings: Vec<String>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Pack {
    source: String,
    pkg_type: Option<u64>,
    name: String,
    emoticons: Vec<Sticker>,
}

struct SelectedPack {
    source: String,
    kind: Option<u64>,
    name: String,
    tokens: HashSet<String>,
}

impl SelectedPack {
    fn from_pack(pack: &Pack) -> Self {
        Self {
            source: pack.source.clone(),
            kind: pack.pkg_type,
            name: pack.name.clone(),
            tokens: pack
                .emoticons
                .iter()
                .map(|s| s.emoticon_unique.clone())
                .collect(),
        }
    }

    fn locate(&self, packs: &[Pack]) -> Option<usize> {
        packs
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.source == self.source && p.pkg_type == self.kind && p.name == self.name
            })
            .max_by_key(|(i, p)| {
                (
                    p.emoticons
                        .iter()
                        .filter(|s| self.tokens.contains(&s.emoticon_unique))
                        .count(),
                    std::cmp::Reverse(*i),
                )
            })
            .map(|(i, _)| i)
    }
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
        let mut view: Self = serde_json::from_value(value).map_err(|_| "无法读取弹幕发送区")?;
        if view.account_id.is_none() || view.account_id != view.scope.uid {
            view.message_limit = 20;
            view.emoticons.clear();
            view.warnings.clear();
        }
        Ok(Some(Arc::new(view)))
    }
}

#[derive(Default)]
pub struct Composer {
    scope: Option<NativeChatScope>,
    draft: String,
    composing: bool,
    restore_focus: bool,
    focus_mention: bool,
    picker: bool,
    pack: usize,
    selected_pack: Option<SelectedPack>,
    refresh_pack: bool,
    metadata_requested: bool,
    sent_text: Option<String>,
    sending: bool,
    status: Option<Result<(), String>>,
}

impl Composer {
    pub(super) fn owns_keyboard(&self) -> bool {
        self.picker || self.composing
    }

    fn observe(&mut self, scope: NativeChatScope) {
        if self.scope != Some(scope) {
            *self = Self {
                scope: Some(scope),
                draft: std::mem::take(&mut self.draft),
                ..Self::default()
            };
        }
    }

    pub fn mention(&mut self, view: &ChatView, name: &str) {
        self.observe(view.scope);
        let mut draft = format!("@{} {}", name.trim(), self.draft);
        let mut units = 0;
        if let Some((end, _)) = draft.char_indices().find(|(_, ch)| {
            units += ch.len_utf16();
            units > view.message_limit
        }) {
            draft.truncate(end);
        }
        self.draft = draft;
        self.picker = false;
        self.focus_mention = true;
    }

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
        self.refresh_pack = true;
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
        self.observe(view.scope);
        let available = enabled && view.scope.uid.is_some();
        let mut action = None;
        let mut ime = self.composing;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 158.).max(48.);
            let id = ui.make_persistent_id("message");
            if available && std::mem::take(&mut self.focus_mention) {
                ui.memory_mut(|memory| memory.request_focus(id));
                let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let end = egui::text::CCursor::new(self.draft.chars().count());
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ui.ctx(), id);
                self.restore_focus = false;
            }
            let field = ui.add_enabled(
                available,
                TextEdit::singleline(&mut self.draft)
                    .id(id)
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
            ime |= crate::rule_toggles::ime_state(ui, &field, &mut self.composing);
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
            let enter = field.has_focus()
                && ui.input(|i| {
                    i.events.iter().any(|e| {
                        matches!(
                            e,
                            Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                repeat: false,
                                ..
                            }
                        )
                    })
                });
            if ui
                .add_enabled(valid, Button::new(tr("发送", "Send")))
                .clicked()
                || (valid && enter)
            {
                self.sent_text = Some(self.draft.clone());
                self.sending = true;
                action = Some(NativeChatAction::SendText(self.draft.trim().to_owned()));
            } else if available
                && !ime
                && !self.metadata_requested
                && (view.account_id != view.scope.uid || view.room_id.is_none())
                && view.error.is_none()
                && action.is_none()
            {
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
        if self.picker
            && !ime
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.picker = false;
        }
        if self.picker {
            if std::mem::take(&mut self.refresh_pack) {
                self.pack = self
                    .selected_pack
                    .as_ref()
                    .and_then(|s| s.locate(&view.emoticons))
                    .unwrap_or(self.pack)
                    .min(view.emoticons.len().saturating_sub(1));
            }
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
                    ui.horizontal_wrapped(|ui| {
                        for (index, pack) in view.emoticons.iter().enumerate() {
                            if ui
                                .selectable_label(self.pack == index, &pack.name)
                                .clicked()
                            {
                                self.pack = index;
                                self.selected_pack = Some(SelectedPack::from_pack(pack));
                            }
                        }
                    });
                    if let Some(pack) = view.emoticons.get(self.pack) {
                        if self.selected_pack.is_none() {
                            self.selected_pack = Some(SelectedPack::from_pack(pack));
                        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack(source: &str, tokens: &[&str]) -> Pack {
        serde_json::from_value(json!({"source":source, "name":"同名包", "pkg_type":1,
            "emoticons":tokens.iter().map(|key|json!({"emoji":key,"emoticon_unique":key,"allowed":true})).collect::<Vec<_>>()})).unwrap()
    }

    #[test]
    fn first_visible_frame_reads_missing_metadata_once_without_focus() {
        let ctx = egui::Context::default();
        let mut editor = Composer::default();
        let mut frame = |room, epoch, error, enabled| {
            let view = ChatView::read(json!({
                "scope":{"uid":1,"selected_room":2,"account_epoch":0,"chat_epoch":epoch},
                "room_id":room,"account_id":1,"error":error,
                "message_limit":20,"emoticons":[],"warnings":[]
            }))
            .unwrap()
            .unwrap();
            let mut refresh = false;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                refresh |= matches!(
                    editor.show(ui, &view, false, enabled),
                    Some(NativeChatAction::Refresh)
                );
            });
            output.textures_delta.clear();
            refresh
        };
        assert!(!frame(None, 0, None, false));
        assert!(frame(None, 0, None, true));
        assert!(!frame(None, 0, None, true));
        assert!(!frame(Some(2), 1, None, true));
        assert!(!frame(None, 2, Some("fixture failure"), true));
        assert!(frame(None, 3, None, true));
    }

    #[test]
    fn refreshed_duplicate_pack_labels_keep_the_selected_platform_tokens() {
        let selection = SelectedPack::from_pack(&pack("live", &["a", "b"]));
        let next = [
            pack("account", &["a", "b"]),
            pack("live", &["x"]),
            pack("live", &["b", "c"]),
        ];
        assert_eq!(selection.locate(&next), Some(2));
        assert_eq!(selection.locate(&next[..1]), None);
    }

    #[test]
    fn c19_composer_preserves_preedit_across_language_switch_and_escape_closes_picker() {
        let ctx = egui::Context::default();
        let view = ChatView::read(json!({
            "scope":{"uid":1,"selected_room":2,"account_epoch":0,"chat_epoch":0},
            "account_id":1,"message_limit":20,"emoticons":[],"warnings":[]
        }))
        .unwrap()
        .unwrap();
        let mut editor = Composer::default();
        editor.mention(&view, "星");
        editor.metadata_requested = true;
        let frame = |editor: &mut Composer, english, events| {
            let mut action = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    if let Some(next) = editor.show(ui, &view, english, true) {
                        assert!(action.replace(next).is_none());
                    }
                },
            );
            output.textures_delta.clear();
            action
        };
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(frame(&mut editor, false, vec![]).is_none());
        let preedit = Event::Ime(egui::ImeEvent::Preedit {
            text: "xing".into(),
            active_range_chars: None,
        });
        assert!(frame(&mut editor, false, vec![preedit]).is_none());
        assert!(
            frame(
                &mut editor,
                true,
                vec![Event::Ime(egui::ImeEvent::Commit("\r".into()))]
            )
            .is_none()
        );
        assert!(editor.composing);
        assert!(
            frame(
                &mut editor,
                true,
                vec![
                    Event::Ime(egui::ImeEvent::Commit("星".into())),
                    key(Key::Enter)
                ]
            )
            .is_none()
        );
        assert_eq!(editor.draft(), "@星 星");
        editor.picker = true;
        assert!(frame(&mut editor, true, vec![key(Key::Escape)]).is_none());
        assert!(!editor.picker);
        assert_eq!(editor.draft(), "@星 星");
    }
}
