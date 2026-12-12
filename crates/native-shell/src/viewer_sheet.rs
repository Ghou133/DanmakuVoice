//! The viewer sheet shares the settings ink and input sizes. Its choices
//! belong to the sender named in the fixed header, never to the global dock.
use crate::settings_ui::{Ink, line};
use eframe::egui::{self, Color32, FontId, Rect, Response, Sense, Stroke, Ui, vec2};

pub(crate) fn identity(ui: &mut Ui, name: &str, uid: Option<u64>, english: bool) {
    let ink = Ink::new(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.), Sense::hover());
    let c = r.left_center() + vec2(28., 0.);
    let p = ui.painter();
    let tone = crate::history::avatar_fallback_color(uid, name);
    p.circle_filled(c, 27., tone.gamma_multiply(0.085));
    p.circle_stroke(c, 26.5, Stroke::new(1., ink.accent.gamma_multiply(0.52)));
    danmaku_native_scene::fallback_avatar(p, c, 21.5, tone, 1.);
    for (offset, radius, color) in [
        (vec2(21., -16.), 3.2, ink.rose),
        (vec2(-22., 15.), 2.1, ink.live),
        (vec2(26., -23.), 1.3, ink.accent),
    ] {
        p.circle_filled(c + offset, radius, color);
    }
    let name_start = r.left_top() + vec2(70., 6.);
    let title = Rect::from_min_size(name_start, vec2((r.width() - 72.).max(1.), 29.));
    let name = if name.trim().is_empty() {
        if english { "Viewer" } else { "观众" }
    } else {
        name
    };
    let show = |rect: Rect, text: &str, font: FontId, color: Color32, key: &str| {
        let bounds = line(
            ui.painter(),
            rect.left_center(),
            rect.width(),
            text,
            font,
            color,
        );
        let row = ui.interact(rect, ui.id().with(key), Sense::hover());
        row.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
        if bounds.width() >= rect.width() - 4. {
            row.on_hover_text(text);
        }
    };
    show(
        title,
        name,
        FontId::proportional(20.),
        ink.text,
        "viewer-name",
    );
    let id = uid.filter(|n| *n > 0).map_or_else(
        || {
            if english {
                "By name · shared with namesakes"
            } else {
                "按名字匹配 · 同名观众共享"
            }
            .to_owned()
        },
        |n| format!("UID {n}"),
    );
    let sub = Rect::from_min_size(name_start + vec2(0., 29.), vec2(title.width(), 21.));
    show(
        sub,
        &id,
        FontId::proportional(12.5),
        ink.secondary,
        "viewer-id",
    );
}

pub(crate) fn heading(ui: &mut Ui, label: &str, detail: &str, color: Color32) {
    let ink = Ink::new(ui);
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
    if !detail.is_empty() {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(detail));
    }
    let p = ui.painter();
    let width = if detail.is_empty() {
        r.width()
    } else {
        r.width() * 0.55
    };
    let title = line(
        p,
        r.left_center(),
        width,
        label,
        FontId::proportional(14.),
        ink.text,
    );
    if !detail.is_empty() {
        let max = (r.right() - title.right() - 12.).max(1.);
        let text = p.layout_no_wrap(detail.into(), FontId::proportional(12.), color);
        let width = text.size().x.min(max);
        line(
            p,
            r.right_center() - vec2(width, 0.),
            width + 0.5,
            detail,
            FontId::proportional(12.),
            color,
        );
    }
}

