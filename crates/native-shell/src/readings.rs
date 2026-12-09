//! Native inline editor for the three pronunciation dictionaries. Selection of
//! per-viewer voices uses a separate revision-checked binding transaction.
use danmakuvoice::preview_bindings::{DictionaryTarget, DictionaryVoiceEdit};
use danmakuvoice::preview_readings::{ReadingEdit, ReadingGroup as Group, ReadingPair as Pair};
use eframe::egui::{self, Ui};
use serde_json::Value;

const GROUPS: [Group; 3] = [Group::Viewer, Group::Word, Group::Emote];
fn index(g: Group) -> usize {
    match g {
        Group::Viewer => 0,
        Group::Word => 1,
        Group::Emote => 2,
    }
}

#[derive(Clone, Debug, Default)]
pub struct BoundVoice {
    pub id: String,
    pub preset_id: String,
    pub enabled: bool,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct ReadingVoices {
    pub named: std::collections::HashMap<String, BoundVoice>,
    pub unmatched: Vec<(String, BoundVoice)>,
    pub choices: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct ReadingsView {
    revision: u64,
    groups: [Vec<Pair>; 3],
    viewer_voices: ReadingVoices,
}
impl ReadingsView {
    pub fn count(&self) -> usize {
        self.groups.iter().map(Vec::len).sum::<usize>() + self.viewer_voices.unmatched.len()
    }
    pub fn read(v: &Value, voices: &crate::voices::VoicePanel) -> Result<Self, String> {
        let mut view = Self {
            revision: v["config_revision"].as_u64().ok_or("缺少配置修订号")?,
            ..Self::default()
        };
        for group in GROUPS {
            let rows = v["rules"][group.key()]
                .as_array()
                .ok_or("完整快照缺少读法组")?;
            for row in rows {
                view.groups[index(group)].push(Pair {
                    from: row["from"].as_str().ok_or("读法缺少原文")?.into(),
                    to: row["to"].as_str().ok_or("读法缺少读音")?.into(),
                });
            }
        }
        view.viewer_voices = voices.reading_voices(&view.groups[index(Group::Viewer)]);
        Ok(view)
    }
    pub fn viewer_alias(&self, name: &str) -> &str {
        self.groups[index(Group::Viewer)]
            .iter()
            .find(|r| r.from == name)
            .map_or("", |r| r.to.as_str())
    }
    fn acknowledged(&self, e: &ReadingEdit) -> bool {
        if self.revision == e.revision {
            return false;
        }
        let rows = &self.groups[index(e.group)];
        e.replacement.as_ref().is_none_or(|p| rows.contains(p))
            && e.original.as_ref().is_none_or(|o| {
                e.replacement.as_ref().is_some_and(|new| o.from == new.from)
                    || !rows.iter().any(|p| p.from == o.from)
            })
    }
}
struct Draft {
    generation: u64,
    group: Group,
    original: Option<Pair>,
    value: Pair,
    focus: bool,
    had_focus: bool,
    composing: bool,
    discard_pressed: bool,
    revision: u64,
}
impl Draft {
    fn command(&self) -> Option<ReadingEdit> {
        let from = self.value.from.trim();
        let to = self.value.to.trim();
        if from.is_empty() {
            return None;
        }
        let replacement = (!to.is_empty()).then(|| Pair {
            from: from.into(),
            to: to.into(),
        });
        if self.original == replacement {
            return None;
        }
        Some(ReadingEdit {
            group: self.group,
            original: self.original.clone(),
            replacement,
            revision: self.revision,
        })
    }
}
pub enum Leave {
    Close,
    Stay,
    Save(ReadingEdit),
}
#[derive(Default)]
pub struct ReadingsPane {
    query: String,
    draft: Option<Draft>,
    draft_generation: u64,
    pending: Option<ReadingEdit>,
    pub voice_edit: Option<DictionaryVoiceEdit>,
    failed: bool,
}
impl ReadingsPane {
    fn choose_voice(
        &mut self,
        ui: &mut Ui,
        v: &ReadingsView,
        name: &str,
        bound: Option<&BoundVoice>,
        english: bool,
        enabled: bool,
    ) {
        let preset = bound.filter(|b| b.enabled).map(|b| b.preset_id.as_str());
        if let Some(change) = crate::voices::choose_voice(
            ui,
            preset,
            bound.is_some(),
            v.viewer_voices
                .choices
                .iter()
                .map(|(id, label)| (id.as_str(), label.as_str())),
            english,
            enabled && self.draft.is_none(),
        ) {
            self.voice_edit = Some(DictionaryVoiceEdit {
                revision: v.revision,
                target: bound.map_or_else(
                    || DictionaryTarget::UnboundName(name.into()),
                    |b| DictionaryTarget::Binding(b.id.clone()),
                ),
                preset: change,
            });
        }
    }

    fn settle(&mut self, v: &ReadingsView) {
        if let Some(last) = self.pending.take() {
            if v.acknowledged(&last) {
                self.draft = None;
                self.failed = false;
            } else {
                self.failed = true;
            }
        }
    }
    /// Use for Back, drawer dismissal and process exit. Do not call this when
    /// an unrelated bridge request is in flight. A failed write is not a cue
    /// to silently discard/rebase the draft or issue an automatic retry.
    pub fn leave(&mut self, v: &ReadingsView) -> Leave {
        if let Some(last) = &self.pending {
            if !v.acknowledged(last) {
                return Leave::Stay;
            }
            self.settle(v);
        }
        if self.failed {
            return Leave::Stay;
        }
        let Some(d) = &self.draft else {
            return Leave::Close;
        };
        if d.composing {
            return Leave::Stay;
        }
        let Some(cmd) = d.command() else {
            return Leave::Close;
        }; // incomplete new or unchanged
        if cmd.revision != v.revision {
            self.failed = true;
            return Leave::Stay;
        }
        self.pending = Some(cmd.clone());
        Leave::Save(cmd)
    }
    /// Call ONLY after the submitting worker has finished (success or error).
    /// If the normal visible frame processed the receipt first this is idempotent.
    pub fn confirm_leave(&mut self, v: &ReadingsView) -> bool {
        self.settle(v);
        !self.failed
            && self
                .draft
                .as_ref()
                .is_none_or(|d| !d.composing && d.command().is_none())
    }
    pub(super) fn focus_draft(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.focus = true;
        }
    }

    fn open(&mut self, group: Group, original: Option<Pair>, revision: u64) {
        let value = original.clone().unwrap_or(Pair {
            from: String::new(),
            to: String::new(),
        });
        self.draft_generation = self.draft_generation.wrapping_add(1);
        self.draft = Some(Draft {
            generation: self.draft_generation,
            group,
            original,
            value,
            focus: true,
            had_focus: false,
            composing: false,
            discard_pressed: false,
            revision,
        });
        self.failed = false;
    }
    fn send(&mut self, e: ReadingEdit) -> Option<ReadingEdit> {
        self.failed = false;
        self.pending = Some(e.clone());
        Some(e)
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        v: &ReadingsView,
        english: bool,
        enabled: bool,
    ) -> Option<ReadingEdit> {
        let t = |zh, en| if english { en } else { zh };
        if enabled {
            self.settle(v);
        }
        self.voice_edit = None;
        let editor_enabled = enabled && self.pending.is_none();
        let mut selected = None;
        let mut command = None;
        let mut close = false;
        let search_row = ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 40.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let (icon, _) = ui.allocate_exact_size(egui::vec2(15., 15.), egui::Sense::hover());
                let stroke = egui::Stroke::new(1.25, ui.visuals().weak_text_color());
                let center = icon.center() - egui::vec2(1.5, 1.5);
                ui.painter().circle_stroke(center, 4.5, stroke);
                ui.painter().line_segment(
                    [center + egui::vec2(3., 3.), center + egui::vec2(7., 7.)],
                    stroke,
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(t("找一个名字、词或表情", "Find a name, word or emoticon"))
                        .frame(egui::Frame::NONE)
                        .margin(0)
                        .desired_width(ui.available_width()),
                )
            },
        );
        let line = search_row.response.rect;
        let stroke = if search_row.inner.has_focus() {
            ui.visuals().selection.stroke
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        ui.painter()
            .line_segment([line.left_bottom(), line.right_bottom()], stroke);
        let search = self.query.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("reading-rows")
            .show(ui, |ui| {
                if v.groups.iter().all(Vec::is_empty)
                    && v.viewer_voices.unmatched.is_empty()
                    && !self
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.original.is_some())
                {
                    ui.add_space(55.);
                    let serif = egui::FontFamily::Name(crate::fonts::DISPLAY.into());
                    ui.label(
                        egui::RichText::new(t("还没有记住的读法", "No saved readings yet"))
                            .size(23.)
                            .family(serif.clone()),
                    );
                    ui.label(
                        egui::RichText::new(t(
                            "教它几个名字、词和表情，下次就会这样读。",
                            "Teach it names, words and emoticons for next time.",
                        ))
                        .size(12.)
                        .weak(),
                    );
                    ui.add_space(35.);
                    ui.scope(|ui| {
                        ui.set_opacity(0.28);
                        let column = ((ui.available_width() - 25. - 2. * 12.) / 2.).max(1.);
                        egui::Grid::new("reading-examples")
                            .min_col_width(0.)
                            .spacing([12., 18.])
                            .show(ui, |ui| {
                                for (source, reading) in [
                                    ("Kinoko7", t("蘑菇七", "Mushroom Seven")),
                                    ("yyds", t("永远的神", "The greatest")),
                                    ("☺ doge", t("狗头", "Doge")),
                                ] {
                                    ui.add_sized(
                                        [column, 0.],
                                        egui::Label::new(source).halign(egui::Align::Min),
                                    );
                                    ui.add_sized(
                                        [25., 0.],
                                        egui::Label::new("→").halign(egui::Align::Min),
                                    );
                                    ui.label(egui::RichText::new(reading).family(serif.clone()));
                                    ui.end_row();
                                }
                            });
                    });
                    ui.add_space(60.);
                }
                for group in GROUPS {
                    let list = &v.groups[index(group)];
                    let (label, add) = match group {
                        Group::Viewer => (t("观众", "Viewer"), t("添加观众", "Add viewer")),
                        Group::Word => (t("词", "Word"), t("添加词", "Add word")),
                        Group::Emote => (t("表情", "Emoticon"), t("添加表情", "Add emote")),
                    };
                    ui.add_space(18.);
                    ui.horizontal(|ui| {
                        let count = list.len()
                            + if group == Group::Viewer {
                                v.viewer_voices.unmatched.len()
                            } else {
                                0
                            };
                        ui.label(egui::RichText::new(label).size(11.).weak());
                        ui.label(egui::RichText::new(count.to_string()).size(14.).italics());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let response = ui
                                .add_enabled(
                                    enabled && self.draft.is_none(),
                                    egui::Button::new("+")
                                        .frame(false)
                                        .min_size(egui::vec2(24., 24.)),
                                )
                                .on_hover_text(add);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    response.enabled(),
                                    add,
                                )
                            });
                            if response.clicked() {
                                selected = Some((group, None));
                            }
                        });
                    });
                    // New row lives at the top. Existing edits stay in place even
                    // when their draft no longer matches the filter.
                    let new = self
                        .draft
                        .as_ref()
                        .is_some_and(|d| d.group == group && d.original.is_none());
                    if new {
                        (command, close) = editor(
                            ui,
                            self.draft.as_mut().unwrap(),
                            english,
                            editor_enabled,
                            self.failed,
                            v.revision,
                        );
                    }
                    for p in list {
                        let editing = self.draft.as_ref().is_some_and(|d| {
                            d.group == group
                                && d.original.as_ref().is_some_and(|o| o.from == p.from)
                        });
                        if editing {
                            let (c, x) = editor(
                                ui,
                                self.draft.as_mut().unwrap(),
                                english,
                                editor_enabled,
                                self.failed,
                                v.revision,
                            );
                            if c.is_some() {
                                command = c;
                            }
                            close |= x;
                            continue;
                        }
                        let voice = if group == Group::Viewer {
                            v.viewer_voices
                                .named
                                .get(&p.from)
                                .map(|b| b.label.as_str())
                                .unwrap_or_default()
                        } else {
                            ""
                        };
                        if !search.is_empty()
                            && !format!("{} {} {}", p.from, p.to, voice)
                                .to_lowercase()
                                .contains(&search)
                        {
                            continue;
                        }
                        ui.push_id((group.key(), &p.from), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        enabled && self.draft.is_none(),
                                        egui::Button::new(&p.from),
                                    )
                                    .clicked()
                                {
                                    selected = Some((group, Some(p.clone())));
                                }
                                ui.label(&p.to);
                                if group == Group::Viewer {
                                    self.choose_voice(
                                        ui,
                                        v,
                                        &p.from,
                                        v.viewer_voices.named.get(&p.from),
                                        english,
                                        enabled,
                                    );
                                }
                                if ui
                                    .add_enabled(
                                        enabled && self.draft.is_none(),
                                        egui::Button::new("×"),
                                    )
                                    .on_hover_text(t("删除这条读法", "Remove this reading"))
                                    .clicked()
                                {
                                    selected = Some((group, Some(p.clone())));
                                    command = Some(ReadingEdit {
                                        group,
                                        original: Some(p.clone()),
                                        replacement: None,
                                        revision: v.revision,
                                    });
                                }
                            });
                        });
                    }
                    if group == Group::Viewer {
                        for (name, voice) in &v.viewer_voices.unmatched {
                            if search.is_empty()
                                || format!("{name} {}", voice.label)
                                    .to_lowercase()
                                    .contains(&search)
                            {
                                ui.push_id(("bound-reading", &voice.id), |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(name);
                                        self.choose_voice(
                                            ui,
                                            v,
                                            name,
                                            Some(voice),
                                            english,
                                            enabled,
                                        );
                                    });
                                });
                            }
                        }
                    }
                    // If another change removed the row while editing, retain the
                    // draft and explicitly surface the conflict (no silent overwrite).
                    if let Some(d) = self.draft.as_mut()
                        && d.group == group
                        && d.original
                            .as_ref()
                            .is_some_and(|o| !list.iter().any(|x| x.from == o.from))
                    {
                        ui.weak(t(
                            "原行已变动，草稿仍在。",
                            "The original row changed. Your draft is retained.",
                        ));
                        let (c, x) =
                            editor(ui, d, english, editor_enabled, self.failed, v.revision);
                        if c.is_some() {
                            command = c;
                        }
                        close |= x;
                    }
                }
            });
        if close {
            self.draft = None;
            self.failed = false;
        }
        if let Some((g, p)) = selected {
            self.open(g, p, v.revision);
        }
        if command.as_ref().is_some_and(|e| e.replacement.is_none())
            && let Some(d) = &mut self.draft
        {
            d.value.to.clear();
        }
        command.and_then(|e| self.send(e))
    }
}
fn editor(
    ui: &mut Ui,
    d: &mut Draft,
    english: bool,
    enabled: bool,
    failed: bool,
    current_revision: u64,
) -> (Option<ReadingEdit>, bool) {
    let t = |zh, en| if english { en } else { zh };
    let mut command = None;
    let mut close = false;
    ui.push_id((d.group.key(), "inline", d.generation), |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            let composing_before_input = d.composing;
            let (enter_key, escape_key) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            let mut focus = false;
            let mut input_lost = false;
            let mut from_id = None;
            // Enter belongs to the row, not to an individual edit. If the row
            // can't save yet (or Enter confirms an IME candidate), keep focus.
            if d.original.is_none() || d.group == Group::Word {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut d.value.from)
                        .return_key(None)
                        .hint_text(t("原文", "Original")),
                );
                from_id = Some(input.id);
                if d.focus {
                    input.request_focus();
                    d.focus = false;
                }
                focus |= input.has_focus();
                input_lost |= input.lost_focus();
            } else {
                ui.label(&d.value.from);
            }
            let to = ui.add(
                egui::TextEdit::singleline(&mut d.value.to)
                    .return_key(None)
                    .hint_text(t("读作", "Read as")),
            );
            if d.focus {
                to.request_focus();
                d.focus = false;
            }
            focus |= to.has_focus();
            input_lost |= to.lost_focus();
            let mut ime_event = false;
            if focus || d.had_focus || input_lost {
                ui.input(|i| {
                    for event in &i.events {
                        if let egui::Event::Ime(e) = event {
                            ime_event = true;
                            match e {
                                // egui TextEdit ignores these single newline
                                // events without removing provisional text.
                                egui::ImeEvent::Preedit { text, .. }
                                | egui::ImeEvent::Commit(text)
                                    if matches!(text.as_str(), "\n" | "\r") => {}
                                egui::ImeEvent::Preedit { text, .. } => {
                                    d.composing = !text.is_empty()
                                }
                                egui::ImeEvent::Commit(_) => d.composing = false,
                                _ => {}
                            }
                        }
                    }
                });
            }
            // A platform can end its composition without forwarding a clear
            // or commit. Preedit is already in the text buffer: never infer
            // a save from blur or guess which part of the draft was committed.
            // Keep a pressed Discard alive until release even if the IME sends
            // its final event in response to the button taking focus.
            let discard_in_progress = d.discard_pressed;
            let show_composition_discard =
                composing_before_input || d.composing || discard_in_progress;
            if show_composition_discard {
                let discard = ui.button(t("放弃未保存草稿", "Discard unsaved draft"));
                d.discard_pressed = enabled && discard.is_pointer_button_down_on();
                if enabled && discard.clicked() {
                    ui.memory_mut(|memory| {
                        for id in [from_id, Some(to.id)].into_iter().flatten() {
                            if memory.owns_ime_events(id) {
                                memory.interrupt_ime();
                                memory.surrender_focus(id);
                            }
                        }
                    });
                    ui.ctx().request_repaint();
                    close = true;
                    return;
                }
            }
            // Commit the whole row, not when tabbing between its two fields.
            if enabled
                && !ime_event
                && !d.composing
                && !failed
                && !discard_in_progress
                && !d.discard_pressed
            {
                let escape = (d.had_focus || focus || input_lost) && escape_key;
                let enter = (focus || input_lost) && enter_key;
                if escape {
                    close = true;
                } else if enter || (d.had_focus && !focus && input_lost) {
                    command = d.command();
                    if command.is_none()
                        && (d.original.is_some()
                            || (d.value.from.trim().is_empty() && d.value.to.trim().is_empty()))
                    {
                        close = true;
                    }
                }
            }
            d.had_focus = focus;
            if failed && !show_composition_discard {
                ui.weak(t(
                    "未保存。请核对再重试；原行已变动时，请放下草稿后重新打开。",
                    "Not saved. Review and retry. If the original row changed, discard the draft and reopen it.",
                ));
                ui.horizontal(|ui| {
                    if ui.button(t("重试", "Retry")).clicked() {
                        d.revision = current_revision;
                        command = d.command();
                    }
                    if ui.button(t("丢弃草稿", "Discard draft")).clicked() {
                        close = true;
                    }
                });
            }
        });
    });
    (command, close)
}

