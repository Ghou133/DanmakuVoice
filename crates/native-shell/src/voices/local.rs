//! The connection and the speaker built on it are two different things.
//! Give service commands equal targets, show who owns the process and keep
//! the directory legible without allowing a long path to move any buttons.
use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_presets::LocalServiceAction as Action;
use eframe::egui::{self, Color32, FontId, Rect, Response, Sense, Shape, Stroke, Ui, vec2};
use serde_json::Value;

#[derive(Default, Debug, Clone)]
pub(super) struct Status {
    state: String,
    message: String,
    owned: bool,
    manual_stop: bool,
}

impl Status {
    pub(super) fn read(slot: &Value) -> Self {
        Self {
            state: slot["state"].as_str().unwrap_or_default().into(),
            message: slot["message"].as_str().unwrap_or_default().into(),
            owned: slot["owned"] == true,
            manual_stop: slot["manual_stopped"] == true,
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.state.as_str(), "checking" | "starting")
    }

    fn tag(&self, english: bool, ink: Ink) -> (&'static str, Color32) {
        let (zh, en, color) = match self.state.as_str() {
            "ready" if self.owned => ("运行中", "Running", ink.live),
            "ready" => ("外部服务可用", "External service ready", ink.live),
            "checking" => ("检查中…", "Checking…", ink.accent),
            "starting" => ("启动中…", "Starting…", ink.accent),
            "failed" => ("未就绪", "Not ready", ink.rose),
            "stopped" => ("已停止", "Stopped", ink.secondary),
            _ => ("尚未检查", "Not checked", ink.secondary),
        };
        (if english { en } else { zh }, color)
    }

    fn detail(&self, english: bool) -> &str {
        if !english {
            if self.message == "服务地址已更新，尚未检查服务" {
                return "地址已保存，可检查服务是否可用。";
            }
            return &self.message;
        }
        match self.state.as_str() {
            "ready" if self.owned => "Started by DanmakuVoice.",
            "ready" => "Only services started here can be stopped here.",
            "checking" => "Checking the saved service address…",
            "starting" => "The service is loading its model.",
            "stopped" if self.manual_stop => "Auto-start is paused for this session.",
            "stopped" => "The service started by DanmakuVoice has stopped.",
            "failed" if self.message.contains("超时") => {
                "The check timed out. Check the address and try again. [DV-L01]"
            }
            "failed" => "Check the folder and service address, then try again. [DV-L01]",
            "unconfigured" => "Choose a folder to start a service here.",
            _ => "Check the saved address before using this service.",
        }
    }

