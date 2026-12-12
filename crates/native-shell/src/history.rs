//! Bounded native view of the controller's complete runtime archive. New
//! arrivals don't shift row indices while the viewer is reading. This layer
//! holds up to four 64-item pages; the archive remains the source of truth.
use danmaku_native_scene::{COMPACT_ROW_HEIGHT, HistoryEntry, compact_history_entry};
use danmakuvoice::{
    AudienceTarget, EventKind, HistoryItem, HistoryPage, OfflinePreview, ViewerOrigin,
};
use eframe::egui;
use std::{borrow::Cow, collections::VecDeque, sync::Arc};

const PAGE: usize = 64;
const MAX_PAGES: usize = 4;

#[derive(Clone, Default, Debug)]
pub struct HistoryHead {
    session: String,
    total: u64,
    people: Option<u64>,
    since_ms: Option<u64>,
    platform_since_ms: Option<u64>,
    revision: u64,
}

impl HistoryHead {
    pub(crate) fn from_stats(stats: &danmakuvoice::HistoryStats) -> Self {
        Self {
            session: stats.session_id.clone(),
            total: stats.messages,
            people: Some(stats.unique_viewers),
            platform_since_ms: None,
            since_ms: Some(stats.started_at_ms).filter(|ms| *ms > 0),
            revision: stats.metadata_revision,
        }
    }

    pub fn session(&self) -> &str {
        &self.session
    }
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
            people: h["unique_viewers"].as_u64(),
            since_ms: snapshot_start_ms(s),
            platform_since_ms: platform_start_ms(s),
            revision: h["metadata_revision"].as_u64().ok_or("历史版本未就绪")?,
        })
    }
}

fn epoch_ms(seconds: &serde_json::Value) -> Option<u64> {
    seconds.as_u64().filter(|s| *s > 0)?.checked_mul(1000)
}

fn platform_start_ms(snapshot: &serde_json::Value) -> Option<u64> {
    let id = snapshot["live_history"]["room_id"].as_u64()?;
    let room = &snapshot["broadcast"]["room"];
    (room["room_id"].as_u64() == Some(id))
        .then(|| epoch_ms(&room["live_since"]))
        .flatten()
}

fn snapshot_start_ms(snapshot: &serde_json::Value) -> Option<u64> {
    let head = &snapshot["live_history"];
    head["started_at_ms"]
        .as_u64()
        .filter(|ms| *ms > 0)
        .or_else(|| {
            let id = head["room_id"].as_u64()?;
            (snapshot["live"]["room_id"].as_u64() == Some(id))
                .then(|| epoch_ms(&snapshot["live"]["started_at"]))
                .flatten()
        })
}

pub(crate) fn stats_rect(window: egui::Rect) -> egui::Rect {
    let narrow = window.width() <= 820.;
    let left = if narrow { 0.68 } else { 720. / 1040. };
    let right = if narrow {
        20.
    } else {
        window.width() * 52. / 1040.
    };
    egui::Rect::from_min_max(
        window.min + egui::vec2(window.width() * left, window.height() * 172. / 740.),
        window.max - egui::vec2(right, 16.),
    )
}

pub(crate) fn count_label(messages: u64, english: bool, expanded: bool) -> &'static str {
    match (english, messages, expanded) {
        (true, 1, _) => "message rests in the lake",
        (true, _, _) => "messages rest in the lake",
        (false, _, true) => "句弹幕沉在湖里",
        (false, _, false) => "句沉在湖里",
    }
}

fn duration_line(elapsed_ms: u64, english: bool) -> String {
    let hours = elapsed_ms / 3_600_000;
    let minutes = elapsed_ms / 60_000 % 60;
    match (hours, minutes, english) {
        (0, 0, true) => "Less than a minute so far".into(),
        (0, 0, false) => "本场还不到 1 分钟".into(),
        (0, 1, true) => "1 minute so far".into(),
        (0, _, true) => format!("{minutes} minutes so far"),
        (0, _, false) => format!("本场 {minutes} 分钟"),
        (1, 0, true) => "1 hour so far".into(),
        (_, 0, true) => format!("{hours} hours so far"),
        (_, 0, false) => format!("本场 {hours} 小时"),
        (_, _, true) => format!(
            "{hours} hour{} {minutes} minute{} so far",
            if hours == 1 { "" } else { "s" },
            if minutes == 1 { "" } else { "s" }
        ),
        (_, _, false) => format!("本场 {hours} 小时 {minutes} 分钟"),
    }
}

impl HistoryHead {
    pub(crate) fn update_complete_stats(&mut self, stats: &danmakuvoice::HistoryStats) {
        let mut next = Self::from_stats(stats);
        if self.session == next.session {
            next.platform_since_ms = self.platform_since_ms;
            next.since_ms = next.since_ms.or(self.since_ms);
        }
        *self = next;
    }

