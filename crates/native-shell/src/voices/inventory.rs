use super::{Row, Service, VoiceAction};
use crate::settings_ui::{Ink, line};
use danmakuvoice::preview_presets::DefaultPresetEdit;
use danmakuvoice::preview_sounds::LakeAudition;
use eframe::egui::{self, Align2, FontId, Rect, Response, Sense, Stroke, Ui, vec2};

/// Echo the waterline and the reflected voice, with a small pearl at rest.
/// Static geometry, no extra texture, clock or repaint source.
pub(super) fn waveform(ui: &mut Ui, compact: bool) {
    let ink = Ink::new(ui);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 38. } else { 74. }),
        Sense::hover(),
    );
    let p = ui.painter();
    let mid = rect.center();
    let radius = (rect.width() * 0.46).min(164.);
    let unit = radius / 36.;
    let amp = if compact { 14. } else { 22. };
    for n in -35_i32..=35 {
        let f = n as f32 / 36.;
        let phase = (1. - f.abs()).powf(1.25);
        let h = 1.2 + phase * (amp * (f * 11. + 0.2).cos().abs() * (f * 29.).sin().abs() + 3.);
        let x = mid.x + unit * n as f32;
        let color = ink
            .accent
            .lerp_to_gamma(ink.rose, 0.5 + 0.45 * (f * 5.).sin());
        let strength = 0.26 + 0.74 * phase;
        if !compact && n.abs() < 4 {
            continue;
        }
        p.vline(
            x,
            mid.y - h..=mid.y + h,
            Stroke::new(
                if compact { 1.25 } else { 1.6 },
                color.gamma_multiply(strength),
            ),
        );
    }
    if !compact {
        p.circle_stroke(mid, 11.5, Stroke::new(1., ink.rose.gamma_multiply(0.35)));
        p.circle_filled(mid, 7.6, ink.rose);
        p.circle_filled(mid + vec2(-2., -2.5), 2., ink.text.gamma_multiply(0.55));
        for (dx, dy, s) in [(-55., -21., 2.6), (34., 21., 1.8), (84., -13., 1.35)] {
            let c = mid + vec2(dx, dy);
            p.vline(c.x, c.y - s..=c.y + s, Stroke::new(1., ink.accent));
            p.hline(c.x - s..=c.x + s, c.y, Stroke::new(1., ink.accent));
        }
    }
}

pub(super) fn empty(
    ui: &mut Ui,
    english: bool,
    enabled: bool,
    first_setup: bool,
) -> Option<VoiceAction> {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let compact = ui.ctx().content_rect().height() < 620.;
    ui.add_space(if !first_setup {
        0.
    } else if compact {
        19.
    } else {
        48.
    });
    waveform(ui, !first_setup);
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new(tr("挑选第一个声音", "Choose your first voice"))
                .font(crate::settings_ui::section_font(ui, 21.))
                .color(ink.text),
        );
        ui.label(
            egui::RichText::new(tr(
                "从在线音库挑选，或用录音制作。",
                "Connect online or use a local recording.",
            ))
            .size(13.)
            .color(ink.secondary),
        );
    });
    ui.add_space(if compact { 8. } else { 16. });
    let size = vec2(
        (ui.available_width() - ui.spacing().item_spacing.x) * 0.5,
        36.,
    );
    ui.horizontal(|ui| {
        if ui
            .add_enabled_ui(enabled, |ui| {
                ui.add_sized(size, ink.primary(tr("选择声音服务", "Choose a service")))
            })
            .inner
            .clicked()
        {
            action = Some(VoiceAction::Add);
        }
        let tone = egui::Button::new(
            egui::RichText::new(tr("测试扬声器", "Test speakers")).color(ink.secondary),
        )
        .corner_radius(18.)
        .stroke(egui::Stroke::new(1., ink.accent.gamma_multiply(0.32)))
        .fill(egui::Color32::TRANSPARENT);
        if ui
            .add_enabled_ui(enabled, |ui| ui.add_sized(size, tone))
            .inner
            .on_hover_text(tr(
                "仅检查输出音量，不使用语音服务",
                "Check output volume without a voice service",
            ))
            .clicked()
        {
            action = Some(VoiceAction::Audition(LakeAudition::Tone));
        }
    });
    ui.add_space(if !first_setup {
        2.
    } else if compact {
        16.
    } else {
        48.
    });
    ui.separator();
    action
}