    pub(super) fn controls(
        &self,
        ui: &mut Ui,
        service: &str,
        connection: Option<&str>,
        enabled: bool,
        english: bool,
    ) -> Option<Action> {
        let ink = Ink::new(ui);
        let tr = |zh, en| if english { en } else { zh };
        let (label, tint) = self.tag(english, ink);
        ui.add_space(if ui.ctx().content_rect().height() <= 600. {
            3.
        } else {
            9.
        });
        ui.separator();
        ui.add_space(2.);
        let row_width = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            crate::settings_ui::section(ui, settings_ui::Glyph::Health, service);
            let text = ui
                .painter()
                .layout_no_wrap(label.into(), FontId::proportional(12.), tint);
            let w = text.size().x + 32.;
            // Wrapped layouts report the full next line as available_width.
            // Only fill the space remaining after the service name, otherwise
            // the tag can widen the following rows beyond the drawer edge.
            ui.add_space((ui.available_rect_before_wrap().width() - w - 1.).max(0.));
            let (r, tag) = ui.allocate_exact_size(vec2(w, 24.), Sense::hover());
            tag.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
            let p = ui.painter();
            p.rect_filled(r, 12., tint.gamma_multiply(0.11));
            let dot = r.left_center() + vec2(11., 0.);
            p.circle_stroke(dot, 4., Stroke::new(1., tint));
            p.circle_filled(dot, 1.8, tint);
            p.galley(dot + vec2(10., -text.size().y * 0.5), text, tint);
        });
        if let Some(name) = connection {
            let caption = if english {
                format!("Connection · {name}")
            } else {
                format!("连接 · {name}")
            };
            ui.add(
                egui::Label::new(egui::RichText::new(&caption).size(12.5).color(ink.quiet))
                    .truncate(),
            )
            .on_hover_text(caption);
        }
        let detail = self.detail(english);
        if !detail.is_empty() {
            let caption = settings_ui::hint(ui, detail);
            if english && self.state == "failed" {
                caption.on_hover_text(&self.message);
            }
        }
        let mut picked = None;
        ui.horizontal(|ui| {
            let width = (row_width - 2. * ui.spacing().item_spacing.x) / 3.;
            for (op, name, allow) in [
                (Action::Check, tr("检查", "Check"), true),
                (
                    Action::Start,
                    tr("启动", "Start"),
                    !self.owned && !self.busy(),
                ),
                (Action::Stop, tr("停止", "Stop"), self.owned),
            ] {
                // A third can round up on egui's subpixel grid. Never let
                // the final hit area widen the drawer or the rows below it.
                let width = width.min(ui.available_rect_before_wrap().width());
                let r = ui
                    .add_enabled_ui(enabled && allow, |ui| command(ui, width, op, name))
                    .inner;
                if r.clicked() {
                    picked = Some(op);
                }
                if op == Action::Stop && !allow {
                    r.on_disabled_hover_text(tr(
                        "只能停止由弹幕姬启动的服务",
                        "Only services started by DanmakuVoice can be stopped here.",
                    ));
                }
            }
        });
        picked
    }
}

