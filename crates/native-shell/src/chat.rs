use danmakuvoice::{NativeChatAction, NativeChatScope};
use eframe::egui::{self, Event, Key, TextEdit, Ui};
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::Arc;

mod feedback;
pub(super) mod picker;

pub(super) const SEND_ID: &str = "lake-compose-send";
pub(super) const EMOTICONS_ID: &str = "lake-compose-emoticons";

fn compose_button(
    ui: &mut Ui,
    id: &str,
    rect: egui::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
    day_glass: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        ui.allocate_rect(rect, egui::Sense::hover());
        let res = ui.interact(rect, egui::Id::new(id), egui::Sense::click());
        res.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if id == EMOTICONS_ID {
            ui.ctx()
                .accesskit_node_builder(res.id, |n| n.set_expanded(selected));
        }
        let active = selected || res.hovered() || res.has_focus();
        let ink = if day_glass && enabled {
            if active || id == SEND_ID {
                egui::Color32::from_rgb(251, 249, 255)
            } else {
                egui::Color32::from_rgb(208, 201, 240)
            }
        } else if active || (id == SEND_ID && enabled) {
            egui::Color32::from_rgb(226, 205, 255)
        } else {
            ui.visuals().weak_text_color()
        };
        let stroke = egui::Stroke::new(1.4, ink);
        let c = rect.center();
        let p = |x, y| c + egui::vec2(x, y);
        let painter = ui.painter();
        if active {
            painter.circle_filled(c, 14., ink.gamma_multiply(0.12));
        }
        if id == EMOTICONS_ID {
            painter.circle_stroke(c, 6.4, stroke);
            painter.circle_filled(p(-2.1, -1.5), 0.9, ink);
            painter.circle_filled(p(2.1, -1.5), 0.9, ink);
            painter.add(egui::Shape::line(
                vec![p(-2.6, 1.6), p(-1.2, 2.7), p(1.2, 2.7), p(2.6, 1.6)],
                stroke,
            ));
        } else {
            painter.line_segment([p(-6., 0.), p(6., 0.)], stroke);
            painter.add(egui::Shape::line(
                vec![p(1., -5.), p(6., 0.), p(1., 5.)],
                stroke,
            ));
        }
        if res.has_focus() {
            painter.rect_stroke(rect.shrink(1.), 11., stroke, egui::StrokeKind::Inside);
        }
        if id == SEND_ID {
            res.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label)
        } else {
            res.on_hover_cursor(egui::CursorIcon::PointingHand)
        }
    })
    .inner
}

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
    icon: Option<String>,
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
    url: Option<String>,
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
    pub(super) glass: danmaku_native_scene::GlassBackdrop,
    assets: crate::emote_assets::Assets,
    scope: Option<NativeChatScope>,
    draft: String,
    composing: bool,
    restore_focus: bool,
    focus_mention: bool,
    picker: bool,
    pack: usize,
    reset_scroll: bool,
    motion: crate::panel_motion::Motion,
    picker_height: Option<f32>,
    selected_pack: Option<SelectedPack>,
    refresh_pack: bool,
    metadata_requested: bool,
    sent_text: Option<String>,
    sending: bool,
    sticker_sent: bool,
    refresh_error: bool,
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
                glass: self.glass.clone(),
                reset_scroll: true,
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
        self.sticker_sent = self.sending && self.sent_text.is_none() && result.is_ok();
        self.refresh_error = !self.sending && result.is_err();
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
        night: bool,
        motion: bool,
    ) -> Option<NativeChatAction> {
        let tr = |zh, en| if english { en } else { zh };
        self.observe(view.scope);
        let available = enabled && view.scope.uid.is_some();
        let mut action = None;
        let mut ime = self.composing;
        let row = ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 42.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                let right = ui.max_rect().right();
                let center_y = ui.max_rect().center().y;
                let button_rect = |inset| {
                    egui::Rect::from_center_size(
                        egui::pos2(right - inset, center_y),
                        // Preserve the waterline icons' original centers.
                        // The neighboring targets meet but never overlap.
                        egui::vec2(30., 32.),
                    )
                };
                let count_space = if self.draft.is_empty() {
                    0.
                } else {
                    let counter = format!(
                        "{}/{}",
                        self.draft.encode_utf16().count(),
                        view.message_limit
                    );
                    ui.painter()
                        .layout_no_wrap(
                            counter,
                            egui::FontId::proportional(13.),
                            ui.visuals().text_color(),
                        )
                        .size()
                        .x
                        + 12.
                };
                let width = (ui.available_width() - 60. - count_space).max(48.);
                let id = ui.make_persistent_id("message");
                // The day lake is light behind the counter. Tint only the
                // active editor and keep the resting waterline untouched.
                let day_glass = !night
                    && (!self.draft.is_empty() || self.picker || ui.memory(|m| m.has_focus(id)));
                if !night {
                    let t = ui.ctx().animate_bool_with_time(
                        id.with("editing"),
                        day_glass,
                        if motion { 0.16 } else { 0. },
                    );
                    if t > 0. {
                        let backing = ui.max_rect().expand2(egui::vec2(8., -2.));
                        ui.painter().rect_filled(
                            backing,
                            12.,
                            egui::Color32::from_rgba_unmultiplied(29, 25, 60, 142)
                                .gamma_multiply(t),
                        );
                    }
                }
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
                    crate::pacing::text(
                        TextEdit::singleline(&mut self.draft)
                            .id(id)
                            .text_color(egui::Color32::from_rgb(251, 249, 255))
                            .return_key(None)
                            .frame(egui::Frame::NONE)
                            .font(egui::FontId::proportional(14.5))
                            .min_size(egui::vec2(0., 24.))
                            .vertical_align(egui::Align::Center)
                            .margin(egui::Margin::symmetric(2, 1))
                            .desired_width(width)
                            .hint_text(tr("说点什么…", "Say something…")),
                    ),
                );
                field.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::TextEdit,
                        available,
                        tr("发送弹幕", "Chat message"),
                    )
                });
                if view.scope.uid.is_none() {
                    field.clone().on_disabled_hover_text(tr(
                        "请先扫码登录 B站账号",
                        "Sign in to Bilibili by QR code first",
                    ));
                }
                if available
                    && std::mem::take(&mut self.restore_focus)
                    && ui.memory(|m| m.focused().is_none())
                {
                    field.request_focus();
                }
                if field.gained_focus() {
                    self.picker = false;
                }
                if field.changed() && matches!(self.status, Some(Ok(()))) {
                    self.status = None;
                }
                ime |= crate::rule_toggles::ime_state(ui, &field, &mut self.composing);
                if field.lost_focus() {
                    self.composing = false;
                }
                let count = self.draft.encode_utf16().count();
                if count != 0 {
                    let mut counter =
                        egui::RichText::new(format!("{count}/{}", view.message_limit))
                            .size(13.)
                            .color(egui::Color32::from_rgb(225, 218, 247));
                    if count > view.message_limit {
                        counter = counter.color(egui::Color32::from_rgb(255, 172, 192));
                    }
                    ui.label(counter);
                }
                let valid = available
                    && !ime
                    && !self.draft.trim().is_empty()
                    && count <= view.message_limit
                    && !self.draft.chars().any(char::is_control);
                if compose_button(
                    ui,
                    EMOTICONS_ID,
                    button_rect(39.),
                    tr("表情包", "Emoticons"),
                    available && !ime,
                    self.picker,
                    day_glass,
                )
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
                if compose_button(
                    ui,
                    SEND_ID,
                    button_rect(9.),
                    tr("发送", "Send"),
                    valid,
                    false,
                    day_glass,
                )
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
                field.has_focus()
            },
        );
        let line = row.response.rect;
        let stroke = if row.inner {
            ui.visuals().selection.stroke
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        ui.painter()
            .line_segment([line.left_bottom(), line.right_bottom()], stroke);
        if action.is_none() && !self.picker {
            self.show_feedback(ui, line, view, english, night);
        }
        if self.picker
            && !ime
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.picker = false;
            ui.memory_mut(|m| m.request_focus(egui::Id::new(EMOTICONS_ID)));
        }
        let pose = self.motion.frame(
            crate::panel_motion::Panel::Picker,
            self.picker,
            ui.input(|i| i.time),
            !motion,
        );
        if pose.moving {
            crate::pacing::animate(ui.ctx());
        }
        if self.picker || pose.opacity > 0. {
            if self.picker && std::mem::take(&mut self.refresh_pack) {
                self.pack = self
                    .selected_pack
                    .as_ref()
                    .and_then(|s| s.locate(&view.emoticons))
                    .unwrap_or(self.pack)
                    .min(view.emoticons.len().saturating_sub(1));
            }
            let controls = picker::Controls {
                english,
                night,
                motion,
                pose,
                enabled: self.picker && available && !ime && action.is_none(),
            };
            if let Some(next) = self.show_picker(ui, view, controls) {
                if matches!(next, NativeChatAction::SendEmoticon(_)) {
                    self.sending = true;
                    self.picker = false;
                    ui.memory_mut(|m| m.request_focus(egui::Id::new(EMOTICONS_ID)));
                }
                action = Some(next);
            }
        } else {
            self.picker_height = None;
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
    fn catalog_click_keys_failed_images_and_room_transition() {
        let ctx = egui::Context::default();
        let room = |room| {
            ChatView::read(json!({
            "scope":{"uid":42,"selected_room":room,"account_epoch":0,"chat_epoch":0},
            "account_id":42,"room_id":room,"message_limit":20,"warnings":[],
            "emoticons":(["First","Last"].map(|name| json!({"source":"live","name":name,
                "icon":"https://i0.hdslb.com/bfs/test/image.webp",
                "emoticons":[{"emoji":"Broken image","emoticon_unique":format!("{room}-{name}"),"allowed":true,"url":"https://i0.hdslb.com/bfs/test/bad.webp"},
                {"emoji":"Restricted","emoticon_unique":"no","allowed":false,"description":"members only","url":"https://i0.hdslb.com/bfs/test/image.webp"}]})))
        })).unwrap().unwrap()
        };
        let mut view = room(123);
        let mut editor = Composer::default();
        editor.observe(view.scope);
        editor.picker = true;
        editor.assets.catalog_fixture = Some(|url| {
            Some(if url.path().ends_with("/image.webp") {
                include_bytes!("../tests/fixtures/received-emote.webp").to_vec()
            } else {
                vec![0]
            })
        });
        let frame = |editor: &mut Composer, view: &ChatView, events| {
            let mut action = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 720.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if let Some(next) = editor.show(ui, view, true, true, false, false) {
                        action = Some(next);
                    }
                },
            );
            out.textures_delta.clear();
            let labels = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.pos + text.galley.size() * 0.5,
                    )),
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>();
            let images = ctx.tessellate(out.shapes, out.pixels_per_point).iter().filter(|item| matches!(&item.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())).count();
            (labels, images, action)
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let (labels, images, _) = frame(&mut editor, &view, vec![]);
            assert!(
                !["First", "Restricted", "Broken image", "members only"]
                    .iter()
                    .any(|label| labels.contains_key(*label))
            );
            if images > 0 {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let click = |editor: &mut Composer, view: &ChatView, id: egui::Id| {
            frame(editor, view, vec![]);
            let pos = ctx.read_response(id).unwrap().rect.center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(editor, view, vec![Event::PointerMoved(pos), pointer(true)]);
            frame(editor, view, vec![pointer(false)]).2
        };
        assert!(click(&mut editor, &view, picker::tab_id(0)).is_none());
        for (key, expected) in [
            (Key::ArrowLeft, 1),
            (Key::ArrowRight, 0),
            (Key::End, 1),
            (Key::Home, 0),
        ] {
            frame(
                &mut editor,
                &view,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            assert_eq!(editor.pack, expected, "{key:?}");
        }
        assert!(click(&mut editor, &view, picker::item_id("no")).is_none());
        assert!(
            matches!(click(&mut editor,&view,picker::item_id("123-First")),Some(NativeChatAction::SendEmoticon(token)) if token=="123-First")
        );
        editor.picker = true;
        view = room(456);
        assert!(frame(&mut editor, &view, vec![]).2.is_none());
        assert!(!editor.picker && !editor.sending && editor.assets.catalog_fixture.is_none());
        editor.picker = true;
        editor.assets.catalog_fixture = Some(|_| None);
        frame(&mut editor, &view, vec![]);
        let Some(NativeChatAction::SendEmoticon(token)) =
            click(&mut editor, &view, picker::item_id("456-First"))
        else {
            panic!("no sticker action after room change")
        };
        assert_eq!(token, "456-First");
        #[cfg(all(windows, feature = "qa-fixtures"))]
        verify_catalog_send(&token);
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    fn verify_catalog_send(token: &str) {
        use danmakuvoice_engine::{bilibili::BiliSession, chat_send::ChatSendClient};
        let server = crate::test_platform::Platform::open(|path, body| match path {
            "/x/web-interface/nav" => json!({"code":0,"data":{"isLogin":true,"mid":42,"wbi_img":{
                "img_url":"https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
                "sub_url":"https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png"}}}),
            "/room/v2/Room/room_id_by_uid" => json!({"code":0,"data":{"room_id":456}}),
            "/room/v1/Room/get_info" => {
                json!({"code":0,"data":{"room_id":456,"uid":42,"live_status":0}})
            }
            "/xlive/web-room/v1/index/getInfoByUser" => {
                json!({"code":0,"data":{"info":{"uid":42},"property":{"danmu":{"length":20}}}})
            }
            "/xlive/web-ucenter/v2/emoticon/GetEmoticons" => {
                json!({"code":0,"data":{"data":[{"pkg_name":"First","pkg_type":1,"emoticons":[{"emoji":"Broken image","emoticon_unique":"456-First","perm":1}]}]}})
            }
            "/msg/send" => {
                for (key, value) in [("roomid", "456"), ("msg", "456-First"), ("dm_type", "1")] {
                    assert!(body.contains(&format!("name=\"{key}\"\r\n\r\n{value}\r\n")));
                }
                json!({"code":0})
            }
            _ => panic!("unexpected endpoint {path}"),
        });
        let session = BiliSession::from_secret_payload(
            br#"{"user_id":42,"sessdata":"fixture-only","bili_jct":"mock-csrf"}"#,
        )
        .unwrap();
        let client = ChatSendClient::loopback_fixture(server.port).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert_eq!(
            runtime
                .block_on(client.send_emoticon(&session, token))
                .unwrap(),
            456
        );
        assert_eq!(server.finish(), vec!["/msg/send"]);
    }

    #[test]
    fn tab_reaches_the_last_row_and_enter_sends_only_the_focused_item() {
        let ctx = egui::Context::default();
        let view = ChatView::read(json!({
            "scope":{"uid":42,"selected_room":123,"account_epoch":0,"chat_epoch":0},
            "account_id":42,"room_id":123,"message_limit":20,"warnings":[],
            "emoticons":[{"name":"Catalog","source":"live","emoticons":(0..55).map(|i| json!({
                "emoji":format!("Item {i}"),"emoticon_unique":i.to_string(),"allowed":i!=53
            })).collect::<Vec<_>>()}]
        }))
        .unwrap()
        .unwrap();
        let mut composer = Composer::default();
        composer.observe(view.scope);
        composer.picker = true;
        let mut frame = |events| {
            let mut action = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(780., 580.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if let Some(next) = composer.show(ui, &view, true, true, false, false) {
                        action = Some(next);
                    }
                },
            );
            out.textures_delta.clear();
            action
        };
        let press = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![]);
        frame(vec![]);
        ctx.memory_mut(|m| m.request_focus(picker::item_id("0")));
        for index in 0..54 {
            if index != 53 {
                assert!(frame(vec![press(Key::Tab)]).is_none());
            }
        }
        assert_eq!(ctx.memory(|m| m.focused()), Some(picker::item_id("54")));
        for _ in 0..30 {
            frame(vec![]);
        }
        let last = ctx.read_response(picker::item_id("54")).unwrap();
        assert!(last.interact_rect.contains(last.rect.center()));
        assert!(
            matches!(frame(vec![press(Key::Enter)]),Some(NativeChatAction::SendEmoticon(token)) if token=="54")
        );
    }

    #[test]
    fn day_backing_covers_both_icons_while_picking_or_editing_only() {
        let view = ChatView::read(json!({
            "scope":{"uid":1,"selected_room":2,"account_epoch":0,"chat_epoch":0},
            "account_id":1,"room_id":2,"message_limit":20,"emoticons":[],"warnings":[]
        }))
        .unwrap()
        .unwrap();
        for (night, picker, draft, tinted) in [
            (false, false, "", false),
            (false, true, "", true),
            (false, true, "ab", true),
            (false, false, "ab", true),
            (true, false, "ab", false),
        ] {
            let ctx = egui::Context::default();
            let mut editor = Composer::default();
            editor.observe(view.scope);
            editor.picker = picker;
            editor.draft = draft.into();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(780., 580.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    assert!(editor.show(ui, &view, true, true, night, false).is_none());
                },
            );
            out.textures_delta.clear();
            let open = ctx.read_response(egui::Id::new(EMOTICONS_ID)).unwrap();
            let send = ctx.read_response(egui::Id::new(SEND_ID)).unwrap();
            assert_eq!(send.enabled(), !draft.is_empty());
            let covered = out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(r)
                    if (140..255).contains(&r.fill.a())
                        && r.rect.contains_rect(open.rect)
                        && r.rect.contains_rect(send.rect))
            });
            assert_eq!(covered, tinted);
        }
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
                    editor.show(ui, &view, false, enabled, false, false),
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
                    if let Some(next) = editor.show(ui, &view, english, true, false, false) {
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
