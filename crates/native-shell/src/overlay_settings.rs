use crate::bridge::View;
use danmakuvoice::preview_obs::NativeOverlaySource;
#[cfg(any(test, windows))]
mod cadence;
mod details;
#[cfg(any(test, windows))]
mod dirty;
#[cfg(all(windows, not(test)))]
mod layered;
mod native_window;
pub(crate) use native_window::wake_output;
mod overview;
mod placement;
mod shade;
mod spine;
mod ticket;
use danmakuvoice::preview_obs::{OverlayAction, OverlayCorner, OverlayNames, OverlaySettings};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use serde_json::Value;

#[derive(Default, Clone, Debug)]
pub struct OverlayView {
    pub(crate) settings: OverlaySettings,
    pub(crate) running: bool,
    pub(crate) obs_connected: bool,
    needs_setup: bool,
    pub(crate) url: String,
    status: String,
    scene: Option<String>,
    bound: bool,
    has_sync_status: bool,
    english_status: Option<&'static str>,
    canvas: [f32; 2],
    feed: PreviewFeed,
}

#[derive(Default, Debug, Clone)]
struct PreviewFeed {
    rows: Vec<PreviewRow>,
    tickets: Vec<ticket::Ticket>,
    next_turn_ms: Option<u64>,
}

#[derive(Debug, Clone)]
struct PreviewRow {
    text: String,
    name: String,
    count: u64,
    reading: Option<f32>,
    special: bool,
    elapsed: u64,
    remaining: u64,
    demo: bool,
}

impl PreviewRow {
    fn visibility(&self, motion: bool) -> (f32, f32) {
        if !motion {
            return (1., 0.);
        }
        let start = (self.elapsed as f32 / spine::IN_MS as f32).min(1.);
        let end = (self.remaining as f32 / spine::OUT_MS as f32).min(1.);
        let shift = (1. - start).powi(3);
        ((1. - shift) * end * end * (3. - 2. * end), 12. * shift)
    }
}

impl PreviewFeed {
    fn schedule(&self, ctx: &egui::Context, motion: bool) {
        use std::time::Duration;
        match self.next_frame_ms(motion) {
            // egui subtracts one predicted frame and draws immediately.
            // A literal zero would also request a second, identical pass
            // after the last animated frame. The compositor still sets the pace.
            Some(0) => ctx.request_repaint_after(Duration::from_nanos(1)),
            Some(ms) if self.tickets.is_empty() => {
                crate::pacing::deadline(ctx, Duration::from_millis(ms));
            }
            // Live countdown tracks have their own sub-frame step.
            Some(ms) => ctx.request_repaint_after(Duration::from_millis(ms)),
            None => {}
        }
    }

    fn next_frame_ms(&self, motion: bool) -> Option<u64> {
        let mut deadline = self.next_turn_ms;
        if !self.tickets.is_empty() {
            let now = chrono::Utc::now().timestamp_millis();
            let mut full = true;
            for ticket in self.tickets.iter().rev() {
                if let Some(delay) = ticket.next_frame_ms(motion, full, now) {
                    deadline = Some(delay.min(deadline.unwrap_or(u64::MAX)));
                    full = false;
                }
            }
        }
        for row in &self.rows {
            if row.demo || motion && (row.elapsed < spine::IN_MS || row.remaining <= spine::OUT_MS)
            {
                return Some(0);
            }
            if row.remaining != u64::MAX {
                let wait = row
                    .remaining
                    .saturating_sub(if motion { spine::OUT_MS } else { 0 });
                deadline = Some(wait.min(deadline.unwrap_or(u64::MAX)));
            }
        }
        deadline
    }

    fn read(preview: &Value, settings: &OverlaySettings, english: bool) -> Self {
        Self::from_items(
            preview["items"].as_array().into_iter().flatten(),
            &preview["reading"],
            settings,
            english,
            settings.merge_duplicates,
        )
    }

    fn from_items<'a>(
        items: impl IntoIterator<Item = &'a Value>,
        reading: &Value,
        settings: &OverlaySettings,
        english: bool,
        merge_duplicates: bool,
    ) -> Self {
        let mut feed = Self::default();
        let mut previous: Option<&Value> = None;
        for item in items {
            let kind = item["kind"].as_str().unwrap_or("danmaku");
            let visible = match kind {
                "gift" => settings.show_gift,
                "guard" => settings.show_guard,
                "super_chat" => settings.show_super_chat,
                _ => settings.show_danmaku,
            };
            if !visible {
                continue;
            }
            let message = item["message"].as_str().unwrap_or_default();
            let name = if settings.names == OverlayNames::None
                || settings.names == OverlayNames::Special && kind == "danmaku"
            {
                ""
            } else {
                item["name"].as_str().unwrap_or_default()
            };
            let repeated = merge_duplicates
                && kind == "danmaku"
                && previous.is_some_and(|p| {
                    ["kind", "name", "message", "gift"]
                        .iter()
                        .all(|key| p[key] == item[key])
                });
            previous = Some(item);
            if kind == "super_chat" {
                if let Some(at) = item["at"].as_i64() {
                    let label = if name.is_empty() {
                        if english {
                            "Super Chat"
                        } else {
                            "醒目留言"
                        }
                    } else {
                        name
                    };
                    if feed.tickets.len() == ticket::LIMIT {
                        feed.tickets.remove(0);
                    }
                    feed.tickets
                        .push(ticket::Ticket::new(at, label, message, item));
                }
                continue;
            }
            let progress = reading["job_id"]
                .as_u64()
                .filter(|id| Some(*id) == item["job_id"].as_u64())
                .map(|_| {
                    (reading["played_ms"].as_f64().unwrap_or(0.)
                        / reading["queued_ms"].as_f64().unwrap_or(0.).max(500.))
                    .clamp(0., 1.) as f32
                });
            if repeated && let Some(row) = feed.rows.last_mut() {
                row.count = row.count.saturating_add(1);
                if item["job_id"].is_u64() {
                    row.reading = progress;
                }
                continue;
            }
            let text = match kind {
                "gift" => {
                    let gift =
                        item["gift"]
                            .as_str()
                            .unwrap_or(if english { "Gift" } else { "礼物" });
                    let sent = if english { "Sent" } else { "送出" };
                    let quantity = item["quantity"].as_u64().unwrap_or(1);
                    if quantity > 1 {
                        format!("{sent} {gift} × {quantity}")
                    } else {
                        format!("{sent} {gift}")
                    }
                }
                "guard" => format!(
                    "{}{}",
                    if english {
                        "Subscribed to "
                    } else {
                        "开通了"
                    },
                    item["guard"].as_str().unwrap_or(if english {
                        "Membership"
                    } else {
                        "大航海"
                    })
                ),
                _ => message.to_owned(),
            };
            if feed.rows.len() == 5 {
                feed.rows.remove(0);
            }
            feed.rows.push(PreviewRow {
                text,
                name: name.to_owned(),
                count: item["count"].as_u64().unwrap_or(1),
                reading: progress,
                special: kind != "danmaku",
                elapsed: u64::MAX,
                remaining: u64::MAX,
                demo: false,
            });
        }
        feed
    }
}

impl OverlayView {
    pub fn preview_on_entry(&self, obs_enabled: bool) -> bool {
        self.obs_connected || (!self.needs_setup && (obs_enabled || self.settings.enabled))
    }

    pub fn read(snapshot: &Value) -> Result<Self, String> {
        let overlay = &snapshot["overlay"];
        let obs = &snapshot["obs"]["status"];
        let sync = &obs["overlay_sync"];
        let (status, english_status) = match sync["state"].as_str() {
            Some("missing") => (
                "OBS 中没有网页来源，可在高级设置中添加",
                Some("No web source in OBS. Use Add web source in Advanced."),
            ),
            Some("ready" | "updated") => ("OBS 来源已同步", Some("OBS source synchronized")),
            Some("error" | "paused") => sync["message"]
                .as_str()
                .map_or(("请重新同步", Some("Please sync again")), |message| {
                    (message, None)
                }),
            Some("syncing") => ("正在同步到 OBS…", Some("Syncing to OBS…")),
            _ => (
                "叠加层还没放进场景",
                Some("Overlay has not been added to a scene yet."),
            ),
        };
        let settings =
            serde_json::from_value(overlay["settings"].clone()).map_err(|e| e.to_string())?;
        let feed = PreviewFeed::read(
            &overlay["preview"],
            &settings,
            snapshot["preferences"]["language"] == "en",
        );
        Ok(Self {
            settings,
            obs_connected: obs["state"] == "ok" || obs["connected"] == true,
            needs_setup: obs["state"] == "error"
                && obs["message"].as_str().is_some_and(|message| {
                    ["DV-OB02", "DV-OB03", "DV-OB04"]
                        .iter()
                        .any(|code| message.contains(code))
                }),
            running: overlay["running"].as_bool().unwrap_or(false),
            url: overlay["url"].as_str().unwrap_or_default().into(),
            has_sync_status: sync["state"].is_string() || overlay["error"].is_string(),
            bound: matches!(sync["state"].as_str(), Some("ready" | "updated"))
                && overlay["error"].as_str().is_none(),
            scene: sync["scene"]
                .as_str()
                .filter(|_| {
                    matches!(sync["state"].as_str(), Some("ready" | "updated"))
                        && overlay["error"].as_str().is_none()
                })
                .map(String::from),
            status: overlay["error"].as_str().unwrap_or(status).into(),
            english_status: english_status.filter(|_| overlay["error"].as_str().is_none()),
            canvas: [
                (obs, "canvas_width", "canvas_height"),
                (sync, "width", "height"),
                (&overlay["clients"][0], "width", "height"),
            ]
            .into_iter()
            .find_map(|(obj, w, h)| {
                let (w, h) = (obj[w].as_u64()?, obj[h].as_u64()?);
                (w > 0 && h > 0).then_some([w as f32, h as f32])
            })
            .unwrap_or([1920., 1080.]),
            feed,
        })
    }
}

