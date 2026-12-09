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

#[derive(Default)]
pub struct Pane {
    session: Option<String>,
    query: String,
    last_requested: Option<usize>,
    pinned: bool,
    anchor_hovered: bool,
    error: bool,
}

impl Pane {
    pub fn clear(&mut self) {
        *self = Self::default();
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
        if self.session.as_deref().is_some_and(|id| id != session) {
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
        if button.clicked() && self.pinned {
            self.clear();
            self.anchor_hovered = hovered;
            return None;
        }
        if button.clicked() || entered {
            if !self.open() {
                self.session = Some(session.to_owned());
            }
            self.pinned |= button.clicked();
        }
        if !self.open() {
            return None;
        }
        let ctx = ui.ctx();
        let mut close = false;
        let style = ui.style().clone();
        let fill = if style.visuals.dark_mode {
            egui::Color32::from_rgb(27, 25, 44)
        } else {
            egui::Color32::from_rgb(250, 245, 249)
        };
        let mut request = None;
        let bounds = ctx.content_rect();
        let pos = bounds.min
            + egui::vec2(
                (bounds.width() - 362.).clamp(12., 92.),
                (bounds.height() - 200.).clamp(52., 190.),
            );
        let width = (bounds.width() - 54.).clamp(1., 320.);
        let panel = egui::Window::new(tr("在看的观众", "Watching now"))
            .id(egui::Id::new(("audience", session)))
            .title_bar(false)
            .fixed_pos(pos)
            .resizable(false)
            .auto_sized()
            .frame(
                egui::Frame::window(ui.style())
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .corner_radius(20),
            )
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_style(style);
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.weak("WATCHING NOW");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.small_button(tr("关闭", "Close")).clicked();
                        ui.label(tr("人在看", "watching"));
                        ui.label(egui::RichText::new(total.as_deref().unwrap_or("—")).size(36.));
                    });
                });
                if data.error.is_some() || self.error {
                    ui.label(tr("观众数据获取失败", "Could not fetch audience data"));
                    if data.updated_at_ms.is_some() {
                        ui.label(tr("显示上次获取的名单", "Showing the last available list"));
                    }
                    if ui
                        .add_enabled(!data.loading, egui::Button::new(tr("重试", "Retry")))
                        .clicked()
                    {
                        self.error = false;
                        request = Some(self.last_requested == Some(data.page) && data.has_more);
                    }
                } else if data.live_status.is_none() {
                    ui.label(tr("正在获取直播状态…", "Checking live status…"));
                }
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id_salt(("audience-search", session))
                        .char_limit(100)
                        .hint_text(tr("搜索用户名或 UID", "Search name or UID")),
                );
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
                let row_height = 38.;
                let scroll = egui::ScrollArea::vertical()
                    .id_salt(("audience-list", session))
                    .max_height((bounds.bottom() - pos.y - 195.).clamp(36., 265.))
                    .show_rows(ui, row_height, users.len(), |ui, range| {
                        for user in &users[range] {
                            ui.horizontal(|ui| {
                                ui.set_min_height(row_height);
                                if let Some(rank) = user.rank {
                                    ui.weak(rank.to_string());
                                }
                                let (avatar, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(26.),
                                    egui::Sense::hover(),
                                );
                                let uid = user.user_id.filter(|_| !user.mystery);
                                ui.painter().circle_filled(
                                    avatar.center(),
                                    13.,
                                    crate::history::avatar_fallback_color(uid, &user.user_name),
                                );
                                let name = ui.label(&user.user_name);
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
                                            ui.weak(tag);
                                        },
                                    );
                                }
                            });
                        }
                    });
                if scroll.content_size.y - scroll.state.offset.y - scroll.inner_rect.height()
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
                ui.weak(if data.limit_reached {
                    tr("仅显示前 1000 位", "Showing the first 1,000")
                } else {
                    tr(
                        "B站只公开部分在线观众",
                        "Only some viewers are publicly listed",
                    )
                });
            });
        let hover = panel.as_ref().is_some_and(|p| {
            ctx.pointer_hover_pos()
                .is_some_and(|pos| p.response.rect.union(anchor).contains(pos))
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let outside = ctx.input(|i| i.pointer.any_pressed()) && !hover;
        if close || escape || outside || (!self.pinned && !hover) {
            self.clear();
            self.anchor_hovered = hovered;
            if escape || close {
                button.request_focus();
            }
            return None;
        }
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
