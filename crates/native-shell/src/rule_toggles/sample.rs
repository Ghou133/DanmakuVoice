use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_rule_toggles::{
    RuleTemplate,
    sample::{RuleSampleRequest, RuleSampleResult, SamplePart},
};
use eframe::egui::{self, Response, Ui};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Kind(RuleTemplate),
    Run,
    Result,
}
pub(super) fn draw(
    ui: &mut Ui,
    result: Option<&RuleSampleResult>,
    revision: u64,
    english: bool,
    enabled: bool,
    mut witness: impl FnMut(Control, &Response),
) -> Option<RuleSampleRequest> {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    settings_ui::hint(
        ui,
        tr(
            "用示例消息检查已保存的规则，预览不会发声。",
            "Preview saved rules with a sample. No audio will play.",
        ),
    );
    let id = ui.make_persistent_id("rule-sample-kind");
    let mut kind = ui
        .data(|d| d.get_temp::<RuleTemplate>(id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(7., 5.);
        ui.spacing_mut().item_spacing.x = 3.;
        for (k, zh, en) in [
            (RuleTemplate::Chat, "弹幕", "Chat"),
            (RuleTemplate::Gift, "礼物", "Gift"),
            (RuleTemplate::SuperChat, "醒目留言", "Super Chat"),
            (RuleTemplate::Guard, "大航海", "Membership"),
            (RuleTemplate::Entry, "观众进场", "Room entry"),
        ] {
            let r = ui.selectable_value(&mut kind, k, tr(zh, en));
            witness(Control::Kind(k), &r);
        }
    });
    ui.data_mut(|d| d.insert_temp(id, kind));
    let request = RuleSampleRequest { kind, revision };
    let e = request.event();
    let details = match kind {
        RuleTemplate::Chat => e.message,
        RuleTemplate::Gift => format!("{} × {} · ¥{}", e.gift_name, e.quantity, e.price_yuan),
        RuleTemplate::SuperChat => format!("¥{} · {}", e.price_yuan, e.message),
        RuleTemplate::Guard => e.guard_name,
        RuleTemplate::Entry => tr("进入直播间", "entered the room").into(),
    };
    ui.add_space(3.);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(&e.user_name).color(ink.rose).size(13.5));
        ui.label(egui::RichText::new(details).color(ink.text).size(14.5));
    });
    let run = ui.add_enabled(
        enabled,
        ink.primary(tr("检查已保存规则", "Check saved rules")),
    );
    witness(Control::Run, &run);
    if let Some(p) = result.filter(|p| p.request == request) {
        let boundary = ui.separator();
        witness(Control::Result, &boundary);
        if let Some(reason) = &p.filtered {
            ui.label(
                egui::RichText::new(tr("这条消息不会播报", "This message is filtered"))
                    .color(ink.rose),
            );
            settings_ui::hint(ui, reason);
        } else {
            ui.label(
                egui::RichText::new(tr("预计播报文字", "Rendered text"))
                    .size(12.5)
                    .color(ink.live),
            );
            ui.label(
                egui::RichText::new(if p.text.is_empty() {
                    tr("没有可播报的文字", "No announcement text")
                } else {
                    &p.text
                })
                .size(15.),
            );
            settings_ui::hint(
                ui,
                &format!(
                    "{} · {}",
                    tr("声音", "Voice"),
                    p.voice_name
                        .as_deref()
                        .unwrap_or(tr("未指定默认声音", "No default voice"))
                ),
            );
            if p.pending_legacy_binding {
                ui.weak(tr(
                    "同名旧绑定待确认，尚未使用。",
                    "A legacy name-only binding is unconfirmed and was not used.",
                ));
            }
            egui::CollapsingHeader::new(format!(
                "{} ({})",
                tr("播报顺序", "Planned parts"),
                p.parts.len()
            ))
            .id_salt("rule-sample-parts")
            .show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(96.).show_rows(
                    ui,
                    ui.text_style_height(&egui::TextStyle::Body),
                    p.parts.len(),
                    |ui, range| {
                        for i in range {
                            let (label, value) = match &p.parts[i] {
                                SamplePart::Text(t) => (tr("文字", "Text"), t),
                                SamplePart::Sound(t) => (tr("音效", "Sound trigger"), t),
                            };
                            ui.add(
                                egui::Label::new(format!("{} · {}: {}", i + 1, label, value))
                                    .truncate(),
                            )
                            .on_hover_text(value);
                        }
                    },
                );
            });
        }
    }
    ui.add_space(8.);
    run.clicked().then_some(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
    #[test]
    fn only_matching_saved_results_render_and_only_an_explicit_click_runs_a_sample() {
        let ctx = Context::default();
        let mut pos = Pos2::ZERO;
        let p = RuleSampleResult {
            request: RuleSampleRequest {
                revision: 5,
                kind: RuleTemplate::Gift,
            },
            text: "fixture".into(),
            parts: vec![],
            filtered: None,
            voice_name: None,
            pending_legacy_binding: false,
        };
        let mut frame = |rev: u64, enabled: bool, target: Control, click: Option<bool>| {
            let mut events = vec![];
            if let Some(pressed) = click {
                events.push(Event::PointerMoved(pos));
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut out = None;
            let mut seen = false;
            let mut frame = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 500.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let action = draw(ui, Some(&p), rev, true, enabled, |w, r| {
                        if w == target {
                            pos = r.rect.center();
                        }
                        if w == Control::Result {
                            seen = true;
                        }
                    });
                    if action.is_some() {
                        assert!(out.is_none());
                        out = action;
                    }
                },
            );
            frame.textures_delta.clear();
            (out, seen)
        };
        let gift = Control::Kind(RuleTemplate::Gift);
        assert_eq!(frame(5, true, gift, None), (None, false));
        assert_eq!(frame(5, true, gift, Some(true)).0, None);
        assert_eq!(frame(5, true, gift, Some(false)), (None, true));
        assert_eq!(frame(6, true, Control::Run, None), (None, false));
        frame(6, false, Control::Run, Some(true));
        assert_eq!(frame(6, false, Control::Run, Some(false)).0, None);
        frame(6, true, Control::Run, None);
        frame(6, true, Control::Run, Some(true));
        assert_eq!(
            frame(6, true, Control::Run, Some(false)),
            (
                Some(RuleSampleRequest {
                    revision: 6,
                    kind: RuleTemplate::Gift
                }),
                false
            )
        );
    }
}
