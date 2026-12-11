use super::{Page, button};
use crate::{
    bridge::View,
    settings_ui::{Ink, chevron, line},
    version_row::VersionRow,
};
use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2,
};

/// The six drawings use the same 24-point grid. A small rose detail marks
/// the subject of each drawing, independent of the current on/off state.
fn icon(p: &Painter, c: Pos2, page: Page, ink: Ink, accent: Color32) {
    let at = |x, y| c + vec2(x, y);
    let stroke = Stroke::new(1.35, accent);
    let shine = Stroke::new(1.45, ink.rose);
    let segment = |x, y, u, v| p.line_segment([at(x, y), at(u, v)], stroke);
    let rect = |x, y, w, h| Rect::from_min_size(at(x, y), vec2(w, h));
    match page {
        Page::Room => {
            // Small moon just above its reflection.
            let arc = (0..=22)
                .map(|i| {
                    let a = std::f32::consts::PI * (0.86 + i as f32 * 1.28 / 22.);
                    at(-1. + 7. * a.cos(), -2.5 + 7. * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(arc, stroke));
            segment(-11., 2., 9., 2.);
            segment(-7., 5.5, 5., 5.5);
            segment(-3., 9., 1., 9.);
            p.circle_filled(at(9., -8.), 1.6, ink.rose);
        }
        Page::Advanced => {
            for (y, knob) in [(-7., -3.), (0., 4.), (7., -2.)] {
                segment(-10., y, knob - 2.7, y);
                segment(knob + 2.7, y, 10., y);
                p.circle_stroke(at(knob, y), 2.45, if y == 0. { shine } else { stroke });
            }
        }
        Page::Voices => {
            for (i, h) in [2., 5.5, 9.5, 4., 7., 2.].into_iter().enumerate() {
                p.line_segment(
                    [at(i as f32 * 4. - 10., -h), at(i as f32 * 4. - 10., h)],
                    if i == 2 { shine } else { stroke },
                );
            }
        }
        Page::Readings => {
            for sign in [-1., 1.] {
                p.add(egui::Shape::line(
                    vec![
                        at(0., -6.),
                        at(5. * sign, -8.),
                        at(10. * sign, -8.),
                        at(10. * sign, 7.),
                        at(5. * sign, 7.),
                        at(0., 9.),
                    ],
                    stroke,
                ));
            }
            segment(0., -6., 0., 9.);
            p.line_segment([at(5.8, -8.), at(5.8, -1.)], shine);
        }
        Page::Obs => {
            p.rect_stroke(
                rect(-10., -8., 20., 16.),
                3.,
                stroke,
                egui::StrokeKind::Middle,
            );
            segment(-6., -3., 0., -3.);
            segment(-6., 1., 4., 1.);
            p.line_segment([at(-6., 4.), at(-2., 4.)], shine);
        }
        Page::General => {
            p.circle_stroke(c, 7.6, stroke);
            p.circle_stroke(c, 2.85, shine);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let dir = vec2(a.cos(), a.sin());
                p.line_segment([c + dir * 8., c + dir * 10.6], stroke);
            }
        }
        _ => {}
    }
}

pub(super) fn show(
    ui: &mut Ui,
    view: &View,
    output: bool,
    receiving: bool,
    version: &mut VersionRow,
    height: f32,
) -> Option<Page> {
    let english = view.english;
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let name = view
        .onboarding
        .account_name
        .as_deref()
        .filter(|s| !s.is_empty());
    let room = if let Some(n) = view.onboarding.room_number() {
        format!("{} · {n}", name.unwrap_or(tr("当前房间", "Room")))
    } else if let Some(name) = name {
        format!("{name} · {}", tr("选择房间", "Choose room"))
    } else {
        tr(
            "登录账号、切换房间与开播",
            "Sign in, change rooms and go live",
        )
        .into()
    };
    let voice = view.voices.current_name();
    let voice_state = match (view.speech, view.muted, voice) {
        (false, _, _) => tr("播报已关", "Speech off").to_owned(),
        (_, true, _) => tr("静音", "Muted").to_owned(),
        (_, _, None) => tr("未添加", "None yet").to_owned(),
        (_, _, Some(_)) => format!("{}%", view.volume),
    };
    let voice_detail = voice
        .map(|v| format!("{}  {v}", tr("默认", "Default")))
        .unwrap_or_else(|| tr("添加声音、试听与设为默认", "Add, preview and set a default").into());
    let gifts = view.rule_toggles.gift_summary(english);
    let obs = match (view.overlay.obs_connected, english) {
        (true, false) => "OBS 已连接 · 昵称与画面预览",
        (true, true) => "OBS connected · Names and layout",
        (false, false) => "透明窗、昵称、预览与 OBS 连接",
        (false, true) => "Capture window, names and connection",
    };
    let count = view.readings.count();
    let total = if count == 0 {
        String::new()
    } else if english {
        format!("{count} saved")
    } else {
        format!("{count} 条")
    };
    let room_status = if receiving {
        tr("接收中", "Receiving")
    } else if view.onboarding.account_uid().is_some() {
        tr("未连接", "Offline")
    } else {
        tr("未登录", "Signed out")
    };
    let output_status = if output {
        tr("透明窗已开", "Window on")
    } else {
        tr("透明窗已关", "Window off")
    };
    let rows = [
        (
            Page::Room,
            room.as_str(),
            room_status,
            if receiving { ink.live } else { ink.quiet },
        ),
        (
            Page::Advanced,
            tr(
                "消息筛选、模板、连送与关键词音效",
                "Filters, templates, gift combos and sounds",
            ),
            gifts.as_str(),
            ink.accent,
        ),
        (
            Page::Voices,
            voice_detail.as_str(),
            voice_state.as_str(),
            if voice.is_some() {
                ink.accent
            } else {
                ink.quiet
            },
        ),
        (
            Page::Readings,
            tr(
                "观众专属声音、名字、词与表情",
                "Viewer voices, names, words and emotes",
            ),
            total.as_str(),
            ink.quiet,
        ),
        (
            Page::Obs,
            obs,
            output_status,
            if output { ink.live } else { ink.quiet },
        ),
        (
            Page::General,
            tr(
                "语言、外观、备份与档案、诊断",
                "Language, theme, backup, profile and help",
            ),
            "",
            ink.quiet,
        ),
    ];
    ui.spacing_mut().item_spacing.y = 0.;
    let h = ((height - 58.) / 6.).clamp(63., 98.);
    let width = ui.available_width();
    let mut dest = None;
    for (index, (page, detail, status, status_color)) in rows.into_iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let title = page.labels(english).0;
        let response = button(ui, r, title, page);
        response.ctx.accesskit_node_builder(response.id, |node| {
            node.set_description(format!("{detail}  {status}"))
        });
        let active = response.hovered() || response.has_focus();
        let t = ui.ctx().animate_bool_with_time(
            response.id.with("glint"),
            active,
            ui.style().animation_time,
        );
        let p = ui.painter();
        if t > 0. {
            p.rect_filled(r.shrink2(vec2(0., 2.)), 12., ink.wash.gamma_multiply(t));
        }
        ink.focus(ui, r, &response);
        let center = r.left_center() + vec2(18., 0.);
        icon(
            p,
            center,
            page,
            ink,
            ink.secondary.lerp_to_gamma(ink.accent, 0.62 + 0.38 * t),
        );
        let left = r.left_center() + vec2(46. + 2. * t, 0.);
        let right = r.right() - 24.;
        let baseline = left.y - 11.5;
        let title_box = line(
            p,
            pos2(left.x, baseline),
            right - left.x,
            title,
            FontId::proportional(15.5),
            ink.text,
        );
        let detail_box = line(
            p,
            left + vec2(0., 12.),
            right - left.x,
            detail,
            FontId::proportional(12.5),
            ink.secondary,
        );
        if !status.is_empty() {
            let galley = p.layout_no_wrap(status.into(), FontId::proportional(12.5), status_color);
            if right - galley.size().x > title_box.right() + 8. {
                let rect = Align2::RIGHT_CENTER.anchor_size(pos2(right, baseline), galley.size());
                p.galley(rect.min, galley, status_color);
            }
        }
        chevron(
            p,
            r.right_center() - vec2(8. - t * 2., 0.),
            ink.quiet.lerp_to_gamma(ink.accent, t),
        );
        if index < 5 {
            p.hline(
                r.left() + 46. ..=r.right() - 6.,
                r.bottom(),
                Stroke::new(1., ink.line),
            );
        }
        if response.clicked() {
            dest = Some(page);
        }
        if detail_box.right() > right - 6. || detail.chars().count() > 34 {
            response.on_hover_text(detail);
        }
    }
    ui.add_space((height - h * 6. - 41.).max(10.));
    version.show(ui, &view.about, english, false);
    dest
}