#[derive(Default)]
pub struct OverlayPane {
    draft: Option<(u64, OverlaySettings)>,
    baseline: Option<OverlaySettings>,
    canvas_edit: CanvasEdit,
    advanced: bool,
    review: details::Review,
    placement: placement::Placement,
    pub launch_obs_settings: bool,
    last_save: Option<(OverlaySettings, OverlaySettings)>,
    pub error: Option<String>,
}

#[derive(Default)]
struct CanvasEdit {
    english: bool,
    landscape: Option<(f32, egui::TextureHandle)>,
    gesture: Option<Gesture>,
    text: Option<(bool, String)>,
    composing: bool,
    placement_due: Option<f64>,
    save_title: bool,
    save_subtitle: bool,
    save_appearance: bool,
}

struct Gesture {
    origin: egui::Pos2,
    last: egui::Pos2,
    block: egui::Rect,
    scale: f32,
    right: bool,
    resizing: bool,
    moved: bool,
}

impl OverlayPane {
    /// The drawer invokes the OBS and overlay panes separately. Hand the successful
    /// connection to the following frame without dispatching any overlay action.
    pub(super) fn open_after_connection(ctx: &egui::Context, revision: u64) {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("obs-connected-preview"), (frame, revision)));
        ctx.request_repaint();
    }

    pub(crate) fn window_receipt(&mut self, receipt: Result<String, String>) {
        self.placement.finish(receipt);
    }

    pub fn wide(&self) -> bool {
        self.is_open() && !self.advanced
    }

    pub fn open(&mut self, view: &View) {
        *self = Self {
            draft: Some((view.revision, view.overlay.settings.clone())),
            baseline: Some(view.overlay.settings.clone()),
            ..Default::default()
        };
    }

    pub(crate) fn has_draft(&self, view: &View) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|(_, draft)| *draft != view.overlay.settings)
    }
    pub(crate) fn review_leave(&mut self) {
        self.advanced = true;
        self.review.discard = true;
    }
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        enabled: bool,
        output: Option<&NativeOverlaySource>,
    ) -> (bool, Option<OverlayAction>) {
        let tr = |zh, en| if view.english { en } else { zh };
        let saved = &view.overlay;
        let web = output.is_none_or(NativeOverlaySource::web_controls_available);
        let Some((rev, draft)) = &mut self.draft else {
            let transition = ui
                .data_mut(|d| d.remove_temp::<(u64, u64)>(egui::Id::new("obs-connected-preview")));
            let connected = transition.is_some_and(|(frame, revision)| {
                revision == view.revision
                    && ui.ctx().cumulative_frame_nr().saturating_sub(frame) <= 1
            });
            if connected {
                self.open(view);
            } else {
                return self.overview(ui, view, enabled, output);
            }
            return (self.draft.is_some(), None);
        };
        let body_top = ui.next_widget_position().y;
        if *rev != view.revision {
            *rev = view.revision;
            if let Some(previous) = self.baseline.replace(saved.settings.clone()) {
                let base = self
                    .last_save
                    .as_ref()
                    .filter(|(_, submitted)| *submitted == saved.settings)
                    .map_or(&previous, |(_, submitted)| submitted);

                macro_rules! refresh {
                    ($($field:ident),+) => { $(if draft.$field == base.$field {
                        draft.$field = saved.settings.$field.clone();
                    })+ };
                }
                refresh!(
                    enabled,
                    title,
                    tagline,
                    corner,
                    offset_x,
                    offset_y,
                    scale,
                    vignette,
                    history_opacity,
                    show_danmaku,
                    show_gift,
                    show_super_chat,
                    show_guard,
                    merge_duplicates,
                    names,
                    style,
                    port,
                    token,
                    linger_seconds
                );
            }
        }
        if enabled && self.canvas_edit.settled() && crate::settings_ui::back_key(ui) {
            if self.review.discard {
                self.review.discard = false;
            } else if *draft != saved.settings {
                self.review_leave();
                return (true, None);
            } else {
                self.draft = None;
                return (true, None);
            }
        }
        let mut action = None;
        if self.advanced
            && self.review.header(
                ui,
                view.english,
                enabled && self.canvas_edit.settled(),
                (
                    *draft != saved.settings,
                    web && draft.enabled && !saved.running,
                ),
                &mut action,
                draft,
            )
        {
            self.draft = None;
            return (true, None);
        }
        let heading_space = if ui.ctx().content_rect().height() <= 600. {
            60.
        } else {
            68.
        };
        let binding_space = heading_space - (ui.next_widget_position().y - body_top);
        // A disabled egui slider loses keyboard focus. While a write of these
        // exact settings is in flight, keep tuning the local copy. The send
        // below is still gated by the worker receipt and coalesces edits.
        let tuning = enabled
            || self.last_save.as_ref().is_some_and(|(base, next)| {
                *base == saved.settings
                    && (base.vignette != next.vignette
                        || base.history_opacity != next.history_opacity)
            });
        let mut leave_preview = false;
        egui::ScrollArea::vertical()
            .id_salt(("overlay controls", self.advanced))
            .show(ui, |ui| {
                let binding_top = ui.next_widget_position().y;
                if !self.advanced {
                    let settled = enabled && self.canvas_edit.settled();
                    ui.add_space((heading_space - 56.).max(0.));
                    let receipt = self.placement.message(ui, view.english, output.is_some_and(NativeOverlaySource::is_open),saved.obs_connected);
                    match binding_row(ui, view, settled, *draft == saved.settings, output,receipt.as_ref()) {
                        Some(HeaderAction::Back) => leave_preview = true,
                        Some(HeaderAction::Settings) => {
                            self.launch_obs_settings = true;
                            leave_preview = true;
                        }
                        Some(HeaderAction::Add) => action = self.placement.begin(ui,output),
                        None => {}
                    }
                } else if !saved.obs_connected && !saved.has_sync_status {
                    ui.weak(tr(
                        "画面更改会同时用于透明窗和网页来源",
                        "Layout changes apply to both outputs",
                    ));
                } else if let Some(scene) = &saved.scene {
                    ui.label(if view.english {
                        format!("Added to scene “{scene}”")
                    } else {
                        format!("已放进场景「{scene}」")
                    });
                } else if !saved.status.is_empty() {
                    ui.label(tr(
                        saved.status.as_str(),
                        saved.english_status.unwrap_or(&saved.status),
                    ));
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    if let Some((original, attempt)) = &self.last_save
                        && *original == saved.settings
                        && *attempt != saved.settings
                        && ui
                            .add_enabled(enabled, egui::Button::new(tr("重试保存", "Retry save")))
                            .clicked()
                    {
                        action = Some(OverlayAction::Save(attempt.clone()));
                    }
                }
                // The binding row and its margins reserve 68 points above the canvas.
                ui.add_space((binding_top + binding_space - ui.next_widget_position().y).max(0.));
                self.canvas_edit.english = view.english;
                placement_editor(
                    ui,
                    draft,
                    saved.canvas,
                    &saved.feed,
                    &mut self.canvas_edit,
                    !self.advanced,
                );
                if !self.advanced {
                    self.advanced = preview_footer(ui, view, draft, &mut self.canvas_edit, tuning);
                    return;
                }
                use crate::settings_ui::{Ink, Readout, hint, percent};
                let ink = Ink::new(ui);
                ui.horizontal(|ui| {
                    hint(ui, &format!("{} × {}", saved.canvas[0], saved.canvas[1]));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(tr("大预览", "Larger preview"))
                                        .size(13.)
                                        .color(ink.accent),
                                )
                                .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            self.advanced = false;
                        }
                    });
                });
                hint(
                    ui,
                    tr(
                        "双击文字可编辑。画布、暗角和历史清晰度自动保存。",
                        "Double-click text to edit. Canvas edits, Vignette and Older lines autosave.",
                    ),
                );
                ui.add_enabled_ui(tuning, |ui| {
                    self.canvas_edit.save_appearance |= percent(
                        ui,
                        tr("暗角", "Vignette"),
                        &mut draft.vignette,
                        0.0..=1.,
                        Readout::Editable,
                    );
                    self.canvas_edit.save_appearance |= percent(
                        ui,
                        tr("历史清晰度", "Older lines"),
                        &mut draft.history_opacity,
                        0.3..=1.,
                        Readout::Editable,
                    );
                });
                ui.add_enabled_ui(enabled, |ui| {
                    details::Details {
                        english: view.english,
                        web,
                        output,
                        saved,
                        review: &mut self.review,
                    }
                    .show(ui, draft, &mut action);
                });
            });
        if leave_preview {
            if *draft != saved.settings {
                self.review_leave();
                return (true, None);
            }
            self.draft = None;
            return (true, None);
        }
        let edit = &mut self.canvas_edit;
        let placement = edit
            .placement_due
            .is_some_and(|due| ui.input(|i| i.time >= due));
        let appearance = edit.save_appearance && !ui.input(|i| i.pointer.primary_down());
        if enabled
            && action.is_none()
            && (placement || appearance || edit.save_title || edit.save_subtitle)
        {
            let mut next = saved.settings.clone();
            if placement {
                edit.placement_due = None;
                next.corner = draft.corner;
                next.offset_x = draft.offset_x;
                next.offset_y = draft.offset_y;
                next.scale = draft.scale;
            }
            if appearance {
                edit.save_appearance = false;
                next.vignette = draft.vignette;
                next.history_opacity = draft.history_opacity;
            }
            if std::mem::take(&mut edit.save_title) {
                next.title.clone_from(&draft.title);
            }
            if std::mem::take(&mut edit.save_subtitle) {
                next.tagline.clone_from(&draft.tagline);
            }
            if next != saved.settings {
                action = Some(OverlayAction::Save(next));
            }
        }
        if let Some(OverlayAction::Save(next)) = &action {
            self.last_save = Some((saved.settings.clone(), next.clone()));
        } else if action.is_some() {
            self.last_save = None;
        }
        (true, action)
    }
}

