//! Typed, revision-bound controls for the isolated preview only.
mod gift_group;
mod index;
mod sample;
mod sounds;
mod template;
use danmakuvoice::preview_rule_toggles::{
    GiftMergeSettings, RulePanelAction, RulePanelEdit, RuleTemplate, RuleToggle,
};
use eframe::egui::{self, Response, Ui};

use danmakuvoice::preview_rule_toggles::sample::{RuleSampleRequest, RuleSampleResult};

pub enum RulePaneAction {
    Edit(RulePanelAction),
    Sample(RuleSampleRequest),
    Sound(sounds::Action),
}
pub use sounds::Action as SoundAction;
impl From<RulePanelAction> for RulePaneAction {
    fn from(value: RulePanelAction) -> Self {
        Self::Edit(value)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Section {
    Events,
    Templates,
    Group,
    Sample,
    Sounds,
}

// Editors keep their text locally, including while their section isn't mounted.
// Track only which fields have unsaved work so an unrelated undo or reset never
// silently discards a hidden draft. Each egui context owns one native profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftField {
    Amount(usize),
    Template(RuleTemplate),
    Group,
    Sound,
}

impl DraftField {
    fn section(self) -> Section {
        match self {
            Self::Amount(_) => Section::Events,
            Self::Template(_) => Section::Templates,
            Self::Group => Section::Group,
            Self::Sound => Section::Sounds,
        }
    }
    pub(crate) fn show(self, ui: &Ui) {
        ui.data_mut(|d| {
            d.insert_temp(current_section(), Some(self.section()));
            d.insert_temp(draft_index().with("reveal"), self);
        });
        ui.ctx().request_repaint();
    }
}

fn current_section() -> egui::Id {
    egui::Id::new("native-rule-section")
}
fn draft_index() -> egui::Id {
    egui::Id::new("native-rule-drafts")
}

#[derive(Clone, Copy)]
struct DraftAnchor {
    field: DraftField,
    visible: bool,
}

pub(crate) fn first_draft(ui: &Ui) -> Option<DraftField> {
    ui.data(|d| {
        d.get_temp::<Vec<DraftAnchor>>(draft_index())
            .and_then(|v| v.first().map(|a| a.field))
    })
}

// The fixed header renders before the scrolling editors. Use the previous
// layout until a field crosses the clip boundary. A visible input doesn't
// need a second link pointing back to itself.
pub(crate) fn hidden_draft(ui: &Ui) -> Option<DraftField> {
    ui.data(|d| {
        let section = d.get_temp::<Option<Section>>(current_section()).flatten();
        d.get_temp::<Vec<DraftAnchor>>(draft_index())?
            .iter()
            .find(|a| !a.visible || section != Some(a.field.section()))
            .map(|a| a.field)
    })
}

fn mark_draft(
    ui: &Ui,
    field: DraftField,
    dirty: bool,
    bounds: egui::Rect,
    focus: Option<egui::Id>,
) {
    let clip = ui.clip_rect();
    let visible = bounds.is_positive()
        && bounds.top() >= clip.top() - 0.5
        && bounds.bottom() <= clip.bottom() + 0.5;
    let (reveal, changed) = ui.data_mut(|d| {
        let target = draft_index().with("reveal");
        let reveal = d.get_temp::<DraftField>(target) == Some(field);
        if reveal {
            d.remove::<DraftField>(target);
        }
        let fields = d.get_temp_mut_or_default::<Vec<DraftAnchor>>(draft_index());
        let before = fields.iter().find(|a| a.field == field).map(|a| a.visible);
        if dirty {
            if let Some(a) = fields.iter_mut().find(|a| a.field == field) {
                a.visible = visible;
            } else {
                fields.push(DraftAnchor { field, visible });
            }
        } else if before.is_some() {
            fields.retain(|a| a.field != field);
        }
        (reveal, before != dirty.then_some(visible))
    });
    if reveal && dirty && bounds.is_positive() {
        ui.scroll_to_rect(bounds, Some(egui::Align::Center));
        // Only the explicit header action can move focus. The control has
        // just published its stable id and its own cursor is still intact.
        // Never leave a focus request queued for a later window activation.
        if let Some(id) = focus
            && ui.is_enabled()
            && ui.input(|i| i.focused)
        {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    if changed {
        ui.ctx().request_repaint();
    }
}

#[derive(Clone, Debug, Default)]
pub struct RuleToggles {
    flags: [bool; RuleToggle::ALL.len()],
    minimum: [f64; 2],
    templates: [String; RuleTemplate::ALL.len()],
    gift_group: GiftMergeSettings,
    sounds: sounds::SoundSettings,
    pub(crate) sample: Option<std::sync::Arc<RuleSampleResult>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Widget {
    Toggle(RuleToggle),
    Amount(usize),
    Apply(usize),
    Reload(usize),
    Header(Section),
    Template(RuleTemplate, template::Control),
}

#[derive(Clone, Copy)]
struct EditorContext {
    revision: u64,
    english: bool,
    enabled: bool,
}

#[derive(Clone)]
struct AmountDraft {
    text: String,
    source: f64,
    revision: u64,
    composing: bool,
    sent: Option<f64>,
    save_at: Option<f64>,
}

impl AmountDraft {
    fn new(source: f64, revision: u64) -> Self {
        Self {
            text: source.to_string(),
            source,
            revision,
            composing: false,
            sent: None,
            save_at: None,
        }
    }
}

fn parse_amount(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    // The old form uses min=0 and step=0.1. Preserve saved legacy values
    // without rounding; only newly entered values have to match that step.
    (value.is_finite() && value >= 0.0 && (value.fract() == 0.0 || (value * 10.0).fract() == 0.0))
        .then_some(value)
}

fn section_header(
    ui: &mut Ui,
    title: &str,
    detail: &str,
    expanded: bool,
    section: Section,
    caption: &str,
    overview: f32,
) -> Response {
    use crate::settings_ui::{Ink, line};
    use egui::{FontId, Stroke, vec2};
    let ink = Ink::new(ui);
    let tall = ((ui.ctx().content_rect().height() - 257.) / 5.).clamp(60., 85.);
    let height = 41. + (tall - 41.) * overview;
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), expanded, title)
    });
    let p = ui.painter();
    if response.hovered() {
        p.rect_filled(row, 9., ink.wash);
    }
    ink.focus(ui, row, &response);
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("fold"),
        expanded,
        ui.style().animation_time,
    );
    let c = row.right_center() - vec2(10., 0.);
    let edge = c.x - 15.;
    let inset = 14. + 4. * overview;
    index::mark(p, row.left_center() + vec2(inset, 0.), section, ink);
    let start = row.left_center() + vec2(34. + 12. * overview, -12. * overview);
    if overview > 0.24 {
        let text_start = start + vec2(0., 25.5);
        line(
            p,
            text_start,
            edge - text_start.x,
            caption,
            FontId::proportional(12.5),
            ink.secondary
                .gamma_multiply(((overview - 0.24) / 0.76).powi(2)),
        );
        response
            .ctx
            .accesskit_node_builder(response.id, |n| n.set_description(caption));
    }
    let title_end = line(
        p,
        start,
        edge - start.x,
        title,
        crate::settings_ui::section_font(ui, 16.5),
        ink.text.lerp_to_gamma(ink.accent, t),
    )
    .right();
    if !detail.is_empty() {
        let galley = p.layout_no_wrap(detail.to_owned(), FontId::proportional(12.), ink.quiet);
        if title_end + 8. + galley.size().x <= edge {
            p.galley(
                egui::pos2(edge - galley.size().x, start.y - galley.size().y * 0.5),
                galley,
                ink.quiet,
            );
        }
    }
    let dy = 2.1 - 4.2 * t;
    p.add(egui::Shape::line(
        vec![c + vec2(-4., -dy), c + vec2(0., dy), c + vec2(4., -dy)],
        Stroke::new(1.25, ink.secondary),
    ));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl RuleToggles {
    pub fn read(snapshot: &serde_json::Value) -> Result<Self, String> {
        let mut flags = Self::default();
        for (i, toggle) in RuleToggle::ALL.into_iter().enumerate() {
            flags.flags[i] = snapshot["rules"]["events"][toggle.key()]
                .as_bool()
                .ok_or("播报规则未就绪")?;
        }
        for (i, key) in ["gift_threshold_yuan", "super_chat_threshold_yuan"]
            .iter()
            .enumerate()
        {
            flags.minimum[i] = snapshot["rules"]["events"][key]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or("播报金额未就绪")?;
        }
        for kind in RuleTemplate::ALL {
            flags.templates[kind as usize] = snapshot["rules"]["templates"][kind.key()]
                .as_str()
                .ok_or("播报模板未就绪")?
                .to_owned();
        }
        flags.gift_group = serde_json::from_value(snapshot["live_settings"]["gift_merge"].clone())
            .map_err(|_| "礼物合并设置未就绪")?;
        flags.sounds = sounds::SoundSettings::read(snapshot)?;
        Ok(flags)
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        sound_status: impl FnMut(&mut Ui),
    ) -> (Option<RulePaneAction>, bool) {
        self.sections(ui, revision, english, enabled, sound_status, |_, _| {})
    }

    fn sections(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        mut sound_status: impl FnMut(&mut Ui),
        mut witness: impl FnMut(Widget, &Response),
    ) -> (Option<RulePaneAction>, bool) {
        let id = current_section();
        // These are optional refinements. Starting a broadcast needs none of them.
        let mut open = ui.data(|d| d.get_temp::<Option<Section>>(id)).flatten();
        // Fold the five headings together. The same icons stay on screen
        // while their captions yield space to the editor. Smoothstep keeps
        // reversals continuous without changing glyph sizes on every frame.
        let motion = ui.style().animation_time > 0.;
        let ctx = ui.ctx().clone();
        let progress = |id, target, seconds| {
            let t = ctx.animate_bool_with_time(id, target, if motion { seconds } else { 0. });
            t * t * (3. - 2. * t)
        };
        let overview = progress(id.with("overview"), open.is_none(), 0.21);
        let mut action = None;
        for (section, zh, en) in [
            (Section::Events, "播报哪些消息", "Messages to announce"),
            (Section::Templates, "播报模板", "Announcement templates"),
            (Section::Group, "礼物连送", "Gift streaks"),
            (Section::Sounds, "关键词音效", "Keyword sounds"),
            (Section::Sample, "规则预览", "Rule preview"),
        ] {
            let title = if english { en } else { zh };
            let expanded = open == Some(section);
            let tr = |zh, en| if english { en } else { zh };
            let draft = ui.data(|d| {
                d.get_temp::<Vec<DraftAnchor>>(draft_index())
                    .is_some_and(|v| v.iter().any(|a| a.field.section() == section))
            });
            let detail = match section {
                _ if draft => tr("未保存", "Unsaved").into(),
                Section::Events if expanded => tr("自动保存", "Auto-save").into(),
                Section::Group if self.gift_group.enabled && !expanded => {
                    tr("已合并", "Grouped").into()
                }
                Section::Sounds if !expanded => self.sounds.summary(),
                _ => String::new(),
            };
            let header = ui
                .push_id(section, |ui| {
                    section_header(
                        ui,
                        title,
                        &detail,
                        expanded,
                        section,
                        &index::caption(section, english, self),
                        overview,
                    )
                })
                .inner;
            witness(Widget::Header(section), &header);
            if header.clicked() {
                open = (!expanded).then_some(section);
                ui.ctx().request_repaint();
            }
            let opacity = progress(id.with(("show", section)), open == Some(section), 0.18);
            if open == Some(section) {
                let first = crate::panel_motion::first(ui);
                let edit = ui
                    .push_id(("body", section), |ui| match section {
                        Section::Events => self
                            .draw(ui, revision, english, enabled, &mut witness)
                            .map(RulePanelAction::Events)
                            .map(RulePaneAction::Edit),
                        Section::Templates => self
                            .draw_templates(ui, revision, english, enabled, &mut witness)
                            .map(RulePanelAction::Events)
                            .map(RulePaneAction::Edit),
                        Section::Group => gift_group::draw(
                            ui,
                            &self.gift_group,
                            revision,
                            english,
                            enabled,
                            |_, _| {},
                        )
                        .map(RulePanelAction::GiftGroup)
                        .map(RulePaneAction::Edit),
                        Section::Sample => sample::draw(
                            ui,
                            self.sample.as_deref(),
                            revision,
                            english,
                            enabled,
                            |_, _| {},
                        )
                        .map(RulePaneAction::Sample),
                        Section::Sounds => self
                            .sounds
                            .show(ui, revision, english, enabled, &mut sound_status)
                            .map(RulePaneAction::Sound),
                    })
                    .inner;
                crate::panel_motion::fade(ui, first, opacity);
                if edit.is_some() {
                    action = edit;
                }
            }
            if section != Section::Sample || expanded {
                ui.painter().hline(
                    header.rect.left() + 46. * overview..=header.rect.right() - 6. * overview,
                    ui.next_widget_position().y,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
            }
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        (action, open == Some(Section::Sounds))
    }

    fn draw_templates(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        witness: &mut impl FnMut(Widget, &Response),
    ) -> Option<RulePanelEdit> {
        let id = ui.make_persistent_id("active-template");
        let mut selected: Option<RuleTemplate> = ui.data(|d| d.get_temp(id)).flatten();
        if let Some(DraftField::Template(kind)) =
            ui.data(|d| d.get_temp(draft_index().with("reveal")))
        {
            selected = Some(kind);
        }
        let mut edit = RulePanelEdit {
            revision,
            ..Default::default()
        };
        let mut changed = false;
        for kind in RuleTemplate::ALL {
            let row = ui
                .push_id(kind.key(), |ui| {
                    ui.set_min_height(82.);
                    let value = template::editor(
                        ui,
                        kind,
                        &self.templates[kind as usize],
                        EditorContext {
                            revision,
                            english,
                            enabled,
                        },
                        &mut selected,
                        |control, r| witness(Widget::Template(kind, control), r),
                    );
                    if let Some(value) = value {
                        *edit.template_mut(kind) = Some(value);
                        changed = true;
                    }
                })
                .response
                .rect;
            ui.painter().hline(
                row.x_range(),
                row.bottom(),
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
        ui.data_mut(|d| d.insert_temp(id, selected));
        changed.then_some(edit)
    }

    fn draw(
        &self,
        ui: &mut Ui,
        revision: u64,
        english: bool,
        enabled: bool,
        mut witness: impl FnMut(Widget, &Response),
    ) -> Option<RulePanelEdit> {
        let tr = |zh, en| if english { en } else { zh };
        let mut edit = RulePanelEdit {
            revision,
            ..Default::default()
        };
        ui.scope(|ui| {
            for (i, toggle) in RuleToggle::ALL.into_iter().enumerate() {
                ui.push_id(toggle.key(), |ui| {
                    let label = match toggle {
                        RuleToggle::Danmaku => tr("弹幕", "Chat messages"),
                        RuleToggle::Gift => tr("礼物", "Gifts"),
                        RuleToggle::FreeGift => tr("免费礼物也读", "Include free gifts"),
                        RuleToggle::SuperChat => tr("醒目留言", "Super Chat"),
                        RuleToggle::Guard => tr("大航海", "Membership"),
                        RuleToggle::Entry => tr("观众进场", "Room entries"),
                    };
                    use crate::settings_ui::{Ink, line, switch_track};
                    use egui::{FontId, Rect, Stroke, vec2};
                    let ink = Ink::new(ui);
                    let minimum = match toggle {
                        RuleToggle::Gift => Some(0),
                        RuleToggle::SuperChat => Some(1),
                        _ => None,
                    };
                    let free = toggle == RuleToggle::FreeGift;
                    let h = if free { 48. } else { 38. };
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
                    let on = self.flags[i];
                    // A label or switch press is intentional. The amount, its
                    // units and the blank gutter must never toggle the row.
                    let target = if minimum.is_some() {
                        Rect::from_min_max(row.right_top() - vec2(46., 0.), row.max)
                    } else {
                        row
                    };
                    let mut switch_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(row)
                            .id_salt("switch-target"),
                    );
                    if !enabled {
                        switch_ui.disable();
                    }
                    let hit =
                        switch_ui.interact(target, ui.id().with("switch"), egui::Sense::click());
                    let label_click = minimum.is_some().then(|| {
                        let bounds = Rect::from_min_max(
                            row.min,
                            egui::pos2(row.right() - 240., row.bottom()),
                        );
                        switch_ui
                            .interact(
                                bounds,
                                ui.id().with("toggle-label"),
                                egui::Sense::click() - egui::Sense::focusable_noninteractive(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                    });
                    hit.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Checkbox,
                            switch_ui.is_enabled(),
                            on,
                            label,
                        )
                    });
                    let response = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let p = ui.painter();
                    if response.hovered() || label_click.as_ref().is_some_and(|r| r.hovered()) {
                        p.rect_filled(target, 10., ink.wash);
                    }
                    ink.focus(ui, target, &response);
                    let left = row.left_center() + vec2(if free { 24. } else { 4. }, 0.);
                    if free {
                        let arm = row.left_center() + vec2(10., -9.);
                        p.add(egui::Shape::line(
                            vec![arm - vec2(0., 12.), arm, arm + vec2(7., 0.)],
                            Stroke::new(1.15, ink.quiet),
                        ));
                        let description = if !self.flags[RuleToggle::Gift as usize] {
                            tr("先打开礼物播报", "Turn on gifts first")
                        } else if self.minimum[0] > 0. {
                            tr(
                                "最低金额为 0 元时才生效",
                                "Only applies when the minimum is ¥0",
                            )
                        } else {
                            tr("打开后也播报免费赠送", "Include gifts charged in silver")
                        };
                        line(
                            p,
                            left + vec2(0., 10.),
                            row.width() - 74.,
                            description,
                            FontId::proportional(12.),
                            ink.quiet,
                        );
                        response.ctx.accesskit_node_builder(response.id, |node| {
                            node.set_description(description)
                        });
                    }
                    line(
                        p,
                        left - vec2(0., if free { 10. } else { 0. }),
                        row.width() - 78.,
                        label,
                        FontId::proportional(if free { 13.5 } else { 14. }),
                        ink.text,
                    );
                    switch_track(ui, &response, row.right_center() - vec2(22., 0.), on);
                    witness(Widget::Toggle(toggle), &response);
                    if enabled && (response.clicked() || label_click.is_some_and(|r| r.clicked())) {
                        edit.toggle = Some((toggle, !on));
                    }
                    if let Some(idx) = minimum {
                        let amount = amount_control(
                            ui,
                            idx,
                            row,
                            self.minimum[idx],
                            EditorContext {
                                revision,
                                english,
                                enabled,
                            },
                            &mut witness,
                        );
                        if idx == 0 {
                            edit.gift_minimum = amount;
                        } else {
                            edit.super_chat_minimum = amount;
                        }
                    }
                });
            }
        });
        (enabled
            && (edit.toggle.is_some()
                || edit.gift_minimum.is_some()
                || edit.super_chat_minimum.is_some()))
        .then_some(edit)
    }
}

pub(crate) fn ime_state(ui: &Ui, r: &Response, composing: &mut bool) -> bool {
    let mut ime_frame = false;
    if r.has_focus() || r.lost_focus() {
        ui.input(|i| {
            for event in &i.events {
                if let egui::Event::Ime(event) = event {
                    ime_frame = true;
                    match event {
                        // egui ignores standalone CR/LF without removing the preedit.
                        egui::ImeEvent::Preedit { text, .. } | egui::ImeEvent::Commit(text)
                            if matches!(text.as_str(), "\r" | "\n") => {}
                        egui::ImeEvent::Preedit { text, .. } => *composing = !text.is_empty(),
                        egui::ImeEvent::Commit(_) => *composing = false,
                        _ => {}
                    }
                }
            }
        });
    }
    // egui normally drops focus at the start of the Escape frame, before
    // TextEdit can receive the IME's empty preedit. Keep focus through that
    // frame so cancellation actually removes provisional text. TextEdit
    // reinstates its normal filter once the composition has ended.
    if *composing && r.has_focus() {
        lock_ime_escape(ui, r.id);
    }
    ime_frame
}

pub(crate) fn lock_ime_escape(ui: &Ui, id: egui::Id) {
    ui.memory_mut(|m| {
        if m.has_focus(id) {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            )
        }
    });
}

fn amount_control(
    ui: &mut Ui,
    idx: usize,
    row: egui::Rect,
    source: f64,
    context: EditorContext,
    witness: &mut impl FnMut(Widget, &Response),
) -> Option<f64> {
    use eframe::egui::{self, Key};
    let EditorContext {
        revision,
        english,
        enabled,
    } = context;
    let id = ui.make_persistent_id(("event-amount", idx));
    let mut draft = ui
        .data(|d| d.get_temp::<AmountDraft>(id))
        .unwrap_or_else(|| AmountDraft::new(source, revision));
    if draft.revision != revision {
        if draft.sent == Some(source) {
            // A key typed during the SQLite write belongs to the next edit.
            // Only the saved prefix was acknowledged. Keep the live cursor.
            draft.source = source;
            draft.sent = None;
            draft.revision = revision;
        } else if !draft.composing && parse_amount(&draft.text) == Some(draft.source) {
            draft = AmountDraft::new(source, revision);
        }
    }
    let stale = revision != draft.revision;
    let tr = |zh, en| if english { en } else { zh };
    let mut out = None;
    let ink = crate::settings_ui::Ink::new(ui);
    let field_rect = egui::Rect::from_center_size(
        row.right_center() - egui::vec2(108., 0.),
        egui::vec2(64., 30.),
    );
    let caption = tr("每次至少", "Min");
    ui.painter().text(
        field_rect.left_center() - egui::vec2(8., 0.),
        egui::Align2::RIGHT_CENTER,
        caption,
        egui::FontId::proportional(12.5),
        ink.secondary,
    );
    ui.painter().text(
        field_rect.right_center() + egui::vec2(6., 0.),
        egui::Align2::LEFT_CENTER,
        tr("元", "¥"),
        egui::FontId::proportional(12.5),
        ink.secondary,
    );
    let label = if idx == 0 {
        tr("礼物最低金额（元）", "Gift minimum (yuan)")
    } else {
        tr("醒目留言最低金额（元）", "Super Chat minimum (yuan)")
    };
    let mut editor = ui.new_child(egui::UiBuilder::new().max_rect(field_rect).id_salt(id));
    if !enabled && draft.sent.is_none() {
        editor.disable();
    }
    let r = editor
        .place(
            field_rect,
            crate::pacing::text(
                egui::TextEdit::singleline(&mut draft.text)
                    .id(id.with("text"))
                    .horizontal_align(egui::Align::Center)
                    .vertical_align(egui::Align::Center)
                    .margin(egui::Margin::symmetric(5, 4))
                    .desired_width(54.)
                    .char_limit(64),
            ),
        )
        .on_hover_text(label);
    r.ctx
        .accesskit_node_builder(r.id, |node| node.set_label(label));
    witness(Widget::Amount(idx), &r);
    let focused = ui.input(|i| i.focused);
    let ime_frame = ime_state(ui, &r, &mut draft.composing);
    let value = parse_amount(&draft.text);
    let now = ui.input(|i| i.time);
    let dirty = value != Some(draft.source) || draft.text.trim_end().ends_with('.');
    if r.gained_focus() && !dirty && !draft.composing && !ime_frame {
        crate::settings_ui::select_number(&r, &draft.text);
    }
    if r.changed() {
        if enabled {
            draft.sent = None;
        }
        draft.save_at = (dirty && value.is_some() && !draft.text.trim_end().ends_with('.'))
            .then_some(now + 0.6);
    }
    let allowed = enabled
        && focused
        && !stale
        && !draft.composing
        && !ime_frame
        && value.is_some_and(|v| v != source);
    let retry = draft.sent.is_some() && draft.save_at.is_none() && enabled && !stale;
    let escape = !draft.composing
        && !ime_frame
        && (r.has_focus() || r.lost_focus())
        && ui.input(|i| i.focused && i.key_pressed(Key::Escape));
    let mut cancel = false;
    let mut apply_now = false;
    let mut cancelling = false;
    if stale || retry || draft.composing || (dirty && value.is_none()) {
        ui.horizontal_wrapped(|ui| {
            if retry || draft.composing {
                let apply = ui.add_enabled(
                    allowed,
                    egui::Button::new(if retry {
                        tr("重试保存", "Retry")
                    } else {
                        tr("输入中…", "Composing…")
                    }),
                );
                witness(Widget::Apply(idx), &apply);
                apply_now = apply.clicked();
            }
            let reload = ui.add_enabled(
                enabled && (dirty || stale || draft.composing),
                egui::Button::new(if stale {
                    tr("重读", "Reload")
                } else {
                    tr("取消", "Cancel")
                })
                .frame_when_inactive(false),
            );
            witness(Widget::Reload(idx), &reload);
            cancel = reload.clicked();
            cancelling = reload.is_pointer_button_down_on();
            if stale {
                ui.weak(tr(
                    "设置已更新，请重读。",
                    "Settings changed; reload first.",
                ));
            } else if dirty && !draft.composing && value.is_none() {
                ui.colored_label(
                    ink.rose,
                    tr("金额不得为负，精确到角", "Use ¥0 or more in ¥0.1 steps"),
                );
            }
        });
    }
    if enabled && dirty && !retry && !draft.composing && !stale && value.is_some() {
        let center = row.right_center() - egui::vec2(222., 0.);
        let rect = egui::Rect::from_center_size(center, egui::vec2(30., 30.));
        let r = ui.interact(rect, id.with("cancel"), egui::Sense::click());
        let title = tr("取消", "Cancel");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
        let r = r
            .on_hover_text(title)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        witness(Widget::Reload(idx), &r);
        ink.focus(ui, rect, &r);
        if r.hovered() {
            ui.painter().circle_filled(center, 12., ink.wash);
        }
        for dy in [-4., 4.] {
            ui.painter().line_segment(
                [center - egui::vec2(4., dy), center + egui::vec2(4., dy)],
                egui::Stroke::new(1.3, ink.secondary),
            );
        }
        cancel = r.clicked();
        cancelling = r.is_pointer_button_down_on();
    }
    if escape || cancel {
        draft = AmountDraft::new(source, revision);
    } else if allowed && !cancelling {
        let due = draft
            .save_at
            .is_some_and(|t| now >= t && !ui.input(|i| i.pointer.any_down()));
        if apply_now || (!retry && (r.lost_focus() || due)) {
            out = value;
            draft.sent = value;
            draft.save_at = None;
        } else if let Some(t) = draft.save_at
            && t > now
        {
            crate::pacing::deadline(ui.ctx(), std::time::Duration::from_secs_f64(t - now));
        }
    } else if enabled
        && !stale
        && !draft.composing
        && !ime_frame
        && r.lost_focus()
        && value == Some(source)
    {
        draft = AmountDraft::new(source, revision);
    }
    mark_draft(
        ui,
        DraftField::Amount(idx),
        draft.composing
            || parse_amount(&draft.text) != Some(draft.source)
            || draft.text.trim_end().ends_with('.'),
        field_rect,
        r.enabled().then_some(r.id),
    );
    ui.data_mut(|d| d.insert_temp(id, draft));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::OfflinePreview;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    fn click(flags: &RuleToggles, revision: u64, enabled: bool) -> Option<RulePanelEdit> {
        let ctx = Context::default();
        let mut point = pos2(0., 0.);
        let mut output = None;
        for frame in 0..3 {
            let events = if frame == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(point),
                    Event::PointerButton {
                        pos: point,
                        button: PointerButton::Primary,
                        pressed: frame == 1,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let mut frame_output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(450., 420.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = flags.draw(ui, revision, true, enabled, |toggle, r| {
                        if frame == 0 && toggle == Widget::Toggle(RuleToggle::Entry) {
                            point = r.rect.center();
                        }
                    });
                    if response.is_some() {
                        assert!(output.is_none(), "one click must issue only one edit");
                        output = response;
                    }
                },
            );
            frame_output.textures_delta.clear();
        }
        output
    }

    fn key(key: eframe::egui::Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    struct Form {
        ctx: Context,
        now: f64,
        field: Option<eframe::egui::Id>,
        apply: Option<eframe::egui::Pos2>,
        entry: Option<eframe::egui::Pos2>,
        watch: Option<Widget>,
        found: Option<(egui::Id, egui::Pos2, bool)>,
        reload: Option<eframe::egui::Pos2>,
    }
    impl Form {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                now: 0.,
                field: None,
                apply: None,
                reload: None,
                entry: None,
                watch: None,
                found: None,
            }
        }
        fn frame(
            &mut self,
            model: &RuleToggles,
            rev: u64,
            enabled: bool,
            events: Vec<Event>,
        ) -> Option<RulePanelEdit> {
            let mut result = None;
            self.now += 1. / 120.;
            let mut frame = self.ctx.run_ui(
                RawInput {
                    time: Some(self.now),
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(330., 1400.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let (action, _) = model.sections(
                        ui,
                        rev,
                        true,
                        enabled,
                        |_| {},
                        |w, r| match w {
                            w if self.watch == Some(w) => {
                                self.found = Some((r.id, r.interact_rect.center(), r.enabled()))
                            }
                            Widget::Toggle(RuleToggle::Entry) => self.entry = Some(r.rect.center()),
                            Widget::Apply(0) => self.apply = Some(r.rect.center()),
                            Widget::Amount(0) => {
                                self.field = Some(r.id);
                            }
                            Widget::Reload(0) => {
                                self.reload = Some(r.rect.center());
                            }
                            _ => {}
                        },
                    );
                    if let Some(RulePaneAction::Edit(RulePanelAction::Events(edit))) = action {
                        result = Some(edit);
                    }
                },
            );
            if let Some(tree) = &frame.platform_output.accesskit_update {
                assert!(
                    tree.nodes.iter().any(|(id, _)| *id == tree.focus),
                    "focused widget must be published in the same accessibility frame"
                );
            }
            frame.textures_delta.clear();
            result
        }
        fn find(
            &mut self,
            model: &RuleToggles,
            rev: u64,
            w: Widget,
        ) -> (egui::Id, egui::Pos2, bool) {
            self.watch = Some(w);
            self.found = None;
            assert!(self.frame(model, rev, true, vec![]).is_none());
            self.found.expect("requested rule widget must be visible")
        }
        fn click_widget(&mut self, model: &RuleToggles, rev: u64, w: Widget) -> Vec<RulePanelEdit> {
            let pos = self.find(model, rev, w).1;
            [true, false]
                .into_iter()
                .filter_map(|pressed| {
                    self.frame(
                        model,
                        rev,
                        true,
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
        fn type_amount(&mut self, model: &RuleToggles, rev: u64, text: &str) {
            assert!(
                self.click_widget(model, rev, Widget::Header(Section::Events))
                    .is_empty()
            );
            self.find(model, rev, Widget::Amount(0));
            self.watch = None;
            assert!(self.frame(model, rev, true, vec![]).is_none());
            self.ctx
                .memory_mut(|m| m.request_focus(self.field.unwrap()));
            assert!(
                self.frame(
                    model,
                    rev,
                    true,
                    vec![
                        key(eframe::egui::Key::A, Modifiers::COMMAND),
                        Event::Text(text.into())
                    ]
                )
                .is_none()
            );
        }
        fn press_reload(&mut self, model: &RuleToggles, rev: u64) {
            let pos = self.reload.unwrap();
            for pressed in [true, false] {
                assert!(
                    self.frame(
                        model,
                        rev,
                        true,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE
                            }
                        ]
                    )
                    .is_none(),
                    "discard must not submit on either pointer edge"
                );
            }
        }
    }
    #[test]
    fn typing_waits_for_a_complete_amount_and_keeps_keys_typed_during_write() {
        let mut form = Form::new();
        let mut model = RuleToggles {
            minimum: [5., 30.],
            ..Default::default()
        };
        form.type_amount(&model, 3, "1");
        form.now += 0.39;
        assert!(
            form.frame(&model, 3, true, vec![Event::Text("0".into())])
                .is_none()
        );
        form.now += 0.39;
        assert!(
            form.frame(&model, 3, true, vec![]).is_none(),
            "first digit timer must have been superseded"
        );
        form.now += 0.24;
        let saved = form.frame(&model, 3, true, vec![]).unwrap();
        assert_eq!((saved.gift_minimum, saved.revision), (Some(10.), 3));
        assert!(
            form.frame(&model, 3, false, vec![Event::Text(".1".into())])
                .is_none()
        );
        model.minimum[0] = 10.;
        assert!(form.frame(&model, 4, true, vec![]).is_none());
        form.now += 0.7;
        let next = form.frame(&model, 4, true, vec![]).unwrap();
        assert_eq!((next.gift_minimum, next.revision), (Some(10.1), 4));
        for _ in 0..3 {
            form.now += 2.;
            assert!(
                form.frame(&model, 4, true, vec![]).is_none(),
                "failed writes require an explicit retry"
            );
        }
        model.minimum[0] = 10.1;
        assert!(form.frame(&model, 5, true, vec![]).is_none());
    }

    #[test]
    fn unfinished_or_invalid_amounts_never_commit_on_a_timer() {
        let model = RuleToggles {
            minimum: [5., 30.],
            ..Default::default()
        };
        for text in ["3.", "invalid", "-1", "3.14", "5.0"] {
            let mut form = Form::new();
            form.type_amount(&model, 1, text);
            form.now += 3.;
            assert!(form.frame(&model, 1, true, vec![]).is_none(), "{text}");
        }
    }

    #[tokio::test]
    async fn committing_typed_money_passes_through_real_offline_store_only_once() {
        use eframe::egui::Key;
        let controller = OfflinePreview::open().unwrap();
        let before = controller.snapshot_since(None).unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let model = RuleToggles::read(&before).unwrap();
        let mut form = Form::new();
        form.type_amount(&model, rev, "12.3");
        let edit = form
            .frame(&model, rev, true, vec![key(Key::Enter, Modifiers::NONE)])
            .expect("Enter commits completed amount");
        assert_eq!(
            edit,
            RulePanelEdit {
                revision: rev,
                gift_minimum: Some(12.3),
                ..Default::default()
            }
        );
        let after = controller.edit_event_rules(edit).await.unwrap();
        let mut expected = before["rules"].clone();
        expected["events"]["gift_threshold_yuan"] = 12.3.into();
        assert_eq!(after["rules"], expected);
        assert!(
            form.frame(
                &RuleToggles::read(&after).unwrap(),
                after["config_revision"].as_u64().unwrap(),
                true,
                vec![]
            )
            .is_none()
        );
    }
    #[tokio::test]
    async fn switching_templates_isolates_invalid_chat_draft_and_gift_save_and_reset() {
        use template::Control;
        let core = OfflinePreview::open().unwrap();
        let before = core.snapshot_since(None).unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        let model = RuleToggles::read(&before).unwrap();
        let chat = RuleTemplate::Chat;
        let gift = RuleTemplate::Gift;
        let mut form = Form::new();
        form.ctx.global_style_mut(|s| s.animation_time = 0.);
        assert!(
            form.click_widget(&model, rev, Widget::Header(Section::Templates))
                .is_empty()
        );
        assert!(
            form.click_widget(&model, rev, Widget::Template(chat, template::Control::Text))
                .is_empty()
        );
        let chat_id = form
            .find(&model, rev, Widget::Template(chat, Control::Text))
            .0;
        form.ctx.memory_mut(|m| m.request_focus(chat_id));
        assert!(
            form.frame(
                &model,
                rev,
                true,
                vec![
                    key(egui::Key::A, Modifiers::COMMAND),
                    Event::Text("{unfinished".into())
                ]
            )
            .is_none()
        );
        for section in [Section::Sounds, Section::Templates] {
            assert!(
                form.click_widget(&model, rev, Widget::Header(section))
                    .is_empty()
            );
        }
        assert!(
            form.click_widget(&model, rev, Widget::Template(gift, template::Control::Text))
                .is_empty()
        );
        let gift_id = form
            .find(&model, rev, Widget::Template(gift, Control::Text))
            .0;
        assert_ne!(chat_id, gift_id);
        form.ctx.memory_mut(|m| m.request_focus(gift_id));
        let text = "{user_name} × {gift_num} {gift_name}";
        assert!(
            form.frame(
                &model,
                rev,
                true,
                vec![
                    key(egui::Key::A, Modifiers::COMMAND),
                    Event::Text(text.into())
                ]
            )
            .is_none()
        );
        let edits = form.click_widget(&model, rev, Widget::Template(gift, Control::Save));
        assert_eq!(
            edits,
            [RulePanelEdit {
                revision: rev,
                gift_template: Some(text.into()),
                ..Default::default()
            }]
        );
        let after = core
            .edit_event_rules(edits.into_iter().next().unwrap())
            .await
            .unwrap();
        let mut expected = before["rules"].clone();
        expected["templates"]["gift"] = text.into();
        assert_eq!(after["rules"], expected);
        let model = RuleToggles::read(&after).unwrap();
        let rev = after["config_revision"].as_u64().unwrap();
        assert!(
            form.click_widget(&model, rev, Widget::Template(chat, template::Control::Text))
                .is_empty()
        );
        assert!(
            form.find(&model, rev, Widget::Template(chat, Control::Reload))
                .2,
            "invalid chat draft was lost when switching back"
        );
        assert!(
            form.click_widget(&model, rev, Widget::Template(chat, Control::Save))
                .is_empty()
        );
        assert!(
            form.click_widget(&model, rev, Widget::Template(gift, template::Control::Text))
                .is_empty()
        );
        let reset = form.click_widget(&model, rev, Widget::Template(gift, Control::Reset));
        assert_eq!(
            reset,
            [RulePanelEdit {
                revision: rev,
                gift_template: Some(RuleTemplate::Gift.default_text()),
                ..Default::default()
            }]
        );
        let reset = core
            .edit_event_rules(reset.into_iter().next().unwrap())
            .await
            .unwrap();
        assert_eq!(reset["rules"], before["rules"]);
    }

    #[tokio::test]
    async fn sc_membership_and_entry_selectors_save_and_reset_only_the_selected_template() {
        use template::Control;
        let core = OfflinePreview::open().unwrap();
        let before = core.snapshot_since(None).unwrap();
        let mut snapshot = before.clone();
        let mut form = Form::new();
        form.ctx.global_style_mut(|s| s.animation_time = 0.);
        let model = RuleToggles::read(&before).unwrap();
        assert!(
            form.click_widget(
                &model,
                before["config_revision"].as_u64().unwrap(),
                Widget::Header(Section::Templates)
            )
            .is_empty()
        );
        for (kind, key_name, text) in [
            (RuleTemplate::SuperChat, "super_chat", "{price}：{message}"),
            (RuleTemplate::Guard, "guard", "{user_name}：{guard_name}"),
            (RuleTemplate::Entry, "entry", "欢迎{user_name}"),
        ] {
            let model = RuleToggles::read(&snapshot).unwrap();
            let rev = snapshot["config_revision"].as_u64().unwrap();
            assert!(
                form.click_widget(&model, rev, Widget::Template(kind, template::Control::Text))
                    .is_empty()
            );
            let field = form
                .find(&model, rev, Widget::Template(kind, Control::Text))
                .0;
            form.ctx.memory_mut(|m| m.request_focus(field));
            assert!(
                form.frame(
                    &model,
                    rev,
                    true,
                    vec![
                        key(egui::Key::A, Modifiers::COMMAND),
                        Event::Text(text.into())
                    ]
                )
                .is_none()
            );
            let edits = form.click_widget(&model, rev, Widget::Template(kind, Control::Save));
            assert_eq!(edits.len(), 1);
            let mut expected = before["rules"].clone();
            expected["templates"][key_name] = text.into();
            let saved = core
                .edit_event_rules(edits.into_iter().next().unwrap())
                .await
                .unwrap();
            assert_eq!(saved["rules"], expected);
            let resets = form.click_widget(
                &RuleToggles::read(&saved).unwrap(),
                saved["config_revision"].as_u64().unwrap(),
                Widget::Template(kind, Control::Reset),
            );
            assert_eq!(resets.len(), 1);
            snapshot = core
                .edit_event_rules(resets.into_iter().next().unwrap())
                .await
                .unwrap();
            assert_eq!(snapshot["rules"], before["rules"]);
        }
    }

    #[tokio::test]
    async fn first_click_edits_each_template_and_all_five_survive_reopen() {
        let parent = tempfile::tempdir().unwrap();
        let controller = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let mut snapshot = controller.snapshot_since(None).unwrap();
        let mut expected = snapshot["rules"].clone();
        let mut form = Form::new();
        form.ctx.enable_accesskit();
        let revision = |s: &serde_json::Value| s["config_revision"].as_u64().unwrap();
        assert!(
            form.click_widget(
                &RuleToggles::read(&snapshot).unwrap(),
                revision(&snapshot),
                Widget::Header(Section::Templates)
            )
            .is_empty()
        );
        for kind in RuleTemplate::ALL {
            let model = RuleToggles::read(&snapshot).unwrap();
            let rev = revision(&snapshot);
            assert!(
                form.click_widget(&model, rev, Widget::Template(kind, template::Control::Text))
                    .is_empty()
            );
            let value = format!("{} {{user_name}}", kind.key());
            assert!(
                form.frame(
                    &model,
                    rev,
                    true,
                    vec![
                        key(egui::Key::A, Modifiers::COMMAND),
                        Event::Text(value.clone())
                    ]
                )
                .is_none()
            );
            let changes =
                form.click_widget(&model, rev, Widget::Template(kind, template::Control::Save));
            assert_eq!(changes.len(), 1, "first click must focus {kind:?}");
            expected["templates"][kind.key()] = value.into();
            snapshot = controller
                .edit_event_rules(changes.into_iter().next().unwrap())
                .await
                .unwrap();
            assert_eq!(snapshot["rules"], expected);
        }
        drop(controller);
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        assert_eq!(reopened.snapshot_since(None).unwrap()["rules"], expected);
    }

    #[test]
    fn optional_threshold_starts_collapsed_opens_on_click_and_respects_recollapse() {
        let mut form = Form::new();
        let model = RuleToggles::default();
        form.watch = Some(Widget::Amount(0));
        assert!(form.frame(&model, 1, true, vec![]).is_none());
        assert!(
            form.found.is_none(),
            "optional filters must not show on entry"
        );
        assert!(
            form.click_widget(&model, 1, Widget::Header(Section::Events))
                .is_empty()
        );
        form.find(&model, 1, Widget::Amount(0));
        assert!(
            form.click_widget(&model, 1, Widget::Header(Section::Events))
                .is_empty()
        );
        form.watch = Some(Widget::Amount(0));
        for _ in 0..3 {
            form.found = None;
            assert!(form.frame(&model, 1, true, vec![]).is_none());
            assert!(
                form.found.is_none(),
                "a repaint must not reopen the section"
            );
        }
        assert!(
            form.click_widget(&model, 1, Widget::Header(Section::Events))
                .is_empty()
        );
        form.find(&model, 1, Widget::Amount(0));
    }

    #[test]
    fn returning_to_unfinished_amount_focuses_its_cursor_without_replacing_the_draft() {
        let model = RuleToggles {
            minimum: [5., 30.],
            ..Default::default()
        };
        let mut form = Form::new();
        form.ctx.enable_accesskit();
        form.type_amount(&model, 1, "58x");
        let amount = form.field.unwrap();
        assert!(
            form.click_widget(&model, 1, Widget::Header(Section::Templates))
                .is_empty()
        );
        assert!(form.frame(&model, 1, true, vec![]).is_none());
        assert!(!form.ctx.memory(|m| m.has_focus(amount)));
        form.now += 1. / 120.;
        let mut frame = form.ctx.run_ui(
            RawInput {
                time: Some(form.now),
                ..Default::default()
            },
            |ui| {
                let target = hidden_draft(ui).expect("the hidden draft must be offered");
                assert!(target == DraftField::Amount(0));
                target.show(ui);
            },
        );
        frame.textures_delta.clear();
        for _ in 0..3 {
            assert!(form.frame(&model, 1, true, vec![]).is_none());
            assert!(form.ctx.memory(|m| m.has_focus(amount)));
        }
        let state = egui::TextEdit::load_state(&form.ctx, amount).unwrap();
        let caret = state.cursor.char_range().unwrap();
        assert_eq!(caret.as_sorted_char_range(), 3usize.into()..3usize.into());
        assert!(
            form.frame(
                &model,
                1,
                true,
                vec![key(egui::Key::Backspace, Modifiers::NONE)]
            )
            .is_none()
        );
        form.now += 0.7;
        let saved = form
            .frame(&model, 1, true, vec![])
            .expect("the edited number should be valid");
        assert_eq!(saved.gift_minimum, Some(58.));
        assert!(form.frame(&model, 1, false, vec![]).is_none());
    }

    #[test]
    fn inline_amount_focus_does_not_toggle_its_event() {
        let mut form = Form::new();
        let model = RuleToggles::default();
        assert!(
            form.click_widget(&model, 1, Widget::Header(Section::Events))
                .is_empty()
        );
        for idx in [0, 1] {
            assert!(form.click_widget(&model, 1, Widget::Amount(idx)).is_empty());
            let field = form.find(&model, 1, Widget::Amount(idx)).0;
            assert!(form.ctx.memory(|m| m.has_focus(field)));
        }
    }

    #[test]
    fn pointer_blur_and_the_clicked_switch_are_not_lost_to_busy_gate() {
        let model = RuleToggles {
            flags: [false; 6],
            minimum: [5., 30.],
            ..Default::default()
        };
        let mut form = Form::new();
        form.type_amount(&model, 3, "12.3");
        let mut changes = Vec::new();
        for pressed in [true, false] {
            let pos = form.entry.unwrap();
            if let Some(edit) = form.frame(
                &model,
                3,
                changes.is_empty(),
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            ) {
                changes.push(edit);
            }
        }
        assert_eq!(
            changes,
            vec![RulePanelEdit {
                revision: 3,
                toggle: Some((RuleToggle::Entry, true)),
                gift_minimum: Some(12.3),
                ..Default::default()
            }]
        );
    }
    #[test]
    fn newline_ime_commit_must_not_save_a_provisional_amount_on_click_or_blur() {
        use eframe::egui::ImeEvent;
        let model = RuleToggles {
            flags: [false; 6],
            minimum: [5., 30.],
            ..Default::default()
        };
        for newline in ["\r", "\n"] {
            for click_apply in [true, false] {
                let mut form = Form::new();
                form.type_amount(&model, 3, "1");
                for event in [
                    ImeEvent::Preedit {
                        text: "2".into(),
                        active_range_chars: None,
                    },
                    ImeEvent::Commit(newline.into()),
                ] {
                    assert!(
                        form.frame(&model, 3, true, vec![Event::Ime(event)])
                            .is_none()
                    );
                }
                assert!(form.frame(&model, 3, true, vec![]).is_none());
                let pos = if click_apply {
                    form.apply.unwrap()
                } else {
                    form.entry.unwrap()
                };
                for pressed in [true, false] {
                    if let Some(edit) = form.frame(
                        &model,
                        3,
                        true,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    ) {
                        assert!(
                            edit.gift_minimum.is_none(),
                            "newline {newline:?}, click_apply={click_apply}, provisional amount {:?}",
                            edit.gift_minimum
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn invalid_stale_busy_and_discarded_amounts_are_not_submitted() {
        use eframe::egui::Key;
        let model = RuleToggles {
            flags: [true; 6],
            minimum: [5., 30.],
            ..Default::default()
        };
        for invalid in ["", "-1", "nan", "infinity", "0.05", "1e999"] {
            assert!(parse_amount(invalid).is_none());
        }
        for (text, rev, enabled, key_to_press) in [
            ("0.05", 3, true, Key::Enter),
            ("12.3", 4, true, Key::Enter),
            ("12.3", 3, false, Key::Enter),
            ("12.3", 3, true, Key::Escape),
        ] {
            let mut form = Form::new();
            form.type_amount(&model, 3, text);
            assert!(
                form.frame(
                    &model,
                    rev,
                    enabled,
                    vec![key(key_to_press, Modifiers::NONE)]
                )
                .is_none()
            );
        }
        let mut form = Form::new();
        form.type_amount(&model, 3, "12.3");
        form.press_reload(&model, 3);
        assert!(form.frame(&model, 3, true, vec![]).is_none());
    }

    #[tokio::test]
    async fn entry_widget_writes_only_one_authoritative_rule_and_busy_blocks_it() {
        let controller = OfflinePreview::open().unwrap();
        let before = controller.snapshot_since(None).unwrap();
        let revision = before["config_revision"].as_u64().unwrap();
        let flags = RuleToggles::read(&before).unwrap();
        assert!(click(&flags, revision, false).is_none());
        let edit = click(&flags, revision, true).unwrap();
        assert_eq!(edit.toggle, Some((RuleToggle::Entry, true)));
        assert_eq!(edit.revision, revision);
        let after = controller.edit_event_rules(edit).await.unwrap();
        let mut expected = before["rules"].clone();
        expected["events"]["entry_on"] = true.into();
        assert_eq!(after["rules"], expected);
        assert_eq!(after["network_disabled"], true);
    }
}
