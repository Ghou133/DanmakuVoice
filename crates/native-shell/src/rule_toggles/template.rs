use crate::settings_ui::Ink;
use danmakuvoice::preview_rule_toggles::{
    MAX_TEMPLATE_BYTES, RuleTemplate, TemplateError, validate_template,
};
use eframe::egui::{
    self, Response, Ui,
    text::{CCursor, CCursorRange},
};
use std::{ops::Range, sync::Arc};

const MAX_DRAFT_CHARS: usize = MAX_TEMPLATE_BYTES + 1;

const TOKENS: [(&str, &str, &str); 6] = [
    ("{user_name}", "名字", "Name"),
    ("{message}", "内容", "Message"),
    ("{gift_name}", "礼物", "Gift"),
    ("{gift_num}", "数量", "Quantity"),
    ("{price}", "金额", "Price"),
    ("{guard_name}", "舰长", "Member tier"),
];

// Keep every scalar in editable text. Only the read-only row substitutes
// localized names, so keyboard selection, IME and paste use the saved syntax.
fn token_text(ui: &Ui, text: &str, english: bool, editing: bool) -> egui::text::LayoutJob {
    let ink = Ink::new(ui);
    let plain = egui::TextFormat {
        font_id: egui::FontId::proportional(14.5),
        color: ink.text,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    if !editing {
        job.wrap.max_rows = 2;
    }
    let mut start = 0;
    for (at, _) in text.match_indices('{') {
        if let Some(&(token, zh, en)) = TOKENS
            .iter()
            .find(|(token, _, _)| text[at..].starts_with(token))
        {
            job.append(&text[start..at], 0., plain.clone());
            let mut emphasis = plain.clone();
            emphasis.color = token_color(ink, token);
            if editing {
                job.append(token, 0., emphasis);
            } else {
                let name = match (english, token) {
                    (true, "{message}") => "Text",
                    (true, "{gift_num}") => "Qty",
                    (true, _) => en,
                    (false, _) => zh,
                };
                job.append(&format!(" {name} "), 0., emphasis);
            }
            start = at + token.len();
        }
    }
    job.append(&text[start..], 0., plain);
    job
}

fn token_color(ink: Ink, token: &str) -> egui::Color32 {
    match token {
        "{user_name}" => ink.rose,
        "{gift_num}" | "{price}" => ink.live,
        _ => ink.accent,
    }
}

fn preview(ui: &mut Ui, text: &str, english: bool) -> Response {
    use egui::{Sense, Shape, Stroke, vec2};
    let ink = Ink::new(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
    let mut job = token_text(ui, text, english, false);
    job.wrap.max_width = (rect.width() - 37.).max(1.);
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &job.text)
    });
    let p = ui.painter();
    let hover = ui.ctx().animate_bool_with_time(
        r.id.with("pen"),
        r.hovered() || r.has_focus(),
        ui.style().animation_time,
    );
    if hover > 0. {
        p.rect_filled(rect, 10., ink.wash.gamma_multiply(hover));
    }
    ink.focus(ui, rect, &r);
    let galley = p.layout_job(job);
    p.galley(
        rect.left_center() + vec2(4., -galley.size().y * 0.5),
        galley,
        ink.text,
    );
    let tip = rect.right_center() + vec2(-15., -hover);
    let mark = Stroke::new(1.15, ink.quiet.lerp_to_gamma(ink.rose, hover));
    let at = |x, y| tip + vec2(x, y);
    p.add(Shape::closed_line(
        vec![
            at(-6., 6.),
            at(-5., 2.),
            at(3., -6.),
            at(6., -3.),
            at(-2., 5.),
        ],
        mark,
    ));
    p.line_segment([at(1., -4.), at(4., -1.)], mark);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// Give a short, local correction in the sheet. Preserve the engine's exact
