//! Native inline editor for the three pronunciation dictionaries. Selection of
//! per-viewer voices commits with the pronunciation at the same revision.
use danmakuvoice::preview_bindings::DictionaryTarget;
use danmakuvoice::preview_readings::{ReadingEdit, ReadingGroup as Group, ReadingPair as Pair};
use eframe::egui::{self, Ui};
use serde_json::Value;
mod illustration;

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
    pub viewer_id: Option<u64>,
    pub id: String,
    pub preset_id: String,
    pub source: String,
    pub named: bool,
    pub enabled: bool,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct ReadingVoices {
    pub named: std::collections::HashMap<String, BoundVoice>,
    pub unmatched: Vec<(String, BoundVoice)>,
    pub choices: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct Confirmed {
    label: String,
    reading: Pair,
    voice: Option<BoundVoice>,
}

#[derive(Clone, Debug, Default)]
pub struct ReadingsView {
    revision: u64,
    groups: [Vec<Pair>; 3],
    viewer_voices: ReadingVoices,
    confirmed: std::collections::BTreeMap<u64, Confirmed>,
    emote_urls: std::collections::HashMap<String, String>,
}
impl ReadingsView {
    pub fn count(&self) -> usize {
        self.groups.iter().map(Vec::len).sum::<usize>()
            + self.viewer_voices.unmatched.len()
            + self.confirmed.len()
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
        for item in v["live"]["events"].as_array().into_iter().flatten() {
            let event = item.get("event").unwrap_or(item);
            for emote in event["emotes"].as_array().into_iter().flatten() {
                if let (Some(text), Some(url)) = (emote["text"].as_str(), emote["url"].as_str()) {
                    view.emote_urls
                        .entry(text.into())
                        .or_insert_with(|| url.into());
                }
            }
        }
        view.viewer_voices = voices.reading_voices(&view.groups[index(Group::Viewer)]);
        if let Some(saved) = v["rules"].get("viewer_readings") {
            for (id, row) in saved.as_object().ok_or("观众记录无效")? {
                let uid = id
                    .parse::<u64>()
                    .ok()
                    .filter(|u| *u > 0)
                    .ok_or("观众 UID 无效")?;
                let from = row["from"].as_str().ok_or("读法缺少原文")?;
                view.confirmed.insert(
                    uid,
                    Confirmed {
                        label: format!("{from} · UID {uid}"),
                        reading: Pair {
                            from: from.into(),
                            to: row["to"].as_str().ok_or("读法缺少读音")?.into(),
                        },
                        voice: None,
                    },
                );
            }
            // Merge a voice and its reading by account, never by the displayed
            // nickname. Keep unmatched voices available even without an alias.
            view.viewer_voices.unmatched.retain(|(_, voice)| {
                if let Some(row) = voice.viewer_id.and_then(|uid| view.confirmed.get_mut(&uid))
                    && row.voice.is_none()
                {
                    row.voice = Some(voice.clone());
                    false
                } else {
                    true
                }
            });
        }
        Ok(view)
    }
    pub fn viewer_alias(&self, uid: Option<u64>, name: &str) -> &str {
        if let Some(id) = uid.filter(|id| *id != 0) {
            return self
                .confirmed
                .get(&id)
                .map_or("", |row| row.reading.to.as_str());
        }
        self.groups[index(Group::Viewer)]
            .iter()
            .find(|r| r.from == name)
            .map_or("", |r| r.to.as_str())
    }
    fn acknowledged(&self, e: &ReadingEdit) -> bool {
        if self.revision == e.revision {
            return false;
        }
        if let Some((target, desired)) = &e.voice {
            let voices = &self.viewer_voices;
            let found = if let Some(uid) = e.viewer_id {
                self.confirmed
                    .get(&uid)
                    .and_then(|row| row.voice.as_ref())
                    .or_else(|| {
                        voices
                            .unmatched
                            .iter()
                            .map(|(_, b)| b)
                            .find(|b| b.viewer_id == Some(uid))
                    })
            } else {
                match target {
                    DictionaryTarget::Binding(id) => voices
                        .named
                        .values()
                        .chain(voices.unmatched.iter().map(|(_, b)| b))
                        .find(|b| &b.id == id),
                    DictionaryTarget::UnboundName(name) => voices.named.get(name).or_else(|| {
                        voices
                            .unmatched
                            .iter()
                            .find(|(_, b)| b.named && &b.source == name)
                            .map(|(_, b)| b)
                    }),
                }
            };
            let matches = match desired {
                Some(id) => found.is_some_and(|b| b.enabled && &b.preset_id == id),
                None => found.is_none(),
            };
            if !matches {
                return false;
            }
        }
        if let Some(uid) = e.viewer_id {
            return self.confirmed.get(&uid).map(|row| &row.reading) == e.replacement.as_ref();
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
    viewer_id: Option<u64>,
    inherited: Option<String>,
    binding: Option<BoundVoice>,
    choice: Option<Option<String>>,
    generation: u64,
    group: Group,
    original: Option<Pair>,
    value: Pair,
    focus: bool,
    had_focus: bool,
    show_reading_start: bool,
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
        let original = self.original.clone().filter(|p| !p.to.is_empty());
        let voice = self.choice.clone().map(|preset| {
            let target = self.binding.as_ref().map_or_else(
                || DictionaryTarget::UnboundName(from.into()),
                |b| DictionaryTarget::Binding(b.id.clone()),
            );
            (target, preset)
        });
        if original == replacement && voice.is_none() {
            return None;
        }
        Some(ReadingEdit {
            viewer_id: self.viewer_id,
            voice,
            group: self.group,
            original,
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
    query_ime: bool,
    saved_until: f64,
    draft: Option<Draft>,
    draft_generation: u64,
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
            viewer_id: None,
            inherited: None,
            choice: None,
            binding: None,
            generation: self.draft_generation,
            group,
            original,
            value,
            focus: true,
            had_focus: false,
            show_reading_start: true,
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
    #[cfg(test)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        v: &ReadingsView,
        english: bool,
        enabled: bool,
    ) -> Option<ReadingEdit> {
        self.show_with_artwork(ui, v, english, enabled, |_, _| None)
    }

    pub(super) fn show_with_artwork(
        &mut self,
        ui: &mut Ui,
        v: &ReadingsView,
        english: bool,
        enabled: bool,
        mut artwork: impl FnMut(&str, Option<&str>) -> Option<egui::TextureId>,
    ) -> Option<ReadingEdit> {
        let mut image_for = |group, name: &str| {
            if group == Group::Emote && !name.is_empty() {
                artwork(name, v.emote_urls.get(name).map(String::as_str))
            } else {
                None
            }
        };
        let t = |zh, en| if english { en } else { zh };
        if enabled {
            if self.pending.as_ref().is_some_and(|e| v.acknowledged(e)) {
                self.saved_until = ui.input(|i| i.time) + 1.8;
            }
            self.settle(v);
        }

        let editor_enabled = enabled && self.pending.is_none();
        let mut selected = None;
        let mut command = None;
        let mut close = false;
        let saved = self.saved_until > ui.input(|i| i.time) && self.draft.is_none();
        let hint = t(
            "搜名字、UID、声音、词或表情",
            "Name, UID, voice, word or emote",
        );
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
                let clear = !self.query.is_empty();
                let extra = if clear {
                    32.
                } else if saved {
                    54.
                } else {
                    0.
                };
                let field = ui.add(crate::pacing::text(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .margin(0)
                        .desired_width((ui.available_width() - extra).max(1.)),
                ));
                ui.ctx()
                    .accesskit_node_builder(field.id, |node| node.set_label(hint));
                crate::rule_toggles::ime_state(ui, &field, &mut self.query_ime);
                if clear {
                    let button = ui.add(
                        egui::Button::new("×")
                            .min_size(egui::vec2(22., 28.))
                            .frame(false),
                    );
                    ui.ctx().accesskit_node_builder(button.id, |node| {
                        node.set_label(t("清空搜索", "Clear search"))
                    });
                    if button.clicked() && !self.query_ime {
                        self.query.clear();
                        field.request_focus();
                    }
                } else if saved {
                    ui.colored_label(crate::settings_ui::Ink::new(ui).live, t("已保存", "Saved"));
                    crate::pacing::deadline(
                        ui.ctx(),
                        std::time::Duration::from_secs_f64(
                            (self.saved_until - ui.input(|i| i.time)).max(0.),
                        ),
                    );
                }
                field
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
                let compact = ui.ctx().content_rect().height() <= 600.;
                let empty = v.count() == 0 && self.draft.is_none() && search.is_empty();
                let intro = ui.ctx().animate_bool_with_time(
                    ui.id().with("book"),
                    empty,
                    ui.style().animation_time * 1.5,
                );
                if intro > 0. {
                    let full = if compact { 146. } else { 220. };
                    let (area, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), full * intro),
                        egui::Sense::hover(),
                    );
                    let mut book =
                        ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                            area.min - egui::vec2(0., (1. - intro) * full * 0.4),
                            egui::vec2(area.width(), full),
                        )));
                    book.set_clip_rect(ui.clip_rect().intersect(area));
                    book.multiply_opacity(intro * intro);
                    illustration::empty(&mut book, english, compact);
                }
                let mut matches = 0;
                for group in GROUPS {
                    let list = &v.groups[index(group)];
                    let (label, add) = match group {
                        Group::Viewer => (t("观众", "Viewer"), t("添加观众", "Add viewer")),
                        Group::Word => (t("词", "Word"), t("添加词", "Add word")),
                        Group::Emote => (t("表情", "Emoticon"), t("添加表情", "Add emote")),
                    };
                    let count = list.len()
                        + if group == Group::Viewer {
                            v.viewer_voices.unmatched.len() + v.confirmed.len()
                        } else {
                            0
                        };
                    let example = match group {
                        Group::Viewer => t(
                            "同名共用，点弹幕可指定单个观众",
                            "Shared by name. Click a message for one viewer.",
                        ),
                        Group::Word => {
                            t("例如  yyds  →  永远的神", "Example   brb  →  be right back")
                        }
                        Group::Emote => t("例如  [doge]  →  狗头", "Example   [doge]  →  Doge"),
                    };
                    let add_enabled = enabled && self.draft.is_none();
                    let click = ui
                        .scope(|ui| {
                            illustration::group(
                                ui,
                                label,
                                add,
                                empty.then_some(example),
                                count,
                                add_enabled,
                                compact,
                            )
                        })
                        .inner;
                    if click && add_enabled {
                        selected = Some((group, None, None, None));
                    }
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
                            ReadingEditorState {
                                english,
                                enabled: editor_enabled,
                                failed: self.failed,
                                current_revision: v.revision,
                            },
                            &v.viewer_voices.choices,
                            None,
                        );
                    }
                    let saved = list.iter().map(|p| {
                        (
                            p.clone(),
                            p.from.as_str(),
                            None,
                            if group == Group::Viewer {
                                v.viewer_voices.named.get(&p.from)
                            } else {
                                None
                            },
                        )
                    });
                    let confirmed =
                        v.confirmed
                            .iter()
                            .filter(|_| group == Group::Viewer)
                            .map(|(uid, row)| {
                                (
                                    row.reading.clone(),
                                    row.label.as_str(),
                                    Some(*uid),
                                    row.voice.as_ref(),
                                )
                            });
                    let bound_only = v
                        .viewer_voices
                        .unmatched
                        .iter()
                        .filter(|_| group == Group::Viewer)
                        .map(|(label, b)| {
                            (
                                Pair {
                                    from: b.source.clone(),
                                    to: String::new(),
                                },
                                label.as_str(),
                                b.viewer_id,
                                Some(b),
                            )
                        });
                    let mut edited_in_place = false;
                    for (p, label, uid, bound) in confirmed.chain(saved).chain(bound_only) {
                        let editing = self.draft.as_ref().is_some_and(|d| {
                            d.group == group
                                && d.viewer_id == uid
                                && d.original.as_ref() == Some(&p)
                                && d.binding.as_ref().map(|b| &b.id) == bound.map(|b| &b.id)
                        });
                        if editing {
                            edited_in_place = true;
                            let (c, x) = editor(
                                ui,
                                self.draft.as_mut().unwrap(),
                                ReadingEditorState {
                                    english,
                                    enabled: editor_enabled,
                                    failed: self.failed,
                                    current_revision: v.revision,
                                },
                                &v.viewer_voices.choices,
                                image_for(group, label),
                            );
                            if c.is_some() {
                                command = c;
                            }
                            close |= x;
                            continue;
                        }
                        let voice = bound.map_or("", |b| b.label.as_str());
                        if !format!("{label} {} {voice}", p.to)
                            .to_lowercase()
                            .contains(&search)
                        {
                            continue;
                        }
                        matches += 1;
                        ui.push_id((group.key(), uid, label, bound.map(|b| &b.id)), |ui| {
                            let row = Row::new(ui, &p.to, voice);
                            let edit_label = format!("{}: {label}", t("编辑读法", "Edit reading"));
                            let mut controls = row.cell(ui, row.rect, "controls");
                            if !editor_enabled || self.draft.is_some() {
                                controls.disable();
                            }
                            let edit = {
                                let ui = &mut controls;
                                let response = ui.interact(
                                    row.body(),
                                    ui.id().with("edit"),
                                    egui::Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        response.enabled(),
                                        &edit_label,
                                    )
                                });
                                response
                            };
                            if ui.is_rect_visible(row.mark) {
                                row.mark(ui, group, label, image_for(group, label));
                            }
                            if let Some(uid) = uid
                                && ui
                                    .painter()
                                    .layout_no_wrap(
                                        label.into(),
                                        egui::FontId::proportional(12.5),
                                        ui.visuals().text_color(),
                                    )
                                    .size()
                                    .x
                                    > row.from.width()
                            {
                                let id = uid.to_string();
                                let short = if id.len() > 10 {
                                    format!("UID …{}", &id[id.len() - 8..])
                                } else {
                                    format!("UID {id}")
                                };
                                row.text(
                                    ui,
                                    row.from.translate(egui::vec2(0., -8.5)),
                                    &p.from,
                                    12.5,
                                );
                                row.text(ui, row.from.translate(egui::vec2(0., 8.5)), &short, 10.5);
                            } else {
                                row.text(ui, row.from, label, 12.5);
                            }
                            if uid.is_some() || label.chars().count() > 8 {
                                edit.clone().on_hover_text(label);
                            }
                            row.arrow(ui);
                            if edit.clicked() {
                                selected = Some((group, Some(p.clone()), uid, bound.cloned()));
                            }
                            crate::settings_ui::Ink::new(ui).focus(ui, row.body(), &edit);
                            let remove_label = match (bound.is_some(), p.to.is_empty()) {
                                (true, false) => {
                                    t("删除读法和声音绑定", "Remove reading and voice")
                                }
                                (true, true) => t("移除声音绑定", "Remove voice assignment"),
                                _ => t("删除这条读法", "Remove this reading"),
                            };
                            let remove = {
                                let ui = &mut controls;
                                let r = ui.interact(
                                    row.tail,
                                    ui.id().with("delete"),
                                    egui::Sense::click(),
                                );
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        r.enabled(),
                                        remove_label,
                                    )
                                });
                                if r.has_focus()
                                    || edit.has_focus()
                                    || ui.rect_contains_pointer(row.rect)
                                {
                                    row.text(ui, row.tail.shrink(6.), "×", 15.);
                                }
                                r.on_hover_text(remove_label)
                            };
                            if remove.clicked() {
                                selected = Some((group, Some(p.clone()), uid, bound.cloned()));
                                command = Some(ReadingEdit {
                                    viewer_id: uid,
                                    group,
                                    revision: v.revision,
                                    original: (!p.to.is_empty()).then_some(p),
                                    replacement: None,
                                    voice: bound
                                        .map(|b| (DictionaryTarget::Binding(b.id.clone()), None)),
                                });
                            }
                        });
                    }
                    // If another change removed the row while editing, retain the
                    // draft and explicitly surface the conflict (no silent overwrite).
                    if let Some(d) = self.draft.as_mut()
                        && d.group == group
                        && d.original.is_some()
                        && !edited_in_place
                    {
                        ui.weak(t(
                            "原行已变动，草稿仍在。",
                            "The original row changed. Your draft is retained.",
                        ));
                        let image = image_for(group, &d.value.from);
                        let (c, x) = editor(
                            ui,
                            d,
                            ReadingEditorState {
                                english,
                                enabled: editor_enabled,
                                failed: self.failed,
                                current_revision: v.revision,
                            },
                            &v.viewer_voices.choices,
                            image,
                        );
                        if c.is_some() {
                            command = c;
                        }
                        close |= x;
                    }
                }
                if matches == 0 && !search.is_empty() && self.draft.is_none() {
                    ui.add_space(24.);
                    ui.vertical_centered(|ui| {
                        ui.weak(t("没有找到匹配的记录", "No matching entries"));
                        if ui.button(t("显示全部", "Show all")).clicked() {
                            self.query.clear();
                        }
                    });
                }
            });
        if close {
            self.draft = None;
            self.failed = false;
        }
        if let Some((g, p, uid, binding)) = selected {
            self.open(g, p, v.revision);
            if let Some(draft) = &mut self.draft {
                draft.viewer_id = uid;
                if uid.is_some() {
                    draft.inherited = v
                        .viewer_voices
                        .named
                        .get(&draft.value.from)
                        .or_else(|| {
                            v.viewer_voices
                                .unmatched
                                .iter()
                                .map(|(_, b)| b)
                                .find(|b| b.named && b.source == draft.value.from)
                        })
                        .filter(|b| b.enabled && !b.label.is_empty())
                        .map(|b| b.label.clone());
                }
                draft.binding = binding;
            }
        }
        if command.as_ref().is_some_and(|e| e.replacement.is_none())
            && let Some(d) = &mut self.draft
        {
            d.value.to.clear();
            d.choice = command
                .as_ref()
                .and_then(|e| e.voice.as_ref().map(|(_, preset)| preset.clone()));
        }
        command.and_then(|e| self.send(e))
    }
}
/// The shown row and inline editor share the four CSS tracks and the delete tail.
struct Row {
    rect: egui::Rect,
    mark: egui::Rect,
    from: egui::Rect,
    arrow: egui::Rect,
    to: egui::Rect,
    tail: egui::Rect,
}

