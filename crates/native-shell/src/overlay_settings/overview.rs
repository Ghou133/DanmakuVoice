//! The native capture surface, optional web source and OBS connection have
//! independent lifetimes. Each line reflects one of them, never a guessed state.
use super::{
    NativeOverlaySource, OverlayAction, OverlayNames, OverlayPane, View, native_window,
    paint_artwork, paint_landscape,
};
use crate::settings_ui::{Ink, Mark, route};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, Ui, vec2};

/// A single primary action, with one hit rectangle across the drawer.
fn add_to_scene(ui: &mut Ui, label: &str, compact: bool, enabled: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let ink = Ink::new(ui);
        let h = if compact { 35. } else { 39. };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let time = ui.style().animation_time;
        let t = ui.ctx().animate_bool_with_time(
            r.id.with("lit"),
            r.enabled() && (r.hovered() || r.has_focus()),
            time,
        );
        let tap = ui.ctx().animate_bool_with_time(
            r.id.with("pressed"),
            time > 0. && r.is_pointer_button_down_on(),
            time.min(0.08),
        );
        let p = ui.painter();
        p.rect_filled(
            rect.shrink2(vec2(tap * 1.8, tap)),
            h / 2.,
            ink.accent.lerp_to_gamma(ink.rose, 0.24 * t),
        );
        ink.focus(ui, rect, &r);
        let text = p.layout_no_wrap(label.to_owned(), FontId::proportional(14.), ink.on_accent);
        let origin = rect.center() - text.size() / 2. + vec2(10., 0.);
        p.galley(origin, text, ink.on_accent);
        let c = egui::pos2(origin.x - 14., rect.center().y);
        let pen = Stroke::new(1.55, ink.on_accent);
        for arm in [vec2(5., 0.), vec2(0., 5.)] {
            let delta = arm * (1. + 0.12 * t - 0.2 * tap);
            p.line_segment([c - delta, c + delta], pen);
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

impl OverlayPane {
    pub(super) fn overview(
        &mut self,
        ui: &mut Ui,
        view: &View,
        enabled: bool,
        output: Option<&NativeOverlaySource>,
    ) -> (bool, Option<OverlayAction>) {
        let tr = |zh, en| if view.english { en } else { zh };
        let saved = &view.overlay;
        let web = output.is_none_or(NativeOverlaySource::web_controls_available);
        let compact = ui.ctx().content_rect().height() <= 600.;
        let ink = Ink::new(ui);
        let mut action = None;
        let width = ui.available_width();
        let canvas = vec2(saved.canvas[0].max(1.), saved.canvas[1].max(1.));
        let ratio = (width / canvas.x).min(if compact { 126. } else { 191. } / canvas.y);
        let size = canvas * ratio;
        // Keep every corner of the live thumbnail readable. In a short
        // window its natural side margin fits the caption and edit affordance.
        let beside = width - size.x >= 100.;
        let height = size.y + if beside { 0. } else { 31. };
        let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let stage = if beside {
            Rect::from_min_size(area.min, size)
        } else {
            Rect::from_center_size(area.center_top() + vec2(0., size.y * 0.5), size)
        };
        let preview = ui.interact(area, ui.id().with("layout"), Sense::click());
        let edit = tr("调整画面", "Edit layout");
        preview.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, edit));
        paint_landscape(
            ui,
            stage,
            canvas.x / canvas.y,
            &mut self.canvas_edit.landscape,
        );
        let mut recent;
        let feed = if saved.feed.rows.len() > 3 {
            recent = saved.feed.clone();
            recent.rows.drain(..recent.rows.len() - 3);
            &recent
        } else {
            &saved.feed
        };
        let mut display = saved.settings.clone();
        paint_artwork(ui, &mut display, feed, stage, ratio, None);
        let t = ui.ctx().animate_bool_with_time(
            preview.id.with("highlight"),
            preview.hovered() || preview.has_focus(),
            ui.style().animation_time,
        );
        let p = ui.painter();
        let brush = ink.secondary.lerp_to_gamma(ink.accent, t);
        let resolution = format!("{} × {}", saved.canvas[0], saved.canvas[1]);
        let (note, action_at, glyph) = if beside {
            let center = egui::pos2((stage.right() + area.right()) * 0.5, area.center().y);
            p.text(
                center + vec2(0., 26.),
                Align2::CENTER_CENTER,
                resolution,
                FontId::proportional(11.5),
                ink.quiet,
            );
            (
                Align2::CENTER_CENTER,
                center + vec2(0., 6.),
                center - vec2(0., 18.),
            )
        } else {
            let y = area.bottom() - 12.;
            p.text(
                egui::pos2(area.left(), y),
                Align2::LEFT_CENTER,
                resolution,
                FontId::proportional(12.5),
                ink.secondary,
            );
            (
                Align2::RIGHT_CENTER,
                egui::pos2(area.right() - 25., y),
                egui::pos2(area.right() - 10., y),
            )
        };
        p.text(
            action_at,
            note,
            edit,
            FontId::proportional(13.5),
            ink.accent,
        );
        let stroke = Stroke::new(1.35, brush);
        for sign in [-1., 1.] {
            let q = glyph + vec2(5. + t, -5. - t) * sign;
            p.add(egui::Shape::line(
                vec![q - vec2(5., 0.) * sign, q, q + vec2(0., 5.) * sign],
                stroke,
            ));
            p.line_segment([glyph + vec2(1., -1.) * sign, q], stroke);
        }
        ink.focus(ui, area, &preview);
        let edit_layout = preview.clicked() && enabled;
        preview.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.add_space(if compact { 0. } else { 5. });
        ui.horizontal(|ui| {
            ui.add_space(4.);
            ui.label(tr("观众昵称", "Names"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (mode, label) in [
                    (OverlayNames::All, tr("全部", "All")),
                    (OverlayNames::Special, tr("仅特殊消息", "Special only")),
                    (OverlayNames::None, tr("隐藏", "Hide")),
                ] {
                    let selected = saved.settings.names == mode;
                    let button = egui::Button::new(
                        egui::RichText::new(label).size(13.).color(if selected {
                            ink.accent
                        } else {
                            ink.secondary
                        }),
                    )
                    .min_size(vec2(53., 31.))
                    .selected(selected)
                    .corner_radius(16)
                    .frame_when_inactive(selected);
                    let r = ui.add_enabled(enabled, button);
                    if mode == OverlayNames::Special {
                        r.clone().on_hover_text(tr(
                            "仅礼物、醒目留言和大航海显示昵称",
                            "Names on gifts, Super Chats and memberships",
                        ));
                    }
                    if r.clicked() && !selected {
                        let mut next = saved.settings.clone();
                        next.names = mode;
                        self.last_save = Some((saved.settings.clone(), next.clone()));
                        action = Some(OverlayAction::Save(next));
                    }
                }
            });
        });
        if let Some(error) = &self.error {
            ui.colored_label(ink.rose, error);
            if let Some((prior, draft)) = &self.last_save
                && prior == &saved.settings
                && ui
                    .add_enabled(enabled, egui::Button::new(tr("重试保存", "Retry save")))
                    .clicked()
            {
                action = Some(OverlayAction::Save(draft.clone()));
            }
        }
        ui.add_space(if compact { 0. } else { 5. });
        ui.separator();
        if let Some(source) = output {
            native_window::overview_toggle(ui, source, view.english, true);
            if web {
                let label = tr("一键添加到 OBS", "Add to OBS");
                let place=add_to_scene(ui, label, compact, enabled && !ui.ctx().embed_viewports())
                    .on_hover_text(tr(
                        "打开透明窗，添加到本机 OBS 当前场景。需要启用 WebSocket。",
                        "Open the overlay and add it to the current OBS scene using the local WebSocket connection.",
                    ));
                if place.clicked() {
                    action = self.placement.begin(ui, output);
                }
            }
            if let Some(note) =
                self.placement
                    .message(ui, view.english, source.is_open(), saved.obs_connected)
            {
                let color = if note.error.is_some() {
                    ink.rose
                } else {
                    ink.live
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(&note.brief).size(12.5).color(color))
                        .truncate(),
                )
                .on_hover_text(note.error.as_ref().unwrap_or(&note.brief));
            }
            ui.add_space(if compact { 2. } else { 10. });
        }
        let advanced = if web {
            let state = if saved.running {
                tr("网页已开启", "Web on")
            } else {
                tr("网页已关闭", "Web off")
            };
            crate::settings_ui::status_route(
                ui,
                Mark::Web,
                tr("画面与网页来源", "Layout & web source"),
                state,
                saved.running,
                enabled,
            )
        } else {
            route(
                ui,
                Mark::Layout,
                tr("画面细节", "Layout details"),
                tr("调整位置、文字与消息类型", "Position, text and content"),
                enabled,
            )
        };
        if advanced || edit_layout {
            self.open(view);
            self.advanced = advanced;
        }
        (self.draft.is_some(), action)
    }
}
