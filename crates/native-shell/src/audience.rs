//! Public audience ranking for the currently receiving account room.
use danmakuvoice::{AudienceSnapshot, AudienceTarget, AudienceUser, NativeRoomFrame};
use eframe::egui;

fn is_self(user: &AudienceUser, uid: Option<u64>) -> bool {
    !user.mystery && uid.is_some() && user.user_id == uid
}

fn count(data: &AudienceSnapshot, uid: Option<u64>) -> Option<String> {
    if !data.active || data.error.is_some() {
        return None;
    }
    match data.live_status {
        Some(0 | 2) => Some("0".into()),
        Some(1) => {
            let raw = data.rank_count_text.as_deref()?;
            if !data.users.iter().any(|user| is_self(user, uid)) {
                return Some(raw.into());
            }
            let amount = raw
                .trim_end_matches('+')
                .parse::<u128>()
                .ok()?
                .saturating_sub(1);
            Some(format!(
                "{}{}",
                amount,
                if raw.ends_with('+') { "+" } else { "" }
            ))
        }
        _ => None,
    }
}

fn visible<'a>(data: &'a AudienceSnapshot, uid: Option<u64>, query: &str) -> Vec<&'a AudienceUser> {
    if !data.active || data.live_status != Some(1) {
        return Vec::new();
    }
    let query = query.trim().to_lowercase();
    data.users
        .iter()
        .filter(|u| {
            !is_self(u, uid)
                && (query.is_empty()
                    || u.user_name.to_lowercase().contains(&query)
                    || (!u.mystery && u.user_id.is_some_and(|id| id.to_string().contains(&query))))
        })
        .collect()
}

fn header(ui: &mut egui::Ui, width: f32, total: &str, english: bool) {
    use egui::{Align2, FontFamily, FontId, vec2};
    let unit = if english { "watching" } else { "人在看" };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 42.), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, false, format!("{total} {unit}"))
    });
    let family = FontFamily::Name(crate::fonts::NUMERAL.into());
    let family = if ui.fonts(|f| f.definitions().families.contains_key(&family)) {
        family
    } else {
        FontFamily::Proportional
    };
    let p = ui.painter();
    let ink = crate::settings_ui::Ink::new(ui);
    let center = rect.left_center() + vec2(14., 0.);
    p.circle_filled(center, 12., ink.accent.gamma_multiply(0.12));
    for (offset, radius) in [((-3., -1.), 3.), ((3., 2.), 2.), ((3., -5.), 1.)] {
        p.circle_filled(center + vec2(offset.0, offset.1), radius, ink.accent);
    }
    p.text(
        rect.left_center() + vec2(36., 0.),
        Align2::LEFT_CENTER,
        if english { "Audience" } else { "观众榜" },
        FontId::proportional(18.),
        ink.text,
    );
    let unit = p.text(
        rect.right_center() - vec2(6., -4.),
        Align2::RIGHT_CENTER,
        unit,
        FontId::proportional(13.),
        ink.secondary,
    );
    let size = if total.chars().count() > 5 { 25. } else { 35. };
    p.text(
        egui::pos2(unit.left() - 8., rect.center().y - 2.),
        Align2::RIGHT_CENTER,
        total,
        FontId::new(size, family),
        ink.rose,
    );
}