impl CanvasEdit {
    fn settled(&self) -> bool {
        self.text.is_none()
            && self.placement_due.is_none()
            && !self.save_title
            && !self.save_subtitle
            && !self.save_appearance
    }
}

enum HeaderAction {
    Back,
    Add,
    Settings,
}

fn binding_row(
    ui: &mut egui::Ui,
    view: &View,
    settled: bool,
    saved_draft: bool,
    output: Option<&NativeOverlaySource>,
    receipt: Option<&placement::Note>,
) -> Option<HeaderAction> {
    let saved = &view.overlay;
    let tr = |zh, en| if view.english { en } else { zh };
    let palette = Palette::new(ui);
    let mut action = None;
    let narrow = ui.available_width() < 540.;
    ui.horizontal(|ui| {
        ui.set_min_height(36.);
        let back_label = tr("返回设置", "Back to settings");
        let back = ui
            .add_enabled_ui(settled, |ui| {
                crate::settings_ui::back_response(ui, back_label)
            })
            .inner;
        if back.clicked() {
            action = Some(HeaderAction::Back);
        }
        if !narrow {
            let (link, _) = ui.allocate_exact_size(vec2(30., 12.), Sense::hover());
            let pos = |x| link.left_center() + vec2(x, 0.);
            let color = if saved.obs_connected {
                palette.lilac
            } else {
                palette.dim
            };
            let stroke = Stroke::new(1., color);
            ui.painter().circle_filled(pos(3.), 3., color);
            if saved.obs_connected {
                ui.painter().line_segment([pos(8.), pos(22.)], stroke);
                ui.painter().circle_filled(pos(27.), 3., color);
            } else {
                ui.painter().line_segment([pos(8.), pos(12.)], stroke);
                ui.painter().line_segment([pos(18.), pos(22.)], stroke);
                ui.painter().circle_stroke(pos(27.), 2.5, stroke);
            }
        }
        let bound = saved.obs_connected && saved.bound;
        let status = if bound {
            if let Some(scene) = &saved.scene {
                if view.english {
                    format!("Added to scene “{scene}”")
                } else {
                    format!("已放进场景「{scene}」")
                }
            } else {
                tr("叠加层已放进场景", "Overlay added to the scene").into()
            }
        } else if saved.obs_connected {
            tr("已连接 OBS", "Connected to OBS").into()
        } else {
            tr("未连接 OBS", "OBS not connected").into()
        };
        let status = receipt.map_or(status, |note| note.brief.clone());
        let action_width = if bound {
            0.
        } else if narrow {
            104.
        } else {
            127.
        };
        let reserve = if narrow { 12. } else { 160. };
        let budget = (ui.available_width() - action_width - reserve).clamp(40., 230.);
        ui.scope(|ui| {
            ui.set_max_width(budget);
            ui.add(
                egui::Label::new(egui::RichText::new(&status).size(13.).color(
                    if receipt.is_some_and(|note| note.error.is_some()) {
                        ui.visuals().error_fg_color
                    } else {
                        palette.ink
                    },
                ))
                .truncate(),
            )
            .on_hover_text(
                receipt
                    .and_then(|note| note.error.as_ref())
                    .unwrap_or(&status),
            );
        });
        let detail = if bound {
            tr(
                "之后的改动会自动同步到 OBS",
                "Changes sync to OBS automatically",
            )
        } else if output.is_some_and(NativeOverlaySource::is_open) {
            native_window::TITLE
        } else if saved.obs_connected {
            tr(
                saved.status.as_str(),
                saved.english_status.unwrap_or(&saved.status),
            )
        } else {
            tr(
                "可直接采集透明窗，或设置 OBS 联动",
                "Capture the window directly or link OBS",
            )
        };
        if !narrow {
            native_window::toggle(ui, output, view.english);
        }
        let width = (ui.available_width() - action_width - 10.).max(1.);
        if !narrow && width >= 100. {
            ui.allocate_ui_with_layout(
                vec2(width, 36.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(width);
                    ui.add(
                        egui::Label::new(egui::RichText::new(detail).size(12.5).color(palette.dim))
                            .truncate(),
                    )
                    .on_hover_text(detail);
                },
            );
        }
        if !bound {
            let label = if saved.obs_connected {
                tr("＋  添加到 OBS", "＋  Add to OBS")
            } else {
                tr("OBS 设置", "OBS settings")
            };
            let button =
                egui::Button::new(egui::RichText::new(label).size(13.).color(palette.lilac))
                    .stroke(Stroke::new(1., palette.line))
                    .corner_radius(20.)
                    .min_size(vec2(action_width, 34.));
            let can_place = output.is_some_and(NativeOverlaySource::web_controls_available)
                && !ui.ctx().embed_viewports();
            let button = ui.add_enabled(
                settled && saved_draft && (!saved.obs_connected || can_place),
                button,
            );
            let button = if saved.obs_connected {
                button.on_hover_text(tr(
                    "打开透明窗，用窗口采集加入 OBS 当前场景",
                    "Open the overlay and add Window Capture to the current scene",
                ))
            } else {
                button
            };
            if button.clicked() {
                action = Some(if saved.obs_connected {
                    HeaderAction::Add
                } else {
                    HeaderAction::Settings
                });
            }
        }
    });
    if narrow {
        native_window::toggle(ui, output, view.english);
    }
    action
}

struct Palette {
    ink: Color32,
    muted: Color32,
    dim: Color32,
    line: Color32,
    lilac: Color32,
}

impl Palette {
    fn new(ui: &egui::Ui) -> Self {
        let dark = ui.visuals().dark_mode;
        let ink = if dark {
            Color32::from_rgb(245, 242, 248)
        } else {
            Color32::from_rgb(42, 35, 64)
        };
        Self {
            ink,
            muted: ink.gamma_multiply(if dark { 0.66 } else { 0.72 }),
            dim: ink.gamma_multiply(if dark { 0.42 } else { 0.52 }),
            line: if dark {
                Color32::from_white_alpha(41)
            } else {
                ink.gamma_multiply(0.2)
            },
            lilac: if dark {
                Color32::from_rgb(200, 182, 240)
            } else {
                Color32::from_rgb(106, 88, 176)
            },
        }
    }
}

fn face(size: f32, role: &'static str) -> FontId {
    FontId::new(size, egui::FontFamily::Name(role.into()))
}

fn preview_footer(
    ui: &mut egui::Ui,
    view: &View,
    draft: &mut OverlaySettings,
    edit: &mut CanvasEdit,
    enabled: bool,
) -> bool {
    let tr = |zh, en| if view.english { en } else { zh };
    let palette = Palette::new(ui);
    let compact = ui.ctx().content_rect().width() <= 800.;
    ui.add_space(14. - ui.spacing().item_spacing.y);
    let (footer, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 56. } else { 32. }),
        Sense::hover(),
    );
    let mid_y = footer.bottom() - 16.;
    ui.painter().text(
        pos2(
            footer.left(),
            if compact { footer.top() + 8. } else { mid_y },
        ),
        Align2::LEFT_CENTER,
        tr(
            "拖动摆放，拖右下角缩放，靠近四角会自动贴合",
            "Drag to move or snap. Resize from the lower right.",
        ),
        FontId::proportional(12.),
        palette.dim,
    );
    let dimensions = format!("{} × {}", view.overlay.canvas[0], view.overlay.canvas[1]);
    let canvas_label = ui.painter().layout_no_wrap(
        tr("OBS 画布", "OBS canvas").into(),
        FontId::proportional(12.),
        palette.dim,
    );
    let size =
        ui.painter()
            .layout_no_wrap(dimensions, face(15., crate::fonts::ITALIC), palette.muted);
    let advanced = tr("高级", "Advanced");
    let action_width = if view.english { 78. } else { 48. };
    let left = if compact {
        footer.left()
    } else {
        footer.right() - action_width - 27. - size.size().x - canvas_label.size().x
    };
    let label_width = canvas_label.size().x;
    let size_width = size.size().x;
    for (x, galley) in [(left, canvas_label), (left + label_width + 3., size)] {
        ui.painter().galley(
            pos2(x, mid_y - galley.size().y * 0.5),
            galley,
            palette.muted,
        );
    }
    let divider = left + label_width + size_width + 15.;
    ui.painter().vline(
        divider,
        mid_y - 6. ..=mid_y + 6.,
        Stroke::new(1., palette.line),
    );
    let button = Rect::from_min_size(pos2(divider + 8., mid_y - 16.), vec2(action_width, 32.));
    let clicked = ui
        .put(
            button,
            egui::Button::new(egui::RichText::new(advanced).size(12.).color(palette.muted))
                .frame(false),
        )
        .clicked();
    ui.painter().text(
        button.right_center(),
        Align2::RIGHT_CENTER,
        "›",
        FontId::proportional(14.),
        palette.muted,
    );
    ui.add_space(4. - ui.spacing().item_spacing.y);
    for (label, value, min) in [
        (tr("暗角深浅", "Shadow depth"), &mut draft.vignette, 0.),
        (
            tr("历史弹幕清晰度", "Older lines"),
            &mut draft.history_opacity,
            0.3,
        ),
    ] {
        ui.add_enabled_ui(enabled, |ui| {
            edit.save_appearance |= crate::settings_ui::percent(
                ui,
                label,
                value,
                min..=1.,
                crate::settings_ui::Readout::Caption,
            );
        });
    }
    clicked
}