fn accent(ui: &Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(200, 182, 240)
    } else {
        egui::Color32::from_rgb(106, 88, 176)
    }
}

impl Row {
    fn new(ui: &mut Ui, reading: &str, voice: &str) -> Self {
        let width = ui.available_width();
        let flexible = (width - 16. - 14. - 24. - 28.).max(0.);
        let from = (flexible / 2.2).max(60.).min((flexible - 65.).max(0.));
        let track = (flexible - from).max(1.);
        let color = ui.visuals().text_color();
        let reading = (!reading.is_empty()).then(|| {
            ui.painter().layout(
                reading.into(),
                egui::FontId::new(14., egui::FontFamily::Name(crate::fonts::DISPLAY.into())),
                color,
                track,
            )
        });
        let reading_size = reading.as_ref().map_or(egui::Vec2::ZERO, |g| g.size());
        let badge_width = if voice.is_empty() {
            0.
        } else {
            17. + ui
                .painter()
                .layout_no_wrap(voice.into(), egui::FontId::proportional(11.), color)
                .size()
                .x
        };
        let wrap_badge =
            reading.is_some() && badge_width > 0. && reading_size.x + 4. + badge_width > track;
        let content_height = reading_size.y + if wrap_badge { 18. } else { 0. };
        let height = (21. + content_height).max(44.);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let span = |x: f32, w: f32| {
            egui::Rect::from_min_size(
                rect.min + egui::vec2(x, 0.),
                egui::vec2(w.max(0.), rect.height()),
            )
        };
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        let row = Self {
            rect,
            mark: span(0., 16.),
            from: span(24., from),
            arrow: span(32. + from, 14.),
            to: span(54. + from, flexible - from),
            tail: span(width - 28., 28.),
        };
        let top = row.to.center().y - content_height / 2.;
        if let Some(galley) = reading {
            ui.painter()
                .galley(egui::pos2(row.to.left(), top), galley, color);
        }
        if badge_width > 0. {
            let mut cell = row.to;
            if wrap_badge {
                cell = cell.translate(egui::vec2(0., top + reading_size.y + 10. - cell.center().y));
            } else if reading_size.x > 0. {
                cell.min.x += reading_size.x + 4.;
            }
            row.voice(ui, cell, voice);
        }
        row
    }
    fn body(&self) -> egui::Rect {
        egui::Rect::from_min_max(self.rect.min, self.to.max)
    }
    fn mark(&self, ui: &Ui, group: Group, name: &str, image: Option<egui::TextureId>) {
        if name.is_empty() {
            return;
        }
        match group {
            Group::Viewer => {
                ui.painter().circle_filled(
                    self.mark.center(),
                    4.,
                    match name
                        .chars()
                        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32))
                        % 7
                    {
                        1 | 3 => egui::Color32::from_rgb(168, 191, 243),
                        2 | 5 if ui.visuals().dark_mode => egui::Color32::from_rgb(235, 203, 147),
                        2 | 5 => egui::Color32::from_rgb(138, 95, 28),
                        _ if ui.visuals().dark_mode => egui::Color32::from_rgb(242, 167, 195),
                        _ => egui::Color32::from_rgb(184, 74, 122),
                    },
                );
            }
            Group::Emote if let Some(id) = image => {
                if let Some(meta) = ui.ctx().tex_manager().read().meta(id) {
                    let [w, h] = meta.size;
                    let size = egui::vec2(w as f32, h as f32) * (16. / w.max(h).max(1) as f32);
                    ui.painter().image(
                        id,
                        egui::Rect::from_center_size(self.mark.center(), size),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                }
            }
            Group::Emote => {
                self.text(ui, self.mark, "☺", 14.);
            }
            Group::Word => {}
        }
    }
    fn text(&self, ui: &Ui, rect: egui::Rect, text: &str, size: f32) {
        let opacity = if ui.visuals().dark_mode { 0.66 } else { 0.72 };
        self.paint_text(ui, rect, text, size, opacity);
    }
    fn arrow(&self, ui: &Ui) {
        let opacity = if ui.visuals().dark_mode { 0.42 } else { 0.52 };
        self.paint_text(ui, self.arrow, "→", 12., opacity);
    }
    fn paint_text(&self, ui: &Ui, rect: egui::Rect, text: &str, size: f32, opacity: f32) {
        let font = egui::FontId::proportional(size);
        let color = ui.visuals().text_color().gamma_multiply(opacity);
        let job = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping::truncate_at_width(rect.width()),
            ..egui::text::LayoutJob::simple_singleline(text.into(), font, color)
        };
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .galley(
                rect.left_center() - egui::vec2(0., galley.size().y / 2.),
                galley,
                color,
            );
    }
    fn voice(&self, ui: &Ui, mut rect: egui::Rect, name: &str) {
        let color = accent(ui);
        // The legacy 40 x 20 wave is contained in a 14 x 12 icon.
        let at = |x: f32, y: f32| rect.left_center() + egui::vec2(x, y - 10.) * 0.35;
        ui.painter()
            .line_segment([at(1., 10.), at(6., 10.)], (0.49, color));
        ui.painter().add(egui::Shape::line(
            [
                (8., 10.),
                (11., 4.),
                (15., 16.),
                (19., 2.),
                (23., 18.),
                (27., 6.),
                (31., 14.),
                (34., 10.),
                (39., 10.),
            ]
            .map(|(x, y)| at(x, y))
            .to_vec(),
            (0.49, color),
        ));
        rect.min.x += 17.;
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(11.),
                color,
            );
    }
    fn cell(&self, ui: &mut Ui, rect: egui::Rect, id: &str) -> Ui {
        ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        )
    }
    fn field(
        &self,
        ui: &mut Ui,
        rect: egui::Rect,
        value: &mut String,
        hint: &str,
        size: f32,
        show_start: bool,
    ) -> egui::Response {
        let mut cell = self.cell(ui, rect, if size == 14. { "to" } else { "from" });
        cell.visuals_mut().text_cursor.stroke = egui::Stroke::new(1., accent(ui));
        let font = if size == 14. {
            egui::FontId::new(size, egui::FontFamily::Name(crate::fonts::DISPLAY.into()))
        } else {
            egui::FontId::proportional(size)
        };
        // On entry the web field shows the beginning while its insertion point is
        // at the end. Keep every glyph for selection and hit-testing, but do not
        // give the editor a horizontal scroll extent until the first interaction.
        let mut initial_layout = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
            let mut galley = ui.painter().layout_no_wrap(
                text.as_str().into(),
                font.clone(),
                ui.visuals().text_color(),
            );
            if galley.rect.width() > width {
                std::sync::Arc::make_mut(&mut galley).rect.set_width(width);
            }
            galley
        };
        let mut field = egui::TextEdit::singleline(value)
            // When the empty illustration finishes folding the preceding
            // auto-id count changes. Preserve the focused editor and IME.
            .id(cell.make_persistent_id("reading-value"))
            .return_key(None)
            .desired_width(rect.width())
            .font(font.clone())
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                bottom: 3,
                ..Default::default()
            }))
            .hint_text(hint);
        if show_start {
            field = field.layouter(&mut initial_layout);
        }
        let input = cell.add(crate::pacing::text(field));
        ui.ctx()
            .accesskit_node_builder(input.id, |node| node.set_label(hint));
        let stroke = if input.has_focus() {
            egui::Stroke::new(1., accent(ui))
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        ui.painter().line_segment(
            [input.rect.left_bottom(), input.rect.right_bottom()],
            stroke,
        );
        input
    }
}