/// Only a verified, public account gets a button. The hit identity includes
/// both the connection and the exact ranking, even across pointer down/up.
fn viewer_row(
    ui: &mut egui::Ui,
    user: &AudienceUser,
    target: Option<AudienceTarget>,
    texture: Option<egui::TextureId>,
    height: f32,
    english: bool,
) -> Option<egui::Response> {
    use egui::{Align2, FontId, Sense, Stroke, vec2};
    let tr = |zh, en| if english { en } else { zh };
    let ink = crate::settings_ui::Ink::new(ui);
    let (rect, base) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let uid = user.user_id.filter(|&id| id > 0 && !user.mystery);
    let name = &user.user_name;
    let p = ui.painter();
    let hit = target.map(|viewer| {
        let action = ui.interact(rect, ui.id().with(("rank-user", viewer)), Sense::click());
        let id = viewer.uid();
        let label = if english {
            format!("Viewer card · {name} · UID {id}")
        } else {
            format!("观众卡片 · {name} · UID {id}")
        };
        action.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        if action.hovered() || action.has_focus() {
            p.rect_filled(rect, 11., ink.accent.gamma_multiply(0.12));
            if action.has_focus() {
                p.rect_stroke(
                    rect,
                    11.,
                    Stroke::new(1., ink.accent),
                    egui::StrokeKind::Inside,
                );
            }
        }
        action.on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    if hit.is_none() {
        base.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, false, name));
    }
    let center = rect.left_center();
    if let Some(rank) = user.rank {
        p.text(
            center + vec2(13., 0.),
            Align2::CENTER_CENTER,
            rank.to_string(),
            FontId::proportional(11.),
            ink.quiet,
        );
    }
    danmaku_native_scene::lake_avatar(
        ui,
        center + vec2(44., 0.),
        15.,
        texture,
        crate::history::avatar_fallback_color(uid, name),
        1.,
    );
    let mut details = Vec::new();
    if let Some(level) = user.guard_level.filter(|_| !user.mystery) {
        match level {
            1 => details.push(tr("总督", "Governor").to_owned()),
            2 => details.push(tr("提督", "Admiral").to_owned()),
            3 => details.push(tr("舰长", "Captain").to_owned()),
            _ => (),
        }
    }
    if let Some(medal) = user.medal_name.as_ref().filter(|_| !user.mystery) {
        details.push(
            user.medal_level
                .map_or_else(|| medal.clone(), |level| format!("{medal} {level}")),
        );
    }
    let mut right = rect.right() - 5.;
    if hit.is_some() {
        let end = rect.right_center() - vec2(10., 0.);
        for dy in [-4., 4.] {
            p.line_segment(
                [end - vec2(2., dy), end + vec2(2., 0.)],
                Stroke::new(1.2, ink.accent),
            );
        }
        right -= 17.;
    }
    let left = center.x + 70.;
    let text = |value: &str, size: f32, color: egui::Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            value.to_owned(),
            FontId::proportional(size),
            color,
        );
        job.wrap.max_width = width.max(1.);
        job.wrap.max_rows = 1;
        p.layout_job(job)
    };
    if let Some(tag) = details.first() {
        let tag = text(tag, 11.5, ink.accent, (right - left) * 0.32);
        let badge = Align2::RIGHT_CENTER
            .anchor_size(egui::pos2(right, center.y), tag.size() + vec2(12., 6.));
        p.rect_filled(badge, 10., ink.accent.gamma_multiply(0.1));
        p.galley(badge.min + vec2(6., 3.), tag, ink.accent);
        right = badge.left() - 6.;
    }
    let available = right - left;
    let label = text(name, 14., ink.text, available);
    let mut pos = egui::pos2(left, center.y);
    if let Some(id) = uid {
        let line = format!("UID {id}");
        pos.y -= 8.;
        let sub = text(&line, 11.5, ink.secondary, rect.right() - left - 18.);
        p.galley(
            Align2::LEFT_CENTER
                .anchor_size(pos + vec2(0., 17.), sub.size())
                .min,
            sub,
            ink.secondary,
        );
        details.insert(0, line);
    }
    p.galley(
        Align2::LEFT_CENTER.anchor_size(pos, label.size()).min,
        label,
        ink.text,
    );
    if let Some(score) = user.score.as_ref().filter(|_| !user.mystery) {
        details.push(format!("{} {score}", tr("贡献", "Contribution")));
    }
    hit.map(|response| {
        response.on_hover_ui(|ui| {
            ui.set_max_width(300.);
            ui.strong(name);
            ui.label(details.join(" · "));
        })
    })
}