fn gradient(p: &egui::Painter, rect: Rect, from: Color32, to: Color32, vertical: bool) {
    let mut mesh = egui::Mesh::default();
    for (i, point) in [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
    .into_iter()
    .enumerate()
    {
        mesh.colored_vertex(
            point,
            if i == 0 || (vertical && i == 1) || (!vertical && i == 3) {
                from
            } else {
                to
            },
        );
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

// The website stretches these two SVG paths independently along each axis.
fn ridge(start: f32, curves: &[[f32; 6]]) -> Vec<f32> {
    let mut heights = vec![start; 640];
    let mut previous = vec2(0., start);
    for &[x1, y1, x2, y2, x3, y3] in curves {
        let mut last = previous;
        for step in 1..=64 {
            let t = step as f32 / 64.;
            let u = 1. - t;
            let next = previous * u.powi(3)
                + vec2(x1, y1) * (3. * u * u * t)
                + vec2(x2, y2) * (3. * u * t * t)
                + vec2(x3, y3) * t.powi(3);
            let start = (last.x - 0.5).ceil().max(0.) as usize;
            let end = (next.x - 0.5).ceil() as usize;
            for (x, height) in heights.iter_mut().enumerate().take(end).skip(start) {
                *height = egui::lerp(
                    last.y..=next.y,
                    (x as f32 + 0.5 - last.x) / (next.x - last.x),
                );
            }
            last = next;
        }
        previous = vec2(x3, y3);
    }
    heights
}

fn landscape(aspect: f32) -> egui::ColorImage {
    let far = ridge(
        250.,
        &[
            [60., 236., 110., 214., 170., 222.],
            [230., 230., 260., 200., 320., 196.],
            [380., 192., 420., 222., 480., 226.],
            [540., 230., 590., 208., 640., 214.],
        ],
    );
    let near = ridge(
        292.,
        &[
            [80., 280., 150., 300., 230., 290.],
            [320., 278., 380., 262., 460., 272.],
            [540., 282., 600., 290., 640., 284.],
        ],
    );
    let angle = 15_f32.to_radians();
    let horizontal = angle.sin() * aspect;
    let vertical = angle.cos();
    let mut pixels = Vec::with_capacity(640 * 360);
    for y in 0..360 {
        let v = (y as f32 + 0.5) / 360.;
        for x in 0..640 {
            let u = (x as f32 + 0.5) / 640.;
            let t = (horizontal * u + vertical * v) / (horizontal + vertical);
            let rgb = if t < 0.55 {
                vec3_mix([28., 43., 61.], [37., 31., 61.], t / 0.55)
            } else {
                vec3_mix([37., 31., 61.], [16., 14., 26.], (t - 0.55) / 0.45)
            };
            let glow =
                |cx, cy, rx, ry| (1.0_f32 - vec2((u - cx) / rx, (v - cy) / ry).length()).max(0.);
            let rgb = vec3_mix(rgb, [90., 140., 210.], 0.22 * glow(0.18, 0.92, 0.60, 0.50));
            let rgb = vec3_mix(rgb, [255., 168., 120.], 0.3 * glow(0.72, 0.56, 0.42, 0.52));
            let rgb = vec3_mix(rgb, [21., 19., 38.], (y as f32 + 1. - far[x]).clamp(0., 1.));
            let rgb = vec3_mix(
                rgb,
                [12., 11., 21.],
                (y as f32 + 1. - near[x]).clamp(0., 1.),
            );
            let [r, g, b] = rgb.map(|v| v.round() as u8);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    egui::ColorImage::new([640, 360], pixels)
}

fn vec3_mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| egui::lerp(a[i]..=b[i], t))
}

fn paint_landscape(
    ui: &egui::Ui,
    stage: Rect,
    aspect: f32,
    cache: &mut Option<(f32, egui::TextureHandle)>,
) {
    if cache
        .as_ref()
        .is_none_or(|(old, _)| (old - aspect).abs() > 0.001)
    {
        *cache = Some((
            aspect,
            ui.ctx().load_texture(
                "OBS preview landscape",
                landscape(aspect),
                egui::TextureOptions::LINEAR,
            ),
        ));
    }
    let texture = &cache.as_ref().unwrap().1;
    egui::Image::new(texture)
        .corner_radius(12.)
        .paint_at(ui, stage);
    ui.painter().rect_stroke(
        stage,
        12.,
        Stroke::new(1., Palette::new(ui).line),
        egui::StrokeKind::Outside,
    );
}

/// Drag in source coordinates. The browser artwork uses 72/48 design-pixel margins.
fn placement_editor(
    ui: &mut egui::Ui,
    draft: &mut OverlaySettings,
    canvas: [f32; 2],
    feed: &PreviewFeed,
    edit: &mut CanvasEdit,
    wide: bool,
) {
    let canvas = egui::vec2(canvas[0].max(1.), canvas[1].max(1.));
    let window = ui.ctx().content_rect();
    // Sheet insets, heading, binding row, footer and readability controls.
    // The compact heading saves 8 points and the wrapped footer takes 24 more.
    let reserved = 362. - if window.height() <= 600. { 8. } else { 0. }
        + if window.width() <= 800. { 24. } else { 0. };
    let frame_height = (window.height() - reserved).max(1.);
    let ratio = (ui.available_width() / canvas.x).min(frame_height / canvas.y);
    if ratio <= 0. {
        return;
    }
    let size = canvas * ratio;
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            if wide { frame_height } else { size.y },
        ),
        egui::Sense::hover(),
    );
    let stage = egui::Rect::from_center_size(row.center(), size);
    paint_landscape(ui, stage, canvas.x / canvas.y, &mut edit.landscape);
    paint_artwork(ui, draft, feed, stage, ratio, Some(edit));
}

// egui opens a new batch on every scissor change. Most short lines
// already fit their block. Allow them to share the avatar/spine pass,
// but retain the original scissor for descenders, slide-in, long names,
// or a partially visible stage. Bounds include glyph overhang and a
// conservative margin for device-pixel rounding.
fn text_pass<'a>(
    stage: &'a egui::Painter,
    clipped: &'a egui::Painter,
    origin: egui::Pos2,
    text: &egui::Galley,
) -> &'a egui::Painter {
    let bounds = text
        .mesh_bounds
        .translate(origin.to_vec2())
        .expand(2. / stage.pixels_per_point());
    if bounds.is_positive() && clipped.clip_rect().contains_rect(bounds) {
        stage
    } else {
        clipped
    }
}

/// Illuminate wrapped lines in reading order. A single horizontal clip would
/// reveal the first half of *every* line at the same time.
fn light_words(
    p: &egui::Painter,
    origin: egui::Pos2,
    line: std::sync::Arc<egui::Galley>,
    color: Color32,
    progress: f32,
) {
    let mut width = progress.clamp(0., 1.) * line.rows.iter().map(|r| r.size.x).sum::<f32>();
    let mut complete = Rect::NOTHING;
    for row in &line.rows {
        if width <= 0. {
            break;
        }
        let bounds = row.rect().translate(origin.to_vec2());
        if width >= bounds.width() {
            complete = complete.union(bounds);
            width -= bounds.width();
        } else {
            let lit = Rect::from_min_size(bounds.min, vec2(width, bounds.height()));
            p.with_clip_rect(lit.intersect(p.clip_rect()))
                .galley_with_override_text_color(origin, line.clone(), color);
            break;
        }
    }
    if complete.is_positive() {
        p.with_clip_rect(complete.intersect(p.clip_rect()))
            .galley_with_override_text_color(origin, line, color);
    }
}

fn scale_grip(stage: Rect, block: Rect) -> Rect {
    // The handle belongs to the editor, so its hit area must stay inside
    // the canvas even when the source is snapped to the lower right.
    let side = stage.width().min(stage.height()).min(24.);
    let inset = stage.shrink(side * 0.5);
    Rect::from_center_size(inset.clamp(block.max + vec2(8., 8.)), vec2(side, side))
}

