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

fn lead(ui: &Ui, r: Rect, page: Page, detail: &str, english: bool, live: bool) -> bool {
    let ink = Ink::new(ui);
    let title = page.labels(english).0;
    let response = button(ui, r, title, page);
    response
        .ctx
        .accesskit_node_builder(response.id, |n| n.set_description(detail));
    let on = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        ui.style().animation_time,
    );
    let p = ui.painter();
    let compact = r.height() < 90.;
    if on > 0. {
        p.rect_filled(r.shrink2(vec2(3., 2.)), 13., ink.wash.gamma_multiply(on));
    }
    ink.focus(ui, r.shrink2(vec2(3., 2.)), &response);
    let color = ink.secondary.lerp_to_gamma(ink.accent, 0.78 + 0.22 * on);
    let center = r.center() + vec2(0., -r.height() * 0.246 - 1.8 * on);
    if page == Page::Voices {
        for (i, h) in [2., 5., 3., 8., 11.5, 6., 9., 4., 6., 3., 1.6]
            .into_iter()
            .enumerate()
        {
            let x = center.x + (i as f32 - 5.) * 3.6;
            let amp = h * (0.88 + 0.18 * on * (i as f32 * 4.4).cos());
            let ink = color.lerp_to_gamma(ink.rose, ((i as f32 - 1.) * 0.31).sin().max(0.));
            p.line_segment(
                [pos2(x, center.y - amp), pos2(x, center.y + amp)],
                (1.7, ink),
            );
        }
    } else {
        let mut curve = Vec::new();
        for i in 0..=40 {
            let a = std::f32::consts::PI * i as f32 / 40.;
            curve.push(center + vec2(10. * a.cos(), 2. - 10. * a.sin() - on * 1.4));
        }
        p.add(egui::Shape::line(curve, Stroke::new(1.55, color)));
        for (y, x) in [(2., 16.), (5.5, 9.), (9., 4.)] {
            p.hline(
                center.x - x..=center.x + x,
                center.y + y,
                Stroke::new(1.35, color),
            );
        }
        p.circle_filled(
            center + vec2(13., -7. - on * 2.),
            2.,
            if live { ink.live } else { ink.rose },
        );
    }
    let title_at = r.center() + vec2(0., if compact { 5. } else { 6. });
    let name = p.text(
        title_at,
        Align2::CENTER_CENTER,
        title,
        FontId::new(17., egui::FontFamily::Name(crate::fonts::BOLD.into())),
        ink.text,
    );
    if on > 0. {
        chevron(
            p,
            name.right_center() + vec2(11. + on * 2., 0.),
            ink.accent.gamma_multiply(on),
        );
    }
    let tone = if live { ink.live } else { ink.secondary };
    let mut job = egui::text::LayoutJob::simple_singleline(
        detail.to_owned(),
        FontId::proportional(12.5),
        tone,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 14.);
    let galley = p.layout_job(job);
    let center = r.center() + vec2(0., if compact { 25. } else { 30. });
    let at = Align2::CENTER_CENTER.anchor_size(center, galley.size());
    let elided = galley.elided;
    p.galley(at.min, galley, tone);
    let clicked = response.clicked();
    if elided {
        response.on_hover_text(detail);
    }
    clicked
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
        let status = if receiving {
            tr("接收中", "Connected")
        } else {
            tr("未连接", "Offline")
        };
        format!("{status} · {n}")
    } else if let Some(name) = name {
        format!("{name} · {}", tr("选择房间", "Choose room"))
    } else {
        tr("登录或切换房间", "Sign in or switch rooms").into()
    };
    let voice = view.voices.current_name();
    let voice_detail = match (view.speech, view.muted, voice) {
        (false, _, _) => tr("播报已关", "Speech off").into(),
        (_, true, _) => tr("已静音", "Muted").into(),
        (_, _, None) => tr("试听与添加", "Preview & add").into(),
        (_, _, Some(name)) => format!("{} · {name}", tr("默认", "Default")),
    };
    use danmakuvoice::preview_obs::OverlayNames;
    let names = match view.overlay.settings.names {
        OverlayNames::None => tr("昵称已隐藏", "Names hidden"),
        OverlayNames::All => tr("显示全部昵称", "All names"),
        OverlayNames::Special => tr("仅特殊消息显示昵称", "Names on special messages"),
    };
    let count = view.readings.count();
    let total = if count == 0 {
        String::new()
    } else if english {
        format!("{count} saved")
    } else {
        format!("{count} 条")
    };
    let output_status = if output {
        tr("透明窗已开", "Window on")
    } else {
        tr("透明窗已关", "Window off")
    };
    let obs = format!("{output_status}  ·  {names}");
    let rows = [
        (
            Page::Readings,
            tr(
                "专属声音  ·  人名读音  ·  词典",
                "Viewer voices, names and dictionary",
            ),
            total.as_str(),
            ink.quiet,
        ),
        (
            Page::Obs,
            &obs,
            if view.overlay.obs_connected {
                tr("OBS 已连接", "OBS connected")
            } else {
                ""
            },
            ink.live,
        ),
        (
            Page::Advanced,
            tr(
                "礼物筛选  ·  模板  ·  关键词音效",
                "Gift filters, templates and sounds",
            ),
            "",
            ink.quiet,
        ),
        (
            Page::General,
            tr(
                "外观  ·  音量  ·  备份与档案",
                "Theme, volume, backup and profile",
            ),
            "",
            ink.quiet,
        ),
    ];
    ui.spacing_mut().item_spacing.y = 0.;
    let extra = super::tide::extra(height);
    let priority = (height * 0.195).clamp(82., 123.);
    let h = ((height - extra - priority - 65.) / 4.).clamp(57., 96.);
    let width = ui.available_width();
    let mut dest = None;
    ui.add_space(extra);
    let (top, _) = ui.allocate_exact_size(vec2(width, priority), Sense::hover());
    let bar = top.center().x;
    ui.painter().vline(
        bar,
        top.top() + 14. ..=top.bottom() - 14.,
        Stroke::new(1., ink.line),
    );
    let left = Rect::from_min_max(top.min, pos2(bar - 1., top.bottom()));
    let right = Rect::from_min_max(pos2(bar + 1., top.top()), top.max);
    if lead(ui, left, Page::Room, &room, english, receiving) {
        dest = Some(Page::Room);
    }
    if lead(ui, right, Page::Voices, &voice_detail, english, false) {
        dest = Some(Page::Voices);
    }
    ui.add_space(6.);
    ui.painter()
        .hline(top.x_range(), top.bottom() + 6., Stroke::new(1., ink.line));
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
        let line_right = r.right();
        if t > 0. {
            let mut bg = r.shrink2(vec2(0., 2.));
            bg.max.x = line_right;
            p.rect_filled(bg, 12., ink.wash.gamma_multiply(t));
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
        let right = line_right - 21.;
        let baseline = left.y - 12.;
        let title_box = line(
            p,
            pos2(left.x, baseline),
            right - left.x,
            title,
            crate::settings_ui::section_font(ui, 17.),
            ink.text,
        );
        let detail_box = line(
            p,
            left + vec2(0., 13.5),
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
            pos2(line_right - 8. + t * 2., r.center().y),
            ink.quiet.lerp_to_gamma(ink.accent, t),
        );
        if index < 3 {
            p.hline(
                r.left() + 46. ..=line_right - 6.,
                r.bottom(),
                Stroke::new(1., ink.line.gamma_multiply(0.72)),
            );
        }
        if response.clicked() {
            dest = Some(page);
        }
        if detail_box.right() > right - 2. {
            response.on_hover_text(detail);
        }
    }
    ui.add_space((height - h * 4. - extra - priority - 52.).max(10.));
    version.show(ui, &view.about, english, false);
    dest
}