pub(crate) struct Access<'a> {
    pub room: &'a NativeRoomFrame,
    pub assets: &'a mut crate::emote_assets::Assets,
}

#[derive(Default)]
pub struct Pane {
    selected: Option<AudienceTarget>,
    restore: Option<u64>,
    refreshed: bool,
    session: Option<String>,
    query: String,
    last_requested: Option<usize>,
    pinned: bool,
    pub(super) glass: danmaku_native_scene::GlassBackdrop,
    pub(super) animated: bool,
    motion: crate::panel_motion::Motion,
    exit: Option<(String, egui::Rect, crate::panel_motion::Exit)>,
    leave_at: Option<f64>,
    anchor_hovered: bool,
    error: bool,
}

impl Pane {
    pub fn clear(&mut self) {
        *self = Self {
            glass: self.glass.clone(),
            animated: self.animated,
            ..Default::default()
        };
    }

    pub fn open(&self) -> bool {
        self.session.is_some()
    }

    pub fn restore_after_card(&mut self, uid: u64, refreshed: bool) {
        self.pinned = true;
        self.restore = Some(uid);
        self.refreshed = refreshed;
        self.leave_at = None;
    }

    pub fn show_feed(
        &mut self,
        ui: &mut egui::Ui,
        anchor: egui::Rect,
        owner: (&str, u64),
        feed: &danmakuvoice::AudienceFeed,
        english: bool,
        access: Option<Access<'_>>,
    ) -> Option<AudienceTarget> {
        let Some(data) = feed.snapshot() else {
            self.clear();
            return None;
        };
        self.selected = None;
        let request = self.show(ui, anchor, (owner.0, Some(owner.1)), &data, english, access);
        drop(data);
        if let Some(target) = self.selected.take() {
            self.session = None;
            self.exit = None;
            self.refreshed = false;
            return Some(target);
        }
        if let Some(more) = request {
            self.error = feed.request(more).is_err();
        }
        None
    }