fn command(ui: &mut Ui, width: f32, op: Action, label: &str) -> Response {
    let ink = Ink::new(ui);
    let (r, response) = ui.allocate_exact_size(vec2(width.max(1.), 35.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("local"),
        response.hovered() || response.has_focus(),
        ui.style().animation_time,
    );
    let p = ui.painter();
    let c = ink.text.lerp_to_gamma(ink.accent, t);
    let galley = p.layout_no_wrap(label.into(), FontId::proportional(13.5), c);
    let mid = r.center()
        + vec2(
            -0.5 * galley.size().x - 4.,
            if response.is_pointer_button_down_on() {
                1.
            } else {
                0.
            },
        );
    p.rect_filled(r, 11., ink.accent.gamma_multiply(0.07 + 0.08 * t));
    let stroke = Stroke::new(1.45, ink.accent);
    match op {
        Action::Start => {
            p.add(Shape::convex_polygon(
                vec![
                    mid + vec2(-3.5, -5.),
                    mid + vec2(5., 0.),
                    mid + vec2(-3.5, 5.),
                ],
                stroke.color,
                Stroke::NONE,
            ));
        }
        Action::Check => {
            p.circle_stroke(mid - vec2(1., 1.), 4.2, stroke);
            p.line_segment([mid + vec2(2., 2.), mid + vec2(5.5, 5.5)], stroke);
        }
        Action::Stop => {
            p.rect_filled(Rect::from_center_size(mid, vec2(9., 9.)), 1.5, stroke.color);
        }
    }
    p.galley(mid + vec2(11., -galley.size().y * 0.5), galley, c);
    ink.focus(ui, r, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn folder(
    ui: &mut Ui,
    label: &str,
    path: Option<&str>,
    enabled: bool,
    english: bool,
) -> Response {
    let ink = Ink::new(ui);
    let hint = if let Some(path) = path {
        path
    } else if english {
        "For running the service on this computer"
    } else {
        "由弹幕姬启动服务时使用"
    };
    ui.add_enabled_ui(enabled, |ui| {
        let h = if ui.ctx().content_rect().height() <= 600. {
            50.
        } else {
            57.
        };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        r.ctx
            .accesskit_node_builder(r.id, |node| node.set_description(hint));
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        let p = ui.painter();
        let t = ui.ctx().animate_bool_with_time(
            r.id.with("folder"),
            r.hovered() || r.has_focus(),
            ui.style().animation_time,
        );
        if t > 0. {
            p.rect_filled(rect, 10., ink.wash.gamma_multiply(t));
        }
        let c = rect.left_center() + vec2(12., 0.);
        let pt = |x, y| c + vec2(x, y);
        let stroke = Stroke::new(1.35, ink.accent);
        p.add(Shape::line(
            vec![
                pt(-8., 4.),
                pt(-8., -6.),
                pt(-3., -6.),
                pt(0., -3.),
                pt(7., -3.),
                pt(7., 0.),
            ],
            stroke,
        ));
        p.add(Shape::line(
            vec![
                pt(-8., 5.),
                pt(-6., -1. - t),
                pt(9., -1. - t),
                pt(7., 6.),
                pt(-8., 6.),
            ],
            stroke,
        ));
        p.line_segment([pt(-4., 2.), pt(0., 2.)], Stroke::new(1.3, ink.rose));
        let start = c + vec2(20., 0.);
        let w = rect.width() - 54.;
        settings_ui::line(
            p,
            start - vec2(0., 9.),
            w,
            label,
            FontId::proportional(14.),
            ink.text,
        );
        // Preserve the selected program folder when the full path is wider
        // than the drawer. The tooltip and accessible description keep it all.
        let suffix = path.and_then(|path| {
            let leaf = path
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()?;
            (!leaf.is_empty()
                && p.layout_no_wrap(path.into(), FontId::proportional(12.), ink.secondary)
                    .size()
                    .x
                    > w)
                .then(|| format!("… / {leaf}"))
        });
        settings_ui::line(
            p,
            start + vec2(0., 10.),
            w,
            suffix.as_deref().unwrap_or(hint),
            FontId::proportional(12.),
            ink.secondary,
        );
        settings_ui::chevron(p, rect.right_center() - vec2(10. - 2. * t, 0.), ink.quiet);
        ink.focus(ui, rect, &r);
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(path) = path {
            r.on_hover_text(path)
        } else {
            r
        }
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_tag_and_three_controls_fit_the_original_drawer_width() {
        for (english, service, status) in [
            (false, "dots.tts", "尚未检查"),
            (true, "GPT-SoVITS", "Not checked"),
        ] {
            for width in [272., 305., 330.] {
                let ctx = egui::Context::default();
                let mut body = Rect::NOTHING;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 340.))),
                        ..Default::default()
                    },
                    |ui| {
                        crate::drawer::style(ui, !english);
                        settings_ui::apply(ui);
                        body = ui.available_rect_before_wrap();
                        assert!(
                            Status::default()
                                .controls(ui, service, None, true, english)
                                .is_none()
                        );
                        assert!(ui.min_rect().right() <= body.right() + 1.);
                    },
                );
                out.textures_delta.clear();
                let center = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|item| match &item.shape {
                            Shape::Text(t) if t.galley.text() == label => {
                                Some(t.pos + t.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label}"))
                };
                assert!((center(service).y - center(status).y).abs() < 2.);
                let buttons: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|item| match &item.shape {
                        Shape::Rect(r) if (r.rect.height() - 35.).abs() < 0.1 => Some(r.rect),
                        _ => None,
                    })
                    .collect();
                assert_eq!(buttons.len(), 3);
                assert!((buttons[0].left() - body.left()).abs() <= 1.);
                assert!((buttons[2].right() - body.right()).abs() <= 1.);
                let labels = if english {
                    ["Check", "Start", "Stop"]
                } else {
                    ["检查", "启动", "停止"]
                };
                for (rect, label) in buttons.iter().zip(labels) {
                    assert!(rect.contains(center(label)));
                    assert!((rect.width() - buttons[0].width()).abs() <= 1.);
                }
            }
        }
    }
}