// diagnostic, including its stable support code, in the hover detail.
fn correction(error: &TemplateError, english: bool) -> String {
    let tr = |zh: &str, en: &str| {
        if english {
            en.to_owned()
        } else {
            zh.to_owned()
        }
    };
    match error {
        TemplateError::UnclosedField => tr(
            "请在字段末尾补上 }，或写 {{ 表示左括号。",
            "Close the field with } or use {{ for a literal brace.",
        ),
        TemplateError::UnexpectedClose => tr(
            "请删去多余的 }，或写 }} 表示右括号。",
            "Remove the extra } or use }} for a literal brace.",
        ),
        TemplateError::UnknownField(name) => {
            let mut chars = name.chars().filter(|c| !c.is_control());
            let mut short: String = chars.by_ref().take(14).collect();
            if chars.next().is_some() {
                short.push('…');
            }
            if english {
                format!("Replace {{{short}}} using an Insert button.")
            } else {
                format!("请用插入按钮替换 {{{short}}}。")
            }
        }
        TemplateError::TooLarge(_) => tr(
            "文案太长，请缩短后保存。",
            "Shorten the template to save it.",
        ),
        _ => tr(
            "文案未保存，请检查字段。",
            "Check the fields before saving.",
        ),
    }
}

#[derive(Clone)]
struct Draft {
    text: String,
    base: String,
    revision: u64,
    selection: Option<Range<usize>>,
    composing: bool,
    focus_on_open: bool,
    error: Option<Arc<TemplateError>>,
}
impl Draft {
    fn new(source: &str, revision: u64) -> Self {
        Self {
            text: source.into(),
            base: source.into(),
            revision,
            selection: None,
            composing: false,
            focus_on_open: false,
            error: None,
        }
    }
    fn insert_token(&mut self, token: &str) -> Option<usize> {
        let chars = self.text.chars().count();
        let range = self.selection.clone().unwrap_or(chars..chars);
        let start = range.start.min(chars);
        let end = range.end.max(start).min(chars);
        if chars - (end - start) + token.len() > MAX_DRAFT_CHARS {
            return None;
        }
        // egui's cursor is in Unicode scalar values, not UTF-8 bytes.
        let at = |n: usize| {
            self.text
                .char_indices()
                .nth(n)
                .map_or(self.text.len(), |(offset, _)| offset)
        };
        self.text.replace_range(at(start)..at(end), token);
        let cursor = start + token.chars().count();
        self.selection = Some(cursor..cursor);
        Some(cursor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Text,
    Token(&'static str),
    Save,
    Reset,
    Reload,
    KeepDraft,
}

pub(super) fn editor(
    ui: &mut Ui,
    kind: RuleTemplate,
    source: &str,
    context: super::EditorContext,
    active: &mut Option<RuleTemplate>,
    mut witness: impl FnMut(Control, &Response),
) -> Option<String> {
    let super::EditorContext {
        revision,
        english,
        enabled,
    } = context;
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let id = ui.make_persistent_id(("rule-template-draft", kind.key()));
    let mut draft = ui
        .data(|d| d.get_temp::<Draft>(id))
        .unwrap_or_else(|| Draft::new(source, revision));
    if draft.revision != revision
        && !draft.composing
        && (draft.text == draft.base || draft.text == source)
    {
        draft = Draft::new(source, revision);
    }
    let stale = draft.revision != revision;
    ui.add_space(8.);
    let label = ui.label(
        egui::RichText::new(match kind {
            RuleTemplate::Chat => tr("弹幕", "Chat announcement text"),
            RuleTemplate::Gift => tr("礼物", "Gift announcement text"),
            RuleTemplate::SuperChat => tr("醒目留言", "Super Chat announcement text"),
            RuleTemplate::Guard => tr("大航海", "Membership announcement text"),
            RuleTemplate::Entry => tr("观众进场", "Room entry announcement text"),
        })
        .size(13.)
        .color(ink.secondary),
    );
    let field_id = id.with("text");
    if *active != Some(kind) && draft.text == draft.base && !draft.composing {
        let preview = ui
            .add_enabled_ui(enabled, |ui| preview(ui, &draft.text, english))
            .inner
            .labelled_by(label.id);
        witness(Control::Text, &preview);
        if preview.clicked() {
            *active = Some(kind);
            draft.focus_on_open = true;
            ui.ctx().request_repaint();
        }
        super::mark_draft(
            ui,
            super::DraftField::Template(kind),
            false,
            preview.rect,
            None,
        );
        ui.data_mut(|d| d.insert_temp(id, draft));
        return None;
    }
    // Publish focus only on the frame that also publishes the text field's
    // accessibility node. Windows consumes the tree at the end of each frame.
    if std::mem::take(&mut draft.focus_on_open) {
        ui.memory_mut(|m| m.request_focus(field_id));
    }
    let mut highlight = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
        let mut job = token_text(ui, text.as_str(), english, true);
        job.wrap.max_width = width;
        ui.painter().layout_job(job)
    };
    let scroll = ui
        .add_enabled_ui(enabled, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(id.with("scroll"))
                .max_height(ui.text_style_height(&egui::TextStyle::Body) * 3.0 + 18.0)
                .show(ui, |ui| {
                    crate::pacing::show_text(
                        ui,
                        egui::TextEdit::multiline(&mut draft.text)
                            .id(field_id)
                            // Retain one over-limit character so an oversized paste is refused
                            // rather than silently saved as an acceptable, truncated template.
                            .margin(egui::Margin::symmetric(10, 8))
                            .layouter(&mut highlight)
                            .font(egui::FontId::proportional(15.))
                            .char_limit(MAX_DRAFT_CHARS)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    )
                })
        })
        .inner;
    let field = scroll.inner;
    let r = field.response.response.labelled_by(label.id);
    witness(Control::Text, &r);
    let ime_frame = super::ime_state(ui, &r, &mut draft.composing);
    if (r.has_focus() || r.lost_focus())
        && let Some(range) = field.cursor_range
    {
        let range = range.as_sorted_char_range();
        draft.selection = Some(range.start.0..range.end.0);
    }
    if r.changed() && !draft.composing {
        draft.error = validate_template(&draft.text).err().map(Arc::new);
    }
    let writable = enabled && ui.input(|i| i.focused) && !stale && !draft.composing && !ime_frame;
    if r.has_focus() {
        *active = Some(kind);
    }
    let show_tools = *active == Some(kind);
    let mut insert = None;
    let mut hovering_tool = false;
    if show_tools {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = egui::vec2(6., 4.);
            ui.label(
                egui::RichText::new(tr("插入", "Insert"))
                    .color(ink.secondary)
                    .size(12.5),
            );
            for (token, zh, en) in TOKENS {
                let color = token_color(ink, token);
                let b = ui.add_enabled(
                    writable,
                    egui::Button::new(egui::RichText::new(tr(zh, en)).size(13.).color(color))
                        .corner_radius(9.),
                );
                hovering_tool |= b.contains_pointer();
                witness(Control::Token(token), &b);
                if b.clicked() {
                    insert = Some(token);
                }
            }
        });
    }
    let mut commit = false;
    if let Some(token) = insert
        && let Some(cursor) = draft.insert_token(token)
    {
        let mut state = field.state;
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
        state.store(ui.ctx(), r.id);
        r.request_focus();
        draft.error = validate_template(&draft.text).err().map(Arc::new);
        commit = true;
    }
    let dirty = draft.text != draft.base;
    let mut reload = false;
    let mut keep = false;
    if show_tools {
        ui.horizontal_wrapped(|ui| {
            let save = ui.add_enabled(
                writable && dirty && draft.error.is_none(),
                ink.primary(tr("保存文案", "Save text")),
            );
            hovering_tool |= save.contains_pointer();
            witness(Control::Save, &save);
            commit |= save.clicked();
            let reset = ui.add_enabled(writable, egui::Button::new(tr("恢复这句", "Reset line")));
            hovering_tool |= reset.contains_pointer();
            witness(Control::Reset, &reset);
            if reset.clicked() {
                draft.text = kind.default_text();
                draft.error = None;
                draft.selection = None;
                commit = true;
            }
            if stale && draft.base == source {
                let button = ui.add_enabled(
                    enabled && !draft.composing && !ime_frame && ui.input(|i| i.focused),
                    egui::Button::new(tr("保留并继续编辑", "Keep editing draft")),
                );
                hovering_tool |= button.contains_pointer();
                witness(Control::KeepDraft, &button);
                keep = button.clicked();
            }
            let b = ui.add_enabled(
                enabled && (dirty || stale || draft.composing),
                egui::Button::new(tr("放弃修改", "Discard")).frame_when_inactive(false),
            );
            hovering_tool |= b.contains_pointer();
            witness(Control::Reload, &b);
            reload = b.clicked();
        });
        ui.add_space(6.);
    }
    // Escape closes a candidate list first. It is not a request to discard
    // the template that was already typed before the composition began.
    let escape = !draft.composing
        && !ime_frame
        && (r.has_focus() || r.lost_focus())
        && ui.input(|i| i.focused && i.key_pressed(egui::Key::Escape));
    let pointer_used_tool =
        hovering_tool && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    let mut out = None;
    if reload || escape {
        draft = Draft::new(source, revision);
    } else if keep {
        // Another setting changed, not this template. The user acknowledges the new
        // revision without saving, losing the selection, or discarding an invalid draft.
        draft.revision = revision;
    } else if writable
        && (commit || (r.lost_focus() && !pointer_used_tool))
        && draft.text != source
        && draft.error.is_none()
    {
        out = Some(draft.text.clone());
    }
    if stale && !keep && !reload && !escape {
        if draft.base == source {
            ui.weak(tr(
                "其他设置已更新；可保留当前草稿，或弃改并重读。",
                "Other settings changed. Keep your draft or discard and reload.",
            ));
        } else {
            ui.weak(tr("这句文案已在别处更改；请先复制要保留的草稿，再弃改并重读。", "This template changed elsewhere. Copy any draft you want to keep before discarding and reloading."));
        }
    } else if let Some(error) = &draft.error {
        let message = ui
            .label(
                egui::RichText::new(correction(error, english))
                    .color(ink.rose)
                    .size(13.),
            )
            .on_hover_ui(|ui| {
                ui.label(error.to_string());
            });
        // Bring a new correction into view once, without fighting a deliberate
        // scroll away, an active IME or a pointer pressing another section.
        if r.changed()
            && r.has_focus()
            && !draft.composing
            && !ime_frame
            && message.rect.bottom() + 6. > ui.clip_rect().bottom()
        {
            ui.scroll_to_rect(message.rect.expand(6.), Some(egui::Align::Max));
        }
        ui.add_space(5.);
    }
    super::mark_draft(
        ui,
        super::DraftField::Template(kind),
        draft.composing || draft.text != draft.base,
        scroll.inner_rect,
        r.enabled().then_some(r.id),
    );
    ui.data_mut(|d| d.insert_temp(id, draft));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::{OfflinePreview, preview_rule_toggles::RulePanelEdit};
    use egui::{
        Context, Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
    };
    #[test]
    fn invalid_fields_give_bounded_local_corrections_and_keep_the_diagnostic() {
        for bad in [
            "{",
            "}",
            "{bad}",
            "{很长很长很长很长很长很长很长很长很长很长的名字}",
            "{a\nfield}",
        ] {
            let error = validate_template(bad).unwrap_err();
            assert!(error.to_string().contains("[DV-R"));
            for english in [false, true] {
                let tip = correction(&error, english);
                assert!(!tip.contains("DV-R") && !tip.contains('\n'));
                if !bad.contains('很') {
                    assert_eq!(tip.is_ascii(), english);
                }
                assert!(tip.chars().count() <= 56);
                if bad == "{bad}" {
                    assert!(tip.contains(bad));
                }
            }
        }
    }

    #[test]
    fn coloring_preserves_every_scalar_in_editor_including_unknown_and_incomplete_tokens() {
        let ctx = Context::default();
        let mut frame = ctx.run_ui(RawInput::default(), |ui| {
            for english in [true, false] {
                for source in [
                    "{user_name}送了{gift_num}个{gift_name}",
                    "⚓️雾{message}\n{未完成{price}{}",
                    "{guard_name}{missing}{{user_name}",
                    "纯文字",
                ] {
                    let job = token_text(ui, source, english, true);
                    assert_eq!(job.text, source);
                    assert_eq!(job.wrap.max_rows, usize::MAX);
                    let read = token_text(ui, source, english, false);
                    assert_eq!(read.wrap.max_rows, 2);
                    assert!(!read.text.contains("{user_name}"));
                }
            }
        });
        frame.textures_delta.clear();
    }
    struct Form {
        ctx: Context,
        kind: RuleTemplate,
        field: Option<egui::Id>,
        target: Control,
        point: Pos2,
        bounds: Rect,
        target_enabled: bool,
        draft: Option<Draft>,
    }
    impl Form {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                kind: RuleTemplate::Chat,
                field: None,
                target: Control::Save,
                point: Pos2::ZERO,
                bounds: Rect::NOTHING,
                target_enabled: false,
                draft: None,
            }
        }
        fn frame(
            &mut self,
            source: &str,
            revision: u64,
            enabled: bool,
            events: Vec<Event>,
        ) -> Option<String> {
            let mut answer = None;
            self.target_enabled = false;
            let mut frame = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(680., 520.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_max_width(300.0);
                    let kind = self.kind;
                    let edit = editor(
                        ui,
                        kind,
                        source,
                        super::super::EditorContext {
                            revision,
                            english: true,
                            enabled,
                        },
                        &mut Some(kind),
                        |w, r| {
                            if w == Control::Text {
                                self.field = Some(r.id);
                            }
                            if w == self.target {
                                self.point = r.rect.center();
                                self.bounds = r.rect;
                                self.target_enabled = r.enabled();
                            }
                        },
                    );
                    self.draft = ui.data(|d| {
                        d.get_temp::<Draft>(
                            ui.make_persistent_id(("rule-template-draft", kind.key())),
                        )
                    });
                    if edit.is_some() {
                        assert!(answer.is_none());
                        answer = edit;
                    }
                },
            );
            frame.textures_delta.clear();
            answer
        }
        fn type_text(&mut self, source: &str, rev: u64, text: &str) {
            assert!(self.frame(source, rev, true, vec![]).is_none());
            self.ctx
                .memory_mut(|m| m.request_focus(self.field.unwrap()));
            let events = vec![
                Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Text(text.into()),
            ];
            assert!(self.frame(source, rev, true, events).is_none());
            assert_eq!(self.draft.as_ref().unwrap().text, text);
        }
        fn click(&mut self, source: &str, rev: u64, enabled: bool, target: Control) -> Vec<String> {
            self.target = target;
            assert!(self.frame(source, rev, enabled, vec![]).is_none());
            let pos = self.point;
            [true, false]
                .into_iter()
                .filter_map(|pressed| {
                    self.frame(
                        source,
                        rev,
                        enabled,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    )
                })
                .collect()
        }
    }
    #[tokio::test]
    async fn edit_save_and_reset_chat_template_in_real_isolated_controller() {
        let core = OfflinePreview::open().unwrap();
        let before = core.snapshot_since(None).unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let original = before["rules"]["templates"]["danmaku"].as_str().unwrap();
        let mut form = Form::new();
        let template = "弹幕：{user_name}\n<{message}>";
        form.type_text(original, rev, template);
        let edited = form.click(original, rev, true, Control::Save);
        assert_eq!(edited, [template]);
        let after = core
            .edit_event_rules(RulePanelEdit {
                revision: rev,
                danmaku_template: Some(edited[0].clone()),
                ..Default::default()
            })
            .await
            .unwrap();
        let rev2 = after["config_revision"].as_u64().unwrap();
        assert_eq!(after["rules"]["templates"]["danmaku"], template);
        let restored = form.click(template, rev2, true, Control::Reset);
        assert_eq!(restored, [original]);
        let reset = core
            .edit_event_rules(RulePanelEdit {
                revision: rev2,
                danmaku_template: Some(restored[0].clone()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(reset["rules"], before["rules"]);
    }
    #[tokio::test]
    async fn checking_saved_rules_does_not_interpret_or_save_a_focused_draft() {
        use danmakuvoice::preview_rule_toggles::sample::RuleSampleRequest;
        let core = OfflinePreview::open().unwrap();
        let before = core.snapshot_since(None).unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let req = RuleSampleRequest {
            revision: rev,
            kind: RuleTemplate::Chat,
        };
        let source = before["rules"]["templates"]["danmaku"].as_str().unwrap();
        let old = core.preview_saved_rule_sample(req).await.unwrap();
        let mut form = Form::new();
        let draft = "草稿：{message}";
        form.type_text(source, rev, draft);
        assert_eq!(core.preview_saved_rule_sample(req).await.unwrap(), old);
        assert_eq!(form.draft.as_ref().unwrap().text, draft);
        assert_eq!(core.snapshot_since(None).unwrap(), before);
        let saved = form.click(source, rev, true, Control::Save);
        let after = core
            .edit_event_rules(RulePanelEdit {
                revision: rev,
                danmaku_template: Some(saved[0].clone()),
                ..Default::default()
            })
            .await
            .unwrap();
        let rev2 = after["config_revision"].as_u64().unwrap();
        assert!(core.preview_saved_rule_sample(req).await.is_err());
        assert_eq!(
            core.preview_saved_rule_sample(RuleSampleRequest {
                revision: rev2,
                ..req
            })
            .await
            .unwrap()
            .text,
            "草稿：晚上好"
        );
    }
    #[test]
    fn long_multiline_template_keeps_actions_in_the_viewport() {
        let source = "custom {message}";
        let long = "a\n".repeat(80) + source;
        for action in [Control::Save, Control::Reset, Control::Reload] {
            let mut form = Form::new();
            form.type_text(source, 1, &long);
            form.target = action;
            form.frame(source, 1, true, vec![]);
            assert!(
                form.ctx.content_rect().contains_rect(form.bounds),
                "{action:?} at {:?}",
                form.bounds
            );
            let edits = form.click(source, 1, true, action);
            match action {
                Control::Save => assert_eq!(edits, [long.as_str()]),
                Control::Reset => assert_eq!(edits, [RuleTemplate::Chat.default_text()]),
                Control::Reload => {
                    assert!(edits.is_empty());
                    assert_eq!(form.draft.unwrap().text, source);
                }
                _ => unreachable!(),
            }
        }
    }
    #[test]
    fn cancelling_an_ime_candidate_does_not_discard_the_template_draft() {
        let mut form = Form::new();
        let source = "{message}";
        let typed = "草稿：{message}";
        form.type_text(source, 3, typed);
        let preedit = |text: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: text.to_owned(),
                active_range_chars: None,
            })
        };
        assert!(form.frame(source, 3, true, vec![preedit("候")]).is_none());
        assert!(form.draft.as_ref().unwrap().composing);
        let escape = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(
            form.frame(source, 3, true, vec![preedit(""), escape])
                .is_none()
        );
        assert_eq!(form.draft.as_ref().unwrap().text, typed);
    }

    #[test]
    fn invalid_stale_busy_and_composing_templates_never_commit() {
        let source = "{message}";
        for (input, rev, enabled) in [
            ("{bad}", 3, true),
            ("新{message}", 4, true),
            ("新{message}", 3, false),
        ] {
            let mut form = Form::new();
            form.type_text(source, 3, input);
            assert!(form.click(source, rev, enabled, Control::Save).is_empty());
            assert_eq!(form.draft.as_ref().unwrap().text, input);
            if enabled {
                assert!(form.click(source, rev, true, Control::Reload).is_empty());
                assert_eq!(form.draft.as_ref().unwrap().text, source);
            }
        }
        for newline in ["\n", "\r"] {
            let mut form = Form::new();
            form.type_text(source, 3, "草稿");
            for event in [
                ImeEvent::Preedit {
                    text: "候".into(),
                    active_range_chars: None,
                },
                ImeEvent::Commit(newline.into()),
            ] {
                assert!(
                    form.frame(source, 3, true, vec![Event::Ime(event)])
                        .is_none()
                );
            }
            assert!(form.draft.as_ref().unwrap().composing);
            assert!(form.click(source, 3, true, Control::Save).is_empty());
            assert!(form.click(source, 3, true, Control::Reload).is_empty());
            assert_eq!(form.draft.as_ref().unwrap().text, source);
        }
    }
    #[test]
    fn keeping_a_draft_after_unrelated_changes_is_explicit_and_not_a_write() {
        let mut form = Form::new();
        let source = "{message}";
        let typed = "草稿：{message}";
        form.type_text(source, 1, typed);
        assert!(form.click(source, 2, true, Control::Save).is_empty());
        form.target = Control::KeepDraft;
        assert!(form.frame(source, 2, false, vec![]).is_none());
        assert!(
            !form.target_enabled,
            "cannot rebind while a write is pending"
        );
        assert!(form.click(source, 2, true, Control::KeepDraft).is_empty());
        assert_eq!(form.draft.as_ref().unwrap().revision, 2);
        assert_eq!(form.click(source, 2, true, Control::Save), [typed]);
        let mut form = Form::new();
        form.type_text(source, 1, typed);
        let changed = "别人写的：{message}";
        assert!(form.click(changed, 2, true, Control::Save).is_empty());
        form.target = Control::KeepDraft;
        assert!(form.frame(changed, 2, true, vec![]).is_none());
        assert!(
            !form.target_enabled,
            "a conflicting source cannot be overwritten"
        );
        assert_eq!(form.draft.as_ref().unwrap().revision, 1);
        assert_eq!(form.draft.as_ref().unwrap().text, typed);
        assert!(form.click(changed, 2, true, Control::Reload).is_empty());
        assert_eq!(form.draft.as_ref().unwrap().text, changed);
    }

    #[test]
    fn insert_tokens_use_character_selection_and_restore_the_cursor() {
        let mut form = Form::new();
        let source = "未设置";
        form.type_text(source, 3, "晨🌊");
        let out = form.click(source, 3, true, Control::Token("{message}"));
        assert_eq!(out, ["晨🌊{message}"]);
        let mut draft = Draft::new("甲🌊旧乙", 3);
        draft.selection = Some(1..3);
        assert_eq!(draft.insert_token("{user_name}"), Some(12));
        assert_eq!(draft.text, "甲{user_name}乙");
        assert_eq!(draft.insert_token("{message}"), Some(21));
        assert_eq!(draft.text, "甲{user_name}{message}乙");
        let mut full = Draft::new(&"a".repeat(MAX_DRAFT_CHARS), 3);
        assert_eq!(full.insert_token("{message}"), None);
    }

    async fn persisted_rules(core: &OfflinePreview) -> serde_json::Value {
        let backup = core.export_configuration_preview().await.unwrap();
        let bytes = std::fs::read(backup.path()).unwrap();
        let mut export: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        export["rules"].take()
    }

    async fn verify_legacy_template(kind: RuleTemplate, legacy_default: &str, text: &str) {
        let core = OfflinePreview::open().unwrap();
        let initial = core.snapshot_since(None).unwrap();
        let key = kind.key();
        assert_eq!(initial["rules"]["templates"][key], legacy_default);

        // Seed every other field distinctly so a global reset cannot look correct.
        let mut seed = RulePanelEdit {
            revision: initial["config_revision"].as_u64().unwrap(),
            gift_minimum: Some(12.0),
            ..Default::default()
        };
        for other in RuleTemplate::ALL.into_iter().filter(|&other| other != kind) {
            *seed.template_mut(other) = Some(format!("保留 {}：{{user_name}}", other.key()));
        }
        let before = core.edit_event_rules(seed).await.unwrap();
        let revision = before["config_revision"].as_u64().unwrap();
        let edit = |revision, text| {
            let mut edit = RulePanelEdit {
                revision,
                ..Default::default()
            };
            *edit.template_mut(kind) = Some(text);
            edit
        };

        for newline in ["\r", "\n"] {
            let mut form = Form::new();
            form.kind = kind;
            form.type_text(legacy_default, revision, text);
            let ime = [
                ImeEvent::Preedit {
                    text: "候选".into(),
                    active_range_chars: None,
                },
                ImeEvent::Commit(newline.into()),
            ];
            for event in ime {
                assert!(
                    form.frame(legacy_default, revision, true, vec![Event::Ime(event)])
                        .is_none()
                );
            }
            assert!(form.draft.as_ref().unwrap().composing);
            for action in [Control::Save, Control::Reset, Control::Reload] {
                assert!(
                    form.click(legacy_default, revision, true, action)
                        .is_empty()
                );
            }
            assert_eq!(form.draft.unwrap().text, legacy_default);
        }
        assert_eq!(persisted_rules(&core).await, before["rules"]);

        let mut stale = Form::new();
        stale.kind = kind;
        stale.type_text(legacy_default, revision, "较早的草稿");

        let mut current = Form::new();
        current.kind = kind;
        current.type_text(legacy_default, revision, text);
        let mut saved = current.click(legacy_default, revision, true, Control::Save);
        assert_eq!(saved, [text]);
        let after = core
            .edit_event_rules(edit(revision, saved.pop().unwrap()))
            .await
            .unwrap();
        let mut expected = before["rules"].clone();
        expected["templates"][key] = text.into();
        assert_eq!(after["rules"], expected);
        assert_eq!(persisted_rules(&core).await, expected);

        let newer = after["config_revision"].as_u64().unwrap();
        for action in [Control::Save, Control::Reset] {
            assert!(stale.click(text, newer, true, action).is_empty());
        }
        assert_eq!(stale.draft.as_ref().unwrap().text, "较早的草稿");
        assert!(
            core.edit_event_rules(edit(revision, "旧写入".into()))
                .await
                .is_err()
        );
        assert_eq!(persisted_rules(&core).await, expected);
        assert!(stale.click(text, newer, true, Control::Reload).is_empty());
        assert_eq!(stale.draft.as_ref().unwrap().text, text);

        let mut reset = stale.click(text, newer, true, Control::Reset);
        assert_eq!(reset, [legacy_default]);
        let restored = core
            .edit_event_rules(edit(newer, reset.pop().unwrap()))
            .await
            .unwrap();
        assert_eq!(restored["rules"], before["rules"]);
        assert_eq!(persisted_rules(&core).await, before["rules"]);
    }

    #[tokio::test]
    async fn gift_template_preserves_legacy_contract() {
        verify_legacy_template(
            RuleTemplate::Gift,
            "\"{user_name}\"赠送了{gift_num}个{gift_name}",
            "{user_name}：\n{gift_name} × {gift_num}，{price} 元",
        )
        .await;
    }

    #[tokio::test]
    async fn super_chat_template_preserves_legacy_contract() {
        verify_legacy_template(
            RuleTemplate::SuperChat,
            "\"{user_name}\"发送了一条醒目留言，他说\"{message}\"",
            "{user_name}的醒目留言（{price} 元）：\n{message}",
        )
        .await;
    }

    #[tokio::test]
    async fn guard_template_preserves_legacy_contract() {
        verify_legacy_template(
            RuleTemplate::Guard,
            "感谢\"{user_name}\"赠送的{guard_name}",
            "欢迎{user_name}成为{guard_name}",
        )
        .await;
    }

    #[tokio::test]
    async fn entry_template_preserves_legacy_contract() {
        verify_legacy_template(
            RuleTemplate::Entry,
            "{user_name}进入了直播间",
            "欢迎回来，{{{user_name}}}",
        )
        .await;
    }
}
