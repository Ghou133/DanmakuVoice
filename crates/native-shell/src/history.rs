//! Bounded native view of the controller's complete runtime archive. New
//! arrivals don't shift row indices while the viewer is reading. This layer
//! holds up to four 64-item pages; the archive remains the source of truth.
use danmaku_native_scene::{COMPACT_ROW_HEIGHT, HistoryEntry, compact_history_entry};
use danmakuvoice::{EventKind, HistoryItem, HistoryPage, OfflinePreview};
use eframe::egui;
use std::{borrow::Cow, collections::VecDeque, sync::Arc};

const PAGE: usize = 64;
const MAX_PAGES: usize = 4;

#[derive(Clone, Default, Debug)]
pub struct HistoryHead {
    session: String,
    total: u64,
    revision: u64,
}

impl HistoryHead {
    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn read(s: &serde_json::Value) -> Result<Self, String> {
        let h = &s["live_history"];
        Ok(Self {
            session: h["session_id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("历史会话未就绪")?
                .into(),
            total: h["messages"].as_u64().ok_or("历史统计未就绪")?,
            revision: h["metadata_revision"].as_u64().ok_or("历史版本未就绪")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Feed(u64),
    Viewer(String),
}

#[derive(Clone)]
pub struct HistoryRead {
    token: Arc<()>,
    session: String,
    key: Key,
}
pub struct HistoryReply {
    request: HistoryRead,
    result: Result<HistoryPage, String>,
}

impl HistoryRead {
    /// Call only on the existing OfflinePreview controller thread.
    pub fn execute(self, controller: &OfflinePreview) -> HistoryReply {
        let result = match &self.key {
            Key::Feed(upper) => {
                controller.history_page(&self.session, upper.checked_add(1), PAGE, None)
            }
            Key::Viewer(key) => controller.history_page(&self.session, None, 3, Some(key)),
        };
        HistoryReply {
            request: self,
            result,
        }
    }
    pub fn fail(self, reason: String) -> HistoryReply {
        HistoryReply {
            request: self,
            result: Err(reason),
        }
    }
}

struct ViewerCard {
    key: String,
    page: Option<HistoryPage>,
    origin_sequence: u64,
    focus_back: bool,
}

#[derive(Default)]
pub struct HistoryPane {
    session: String,
    anchor: u64,
    revision: u64,
    pending: Option<Arc<()>>,
    pages: VecDeque<(u64, HistoryPage)>,
    viewer: Option<ViewerCard>,
    return_focus: Option<u64>,
    error: Option<String>,
}

impl HistoryPane {
    fn observe(&mut self, head: &HistoryHead) {
        if self.session != head.session {
            *self = Self {
                session: head.session.clone(),
                anchor: head.total,
                revision: head.revision,
                ..Self::default()
            };
        } else if self.revision != head.revision {
            // Keep stable visible indices, refresh only pages that are needed.
            self.revision = head.revision;
            self.pages.clear();
            self.pending = None;
            self.error = None;
            if let Some(card) = &mut self.viewer {
                card.page = None;
            }
        }
    }
    fn page_upper(&self, index: usize) -> u64 {
        self.anchor
            .saturating_sub((index / PAGE) as u64 * PAGE as u64)
    }
    fn fetch(&mut self, key: Key) -> Option<HistoryRead> {
        if self.pending.is_some() || self.error.is_some() || self.session.is_empty() {
            return None;
        }
        let token = Arc::new(());
        self.pending = Some(token.clone());
        Some(HistoryRead {
            token,
            session: self.session.clone(),
            key,
        })
    }
    /// Stale sessions, metadata replies, superseded retries or viewer changes
    /// cannot replace the active page or release a newer request.
    pub fn accept(&mut self, reply: HistoryReply) {
        let req = reply.request;
        if self.session != req.session
            || !self
                .pending
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &req.token))
        {
            return;
        }
        self.pending = None;
        let page = match reply.result {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        if page.stats.session_id != self.session || page.stats.metadata_revision < self.revision {
            self.error = Some("历史快照已过期".into());
            return;
        }
        match req.key {
            Key::Feed(upper) => {
                // Contiguous, descending, and from the requested slice. Do not
                // manufacture missing rows when the archive and view disagree.
                let expected = upper.min(PAGE as u64) as usize;
                if page.items.len() != expected
                    || !page
                        .items
                        .iter()
                        .enumerate()
                        .all(|(i, row)| row.sequence == upper - i as u64)
                {
                    self.error = Some("历史分页序号不连续".into());
                    return;
                }
                self.pages.retain(|(k, _)| *k != upper);
                self.pages.push_back((upper, page));
                if self.pages.len() > MAX_PAGES {
                    self.pages.pop_front();
                }
            }
            Key::Viewer(key) => {
                if let Some(card) = &mut self.viewer
                    && card.key == key
                {
                    card.page = Some(page);
                }
            }
        }
    }
    fn select_viewer(&mut self, key: String, origin_sequence: u64) {
        self.viewer = Some(ViewerCard {
            key,
            page: None,
            origin_sequence,
            focus_back: true,
        });
        self.return_focus = None;
        self.pending = None;
        self.error = None;
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        head: &HistoryHead,
        english: bool,
        night: bool,
        ready: bool,
    ) -> Option<HistoryRead> {
        self.observe(head);
        let tr = |zh, en| if english { en } else { zh };
        if let Some(e) = self.error.clone() {
            ui.label(e);
            if ui.button(tr("重试", "Retry")).clicked() {
                self.error = None;
            }
        }
        if let Some(card) = &mut self.viewer {
            let back = ui
                .push_id(("history-viewer-back", &self.session), |ui| {
                    ui.button(tr("返回本场历史", "Back to this session"))
                })
                .inner;
            if std::mem::take(&mut card.focus_back) {
                back.request_focus();
            }
            if back.clicked() {
                self.return_focus = Some(card.origin_sequence);
                self.viewer = None;
                self.pending = None;
                self.error = None;
                return None;
            }
            ui.strong(tr("这位观众最近三句", "This viewer’s last three messages"));
            if let Some(page) = &card.page {
                if let Some(n) = page.viewer_messages {
                    ui.weak(format!("{}: {n}", tr("本场句数", "Session messages")));
                }
                for item in &page.items {
                    ui.label(event_text(item, english).as_ref());
                }
            } else {
                let key = card.key.clone();
                if ready {
                    return self.fetch(Key::Viewer(key));
                }
            }
            return None;
        }
        if head.total > self.anchor
            && ui
                .button(format!(
                    "{} · {}",
                    head.total - self.anchor,
                    tr("条新消息", "new messages")
                ))
                .clicked()
        {
            self.anchor = head.total;
            self.pages.clear();
            self.error = None;
            self.pending = None;
        }
        // Restore by the archived event, not a position-dependent widget id. A changed
        // room clears this state in observe(). If its page has been invalidated, wait
        // only while the row is still visible and the user hasn't navigated elsewhere.
        let restore = self.return_focus.take().filter(|_| {
            !ui.input(|i| {
                i.pointer.any_pressed()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. }
                        )
                    })
            })
        });
        let mut missing = None;
        let mut viewer = None;
        if self.anchor == 0 {
            if self.pages.is_empty() {
                missing = Some(0);
                ui.weak(tr("正在读取本场历史…", "Reading session history…"));
            } else {
                ui.weak(tr("本场还没有弹幕", "No messages in this session"));
            }
        } else {
            // Fixed-height compact summaries; hover shows full text, click opens the viewer.
            let row_height = COMPACT_ROW_HEIGHT;
            egui::ScrollArea::vertical()
                .id_salt(("lake-history", &self.session, self.anchor))
                .show_rows(
                    ui,
                    row_height,
                    self.anchor.try_into().unwrap_or(usize::MAX),
                    |ui, range| {
                        for index in range {
                            let upper = self.page_upper(index);
                            let item = self
                                .pages
                                .iter()
                                .find(|(k, _)| *k == upper)
                                .and_then(|(_, p)| p.items.get(index % PAGE));
                            if let Some(item) = item {
                                let body = event_text(item, english);
                                let seq = format!("#{}", item.sequence);
                                let response = ui
                                    .push_id((&self.session, item.sequence), |ui| {
                                        compact_history_entry(
                                            ui,
                                            &HistoryEntry {
                                                viewer: &item.event.user_name,
                                                body: &body,
                                                timestamp: &seq,
                                                avatar: None,
                                                fallback_color: egui::Color32::from_rgb(
                                                    195, 177, 214,
                                                ),
                                                gold: matches!(
                                                    item.event.kind,
                                                    EventKind::Gift
                                                        | EventKind::Guard
                                                        | EventKind::SuperChat
                                                ),
                                            },
                                            index,
                                            night,
                                            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
                                        )
                                    })
                                    .inner;
                                if restore == Some(item.sequence) {
                                    response.request_focus();
                                }
                                if response.on_hover_text(body.as_ref()).clicked() {
                                    viewer = viewer_key(item).map(|key| (key, item.sequence));
                                }
                            } else {
                                if restore == self.anchor.checked_sub(index as u64) {
                                    self.return_focus = restore;
                                }
                                missing.get_or_insert(upper);
                                ui.allocate_space(egui::vec2(ui.available_width(), row_height));
                            }
                        }
                    },
                );
        }
        if let Some((key, sequence)) = viewer {
            self.select_viewer(key.clone(), sequence);
            return ready.then(|| self.fetch(Key::Viewer(key))).flatten();
        }
        if ready {
            missing.and_then(|upper| self.fetch(Key::Feed(upper)))
        } else {
            None
        }
    }
}