#[derive(Clone, Copy)]
struct ReadingEditorState {
    english: bool,
    enabled: bool,
    failed: bool,
    current_revision: u64,
}

fn editor(
    ui: &mut Ui,
    d: &mut Draft,
    state: ReadingEditorState,
    choices: &[(String, String)],
    image: Option<egui::TextureId>,
) -> (Option<ReadingEdit>, bool) {
    ui.push_id((d.group.key(), "inline", d.generation), |ui| {
        ui.add_enabled_ui(state.enabled, |ui| {
            editor_contents(ui, d, state, choices, image)
        })
        .inner
    })
    .inner
}

fn editor_contents(
    ui: &mut Ui,
    d: &mut Draft,
    state: ReadingEditorState,
    choices: &[(String, String)],
    image: Option<egui::TextureId>,
) -> (Option<ReadingEdit>, bool) {
    let ReadingEditorState {
        english,
        enabled,
        failed,
        current_revision,
    } = state;
    let t = |zh, en| if english { en } else { zh };
    let mut command = None;
    let mut close = false;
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
    if d.group == Group::Viewer {
        let scope = if let Some(uid) = d.viewer_id {
            format!("{} · UID {uid}", t("仅这位观众", "Only this viewer"))
        } else {
            t(
                "按名字匹配，同名观众都会生效",
                "Applies to viewers with the same name",
            )
            .to_owned()
        };
        ui.label(
            egui::RichText::new(scope)
                .size(12.)
                .color(crate::settings_ui::Ink::new(ui).secondary),
        );
    }
    let row = Row::new(ui, "", "");
    let from = if d.original.is_none() {
        ""
    } else {
        &d.value.from
    };
    row.mark(ui, d.group, from, image);
    row.arrow(ui);
    if d.original.is_none() || d.group == Group::Word {
        let hint = match d.group {
            Group::Viewer => t("观众名字", "Viewer name"),
            Group::Emote => t("[表情名]", "[Emote name]"),
            Group::Word => t("原文", "Original"),
        };
        let input = row.field(ui, row.from, &mut d.value.from, hint, 12., false);
        from_id = Some(input.id);
        if d.focus && d.original.is_none() {
            input.request_focus();
            d.focus = false;
        }
        focus |= input.has_focus();
        input_lost |= input.lost_focus();
    } else {
        row.text(ui, row.from, &d.value.from, 12.);
    }
    let field = row.to;
    let preset = d.choice.as_ref().map(Option::as_deref).unwrap_or_else(|| {
        d.binding
            .as_ref()
            .filter(|b| b.enabled)
            .map(|b| b.preset_id.as_str())
    });
    let inherited;
    let follow = if let Some(name) = &d.inherited {
        inherited = format!("{} · {name}", t("跟随同名设置", "Name rule"));
        inherited.as_str()
    } else {
        t("跟随默认", "Use default")
    };
    let label = if choices.is_empty() {
        t("可在「声音」中添加", "Add a voice in Voices")
    } else {
        choices
            .iter()
            .find(|(id, _)| Some(id.as_str()) == preset)
            .map_or(follow, |(_, name)| name.as_str())
    };
    if d.had_focus
        && ui.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::PointerButton { pressed: true, .. }
                        | egui::Event::Ime(_)
                        | egui::Event::AccessKitActionRequest(_)
                )
            })
        })
    {
        d.show_reading_start = false;
    }
    let to = row.field(
        ui,
        field,
        &mut d.value.to,
        t("读法", "Reading"),
        14.,
        d.group == Group::Viewer && d.original.is_some() && d.show_reading_start,
    );
    let mut voice_changed = false;
    if d.group == Group::Viewer {
        let (slot, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.), egui::Sense::hover());
        ui.painter().text(
            slot.left_center() + egui::vec2(24., 0.),
            egui::Align2::LEFT_CENTER,
            t("声音", "Voice"),
            egui::FontId::proportional(13.),
            crate::settings_ui::Ink::new(ui).secondary,
        );
        let mut picker = slot;
        picker.min.x += 86.;
        picker.max.x -= 12.;
        let mut child = row.cell(ui, picker, "voice");
        if choices.is_empty() {
            child.disable();
        }
        child.spacing_mut().button_padding = egui::Vec2::ZERO;
        child.spacing_mut().icon_width = 9.;
        child.spacing_mut().icon_spacing = 4.;
        {
            let visuals = &mut child.visuals_mut().widgets.inactive;
            visuals.weak_bg_fill = egui::Color32::TRANSPARENT;
            visuals.bg_stroke = egui::Stroke::NONE;
        }
        let combo = crate::settings_ui::combo(&child, egui::ComboBox::from_id_salt("preset"))
            .width(picker.width())
            .truncate()
            .selected_text(
                egui::RichText::new(if choices.is_empty() { "" } else { label })
                    .size(13.)
                    .color(accent(ui)),
            )
            .show_ui(&mut child, |ui| {
                let options = std::iter::once((None, follow)).chain(
                    choices
                        .iter()
                        .map(|(id, name)| (Some(id.as_str()), name.as_str())),
                );
                for (id, name) in options {
                    if ui.selectable_label(id == preset, name).clicked()
                        && (id != preset || (id.is_none() && d.binding.is_some()))
                    {
                        return Some(id.map(str::to_owned));
                    }
                }
                None
            });
        // Keep the empty picker and chevron disabled. Its explanation uses
        // the parent ink so it remains readable in both drawer themes.
        if choices.is_empty() {
            crate::settings_ui::line(
                ui.painter(),
                picker.left_center(),
                picker.width() - 16.,
                label,
                egui::FontId::proportional(13.),
                crate::settings_ui::Ink::new(ui).secondary,
            );
        }
        ui.ctx().accesskit_node_builder(combo.response.id, |node| {
            node.set_label(t("TA 的声音", "Their voice"));
            if choices.is_empty() {
                node.set_value(label);
            }
        });
        focus |= combo.response.has_focus()
            || combo.inner.is_some()
            || combo.response.is_pointer_button_down_on();
        input_lost |= combo.response.lost_focus();
        if let Some(choice) = combo.inner.flatten() {
            d.choice = if choice.is_none() && d.binding.is_none() {
                None
            } else {
                Some(choice)
            };
            voice_changed = true;
        }
    }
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
                        egui::ImeEvent::Preedit { text, .. } | egui::ImeEvent::Commit(text)
                            if matches!(text.as_str(), "\n" | "\r") => {}
                        egui::ImeEvent::Preedit { text, .. } => d.composing = !text.is_empty(),
                        egui::ImeEvent::Commit(_) => d.composing = false,
                        _ => {}
                    }
                }
            }
        });
    }
    if d.composing && focus {
        for id in [from_id, Some(to.id)].into_iter().flatten() {
            crate::rule_toggles::lock_ime_escape(ui, id);
        }
    }
    // A platform can end its composition without forwarding a clear
    // or commit. Preedit is already in the text buffer: never infer
    // a save from blur or guess which part of the draft was committed.
    // Keep a pressed Discard alive until release even if the IME sends
    // its final event in response to the button taking focus.
    let discard_in_progress = d.discard_pressed;
    let show_composition_discard = composing_before_input || d.composing || discard_in_progress;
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
            return (None, true);
        }
    }
    let (mut cancel, mut done) = (false, false);
    if !failed && !show_composition_discard {
        ui.horizontal(|ui| {
            let ready = d.command().is_some();
            let ink = crate::settings_ui::Ink::new(ui);
            ui.label(
                egui::RichText::new(t("离开时自动保存", "Saves on leaving"))
                    .size(12.)
                    .color(ink.quiet),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let save = ui.add_enabled(
                    ready,
                    ink.primary(t("完成", "Done"))
                        .min_size(egui::vec2(66., 30.)),
                );
                let quit =
                    ui.add(egui::Button::new(t("取消", "Cancel")).min_size(egui::vec2(58., 30.)));
                for r in [&save, &quit] {
                    focus |= r.is_pointer_button_down_on() || r.has_focus();
                    input_lost |= r.lost_focus();
                }
                done = save.clicked();
                cancel = quit.clicked();
            });
        });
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
        if escape || cancel {
            close = true;
        } else if voice_changed || enter || done || (d.had_focus && !focus && input_lost) {
            command = d.command();
            if command.is_none()
                && (d.original.is_some()
                    || (d.value.from.trim().is_empty()
                        && d.value.to.trim().is_empty()
                        && d.choice.is_none()))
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
    (command, close)
}

