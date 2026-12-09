use super::{ChatView, Composer, SelectedPack};
use eframe::egui::{
    self, Align2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
pub(crate) fn tab_id(index: usize) -> Id {
    Id::new(("chat-pack", index))
}
pub(crate) fn item_id(token: &str) -> Id {
    Id::new(("chat-item", token))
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
impl Composer {
    fn catalog_icon(
        &mut self,
        ui: &Ui,
        rect: Rect,
        url: Option<&str>,
        size: f32,
        color: Color32,
        hover: f32,
    ) {
        if !ui.is_rect_visible(rect) {
            return;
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
        } else {
            fallback(ui, rect, color, 24.);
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
                        self.catalog_icon(ui, r, cover, 28., colors.dim, 0.);
                        if tab.clicked() {
                            next = Some(i);
                        }
                        if tab.has_focus() {
                            ui.painter().rect_stroke(
                                r,
                                12,
                                Stroke::new(2., colors.accent),
                                StrokeKind::Inside,
                            );
                            ui.memory_mut(|m| {
                                m.set_focus_lock_filter(
                                    tab.id,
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
        self.catalog_icon(&tile, r, item.url.as_deref(), 48., colors.dim, hover);
        response.clicked()
    }
    pub(super) fn show_picker(
        &mut self,
        parent: &Ui,
        view: &ChatView,
        english: bool,
        enabled: bool,
        night: bool,
        motion: bool,
    ) -> Option<String> {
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
        let warn_height = if warnings.is_empty() { 0. } else { 24. };
        let items = view
            .emoticons
            .get(self.pack)
            .map_or(0, |p| p.emoticons.len());
        let grid_height = if items == 0 {
            120.
        } else {
            items.div_ceil(5) as f32 * 62. - 4.
        };
        let height = (34. + tabs_height + warn_height + grid_height)
            .min((screen.height() - 180.).clamp(1., 380.));
        let end =
            screen.right_bottom() - vec2(if screen.width() <= 600. { 12. } else { 96. }, 104.);
        let panel = Rect::from_min_size(end - vec2(width, height), vec2(width, height));
        let colors = Colors {
            dim: if night {
                Color32::from_rgba_unmultiplied(245, 242, 248, 107)
            } else {
                Color32::from_rgba_unmultiplied(42, 35, 64, 133)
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
        let progress = if motion {
            self.opened_at.map_or(1., |start| {
                ((ctx.input(|i| i.time) - start) / 0.3).clamp(0., 1.) as f32
            })
        } else {
            1.
        };
        if progress < 1. {
            ctx.request_repaint();
        } else {
            self.opened_at = None;
        }
        let pose = crate::drawer_motion::ease(progress, (0.3, 1.3), (0.5, 1.));
        let id = Id::new("chat-emoticons");
        let layer = egui::LayerId::new(egui::Order::Foreground, id);
        let scale = 0.98 + 0.02 * pose;
        ctx.set_transform_layer(
            layer,
            egui::emath::TSTransform::new(
                panel.center().to_vec2() * (1. - scale) + vec2(0., 8. * (1. - pose)),
                scale,
            ),
        );
        let mut send = None;
        // The legacy transparent scrim covers the lake, leaving chrome and the footer available.
        let shield = Rect::from_min_max(
            screen.min + vec2(0., 40.),
            pos2(screen.right(), parent.max_rect().top()),
        );
        if shield.is_positive() {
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
            .fixed_pos(panel.min)
            .default_size(panel.size())
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(panel.size());
                ui.set_opacity(pose.clamp(0., 1.));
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
                    let mut strip =
                        ui.new_child(egui::UiBuilder::new().max_rect(subrect(top, 46.)));
                    let previous = self.pack;
                    self.pack_tabs(&mut strip, view, &colors);
                    if self.pack != previous {
                        self.reset_scroll = true;
                    }
                    ui.painter().hline(
                        panel.left() + 13. ..=panel.right() - 13.,
                        top + 46.5,
                        Stroke::new(1., colors.dim.gamma_multiply(0.25)),
                    );
                }
                if !warnings.is_empty() {
                    let r = Rect::from_min_size(
                        pos2(right - 18., top + tabs_height + 6.),
                        vec2(18., 18.),
                    );
                    ui.painter()
                        .circle_stroke(r.center(), 7., Stroke::new(1., colors.accent));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "!",
                        egui::FontId::proportional(12.),
                        colors.accent,
                    );
                    ui.interact(r, id.with("warning"), Sense::hover())
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &warnings)
                        });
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
                        .show_rows(
                            &mut page,
                            58.,
                            pack.emoticons.len().div_ceil(5),
                            |ui, rows| {
                                let tile_width = (ui.available_width() - 16.) / 5.;
                                for row in rows {
                                    ui.horizontal(|ui| {
                                        for item in pack.emoticons.iter().skip(row * 5).take(5) {
                                            if self.sticker(
                                                ui, item, tile_width, enabled, english, &colors,
                                            ) {
                                                send = Some(item.emoticon_unique.clone());
                                            }
                                        }
                                    });
                                }
                            },
                        );
                } else {
                    let label = if !enabled {
                        if english {
                            "Loading emoticons…"
                        } else {
                            "正在读取表情包…"
                        }
                    } else {
                        view.error.as_deref().unwrap_or(if english {
                            "No available emoticons"
                        } else {
                            "暂无可发送的表情包"
                        })
                    };
                    page.interact(body, id.with("empty"), Sense::hover())
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
                        });
                    if enabled {
                        fallback(&page, body, colors.dim.gamma_multiply(0.6), 22.);
                    } else {
                        page.put(
                            Rect::from_center_size(body.center(), vec2(20., 20.)),
                            egui::Spinner::new(),
                        );
                    }
                }
            });
        if area.response.clicked_elsewhere()
            && !ctx
                .read_response(Id::new(super::EMOTICONS_ID))
                .is_some_and(|r| r.clicked())
        {
            self.picker = false;
        }
        send
    }
}
