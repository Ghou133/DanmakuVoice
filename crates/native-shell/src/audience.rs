//! Public audience ranking for the currently receiving account room.
use danmakuvoice::{AudienceSnapshot, AudienceUser};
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

fn header(ui: &mut egui::Ui, width: f32, total: &str, unit: &str, night: bool) {
    use egui::{Align2, FontFamily, FontId, vec2};
    let (rect, response) = ui.allocate_exact_size(vec2(width, 52.), egui::Sense::hover());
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
    p.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        "WATCHING NOW",
        FontId::new(11.5, family.clone()),
        ui.visuals().weak_text_color(),
    );
    let unit = p.text(
        rect.right_bottom(),
        Align2::RIGHT_BOTTOM,
        unit,
        FontId::proportional(15.),
        ui.visuals().text_color(),
    );
    let ink = if night {
        egui::Color32::from_rgb(242, 167, 195)
    } else {
        egui::Color32::from_rgb(184, 74, 122)
    };
    p.text(
        unit.left_bottom() - vec2(8., 0.),
        Align2::RIGHT_BOTTOM,
        total,
        FontId::new(52., family),
        ink,
    );
}

#[derive(Default)]
pub struct Pane {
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

    pub fn show_feed(
        &mut self,
        ui: &mut egui::Ui,
        anchor: egui::Rect,
        session: &str,
        uid: u64,
        feed: &danmakuvoice::AudienceFeed,
        english: bool,
    ) {
        let Some(data) = feed.snapshot() else {
            self.clear();
            return;
        };
        let request = self.show(ui, anchor, session, Some(uid), &data, english);
        drop(data);
        if let Some(more) = request {
            self.error = feed.request(more).is_err();
        }
    }

    /// Return true for a subsequent page and false for an explicit refresh.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        anchor: egui::Rect,
        session: &str,
        uid: Option<u64>,
        data: &AudienceSnapshot,
        english: bool,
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
            ctx.request_repaint();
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
        let style = ui.style().clone();
        let mut request = None;
        let bounds = ctx.content_rect();
        let pos = bounds.min
            + egui::vec2(
                (bounds.width() - 362.).clamp(12., 92.),
                (bounds.height() - 200.).clamp(52., 190.),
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
                        ui.set_width(width);
                        header(
                            ui,
                            width,
                            total.as_deref().unwrap_or("—"),
                            tr("人在看", "watching"),
                            night,
                        );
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
                        let response = ui
                            .horizontal(|ui| {
                                let response = ui.add(crate::pacing::text(
                                    egui::TextEdit::singleline(&mut self.query)
                                        .id_salt(("audience-search", session))
                                        .desired_width((width - 78.).max(1.))
                                        .char_limit(100)
                                        .hint_text(tr("搜索用户名或 UID", "Search name or UID")),
                                ));
                                close |= ui.small_button(tr("关闭", "Close")).clicked();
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
                        let row_height = 40.;
                        let scroll = egui::ScrollArea::vertical()
                            .id_salt(("audience-list", session))
                            .max_height((bounds.bottom() - pos.y - 195.).clamp(36., 265.))
                            .show_rows(ui, row_height, users.len(), |ui, range| {
                                for user in &users[range] {
                                    ui.horizontal(|ui| {
                                        ui.set_min_height(row_height);
                                        if let Some(rank) = user.rank {
                                            ui.add_sized(
                                                [22., row_height],
                                                egui::Label::new(
                                                    egui::RichText::new(rank.to_string()).italics(),
                                                ),
                                            );
                                        }
                                        let (avatar, _) = ui.allocate_exact_size(
                                            egui::Vec2::splat(30.),
                                            egui::Sense::hover(),
                                        );
                                        let uid = user.user_id.filter(|_| !user.mystery);
                                        danmaku_native_scene::fallback_avatar(
                                            ui.painter(),
                                            avatar.center(),
                                            15.,
                                            crate::history::avatar_fallback_color(
                                                uid,
                                                &user.user_name,
                                            ),
                                            1.,
                                        );
                                        let name =
                                            ui.add(egui::Label::new(&user.user_name).truncate());
                                        if !user.mystery
                                            && let Some(id) = user.user_id
                                        {
                                            name.on_hover_text(format!("UID {id}"));
                                        }
                                        let tag = match user.guard_level {
                                            Some(1) => Some(tr("总督", "Governor")),
                                            Some(2) => Some(tr("提督", "Admiral")),
                                            Some(3) => Some(tr("舰长", "Captain")),
                                            _ => user.medal_name.as_deref(),
                                        };
                                        if let Some(tag) = tag {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let ink = ui.visuals().weak_text_color();
                                                    egui::Frame::NONE
                                                        .corner_radius(9)
                                                        .stroke((1., ink.gamma_multiply(0.55)))
                                                        .inner_margin(egui::Margin::symmetric(6, 1))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                egui::RichText::new(tag)
                                                                    .size(11.)
                                                                    .color(ink),
                                                            )
                                                        });
                                                },
                                            );
                                        }
                                    });
                                }
                            });
                        if scroll.content_size.y
                            - scroll.state.offset.y
                            - scroll.inner_rect.height()
                            <= 180.
                            && self.query.trim().is_empty()
                            && data.has_more
                            && !data.loading
                            && data.error.is_none()
                            && self.last_requested != Some(data.page)
                        {
                            self.last_requested = Some(data.page);
                            request = Some(true);
                        }
                        ui.separator();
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
        let hover = ctx
            .pointer_hover_pos()
            .is_some_and(|pos| anchor.contains(pos) || (pose.transform(rect) * rect).contains(pos));
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let outside = ctx.input(|i| i.pointer.any_pressed()) && !hover;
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
                        session,
                        Some(12),
                        data,
                        false,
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
                    pane.show_feed(ui, anchor, "A", 12, &feed, true);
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
