mod lake_editor;
mod panel;
use danmakuvoice::native_console::{ConsoleAction, ConsoleScope};
use danmakuvoice::native_console::{ConsoleOutcome, FaceTicket, StreamField};
use eframe::egui;
pub(crate) use lake_editor::{ConsoleHost, LakeEditor, edit_gesture};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
struct AreaGroup {
    name: String,
    children: Vec<(u64, String)>,
}

#[derive(Default, Clone, Debug)]
pub struct ConsoleView {
    pub lake_room: String,
    pub scope: ConsoleScope,
    title: String,
    area: u64,
    areas: Vec<AreaGroup>,
    live: bool,
    has_key: bool,
}
impl ConsoleView {
    pub(crate) fn preparation_title(&self) -> Option<&str> {
        (self.scope.room.is_some() && !self.live && !self.title.is_empty()).then_some(&self.title)
    }
    fn group(&self, id: u64) -> Option<&AreaGroup> {
        self.areas
            .iter()
            .find(|g| g.children.iter().any(|(child, _)| *child == id))
    }
    fn categories(&self, ui: &mut egui::Ui, area: &mut u64, english: bool, compact: bool) {
        let tr = |zh, en| if english { en } else { zh };
        let name = self
            .group(*area)
            .map_or(tr("请选择", "Select a category"), |g| g.name.as_str());
        panel::area_picker(
            ui,
            "broadcast-parent",
            tr("分区", "Category"),
            name,
            compact,
            |ui| {
                for group in &self.areas {
                    let current = group.children.iter().any(|(id, _)| id == area);
                    if ui.selectable_label(current, &group.name).clicked() && !current {
                        *area = group.children[0].0;
                    }
                }
            },
        );
        if let Some(group) = self.group(*area) {
            let name = group
                .children
                .iter()
                .find(|(id, _)| id == area)
                .map_or("", |(_, name)| name.as_str());
            panel::area_picker(
                ui,
                "broadcast-category",
                tr("子分区", "Subcategory"),
                name,
                compact,
                |ui| {
                    for (id, name) in &group.children {
                        ui.selectable_value(area, *id, name);
                    }
                },
            );
        }
    }
    pub fn read(view: &Value) -> Result<Self, String> {
        let v = &view["broadcast"];
        let lake_room =
            crate::lake_header::room_label(view, view["preferences"]["language"] == "en");
        let Some(scope) = v.get("scope") else {
            return Ok(Self {
                lake_room,
                ..Default::default()
            });
        };
        let mut areas = vec![];
        for parent in v["areas"].as_array().into_iter().flatten() {
            let children: Vec<_> = parent["children"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|child| {
                    Some((child["id"].as_u64()?, child["name"].as_str()?.to_owned()))
                })
                .collect();
            if !children.is_empty() {
                areas.push(AreaGroup {
                    name: parent["name"].as_str().unwrap_or_default().to_owned(),
                    children,
                });
            }
        }
        Ok(Self {
            lake_room,
            scope: serde_json::from_value(scope.clone()).map_err(|e| e.to_string())?,
            title: v["room"]["title"].as_str().unwrap_or_default().into(),
            area: v["room"]["area_id"].as_u64().unwrap_or(0),
            live: v["room"]["live_status"] == 1,
            has_key: v["has_stream_key"] == true,
            areas,
        })
    }
}

#[derive(Default)]
struct Status {
    original: String,
    english: Option<String>,
}
impl Status {
    fn timeout() -> Self {
        Self::localized(
            "验证等待已超时，请重新开播。",
            "Verification timed out. Start the broadcast again.",
        )
    }
    fn localized(original: impl Into<String>, english: impl Into<String>) -> Self {
        Self {
            original: original.into(),
            english: Some(english.into()),
        }
    }
    fn text(&self, english: bool) -> &str {
        if english {
            self.english.as_deref().unwrap_or(&self.original)
        } else {
            &self.original
        }
    }
    fn show(&self, ui: &mut egui::Ui, english: bool) {
        if self.original.is_empty() {
            return;
        }
        let ink = crate::settings_ui::Ink::new(ui);
        let color = if self.english.is_none() {
            ink.rose
        } else {
            ink.secondary
        };
        ui.add_space(3.);
        ui.label(
            egui::RichText::new(self.text(english))
                .size(13.)
                .color(color),
        );
    }
}