fn viewer_key(item: &HistoryItem) -> Option<String> {
    item.event
        .user_id
        .filter(|id| *id > 0)
        .map(|id| format!("uid:{id}"))
        .or_else(|| {
            let name = item.event.user_name.trim();
            (!name.is_empty()).then(|| format!("name:{name}"))
        })
}
fn event_text(item: &HistoryItem, english: bool) -> Cow<'_, str> {
    let e = &item.event;
    match e.kind {
        EventKind::Gift => format!(
            "{} {} ×{}",
            if english { "Gift:" } else { "礼物：" },
            e.gift_name,
            e.quantity
        )
        .into(),
        EventKind::Guard => format!(
            "{} {}",
            if english { "Membership:" } else { "上舰：" },
            e.guard_name
        )
        .into(),
        _ => Cow::Borrowed(&e.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::{HistoryStats, LiveEvent};
    fn head(id: &str, total: u64) -> HistoryHead {
        HistoryHead {
            session: id.into(),
            total,
            revision: 0,
        }
    }
    fn item(n: u64, uid: u64) -> HistoryItem {
        HistoryItem {
            sequence: n,
            event: LiveEvent::danmaku(77, Some(uid), "Synthetic fixture", "fixture only"),
        }
    }
    fn response(
        r: HistoryRead,
        mut seq: Vec<HistoryItem>,
        total: u64,
        viewers: Option<u64>,
    ) -> HistoryReply {
        let key = r.session.clone();
        let before = seq.last().map(|x| x.sequence);
        HistoryReply {
            request: r,
            result: Ok(HistoryPage {
                stats: HistoryStats {
                    session_id: key,
                    room_id: Some(77),
                    started_at_ms: 0,
                    messages: total,
                    unique_viewers: 1,
                    metadata_revision: 0,
                },
                before,
                has_more: before.is_some_and(|v| v > 1),
                items: std::mem::take(&mut seq),
                viewer_messages: viewers,
            }),
        }
    }
    fn feed(p: &mut HistoryPane, upper: u64, total: u64) {
        let r = p.fetch(Key::Feed(upper)).unwrap();
        let seq = (upper.saturating_sub(PAGE as u64)..upper)
            .rev()
            .map(|n| item(n + 1, 2))
            .collect();
        p.accept(response(r, seq, total, None));
        assert!(p.error.is_none());
    }
    #[test]
    fn viewer_card_keeps_gift_and_membership_descriptions_with_empty_chat_bodies() {
        let h = head("viewer-card-fixture", 2);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        pane.select_viewer("uid:2".into(), 2);
        let req = pane.fetch(Key::Viewer("uid:2".into())).unwrap();
        let mut gift = item(2, 2);
        gift.event.kind = EventKind::Gift;
        gift.event.message.clear();
        gift.event.gift_name = "Synthetic A".into();
        gift.event.quantity = 3;
        let mut guard = item(1, 2);
        guard.event.kind = EventKind::Guard;
        guard.event.message.clear();
        guard.event.guard_name = "Synthetic B".into();
        pane.accept(response(req, vec![gift, guard], 2, Some(2)));
        let ctx = egui::Context::default();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(pane.show(ui, &h, true, true, true).is_none());
        });
        frame.textures_delta.clear();
        let labels = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"Gift: Synthetic A ×3"));
        assert!(labels.contains(&"Membership: Synthetic B"));
    }

    #[test]
    fn compact_lake_rows_keep_archive_identity_stride_and_viewer_click() {
        const COUNT: u64 = 100_003;
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        // An in-memory font alias suffices for layout/hit testing; never query Windows fonts.
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let h = head("offline-bounded-rows", COUNT);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        feed(&mut pane, COUNT, COUNT);
        let top = &mut pane.pages.front_mut().unwrap().1.items[0].event;
        top.kind = EventKind::Gift;
        top.gift_name = "A synthetic long label ".repeat(12);
        top.quantity = 3;
        let expected = event_text(&pane.pages[0].1.items[0], true).into_owned();
        let mut frame = |events: Vec<egui::Event>| {
            let mut request = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300., 240.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    request = pane.show(ui, &h, true, true, true);
                },
            );
            output.textures_delta.clear();
            (output.shapes, request)
        };
        let (rows, request) = frame(vec![]);
        assert!(request.is_none(), "visible rows fit a single cached page");
        let texts: Vec<_> = rows
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        let body = texts
            .iter()
            .find(|t| t.galley.job.text == expected)
            .unwrap();
        assert_eq!(body.fallback_color, egui::Color32::from_rgb(235, 203, 147));
        assert_eq!(body.galley.rows.len(), 1);
        assert!(body.galley.elided);
        assert_eq!(body.galley.job.sections[0].format.line_height, Some(27.));
        let sequences: Vec<_> = texts
            .iter()
            .filter(|t| t.galley.job.text.starts_with('#'))
            .collect();
        assert!(
            (2..=5).contains(&sequences.len()),
            "only the viewport is drawn"
        );
        assert_eq!(sequences[0].galley.job.text, "#100003");
        assert_eq!(sequences[1].galley.job.text, "#100002");
        let stride = sequences[1].pos.y - sequences[0].pos.y;
        assert_eq!(
            stride,
            COMPACT_ROW_HEIGHT + ctx.global_style().spacing.item_spacing.y
        );
        // Click the body (not the old name-only label) and verify one session-scoped UID request.
        let pos = body.pos + egui::vec2(6., 7.);
        let mouse = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(
            frame(vec![egui::Event::PointerMoved(pos), mouse(true)])
                .1
                .is_none()
        );
        let selected = frame(vec![mouse(false)])
            .1
            .expect("row body should open the viewer");
        assert_eq!(selected.key, Key::Viewer("uid:2".into()));
        assert_eq!(selected.session, h.session);
        assert!(frame(vec![]).1.is_none(), "pending query is not duplicated");
    }

    #[test]
    fn keyboard_viewer_back_returns_to_the_same_session_row() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let mut h = head("keyboard-origin", 32);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        feed(&mut pane, 32, 32);
        pane.pages[0].1.items[1].event.user_id = Some(303);
        let mut frame = |h: &HistoryHead, key: Option<egui::Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                })
                .collect();
            let mut request = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 320.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = ui.button("Unrelated outer control");
                    request = pane.show(ui, h, true, false, true);
                },
            );
            output.textures_delta.clear();
            let focus_rect = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .map(|r| r.rect);
            (request.map(|r| r.key), focus_rect)
        };
        frame(&h, None);
        // Outer control, first row, then second row with its own UID.
        for _ in 0..3 {
            frame(&h, Some(egui::Key::Tab));
        }
        let row = frame(&h, None)
            .1
            .expect("the second archive row has keyboard focus");
        assert_eq!(
            frame(&h, Some(egui::Key::Enter)).0,
            Some(Key::Viewer("uid:303".into()))
        );
        let back = frame(&h, None)
            .1
            .expect("viewer Back must receive focus without tabbing past unrelated controls");
        assert!(back.bottom() < row.top());
        h.total += 1; // Inserts the new-message control before the feed, but not into its stable anchor.
        frame(&h, Some(egui::Key::Enter));
        let restored = frame(&h, None)
            .1
            .expect("Back restores keyboard focus to the selected row");
        assert_eq!(restored.height(), row.height());
        assert_eq!(
            frame(&h, Some(egui::Key::Space)).0,
            Some(Key::Viewer("uid:303".into()))
        );
        frame(&h, None);
        frame(&h, Some(egui::Key::Enter));
        let next = head("different-room", 32);
        assert!(
            frame(&next, None).1.is_none(),
            "do not restore old focus in a new archive"
        );
    }

    #[test]
    fn first_final_page_and_new_packets_keep_the_same_anchor() {
        let mut p = HistoryPane::default();
        p.observe(&head("a", 66));
        assert_eq!(p.page_upper(0), 66);
        assert_eq!(p.page_upper(63), 66);
        feed(&mut p, 66, 66);
        p.observe(&head("a", 221));
        assert_eq!(p.page_upper(0), 66);
        assert_eq!(p.page_upper(64), 2);
        feed(&mut p, 2, 221);
        assert_eq!(p.pages[0].1.items.first().unwrap().sequence, 66);
        assert_eq!(p.pages[0].1.items.last().unwrap().sequence, 3);
        assert_eq!(
            p.pages[1]
                .1
                .items
                .iter()
                .map(|x| x.sequence)
                .collect::<Vec<_>>(),
            [2, 1]
        );
    }
    #[test]
    fn stale_session_even_after_aba_and_corrupt_page_are_rejected() {
        let mut p = HistoryPane::default();
        p.observe(&head("a", 3));
        let old = p.fetch(Key::Feed(3)).unwrap();
        p.observe(&head("b", 3));
        p.observe(&head("a", 3));
        let newer = p.fetch(Key::Feed(3)).unwrap();
        p.accept(response(
            old,
            vec![item(3, 2), item(2, 2), item(1, 2)],
            3,
            None,
        ));
        assert!(p.pending.is_some() && p.pages.is_empty());
        p.accept(response(newer, vec![item(1, 2)], 3, None));
        assert!(p.pending.is_none() && p.pages.is_empty() && p.error.is_some());
    }
    #[test]
    fn viewer_requests_are_separate_and_cannot_apply_after_switch() {
        let mut p = HistoryPane::default();
        p.observe(&head("a", 200));
        p.select_viewer("uid:2".into(), 20);
        let old = p.fetch(Key::Viewer("uid:2".into())).unwrap();
        p.select_viewer("uid:3".into(), 198);
        let new = p.fetch(Key::Viewer("uid:3".into())).unwrap();
        p.accept(response(old, vec![item(20, 2)], 200, Some(1)));
        assert!(p.pending.is_some());
        p.accept(response(
            new,
            vec![item(198, 3), item(100, 3), item(44, 3)],
            200,
            Some(15),
        ));
        let page = p.viewer.unwrap().page.unwrap();
        assert_eq!(page.viewer_messages, Some(15));
        assert_eq!(page.items.len(), 3);
        assert_eq!(viewer_key(&page.items[0]).as_deref(), Some("uid:3"));
    }
    #[test]
    fn metadata_and_page_eviction_do_not_change_scroll_index() {
        let mut p = HistoryPane::default();
        p.observe(&head("a", 400));
        for i in 0..=5 {
            let upper = p.page_upper(i * PAGE);
            feed(&mut p, upper, 400);
        }
        assert_eq!(p.pages.len(), MAX_PAGES);
        let index = p.page_upper(285);
        let mut h = head("a", 412);
        h.revision = 1;
        p.observe(&h);
        assert!(p.pages.is_empty());
        assert_eq!(p.page_upper(285), index);
    }
    #[test]
    fn first_empty_page_reads_the_isolated_controller_not_a_fixture() {
        let c = OfflinePreview::open().unwrap();
        let h = HistoryHead::read(&c.snapshot_since(None).unwrap()).unwrap();
        assert_eq!(h.total, 0);
        let mut p = HistoryPane::default();
        p.observe(&h);
        let r = p.fetch(Key::Feed(0)).unwrap();
        p.accept(r.execute(&c));
        assert_eq!(p.pages.len(), 1);
        assert!(p.pages[0].1.items.is_empty());
    }
}