#[cfg(test)]
pub(crate) fn dictionary_test_context() -> egui::Context {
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
            viewer_id: None,
            inherited: None,
            choice: None,
            binding: None,
            generation: 0,
            group: Group::Viewer,
            original: Some(pair("观众", "旧读法")),
            value: pair("观众", "新读法"),
            focus: true,
            had_focus: false,
            show_reading_start: true,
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
                let (e, b) = editor(
                    ui,
                    d,
                    ReadingEditorState {
                        english: false,
                        enabled: true,
                        failed: false,
                        current_revision: 7,
                    },
                    &[],
                    None,
                );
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
    fn empty_voice_picker_keeps_its_guidance_at_normal_caption_contrast() {
        for (english, hint) in [
            (false, "可在「声音」中添加"),
            (true, "Add a voice in Voices"),
        ] {
            for night in [false, true] {
                let ctx = dictionary_test_context();
                let mut draft = new_draft();
                let mut expected = egui::Color32::TRANSPARENT;
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(290., 360.),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        crate::drawer::style(ui, night);
                        crate::settings_ui::apply(ui);
                        expected = crate::settings_ui::Ink::new(ui).secondary;
                        let (action, close) = editor(
                            ui,
                            &mut draft,
                            ReadingEditorState {
                                english,
                                enabled: true,
                                failed: false,
                                current_revision: 7,
                            },
                            &[],
                            None,
                        );
                        assert!(action.is_none() && !close);
                    },
                );
                out.textures_delta.clear();
                let mut labels = out.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == hint => Some(t),
                    _ => None,
                });
                let text = labels.next().expect("missing voice guidance");
                assert!(!text.galley.elided);
                assert_eq!(text.galley.job.sections[0].format.color, expected);
                assert!(labels.next().is_none());
                assert!(draft.choice.is_none());
            }
        }
    }

    #[test]
    fn ime_confirm_enter_does_not_save_and_escape_cancels_changes() {
        let ctx = dictionary_test_context();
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
        let ctx = dictionary_test_context();
        let mut d = new_draft();
        frame(&ctx, &mut d, vec![]);
        let (save, close) = frame(&ctx, &mut d, vec![key(Key::Escape)]);
        assert!(save.is_none() && close);
    }
    #[test]
    fn ignored_ime_newline_does_not_authorize_saving_preedit() {
        for newline in ["\n", "\r"] {
            let ctx = dictionary_test_context();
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
        let ctx = dictionary_test_context();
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
    fn tab_and_shift_tab_can_fix_both_halves_of_a_complete_draft_before_saving() {
        for group in [Group::Viewer, Group::Word] {
            let ctx = dictionary_test_context();
            let mut pane = ReadingsPane::default();
            pane.open(group, None, 7);
            let d = pane.draft.as_mut().unwrap();
            let step = |d: &mut Draft, events| {
                let (command, close) = frame(&ctx, d, events);
                assert!(
                    command.is_none() && !close,
                    "moving within a row must not commit or close it"
                );
            };
            let tab = |d: &mut Draft, modifiers| {
                for pressed in [true, false] {
                    step(
                        d,
                        vec![Event::Key {
                            key: Key::Tab,
                            physical_key: Some(Key::Tab),
                            pressed,
                            repeat: false,
                            modifiers,
                        }],
                    );
                }
                step(d, vec![]);
            };
            step(d, vec![]);
            let original_id = ctx.memory(|m| m.focused().expect("original field"));
            step(d, vec![Event::Text("单".into())]);
            tab(d, Modifiers::NONE);
            let reading_id = ctx.memory(|m| m.focused().expect("reading field"));
            assert_ne!(reading_id, original_id);
            step(d, vec![Event::Text("善".into())]);
            assert_eq!(d.value, pair("单", "善"));
            tab(d, Modifiers::SHIFT);
            assert_eq!(ctx.memory(|m| m.focused()), Some(original_id));
            step(d, vec![Event::Text("先生".into())]);
            assert_eq!(d.value, pair("单先生", "善"));
            tab(d, Modifiers::NONE);
            assert_eq!(ctx.memory(|m| m.focused()), Some(reading_id));
            step(d, vec![Event::Text("先生".into())]);
            let (command, close) = frame(&ctx, d, vec![key(Key::Enter)]);
            assert!(!close);
            assert_eq!(command.unwrap().replacement, Some(pair("单先生", "善先生")));
        }
    }

    #[test]
    fn incomplete_new_row_keeps_keyboard_focus_to_finish_or_cancel() {
        for cancel in [false, true] {
            let ctx = dictionary_test_context();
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
            let ctx = dictionary_test_context();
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
    fn the_first_field_keeps_its_focus_after_the_book_folds() {
        let ctx = dictionary_test_context();
        ctx.enable_accesskit();
        let mut pane = ReadingsPane::default();
        let view = ReadingsView::default();
        let mut draw = |time, events| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(330., 410.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(pane.show(ui, &view, false, true).is_none());
                },
            );
            out.textures_delta.clear();
            out
        };
        let out = draw(0., vec![]);
        let bounds = out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find_map(|(_, n)| {
                (n.label() == Some("添加观众") && n.role() == egui::accesskit::Role::Button)
                    .then(|| n.bounds())
                    .flatten()
            })
            .unwrap();
        let p = egui::pos2(
            (bounds.x0 + bounds.x1) as f32 * 0.5,
            (bounds.y0 + bounds.y1) as f32 * 0.5,
        );
        assert!(p.y < 410. && bounds.x1 - bounds.x0 > 300.);
        let _ = draw(0.40, pointer(p, true));
        let _ = draw(0.42, pointer(p, false));
        let _ = draw(0.44, vec![]);
        let field = ctx.memory(|m| m.focused()).expect("new viewer field");
        let _ = draw(0.48, vec![Event::Text("星".into())]);
        let _ = draw(0.92, vec![Event::Text("河".into())]);
        let _ = draw(1., vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(field));
        assert_eq!(pane.draft.as_ref().unwrap().value.from, "星河");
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
        source["rules"]["viewer_readings"] = json!({
            "44": {"from":"Alice","to":"小雨"},
            "45": {"from":"Alice","to":"小雪"}
        });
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
        assert_eq!(view.count(), 8, "UID voice and alias must share one row");
        assert_eq!(view.viewer_alias(None, "Alice"), "爱丽丝");
        assert_eq!(view.viewer_alias(Some(44), "Alice"), "小雨");
        assert_eq!(view.viewer_alias(Some(45), "Alice"), "小雪");
        assert_eq!(view.viewer_alias(Some(46), "Alice"), "");
        let mut saved = ReadingEdit {
            viewer_id: Some(44),
            group: Group::Viewer,
            revision: view.revision.wrapping_sub(1),
            original: None,
            replacement: Some(pair("Alice", "小雨")),
            voice: Some((
                DictionaryTarget::UnboundName("Alice".into()),
                Some("b".into()),
            )),
        };
        assert!(view.acknowledged(&saved));
        saved.viewer_id = Some(45);
        assert!(!view.acknowledged(&saved));
        let ctx = dictionary_test_context();
        let mut pane = ReadingsPane::default();
        for (query, visible, hidden) in [
            ("rAiN", "Alice", "Rust"),
            ("alice 爱丽丝", "Alice", "Rust"),
            ("rust 语", "Rust", "Alice"),
            ("DOGE] 狗", "[doge]", "Alice"),
            ("Snow", "Alice · UID 44", "Alice"),
            ("小雨", "Alice · UID 44", "Alice · UID 45"),
            ("45", "Alice · UID 45", "Alice · UID 44"),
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
    fn received_artwork_fits_the_marker_in_both_shown_and_editable_rows() {
        let url = "https://i0.hdslb.com/bfs/emote/test.png";
        let snapshot = json!({
            "config_revision": 5,
            "rules": {"user_words": [], "message_words": [], "emote_words": [{"from":"[x]", "to":"smile"}]},
            "live": {"events": [{"event":{"emotes":[{"text":"[x]", "url":url}]}}]}
        });
        let view = ReadingsView::read(&snapshot, &Default::default()).unwrap();
        let ctx = dictionary_test_context();
        let texture = ctx.load_texture(
            "synthetic wide emote",
            egui::ColorImage::filled([24, 12], egui::Color32::WHITE),
            Default::default(),
        );
        let id = texture.id();
        let mut assets = crate::emote_assets::Assets::default();
        assets.inject(url, texture);
        let mut pane = ReadingsPane::default();
        for editing in [false, true] {
            if editing {
                pane.open(Group::Emote, Some(pair("[x]", "smile")), view.revision);
            }
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let context = ui.ctx().clone();
                pane.show_with_artwork(ui, &view, true, true, |name, source| {
                    assert_eq!(name, "[x]");
                    assets.texture(&context, source.unwrap())
                });
            });
            out.textures_delta.clear();
            let mut meshes = out.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(m) if m.texture_id == id => Some(m),
                _ => None,
            });
            assert_eq!(
                meshes.next().expect("inline texture").calc_bounds().size(),
                egui::vec2(16., 8.)
            );
            assert!(meshes.next().is_none());
        }
    }

    #[test]
    fn response_needs_new_revision_and_the_expected_value() {
        let source = json!({"config_revision":6,"rules":{"user_words":[],"message_words":[{"from":"待改","to":"旧"}],"emote_words":[]}});
        let e = ReadingEdit {
            viewer_id: None,
            voice: None,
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
