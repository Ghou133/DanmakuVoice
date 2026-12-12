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
        let (area, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
        let stage = Rect::from_center_size(area.center(), size);
        let preview = ui.interact(stage, ui.id().with("layout"), Sense::click());
        let edit = tr("调整画面", "Edit layout");
        preview.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, edit));
        paint_landscape(
            ui,
            stage,
            canvas.x / canvas.y,
            &mut self.canvas_edit.landscape,
        );
        let mut feed = saved.feed.clone();
        feed.rows.drain(..feed.rows.len().saturating_sub(3));
        let mut display = saved.settings.clone();
        paint_artwork(ui, &mut display, &feed, stage, ratio, None);
        let t = ui.ctx().animate_bool_with_time(
            preview.id.with("highlight"),
            preview.hovered() || preview.has_focus(),
            ui.style().animation_time,
        );
        let p = ui.painter();
        let button = Rect::from_min_size(stage.right_bottom() - vec2(96., 37.), vec2(86., 27.));
        p.rect_filled(
            button,
            14.,
            egui::Color32::from_rgba_unmultiplied(19, 18, 40, (166. + 44. * t) as u8),
        );
        p.rect_stroke(
            button,
            14.,
            Stroke::new(1., egui::Color32::WHITE.gamma_multiply(0.3 + t * 0.5)),
            egui::StrokeKind::Inside,
        );
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            edit,
            FontId::proportional(12.),
            egui::Color32::WHITE,
        );
        ink.focus(ui, stage, &preview);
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
                    native_window::toggle(ui, Some(source), view.english);
                });
            });
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr("窗口采集", "Window Capture"))
                        .size(12.5)
                        .color(ink.secondary),
                );
                ui.label(
                    egui::RichText::new(native_window::TITLE)
                        .size(13.5)
                        .color(ink.accent),
                );
            });
            ui.label(
                egui::RichText::new(tr(
                    "只供采集，桌面不显示。无需连接 OBS。",
                    "Off desktop. No OBS connection required.",
                ))
                .size(12.)
                .color(ink.secondary),
            );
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
