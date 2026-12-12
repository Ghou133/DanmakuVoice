//! The native capture surface, optional web source and OBS connection have
//! independent lifetimes. Each line reflects one of them, never a guessed state.
use super::{
    NativeOverlaySource, OverlayAction, OverlayNames, OverlayPane, View, native_window,
    paint_artwork, paint_landscape,
};
use crate::settings_ui::{Ink, Mark, route};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, Ui, vec2};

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
        let open = output.is_some_and(NativeOverlaySource::is_open);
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
        let mut edit_layout = preview.clicked() && enabled;
        preview.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(source) = output {
            ui.add_space(if compact { 1. } else { 9. });
            ui.horizontal(|ui| {
                let dot = if open { ink.live } else { ink.quiet };
                let (point, _) = ui.allocate_exact_size(vec2(10., 14.), Sense::hover());
                ui.painter().circle_filled(point.center(), 4., dot);
                ui.label(
                    egui::RichText::new(if open {
                        tr("本次已开启", "On this session")
                    } else {
                        tr("本次未开启", "Off this session")
                    })
                    .color(if open { ink.live } else { ink.secondary })
                    .size(13.),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(native_window::TITLE)
                            .size(13.5)
                            .color(ink.accent),
                    );
                });
            });
            ui.horizontal(|ui| {
                let w = if web { (ui.available_width()-ui.spacing().item_spacing.x)*0.5 } else { ui.available_width() };
                native_window::overview_toggle(ui,source,view.english,w,web);
                if web {
                    let label=tr("一键添加到 OBS","Add to OBS");
                    let place=ui.add_enabled(enabled && !ui.ctx().embed_viewports(),
                        ink.primary(label).min_size(vec2(w,34.)))
                        .on_hover_text(tr("打开透明窗，添加到本机 OBS 当前场景。需要启用 WebSocket。",
                            "Open the overlay and add it to the current OBS scene using the local WebSocket connection."));
                    if place.clicked(){
                        action=self.placement.begin(ui,output);
                    }
                }
            });
            let status =
                self.placement
                    .message(ui, view.english, source.is_open(), saved.obs_connected);
            let (text, color, detail) = match status {
                Some(note) => (
                    note.brief,
                    if note.error.is_some() {
                        ink.rose
                    } else {
                        ink.live
                    },
                    note.error,
                ),
                None => (
                    tr(
                        "窗口采集 · 透明窗不显示在桌面，可独立打开",
                        "Window Capture · Off desktop, works offline",
                    )
                    .to_owned(),
                    ink.secondary,
                    None,
                ),
            };
            ui.add(egui::Label::new(egui::RichText::new(&text).size(12.5).color(color)).truncate())
                .on_hover_text(detail.as_ref().unwrap_or(&text));
        }
        ui.add_space(if compact { 0. } else { 5. });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr("昵称", "Names"));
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
        ui.separator();
        if web {
            let detail = if saved.running {
                tr(
                    "已开启 · 管理网页来源与画面",
                    "On · Manage browser source and layout",
                )
            } else {
                tr(
                    "未开启 · 使用浏览器来源采集",
                    "Off · Use an OBS browser source",
                )
            };
            edit_layout |= route(
                ui,
                Mark::Web,
                tr("网页叠加层", "Web overlay"),
                detail,
                enabled,
            );
        } else {
            edit_layout |= route(
                ui,
                Mark::Layout,
                tr("画面预览", "Preview"),
                tr("调整位置、文字与消息类型", "Position, text and content"),
                enabled,
            );
        }
        if edit_layout {
            self.open(view);
        }
        (self.draft.is_some(), action)
    }
}
