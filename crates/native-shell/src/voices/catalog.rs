//! A saved connection owns its own filter and saved-state markers.
use super::{SavedConnection, VoiceAction};
use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_sounds::LakeAudition;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Shape, Stroke, Ui, vec2};

pub(super) fn show(
    ui: &mut Ui,
    connection: &SavedConnection,
    catalog: &[(String, String)],
    english: bool,
    enabled: bool,
    revision: u64,
) -> Option<VoiceAction> {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let key = ui.id().with("catalog-search");
    let mut search = ui
        .data(|data| data.get_temp::<String>(key))
        .unwrap_or_default();
    let mut action = None;
    ui.add_space(3.);
    ui.add(
        egui::Label::new(
            egui::RichText::new(&connection.name)
                .size(13.)
                .color(ink.secondary),
        )
        .truncate(),
    )
    .on_hover_text(&connection.name);
    if catalog.is_empty() {
        settings_ui::hint(ui, tr("暂无可选声音", "No voices available."));
        return None;
    }
    ui.add_enabled_ui(enabled, |ui| {
        let label = tr("搜索声音", "Search voices");
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x - 60.).max(80.);
            let field = ui.add_sized(
                vec2(width, 34.),
                crate::pacing::text(
                    egui::TextEdit::singleline(&mut search)
                        .id(key.with("input"))
                        .margin(egui::Margin::symmetric(9, 7))
                        .hint_text(label),
                ),
            );
            field
                .ctx
                .accesskit_node_builder(field.id, |node| node.set_label(label));
            if ui
                .add_enabled(
                    !search.is_empty(),
                    egui::Button::new(egui::RichText::new(tr("清除", "Clear")).color(ink.accent))
                        .min_size(vec2(60., 34.))
                        .frame_when_inactive(false),
                )
                .clicked()
            {
                search.clear();
                field.request_focus();
            }
        });
        let query = search.trim().to_lowercase();
        ui.data_mut(|data| data.insert_temp(key, search));
        let mut found = false;
        for (voice, label) in catalog {
            if !query.is_empty()
                && !label.to_lowercase().contains(&query)
                && !voice.to_lowercase().contains(&query)
            {
                continue;
            }
            found = true;
            let added = connection.saved_voices.contains(voice);
            let title = format!("{} · {label}", tr("试听", "Preview"));
            let add = if added {
                tr("已添加", "Added")
            } else {
                tr("添加", "Add")
            };
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
            let target = Rect::from_min_max(row.right_top() - vec2(72., 0.), row.max);
            let body = row.with_max_x(target.left() - 6.);
            let play = ui.interact(body, ui.id().with(("play", voice)), Sense::click());
            let save = ui.interact(
                target,
                ui.id().with(("add", voice)),
                if added {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            play.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &title)
            });
            save.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled() && !added, add)
            });
            save.ctx
                .accesskit_node_builder(save.id, |node| node.set_description(label.as_str()));
            if (play.gained_focus() || save.gained_focus()) && !ui.clip_rect().contains_rect(row) {
                ui.scroll_to_rect(row, None);
            }
            if play.clicked() {
                action = Some(VoiceAction::Audition(LakeAudition::Catalog {
                    connection: connection.id.clone(),
                    voice: voice.clone(),
                }));
            }
            if save.clicked() && !added {
                action = Some(VoiceAction::AddCatalog(
                    revision,
                    connection.id.clone(),
                    voice.clone(),
                ));
            }
            if !ui.is_rect_visible(row) {
                continue;
            }
            let p = ui.painter();
            let c = body.left_center() + vec2(17., 0.);
            let hot = play.hovered() || play.has_focus();
            if hot {
                p.rect_filled(body, 12., ink.wash);
            }
            p.circle_stroke(c, 11., Stroke::new(1.2, ink.accent));
            p.circle_filled(c + vec2(8., -7.5), 2.1, ink.rose);
            p.add(Shape::convex_polygon(
                vec![c + vec2(-2.5, -4.5), c + vec2(5., 0.), c + vec2(-2.5, 4.5)],
                ink.accent,
                Stroke::NONE,
            ));
            settings_ui::line(
                p,
                c + vec2(20., 0.),
                body.width() - 42.,
                &title,
                FontId::proportional(13.5),
                if hot { ink.accent } else { ink.text },
            );
            if !added {
                p.rect_filled(
                    target.shrink2(vec2(0., 3.)),
                    17.,
                    ink.accent
                        .gamma_multiply(if save.hovered() || save.has_focus() {
                            0.20
                        } else {
                            0.10
                        }),
                );
            }
            p.text(
                target.center(),
                Align2::CENTER_CENTER,
                add,
                FontId::proportional(13.),
                if added { ink.live } else { ink.accent },
            );
            ink.focus(ui, body, &play);
            ink.focus(ui, target, &save);
            play.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(title);
            if !added {
                save.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{add} · {label}"));
            }
        }
        if !found {
            settings_ui::hint(
                ui,
                tr(
                    "没有匹配的声音，请更换关键词或清除搜索。",
                    "No matching voices. Try another name or clear the search.",
                ),
            );
        }
    });
    action
}