/// Use exactly the same layout for the editor and the native capture surface.
/// Only an editor owns hit regions, selection handles and a mutable draft.
fn paint_artwork(
    ui: &mut egui::Ui,
    draft: &mut OverlaySettings,
    feed: &PreviewFeed,
    stage: Rect,
    ratio: f32,
    mut edit: Option<&mut CanvasEdit>,
) {
    if !stage.is_positive() || !ratio.is_finite() || ratio <= 0. {
        return;
    }
    let painter = ui.painter().with_clip_rect(stage.intersect(ui.clip_rect()));
    let design = (stage.width() / 1920.).min(stage.height() / 1080.);
    let unit = design * draft.scale;
    let lines: Vec<_> = feed
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let spotlight = row.reading.is_some() || index + 1 == feed.rows.len();
            let em = if spotlight {
                28.
            } else if index + 2 == feed.rows.len() {
                20.
            } else {
                18.
            } * unit;
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = 588. * unit;
            job.append(
                &row.text,
                0.,
                egui::TextFormat {
                    font_id: face(em, crate::fonts::DISPLAY),
                    color: Color32::WHITE,
                    line_height: Some(1.55 * em),
                    extra_letter_spacing: 0.03 * em,
                    ..Default::default()
                },
            );
            let line = painter.layout_job(job.clone());
            // Balance a wrapped spotlight like the desktop stylesheet. Keep the
            // original break if a narrower measure would introduce another line.
            if spotlight && (2..=6).contains(&line.rows.len()) {
                let total: f32 = line.rows.iter().map(|r| r.size.x).sum();
                job.wrap.max_width = (total / line.rows.len() as f32 + em).min(job.wrap.max_width);
                let balanced = painter.layout_job(job);
                if balanced.rows.len() == line.rows.len() {
                    return balanced;
                }
            }
            line
        })
        .collect();
    // The mast and the two list margins precede the first message. CSS
    // applies the list gap between rows only. The empty state has its own padding.
    let list_top = 155.;
    let block_height = if lines.is_empty() {
        208.
    } else {
        list_top
            + lines
                .iter()
                .zip(&feed.rows)
                .map(|(line, row)| {
                    line.size().y / unit + if row.name.is_empty() { 0. } else { 19. }
                })
                .sum::<f32>()
            + 16. * (lines.len() - 1) as f32
    };
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(640., block_height) * design * draft.scale;
    let left = stage.left_top() + margin;
    let right = stage.right_bottom() - size - margin;
    let mut at_right = matches!(
        draft.corner,
        OverlayCorner::TopRight | OverlayCorner::BottomRight
    );
    let mut at_bottom = matches!(
        draft.corner,
        OverlayCorner::BottomLeft | OverlayCorner::BottomRight
    );
    let origin = egui::pos2(
        if at_right { right.x } else { left.x },
        if at_bottom { right.y } else { left.y },
    );
    let block = egui::Rect::from_min_size(
        origin + egui::vec2(draft.offset_x as f32, draft.offset_y as f32) * ratio,
        size,
    );
    if let Some(edit) = edit.as_deref_mut()
        && !stage.intersects(block)
        && edit.gesture.is_none()
    {
        let label = if edit.english {
            "Bring overlay back into view"
        } else {
            "让叠加层回到画面"
        };
        let space = Rect::from_center_size(stage.center(), vec2(stage.width().min(224.), 36.));
        if ui
            .put(space, egui::Button::new(label).corner_radius(18.))
            .clicked()
        {
            draft.offset_x = 0;
            draft.offset_y = 0;
            edit.placement_due = Some(0.);
        }
        return;
    }
    let controls = edit.map(|edit| {
        if edit
            .gesture
            .as_ref()
            .is_some_and(|g| g.moved && !g.resizing)
            && ui.input(|i| i.pointer.primary_down())
        {
            let guide = Stroke::new(1., Color32::from_rgba_unmultiplied(242, 167, 195, 153));
            if draft.offset_x == 0 {
                let x = if at_right {
                    block.right()
                } else {
                    block.left()
                };
                painter.extend(egui::Shape::dashed_line(
                    &[pos2(x, stage.top()), pos2(x, stage.bottom())],
                    guide,
                    3.,
                    3.,
                ));
            }
            if draft.offset_y == 0 {
                let y = if at_bottom {
                    block.bottom()
                } else {
                    block.top()
                };
                painter.extend(egui::Shape::dashed_line(
                    &[pos2(stage.left(), y), pos2(stage.right(), y)],
                    guide,
                    3.,
                    3.,
                ));
            }
        }
        let response = ui.interact(
            stage.intersect(block.expand(8.)),
            ui.id().with("overlay-block"),
            egui::Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                if edit.english {
                    "Move overlay"
                } else {
                    "移动叠加层"
                },
            )
        });
        let handle = scale_grip(stage, block);
        let resize = ui
            .interact(
                handle,
                ui.id().with("overlay-scale"),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        let label = if edit.english {
            "Overlay scale"
        } else {
            "叠加层缩放"
        };
        let percent = (draft.scale * 100.).round();
        resize.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), percent.into(), label));
        resize.ctx.accesskit_node_builder(resize.id, |n| {
            n.set_min_numeric_value(50.);
            n.set_max_numeric_value(200.);
            n.set_numeric_value_step(5.);
            n.set_description(if edit.english {
                "Drag or use arrow keys"
            } else {
                "拖动或按方向键调整"
            });
        });
        // A click can arrive entirely between two animation deadlines.
        // Then egui reports the click, but neither control is still held.
        // Keep press-time focus for a drag and release-time focus for a tap.
        let press = ui.input(|i| i.pointer.primary_pressed());
        if resize.clicked_by(egui::PointerButton::Primary)
            || (press && resize.is_pointer_button_down_on())
        {
            resize.request_focus();
        } else if response.clicked_by(egui::PointerButton::Primary)
            || (press && response.is_pointer_button_down_on())
        {
            response.request_focus();
        }
        let outline = if response.has_focus() || resize.has_focus() {
            egui::Color32::from_rgb(200, 182, 240)
        } else {
            egui::Color32::from_white_alpha(115)
        };
        painter.rect_stroke(
            block.expand(8.),
            10.,
            egui::Stroke::new(1., outline),
            egui::StrokeKind::Inside,
        );

        (edit, response, resize, handle)
    });
    let shade = Rect::from_min_max(
        block.min + vec2(if at_right { 60. } else { -240. }, -180.) * unit,
        block.max + vec2(if at_right { 240. } else { -60. }, 180.) * unit,
    );
    painter.add(shade::mesh(shade, draft.vignette));
    let align = if at_right {
        egui::Align2::RIGHT_TOP
    } else {
        egui::Align2::LEFT_TOP
    };
    let x = if at_right {
        block.right() - 32. * unit
    } else {
        block.left() + 32. * unit
    };
    let at = |y: f32| egui::pos2(x, block.top() + y * unit);
    let ink = egui::Color32::WHITE;
    let clipped = painter.with_clip_rect(block.intersect(painter.clip_rect()));
    let dir = if at_right { -1. } else { 1. };
    let spine = x - dir * 31.25 * unit;
    let pink = Color32::from_rgb(242, 167, 195);
    let lavender = Color32::from_rgb(207, 201, 220);
    gradient(
        &painter,
        Rect::from_min_max(
            pos2(spine, at(10.).y),
            pos2(spine + (1.5 * unit).max(1.), block.bottom()),
        ),
        pink,
        Color32::TRANSPARENT,
        true,
    );
    painter.circle_filled(pos2(spine, at(10.).y), 3.5 * unit, pink);
    let clock = chrono::Local::now();
    let time = painter.layout_no_wrap(
        format!(
            "L I V E   ·   {}   {}",
            clock.format("%a").to_string().to_uppercase(),
            clock.format("%H:%M")
        ),
        face(15. * unit, crate::fonts::NUMERAL),
        lavender,
    );
    let point = align.anchor_size(at(0.), time.size()).min;
    text_pass(&painter, &clipped, point, &time).galley(point, time, lavender);
    crate::pacing::deadline(
        ui.ctx(),
        std::time::Duration::from_millis(
            (60000 - clock.timestamp_millis().rem_euclid(60000)) as u64,
        ),
    );
    let rule = Rect::from_two_pos(
        pos2(x - dir * 18. * unit, at(112.).y),
        pos2(x + dir * 110. * unit, at(112.).y + 1.),
    );
    let (start, end) = if at_right {
        (Color32::TRANSPARENT, pink)
    } else {
        (pink, Color32::TRANSPARENT)
    };
    gradient(&painter, rule, start, end, false);
    if feed.rows.is_empty() {
        clipped.text(
            at(168.),
            align,
            "waiting for the first word…",
            face(23. * unit, crate::fonts::ITALIC),
            lavender.gamma_multiply(0.7),
        );
    }
    let motion = ui.style().animation_time > 0.;
    // The output surface has its own nonblocking display clock. The
    // thumbnail and full editor keep following the main window.
    if ui.ctx().viewport_id() != native_window::output_id() {
        feed.schedule(ui.ctx(), motion);
    }
    let mut row_y = at(list_top).y;
    for (i, (row, line)) in feed.rows.iter().zip(lines).enumerate() {
        let age = feed.rows.len() - 1 - i;
        let (fade, slide) = row.visibility(motion);
        let opacity = fade
            * if row.reading.is_some() || age == 0 {
                1.
            } else if age == 1 {
                1. - (1. - draft.history_opacity) * 3. / 7.
            } else {
                draft.history_opacity
            };
        let color = if row.special {
            egui::Color32::from_rgb(235, 203, 147)
        } else {
            ink
        };
        let radius = if age == 0 || row.reading.is_some() {
            18.
        } else if age == 1 {
            12.
        } else {
            10.
        } * unit;
        let mut top = row_y + slide * unit;
        let avatar = pos2(spine, top + radius);
        painter.circle_filled(avatar, radius, pink.gamma_multiply(opacity));
        for sign in [-1., 1.] {
            painter.circle_filled(
                avatar + vec2(sign * 0.28, -0.08) * radius,
                0.12 * radius,
                Color32::from_rgb(58, 42, 63).gamma_multiply(opacity),
            );
        }
        let text_x = x + dir * 20. * unit;
        if !row.name.is_empty() {
            let tint = lavender.gamma_multiply(opacity);
            let name = painter.layout_no_wrap(
                row.name.clone(),
                face(12. * unit, crate::fonts::NUMERAL),
                tint,
            );
            let point = align.anchor_size(pos2(text_x, top), name.size()).min;
            text_pass(&painter, &clipped, point, &name).galley(point, name, tint);
            row_y += 19. * unit;
            top += 19. * unit;
        }
        let bounds = align.anchor_size(egui::pos2(text_x, top), line.size());
        if row.count > 1 {
            let repeat_x = if at_right {
                bounds.left() - 5. * unit
            } else {
                bounds.right() + 5. * unit
            };
            let tint = pink.gamma_multiply(opacity);
            let count = painter.layout_no_wrap(
                format!("×{}", row.count),
                face(20. * unit, crate::fonts::ITALIC),
                tint,
            );
            let point = align
                .anchor_size(pos2(repeat_x, bounds.top()), count.size())
                .min;
            text_pass(&painter, &clipped, point, &count).galley(point, count, tint);
        }
        row_y += line.size().y + 16. * unit;
        text_pass(&painter, &clipped, bounds.min, &line).galley_with_override_text_color(
            bounds.min,
            line.clone(),
            color.gamma_multiply(if row.reading.is_some() {
                0.4 * opacity
            } else {
                opacity
            }),
        );
        if let Some(progress) = row.reading {
            light_words(
                &clipped,
                bounds.min,
                line,
                color.gamma_multiply(opacity),
                progress,
            );
        }
    }
    ticket::paint(&painter, &feed.tickets, stage, block, design, motion);
    let tagline = if draft.tagline.is_empty() {
        "say a word — it'll be read aloud."
    } else {
        &draft.tagline
    };
    let mut begin = None;
    for (title, at, text) in [
        (true, at(32.), draft.title.as_str()),
        (false, at(102.) + vec2(dir * 124. * unit, 0.), tagline),
    ] {
        if controls
            .as_ref()
            .and_then(|(edit, ..)| edit.text.as_ref())
            .is_some_and(|(active, _)| *active == title)
        {
            continue;
        }
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.,
            egui::TextFormat {
                font_id: if title {
                    face(50. * unit, crate::fonts::BLACK)
                } else {
                    face(19. * unit, crate::fonts::ITALIC)
                },
                extra_letter_spacing: if title { 4. * unit } else { 0. },
                color: if title {
                    Color32::from_rgb(244, 241, 250)
                } else {
                    lavender
                },
                ..Default::default()
            },
        );
        let galley = clipped.layout_job(job);
        let text_rect = align.anchor_size(at, galley.size());
        text_pass(&painter, &clipped, text_rect.min, &galley).galley(text_rect.min, galley, ink);
        let Some((_, response, _, _)) = &controls else {
            continue;
        };
        let target = ui.interact(
            text_rect.intersect(stage),
            response.id.with(title),
            egui::Sense::focusable_noninteractive(),
        );
        let double_click = response.double_clicked()
            && response
                .interact_pointer_pos()
                .is_some_and(|pos| text_rect.intersect(block).contains(pos));
        if double_click
            || target.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
        {
            begin = Some(title);
        }
    }
    let Some((edit, response, resize, handle)) = controls else {
        return;
    };
    let center = handle.center();
    let hot = resize.dragged() || resize.hovered() || resize.has_focus();
    let accent = if hot { pink } else { Color32::WHITE };
    painter.circle_filled(
        center,
        10.,
        accent.gamma_multiply(if hot { 0.30 } else { 0.16 }),
    );
    painter.circle_filled(center, 7., accent);
    let grip_ink = Color32::from_rgb(54, 42, 72);
    for (a, b) in [((-3., 1.), (1., -3.)), ((-1., 3.), (3., -1.))] {
        painter.line_segment(
            [center + vec2(a.0, a.1), center + vec2(b.0, b.1)],
            Stroke::new(1.2, grip_ink),
        );
    }
    if hot && stage.width() >= 48. && stage.height() >= 24. {
        let value = format!("{:.0}%", draft.scale * 100.);
        let badge = Rect::from_center_size(
            stage
                .shrink2(vec2(24., 12.))
                .clamp(center + vec2(-2., -26.)),
            vec2(46., 22.),
        );
        painter.rect_filled(badge, 11., grip_ink);
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            value,
            FontId::proportional(12.),
            Color32::WHITE,
        );
    }
    if let Some(title) = begin {
        edit.text = Some((
            title,
            if title {
                draft.title.clone()
            } else {
                draft.tagline.clone()
            },
        ));
        edit.composing = false;
    }
    if let Some((title, value)) = &mut edit.text {
        let ime = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        ui.input(|input| {
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        edit.composing = !text.is_empty()
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => edit.composing = false,
                    _ => {}
                }
            }
        });
        let mut rect = block.intersect(stage);
        if *title {
            rect.max.y = block.top() + 108. * unit;
        } else {
            rect.min.y = block.top() + 108. * unit;
        }
        let field = ui.put(
            rect,
            crate::pacing::text(
                egui::TextEdit::singleline(value)
                    .return_key(None)
                    .id(ui.id().with("canvas-text")),
            ),
        );
        if begin.is_some() {
            field.request_focus();
            return;
        }
        if field.lost_focus()
            || (field.has_focus()
                && !ime
                && !edit.composing
                && ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Escape)
                }))
        {
            if ime || edit.composing {
                field.request_focus();
            } else {
                let value = value.trim();
                if !ui.input(|i| i.key_pressed(egui::Key::Escape))
                    && !value.chars().any(char::is_control)
                    && value.chars().count() <= if *title { 24 } else { 64 }
                    && (!*title || !value.is_empty())
                {
                    if *title {
                        draft.title = value.into();
                        edit.save_title = true;
                    } else {
                        draft.tagline = value.into();
                        edit.save_subtitle = true;
                    }
                }
                field.surrender_focus();
                edit.text = None;
            }
        }
        return;
    }
    let resizing_with_keys = resize.has_focus();
    if response.has_focus() || resizing_with_keys {
        let focused = if resize.has_focus() {
            resize.id
        } else {
            response.id
        };
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                focused,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        ui.input_mut(|input| {
            use egui::Key::*;
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if modifiers.command || modifiers.ctrl || modifiers.alt {
                    return true;
                }
                let (dx, dy) = match key {
                    ArrowLeft => (-1, 0),
                    ArrowRight => (1, 0),
                    ArrowUp => (0, -1),
                    ArrowDown => (0, 1),
                    Plus | Equals | Minus => (0, 0),
                    _ => return true,
                };
                let step = if modifiers.shift { 10 } else { 1 };
                if resizing_with_keys || dx == 0 && dy == 0 {
                    let delta = if matches!(key, ArrowLeft | ArrowDown | Minus) {
                        -0.05
                    } else {
                        0.05
                    };
                    let next = ((draft.scale + delta) * 100.).round().clamp(50., 200.) / 100.;
                    // Keep the block origin fixed, including right/bottom anchored layouts.
                    let change = design / ratio * (next - draft.scale);
                    draft.offset_x = (draft.offset_x
                        + ((if at_right { 712. } else { -72. }) * change).round() as i32)
                        .clamp(-8192, 8192);
                    draft.offset_y = (draft.offset_y
                        + ((if at_bottom { block_height + 48. } else { -48. }) * change).round()
                            as i32)
                        .clamp(-8192, 8192);
                    draft.scale = next;
                } else {
                    draft.offset_x = (draft.offset_x + dx * step).clamp(-8192, 8192);
                    draft.offset_y = (draft.offset_y + dy * step).clamp(-8192, 8192);
                }
                edit.placement_due = Some(0.);
                false
            });
        });
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        if edit.gesture.take().is_some_and(|g| g.moved) {
            edit.placement_due = Some(0.);
        }
        return;
    }
    let Some(point) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    if ui.input(|i| i.pointer.primary_pressed())
        && (response.is_pointer_button_down_on() || resize.is_pointer_button_down_on())
    {
        edit.gesture = Some(Gesture {
            origin: point,
            last: point,
            block,
            scale: draft.scale,
            right: at_right,
            resizing: resize.is_pointer_button_down_on(),
            moved: false,
        });
    }
    let Some(gesture) = &mut edit.gesture else {
        return;
    };
    let delta = point - gesture.origin;
    if gesture.last == point {
        return;
    }
    gesture.last = point;
    if !gesture.moved && delta.length() < 3. {
        return;
    }
    gesture.moved = true;
    at_right = gesture.right;
    let mut pos = gesture.block.min;
    let start_size = gesture.block.size();
    edit.placement_due
        .get_or_insert_with(|| ui.input(|i| i.time) + 0.12);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(120));
    if gesture.resizing {
        let factor = 1. + delta.dot(start_size) / start_size.length_sq();
        draft.scale = ((gesture.scale * factor * 100.).round() / 100.).clamp(0.5, 2.);
    } else {
        pos += delta;
    }
    let margin = egui::vec2(72., 48.) * design * draft.scale;
    let size = egui::vec2(640., block_height) * design * draft.scale;
    let left = stage.left_top() + margin;
    let right = stage.right_bottom() - size - margin;
    pos.x = pos
        .x
        .min(stage.right() - size.x - 18.)
        .max(stage.left() + 18.);
    pos.y = pos
        .y
        .min(stage.bottom() - size.y - 18.)
        .max(stage.top() + 18.);
    if !gesture.resizing {
        if (pos.x - left.x).abs() <= 12. {
            pos.x = left.x;
            at_right = false;
        } else if (pos.x - right.x).abs() <= 12. {
            pos.x = right.x;
            at_right = true;
        }
        if (pos.y - left.y).abs() <= 12. {
            pos.y = left.y;
        } else if (pos.y - right.y).abs() <= 12. {
            pos.y = right.y;
        }
        at_bottom = pos.y + size.y / 2. > stage.center().y;
    }
    draft.corner = match (at_right, at_bottom) {
        (false, false) => OverlayCorner::TopLeft,
        (true, false) => OverlayCorner::TopRight,
        (false, true) => OverlayCorner::BottomLeft,
        (true, true) => OverlayCorner::BottomRight,
    };
    draft.offset_x = (((pos.x - if at_right { right.x } else { left.x }) / ratio) + 0.5)
        .floor()
        .clamp(-8192., 8192.) as i32;
    draft.offset_y = (((pos.y - if at_bottom { right.y } else { left.y }) / ratio) + 0.5)
        .floor()
        .clamp(-8192., 8192.) as i32;
}