    /// Return true for a subsequent page and false for an explicit refresh.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        anchor: egui::Rect,
        (session, uid): (&str, Option<u64>),
        data: &AudienceSnapshot,
        english: bool,
        mut access: Option<Access<'_>>,
    ) -> Option<bool> {
        let tr = |zh, en| if english { en } else { zh };
        if self.session.as_deref().is_some_and(|id| id != session)
            || self.exit.as_ref().is_some_and(|(id, _, _)| id != session)
        {
            self.clear();
        }
        let total = count(data, uid);
        if !data.active || total.as_deref() == Some("0") {
            self.clear();
            return None;
        }
        let label = format!(
            "{} {}",
            total.as_deref().unwrap_or("—"),
            tr("人在看", "watching")
        );
        let button = ui.put(anchor, egui::Button::new(label).frame(false));
        let hovered = button.hovered();
        let entered = hovered && !self.anchor_hovered;
        self.anchor_hovered = hovered;
        if self.restore.is_some() {
            self.session = Some(session.to_owned());
            self.exit = None;
        }
        let toggle_close = button.clicked() && self.pinned;
        if !toggle_close && (button.clicked() || entered) {
            if !self.open() {
                self.exit = None;
                self.session = Some(session.to_owned());
            }
            if button.clicked() {
                button.request_focus();
                self.pinned = true;
            }
        }
        let ctx = ui.ctx().clone();
        let id = egui::Id::new(("audience", session));
        let layer = egui::LayerId::new(egui::Order::Foreground, id);
        let now = ctx.input(|i| i.time);
        let pose = self.motion.frame(
            crate::panel_motion::Panel::Audience,
            self.open(),
            now,
            !self.animated,
        );
        if pose.moving {
            crate::pacing::animate(&ctx);
        }
        let night = ui.visuals().dark_mode;
        if !self.open() {
            if pose.moving
                && let Some((_, rect, exit)) = &self.exit
            {
                ctx.set_transform_layer(layer, pose.transform(*rect));
                let mut painter = ctx.layer_painter(layer);
                painter.set_opacity(pose.opacity);
                self.glass.paint_rounded_sheet(&painter, *rect, night, 20);
                exit.paint(&painter, rect.min, pose.opacity);
            } else {
                self.exit = None;
                ctx.set_transform_layer(layer, Default::default());
            }
            return None;
        }
        let mut close = toggle_close;
        let mut search_editing = false;
        let style = ui.style().clone();
        let mut request = None;
        let bounds = ctx.content_rect();
        let pos = bounds.min
            + egui::vec2(
                (bounds.width() - 362.).clamp(12., 92.),
                (bounds.height() - 418.)
                    .clamp(52., 190.)
                    .max(anchor.bottom() - bounds.top() + 4.),
            );
        let width = (bounds.width() - 54.).clamp(1., 320.);
        let last = ctx
            .memory(|m| m.area_rect(id))
            .unwrap_or_else(|| egui::Rect::from_min_size(pos, egui::vec2(width + 30., 262.)));
        ctx.set_transform_layer(layer, pose.transform(last));
        let shield =
            egui::Rect::from_min_max(egui::pos2(bounds.left(), anchor.bottom()), bounds.max);
        egui::Area::new(id.with("outside"))
            .order(egui::Order::Middle)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(shield.min)
            .show(&ctx, |ui| {
                ui.allocate_exact_size(
                    shield.size(),
                    egui::Sense::click() - egui::Sense::focusable_noninteractive(),
                );
            });
        let panel = egui::Area::new(id)
            .order(layer.order)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(pos)
            .show(&ctx, |area| {
                let mut p = area.painter().clone();
                p.set_opacity(pose.opacity);
                self.glass.paint_rounded_sheet(&p, last, night, 20);
                let first = crate::panel_motion::first(area);
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 19,
                        right: 11,
                        top: 15,
                        bottom: 12,
                    })
                    .show(area, |ui| {
                        ui.set_style(style);
                        crate::settings_ui::apply(ui);
                        ui.set_width(width);
                        header(ui, width, total.as_deref().unwrap_or("—"), english);
                        if data.error.is_some() || self.error {
                            ui.label(tr("观众数据获取失败", "Could not fetch audience data"));
                            if data.updated_at_ms.is_some() {
                                ui.label(tr(
                                    "显示上次获取的名单",
                                    "Showing the last available list",
                                ));
                            }
                            if ui
                                .add_enabled(!data.loading, egui::Button::new(tr("重试", "Retry")))
                                .clicked()
                            {
                                self.error = false;
                                request =
                                    Some(self.last_requested == Some(data.page) && data.has_more);
                            }
                        } else if data.live_status.is_none() {
                            ui.label(tr("正在获取直播状态…", "Checking live status…"));
                        }
                        if self.refreshed {
                            ui.weak(tr(
                                "观众榜已更新，请重新选择。",
                                "Audience updated. Select a viewer again.",
                            ));
                        }
                        let response = ui
                            .horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.;
                                let buttons = if english { (70., 55.) } else { (48., 48.) };
                                let width = (width - buttons.0 - buttons.1 - 14.).max(40.);
                                let label = tr("搜索用户名或 UID", "Search name or UID");
                                let response = ui.add_sized(
                                    [width, 34.],
                                    crate::pacing::text(
                                        egui::TextEdit::singleline(&mut self.query)
                                            .id_salt(("audience-search", session))
                                            .margin(egui::Margin::symmetric(10, 4))
                                            .vertical_align(egui::Align::Center)
                                            .desired_width((width - 20.).max(1.))
                                            .char_limit(100)
                                            .hint_text(label),
                                    ),
                                );
                                search_editing = response.has_focus() || response.lost_focus();
                                response.ctx.accesskit_node_builder(response.id, |node| {
                                    node.set_label(label)
                                });
                                ui.spacing_mut().button_padding.x = 5.;
                                if ui
                                    .add_enabled_ui(!data.loading, |ui| {
                                        ui.add_sized(
                                            [buttons.0, 32.],
                                            egui::Button::new(tr("刷新", "Refresh"))
                                                .corner_radius(16.),
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.last_requested = None;
                                    self.error = false;
                                    self.refreshed = false;
                                    request = Some(false);
                                }
                                close |= ui
                                    .add_sized(
                                        [buttons.1, 32.],
                                        egui::Button::new(tr("收起", "Hide"))
                                            .frame_when_inactive(false)
                                            .corner_radius(16.),
                                    )
                                    .clicked();
                                response
                            })
                            .inner;
                        self.pinned |= response.has_focus();
                        let users = visible(data, uid, &self.query);
                        if users.is_empty() {
                            ui.label(if !self.query.trim().is_empty() {
                                tr("没有匹配的用户", "No matching viewers")
                            } else if data.loading {
                                tr("正在获取观众数据…", "Loading audience…")
                            } else {
                                tr("暂时没有公开的在线观众", "No public viewers yet")
                            });
                        }
                        ui.add_space(2.);
                        ui.spacing_mut().item_spacing.y = 2.;
                        let row_height = 42.;
                        let gap = ui.spacing().item_spacing.y;
                        let available = (bounds.bottom() - pos.y - 195.).clamp(36., 265.);
                        let stride = row_height + gap;
                        // End on the last complete row while at rest. A clipped
                        // name and a floating half avatar look like a broken row.
                        let height = (((available + gap) / stride).floor() * stride - gap)
                            .max(row_height.min(available));
                        let scroll = egui::ScrollArea::vertical()
                            .id_salt(("audience-list", session))
                            .max_height(height)
                            .show_rows(ui, row_height, users.len(), |ui, range| {
                                for user in &users[range] {
                                    let target = access.as_ref().and_then(|source| {
                                        let id = user.user_id.filter(|_| !user.mystery)?;
                                        AudienceTarget::select(source.room, data, id)
                                    });
                                    let texture = (!user.mystery && data.error.is_none())
                                        .then(|| {
                                            access
                                                .as_mut()?
                                                .assets
                                                .texture(ui.ctx(), user.avatar_url.as_deref()?)
                                        })
                                        .flatten();
                                    let restore =
                                        target.is_some_and(|t| self.restore == Some(t.uid()));
                                    if let Some(row) =
                                        viewer_row(ui, user, target, texture, row_height, english)
                                    {
                                        if restore {
                                            row.request_focus();
                                            row.scroll_to_me(None);
                                            self.restore = None;
                                        }
                                        if row.clicked() {
                                            self.selected = target;
                                        }
                                    }
                                }
                            });
                        if self.restore.take().is_some() {
                            response.request_focus();
                        }
                        if scroll.content_size.y
                            - scroll.state.offset.y
                            - scroll.inner_rect.height()
                            <= 180.
                            && self.query.trim().is_empty()
                            && data.has_more
                            && !data.loading
                            && data.error.is_none()
                            && request.is_none()
                            && self.last_requested != Some(data.page)
                        {
                            self.last_requested = Some(data.page);
                            request = Some(true);
                        }
                        ui.add_space(3.);
                        ui.separator();
                        ui.add_space(3.);
                        ui.vertical_centered(|ui| {
                            ui.weak(if data.limit_reached {
                                tr("仅显示前 1000 位", "Showing the first 1,000")
                            } else {
                                tr(
                                    "B站只公开部分在线观众",
                                    "Only some viewers are publicly listed",
                                )
                            })
                        });
                    });
                first
            });
        let rect = panel.response.rect;
        let inside = |pos| anchor.contains(pos) || (pose.transform(rect) * rect).contains(pos);
        let hover = ctx.pointer_hover_pos().is_some_and(inside);
        let escape = !search_editing
            && ctx.input_mut(|i| {
                i.focused
                    && !i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Ime(_)
                                | egui::Event::Key {
                                    key: egui::Key::Escape,
                                    repeat: true,
                                    ..
                                }
                        )
                    })
                    && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
            });
        // A captured click can be followed by PointerGone in the same
        // frame. Only the actual press location can dismiss the panel.
        let outside = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::PointerButton { pos, pressed: true, .. } if !inside(*pos))
            })
        });
        if self.pinned || hover {
            self.leave_at = None;
        } else {
            self.leave_at.get_or_insert(now + 0.350);
            ctx.request_repaint_after(std::time::Duration::from_millis(350));
        }
        let layer_ui = ui.new_child(egui::UiBuilder::new().layer_id(layer));
        if close || escape || outside || self.leave_at.is_some_and(|t| now >= t) {
            let snapshot = crate::panel_motion::Exit::capture(&layer_ui, panel.inner, rect.min);
            let motion = std::mem::take(&mut self.motion);
            self.clear();
            self.motion = motion;
            self.motion.frame(
                crate::panel_motion::Panel::Audience,
                false,
                now,
                !self.animated,
            );
            self.exit = Some((session.to_owned(), rect, snapshot));
            self.anchor_hovered = hovered;
            if escape || close {
                button.request_focus();
            }
            ctx.request_repaint();
            return None;
        }
        crate::panel_motion::fade(&layer_ui, panel.inner, pose.opacity);
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};

    fn viewer(id: u64, name: &str, mystery: bool) -> AudienceUser {
        AudienceUser {
            user_id: Some(id),
            user_name: name.into(),
            mystery,
            rank: None,
            avatar_url: None,
            score: None,
            guard_level: None,
            medal_name: None,
            medal_level: None,
        }
    }

    fn sample() -> AudienceSnapshot {
        AudienceSnapshot {
            active: true,
            live_status: Some(1),
            rank_count_text: Some("100+".into()),
            users: vec![
                viewer(12, "主播", false),
                viewer(13, "主播同名", false),
                viewer(12, "神秘人", true),
            ],
            updated_at_ms: Some(1),
            page: 1,
            has_more: true,
            ..Default::default()
        }
    }

    #[test]
    fn displayed_rank_uses_only_public_identity_and_preserves_bounds() {
        let mut data = sample();
        data.watched_count = Some(8900);
        assert_eq!(count(&data, Some(12)).as_deref(), Some("99+"));
        assert_eq!(count(&data, Some(72)).as_deref(), Some("100+"));
        assert_eq!(visible(&data, Some(12), "13")[0].user_name, "主播同名");
        assert_eq!(visible(&data, Some(12), "主播").len(), 1);
        assert!(visible(&data, Some(12), "12").is_empty());
        assert_eq!(visible(&data, Some(12), "神秘人").len(), 1);
        data.error = Some("synthetic".into());
        assert_eq!(count(&data, Some(12)), None);
        assert_eq!(visible(&data, Some(12), "").len(), 2);
        data.error = None;
        for status in [0, 2] {
            data.live_status = Some(status);
            assert_eq!(count(&data, None).as_deref(), Some("0"));
            assert!(visible(&data, None, "").is_empty());
        }
        data.live_status = None;
        assert_eq!(count(&data, None), None);
        data.active = false;
        assert!(visible(&data, None, "").is_empty());
    }

    struct Screen {
        ctx: egui::Context,
        pane: Pane,
        texts: Vec<(String, Pos2)>,
    }

    impl Screen {
        fn frame(
            &mut self,
            session: &str,
            data: &AudienceSnapshot,
            events: Vec<Event>,
        ) -> Option<bool> {
            let mut request = None;
            let mut out = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 520.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    request = self.pane.show(
                        ui,
                        Rect::from_min_size(egui::pos2(30., 25.), vec2(144., 28.)),
                        (session, Some(12)),
                        data,
                        false,
                        None,
                    );
                },
            );
            self.texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().into(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect();
            out.textures_delta.clear();
            request
        }
        fn point(&self, label: &str) -> Pos2 {
            self.texts
                .iter()
                .find(|(s, _)| s == label)
                .unwrap_or_else(|| panic!("missing {label}: {:?}", self.texts))
                .1
        }
        fn click(&mut self, label: &str, data: &AudienceSnapshot) -> Vec<bool> {
            let pos = self.point(label);
            [true, false]
                .into_iter()
                .filter_map(|pressed| {
                    self.frame(
                        "A",
                        data,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    )
                })
                .collect()
        }
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn opening_the_lake_rank_requests_the_next_engine_page_once_and_retires_with_its_room() {
        let (feed, state, mut requests) = danmakuvoice::AudienceFeed::test_channel(sample());
        let mut pane = Pane::default();
        let ctx = egui::Context::default();
        let anchor = Rect::from_min_size(egui::pos2(30., 25.), vec2(144., 28.));
        let mut draw = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 520.))),
                    ..Default::default()
                },
                |ui| {
                    pane.show_feed(ui, anchor, ("A", 12), &feed, true, None);
                },
            );
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(draw(vec![]).iter().any(|s| s == "99+ watching"));
        assert!(requests.try_recv().is_err());
        for pressed in [true, false] {
            draw(vec![
                Event::PointerMoved(anchor.center()),
                Event::PointerButton {
                    pos: anchor.center(),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(requests.try_recv(), Ok(true));
        assert!(requests.try_recv().is_err());
        state.send_modify(|s| {
            s.users.push(viewer(663, "下一页观众", false));
            s.page = 2;
            s.has_more = false;
        });
        assert!(draw(vec![]).iter().any(|s| s == "下一页观众"));
        assert!(requests.try_recv().is_err());
        drop(requests);
        assert!(!draw(vec![]).iter().any(|s| s == "下一页观众"));
        assert!(!pane.open());
    }

    #[test]
    fn rank_list_scrolls_without_moving_the_search_or_count() {
        let mut screen = Screen {
            ctx: Default::default(),
            pane: Default::default(),
            texts: Vec::new(),
        };
        let mut data = sample();
        data.users = (1..=80)
            .map(|i| viewer(100 + i, &format!("rank-{i}"), false))
            .collect();
        screen.frame("A", &data, vec![]);
        screen.click("100+ 人在看", &data);
        screen.frame("A", &data, vec![]);
        let count = screen.point("100+ 人在看");
        let search = screen.point("搜索用户名或 UID");
        let pos = screen.point("rank-2");
        for _ in 0..8 {
            screen.frame(
                "A",
                &data,
                vec![
                    Event::PointerMoved(pos),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., -112.),
                        phase: egui::TouchPhase::Move,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(screen.pane.open());
        assert!(!screen.texts.iter().any(|(s, _)| s == "rank-1"));
        assert!(screen.texts.iter().any(|(s, _)| {
            s.strip_prefix("rank-")
                .and_then(|v| v.parse::<usize>().ok())
                .is_some_and(|n| n > 5)
        }));
        assert_eq!(screen.point("100+ 人在看"), count);
        assert_eq!(screen.point("搜索用户名或 UID"), search);
    }

    #[test]
    fn anchor_click_survives_same_frame_pointer_exit_and_outside_press_still_dismisses() {
        let data = sample();
        let mut screen = Screen {
            ctx: Default::default(),
            pane: Pane::default(),
            texts: Vec::new(),
        };
        screen.frame("A", &data, vec![]);
        let click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![
                Event::PointerMoved(pos),
                button(true),
                button(false),
                Event::PointerGone,
            ]
        };
        let pos = screen.point("99+ 人在看");
        screen.frame("A", &data, click(pos));
        assert!(screen.pane.open() && screen.pane.pinned);
        screen.frame("A", &data, vec![]);
        screen.point("神秘人");
        screen.frame("A", &data, click(egui::pos2(610., 100.)));
        assert!(!screen.pane.open());
    }

    #[test]
    fn escape_on_anchor_stays_closed_across_update() {
        let mut screen = Screen {
            ctx: Default::default(),
            pane: Default::default(),
            texts: Vec::new(),
        };
        let mut data = sample();
        screen.frame("A", &data, vec![]);
        screen.click("99+ 人在看", &data);
        assert!(screen.pane.open());
        screen.frame(
            "A",
            &data,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!screen.pane.open());
        let focus = screen.ctx.memory(|memory| memory.focused());
        assert!(focus.is_some());
        data.rank_count_text = Some("101+".into());
        screen.frame("A", &data, vec![]);
        assert!(!screen.pane.open());
        assert_eq!(screen.ctx.memory(|memory| memory.focused()), focus);
        screen.frame(
            "A",
            &data,
            vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(screen.pane.open());
    }

    #[test]
    #[cfg(feature = "qa-fixtures")]
    fn late_room_page_cannot_replace_new_rooms_empty_list() {
        let mut screen = Screen {
            ctx: Default::default(),
            pane: Default::default(),
            texts: Vec::new(),
        };
        let (old, late, mut requests) = danmakuvoice::AudienceFeed::test_channel(sample());
        let old_data = old.snapshot().unwrap().clone();
        screen.frame("A", &old_data, vec![]);
        for more in screen.click("99+ 人在看", &old_data) {
            old.request(more).unwrap();
        }
        assert_eq!(requests.try_recv(), Ok(true));
        let mut empty = sample();
        empty.users.clear();
        empty.has_more = false;
        let (new, _, _incoming) = danmakuvoice::AudienceFeed::test_channel(empty);
        screen.frame("B", &new.snapshot().unwrap(), vec![Event::PointerGone]);
        let anchor = screen.point("100+ 人在看");
        for pressed in [true, false] {
            screen.frame(
                "B",
                &new.snapshot().unwrap(),
                vec![
                    Event::PointerMoved(anchor),
                    Event::PointerButton {
                        pos: anchor,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        late.send_modify(|state| {
            state.users.push(viewer(444, "迟到的观众", false));
            state.page = 2;
        });
        assert_eq!(screen.frame("B", &new.snapshot().unwrap(), vec![]), None);
        screen.point("暂时没有公开的在线观众");
        assert!(!screen.texts.iter().any(|(s, _)| s == "迟到的观众"));
    }

    #[test]
    fn native_rank_button_search_paging_failure_and_room_switch() {
        let mut screen = Screen {
            ctx: Default::default(),
            pane: Default::default(),
            texts: Vec::new(),
        };
        let mut data = sample();
        screen.frame("A", &data, vec![]);
        let pages = screen.click("99+ 人在看", &data);
        assert!(screen.pane.open() && screen.pane.pinned);
        assert_eq!(pages, [true]);
        screen.frame("A", &data, vec![]);
        screen.point("主播同名");
        screen.point("神秘人");
        screen.click("搜索用户名或 UID", &data);
        screen.frame("A", &data, vec![Event::Text("13".into())]);
        assert_eq!(screen.pane.query, "13");
        screen.point("主播同名");
        assert!(!screen.texts.iter().any(|(s, _)| s == "神秘人"));
        data.error = Some("synthetic".into());
        screen.frame("A", &data, vec![]);
        screen.point("显示上次获取的名单");
        screen.point("主播同名");
        assert_eq!(screen.click("重试", &data), [true]);
        data = sample();
        data.users = vec![viewer(77, "主播同名", false)];
        assert_eq!(screen.frame("B", &data, vec![]), None);
        assert!(!screen.pane.open());
        assert!(screen.pane.query.is_empty());
        assert!(!screen.texts.iter().any(|(s, _)| s == "主播同名"));
    }
}