pub(crate) fn voice_row(
    ui: &mut Ui,
    label: &str,
    service: Option<&str>,
    selected: bool,
    ready: bool,
) -> Response {
    let width = ui.available_width();
    let ink = Ink::new(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 42.), Sense::click());
    let enabled = ready && ui.is_enabled();
    r.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            enabled,
            selected,
            service.map_or_else(|| label.to_owned(), |service| format!("{label} {service}")),
        )
    });
    let duration = ui.style().animation_time;
    let current = ui
        .ctx()
        .animate_bool_with_time(r.id.with("voice-selected"), selected, duration);
    let hover =
        ui.ctx()
            .animate_bool_with_time(r.id.with("voice-hover"), enabled && r.hovered(), duration);
    // The bridge briefly locks writes during automatic saves. Keep the
    // current keyboard focus and the contrast of the selected row steady.
    let p = ui.painter().clone();
    if current + hover > 0. {
        p.rect_filled(
            rect,
            11.,
            ink.accent.gamma_multiply(0.105 * current + 0.06 * hover),
        );
    }
    ink.focus(ui, rect, &r);
    let dot = rect.left_center() + vec2(16., 0.);
    let edge = ink
        .quiet
        .gamma_multiply(0.7)
        .lerp_to_gamma(ink.accent, current);
    p.circle_stroke(dot, 6.5, Stroke::new(1.3, edge));
    if current > 0. {
        p.circle_filled(dot, 3.5 * current, ink.accent.gamma_multiply(current));
    }
    let mut right = rect.right() - 12.;
    if let Some(service) = service {
        let service = p.layout_no_wrap(service.into(), FontId::proportional(12.), ink.secondary);
        let size = service.size();
        if size.x + 122. < width {
            p.galley(
                rect.right_center() - vec2(size.x + 12., size.y * 0.5),
                service,
                ink.secondary,
            );
            right -= size.x + 12.;
        }
    }
    line(
        &p,
        rect.left_center() + vec2(33., 0.),
        right - rect.left() - 33.,
        label,
        FontId::proportional(14.),
        ink.text.lerp_to_gamma(ink.accent, current),
    );
    if enabled {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum VoiceAction {
    Play,
    Cancel,
    Manage,
}

pub(crate) fn actions(
    ui: &mut Ui,
    english: bool,
    ready: bool,
    playing: bool,
) -> Option<VoiceAction> {
    let ink = Ink::new(ui);
    let tr = |zh, en| if english { en } else { zh };
    let mut clicked = None;
    let gap = 10.;
    let width = (ui.available_width() - gap) * 0.5;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let first = if playing {
        VoiceAction::Cancel
    } else {
        VoiceAction::Play
    };
    for (action, label) in [
        (
            first,
            if playing {
                tr("取消试听", "Cancel preview")
            } else {
                tr("试听称呼", "Preview name")
            },
        ),
        (VoiceAction::Manage, tr("管理声音", "Manage voices")),
    ] {
        let manage = action == VoiceAction::Manage;
        let enabled = (ready || action == VoiceAction::Cancel) && ui.is_enabled();
        let rect = Rect::from_min_size(
            row.min + vec2(if manage { width + gap } else { 0. }, 0.),
            vec2(width, row.height()),
        );
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.id().with(("viewer-voice-action", manage)), sense);
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        let active = enabled && (response.hovered() || response.has_focus());
        let t = ui.ctx().animate_bool_with_time(
            response.id.with("hover"),
            active,
            ui.style().animation_time,
        );
        let mut p = ui.painter().clone();
        if !enabled {
            p.multiply_opacity(0.55);
        }
        let color = if manage {
            ink.secondary.lerp_to_gamma(ink.accent, t)
        } else {
            ink.on_accent
        };
        let text = p.layout_no_wrap(label.to_owned(), FontId::proportional(13.5), color);
        let w = text.size().x;
        let offset = (rect.width() - w - 19.) * 0.5;
        if manage {
            if t > 0. {
                p.rect_filled(rect, 18., ink.wash.gamma_multiply(t));
            }
            crate::settings_ui::chevron(
                &p,
                rect.right_center() - vec2(offset + 3. - t * 2., 0.),
                color,
            );
        } else {
            let fill = if playing {
                ink.rose
            } else {
                ink.accent.lerp_to_gamma(ink.rose, t * 0.5)
            };
            p.rect_filled(rect, 18., fill);
            let c = rect.left_center() + vec2(offset + 5., 0.);
            if playing {
                p.rect_filled(Rect::from_center_size(c, vec2(10., 10.)), 2., color);
            } else {
                p.add(egui::Shape::convex_polygon(
                    vec![c + vec2(-4., -6.), c + vec2(6., 0.), c + vec2(-4., 6.)],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        if response.has_focus() {
            p.rect_stroke(
                rect.expand(2.),
                20.,
                Stroke::new(1.2, ink.accent),
                egui::StrokeKind::Outside,
            );
        }
        p.galley(
            rect.left_center() + vec2(offset + if manage { 0. } else { 19. }, -text.size().y / 2.),
            text,
            color,
        );
        if enabled
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            clicked = Some(action);
        }
    }
    clicked
}