#[derive(Default)]
pub struct ConsolePane {
    open: bool,
    appeared: Option<f64>,
    english: Option<bool>,
    forget_face: bool,
    draft: Option<(ConsoleScope, String, u64)>,
    title_composing: bool,
    message: Status,
    expired: bool,
    face: Option<FaceTicket>,
    next_poll: Option<Instant>,
    verified: bool,
    texture: Option<egui::TextureHandle>,
    revealed: Option<(ConsoleScope, StreamField, StreamField)>,
}
impl ConsolePane {
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub(crate) fn showing_private_content(&self) -> bool {
        self.face.is_some() || self.revealed.is_some()
    }
    fn clear_face(&mut self) {
        self.texture = None;
        self.face = None;
        self.verified = false;
        self.next_poll = None;
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn settle(
        &mut self,
        scope: ConsoleScope,
        next: &ConsoleView,
        result: Result<ConsoleOutcome, String>,
    ) {
        let stale = !scope.same_account_room(next.scope)
            || scope.room.is_some() && scope.room != next.scope.room;
        if stale
            && self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.0 == next.scope)
        {
            return;
        }
        if matches!(result, Ok(ConsoleOutcome::Forgotten)) {
            self.clear_face();
            self.revealed = None;
            self.draft = None;
            if self.open && self.message.original.is_empty() {
                self.message = Status::localized("已清理", "Cleared");
            }
            return;
        }
        if !self.open || stale {
            self.close();
            return;
        }
        self.message = match result {
            Ok(ConsoleOutcome::Forgotten) => unreachable!(),
            Ok(ConsoleOutcome::Revealed(address, key)) => {
                self.revealed = Some((scope, address, key));
                Status::default()
            }
            Ok(ConsoleOutcome::Face(ticket)) => {
                self.clear_face();
                self.next_poll = ticket.poll.then(|| Instant::now() + Duration::from_secs(5));
                self.face = Some(ticket);
                Status::default()
            }
            Ok(ConsoleOutcome::Checked(_)) if self.expired => Status::timeout(),
            Ok(ConsoleOutcome::Checked(_)) if self.face.is_none() => return,
            Ok(ConsoleOutcome::Checked(verified)) => {
                self.verified = verified;
                self.next_poll = Some(Instant::now() + Duration::from_secs(5));
                Status::default()
            }
            Ok(ConsoleOutcome::Updated(value)) => {
                self.clear_face();
                self.revealed = None;
                self.draft = None;
                if let Some(error) = value["obs"]["error"].as_str() {
                    Status::localized(
                        format!(
                            "平台已{}播，OBS 联动失败：{error}",
                            if next.live { "开" } else { "下" }
                        ),
                        format!(
                            "Platform broadcast {}; OBS integration failed: {error}",
                            if next.live { "started" } else { "ended" }
                        ),
                    )
                } else if let Some(outcome) = value["obs"]["outcome"].as_str() {
                    match outcome {
                        "already_streaming" => Status::localized(
                            "已开播。OBS 正在推流，已保留原推流设置。",
                            "Live. OBS was already streaming; existing stream settings were preserved.",
                        ),
                        "started" => Status::localized(
                            "已开播，OBS 已开始推流。",
                            "Live. OBS started streaming.",
                        ),
                        "starting" => Status::localized(
                            "已开播，OBS 正在启动推流。",
                            "Live. OBS is starting the stream.",
                        ),
                        "stopped" => Status::localized(
                            "已下播，OBS 已停止推流。",
                            "Broadcast ended. OBS stopped streaming.",
                        ),
                        "stopping" => Status::localized(
                            "已下播，OBS 正在停止推流。",
                            "Broadcast ended. OBS is stopping the stream.",
                        ),
                        "not_streaming" => Status::localized(
                            "已下播，OBS 未在推流。",
                            "Broadcast ended. OBS was not streaming.",
                        ),
                        _ => Status::localized("已更新开播台", "Broadcast console updated"),
                    }
                } else {
                    Status::localized("已更新开播台", "Broadcast console updated")
                }
            }
            Err(error) => {
                self.clear_face();
                self.revealed = None;
                Status {
                    original: error,
                    english: None,
                }
            }
        };
    }
    #[cfg(all(test, feature = "qa-fixtures"))]
    pub(crate) fn message(&self) -> &str {
        self.message.text(false)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &ConsoleView,
        enabled: bool,
        english: bool,
    ) -> (bool, Option<ConsoleAction>) {
        let tr = |zh, en| if english { en } else { zh };
        if !self.open {
            self.open = crate::settings_ui::route(
                ui,
                crate::settings_ui::Mark::Console,
                tr("开播台", "Broadcast console"),
                tr(
                    "直播标题、分区与开播操作",
                    "Title, category and broadcast controls",
                ),
                enabled,
            );
            return (self.open, None);
        }
        let ink = crate::settings_ui::Ink::new(ui);
        let owner = view.scope.uid.is_some();
        let leave =
            owner && crate::settings_ui::back_link(ui, tr("关闭开播台", "Close broadcast console"));
        if leave || self.face.is_none() && !self.title_composing && crate::settings_ui::back_key(ui)
        {
            self.close();
            return (true, None);
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|(scope, _, _)| *scope != view.scope)
        {
            self.message = Status::default();
            self.draft = None;
        }
        if self
            .revealed
            .as_ref()
            .is_some_and(|(scope, _, _)| *scope != view.scope || !view.has_key)
        {
            self.revealed = None;
        }
        if self
            .face
            .as_ref()
            .is_some_and(|t| t.scope != view.scope || t.area != view.area || view.live)
        {
            self.clear_face();
        }
        let language_changed = self
            .english
            .replace(english)
            .is_some_and(|previous| previous != english);
        if self.face.is_some()
            && (language_changed
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.clear_face();
            self.forget_face = true;
        }
        if self.forget_face {
            if enabled {
                self.forget_face = false;
                return (true, Some(ConsoleAction::Forget));
            }
            return (true, None);
        }
        if self.expired && enabled {
            self.expired = false;
            return (true, Some(ConsoleAction::Forget));
        }
        if let Some(ticket) = self.face.as_ref() {
            let now = Instant::now();
            if now >= ticket.expires {
                self.clear_face();
                self.message = Status::timeout();
                self.expired = !enabled;
                return (true, enabled.then_some(ConsoleAction::Forget));
            }
            let texture = self.texture.get_or_insert_with(|| {
                let side = ticket.pixels.side();
                ui.ctx().load_texture(
                    "broadcast-face",
                    egui::ColorImage::from_gray([side, side], ticket.pixels.as_gray8()),
                    egui::TextureOptions::NEAREST,
                )
            });
            ui.add_space(14.);
            ui.weak("FACE CHECK");
            ui.heading(tr("开播前需要验证本人", "Verify before going live"));
            ui.label(tr(
                "请使用哔哩哔哩完成本人验证",
                "Verify your identity with Bilibili",
            ));
            let size =
                (216. / ticket.pixels.side() as f32).floor().max(1.) * ticket.pixels.side() as f32;
            ui.image((texture.id(), egui::vec2(size, size)));
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr("取消验证", "Cancel verification")),
                )
                .clicked()
            {
                self.clear_face();
                return (true, Some(ConsoleAction::Forget));
            }
            if !ticket.poll {
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(tr(
                            "已完成验证，手动重试开播",
                            "Verification complete; retry going live",
                        )),
                    )
                    .clicked()
                {
                    let area = ticket.area;
                    self.clear_face();
                    return (true, Some(ConsoleAction::Start(area)));
                }
            } else if enabled && self.verified {
                let id = ticket.id;
                self.clear_face();
                return (true, Some(ConsoleAction::Resume(id)));
            } else if enabled && self.next_poll.is_some_and(|due| now >= due) {
                self.next_poll = None;
                return (true, Some(ConsoleAction::Check(ticket.id)));
            }
            ui.ctx().request_repaint_after(
                self.next_poll
                    .unwrap_or(ticket.expires)
                    .min(ticket.expires)
                    .saturating_duration_since(now),
            );
            return (true, None);
        }
        if !owner || view.scope.room.is_none() {
            panel::intro(ui, &mut self.appeared, english, owner, !enabled && owner);
            let label = if owner {
                tr("读取本人直播间", "Load my room")
            } else {
                tr("返回账号页", "Back to account")
            };
            let clicked = ui
                .vertical_centered(|ui| {
                    ui.add_enabled(
                        enabled || !owner,
                        ink.primary(label).min_size(egui::vec2(158., 36.)),
                    )
                    .clicked()
                })
                .inner;
            if clicked {
                if owner {
                    return (true, Some(ConsoleAction::Refresh));
                }
                self.close();
            }
            if owner && !self.message.original.is_empty() {
                ui.add_space(10.);
                self.message.show(ui, english);
            }
            return (true, None);
        }
        let (_, title, area) = self
            .draft
            .get_or_insert_with(|| (view.scope, view.title.clone(), view.area));
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("broadcast console")
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    if let Some(room) = view.scope.room {
                        ui.add_space(6.);
                        panel::status(
                            ui,
                            &format!(
                                "{} {room} · {}",
                                tr("本人直播间", "My room"),
                                if view.live {
                                    tr("直播中", "Live")
                                } else {
                                    tr("未开播", "Offline")
                                }
                            ),
                            view.live,
                        );
                        ui.separator();
                        ui.add_space(5.);
                        let label = tr("直播标题", "Broadcast title");
                        let caption = ui.label(egui::RichText::new(label).color(ink.secondary));
                        let title_field = ui.add(crate::pacing::text(
                            egui::TextEdit::singleline(title)
                                .font(egui::FontId::proportional(18.))
                                .margin(egui::Margin::symmetric(10, 8))
                                .desired_width(ui.available_width())
                                .char_limit(40)
                                .id(egui::Id::new((
                                    "broadcast-title",
                                    view.scope.uid,
                                    view.scope.room,
                                )))
                                .return_key(None),
                        ));
                        ui.painter().text(
                            egui::pos2(ui.max_rect().right(), caption.rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            format!("{} / 40", title.chars().count()),
                            egui::FontId::proportional(12.5),
                            ink.quiet,
                        );
                        title_field
                            .ctx
                            .accesskit_node_builder(title_field.id, |n| n.set_label(label));
                        let ime = crate::rule_toggles::ime_state(
                            ui,
                            &title_field,
                            &mut self.title_composing,
                        );
                        let enter = title_field.has_focus()
                            && !ime
                            && !self.title_composing
                            && ui.input(|input| {
                                input.events.iter().any(|event| {
                                    matches!(
                                        event,
                                        egui::Event::Key {
                                            key: egui::Key::Enter,
                                            pressed: true,
                                            repeat: false,
                                            ..
                                        }
                                    )
                                })
                            });
                        if !title_field.has_focus() {
                            self.title_composing = false;
                        }
                        ui.add_space(5.);
                        let previous_area = *area;
                        view.categories(ui, area, english, false);
                        if title_field.changed() || previous_area != *area {
                            self.message = Status::default();
                        }
                        let dirty = *title != view.title || *area != view.area;
                        let valid =
                            *area > 0 && !title.trim().is_empty() && !ime && !self.title_composing;
                        ui.add_space(6.);
                        ui.horizontal_wrapped(|ui| {
                            if dirty {
                                if ui
                                    .add_enabled(
                                        valid,
                                        ink.primary(tr(
                                            "保存标题与分区",
                                            "Save title and category",
                                        )),
                                    )
                                    .clicked()
                                    || valid && enter
                                {
                                    action = Some(ConsoleAction::Update {
                                        title: title.clone(),
                                        area: *area,
                                    });
                                } else if ui.button(tr("取消更改", "Cancel changes")).clicked()
                                {
                                    title.clone_from(&view.title);
                                    *area = view.area;
                                    self.message =
                                        Status::localized("已取消更改", "Changes discarded");
                                }
                            } else if ui.button(tr("读取本人直播间", "Load my room")).clicked()
                            {
                                action = Some(ConsoleAction::Refresh);
                            }
                        });
                        ui.add_space(6.);
                        ui.separator();
                        ui.add_space(5.);
                        if dirty && !view.live {
                            crate::settings_ui::hint(
                                ui,
                                tr(
                                    "开播时会一并保存标题与分区。",
                                    "Going live will also save the title and category.",
                                ),
                            );
                        }
                        ui.vertical_centered(|ui| {
                            if view.live {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(tr("下播", "End stream"))
                                                .color(ink.rose),
                                        )
                                        .min_size(egui::vec2(ui.available_width(), 36.))
                                        .corner_radius(18),
                                    )
                                    .clicked()
                                {
                                    action = Some(ConsoleAction::Stop);
                                }
                            } else if ui
                                .add_enabled(
                                    *area > 0 && (!dirty || valid),
                                    ink.primary(tr("开播", "Go live"))
                                        .min_size(egui::vec2(ui.available_width(), 36.)),
                                )
                                .clicked()
                            {
                                action = Some(if dirty {
                                    ConsoleAction::SaveAndStart {
                                        title: title.clone(),
                                        area: *area,
                                    }
                                } else {
                                    ConsoleAction::Start(*area)
                                });
                            }
                        });
                    }
                    if let Some((_, address, key)) = &self.revealed {
                        ui.label(tr("推流地址", "Stream address"));
                        ui.label(address.as_str());
                        ui.label(tr("推流密钥", "Stream key"));
                        ui.label(key.as_str());
                        if ui
                            .button(tr("清理推流信息", "Clear stream details"))
                            .clicked()
                        {
                            self.revealed = None;
                            action = Some(ConsoleAction::Forget);
                        }
                    } else if view.has_key
                        && ui
                            .button(tr("临时显示推流信息", "Temporarily show stream details"))
                            .clicked()
                    {
                        action = Some(ConsoleAction::Reveal);
                    }
                    self.message.show(ui, english);
                })
            });
        (true, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "qa-fixtures"))]
    #[test]
    fn normal_lake_opens_console_and_reads_owner_without_writes() {
        use crate::bridge::{Bridge, Cleanup};
        use egui::{Event, Pos2};
        use serde_json::json;
        let platform = crate::test_platform::Platform::open(|path, _| match path {
            "/x/web-interface/nav" => json!({"code":-400}),
            "/x/emote/user/panel/web" => json!({"code":0,"data":{"packages":[]}}),
            "/room/v2/Room/room_id_by_uid" => json!({"code":0,"data":{"room_id":123}}),
            "/room/v1/Room/get_info" => {
                json!({"code":0,"data":{"uid":42,"room_id":123,"title":"Fixture title","parent_area_id":2,"area_id":86,"live_status":0}})
            }
            "/room/v1/Area/getList" => {
                json!({"code":0,"data":[{"id":"2","name":"Fixtures","list":[{"id":"86","name":"First","lock_status":"0"}]}]})
            }
            other => panic!("unexpected request {other}"),
        });
        let port = platform.port;
        let profile = tempfile::tempdir().unwrap();
        let path = profile.path().to_owned();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let cleanup = Cleanup::default();
        let mut app = crate::navigation_tests::scene_harness(false);
        app.bridge = Some(Bridge::open_worker(
            ctx.clone(),
            cleanup.clone(),
            false,
            danmakuvoice::preview_sounds::AuditionOutput::Memory(
                danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 32768),
            ),
            true,
            move || {
                let preview = danmakuvoice::OfflinePreview::open_account_profile(Some(&path))?;
                preview.seed_broadcast_fixture(port)?;
                preview.inject_chat_fixture(port)?;
                preview.inject_obs_process(|_| {
                    Err(danmakuvoice_engine::obs::ObsError::NotInstalled)
                })?;
                Ok(preview)
            },
        ));
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        egui::vec2(1040., 740.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest()),
            );
            output.textures_delta.clear();
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.pos + text.galley.size() * 0.5,
                    )),
                    _ => None,
                })
                .collect();
            (
                app.first_snapshot && !app.bridge.as_ref().unwrap().pending,
                app.drawer,
                labels,
            )
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let (ready, drawer, _) = frame(vec![]);
            assert!(!drawer);
            if ready {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let mut position = egui::pos2(881., 20.);
        for target in [
            "直播间",
            "开播台",
            "读取本人直播间",
            "本人直播间 123 · 未开播",
        ] {
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(position),
                    Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            loop {
                let (ready, _, labels) = frame(vec![]);
                if ready && let Some((_, pos)) = labels.iter().find(|(label, _)| label == target) {
                    position = *pos;
                    break;
                }
                assert!(Instant::now() < deadline, "missing {target}: {labels:?}");
            }
        }
        drop(app);
        cleanup.finish(Duration::from_secs(5)).unwrap();
        assert!(platform.finish().is_empty());
    }

    #[test]
    fn old_room_receipts_leave_the_current_rooms_draft_open() {
        let mut next = ConsoleView::default();
        next.scope.uid = Some(42);
        next.scope.selected = Some(234);
        next.scope.room = Some(234);
        let mut old = next.scope;
        old.selected = Some(123);
        old.room = Some(123);
        for receipt in [Ok(ConsoleOutcome::Forgotten), Err("late".into())] {
            let mut pane = ConsolePane {
                open: true,
                draft: Some((next.scope, "new draft".into(), 86)),
                ..Default::default()
            };
            pane.settle(old, &next, receipt);
            assert!(pane.is_open());
            assert_eq!(pane.draft.unwrap().1, "new draft");
        }
    }

    #[test]
    fn c19_console_pending_language_and_outcome_frames() {
        let ctx = egui::Context::default();
        let mut pane = ConsolePane {
            open: true,
            ..Default::default()
        };
        let mut view = ConsoleView::default();
        view.scope.uid = Some(7);
        view.scope.room = Some(3);
        let paint = |pane: &mut ConsolePane, view: &ConsoleView, english, enabled, expected| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert!(pane.show(ui, view, enabled, english).1.is_none());
            });
            output.textures_delta.clear();
            assert!(
                output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == expected)),
                "missing {expected}"
            );
        };
        for (outcome, zh, en) in [
            (
                "already_streaming",
                "已开播。OBS 正在推流，已保留原推流设置。",
                "Live. OBS was already streaming; existing stream settings were preserved.",
            ),
            (
                "started",
                "已开播，OBS 已开始推流。",
                "Live. OBS started streaming.",
            ),
            (
                "starting",
                "已开播，OBS 正在启动推流。",
                "Live. OBS is starting the stream.",
            ),
            (
                "stopped",
                "已下播，OBS 已停止推流。",
                "Broadcast ended. OBS stopped streaming.",
            ),
            (
                "stopping",
                "已下播，OBS 正在停止推流。",
                "Broadcast ended. OBS is stopping the stream.",
            ),
            (
                "not_streaming",
                "已下播，OBS 未在推流。",
                "Broadcast ended. OBS was not streaming.",
            ),
            ("unknown", "已更新开播台", "Broadcast console updated"),
        ] {
            paint(&mut pane, &view, false, false, "直播标题");
            paint(&mut pane, &view, true, false, "Broadcast title");
            pane.settle(
                view.scope,
                &view,
                Ok(ConsoleOutcome::Updated(
                    serde_json::json!({"obs":{"outcome":outcome}}),
                )),
            );
            paint(&mut pane, &view, true, true, en);
            paint(&mut pane, &view, false, true, zh);
        }
        pane.settle(
            view.scope,
            &view,
            Ok(ConsoleOutcome::Updated(
                serde_json::json!({"obs":{"error":"拒绝 #17"}}),
            )),
        );
        paint(
            &mut pane,
            &view,
            true,
            true,
            "Platform broadcast ended; OBS integration failed: 拒绝 #17",
        );
        paint(
            &mut pane,
            &view,
            false,
            true,
            "平台已下播，OBS 联动失败：拒绝 #17",
        );
        pane.settle(view.scope, &view, Err("请重新同步 #9".into()));
        paint(&mut pane, &view, true, true, "请重新同步 #9");
        pane.message = Status::default();
        pane.settle(view.scope, &view, Ok(ConsoleOutcome::Forgotten));
        paint(&mut pane, &view, true, true, "Cleared");
        paint(&mut pane, &view, false, true, "已清理");
        pane.expired = true;
        pane.settle(view.scope, &view, Ok(ConsoleOutcome::Checked(true)));
        paint(
            &mut pane,
            &view,
            true,
            false,
            "Verification timed out. Start the broadcast again.",
        );
        paint(
            &mut pane,
            &view,
            false,
            false,
            "验证等待已超时，请重新开播。",
        );
    }

    #[test]
    fn c19_console_translates_controls_without_translating_title_or_submitting_candidates() {
        let ctx = egui::Context::default();
        let mut pane = ConsolePane {
            open: true,
            ..Default::default()
        };
        let mut view = ConsoleView {
            title: "原题🙂".into(),
            area: 7,
            ..Default::default()
        };
        view.scope.uid = Some(1);
        view.scope.room = Some(2);
        let id = egui::Id::new(("broadcast-title", view.scope.uid, view.scope.room));
        let mut frame = |english, events| {
            let mut action = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let (open, next) = pane.show(ui, &view, true, english);
                    assert!(open);
                    if let Some(next) = next {
                        assert!(action.replace(next).is_none());
                    }
                },
            );
            output.textures_delta.clear();
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                })
                .collect();
            let (show, hide) = if english {
                ("Broadcast title", "直播标题")
            } else {
                ("直播标题", "Broadcast title")
            };
            if labels.contains(&"原题🙂") {
                assert!(labels.contains(&"3 / 40"));
            }
            if labels.contains(&"原题🙂星") {
                assert!(labels.contains(&"4 / 40"));
            }
            assert!(
                labels.contains(&show) && !labels.contains(&hide),
                "{labels:?}"
            );
            action
        };
        let enter = |pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(frame(false, vec![]).is_none());
        ctx.memory_mut(|memory| memory.request_focus(id));
        assert!(
            frame(
                false,
                vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: "xing".into(),
                    active_range_chars: None
                })]
            )
            .is_none()
        );
        assert!(
            frame(
                true,
                vec![
                    egui::Event::Ime(egui::ImeEvent::Commit("星".into())),
                    enter(true)
                ]
            )
            .is_none()
        );
        assert!(frame(true, vec![enter(false)]).is_none());
        assert!(
            matches!(frame(true, vec![enter(true)]), Some(ConsoleAction::Update {title, area:7}) if title == "原题🙂星")
        );
        assert!(frame(false, vec![enter(false)]).is_none());
        ctx.memory_mut(|memory| memory.request_focus(id));
        assert!(
            matches!(frame(false, vec![enter(true)]), Some(ConsoleAction::Update {title, area:7}) if title == "原题🙂星")
        );
        assert!(frame(false, vec![enter(false)]).is_none());
        ctx.memory_mut(|memory| memory.request_focus(id));
        assert!(frame(false, vec![egui::Event::Text("月".repeat(45))]).is_none());
        assert!(
            matches!(frame(false, vec![enter(true)]), Some(ConsoleAction::Update {title, ..}) if title.chars().count() == 40)
        );
    }
}
