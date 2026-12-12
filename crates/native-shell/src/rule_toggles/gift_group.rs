//! The lake UI toggles this policy without changing the three saved durations.
//! The classic settings form also exposes all durations in tenths of a second.
use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_rule_toggles::{GiftGroupEdit, GiftMergeSettings};
use eframe::egui::{self, Response, Ui};

#[derive(Clone)]
struct Draft {
    base: GiftMergeSettings,
    revision: u64,
    enabled: bool,
    seconds: [String; 3],
    original_text: [String; 3],
    composing: [bool; 3],
}
fn times(s: &GiftMergeSettings) -> [f64; 3] {
    [s.initial_seconds, s.increment_seconds, s.maximum_seconds]
}
impl Draft {
    fn new(s: &GiftMergeSettings, rev: u64) -> Self {
        let original_text = times(s).map(|n| n.to_string());
        Self {
            base: s.clone(),
            revision: rev,
            enabled: s.enabled,
            seconds: original_text.clone(),
            original_text,
            composing: [false; 3],
        }
    }
    fn dirty(&self) -> bool {
        self.enabled != self.base.enabled || self.seconds != self.original_text
    }
    fn timing_error(&self, english: bool) -> &'static str {
        let tr = |zh, en| if english { en } else { zh };
        let mut values = times(&self.base);
        for (i, t) in values.iter_mut().enumerate() {
            if self.seconds[i] != self.original_text[i] {
                let Some(value) =
                    super::parse_amount(&self.seconds[i]).filter(|_| self.seconds[i].len() <= 48)
                else {
                    return tr(
                        "时间请填数字，最多保留一位小数。",
                        "Use a number with at most one decimal place.",
                    );
                };
                *t = value;
            }
        }
        if !(0.1..=30.).contains(&values[0]) {
            tr(
                "初始等待应在 0.1 到 30 秒之间。",
                "Choose an initial wait between 0.1 and 30 seconds.",
            )
        } else if !(0.0..=30.).contains(&values[1]) {
            tr(
                "每次可延长 0 到 30 秒。",
                "Choose an extension between 0 and 30 seconds.",
            )
        } else if values[2] < values[0] {
            tr(
                "最长等待不能短于初始等待。",
                "The maximum cannot be shorter than the initial wait.",
            )
        } else {
            tr(
                "最长等待不能超过 60 秒。",
                "The maximum cannot exceed 60 seconds.",
            )
        }
    }
    fn candidate(&self) -> Option<GiftMergeSettings> {
        let mut v = times(&self.base);
        for ((value, text), original) in v.iter_mut().zip(&self.seconds).zip(&self.original_text) {
            // Saved legacy fractions remain valid even when not on the web form's 0.1 step.
            if text != original {
                if text.len() > 48 {
                    return None;
                }
                *value = super::parse_amount(text)?;
            }
        }
        let s = GiftMergeSettings {
            enabled: self.enabled,
            initial_seconds: v[0],
            increment_seconds: v[1],
            maximum_seconds: v[2],
        };
        s.is_valid().then_some(s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Toggle,
    Timings,
    Time(usize),
    Save,
    Reload,
}

pub(super) fn draw(
    ui: &mut Ui,
    source: &GiftMergeSettings,
    revision: u64,
    english: bool,
    enabled: bool,
    mut witness: impl FnMut(Control, &Response),
) -> Option<GiftGroupEdit> {
    let tr = |zh, en| if english { en } else { zh };
    let id = ui.make_persistent_id("gift-group-draft");
    let mut d = ui
        .data(|m| m.get_temp::<Draft>(id))
        .unwrap_or_else(|| Draft::new(source, revision));
    if d.revision != revision
        && !d.composing.contains(&true)
        && (!d.dirty() || d.candidate().as_ref() == Some(source))
    {
        d = Draft::new(source, revision);
    }
    let stale = d.revision != revision;
    let mut out = None;
    let ink = Ink::new(ui);
    settings_ui::hint(
        ui,
        tr(
            "同一观众连送同种礼物，逐次达标后合成一句。",
            "Each gift must meet the minimum. Matching gifts from one viewer are then announced together.",
        ),
    );
    let mut anchor = egui::Rect::NOTHING;
    let mut focus = None;
    ui.add_enabled_ui(enabled, |ui| {
        let r = settings_ui::toggle(
            ui,
            &mut d.enabled,
            tr("合并连续赠送的礼物", "Group consecutive gifts"),
            ui.available_width(),
        );
        witness(Control::Toggle, &r);
        anchor = r.rect;
        focus = r.enabled().then_some(r.id);
        let toggled = r.changed();
        let mut lost_focus = false;
        let mut ime = false;
        let fold = id.with("timings");
        let mut expanded = ui.data(|m| m.get_temp::<bool>(fold)).unwrap_or(d.enabled);
        if toggled && d.enabled {
            expanded = true;
        }
        if d.seconds != d.original_text || d.composing.contains(&true) {
            expanded = true;
        }
        let timing_hint = if expanded {
            String::new()
        } else if english {
            format!("Up to {} s", d.seconds[2])
        } else {
            format!("最长 {} 秒", d.seconds[2])
        };
        let timing = settings_ui::disclosure(
            ui,
            &mut expanded,
            tr("合并等待时间", "Timing"),
            &timing_hint,
            |ui| {
                for (i, label) in [
                    tr("初始等待", "Initial wait"),
                    tr("每次延长", "Extend by"),
                    tr("最长等待", "Maximum wait"),
                ]
                .into_iter()
                .enumerate()
                {
                    let field =
                        settings_ui::seconds(ui, id.with(i), &mut d.seconds[i], label, english, i);
                    witness(Control::Time(i), &field);
                    if d.seconds[i] != d.original_text[i] || d.composing[i] {
                        anchor = field.rect;
                        focus = field.enabled().then_some(field.id);
                    }
                    ime |= super::ime_state(ui, &field, &mut d.composing[i]);
                    if field.gained_focus()
                        && !ime
                        && !d.composing[i]
                        && d.seconds[i] == d.original_text[i]
                    {
                        settings_ui::select_number(&field, &d.seconds[i]);
                    }
                    lost_focus |= field.lost_focus();
                }
            },
        );
        witness(Control::Timings, &timing);
        ui.data_mut(|m| m.insert_temp(fold, expanded));
        let dirty = d.dirty();
        let candidate = d.candidate();
        let invalid = candidate.is_none();
        let writable =
            enabled && !stale && !ime && !d.composing.contains(&true) && ui.input(|i| i.focused);
        let mut save = false;
        let mut reload = false;
        let mut over_action = r.contains_pointer();
        if d.seconds != d.original_text
            || stale
            || d.composing.contains(&true)
            || d.enabled != d.base.enabled && !toggled
        {
            ui.horizontal_wrapped(|ui| {
                let b = ui.add_enabled(
                    writable && dirty && candidate.is_some(),
                    ink.primary(tr("保存时间", "Save timings")),
                );
                witness(Control::Save, &b);
                save = b.clicked();
                over_action |= b.contains_pointer();
                let b = ui.add_enabled(
                    dirty || stale || d.composing.contains(&true),
                    egui::Button::new(tr("放弃修改", "Discard changes")).frame_when_inactive(false),
                );
                witness(Control::Reload, &b);
                reload = b.clicked();
                over_action |= b.contains_pointer();
            });
        }
        let tool_pointer =
            over_action && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if reload {
            d = Draft::new(source, revision);
        } else if writable
            && (toggled || save || (lost_focus && !tool_pointer))
            && let Some(settings) = candidate
            && settings != *source
        {
            out = Some(GiftGroupEdit { revision, settings });
        }
        if stale && !reload {
            ui.weak(tr(
                "配置已更新；请重读后再修改，以免覆盖新设置。",
                "Settings changed. Reload before editing to avoid overwriting newer values.",
            ));
        } else if !reload && dirty && invalid && !d.composing.contains(&true) {
            ui.colored_label(ink.rose, d.timing_error(english));
        }
        ui.add_space(6.);
    });
    super::mark_draft(
        ui,
        super::DraftField::Group,
        d.dirty() || d.composing.contains(&true),
        anchor,
        focus,
    );
    ui.data_mut(|m| m.insert_temp(id, d));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        Context, Event, Id, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2,
        vec2,
    };

    struct Form {
        ctx: Context,
        target: Control,
        at: Pos2,
        field: Option<Id>,
    }
    impl Form {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                target: Control::Toggle,
                at: Pos2::ZERO,
                field: None,
            }
        }
        fn frame(
            &mut self,
            source: &GiftMergeSettings,
            rev: u64,
            enabled: bool,
            events: Vec<Event>,
        ) -> Option<GiftGroupEdit> {
            let mut result = None;
            let mut frame = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 430.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let edit = draw(ui, source, rev, true, enabled, |w, r| {
                        if self.target == w {
                            self.at = r.rect.center();
                            self.field = Some(r.id);
                        }
                    });
                    if edit.is_some() {
                        assert!(result.is_none());
                        result = edit;
                    }
                },
            );
            frame.textures_delta.clear();
            result
        }
        fn type_time(&mut self, source: &GiftMergeSettings, rev: u64, i: usize, text: &str) {
            if !source.enabled {
                self.target = Control::Time(i);
                self.field = None;
                assert!(self.frame(source, rev, true, vec![]).is_none());
                assert!(
                    self.field.is_none(),
                    "disabled timing options are initially folded"
                );
                assert!(self.click(source, rev, true, Control::Timings).is_empty());
                for _ in 0..30 {
                    assert!(self.frame(source, rev, true, vec![]).is_none());
                }
            }
            self.field = None;
            self.target = Control::Time(i);
            assert!(self.frame(source, rev, true, vec![]).is_none());
            self.ctx
                .memory_mut(|m| m.request_focus(self.field.unwrap()));
            assert!(
                self.frame(
                    source,
                    rev,
                    true,
                    vec![
                        Event::Key {
                            key: Key::A,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::COMMAND
                        },
                        Event::Text(text.into())
                    ]
                )
                .is_none()
            );
        }
        fn click(
            &mut self,
            source: &GiftMergeSettings,
            rev: u64,
            enabled: bool,
            target: Control,
        ) -> Vec<GiftGroupEdit> {
            self.target = target;
            assert!(self.frame(source, rev, enabled, vec![]).is_none());
            let pos = self.at;
            let mut out = Vec::new();
            for pressed in [true, false] {
                if let Some(edit) = self.frame(
                    source,
                    rev,
                    enabled && out.is_empty(),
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
                    out.push(edit);
                }
            }
            out
        }
    }
    #[tokio::test]
    async fn toggle_and_last_typed_interval_commit_as_one_edit_preserving_other_timings() {
        use danmakuvoice::{OfflinePreview, preview_rule_toggles::RulePanelAction};
        let mut form = Form::new();
        let core = OfflinePreview::open().unwrap();
        let before = core.snapshot_since(None).unwrap();
        let source: GiftMergeSettings =
            serde_json::from_value(before["live_settings"]["gift_merge"].clone()).unwrap();
        let rev = before["config_revision"].as_u64().unwrap();
        form.type_time(&source, rev, 1, "0.4");
        let changes = form.click(&source, rev, true, Control::Toggle);
        let expected = GiftMergeSettings {
            enabled: !source.enabled,
            increment_seconds: 0.4,
            ..source
        };
        assert_eq!(
            changes,
            [GiftGroupEdit {
                revision: rev,
                settings: expected.clone()
            }]
        );
        let result = core
            .edit_rule_panel(RulePanelAction::GiftGroup(
                changes.into_iter().next().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(
            result["live_settings"]["gift_merge"],
            serde_json::json!(expected)
        );
        assert_eq!(result["rules"], before["rules"]);
        let source = GiftMergeSettings {
            increment_seconds: 0.125,
            ..GiftMergeSettings::default()
        };
        let edits = Form::new().click(&source, rev, true, Control::Toggle);
        assert_eq!(
            edits[0].settings.increment_seconds, 0.125,
            "a lake toggle preserves untouched legacy precision"
        );
    }
    #[test]
    fn first_click_selects_seconds_but_a_second_click_can_position_the_caret() {
        let source = GiftMergeSettings::default();
        let mut f = Form::new();
        assert!(f.click(&source, 7, true, Control::Timings).is_empty());
        for _ in 0..24 {
            assert!(f.frame(&source, 7, true, vec![]).is_none());
        }
        let selected = |f: &Form| {
            egui::TextEdit::load_state(&f.ctx, f.field.unwrap())
                .unwrap()
                .cursor
                .char_range()
                .unwrap()
        };
        assert!(f.click(&source, 7, true, Control::Time(2)).is_empty());
        assert_eq!(
            selected(&f).as_sorted_char_range(),
            0usize.into()..1usize.into()
        );
        assert!(
            f.frame(&source, 7, true, vec![Event::Text("18".into())])
                .is_none()
        );
        for _ in 0..40 {
            assert!(f.frame(&source, 7, true, vec![]).is_none());
        }
        assert!(f.click(&source, 7, true, Control::Time(2)).is_empty());
        assert!(selected(&f).is_empty());
        let changes = f.click(&source, 7, true, Control::Toggle);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].settings.maximum_seconds, 18.);
    }

    #[test]
    fn timing_validation_stale_commands_and_provisional_ime_never_persist() {
        let source = GiftMergeSettings::default();
        for bad in [
            "",
            "-1",
            "NaN",
            "0.05",
            "61",
            "0.1",
            "0.10000000000000000000000000000000000000000000000000000no",
        ] {
            let mut f = Form::new();
            f.type_time(&source, 7, 2, bad);
            assert!(f.click(&source, 7, true, Control::Save).is_empty());
        }
        for (rev, enabled) in [(8, true), (7, false)] {
            let mut f = Form::new();
            f.type_time(&source, 7, 2, "3");
            assert!(f.click(&source, rev, enabled, Control::Save).is_empty());
        }
        for newline in ["\r", "\n"] {
            let mut f = Form::new();
            f.type_time(&source, 7, 2, "3");
            for e in [
                ImeEvent::Preedit {
                    text: "0".into(),
                    active_range_chars: None,
                },
                ImeEvent::Commit(newline.into()),
            ] {
                assert!(f.frame(&source, 7, true, vec![Event::Ime(e)]).is_none());
            }
            assert!(f.click(&source, 7, true, Control::Save).is_empty());
            assert!(f.click(&source, 7, true, Control::Toggle).is_empty());
            assert!(f.click(&source, 7, true, Control::Reload).is_empty());
        }
    }
}