#[cfg(test)]
fn dictionary_test_context() -> egui::Context {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    fonts.families.insert(
        egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
        fonts.families[&egui::FontFamily::Proportional].clone(),
    );
    ctx.set_fonts(fonts);
    ctx
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, ImeEvent, Key, Modifiers, RawInput};
    use serde_json::json;
    fn pair(s: &str, t: &str) -> Pair {
        Pair {
            from: s.into(),
            to: t.into(),
        }
    }
    fn new_draft() -> Draft {
        Draft {
            generation: 0,
            group: Group::Viewer,
            original: Some(pair("观众", "旧读法")),
            value: pair("观众", "新读法"),
            focus: true,
            had_focus: false,
            composing: false,
            discard_pressed: false,
            revision: 7,
        }
    }
    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }
    }
    fn frame(ctx: &Context, d: &mut Draft, events: Vec<Event>) -> (Option<ReadingEdit>, bool) {
        let mut out = None;
        let mut close = false;
        let mut batch = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let (e, b) = editor(ui, d, false, true, false, 7);
                if e.is_some() {
                    out = e;
                }
                close |= b;
            },
        );
        batch.textures_delta.clear();
        (out, close)
    }
    #[test]
    fn ime_confirm_enter_does_not_save_and_escape_cancels_changes() {
        let ctx = Context::default();
        let mut d = new_draft();
        frame(&ctx, &mut d, vec![]);
        frame(
            &ctx,
            &mut d,
            vec![Event::Ime(ImeEvent::Preedit {
                text: "x".into(),
                active_range_chars: None,
            })],
        );
        assert!(d.composing);
        let (save, close) = frame(
            &ctx,
            &mut d,
            vec![Event::Ime(ImeEvent::Commit("星".into())), key(Key::Enter)],
        );
        assert!(save.is_none() && !close);
        assert!(!d.composing);
        // In a new editor, escape never degrades to a blur commit.
        let ctx = Context::default();
        let mut d = new_draft();
        frame(&ctx, &mut d, vec![]);
        let (save, close) = frame(&ctx, &mut d, vec![key(Key::Escape)]);
        assert!(save.is_none() && close);
    }
    #[test]
    fn ignored_ime_newline_does_not_authorize_saving_preedit() {
        for newline in ["\n", "\r"] {
            let ctx = Context::default();
            let mut d = new_draft();
            frame(&ctx, &mut d, vec![]);
            frame(
                &ctx,
                &mut d,
                vec![Event::Ime(ImeEvent::Preedit {
                    text: "候选".into(),
                    active_range_chars: None,
                })],
            );
            assert!(d.composing && d.value.to.contains("候选"));
            let (save, close) = frame(
                &ctx,
                &mut d,
                vec![Event::Ime(ImeEvent::Commit(newline.into()))],
            );
            assert!(save.is_none() && !close);
            assert!(
                d.value.to.contains("候选"),
                "TextEdit ignored the newline commit"
            );
            let (save, close) = frame(&ctx, &mut d, vec![key(Key::Enter)]);
            assert!(
                save.is_none() && !close,
                "an unconfirmed preedit must not be saved"
            );
            assert!(d.composing);

            let (save, close) = frame(
                &ctx,
                &mut d,
                vec![Event::Ime(ImeEvent::Commit(String::new()))],
            );
            assert!(save.is_none() && !close);
            assert!(!d.composing && !d.value.to.contains("候选"));
            let (save, close) = frame(
                &ctx,
                &mut d,
                vec![Event::Ime(ImeEvent::Preedit {
                    text: newline.into(),
                    active_range_chars: None,
                })],
            );
            assert!(save.is_none() && !close && !d.composing);
        }
    }

    #[test]
    fn explicit_enter_saves_trimmed_row_and_rejects_partial_insert() {
        let ctx = Context::default();
        let mut d = new_draft();
        frame(&ctx, &mut d, vec![]);
        let (save, close) = frame(&ctx, &mut d, vec![key(Key::Enter)]);
        assert!(!close);
        assert_eq!(save.unwrap().replacement, Some(pair("观众", "新读法")));
        d.original = None;
        d.value = pair("尚未填完", " ");
        assert!(d.command().is_none());
    }
    #[test]
    fn incomplete_new_row_keeps_keyboard_focus_to_finish_or_cancel() {
        for cancel in [false, true] {
            let ctx = Context::default();
            let mut pane = ReadingsPane::default();
            pane.open(Group::Word, None, 7);
            let d = pane.draft.as_mut().unwrap();
            frame(&ctx, d, vec![]);
            frame(&ctx, d, vec![Event::Text("弹幕".into())]);
            assert_eq!(d.value, pair("弹幕", ""));
            let (edit, close) = frame(&ctx, d, vec![key(Key::Enter)]);
            assert!(edit.is_none() && !close);
            assert!(ctx.memory(|m| m.focused().is_some()));
            let mut release = key(Key::Enter);
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            frame(&ctx, d, vec![release]);

            if cancel {
                let (edit, close) = frame(&ctx, d, vec![key(Key::Escape)]);
                assert!(edit.is_none() && close);
            } else {
                let (edit, close) = frame(&ctx, d, vec![key(Key::Tab)]);
                assert!(edit.is_none() && !close);
                frame(&ctx, d, vec![Event::Text("读音".into())]);
                let (edit, close) = frame(&ctx, d, vec![key(Key::Enter)]);
                assert!(!close);
                assert_eq!(edit.unwrap().replacement, Some(pair("弹幕", "读音")));
            }
        }
    }

    fn pane_frame(
        ctx: &Context,
        pane: &mut ReadingsPane,
        view: &ReadingsView,
        enabled: bool,
        events: Vec<Event>,
    ) -> (Option<ReadingEdit>, Option<egui::Pos2>) {
        fn discard_at(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == "Discard unsaved draft" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(discard_at),
                _ => None,
            }
        }
        let mut command = None;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420., 360.),
                )),
                events,
                ..Default::default()
            },
            |ui| command = pane.show(ui, view, true, enabled),
        );
        out.textures_delta.clear();
        let button = out.shapes.iter().find_map(|entry| discard_at(&entry.shape));
        (command, button)
    }

    fn pointer(at: egui::Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn explicit_discard_recovers_unfinished_preedit_without_saving_it() {
        for ime_confirms_on_click in [false, true] {
            let ctx = Context::default();
            let original = pair("观众", "旧读法");
            let mut view = ReadingsView {
                revision: 7,
                ..Default::default()
            };
            view.groups[0].push(original.clone());
            let mut pane = ReadingsPane::default();
            pane.open(Group::Viewer, Some(original.clone()), view.revision);
            let (_, absent) = pane_frame(&ctx, &mut pane, &view, true, vec![]);
            assert!(absent.is_none());
            let old_focus = ctx.memory(|m| m.focused()).unwrap();
            let (intent, discard) = pane_frame(
                &ctx,
                &mut pane,
                &view,
                true,
                vec![Event::Ime(ImeEvent::Preedit {
                    text: "候选".into(),
                    active_range_chars: None,
                })],
            );
            assert!(intent.is_none());
            let draft = pane.draft.as_ref().unwrap();
            assert!(draft.composing && draft.value.to.contains("候选"));
            let discard = discard.expect("explicit way out with preedit in the buffer");
            let (intent, _) = pane_frame(&ctx, &mut pane, &view, true, vec![key(Key::Enter)]);
            assert!(intent.is_none() && pane.pending.is_none());
            assert!(matches!(pane.leave(&view), Leave::Stay));

            let mut press = pointer(discard, true);
            if ime_confirms_on_click {
                press.push(Event::Ime(ImeEvent::Commit("迟到确认".into())));
            }
            let (intent, _) = pane_frame(&ctx, &mut pane, &view, true, press);
            assert!(intent.is_none() && pane.pending.is_none());
            let draft = pane
                .draft
                .as_ref()
                .expect("pointer press is not a discard yet");
            assert!(draft.discard_pressed);
            assert_eq!(draft.composing, !ime_confirms_on_click);
            let (intent, _) = pane_frame(&ctx, &mut pane, &view, true, pointer(discard, false));
            assert!(intent.is_none() && pane.pending.is_none() && pane.draft.is_none());
            assert_ne!(ctx.memory(|m| m.focused()), Some(old_focus));
            assert!(matches!(pane.leave(&view), Leave::Close));

            pane.open(Group::Viewer, Some(original.clone()), view.revision);
            let (_, absent) = pane_frame(&ctx, &mut pane, &view, true, vec![]);
            assert!(absent.is_none());
            let next_focus = ctx
                .memory(|m| m.focused())
                .expect("fresh text editor owns focus");
            assert_ne!(old_focus, next_focus);
            assert_eq!(pane.draft.as_ref().unwrap().value, original);
            let (intent, _) = pane_frame(
                &ctx,
                &mut pane,
                &view,
                true,
                vec![Event::Ime(ImeEvent::Commit("完成".into()))],
            );
            assert!(intent.is_none());
            let (intent, _) = pane_frame(&ctx, &mut pane, &view, true, vec![key(Key::Enter)]);
            let intent = intent.expect("ordinary deliberate Enter still saves after recovery");
            assert_eq!(intent.original, Some(original));
            let value = intent.replacement.unwrap().to;
            assert!(
                value.contains("完成") && !value.contains("候选") && !value.contains("迟到确认")
            );
        }
    }

    #[test]
    fn discard_widget_cannot_remove_a_draft_while_write_controls_are_disabled() {
        let ctx = dictionary_test_context();
        let view = ReadingsView::default();
        let mut draft = new_draft();
        draft.composing = true;
        let receipt = draft.command().unwrap();
        let mut pane = ReadingsPane {
            draft: Some(draft),
            pending: Some(receipt.clone()),
            ..Default::default()
        };
        let (_, label) = pane_frame(&ctx, &mut pane, &view, false, vec![]);
        let at = label.expect("disabled control is visible but inert");
        for pressed in [true, false] {
            let (intent, _) = pane_frame(&ctx, &mut pane, &view, false, pointer(at, pressed));
            assert!(intent.is_none());
        }
        assert!(pane.draft.as_ref().unwrap().composing);
        let pending = pane
            .pending
            .as_ref()
            .expect("write still waiting for acknowledgement");
        assert_eq!(pending.revision, receipt.revision);
        assert_eq!(pending.original, receipt.original);
        assert_eq!(pending.replacement, receipt.replacement);
    }

    #[test]
    fn search_matches_the_viewer_voice_label_and_text_across_columns() {
        let profile = danmakuvoice::OfflinePreview::open().unwrap();
        let mut source = profile.snapshot_since(None).unwrap();
        source["rules"]["user_words"] = json!([{"from":"Alice","to":"爱丽丝"}]);
        source["rules"]["message_words"] = json!([{"from":"Rust","to":"语言"}]);
        source["rules"]["emote_words"] = json!([{"from":"[doge]","to":"狗头"}]);
        source["presets"] = json!([
            {"id":"a","provider":"gpt_sovits","name":"GPT-SoVITS · Rain","voice_id":"star","connection_id":"c"},
            {"id":"b","provider":"dots","name":"Snow","voice_id":"moon","connection_id":"d"}]);
        source["bindings"] = json!([
            {"id":"uid","binding":{"platform":"bilibili","user_id":44,"user_name":"Alice","preset_id":"b","enabled":true}},
            {"id":"name","binding":{"platform":"bilibili","user_name":"Alice","preset_id":"a","enabled":true}},
            {"id":"solo","binding":{"platform":"bilibili","user_name":"Bob","preset_id":"a","enabled":true}},
            {"id":"legacy","binding":{"platform":"bilibili","user_id":88,"legacy_user_name":"Spring","preset_id":"a","enabled":true}},
            {"id":"unknown","binding":{"platform":"bilibili","user_id":57,"preset_id":"b","enabled":true}}]);
        let voices = crate::voices::VoicePanel::read(&source).unwrap();
        let view = ReadingsView::read(&source, &voices).unwrap();
        let ctx = Context::default();
        let mut pane = ReadingsPane::default();
        for (query, visible, hidden) in [
            ("rAiN", "Alice", "Rust"),
            ("alice 爱丽丝", "Alice", "Rust"),
            ("rust 语", "Rust", "Alice"),
            ("DOGE] 狗", "[doge]", "Alice"),
            ("Snow", "Alice · UID 44", "Alice"),
            ("Bob", "Bob", "Alice"),
            ("Spring", "Spring · UID 88", "Alice"),
            ("UID 57", "UID 57", "Alice"),
        ] {
            pane.query = query.into();
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                assert!(pane.show(ui, &view, true, true).is_none());
            });
            out.textures_delta.clear();
            let contains = |label: &str| {
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label))
            };
            if !visible.is_empty() {
                assert!(contains(visible), "query {query:?} should show {visible:?}");
            }
            assert!(!contains(hidden), "query {query:?} should hide {hidden:?}");
            if query == "rAiN" {
                assert!(contains("Rain"));
            }
        }
    }

    #[test]
    fn response_needs_new_revision_and_the_expected_value() {
        let source = json!({"config_revision":6,"rules":{"user_words":[],"message_words":[{"from":"待改","to":"旧"}],"emote_words":[]}});
        let e = ReadingEdit {
            revision: 6,
            group: Group::Word,
            original: Some(pair("待改", "旧")),
            replacement: Some(pair("改好", "新")),
        };
        assert!(
            !ReadingsView::read(&source, &Default::default())
                .unwrap()
                .acknowledged(&e)
        );
        let mut changed = source;
        changed["config_revision"] = json!(7);
        assert!(
            !ReadingsView::read(&changed, &Default::default())
                .unwrap()
                .acknowledged(&e)
        );
        changed["rules"]["message_words"] = json!([{"from":"改好","to":"新"}]);
        assert!(
            ReadingsView::read(&changed, &Default::default())
                .unwrap()
                .acknowledged(&e)
        );
    }
    #[test]
    fn leaving_flushes_completed_input_once_and_waits_for_readback() {
        let mut v = ReadingsView {
            revision: 7,
            ..Default::default()
        };
        v.groups[0].push(pair("观众", "旧读法"));
        let mut p = ReadingsPane {
            draft: Some(new_draft()),
            ..Default::default()
        };
        assert!(matches!(p.leave(&v), Leave::Save(_)));
        assert!(matches!(p.leave(&v), Leave::Stay));
        v.revision += 1;
        v.groups[0][0] = pair("观众", "新读法");
        assert!(p.confirm_leave(&v));
        assert!(p.draft.is_none());
        assert!(matches!(p.leave(&v), Leave::Close));
    }
    #[test]
    fn failed_exit_write_preserves_draft_without_auto_retry_or_discard() {
        let v = ReadingsView {
            revision: 7,
            ..Default::default()
        };
        let mut p = ReadingsPane {
            draft: Some(new_draft()),
            ..Default::default()
        };
        assert!(matches!(p.leave(&v), Leave::Save(_)));
        assert!(!p.confirm_leave(&v));
        assert!(p.failed);
        assert!(p.pending.is_none());
        assert!(p.draft.is_some());
        assert!(matches!(p.leave(&v), Leave::Stay));
        assert!(p.pending.is_none());
        p.failed = false;
        p.draft = None;
        assert!(matches!(p.leave(&v), Leave::Close));
    }
    #[test]
    fn navigating_away_drops_only_unfinished_new_rows_not_active_ime() {
        let v = ReadingsView {
            revision: 7,
            ..Default::default()
        };
        let mut p = ReadingsPane::default();
        p.open(Group::Word, None, 7);
        p.draft.as_mut().unwrap().value.from = "半成品".into();
        assert!(matches!(p.leave(&v), Leave::Close));
        p.draft.as_mut().unwrap().composing = true;
        assert!(matches!(p.leave(&v), Leave::Stay));
    }
}

#[cfg(test)]
mod exit_tests;