#[cfg(test)]
pub(crate) fn install_preview_test_fonts(ctx: &egui::Context) {
    #[cfg(any(windows, target_os = "linux"))]
    crate::fonts::install(ctx, true).unwrap();
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let mut fonts = egui::FontDefinitions::default();
        let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
        for role in [
            crate::fonts::DISPLAY,
            crate::fonts::NUMERAL,
            crate::fonts::BOLD,
            crate::fonts::BLACK,
            crate::fonts::ITALIC,
        ] {
            fonts
                .families
                .insert(egui::FontFamily::Name(role.into()), fallback.clone());
        }
        ctx.set_fonts(fonts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_passes_for_three_lines() {
        let ctx = egui::Context::default();
        install_preview_test_fonts(&ctx);
        let mut settings = OverlaySettings {
            names: OverlayNames::All,
            ..Default::default()
        };
        let mut feed = PreviewFeed::read(
            &serde_json::json!({"items":[
                {"name":"Lily","message":"月光映入湖心"},
                {"name":"Chris","message":"风吹过来啦"},
                {"name":"Lin","message":"晚安，明天见"}
            ]}),
            &settings,
            false,
        );
        for row in &mut feed.rows {
            row.elapsed = 490;
            row.remaining = 3500;
        }
        for corner in [OverlayCorner::TopLeft, OverlayCorner::BottomRight] {
            settings.corner = corner;
            for progress in [None, Some(0.42)] {
                feed.rows[2].reading = progress;
                let stage = Rect::from_min_size(egui::Pos2::ZERO, vec2(1920., 1080.));
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(stage),
                        ..Default::default()
                    },
                    |ui| {
                        paint_artwork(ui, &mut settings, &feed, stage, 1., None);
                    },
                );
                out.textures_delta.clear();
                let batches = ctx.tessellate(out.shapes, out.pixels_per_point);
                let (mut vertices, mut indices) = (0, 0);
                for pass in &batches {
                    if let egui::epaint::Primitive::Mesh(mesh) = &pass.primitive {
                        vertices += mesh.vertices.len();
                        indices += mesh.indices.len();
                    }
                }
                println!(
                    "overlay {corner:?} {progress:?} draws={} vertices={vertices} indices={indices}",
                    batches.len()
                );
                assert!(vertices > 0 && indices > 0);
                assert_eq!(batches.len(), if progress.is_some() { 3 } else { 1 });
            }
        }
    }

    #[test]
    fn long_or_sliding_text_keeps_the_block_scissor() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let stage = ui.painter();
            let block = Rect::from_min_max(pos2(30., 30.), pos2(310., 120.));
            let clip = stage.with_clip_rect(block);
            let label =
                stage.layout_no_wrap("Lin".into(), FontId::proportional(16.), Color32::WHITE);
            let long = stage.layout_no_wrap(
                "Long descenders gp ".repeat(8),
                FontId::proportional(16.),
                Color32::WHITE,
            );
            assert_eq!(
                text_pass(stage, &clip, pos2(42., 50.), &label).clip_rect(),
                stage.clip_rect()
            );
            for (origin, sample) in [
                (pos2(42., 50.), &long),
                (pos2(42., 118.), &label),
                (pos2(20., 50.), &label),
            ] {
                assert_eq!(text_pass(stage, &clip, origin, sample).clip_rect(), block);
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn schedule_stops_after_the_last_animation_and_wakes_at_fade_start() {
        use std::time::Duration;
        let ctx = egui::Context::default();
        let paint = |elapsed: u64, remaining: u64, motion: bool| {
            let feed = PreviewFeed {
                rows: vec![PreviewRow {
                    text: "Cloud".into(),
                    name: String::new(),
                    count: 1,
                    reading: None,
                    special: false,
                    elapsed,
                    remaining,
                    demo: false,
                }],
                ..Default::default()
            };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    predicted_dt: 0.016,
                    ..Default::default()
                },
                |ui| feed.schedule(ui.ctx(), motion),
            );
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..3 {
            paint(0, 3000, true);
        }
        assert_eq!(paint(spine::IN_MS - 1, 2400, true), Duration::ZERO);
        assert_eq!(
            paint(spine::IN_MS, 2400, true),
            Duration::from_millis(2400 - spine::OUT_MS)
        );
        assert_eq!(
            paint(1020, spine::OUT_MS + 3, true),
            Duration::from_millis(3)
        );
        assert_eq!(paint(1023, spine::OUT_MS, true), Duration::ZERO);
        assert_eq!(
            paint(1023, spine::OUT_MS, false),
            Duration::from_millis(spine::OUT_MS)
        );
    }

    #[test]
    fn manual_position_choice_needs_the_save_button_before_the_header_reports_saved() {
        for english in [false, true] {
            let tr = |zh, en| if english { en } else { zh };
            let saved = OverlayView {
                settings: OverlaySettings {
                    corner: OverlayCorner::TopLeft,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut draft = saved.settings.clone();
            let ctx = egui::Context::default();
            let mut review = details::Review::default();
            let mut frame = |events| {
                let mut action = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(318., 720.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        crate::drawer::style(ui, !english);
                        crate::settings_ui::apply(ui);
                        assert!(!review.header(
                            ui,
                            english,
                            true,
                            (draft != saved.settings, false),
                            &mut action,
                            &draft
                        ));
                        details::Details {
                            english,
                            web: false,
                            output: None,
                            saved: &saved,
                            review: &mut review,
                        }
                        .show(ui, &mut draft, &mut action);
                    },
                );
                out.textures_delta.clear();
                let labels: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                        }
                        _ => None,
                    })
                    .collect();
                (labels, action)
            };
            let locate = |labels: &[(String, egui::Pos2)], text: &str| {
                labels
                    .iter()
                    .find(|(s, _)| s == text)
                    .unwrap_or_else(|| panic!("missing {text}: {labels:?}"))
                    .1
            };
            let mouse = |pos, pressed| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ]
            };
            let (clean, action) = frame(vec![]);
            assert!(action.is_none());
            let saved_label = tr("全部已保存", "All saved");
            locate(&clean, saved_label);
            locate(&clean, tr("需手动保存", "Manual save"));
            let corner = locate(&clean, tr("右下", "Bottom right"));
            for pressed in [true, false] {
                assert!(frame(mouse(corner, pressed)).1.is_none());
            }
            let (pending, action) = frame(vec![]);
            assert!(action.is_none());
            assert!(!pending.iter().any(|(s, _)| s == saved_label));
            let save = locate(&pending, tr("保存叠加层设置", "Save overlay settings"));
            assert!(frame(mouse(save, true)).1.is_none());
            assert!(
                matches!(frame(mouse(save, false)).1, Some(OverlayAction::Save(settings)) if settings.corner == OverlayCorner::BottomRight)
            );
        }
    }

    #[test]
    fn scale_grip_keeps_focus_when_press_and_release_arrive_in_one_frame() {
        let ctx = egui::Context::default();
        install_preview_test_fonts(&ctx);
        let stage = Rect::from_min_size(pos2(30., 40.), vec2(340., 191.25));
        let mut draft = OverlaySettings {
            corner: OverlayCorner::BottomRight,
            scale: 0.78,
            ..Default::default()
        };
        let mut edit = CanvasEdit::default();
        let mut run = |events| {
            let mut response = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    paint_artwork(
                        ui,
                        &mut draft,
                        &PreviewFeed::default(),
                        stage,
                        340. / 1920.,
                        Some(&mut edit),
                    );
                    response = ctx.read_response(ui.id().with("overlay-scale"));
                },
            );
            output.textures_delta.clear();
            response.expect("visible corner grip")
        };
        let pos = run(vec![]).rect.center();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let click = run(vec![
            egui::Event::PointerMoved(pos),
            press(true),
            press(false),
        ]);
        assert!(click.clicked());
        assert!(
            run(vec![]).has_focus(),
            "a quick click must focus the slider"
        );
        run(vec![egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!((draft.scale * 100.).round(), 83.);
        assert_eq!(edit.placement_due, Some(0.));
    }

    #[test]
    fn scale_grip_is_fully_visible_and_draggable_in_every_corner() {
        for (width, height) in [(320., 180.), (600., 337.5), (154., 270.)] {
            for corner in [
                OverlayCorner::TopLeft,
                OverlayCorner::TopRight,
                OverlayCorner::BottomLeft,
                OverlayCorner::BottomRight,
            ] {
                let ctx = egui::Context::default();
                install_preview_test_fonts(&ctx);
                let stage = Rect::from_min_size(pos2(30., 40.), vec2(width, height));
                let mut draft = OverlaySettings {
                    corner,
                    ..Default::default()
                };
                let initial = draft.scale;
                let mut edit = CanvasEdit::default();
                let feed = PreviewFeed::default();
                let mut paint = |events| {
                    let mut handle = None;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            paint_artwork(
                                ui,
                                &mut draft,
                                &feed,
                                stage,
                                width / 1920.,
                                Some(&mut edit),
                            );
                            handle = ctx.read_response(ui.id().with("overlay-scale"));
                        },
                    );
                    out.textures_delta.clear();
                    let hit = handle.expect("visible resize control");
                    assert!(stage.contains_rect(hit.rect));
                    assert_eq!(hit.interact_rect.size(), vec2(24., 24.));
                    hit
                };
                let hit = paint(vec![]);
                let from = hit.rect.center() + vec2(10., 9.);
                let to = from - vec2(17., 7.);
                let press = |pos, pressed| egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                };
                assert!(
                    paint(vec![egui::Event::PointerMoved(from), press(from, true)])
                        .is_pointer_button_down_on()
                );
                paint(vec![egui::Event::PointerMoved(to)]);
                paint(vec![press(to, false)]);
                assert!(draft.scale < initial, "corner {corner:?}, width {width}");
                assert_eq!(edit.placement_due, Some(0.));
            }
        }
    }

    #[test]
    fn configured_offline_preview_stays_narrow_on_setup_errors() {
        let view = |status| {
            OverlayView::read(&serde_json::json!({
                "overlay": {"settings": OverlaySettings::default()},
                "obs": {"status": status},
            }))
            .unwrap()
        };
        let idle = view(serde_json::json!({"state":"idle"}));
        assert!(!idle.preview_on_entry(false));
        assert!(idle.preview_on_entry(true));
        assert!(view(serde_json::json!({"state":"ok"})).preview_on_entry(false));
        for (code, preview) in [
            ("DV-OB01", true),
            ("DV-OB02", false),
            ("DV-OB03", false),
            ("DV-OB04", false),
        ] {
            assert_eq!(
                view(serde_json::json!({"state":"error","message":code})).preview_on_entry(true),
                preview
            );
        }
    }

    fn preview(vignette: f32, history_opacity: f32) -> String {
        let context = egui::Context::default();
        install_preview_test_fonts(&context);
        let mut draft = OverlaySettings {
            vignette,
            history_opacity,
            ..Default::default()
        };
        let mut output = context.run_ui(Default::default(), |ui| {
            let feed = PreviewFeed::read(&serde_json::json!({"items":[{"message":"first"},{"message":"second"},{"message":"third"}]}), &draft,false);
            placement_editor(ui, &mut draft, [1920., 1080.], &feed, &mut CanvasEdit::default(), true);
        });
        output.textures_delta.clear();
        format!("{:?}", output.shapes)
    }

    #[test]
    fn preview_uses_one_complete_canvas_and_the_latest_five_ordinary_rows() {
        let mut snapshot = serde_json::json!({
            "overlay": {"settings":OverlaySettings::default(),"clients":[{"width":900,"height":1600}],
            "preview":{"reading":{"job_id":9,"played_ms":250,"queued_ms":1000},"items":[]}},
            "obs":{"status":{"canvas_width":3840,"overlay_sync":{"width":2560,"height":1080}}}
        });
        for i in 1..=6 {
            snapshot["overlay"]["preview"]["items"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!(
                    {"kind":"danmaku","message":i.to_string(),"job_id": if i==5 {9} else {0}}
                ));
        }
        snapshot["overlay"]["preview"]["items"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"kind":"super_chat","message":"SC","at":700}));
        let view = OverlayView::read(&snapshot).unwrap();
        assert_eq!(view.canvas, [2560., 1080.]);
        assert_eq!(
            view.feed
                .rows
                .iter()
                .map(|row| row.text.as_str())
                .collect::<Vec<_>>(),
            ["2", "3", "4", "5", "6"]
        );
        assert_eq!(view.feed.rows[3].reading, Some(0.25));
        assert_eq!(
            view.feed.tickets.last().map(ticket::Ticket::headline),
            Some((700, "醒目留言".into(), "SC".into()))
        );
        snapshot["obs"]["status"]["canvas_height"] = 2160.into();
        assert_eq!(OverlayView::read(&snapshot).unwrap().canvas, [3840., 2160.]);
        snapshot["obs"] = Value::Null;
        assert_eq!(OverlayView::read(&snapshot).unwrap().canvas, [900., 1600.]);
    }

    #[test]
    fn saved_filters_apply_before_duplicate_merging_and_reading_selection() {
        let settings = OverlaySettings {
            show_gift: false,
            names: OverlayNames::All,
            ..Default::default()
        };
        let data = serde_json::json!({"items":[
            {"kind":"danmaku","name":"Mira","message":"hello","job_id":1},
            {"kind":"gift","gift":"flower","quantity":2},
            {"kind":"danmaku","name":"Mira","message":"hello","job_id":2},
            {"kind":"guard","guard":"captain"},
            {"kind":"super_chat","name":"Lin","message":"first line\nsecond line","at":20}
        ],"reading":{"job_id":2,"played_ms":200,"queued_ms":1000}});
        let feed = PreviewFeed::read(&data, &settings, true);
        assert_eq!(feed.rows.len(), 2);
        assert_eq!(feed.rows[0].count, 2);
        assert_eq!(feed.rows[0].name, "Mira");
        assert_eq!(feed.rows[0].reading, Some(0.2));
        assert_eq!(feed.rows[1].text, "Subscribed to captain");
        assert_eq!(
            feed.tickets.last().map(ticket::Ticket::headline),
            Some((20, "Lin".into(), "first line\nsecond line".into()))
        );
        let feed = PreviewFeed::read(&data, &OverlaySettings::default(), false);
        assert_eq!(feed.rows.len(), 4);
        assert_eq!(feed.rows[1].text, "送出 flower × 2");
        assert!(feed.rows[0].name.is_empty());
        assert_eq!(feed.tickets.last().unwrap().name, "Lin");
        // Even a replay assembled before the user changed privacy must be safe.
        let privacy = OverlaySettings {
            names: OverlayNames::None,
            ..settings
        };
        let hidden = PreviewFeed::read(&data, &privacy, false);
        assert!(hidden.rows.iter().all(|r| r.name.is_empty()));
        assert_eq!(hidden.tickets.last().unwrap().name, "醒目留言");
        assert_eq!(hidden.rows[0].count, 2);
    }

    #[test]
    fn incoming_canvas_changes_keep_the_stage_centered_in_the_existing_frame() {
        for (window, frame) in [
            (
                vec2(1040., 740.),
                Rect::from_min_size(pos2(145., 189.), vec2(858., 378.)),
            ),
            (
                vec2(780., 580.),
                Rect::from_min_size(pos2(37., 181.), vec2(706., 202.)),
            ),
        ] {
            let ctx = egui::Context::default();
            install_preview_test_fonts(&ctx);
            let mut edit = CanvasEdit::default();
            let mut settings = OverlaySettings::default();
            for canvas in [[1920., 1080.], [1080., 1920.], [3840., 1080.]] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, window)),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |root| {
                    let mut body = root.new_child(egui::UiBuilder::new().max_rect(frame));
                    placement_editor(
                        &mut body,
                        &mut settings,
                        canvas,
                        &PreviewFeed::default(),
                        &mut edit,
                        true,
                    );
                });
                let stage = out
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
                        _ => None,
                    })
                    .expect("visible stage");
                let expected = vec2(canvas[0], canvas[1])
                    * (frame.width() / canvas[0]).min(frame.height() / canvas[1]);
                assert!(stage.center().distance(frame.center()) < 1.);
                assert!((stage.size() - expected).length() < 1.5);
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn illustration_preserves_the_reference_sky_and_both_ridge_colors() {
        for ratio in [16. / 9., 9. / 16., 32. / 9.] {
            let sky = landscape(ratio);
            assert_eq!(sky[(0, 0)], Color32::from_rgb(28, 43, 61));
            assert_eq!(sky[(320, 240)], Color32::from_rgb(21, 19, 38));
            assert_eq!(sky[(320, 320)], Color32::from_rgb(12, 11, 21));
        }
    }

    #[test]
    fn vignette_changes_native_preview() {
        assert!(
            preview(0., 0.72) != preview(1., 0.72),
            "vignette off and full produced identical preview"
        );
    }

    #[test]
    fn history_clarity_changes_native_preview() {
        assert!(
            preview(0.6, 0.3) != preview(0.6, 1.),
            "history clarity endpoints produced identical preview"
        );
    }
}
