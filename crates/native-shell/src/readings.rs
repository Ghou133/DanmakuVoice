//! Native inline editor for the three pronunciation dictionaries. Selection of
//! per-viewer voices belongs to the separate voice-binding transaction.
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
pub struct ReadingsView {
    revision: u64,
    groups: [Vec<Pair>; 3],
}
impl ReadingsView {
    pub fn read(v: &Value) -> Result<Self, String> {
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
        Ok(view)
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
    group: Group,
    original: Option<Pair>,
    value: Pair,
    focus: bool,
    had_focus: bool,
    composing: bool,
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
    pending: Option<ReadingEdit>,
    failed: bool,
}
impl ReadingsPane {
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
    fn open(&mut self, group: Group, original: Option<Pair>, revision: u64) {
        let value = original.clone().unwrap_or(Pair {
            from: String::new(),
            to: String::new(),
        });
        self.draft = Some(Draft {
            group,
            original,
            value,
            focus: true,
            had_focus: false,
            composing: false,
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
        let mut selected = None;
        let mut command = None;
        let mut close = false;
        ui.heading(t("记住的读法", "Saved readings"));
        ui.add(
            egui::TextEdit::singleline(&mut self.query).hint_text(t("搜索读法", "Search readings")),
        );
        let search = self.query.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("reading-rows")
            .show(ui, |ui| {
                for group in GROUPS {
                    let list = &v.groups[index(group)];
                    let label = match group {
                        Group::Viewer => t("观众名字", "Viewer names"),
                        Group::Word => t("正文用词", "Words"),
                        Group::Emote => t("表情读法", "Emoticons"),
                    };
                    ui.horizontal(|ui| {
                        ui.strong(format!("{label} · {}", list.len()));
                        if ui
                            .add_enabled(enabled && self.draft.is_none(), egui::Button::new("+"))
                            .on_hover_text(t("添加读法", "Add reading"))
                            .clicked()
                        {
                            selected = Some((group, None));
                        }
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
                            enabled,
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
                                enabled,
                                self.failed,
                                v.revision,
                            );
                            if c.is_some() {
                                command = c;
                            }
                            close |= x;
                            continue;
                        }
                        if !search.is_empty()
                            && !p.from.to_lowercase().contains(&search)
                            && !p.to.to_lowercase().contains(&search)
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
                        let (c, x) = editor(ui, d, english, enabled, self.failed, v.revision);
                        if c.is_some() {
                            command = c;
                        }
                        close |= x;
                    }
                    ui.separator();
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
    ui.push_id((d.group.key(), "inline"), |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            let (enter_key, escape_key) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            let mut focus = false;
            let mut input_lost = false;
            // Enter belongs to the row, not to an individual edit. If the row
            // can't save yet (or Enter confirms an IME candidate), keep focus.
            if d.original.is_none() || d.group == Group::Word {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut d.value.from)
                        .return_key(None)
                        .hint_text(t("原文", "Original")),
                );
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
            // Commit the whole row, not when tabbing between its two fields.
            if enabled && !ime_event && !d.composing && !failed {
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
            if failed {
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
            group: Group::Viewer,
            original: Some(pair("观众", "旧读法")),
            value: pair("观众", "新读法"),
            focus: true,
            had_focus: false,
            composing: false,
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
    #[test]
    fn response_needs_new_revision_and_the_expected_value() {
        let source = json!({"config_revision":6,"rules":{"user_words":[],"message_words":[{"from":"待改","to":"旧"}],"emote_words":[]}});
        let e = ReadingEdit {
            revision: 6,
            group: Group::Word,
            original: Some(pair("待改", "旧")),
            replacement: Some(pair("改好", "新")),
        };
        assert!(!ReadingsView::read(&source).unwrap().acknowledged(&e));
        let mut changed = source;
        changed["config_revision"] = json!(7);
        assert!(!ReadingsView::read(&changed).unwrap().acknowledged(&e));
        changed["rules"]["message_words"] = json!([{"from":"改好","to":"新"}]);
        assert!(ReadingsView::read(&changed).unwrap().acknowledged(&e));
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
