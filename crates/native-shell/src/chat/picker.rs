use super::{ChatView, Composer, NativeChatAction, SelectedPack};
use crate::settings_ui::{Ink, line};
use eframe::egui::{
    self, Align2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
pub(crate) fn tab_id(index: usize) -> Id {
    Id::new(("chat-pack", index))
}
pub(crate) fn item_id(token: &str) -> Id {
    Id::new(("chat-item", token))
}
pub(super) struct Controls {
    pub english: bool,
    pub enabled: bool,
    pub night: bool,
    pub motion: bool,
    pub pose: crate::panel_motion::Pose,
}
fn fallback(ui: &Ui, rect: Rect, color: Color32, size: f32) {
    let p = ui.painter();
    let scale = size / 24.;
    let at = |x: f32, y: f32| rect.center() + vec2(x - 12., y - 12.) * scale;
    let stroke = Stroke::new(1.4 * scale, color);
    p.rect_stroke(
        Rect::from_min_max(at(3.5, 3.5), at(20.5, 20.5)),
        4,
        stroke,
        StrokeKind::Middle,
    );
    p.circle_stroke(at(8., 8.), 1.5 * scale, stroke);
    p.add(egui::Shape::line(
        vec![
            at(4., 17.),
            at(9., 12.),
            at(12., 15.),
            at(15., 11.),
            at(20., 17.),
        ],
        stroke,
    ));
}
struct Colors {
    dim: Color32,
    accent: Color32,
    hover: Color32,
}

fn refresh_button(ui: &mut Ui, target: Rect, enabled: bool, label: &str) -> bool {
    let mut button = ui.new_child(egui::UiBuilder::new().max_rect(target));
    if !enabled {
        button.disable();
    }
    let ink = Ink::new(ui);
    button
        .put(
            target,
            egui::Button::new(egui::RichText::new(label).color(ink.accent)).corner_radius(16.),
        )
        .clicked()
}
impl Composer {
    fn catalog_icon(
        &mut self,
        ui: &Ui,
        rect: Rect,
        url: Option<&str>,
        size: f32,
        hover: f32,
    ) -> bool {
        if !ui.is_rect_visible(rect) {
            return false;
        }
        if let Some(texture) = url.and_then(|url| self.assets.catalog_texture(ui.ctx(), url)) {
            let image_size = ui
                .ctx()
                .tex_manager()
                .read()
                .meta(texture)
                .map(|m| {
                    let [w, h] = m.size;
                    vec2(w as f32, h as f32) * (size / w.max(h).max(1) as f32)
                })
                .unwrap_or(vec2(size, size));
            ui.painter().image(
                texture,
                Rect::from_center_size(
                    rect.center() - vec2(0., hover),
                    image_size * (1. + 0.06 * hover),
                ),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            true
        } else {
            false
        }
    }
    fn pack_tabs(&mut self, strip: &mut Ui, view: &ChatView, colors: &Colors) {
        egui::ScrollArea::horizontal()
            .id_salt("packs")
            .show(strip, |ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.horizontal(|ui| {
                    let mut next = None;
                    for (i, pack) in view.emoticons.iter().enumerate() {
                        let selected = self.pack == i;
                        let (_, r) = ui.allocate_space(vec2(38., 38.));
                        let tab = ui.interact(
                            r,
                            tab_id(i),
                            if selected {
                                Sense::click()
                            } else {
                                Sense::CLICK
                            },
                        );
                        tab.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                true,
                                selected,
                                &pack.name,
                            )
                        });
                        ui.ctx().accesskit_node_builder(tab.id, |n| {
                            n.set_role(egui::accesskit::Role::Tab);
                            n.set_selected(selected);
                        });
                        if selected {
                            ui.painter().add(
                                egui::epaint::Shadow {
                                    offset: [0, 0],
                                    blur: 14,
                                    spread: 0,
                                    color: colors.accent.gamma_multiply(0.12),
                                }
                                .as_shape(r, 12),
                            );
                            ui.painter()
                                .rect_filled(r, 12, colors.accent.gamma_multiply(0.12));
                            ui.painter().rect_stroke(
                                r,
                                12,
                                Stroke::new(1., colors.accent.gamma_multiply(0.24)),
                                StrokeKind::Inside,
                            );
                        } else if tab.hovered() {
                            ui.painter().rect_filled(r, 12, colors.hover);
                        }
                        let cover = pack
                            .icon
                            .as_deref()
                            .or_else(|| pack.emoticons.iter().find_map(|s| s.url.as_deref()));
                        if !self.catalog_icon(ui, r, cover, 28., 0.) {
                            fallback(ui, r, colors.dim, 22.);
                        }
                        if tab.clicked() {
                            next = Some(i);
                        }
                        let has_focus = tab.has_focus();
                        tab.on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(&pack.name);
                        if has_focus && ui.is_enabled() {
                            ui.painter().rect_stroke(
                                r,
                                12,
                                Stroke::new(2., colors.accent),
                                StrokeKind::Inside,
                            );
                            ui.memory_mut(|m| {
                                m.set_focus_lock_filter(
                                    tab_id(i),
                                    egui::EventFilter {
                                        horizontal_arrows: true,
                                        ..Default::default()
                                    },
                                )
                            });
                            let n = view.emoticons.len();
                            for (key, index) in [
                                (Key::Home, 0),
                                (Key::End, n - 1),
                                (Key::ArrowLeft, (i + n - 1) % n),
                                (Key::ArrowRight, (i + 1) % n),
                            ] {
                                if ui.input_mut(|input| {
                                    input.consume_key(egui::Modifiers::NONE, key)
                                }) {
                                    next = Some(index);
                                }
                            }
                        }
                    }
                    if let Some(index) = next {
                        self.pack = index;
                        self.selected_pack = Some(SelectedPack::from_pack(&view.emoticons[index]));
                        ui.memory_mut(|m| {
                            m.move_focus(egui::FocusDirection::None);
                            m.request_focus(tab_id(index));
                        });
                        if let Some(tab) = ui.ctx().read_response(tab_id(index)) {
                            tab.scroll_to_me(None);
                        }
                    }
                });
            });
    }
    fn sticker(
        &mut self,
        ui: &mut Ui,
        item: &super::Sticker,
        tile_width: f32,
        enabled: bool,
        english: bool,
        colors: &Colors,
    ) -> bool {
        let allowed = enabled && item.allowed && !item.emoticon_unique.is_empty();
        let (_, r) = ui.allocate_space(vec2(tile_width, 58.));
        let mut tile = ui.new_child(egui::UiBuilder::new().max_rect(r));
        if !allowed {
            tile.disable();
            tile.set_opacity(ui.opacity() * 0.4);
        }
        let response = tile.interact(r, item_id(&item.emoticon_unique), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, allowed, &item.emoji)
        });
        if !item.allowed {
            ui.ctx().accesskit_node_builder(response.id, |n| {
                n.set_description(item.description.as_deref().unwrap_or(if english {
                    "Unavailable for this account"
                } else {
                    "当前账号不可发送"
                }))
            });
        }
        if response.hovered() {
            tile.painter().rect_filled(r, 12, colors.hover);
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        if response.has_focus() {
            tile.painter()
                .rect_stroke(r, 12, Stroke::new(2., colors.accent), StrokeKind::Inside);
        }
        let duration = if self.assets.motion_allowed { 0.25 } else { 0. };
        let hover = ui.ctx().animate_bool_with_time_and_easing(
            response.id.with("image-hover"),
            response.hovered() && allowed,
            duration,
            |t| crate::drawer_motion::ease(t, (0.3, 1.4), (0.5, 1.)),
        );
        if !self.catalog_icon(&tile, r, item.url.as_deref(), 48., hover) && tile.is_rect_visible(r)
        {
            // Show a useful, compact identity for text stickers and failed
            // covers. A row of identical missing-image glyphs is ambiguous.
            let top = r.translate(vec2(0., -9.));
            fallback(&tile, top, colors.dim, 21.);
            let short: String = item.emoji.chars().take(4).collect();
            let p = tile.painter();
            let mut job = egui::text::LayoutJob::simple_singleline(
                short,
                egui::FontId::proportional(11.),
                colors.dim,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 6.);
            let galley = p.layout_job(job);
            p.galley(
                r.center() + vec2(-galley.size().x / 2., 5.),
                galley,
                colors.dim,
            );
        }
        if !item.allowed {
            let p = ui.painter();
            let c = r.right_bottom() - vec2(10., 10.);
            let ink = Ink::new(ui);
            p.circle_filled(c, 8.5, ink.on_accent);
            p.circle_stroke(c - vec2(0., 1.7), 2.9, Stroke::new(1.2, ink.accent));
            p.rect_filled(
                Rect::from_center_size(c + vec2(0., 1.8), vec2(8., 6.)),
                1.7,
                ink.accent,
            );
            let description = item.description.as_deref().unwrap_or(if english {
                "Unavailable for this account"
            } else {
                "当前账号不可发送"
            });
            response.on_disabled_hover_text(description);
            return false;
        }
        allowed
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&item.emoji)
                .clicked()
    }
    pub(super) fn show_picker(
        &mut self,
        parent: &Ui,
        view: &ChatView,
        controls: Controls,
    ) -> Option<NativeChatAction> {
        let Controls {
            english,
            enabled,
            night,
            motion,
            pose,
        } = controls;
        self.assets.motion_allowed = motion;
        let ctx = parent.ctx();
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.).clamp(1., 360.);
        let warnings = view
            .warnings
            .iter()
            .chain(view.error.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let tabs_height = if view.emoticons.is_empty() { 0. } else { 47. };
        let warn_height = if warnings.is_empty() { 0. } else { 36. };
        let items = view
            .emoticons
            .get(self.pack)
            .map_or(0, |p| p.emoticons.len());
        let grid_height = if items == 0 {
            132.
        } else {
            items.div_ceil(5) as f32 * 62. - 4.
        };
        let limit = (screen.height() - 190.).clamp(1., 380.);
        let target = (34. + tabs_height + warn_height + grid_height).min(limit);
        // The rail stays above the lake's entire voice dock. Ease between
        // the loading, empty and populated heights around that fixed edge.
        let height = if motion && self.picker_height.is_some() {
            ctx.animate_value_with_time(Id::new("chat-height"), target, 0.16)
        } else {
            ctx.animate_value_with_time(Id::new("chat-height"), target, 0.)
        }
        .min(limit);
        self.picker_height = Some(height);
        let gap = if screen.width() <= 600. {
            12.
        } else {
            (screen.width() * 96. / 1040.).min(96.)
        };
        let bottom = if screen.width() <= 780. { 134. } else { 146. };
        let end = screen.right_bottom() - vec2(gap, bottom);
        let panel = Rect::from_min_size(end - vec2(width, height), vec2(width, height));
        let colors = Colors {
            dim: if night {
                Color32::from_rgb(194, 191, 213)
            } else {
                Color32::from_rgb(77, 82, 112)
            },
            accent: if night {
                Color32::from_rgb(242, 167, 195)
            } else {
                Color32::from_rgb(184, 74, 122)
            },
            hover: if night {
                Color32::from_white_alpha(16)
            } else {
                Color32::from_black_alpha(16)
            },
        };
        if pose.moving {
            ctx.request_repaint();
        }
        let id = Id::new("chat-emoticons");
        let layer = egui::LayerId::new(egui::Order::Foreground, id);
        ctx.set_transform_layer(layer, pose.transform(panel));
        let open = self.picker;
        let mut send = None;
        // The legacy transparent scrim covers the lake, leaving chrome and the footer available.
        let shield = Rect::from_min_max(
            screen.min + vec2(0., 40.),
            pos2(screen.right(), panel.bottom()),
        );
        if open && shield.is_positive() {
            egui::Area::new(id.with("scrim"))
                .order(egui::Order::Middle)
                .fixed_pos(shield.min)
                .default_size(shield.size())
                .movable(false)
                .constrain(false)
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.allocate_exact_size(shield.size(), Sense::CLICK);
                });
        }
        let area = egui::Area::new(id)
            .order(layer.order)
            .interactable(open)
            .enabled(open)
            .fixed_pos(panel.min)
            .default_size(panel.size())
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(panel.size());
                crate::drawer::style(ui, night);
                crate::settings_ui::apply(ui);
                ui.set_opacity(pose.opacity);
                let shadow = egui::epaint::Shadow {
                    offset: [0, if night { 30 } else { 26 }],
                    blur: if night { 80 } else { 60 },
                    spread: 0,
                    color: if night {
                        Color32::from_black_alpha(229)
                    } else {
                        Color32::from_rgba_unmultiplied(40, 30, 90, 115)
                    },
                };
                // CSS draws the outer shadow only outside the border box.
                for clip in [
                    Rect::from_min_max(screen.min, pos2(screen.right(), panel.top())),
                    Rect::from_min_max(pos2(screen.left(), panel.bottom()), screen.max),
                    Rect::from_min_max(pos2(screen.left(), panel.top()), panel.left_bottom()),
                    Rect::from_min_max(panel.right_top(), pos2(screen.right(), panel.bottom())),
                ] {
                    ui.painter()
                        .with_clip_rect(clip)
                        .add(shadow.as_shape(panel.shrink(30.), 0));
                }
                self.glass
                    .paint_rounded_sheet(ui.painter(), panel, night, 20);
                let left = panel.left() + 15.;
                let right = panel.right() - 15.;
                let top = panel.top() + 13.;
                let subrect = |y, h| Rect::from_min_max(pos2(left, y), pos2(right, y + h));
                if !view.emoticons.is_empty() {
                    let mut rail = subrect(top, 46.);
                    rail.max.x -= 118.;
                    let mut strip = ui.new_child(egui::UiBuilder::new().max_rect(rail));
                    strip.set_clip_rect(rail.expand(2.).intersect(ui.clip_rect()));
                    let previous = self.pack;
                    self.pack_tabs(&mut strip, view, &colors);
                    if self.pack != previous {
                        self.reset_scroll = true;
                    }
                    if let Some(pack) = view.emoticons.get(self.pack) {
                        let info = format!("{} · {}", pack.name, pack.emoticons.len());
                        let label = Rect::from_min_max(
                            rail.right_top() + vec2(10., 0.),
                            pos2(right, top + 38.),
                        );
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            info.clone(),
                            egui::FontId::proportional(12.5),
                            colors.dim,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(label.width());
                        let text = ui.painter().layout_job(job);
                        ui.painter().galley(
                            label.right_center() - vec2(text.size().x, text.size().y / 2.),
                            text,
                            colors.dim,
                        );
                        ui.interact(label, id.with("pack-name"), Sense::hover())
                            .on_hover_text(info);
                    }
                    ui.painter().hline(
                        panel.left() + 13. ..=panel.right() - 13.,
                        top + 46.5,
                        Stroke::new(1., colors.dim.gamma_multiply(0.25)),
                    );
                }
                let tr = |zh, en| if english { en } else { zh };
                if !warnings.is_empty() {
                    let row = subrect(top + tabs_height + 3., 32.);
                    let retry =
                        Rect::from_center_size(row.right_center() - vec2(35., 0.), vec2(70., 32.));
                    let detail = view.error.as_deref().unwrap_or(&warnings);
                    let label = if view.error.is_some() {
                        tr("表情未刷新", "Could not refresh")
                    } else if warnings.contains("个人表情") {
                        tr("个人表情加载失败", "Personal pack unavailable")
                    } else {
                        tr("直播表情加载失败", "Live pack unavailable")
                    };
                    let label = if enabled {
                        super::feedback::brief(label, detail)
                    } else {
                        tr("正在刷新表情…", "Refreshing…").into()
                    };
                    let ink = Ink::new(ui);
                    let area = Rect::from_min_max(row.min, retry.left_bottom() - vec2(6., 0.));
                    ui.painter()
                        .circle_filled(area.left_center() + vec2(6., 0.), 3., ink.rose);
                    line(
                        ui.painter(),
                        area.left_center() + vec2(16., 0.),
                        area.width() - 16.,
                        &label,
                        egui::FontId::proportional(12.5),
                        ink.rose,
                    );
                    let warning = ui.interact(area, id.with("warning"), Sense::hover());
                    warning.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &*label)
                    });
                    ui.ctx().accesskit_node_builder(warning.id, |n| {
                        n.set_description(warnings.as_str())
                    });
                    warning.on_hover_text(&warnings);
                    if refresh_button(ui, retry, enabled, tr("重试", "Retry")) {
                        send = Some(NativeChatAction::Refresh);
                    }
                }
                let body = Rect::from_min_max(
                    pos2(left, top + tabs_height + warn_height + 6.),
                    pos2(right, panel.bottom() - 15.),
                );
                let mut page = ui.new_child(egui::UiBuilder::new().max_rect(body));
                if let Some(pack) = view
                    .emoticons
                    .get(self.pack)
                    .filter(|p| !p.emoticons.is_empty())
                {
                    if self.selected_pack.is_none() {
                        self.selected_pack = Some(SelectedPack::from_pack(pack));
                    }
                    page.spacing_mut().item_spacing = vec2(4., 4.);
                    let mut scroll = egui::ScrollArea::vertical();
                    if std::mem::take(&mut self.reset_scroll) {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    scroll
                        .id_salt("stickers")
                        .max_height(body.height())
                        .show(&mut page, |ui| {
                            let tile_width = (ui.available_width() - 16.) / 5.;
                            // Keep offscreen buttons in tab order; catalog_icon loads only visible images.
                            for row in pack.emoticons.chunks(5) {
                                ui.horizontal(|ui| {
                                    for item in row {
                                        if self.sticker(
                                            ui, item, tile_width, enabled, english, &colors,
                                        ) {
                                            send = Some(NativeChatAction::SendEmoticon(
                                                item.emoticon_unique.clone(),
                                            ));
                                        }
                                    }
                                });
                            }
                        });
                } else {
                    let label = if !enabled {
                        tr("正在读取表情包…", "Loading emoticons…")
                    } else if view.error.is_some() {
                        tr("暂时无法读取表情包", "Cannot load emoticons")
                    } else {
                        tr("暂无可发送的表情包", "No available emoticons")
                    };
                    let c = body.center() - vec2(0., if warnings.is_empty() { 27. } else { 12. });
                    let ink = Ink::new(ui);
                    let at = c - vec2(0., 9.);
                    if !enabled && motion {
                        page.put(
                            Rect::from_center_size(at, vec2(28., 28.)),
                            egui::Spinner::new().color(ink.accent),
                        );
                    } else {
                        let p = page.painter();
                        p.circle_filled(at, 18., ink.accent.gamma_multiply(0.12));
                        p.circle_stroke(at, 17., Stroke::new(1., ink.accent.gamma_multiply(0.55)));
                        for dx in [-6., 6.] {
                            let eye = at + vec2(dx, -2.);
                            p.add(egui::Shape::line(
                                vec![
                                    eye + vec2(-2., -1.),
                                    eye + vec2(0., 0.8),
                                    eye + vec2(2., -1.),
                                ],
                                Stroke::new(1.45, ink.accent),
                            ));
                        }
                        p.hline(
                            at.x - 2. ..=at.x + 2.,
                            at.y + 6.,
                            Stroke::new(1.5, ink.accent),
                        );
                        p.circle_filled(at + vec2(14., -11.), 3.3, ink.rose);
                        p.circle_filled(at + vec2(19., -16.), 1.35, ink.accent);
                    }
                    let text = Rect::from_center_size(c + vec2(0., 25.), vec2(body.width(), 22.));
                    page.painter().text(
                        text.center(),
                        Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(14.),
                        ink.secondary,
                    );
                    page.interact(text, id.with("empty"), Sense::hover())
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
                        });
                    if warnings.is_empty()
                        && enabled
                        && refresh_button(
                            &mut page,
                            Rect::from_center_size(c + vec2(0., 61.), vec2(98., 32.)),
                            enabled,
                            tr("刷新", "Refresh"),
                        )
                    {
                        send = Some(NativeChatAction::Refresh);
                    }
                }
            });
        if open
            && area.response.clicked_elsewhere()
            && !ctx
                .read_response(Id::new(super::EMOTICONS_ID))
                .is_some_and(|r| r.clicked())
        {
            self.picker = false;
            ctx.request_repaint();
        }
        send
    }
}