    pub(crate) fn paint_stats(
        &self,
        ui: &mut egui::Ui,
        area: egui::Rect,
        english: bool,
        active: bool,
        ink: egui::Color32,
        secondary: egui::Color32,
    ) {
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("archive-stats")
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        pane.set_clip_rect(area.intersect(ui.clip_rect()));
        pane.spacing_mut().item_spacing.y = 8.;
        let digits = self.total.to_string();
        let count_size = (area.width() / (digits.len() as f32 * 0.68)).min(76.);
        pane.label(
            egui::RichText::new(digits)
                .font(egui::FontId::new(
                    count_size,
                    egui::FontFamily::Name(crate::fonts::ITALIC.into()),
                ))
                .color(ink),
        );
        let label = count_label(self.total, english, true);
        pane.label(egui::RichText::new(label).size(15.).color(secondary));
        pane.add_space(6.);
        if let Some(start) = self.platform_since_ms.or(self.since_ms)
            && let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        {
            let now = now.as_millis() as u64;
            let elapsed = now.saturating_sub(start);
            pane.label(
                egui::RichText::new(duration_line(elapsed, english))
                    .size(12.)
                    .color(secondary),
            );
            if active {
                crate::pacing::deadline(
                    pane.ctx(),
                    std::time::Duration::from_millis(60_000 - elapsed % 60_000),
                );
            }
        }
        if let Some(people) = self.people {
            let line = if english {
                format!(
                    "{people} friend{} joined the conversation",
                    if people == 1 { "" } else { "s" }
                )
            } else {
                format!("{people} 位朋友说过话")
            };
            pane.label(egui::RichText::new(line).size(12.).color(secondary));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Feed(u64),
    Viewer(String),
    Audience(AudienceTarget),
}

#[derive(Clone)]
pub struct HistoryRead {
    token: Arc<()>,
    session: String,
    key: Key,
}
pub struct HistoryReply {
    request: HistoryRead,
    confirmed_name: Option<String>,
    result: Result<HistoryPage, String>,
}

impl HistoryRead {
    /// Call only on the existing OfflinePreview controller thread.
    pub fn execute(self, controller: &OfflinePreview) -> HistoryReply {
        let mut confirmed_name = None;
        let result =
            match &self.key {
                Key::Feed(upper) => {
                    controller.history_page(&self.session, upper.checked_add(1), PAGE, None)
                }
                Key::Viewer(key) => controller.history_page(&self.session, None, 3, Some(key)),
                Key::Audience(target) => controller
                    .audience_viewer_page(&self.session, *target)
                    .map(|(name, page)| {
                        confirmed_name = Some(name);
                        page
                    }),
            };
        HistoryReply {
            request: self,
            confirmed_name,
            result,
        }
    }
    pub fn fail(self, reason: String) -> HistoryReply {
        HistoryReply {
            request: self,
            confirmed_name: None,
            result: Err(reason),
        }
    }
}

struct ViewerCard {
    settings_requested: bool,
    voice_action: Option<crate::viewer_sheet::VoiceAction>,
    moderation: crate::viewer_moderation::Controls,
    moderation_open: bool,
    mention: Option<danmakuvoice::NativeChatScope>,
    identity: Option<(Option<u64>, String)>,
    key: String,
    page: Option<HistoryPage>,
    origin: ViewerOrigin,
    focus_back: bool,
    scroll_initialized: bool,
}

#[derive(Default)]
pub struct HistoryPane {
    moderation_scope: Option<danmakuvoice::native_console::ConsoleScope>,
    pub(crate) moderation_toast: Option<crate::viewer_moderation::Toast>,
    scroll_y: f32,
    reset_scroll: bool,
    pub(crate) assets: crate::emote_assets::Assets,
    session: String,
    anchor: u64,
    revision: u64,
    pending: Option<Arc<()>>,
    pages: VecDeque<(u64, HistoryPage)>,
    viewer: Option<ViewerCard>,
    pub(super) motion: crate::panel_motion::Motion,
    pub(super) exit: crate::panel_motion::Exit,
    return_focus: Option<u64>,
    focused_row: Option<egui::Id>,
    error: Option<String>,
}

impl HistoryPane {
    pub fn reopen_archive(&mut self, head: &HistoryHead) {
        if self.anchor != head.total {
            self.anchor = head.total;
            self.pages.clear();
            self.pending = None;
            self.error = None;
        }
        self.reset_scroll = true;
        self.scroll_y = 0.;
    }

    pub fn at_top(&self) -> bool {
        self.scroll_y <= 1.
    }

    pub(super) fn top_row_focus(&self, id: egui::Id) -> bool {
        self.at_top() && self.focused_row == Some(id)
    }

    pub(super) fn viewer_loaded(&self) -> bool {
        self.viewer.as_ref().is_some_and(|card| card.page.is_some())
    }

    pub(super) fn dismiss(&mut self) {
        self.return_focus = self.viewer.as_ref().and_then(|card| match card.origin {
            ViewerOrigin::History(n) => Some(n),
            ViewerOrigin::Audience(_) => None,
        });
        self.close_viewer();
    }

    pub(super) fn card_header(&self, ui: &mut egui::Ui, english: bool) {
        if let Some((uid, name)) = self.viewer.as_ref().and_then(|c| c.identity.as_ref()) {
            crate::viewer_sheet::identity(ui, name, *uid, english);
        }
    }

    pub(super) fn viewer_open(&self) -> bool {
        self.viewer.is_some()
    }

    pub(super) fn observe(&mut self, head: &HistoryHead) {
        if self.session != head.session {
            *self = Self {
                assets: std::mem::take(&mut self.assets),
                moderation_scope: self.moderation_scope,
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
        // When a room changes while submerged, its empty page may beat the
        // first packet. There is no scroll anchor to protect until row 1.
        if self.anchor == 0 && head.total > 0 && self.viewer.is_none() {
            self.reopen_archive(head);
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
            Key::Audience(target) => {
                if let Some(card) = &mut self.viewer
                    && card.origin == ViewerOrigin::Audience(target)
                    && let Some(name) = reply.confirmed_name
                {
                    card.identity = Some((Some(target.uid()), name));
                    card.page = Some(page);
                }
            }
            Key::Viewer(key) => {
                if let Some(card) = &mut self.viewer
                    && matches!(card.origin, ViewerOrigin::History(_))
                    && card.key == key
                {
                    card.page = Some(page);
                }
            }
        }
    }
    pub(crate) fn open_peek(&mut self, head: &HistoryHead, item: &HistoryItem) -> bool {
        let Some(key) = viewer_key(item) else {
            return false;
        };
        self.observe(head);
        // A lake peek can name a message newer than the last visit to the archive.
        self.reopen_archive(head);
        self.select_viewer(key, item.sequence);
        if let Some(card) = &mut self.viewer {
            card.identity = Some((item.event.user_id, item.event.user_name.clone()));
        }
        true
    }

    fn select_viewer(&mut self, key: String, origin_sequence: u64) {
        let identity = self
            .pages
            .iter()
            .flat_map(|(_, page)| &page.items)
            .find(|i| i.sequence == origin_sequence)
            .map(|i| (i.event.user_id, i.event.user_name.clone()));
        self.start_card(key, ViewerOrigin::History(origin_sequence), identity);
    }

    pub(crate) fn open_audience(&mut self, head: &HistoryHead, target: AudienceTarget) {
        self.observe(head);
        self.reopen_archive(head);
        self.start_card(
            format!("uid:{}", target.uid()),
            ViewerOrigin::Audience(target),
            None,
        );
    }

    pub(crate) fn audience_target(&self) -> Option<AudienceTarget> {
        match self.viewer.as_ref()?.origin {
            ViewerOrigin::Audience(target) => Some(target),
            ViewerOrigin::History(_) => None,
        }
    }

    fn start_card(
        &mut self,
        key: String,
        origin: ViewerOrigin,
        identity: Option<(Option<u64>, String)>,
    ) {
        self.viewer = Some(ViewerCard {
            settings_requested: false,
            voice_action: None,
            moderation: Default::default(),
            moderation_open: false,
            mention: None,
            identity,
            key,
            page: None,
            origin,
            focus_back: true,
            scroll_initialized: false,
        });
        self.return_focus = None;
        self.pending = None;
        self.error = None;
    }
    pub fn alias_target(&self, head: &HistoryHead) -> Option<(ViewerOrigin, Option<u64>, &str)> {
        self.viewer_target(head)
            .filter(|(_, _, name)| !name.trim().is_empty())
    }
    pub fn viewer_target(&self, head: &HistoryHead) -> Option<(ViewerOrigin, Option<u64>, &str)> {
        let card = self.viewer.as_ref()?;
        if self.session != head.session || self.revision != head.revision {
            return None;
        }
        let (uid, name) = card.identity.as_ref()?;
        (!name.trim().is_empty() || uid.is_some_and(|id| id != 0)).then_some((
            card.origin,
            *uid,
            name,
        ))
    }
    pub fn observe_moderation_scope(
        &mut self,
        scope: Option<danmakuvoice::native_console::ConsoleScope>,
    ) {
        if self.moderation_scope != scope {
            self.clear_moderation();
            self.moderation_toast = None;
            self.moderation_scope = scope;
        }
    }

    pub fn clear_moderation(&mut self) {
        if let Some(card) = &mut self.viewer {
            card.moderation = Default::default();
            card.moderation_open = false;
        }
    }

    pub fn moderation_controls(
        &mut self,
        ui: &mut egui::Ui,
        frame: Option<&danmakuvoice::NativeRoomFrame>,
        english: bool,
        ready: bool,
    ) -> Option<crate::viewer_moderation::Request> {
        let card = self.viewer.as_mut()?;
        let Some(frame) =
            frame.filter(|frame| frame.running && frame.history.session_id == self.session)
        else {
            card.moderation = Default::default();
            card.moderation_open = false;
            return None;
        };
        let (uid, name) = card.identity.as_ref()?;
        let target = danmakuvoice::app::ViewerTarget {
            session: frame.session,
            history: self.session.clone(),
            origin: card.origin,
            account: frame.account_uid,
            uid: uid.unwrap_or(0),
        };
        ui.separator();
        let mut action = None;
        let tr = |zh, en| if english { en } else { zh };
        crate::settings_ui::disclosure(
            ui,
            &mut card.moderation_open,
            tr("直播间管理", "Room moderation"),
            tr("禁言、拉黑与房管", "Mute, block, roles"),
            |ui| {
                action = card.moderation.show(
                    ui,
                    target.clone(),
                    name,
                    english,
                    ready,
                    &mut self.moderation_toast,
                );
            },
        );
        if !card.moderation_open {
            card.moderation
                .folded(ui.ctx(), &target, name, english, &mut self.moderation_toast);
        }
        action
    }
    pub fn cancel_mention(&mut self) {
        if let Some(card) = &mut self.viewer {
            card.mention = None;
            card.voice_action = None;
        }
    }

    pub fn voice_scope(&self, head: &HistoryHead) -> Option<(String, ViewerOrigin)> {
        let card = self.viewer.as_ref()?;
        (card.identity.is_some() && self.session == head.session)
            .then(|| (self.session.clone(), card.origin))
    }

    pub fn voice_control(
        &mut self,
        ui: &mut egui::Ui,
        view: &crate::bridge::View,
        aliases: &mut crate::viewer_alias::Editor,
        ready: bool,
        playing: bool,
    ) -> Option<crate::viewer_sheet::VoiceAction> {
        use crate::viewer_sheet::VoiceAction;
        self.voice_scope(&view.history)?;
        let card = self.viewer.as_mut()?;
        let (uid, name) = card.identity.as_ref()?;
        if let Some(action) = crate::viewer_sheet::actions(ui, view.english, ready, playing) {
            card.voice_action = Some(action);
            card.mention = None;
        }
        let action = card.voice_action?;
        if action == VoiceAction::Cancel {
            return card.voice_action.take();
        }
        match aliases.action_ready(*uid, name, view.revision) {
            Ok(true) if ready => {
                card.voice_action = None;
                if action == VoiceAction::Manage {
                    self.close_viewer();
                }
                Some(action)
            }
            Err(()) => {
                card.voice_action = None;
                None
            }
            _ => None,
        }
    }

    pub fn mention_control(
        &mut self,
        ui: &mut egui::Ui,
        view: &crate::bridge::View,
        aliases: &mut crate::viewer_alias::Editor,
        ready: bool,
    ) -> Option<String> {
        let chat = view.chat.as_ref()?;
        let name = self.alias_target(&view.history)?.2.to_owned();
        let card = self.viewer.as_mut()?;
        if card.mention != Some(chat.scope) {
            card.mention = None;
        }
        if ui
            .add_enabled(
                chat.scope.uid.is_some(),
                egui::Button::new(if view.english { "@ Mention" } else { "@ TA" }),
            )
            .clicked()
        {
            card.mention = Some(chat.scope);
            card.voice_action = None;
            aliases.expedite();
        }
        if card.mention.is_some() && ready && !aliases.has_drafts() {
            self.close_viewer();
            return Some(name);
        }
        None
    }

    pub(super) fn settings_transition(
        &mut self,
        view: &crate::bridge::View,
        aliases: &mut crate::viewer_alias::Editor,
        clicked: bool,
    ) -> bool {
        let Some(card) = self.viewer.as_mut() else {
            return clicked;
        };
        if self.session != view.history.session() {
            return clicked;
        }
        if clicked {
            card.settings_requested = !card.settings_requested;
            card.mention = None;
            card.voice_action = None;
        }
        if !card.settings_requested {
            return false;
        }
        if let Some((uid, name)) = &card.identity
            && !aliases.prepare_settings(*uid, name, view.revision, clicked)
        {
            return false;
        }
        self.close_viewer();
        true
    }

    fn close_viewer(&mut self) {
        self.viewer = None;
        self.pending = None;
        self.error = None;
    }

    pub fn binding_control(
        &self,
        ui: &mut egui::Ui,
        view: &crate::bridge::View,
        ready: bool,
        pending: Option<Option<&str>>,
    ) -> Option<danmakuvoice::preview_bindings::ViewerVoiceEdit> {
        let card = self.viewer.as_ref()?;
        if self.session != view.history.session || self.revision != view.history.revision {
            return None;
        }
        let (uid, name) = card.identity.as_ref()?;
        let choice = ui
            .push_id((&self.session, card.origin), |ui| {
                ui.vertical(|ui| {
                    let tone = crate::settings_ui::Ink::new(ui);
                    let tr = |zh, en| if view.english { en } else { zh };
                    let summary = match pending {
                        Some(_) => tr("待保存", "Unsaved"),
                        None if view.voices.count() == 0 => tr("请先添加声音", "Add a voice first"),
                        None => "",
                    };
                    crate::viewer_sheet::heading(
                        ui,
                        tr("专属声音", "Viewer voice"),
                        summary,
                        tone.secondary,
                    );
                    view.voices
                        .viewer_choice(ui, *uid, name, view.english, ready, pending)
                })
                .inner
            })
            .inner?;
        Some(danmakuvoice::preview_bindings::ViewerVoiceEdit {
            session: self.session.clone(),
            origin: card.origin,
            revision: view.revision,
            preset: choice,
        })
    }
    pub(super) fn back_control(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        body: egui::Id,
    ) -> bool {
        let Some(card) = &mut self.viewer else {
            return false;
        };
        let tr = |zh, en| if english { en } else { zh };
        let back = ui
            .push_id(("history-viewer-back", &self.session), |ui| {
                let label = match card.origin {
                    ViewerOrigin::History(_) => tr("返回本场历史", "Back to this session"),
                    ViewerOrigin::Audience(_) => tr("返回观众榜", "Back to audience"),
                };
                crate::settings_ui::back_response(ui, label)
            })
            .inner;
        if std::mem::take(&mut card.focus_back) {
            back.request_focus();
            egui::scroll_area::State::default().store(ui.ctx(), body);
        }
        let editor = egui::Id::new((&self.session, "viewer-alias", card.origin));
        let escape = ui.is_enabled()
            && ui.memory(|m| {
                m.allows_interaction(ui.layer_id())
                    && !m.has_focus(editor)
                    && !m.had_focus_last_frame(editor)
            })
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|input| {
                input.focused
                    && !input.events.iter().any(|e| {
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
                    && input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
            });
        back.clicked() || escape
    }
    #[cfg(test)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        head: &HistoryHead,
        english: bool,
        night: bool,
        ready: bool,
    ) -> Option<HistoryRead> {
        self.observe(head);
        let dismiss = self.back_control(
            ui,
            english,
            ui.make_persistent_id(egui::IdSalt::new("viewer-body")),
        );
        let read = self.show_page(ui, head, english, night, ready && !dismiss);
        if dismiss {
            self.dismiss();
        }
        read
    }

    pub(super) fn show_page(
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
            let count = card
                .page
                .as_ref()
                .and_then(|page| page.viewer_messages)
                .map(|n| format!("{}: {n}", tr("本场句数", "Session messages")))
                .unwrap_or_default();
            crate::viewer_sheet::heading(
                ui,
                tr("最近三句", "Recent messages"),
                &count,
                crate::settings_ui::Ink::new(ui).secondary,
            );
            if let Some(page) = &card.page {
                if page.items.is_empty() {
                    ui.weak(tr("今晚还没说过话", "No messages tonight yet"));
                } else {
                    show_viewer_speech(ui, &page.items, english, &mut card.scroll_initialized);
                }
            } else if self.error.is_none() {
                ui.weak(tr(
                    "正在读取这位观众的弹幕…",
                    "Reading this viewer’s messages…",
                ));
                if ready {
                    let key = match card.origin {
                        ViewerOrigin::Audience(target) => Key::Audience(target),
                        ViewerOrigin::History(_) => Key::Viewer(card.key.clone()),
                    };
                    return self.fetch(key);
                }
            }
            return None;
        }
        self.show_archive(ui, head, english, night, ready)
    }

    pub(super) fn show_archive(
        &mut self,
        ui: &mut egui::Ui,
        head: &HistoryHead,
        english: bool,
        night: bool,
        ready: bool,
    ) -> Option<HistoryRead> {
        let tr = |zh, en| if english { en } else { zh };
        if head.total > self.anchor
            && ui
                .button(format!(
                    "{} · {}",
                    head.total - self.anchor,
                    tr("条新消息", "new messages")
                ))
                .clicked()
        {
            self.reopen_archive(head);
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
        self.focused_row = None;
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
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.floating = true;
            scroll.bar_width = 8.;
            scroll.floating_width = 2.;
            scroll.floating_allocated_width = 10.;
            scroll.active_handle_opacity = 0.28;
            scroll.dormant_handle_opacity = 0.09;
            scroll.active_background_opacity = 0.;
            ui.spacing_mut().item_spacing.y = 6.;
            let rows_height = self.anchor as f32 * (row_height + 6.) - 6.;
            let leading = (ui.available_height() - 122. - rows_height).max(0.);
            if leading > 0. {
                ui.add_space(leading);
            }
            let scroll =
                egui::ScrollArea::vertical().id_salt(("lake-history", &self.session, self.anchor));
            let scroll = if std::mem::take(&mut self.reset_scroll) {
                scroll.vertical_scroll_offset(0.)
            } else {
                scroll
            };
            let scroll = scroll.show_rows(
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
                            let runs = if self.assets.archive == self.session {
                                self.assets.runs(ui.ctx(), &item.event)
                            } else {
                                Vec::new()
                            };
                            let clock = observed_clock(ui, item);
                            // This amount is the normalized event total, not the per-unit price.
                            let price = archive_price(item.event.price_yuan);
                            let response = ui
                                .push_id((&self.session, item.sequence), |ui| {
                                    compact_history_entry(
                                        ui,
                                        &HistoryEntry {
                                            viewer: &item.event.user_name,
                                            body: &body,
                                            timestamp: &clock,
                                            avatar: None,
                                            fallback_color: avatar_fallback_color(
                                                item.event.user_id,
                                                &item.event.user_name,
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
                                        price.as_deref().map(|label| {
                                            (
                                                label,
                                                egui::FontFamily::Name(crate::fonts::ITALIC.into()),
                                            )
                                        }),
                                        &runs,
                                    )
                                })
                                .inner;
                            if restore == Some(item.sequence) {
                                response.request_focus();
                            }
                            if response.has_focus() || restore == Some(item.sequence) {
                                self.focused_row = Some(response.id);
                            }
                            if response.clicked() {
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
            self.scroll_y = scroll.state.offset.y;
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

/// Keep navigation above the scrolling speech; the renderer has only three
/// rows, but each one may wrap to more than a full viewport.
fn show_viewer_speech(
    ui: &mut egui::Ui,
    items: &[HistoryItem],
    english: bool,
    initialized: &mut bool,
) {
    const SCROLL: &str = "viewer-speech-scroll";
    let id = ui.make_persistent_id(egui::IdSalt::new(SCROLL));
    let focus = id.with("keyboard");
    if !std::mem::replace(initialized, true) {
        // One retained egui slot, not one per ever-visited identity. Opening
        // another viewer starts at the newest message; refreshes keep position.
        egui::scroll_area::State::default().store(ui.ctx(), id);
    }
    let scroll = egui::ScrollArea::vertical()
        .id_salt(SCROLL)
        // Keep pronunciation and a voice choice within reach even if a
        // sender's latest message wraps to several screens.
        .max_height(148.)
        .min_scrolled_height(1.)
        .animated(false);
    keyboard_scroll_area(
        ui,
        scroll,
        focus,
        if english {
            "Viewer messages. Scroll with Page Up, Page Down, Home or End."
        } else {
            "观众弹幕。可用 Page Up、Page Down、Home 或 End 键滚动。"
        },
        |ui| {
            for item in items {
                let clock = observed_clock(ui, item);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.label(egui::RichText::new(clock).weak().italics().size(13.));
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.add(egui::Label::new(event_text(item, english).as_ref()).wrap());
                        },
                    );
                });
            }
        },
    );
}

pub(crate) fn keyboard_scroll_area(
    ui: &mut egui::Ui,
    scroll: egui::ScrollArea,
    focus: egui::Id,
    label: &str,
    draw_rows: impl FnOnce(&mut egui::Ui),
) {
    let has_focus = ui.memory(|m| m.has_focus(focus));
    let output = scroll.show_viewport(ui, |ui, viewport| {
        draw_rows(ui);
        let height = ui.min_size().y;
        if has_focus && height > viewport.height() {
            let page = (viewport.height() - 24.).max(24.);
            let delta = ui.input_mut(|i| {
                let mut key = |key| i.consume_key(egui::Modifiers::NONE, key);
                if key(egui::Key::Home) {
                    viewport.top()
                } else if key(egui::Key::End) {
                    -height
                } else if key(egui::Key::PageUp) {
                    page
                } else if key(egui::Key::PageDown) {
                    -page
                } else {
                    0.
                }
            });
            if delta != 0. {
                ui.scroll_with_delta(egui::vec2(0., delta));
            }
        }
    });
    if output.content_size.y > output.inner_rect.height() {
        let response = ui.interact(
            output.inner_rect.intersect(ui.clip_rect()),
            focus,
            egui::Sense::focusable_noninteractive(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Panel, true, label));
        if response.has_focus() {
            let ink = ui.visuals().selection.stroke.color;
            ui.painter().rect_stroke(
                response.rect,
                2,
                egui::Stroke::new(1., ink),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// The feed and card both used local HH:MM in the HTML app. Clock labels are
/// presentation only: ordering, keys, viewer selection and cursors remain sequence-based.
fn observed_clock(ui: &egui::Ui, item: &HistoryItem) -> String {
    event_clock(ui, item.event.observed_at_ms).unwrap_or_else(|| format!("#{}", item.sequence))
}

pub(crate) fn event_clock(ui: &egui::Ui, ms: u64) -> Option<String> {
    if ms == 0 {
        return None;
    }
    // Cache visible times and recheck the system zone within a minute.
    let generation = ui.input(|i| (i.time / 60.) as u64);
    type VisibleClocks = egui::cache::FrameCache<Option<(u16, u16)>, LocalClock>;
    let hm = ui.memory_mut(|m| *m.caches.cache::<VisibleClocks>().get((ms, generation)));
    hm.map(|(h, m)| format!("{h:02}:{m:02}"))
}

#[derive(Default)]
struct LocalClock;
impl egui::cache::ComputerMut<(u64, u64), Option<(u16, u16)>> for LocalClock {
    fn compute(&mut self, (ms, _): (u64, u64)) -> Option<(u16, u16)> {
        local_hour_minute(ms)
    }
}

#[cfg(windows)]
fn local_hour_minute(ms: u64) -> Option<(u16, u16)> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
    };
    // FILETIME is 100ns since 1601-01-01; the archive stores ms since 1970-01-01.
    let ticks = ms.checked_add(11_644_473_600_000)?.checked_mul(10_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both OS calls receive valid in/out structures; null selects the
    // system's dynamic time zone, using the event's date rather than today's offset.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) != 0
    };
    ok.then_some((local.wHour, local.wMinute))
}

#[cfg(not(windows))]
fn local_hour_minute(ms: u64) -> Option<(u16, u16)> {
    use chrono::Timelike;
    let local = chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)?
        .with_timezone(&chrono::Local);
    Some((local.hour() as u16, local.minute() as u16))
}

/// The old lake's seven CSS swatches and helpers.mjs identityColor: the name is
/// a fallback for an absent/zero UID. This is paint metadata, never an identity key.
pub(crate) fn avatar_fallback_color(uid: Option<u64>, name: &str) -> egui::Color32 {
    use egui::Color32;
    const COLORS: [Color32; 7] = [
        Color32::from_rgb(0xf6, 0xb6, 0xcc),
        Color32::from_rgb(0x8f, 0xdc, 0xc9),
        Color32::from_rgb(0xcd, 0xbb, 0xf4),
        Color32::from_rgb(0xf8, 0xc9, 0xa2),
        Color32::from_rgb(0xaa, 0xc9, 0xf6),
        Color32::from_rgb(0xbf, 0xe5, 0xa6),
        Color32::from_rgb(0xf5, 0xd7, 0x79),
    ];
    let mix = |hash: u32, point: u32| hash.wrapping_mul(31).wrapping_add(point);
    let hash = if let Some(uid) = uid.filter(|id| *id != 0) {
        // The HTML bridge received JSON numbers. Match *only* its visual
        // rounding beyond MAX_SAFE_INTEGER, never its rounding for lookups.
        // All decimal u64s (including the rounded JS display) fit 20 ASCII bytes.
        use std::io::Write as _;
        let mut digits = [0_u8; 20];
        let mut out = digits.as_mut_slice();
        if uid < (1_u64 << 53) {
            write!(out, "{uid}")
        } else {
            write!(out, "{}", uid as f64)
        }
        .expect("u64 decimal display fits 20 bytes");
        let used = 20 - out.len();
        digits[..used].iter().map(|b| u32::from(*b)).fold(0, mix)
    } else {
        name.chars().map(u32::from).fold(0, mix)
    };
    COLORS[(hash % 7) as usize]
}

pub(crate) fn archive_price(yuan: f64) -> Option<String> {
    if !yuan.is_finite() || yuan <= 0. {
        return None;
    }
    // Use the web UI's usual decimal envelope; large or sub-micro amounts
    // retain their magnitude without generating hundreds of numeral glyphs.
    let label = if (1e-6..1e21).contains(&yuan) {
        format!("¥{yuan}")
    } else if yuan < 1e-6 {
        format!("¥{yuan:e}")
    } else {
        format!("¥{yuan:e}").replace('e', "e+")
    };
    Some(label)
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
    lake_event_text(&item.event, english)
}
pub(crate) fn lake_event_text(e: &danmakuvoice::LiveEvent, english: bool) -> Cow<'_, str> {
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
            ..Default::default()
        }
    }
    #[test]
    fn archive_totals_without_loaded_rows() {
        let snapshot = serde_json::json!({"live_history":{"session_id":"ordinary","messages":902,"room_id":44,"unique_viewers":137,"metadata_revision":2,"started_at_ms":7801},"broadcast":{"room":{"room_id":44,"live_since":3}},"live":{"started_at":1}});
        let head = HistoryHead::read(&snapshot).unwrap();
        assert_eq!(
            (
                head.total(),
                head.people,
                head.platform_since_ms.or(head.since_ms)
            ),
            (902, Some(137), Some(3000))
        );
        assert_eq!(duration_line(3_660_000, true), "1 hour 1 minute so far");
        assert_eq!(duration_line(120_000, true), "2 minutes so far");
        assert_eq!(duration_line(120_000, false), "本场 2 分钟");
        assert_eq!(duration_line(59_999, false), "本场还不到 1 分钟");
        assert_eq!(duration_line(0, true), "Less than a minute so far");
        assert_eq!(duration_line(60_000, true), "1 minute so far");
        assert_eq!(duration_line(3_600_000, true), "1 hour so far");
        assert_eq!(duration_line(7_200_000, true), "2 hours so far");
        assert_eq!(duration_line(7_320_000, false), "本场 2 小时 2 分钟");
    }
    #[test]
    fn switching_archives_drops_the_previous_broadcast_clock_and_people() {
        let snapshot = serde_json::json!({
            "live_history": {"session_id":"a","room_id":44,"messages":20,"unique_viewers":4,"metadata_revision":0,"started_at_ms":2000},
            "broadcast":{"room":{"room_id":44,"live_since":1}}
        });
        let mut head = HistoryHead::read(&snapshot).unwrap();
        let mut stats = HistoryStats {
            session_id: "a".into(),
            room_id: Some(44),
            messages: 21,
            unique_viewers: 5,
            started_at_ms: 2000,
            metadata_revision: 0,
        };
        head.update_complete_stats(&stats);
        assert_eq!(
            (head.platform_since_ms, head.total(), head.people),
            (Some(1000), 21, Some(5))
        );
        stats.session_id = "b".into();
        stats.room_id = Some(45);
        stats.started_at_ms = 32000;
        stats.messages = 1;
        stats.unique_viewers = 1;
        head.update_complete_stats(&stats);
        assert_eq!(
            (
                head.platform_since_ms,
                head.since_ms,
                head.total(),
                head.people
            ),
            (None, Some(32000), 1, Some(1))
        );
        let mut stale = snapshot;
        stale["broadcast"]["room"]["room_id"] = serde_json::json!(45);
        assert!(
            HistoryHead::read(&stale)
                .unwrap()
                .platform_since_ms
                .is_none()
        );
    }

    #[test]
    fn minimum_window_stats_stay_beside_list() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(780., 580.));
        let column = stats_rect(screen);
        assert!(screen.contains_rect(column));
        assert!(danmaku_native_scene::history_list_rect(screen).right() <= column.left());
        assert_eq!(
            snapshot_start_ms(
                &serde_json::json!({"broadcast":{"room":{"live_since":0}},"live_history":{"started_at_ms":7801},"live":{"started_at":1}})
            ),
            Some(7801)
        );
    }
    fn item(n: u64, uid: u64) -> HistoryItem {
        HistoryItem {
            sequence: n,
            event: LiveEvent::danmaku(77, Some(uid), "Synthetic fixture", "fixture only"),
        }
    }
    #[test]
    fn lake_peek_opens_uncached_sender_not_same_display_name() {
        let mut pane = HistoryPane::default();
        let head = head("memory-session", 7);
        for (seq, uid) in [(6, 31), (5, 32)] {
            assert!(pane.open_peek(&head, &item(seq, uid)));
            let card = pane.viewer.as_ref().unwrap();
            assert_eq!(card.key, format!("uid:{uid}"));
            assert_eq!(card.origin, ViewerOrigin::History(seq));
            assert_eq!(card.identity.as_ref().unwrap().0, Some(uid));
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
            confirmed_name: None,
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
    fn live_peek_refreshes_the_archive_without_displacing_the_viewer_read() {
        let mut pane = HistoryPane::default();
        pane.observe(&head("open", 2));
        feed(&mut pane, 2, 2);
        assert!(pane.open_peek(&head("open", 7), &item(7, 2)));
        assert_eq!(pane.anchor, 7);
        assert!(pane.pages.is_empty() && !pane.viewer_loaded());
        let card = pane.fetch(Key::Viewer("uid:2".into())).unwrap();
        assert!(pane.fetch(Key::Feed(7)).is_none());
        pane.accept(response(card, vec![item(7, 2)], 7, Some(1)));
        assert!(pane.viewer_loaded());
        feed(&mut pane, 7, 7);
        assert!(pane.viewer_loaded());
        pane.dismiss();
        assert_eq!(pane.pages[0].1.items[0].sequence, 7);
        assert_eq!(pane.return_focus, Some(7));
        pane.observe(&head("next", 0));
        assert!(pane.pages.is_empty() && pane.return_focus.is_none());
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
    fn received_emote_same_sequence_repaints_after_metadata_without_crossing_archive() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let mut pane = HistoryPane::default();
        let mut head = head("synthetic archive", 1);
        pane.observe(&head);
        pane.assets.scope(None, head.session());
        let url = "https://i1.hdslb.com/bfs/emote/sample.png";
        let texture = ctx.load_texture(
            "memory",
            egui::ColorImage::filled([2, 2], egui::Color32::GREEN),
            Default::default(),
        );
        let id = texture.id();
        pane.assets.inject(url, texture);
        let mut entry = item(1, 2);
        entry.event.message = "A[x]B".into();
        let paint = |pane: &mut HistoryPane, head: &HistoryHead| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                pane.show(ui, head, true, false, true);
            });
            output.textures_delta.clear();
            let image = output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id==id));
            let literal = output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="A[x]B"));
            (image, literal)
        };
        let req = pane.fetch(Key::Feed(1)).unwrap();
        pane.accept(response(req, vec![entry.clone()], 1, None));
        assert_eq!(paint(&mut pane, &head), (false, true));
        head.revision += 1;
        pane.observe(&head);
        entry.event.emotes =
            serde_json::from_value(serde_json::json!([{"text":"[x]","url":url}])).unwrap();
        let req = pane.fetch(Key::Feed(1)).unwrap();
        let mut updated = response(req, vec![entry.clone()], 1, None);
        updated.result.as_mut().unwrap().stats.metadata_revision = head.revision;
        pane.accept(updated);
        assert_eq!(paint(&mut pane, &head), (true, false));
        assert_eq!(pane.anchor, 1);
        head.session = "replacement archive".into();
        head.revision = 0;
        pane.observe(&head);
        let req = pane.fetch(Key::Feed(1)).unwrap();
        pane.accept(response(req, vec![entry], 1, None));
        assert_eq!(paint(&mut pane, &head), (false, true));
    }

    fn viewer_frame(
        ctx: &egui::Context,
        pane: &mut HistoryPane,
        head: &HistoryHead,
        size: [f32; 2],
        english: bool,
        ready: bool,
    ) -> (Vec<String>, Option<HistoryRead>) {
        viewer_frame_with_events(ctx, pane, head, size, english, ready, Vec::new())
    }

    fn viewer_frame_with_events(
        ctx: &egui::Context,
        pane: &mut HistoryPane,
        head: &HistoryHead,
        size: [f32; 2],
        english: bool,
        ready: bool,
        events: Vec<egui::Event>,
    ) -> (Vec<String>, Option<HistoryRead>) {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        let mut request = None;
        let mut frame = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ui| {
                let mut list = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("archive-test")
                        .max_rect(danmaku_native_scene::history_list_rect(rect)),
                );
                request = pane.show(&mut list, head, english, false, ready);
            },
        );
        frame.textures_delta.clear();
        let labels = frame
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) if t.visual_bounding_rect().intersects(s.clip_rect) => {
                    Some(t.galley.job.text.clone())
                }
                _ => None,
            })
            .collect();
        (labels, request)
    }

    #[test]
    fn long_viewer_messages_are_reachable_by_wheel_and_keyboard_without_scrolling_back() {
        let h = head("minimum-viewport", 3);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        let load = |pane: &mut HistoryPane, uid: u64| {
            let key = format!("uid:{uid}");
            pane.select_viewer(key.clone(), 3);
            let req = pane.fetch(Key::Viewer(key)).unwrap();
            let mut messages = vec![item(3, uid), item(2, uid), item(1, uid)];
            messages[0].event.message =
                format!("First {}", "synthetic very long message ".repeat(65));
            messages[1].event.message =
                format!("Second {}", "synthetic packed message ".repeat(85));
            messages[2].event.message = "Third message".into();
            pane.accept(response(req, messages, 3, Some(3)));
        };
        let ctx = egui::Context::default();
        let frame = |pane: &mut HistoryPane, events| {
            let (labels, read) =
                viewer_frame_with_events(&ctx, pane, &h, [780., 580.], true, true, events);
            assert!(
                read.is_none(),
                "scrolling doesn't dispatch archive requests"
            );
            assert!(
                labels.iter().any(|s| s == "Back to this session"),
                "Back never scrolls away"
            );
            (
                labels.iter().any(|s| s.starts_with("First ")),
                labels.iter().any(|s| s == "Third message"),
            )
        };
        let key = |key| {
            [true, false]
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .to_vec()
        };
        load(&mut pane, 2);
        assert_eq!(frame(&mut pane, vec![]), (true, false));
        assert_eq!(
            frame(&mut pane, key(egui::Key::End)),
            (true, false),
            "Back focus doesn't scroll the message region"
        );
        for _ in 0..4 {
            frame(
                &mut pane,
                vec![
                    egui::Event::PointerMoved(egui::pos2(130., 260.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -700.),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(
            frame(&mut pane, vec![]),
            (false, true),
            "wheel reveals fully wrapped third message"
        );
        assert_eq!(
            frame(&mut pane, vec![]),
            (false, true),
            "scroll stays put on repaint"
        );

        load(&mut pane, 3);
        assert_eq!(
            frame(&mut pane, vec![egui::Event::PointerGone]),
            (true, false),
            "another viewer starts at their newest message"
        );
        frame(&mut pane, key(egui::Key::Tab)); // Back → message region.
        frame(&mut pane, key(egui::Key::End));
        assert_eq!(
            frame(&mut pane, vec![]),
            (false, true),
            "keyboard End reaches third message"
        );
        frame(&mut pane, key(egui::Key::Home));
        assert_eq!(
            frame(&mut pane, vec![]),
            (true, false),
            "keyboard Home restores first message"
        );
        for _ in 0..8 {
            frame(&mut pane, key(egui::Key::PageDown));
        }
        assert_eq!(frame(&mut pane, vec![]), (false, true));
        for _ in 0..8 {
            frame(&mut pane, key(egui::Key::PageUp));
        }
        assert_eq!(frame(&mut pane, vec![]), (true, false));
    }

    #[test]
    fn viewer_distinguishes_waiting_a_confirmed_empty_result_and_a_read_failure() {
        let preview = OfflinePreview::open().unwrap();
        let h = HistoryHead::read(&preview.snapshot_since(None).unwrap()).unwrap();
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        pane.select_viewer("uid:2".into(), 1);
        let ctx = egui::Context::default();
        let size = [780., 580.];

        let (waiting, request) = viewer_frame(&ctx, &mut pane, &h, size, true, false);
        assert!(request.is_none(), "another bridge request owns the slot");
        assert!(
            waiting
                .iter()
                .any(|s| s == "Reading this viewer’s messages…")
        );
        assert!(!waiting.iter().any(|s| s == "No messages tonight yet"));

        let (_, request) = viewer_frame(&ctx, &mut pane, &h, size, true, true);
        let request = request.expect("viewer page requested when transport is ready");
        let (loading, duplicate) = viewer_frame(&ctx, &mut pane, &h, size, true, true);
        assert!(duplicate.is_none());
        assert!(
            loading
                .iter()
                .any(|s| s == "Reading this viewer’s messages…")
        );

        let reply = request.execute(&preview);
        let page = reply.result.as_ref().unwrap();
        assert!(page.items.is_empty());
        assert_eq!(page.viewer_messages, Some(0));
        pane.accept(reply);
        let (empty, request) = viewer_frame(&ctx, &mut pane, &h, size, true, true);
        assert!(request.is_none());
        assert!(empty.iter().any(|s| s == "No messages tonight yet"));
        assert!(empty.iter().any(|s| s == "Session messages: 0"));
        assert!(!empty.iter().any(|s| s == "Reading this viewer’s messages…"));

        pane.select_viewer("uid:2".into(), 1);
        let mut read = viewer_frame(&ctx, &mut pane, &h, size, true, true)
            .1
            .unwrap();
        // The isolated controller rejects a mismatched room/session.
        read.session.push_str("-stale");
        let mut reply = read.execute(&preview);
        assert!(reply.result.is_err());
        reply.request.session = h.session.clone();
        pane.accept(reply);
        let (failure, no_retry_loop) = viewer_frame(&ctx, &mut pane, &h, size, true, true);
        assert!(no_retry_loop.is_none());
        assert!(failure.iter().any(|s| s == "Retry"));
        assert!(
            !failure
                .iter()
                .any(|s| s == "No messages tonight yet" || s == "Reading this viewer’s messages…")
        );
    }

    #[cfg(feature = "qa-fixtures")]
    #[tokio::test]
    async fn gift_only_viewer_has_no_recent_speech_but_paid_chat_still_does() {
        use danmakuvoice_engine::live::synthetic::{SyntheticFeed, SyntheticKind, SyntheticViewer};
        let mut feed = SyntheticFeed::start().unwrap();
        let mut updates = feed.subscribe();
        let _ = feed
            .submit(SyntheticViewer::A, SyntheticKind::Gift)
            .await
            .unwrap();
        let last = feed
            .submit(SyntheticViewer::B, SyntheticKind::Highlight)
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while updates.borrow_and_update().received < last {
                updates.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        let h = head(&feed.history_stats().session_id, last);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        let ctx = egui::Context::default();
        for (viewer, uid, sequence, count) in
            [(SyntheticViewer::A, 1, 1, 0), (SyntheticViewer::B, 2, 2, 1)]
        {
            let key = format!("uid:{uid}");
            pane.select_viewer(key.clone(), sequence);
            let req = pane.fetch(Key::Viewer(key)).unwrap();
            let page = feed
                .history_page(&h.session, None, 3, Some(viewer))
                .unwrap();
            assert_eq!(page.viewer_messages, Some(count));
            assert_eq!(page.items.len(), count as usize);
            pane.accept(HistoryReply {
                request: req,
                confirmed_name: None,
                result: Ok(page),
            });
            for (size, english) in [([780., 580.], true), ([1040., 740.], false)] {
                let (labels, request) = viewer_frame(&ctx, &mut pane, &h, size, english, true);
                assert!(request.is_none());
                assert_eq!(
                    labels.iter().any(
                        |s| ["No messages tonight yet", "今晚还没说过话"].contains(&s.as_str())
                    ),
                    count == 0
                );
                assert!(
                    !labels.iter().any(|s| s.contains('¥')),
                    "the legacy viewer drawer shows speech only, not the archive price suffix"
                );
                assert_eq!(labels.iter().any(|s| s == "合成样例 2"), count == 1);
            }
        }
        feed.stop().await.unwrap();
    }

    #[test]
    fn archive_and_viewer_card_paint_observed_clock_even_across_local_midnight() {
        // Independently translate two known local times to epoch milliseconds for this
        // machine. Production goes the other direction. No OS timezone setting is changed.
        let before = fixture_local_ms(2024, 6, 13, 23, 59);
        let after = fixture_local_ms(2024, 6, 14, 0, 0);
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let h = head("clock-fixture", 4);
        let mut pane = HistoryPane::default();
        pane.observe(&h);
        let rows = [(4, after), (3, before), (2, 0), (1, u64::MAX)].map(|(n, ts)| {
            let mut row = item(n, 2);
            row.event.observed_at_ms = ts;
            row
        });
        let req = pane.fetch(Key::Feed(4)).unwrap();
        pane.accept(response(req, rows.to_vec(), 4, None));
        let labels = |pane: &mut HistoryPane| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(360.);
                assert!(pane.show(ui, &h, true, false, true).is_none());
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.job.text.clone(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let feed_labels = labels(&mut pane);
        for label in ["00:00", "23:59", "#2", "#1"] {
            assert!(
                feed_labels.iter().any(|(s, _)| s == label),
                "missing feed metadata {label}"
            );
        }
        pane.select_viewer("uid:2".into(), 4);
        let req = pane.fetch(Key::Viewer("uid:2".into())).unwrap();
        pane.accept(response(req, rows[..3].to_vec(), 4, Some(4)));
        let card_labels = labels(&mut pane);
        for label in ["00:00", "23:59", "#2"] {
            assert!(
                card_labels.iter().any(|(s, _)| s == label),
                "missing viewer metadata {label}"
            );
        }
        let rect = |label: &str| card_labels.iter().find(|(s, _)| s == label).unwrap().1;
        assert!(
            rect("00:00").left() - rect("fixture only").right() > 150.,
            "short bodies stay at the left edge; their clocks stay at the right"
        );
    }

    #[cfg(windows)]
    fn fixture_local_ms(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> u64 {
        use windows_sys::Win32::{
            Foundation::{FILETIME, SYSTEMTIME},
            System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTimeEx},
        };
        let local = SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            wHour: hour,
            wMinute: minute,
            ..Default::default()
        };
        let mut utc = SYSTEMTIME::default();
        let mut ft = FILETIME::default();
        // SAFETY: null selects the active Windows time zone; valid in/out structures.
        unsafe {
            assert_ne!(
                TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(), &local, &mut utc),
                0
            );
            assert_ne!(SystemTimeToFileTime(&utc, &mut ft), 0);
        }
        (((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)) / 10_000)
            - 11_644_473_600_000
    }
    #[cfg(not(windows))]
    fn fixture_local_ms(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> u64 {
        use chrono::TimeZone;
        chrono::Local
            .with_ymd_and_hms(
                year.into(),
                month.into(),
                day.into(),
                hour.into(),
                minute.into(),
                0,
            )
            .single()
            .unwrap()
            .timestamp_millis() as u64
    }

    #[test]
    fn avatar_fallback_matches_the_legacy_unicode_and_numeric_palette() {
        // Obtained from the repository's helpers.mjs identityColor and lake.css,
        // including a case where rounding the UID for JS display changes its swatch.
        let colors = [
            0xf6b6cc, 0x8fdcc9, 0xcdbbf4, 0xf8c9a2, 0xaac9f6, 0xbfe5a6, 0xf5d779,
        ];
        fn hex(c: egui::Color32) -> u32 {
            u32::from_be_bytes([0, c.r(), c.g(), c.b()])
        }
        for (i, col) in colors.into_iter().enumerate() {
            assert_eq!(
                hex(avatar_fallback_color(Some(i as u64 + 1), "unused name")),
                col
            );
        }
        for (uid, name, col) in [
            (None, "", 0xf6b6cc),
            (Some(0), "🌙", 0xbfe5a6),
            (None, "𠮷野家", 0xf5d779),
            (None, "夜舟🌙🌙🌙🌙🌙🌙🌙🌙🌙🌙", 0x8fdcc9),
            (Some(9_007_199_254_740_993), "", 0xaac9f6),
            (Some(u64::MAX), "", 0xcdbbf4),
        ] {
            assert_eq!(hex(avatar_fallback_color(uid, name)), col);
        }
    }

    #[test]
    fn price_uses_the_normalized_total_without_inventing_paid_events() {
        for bad in [0., -0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(archive_price(bad).is_none());
        }
        for (amount, label) in [
            (594., "¥594"),
            (1.003, "¥1.003"),
            (1e-6, "¥0.000001"),
            (1e-7, "¥1e-7"),
            (1e21, "¥1e+21"),
        ] {
            assert_eq!(archive_price(amount).as_deref(), Some(label));
        }
    }

    #[test]
    fn compact_lake_rows_keep_archive_identity_stride_and_viewer_click() {
        const COUNT: u64 = 100_003;
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| {
            s.interaction.tooltip_delay = 0.;
            s.animation_time = 0.;
        });
        let mut fonts = egui::FontDefinitions::default();
        // An in-memory font alias suffices for layout/hit testing; never query Windows fonts.
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::ITALIC.into()),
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
        top.user_name = "Synthetic earlier name".into();
        top.price_yuan = 1.25; // already the total for all three; do not multiply again.
        let sc = &mut pane.pages[0].1.items[1].event;
        sc.kind = EventKind::SuperChat;
        sc.user_name = "Synthetic renamed viewer".into(); // same UID, same avatar tint
        sc.message = "Hi".into();
        sc.price_yuan = 30.;
        let free = &mut pane.pages[0].1.items[2].event;
        free.kind = EventKind::Gift;
        free.coin_type = Some("silver".into());
        free.user_id = None;
        free.user_name = "小湖🌙".into(); // hash by Unicode code point when UID is absent
        free.gift_name = "Free".into();
        free.quantity = 100;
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
        // Compare the rendered 20dp fallback circles (not a color value computed by the test).
        let avatar_fills: Vec<_> = rows
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius == 10. => Some(c.fill),
                _ => None,
            })
            .take(3)
            .collect();
        let mint = egui::Color32::from_rgb(0x8f, 0xdc, 0xc9);
        let blue = egui::Color32::from_rgb(0xaa, 0xc9, 0xf6);
        assert_eq!(
            avatar_fills,
            [mint, mint, blue],
            "two names with UID 2 and one name-only Unicode viewer"
        );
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
        let prices: Vec<_> = texts
            .iter()
            .filter(|t| t.galley.job.text.starts_with('¥'))
            .collect();
        assert_eq!(
            prices
                .iter()
                .map(|t| t.galley.job.text.as_str())
                .collect::<Vec<_>>(),
            ["¥1.25", "¥30"],
            "exact archived totals, never synthetic amounts on free gifts"
        );
        let p = prices[0];
        assert_eq!(
            p.galley.job.sections[0].format.font_id,
            egui::FontId::new(19., egui::FontFamily::Name(crate::fonts::ITALIC.into()))
        );
        assert_eq!(p.fallback_color, body.fallback_color);
        assert!(!p.galley.elided);
        assert!(
            body.pos.x + body.galley.size().x + 7.9 <= p.pos.x,
            "ellipsis must not overlap the price"
        );
        assert!(p.pos.x + p.galley.size().x <= 300. - 12.);
        let short = texts.iter().find(|t| t.galley.job.text == "Hi").unwrap();
        assert!(
            (prices[1].pos.x - (short.pos.x + short.galley.size().x) - 8.).abs() < 0.1,
            "8dp inline price gap on short bodies"
        );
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
        assert_eq!(stride, COMPACT_ROW_HEIGHT + 6.);
        // Click the body (not the old name-only label) and verify one session-scoped UID request.
        let pos = body.pos + egui::vec2(6., 7.);
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![]);
        let hover = frame(vec![]).0;
        assert!(
            hover.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == expected && !t.galley.elided)),
            "hover must preserve the complete untruncated message"
        );
        assert_eq!(
            hover
                .iter()
                .filter(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "¥1.25")
                )
                .count(),
            2,
            "the full price is in the tooltip as well as the summary"
        );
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
        frame(&h, Some(egui::Key::Escape));
        assert_eq!(frame(&h, None).1.unwrap().height(), row.height());
        frame(&h, Some(egui::Key::ArrowUp));
        assert_eq!(
            frame(&h, Some(egui::Key::Enter)).0,
            Some(Key::Viewer("uid:2".into()))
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
    fn closing_for_a_viewer_action_does_not_arm_row_focus() {
        let mut pane = HistoryPane::default();
        pane.observe(&head("action-exit", 32));
        pane.select_viewer("uid:2".into(), 31);
        let read = pane.fetch(Key::Viewer("uid:2".into())).unwrap();
        pane.close_viewer();
        pane.accept(read.fail("late viewer failure".into()));
        assert!(pane.viewer.is_none());
        assert!(pane.pending.is_none());
        assert!(pane.error.is_none());
        assert_eq!(pane.return_focus, None);
    }

    #[test]
    fn tab_aborts_back_focus_while_the_visible_row_is_loading() {
        let ctx = egui::Context::default();
        let history = head("delayed-back", 32);
        let mut pane = HistoryPane::default();
        pane.observe(&history);
        pane.return_focus = Some(31);
        let size = [780., 580.];
        let (_, request) = viewer_frame(&ctx, &mut pane, &history, size, true, true);
        assert_eq!(request.unwrap().key, Key::Feed(32));
        assert_eq!(pane.return_focus, Some(31));

        let tab = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, duplicate) =
            viewer_frame_with_events(&ctx, &mut pane, &history, size, true, true, vec![tab]);
        assert!(duplicate.is_none());
        assert!(pane.pending.is_some());
        assert_eq!(pane.return_focus, None);
    }

    #[test]
    fn first_packet_replaces_the_empty_page_in_either_reply_order() {
        for early in [true, false] {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx, true).unwrap();
            let mut pane = HistoryPane::default();
            let draw = |pane: &mut HistoryPane, total| {
                viewer_frame(&ctx, pane, &head("new", total), [780., 580.], false, true)
            };
            let empty = draw(&mut pane, 0).1.unwrap();
            assert_eq!(empty.key, Key::Feed(0));
            if early {
                pane.accept(response(empty.clone(), vec![], 0, None));
            }
            let (labels, request) = draw(&mut pane, 1);
            let current = request.unwrap();
            assert_eq!(current.key, Key::Feed(1));
            assert!(
                !labels
                    .iter()
                    .any(|s| s == "本场还没有弹幕" || s.starts_with("1 ·"))
            );
            if !early {
                pane.accept(response(empty, vec![], 0, None));
            }
            pane.accept(response(current, vec![item(1, 7)], 1, None));
            let labels = draw(&mut pane, 1).0;
            assert!(labels.iter().any(|s| s == "fixture only"), "{labels:?}");
            assert_eq!(pane.anchor, 1);
            draw(&mut pane, 2);
            assert_eq!(pane.anchor, 1);
        }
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
        p.reopen_archive(&head("a", 221));
        assert_eq!(p.page_upper(0), 221);
        assert!(p.pages.is_empty() && p.at_top());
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