pub(super) fn service_heading(ui: &mut Ui, label: &str) {
    let ink = Ink::new(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
    let p = ui.painter();
    let end = p.text(
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        crate::settings_ui::section_font(ui, 16.),
        ink.text,
    );
    p.hline(
        end.right() + 12. ..=r.right(),
        r.center().y,
        Stroke::new(1., ink.line),
    );
}

/// The name edits the preset. Preview and default selection always have
/// independent, stable targets, including two voices sharing the same name.
pub(super) fn row(
    ui: &mut Ui,
    row: &Row,
    english: bool,
    enabled: bool,
    revision: u64,
    witness: &mut impl FnMut(&str, &Response),
) -> Option<VoiceAction> {
    let tr = |zh, en| if english { en } else { zh };
    let mut action = None;
    let ink = Ink::new(ui);
    let width = ui.available_width();
    let reference = row.service == Service::Dots || row.model_reference;
    let (rect, _) = ui.allocate_exact_size(
        vec2(width, if reference { 64. } else { 58. }),
        Sense::hover(),
    );
    let width = if english { 108. } else { 84. };
    let select =
        Rect::from_center_size(rect.right_center() - vec2(width / 2., 0.), vec2(width, 34.));
    let play = Rect::from_center_size(rect.left_center() + vec2(20., 0.), vec2(40., 44.));
    let title_rect = Rect::from_min_max(
        rect.min + vec2(44., 1.),
        egui::pos2(
            select.left() - 6.,
            if reference {
                rect.center().y
            } else {
                rect.bottom() - 1.
            },
        ),
    );
    let editing = row.fields.is_some();
    let name = ui.interact(
        title_rect,
        ui.id().with("edit"),
        if editing && enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if editing {
        name.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &row.name)
        });
        ink.focus(ui, title_rect, &name);
        if name.clicked() && enabled {
            action = Some(VoiceAction::Edit(row.id.clone()));
        }
    }
    let color = if name.hovered() && editing {
        ink.accent
    } else {
        ink.text
    };
    let left = rect.left_center() + vec2(48., 0.);
    let title = line(
        ui.painter(),
        left - vec2(0., if reference { 12. } else { 10. }),
        title_rect.width() - if editing { 20. } else { 5. },
        &row.name,
        FontId::proportional(14.5),
        color,
    );
    let service = row.service.label(english);
    if reference {
        let label = tr("参考录音", "Reference audio");
        let target = title_rect.translate(vec2(0., title_rect.height()));
        let r = ui.interact(
            target,
            ui.id().with("reference"),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        r.ctx.accesskit_node_builder(r.id, |n| {
            n.set_description(format!("{} · {}", row.name, service))
        });
        let p = ui.painter();
        let font = FontId::proportional(12.);
        let prefix = format!("{service}  ·  ");
        let width = |s: &str| {
            p.layout_no_wrap(s.to_owned(), font.clone(), ink.text)
                .size()
                .x
        };
        let mut pos = left + vec2(0., 12.);
        if width(&prefix) + width(label) + 3. <= target.width() {
            let right = line(p, pos, target.width(), &prefix, font.clone(), ink.quiet);
            pos.x = right.right();
        }
        line(
            p,
            pos,
            target.right() - pos.x,
            label,
            font,
            if enabled { ink.accent } else { ink.quiet },
        );
        ink.focus(ui, target, &r);
        if enabled && r.clicked() {
            action = Some(if row.model_reference {
                VoiceAction::ModelReference(row.id.clone())
            } else {
                VoiceAction::Reference(row.id.clone())
            });
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{} · {} · {label}", row.name, service));
    } else {
        line(
            ui.painter(),
            left + vec2(0., 10.),
            title_rect.width() - 5.,
            service,
            FontId::proportional(12.),
            ink.quiet,
        );
    }
    let name = if editing {
        let at = title.right_center() + vec2(10., 0.);
        let pen = if name.hovered() || name.has_focus() {
            ink.rose
        } else {
            ink.quiet
        };
        let p = ui.painter();
        p.line_segment(
            [at + vec2(-3., 3.), at + vec2(3., -3.)],
            Stroke::new(2.3, pen),
        );
        p.line_segment(
            [at + vec2(4., -4.), at + vec2(5., -5.)],
            Stroke::new(2.3, pen),
        );
        p.circle_filled(at + vec2(-4.5, 4.5), 0.9, pen);
        name.ctx.accesskit_node_builder(name.id, |n| {
            n.set_description(tr("修改名称、语速和音量", "Edit name, speed and volume"))
        });
        name.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        name
    };
    let help = if editing {
        tr("\n修改名称、语速和音量", "\nEdit name, speed and volume")
    } else {
        ""
    };
    name.on_hover_text(format!("{}\n{}{help}", row.name, row.status.text(english)));
    ui.add_enabled_ui(enabled, |ui| {
        let preview = super::picker::preview_button(ui, play, tr("试听", "Preview"), enabled);
        preview
            .ctx
            .accesskit_node_builder(preview.id, |n| n.set_description(row.name.clone()));
        if preview.clicked() {
            action = Some(VoiceAction::Audition(LakeAudition::Preset(row.id.clone())));
        }
        if row.selected {
            ui.painter().text(
                select.center(),
                Align2::CENTER_CENTER,
                tr("当前默认", "Default"),
                FontId::proportional(13.),
                ink.live,
            );
        } else {
            let choice = ui.place(
                select,
                egui::Button::new(tr("设为默认", "Set as default")).corner_radius(16.),
            );
            witness(&row.id, &choice);
            if choice.clicked() {
                action = Some(VoiceAction::Default(DefaultPresetEdit {
                    revision,
                    id: row.id.clone(),
                }));
            }
        }
    });
    action
}

/// Single action per row, with an optional right-aligned secondary link.
/// The visible name and action share one keyboard and accessibility target.
pub(super) fn service_action(
    ui: &mut Ui,
    enabled: bool,
    name: &str,
    action: &str,
    label: &str,
) -> Response {
    let ink = Ink::new(ui);
    let height = if ui.ctx().content_rect().height() <= 600. {
        32.
    } else {
        41.
    };
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let p = ui.painter();
        if r.hovered() {
            p.rect_filled(rect, 10., ink.wash);
        }
        ink.focus(ui, rect, &r);
        let a = p.text(
            rect.right_center() - vec2(24., 0.),
            Align2::RIGHT_CENTER,
            action,
            FontId::proportional(13.),
            ink.accent,
        );
        line(
            p,
            rect.left_center() + vec2(5., 0.),
            a.left() - rect.left() - 12.,
            name,
            FontId::proportional(14.5),
            ink.text,
        );
        crate::settings_ui::chevron(p, rect.right_center() - vec2(8., 0.), ink.quiet);
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}
