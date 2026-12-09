use super::drawer_motion::Pose;
use super::{App, Nav, backup, onboarding, settings, sound_file};
use crate::bridge::View;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::time::Instant;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Page {
    #[default]
    Home,
    Room,
    Voices,
    Obs,
    Readings,
    General,
    Advanced,
    About,
}
impl Page {
    fn labels(self, english: bool) -> (&'static str, &'static str) {
        let (zh, en, subtitle) = match self {
            Self::Home => ("设置", "Settings", "settings"),
            Self::Room => ("直播间", "Live room", "room"),
            Self::Voices => ("声音", "Voices", "voices"),
            Self::Obs => ("OBS", "OBS", "overlay"),
            Self::Readings => ("记住的读法", "Saved readings", "readings"),
            Self::General => ("通用", "General", "general"),
            Self::Advanced => ("高级", "Advanced", "advanced"),
            Self::About => ("关于", "About", "about"),
        };
        (if english { en } else { zh }, subtitle)
    }
}

// Register one input layer over the client area. The live editor is drawn once
// on this same layer, even while its position and opacity are changing.
pub(super) struct Surface {
    pub ui: Ui,
    pub panel: Rect,
    pub outside: bool,
    first: usize,
}

impl Surface {
    pub fn new(
        parent: &Ui,
        window: Rect,
        panel: Rect,
        night: bool,
        pose: Pose,
        glass: &danmaku_native_scene::GlassBackdrop,
    ) -> Self {
        let veil = Rect::from_min_max(window.min + vec2(0., 40.), window.max);
        let panel = panel.translate(vec2(24. * (1. - pose.sheet), 0.));
        egui::Area::new("settings-surface".into())
            .order(egui::Order::Middle)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .fixed_pos(veil.min)
            .default_size(veil.size())
            .show(parent.ctx(), |ui| {
                ui.set_min_size(veil.size());
                ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
                let p = ui.painter();
                p.rect_filled(
                    veil,
                    0.,
                    Color32::from_rgba_unmultiplied(4, 4, 10, (89.25 * pose.scrim).round() as u8),
                );
                let mut sheet = p.with_clip_rect(veil);
                sheet.set_opacity(pose.sheet);
                glass.paint_sheet(&sheet, panel, night);
                let pointer_only = Sense::click() - Sense::focusable_noninteractive();
                let outside = ui
                    .interact(veil, ui.id().with("scrim"), pointer_only)
                    .clicked();
                ui.interact(panel, ui.id().with("sheet"), pointer_only);
                let first = ui
                    .ctx()
                    .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0));
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings-drawer")
                        .max_rect(panel.shrink2(vec2(25., 21.))),
                );
                content.set_clip_rect(veil.intersect(panel.shrink2(vec2(25., 21.))));

                Self {
                    ui: content,
                    panel,
                    outside,
                    first,
                }
            })
            .inner
    }
    // Capture outgoing content at full intensity before applying this frame's
    // opacity. A close during entry starts its own CSS keyframe at opacity 1.
    pub fn fade_contents(&self, alpha: f32) {
        if alpha >= 1. {
            return;
        }
        self.ui.ctx().graphics_mut(|graphics| {
            if let Some(list) = graphics.get_mut(self.ui.layer_id()) {
                for i in self.first..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                        egui::epaint::shape_transform::adjust_colors(
                            &mut entry.shape,
                            move |color| {
                                if *color != Color32::PLACEHOLDER {
                                    *color = color.gamma_multiply(alpha);
                                }
                            },
                        );
                    });
                }
            }
        });
    }
}

// Retain paint only after a close request. Never run the dismissed editor again.
#[derive(Default)]
pub(super) struct ExitPaint {
    shapes: Vec<egui::epaint::ClippedShape>,
    origin: Pos2,
}

impl ExitPaint {
    pub fn remember(&mut self, surface: &Surface) {
        self.origin = surface.panel.min;
        self.shapes = surface.ui.ctx().graphics(|g| {
            g.get(surface.ui.layer_id())
                .into_iter()
                .flat_map(|list| list.all_entries().skip(surface.first))
                .cloned()
                .collect()
        });
    }

    pub fn show(&self, surface: &Surface, alpha: f32) {
        let delta = surface.panel.min - self.origin;
        for item in &self.shapes {
            let mut p = surface
                .ui
                .painter()
                .with_clip_rect(item.clip_rect.translate(delta));
            p.set_opacity(alpha);
            let mut shape = item.shape.clone();
            shape.translate(delta);
            p.add(shape);
        }
    }
}

impl App {
    pub(super) fn nested_drawer_editor(&self) -> bool {
        self.guide.is_some()
            || self.rule_toggles_open
            || self.backup_open
            || self.obs_pane.is_open()
            || self.bridge.as_ref().is_some_and(|b| {
                b.console_pane.is_open()
                    || b.overlay_pane.is_open()
                    || b.clear_review.is_some()
                    || b.logout_review.is_some()
            })
            || self.editing_preset.is_some()
            || self.dots_form.is_some()
            || self.reference.is_some()
            || self.model_form.is_some()
    }
    pub(super) fn show_drawer(
        &mut self,
        ui: &mut Ui,
        frame: &mut eframe::Frame,
        english: bool,
        night: bool,
        now: Instant,
        pose: Pose,
    ) {
        let bottom = ui.max_rect().bottom();
        let ink = style(ui, night);
        // Nested editors own their own save, discard and back controls.
        let back = self.drawer_page != Page::Home
            && self.drawer_page != Page::About
            && !self.nested_drawer_editor();
        if let Some(action) = heading(ui, self.drawer_page, back, english, ink, pose) {
            self.leave.request(action, now);
        }
        let height = (bottom - ui.next_widget_position().y).max(1.);
        let mut body = page_body(ui, pose);
        egui::ScrollArea::vertical()
            .id_salt(("settings-page", self.drawer_page))
            .max_height(height)
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                self.drawer_contents(ui, frame, english, ink, height, now);
            });
    }

    fn drawer_contents(
        &mut self,
        ui: &mut Ui,
        frame: &mut eframe::Frame,
        english: bool,
        ink: Color32,
        height: f32,
        now: Instant,
    ) {
        let tr = |zh, en| if english { en } else { zh };
        if self.aliases.has_drafts() {
            ui.label(tr(
                "观众读法尚未保存，请回到观众卡核对。",
                "Viewer pronunciation not saved. Review the viewer card.",
            ));
        }
        if let Some(b) = &mut self.bridge {
            if b.clear_review.is_some() {
                b.profile_clear_control(ui, english);
                return;
            }
            if b.logout_review.is_some() && b.show_logout(ui, english) {
                return;
            }
            if self.drawer_page == Page::Room
                && let Some(cancel) = &b.room_cancel
            {
                if ui.button(tr("取消连接", "Cancel connection")).clicked() {
                    cancel.cancel();
                }
                return;
            }
            if self.drawer_page == Page::Room
                && b.room.is_some()
                && ui
                    .add_enabled(
                        !b.pending,
                        egui::Button::new(tr("停止接收", "Stop receiving")),
                    )
                    .clicked()
            {
                b.stop_room();
                return;
            }
        }
        #[cfg(feature = "qa-fixtures")]
        if self.options.overlay_preview_fixture {
            settings::overlay_controls(ui, english, &mut self.overlay, &mut self.overlay_error);
            return;
        }
        #[cfg(feature = "qa-fixtures")]
        if self.options.voice_editor_fixture {
            if let Some(b) = &mut self.bridge
                && let Some(v) = &b.view
                && let Some(preset) = &v.demo_preset
            {
                if let Some(edit) = self
                    .voice_editor
                    .show(ui, preset, v.revision, english, !b.pending)
                {
                    if b.submit_preset(edit.clone()) {
                        self.voice_editor.submitted(edit);
                    } else {
                        self.voice_editor.failed_queue();
                    }
                }
            } else {
                ui.label(&self.controller_status);
            }
            return;
        }
        if let Some(g) = &mut self.guide
            && let Some(b) = &mut self.bridge
            && let Some(v) = &b.view
        {
            if let Some(login) = &b.login {
                if let Some(entry) = g.show_account(ui, &v.onboarding, english, login, v.revision) {
                    b.enter_room(entry);
                    return;
                }
            } else {
                g.show(ui, &v.onboarding, english);
            }
            if self.options.setup {
                if let Some(error) = &b.error {
                    ui.label(error);
                }
                match g.open_lake(
                    ui,
                    &v.onboarding,
                    self.options.local_profile.is_some(),
                    b.pending,
                    english,
                ) {
                    Some(onboarding::LakeAction::SaveLanding) => {
                        b.submit(danmakuvoice::PreviewAction::DismissNativeWelcome)
                    }
                    Some(onboarding::LakeAction::Enter) => {
                        self.options.setup = false;
                        self.leave.request(Nav::CloseDrawer, now);
                    }
                    None => {}
                }
            } else if ui.button(tr("返回设置", "Back to settings")).clicked() {
                if let Some(login) = self.bridge.as_ref().and_then(|b| b.login.as_ref()) {
                    login.dismiss();
                }
                self.guide = None;
            }
            return;
        }

        let Some(b) = &mut self.bridge else {
            ui.label(tr("设置暂不可用", "Settings unavailable"));
            return;
        };
        if let Some(error) = &b.error {
            ui.label(error);
        }
        if b.console_pane.is_open() && b.show_console(ui) {
            return;
        }
        let Some(v) = &b.view else {
            ui.spinner();
            return;
        };
        match self.drawer_page {
            Page::Home => {
                if let Some(next) = home(ui, v, english, ink, height) {
                    match next {
                        Page::Voices => {
                            self.drawer_page = next;
                            self.leave.request(Nav::Voice, now);
                        }
                        Page::Readings => {
                            self.readings = Some(Default::default());
                            self.drawer_page = next;
                        }
                        Page::About => {
                            self.about.open();
                            self.drawer_page = next;
                        }
                        _ => self.drawer_page = next,
                    }
                }
            }
            Page::About => {
                self.about.show(ui, &v.about, english);
                if !self.about.is_open() {
                    self.drawer_page = Page::Home;
                }
            }
            Page::Room => {
                if b.show_console(ui) {
                    return;
                }
                if let Some(v) = &b.view {
                    ui.label(&v.console.lake_room);
                }
                if let Some(login) = &b.login
                    && b.room.is_none()
                {
                    if let Some(entry) = b
                        .view
                        .as_ref()
                        .and_then(|v| v.onboarding.reconnect_entry(v.revision))
                    {
                        let label =
                            format!("{} {}", tr("连接直播间", "Connect to room"), entry.room);
                        if ui
                            .add_enabled(!b.pending, egui::Button::new(label))
                            .clicked()
                        {
                            b.enter_room(entry);
                            return;
                        }
                    }
                    if ui
                        .add_enabled(
                            !b.pending,
                            egui::Button::new(tr(
                                "扫码更换或重新核验账号",
                                "Change or verify account",
                            )),
                        )
                        .clicked()
                    {
                        login.dismiss();
                        self.guide = Some(onboarding::Guide::change_account());
                        return;
                    }
                }
                if b.show_logout(ui, english) {
                    return;
                }

                if ui.button(tr("查看首次引导", "Setup guide")).clicked() {
                    self.guide = Some(Default::default());
                }
            }
            Page::Obs => {
                if !self.obs_pane.is_open() && b.show_overlay(ui) {
                    return;
                }
                b.show_obs(&mut self.obs_pane, ui, english);
            }
            Page::Readings => {
                if let Some(page) = &mut self.readings {
                    if let Some(edit) = page.show(ui, &v.readings, english, !b.pending) {
                        b.edit_reading(edit);
                    } else if let Some(edit) = page.voice_edit.take() {
                        b.edit_dictionary_voice(edit);
                    }
                }
            }
            Page::General => {
                if let Some(a) = settings::controls(ui, v, !b.pending) {
                    b.submit(a);
                }
                #[cfg(windows)]
                b.startup_control(ui, english);
            }
            Page::Advanced => {
                if self.rule_toggles_open {
                    if let Some(cancel) = &b.audition_cancel {
                        if ui.button(tr("停止试听", "Stop sound preview")).clicked() {
                            cancel.cancel();
                        }
                    } else if let Some(result) = &b.audition_result {
                        match result {
                            Ok(()) => ui.label(tr("试听完成", "Sound preview finished")),
                            Err(err) => ui.label(err),
                        };
                    }
                    let edit = egui::ScrollArea::vertical()
                        .id_salt("preview-announcement-rules")
                        .show(ui, |ui| {
                            let edit = v.rule_toggles.show(ui, v.revision, english, !b.pending);
                            if ui
                                .button(tr("返回高级设置", "Back to advanced settings"))
                                .clicked()
                            {
                                self.rule_toggles_open = false;
                            }
                            edit
                        })
                        .inner;
                    if let Some(edit) = edit {
                        b.edit_rule_toggle(edit, || sound_file::choose(frame));
                    }
                    return;
                }
                if self.backup_open {
                    let revision = v.revision;
                    if self.backup_pane.show(ui, english, !b.pending) && b.submit_backup() {
                        self.backup_pane.submitted();
                    }
                    match self.backup_pane.show_restore(ui, english, !b.pending) {
                        Some(
                            action @ (backup::RestoreAction::Choose
                            | backup::RestoreAction::ChooseLegacy),
                        ) => match sound_file::choose_backup(frame) {
                            Ok(Some(path))
                                if match action {
                                    backup::RestoreAction::ChooseLegacy => {
                                        b.prepare_legacy(revision, path.clone())
                                    }
                                    _ => b.prepare_restore(revision, path.clone()),
                                } =>
                            {
                                self.backup_pane.checking_restore()
                            }
                            Ok(None) => {}
                            _ => self.backup_pane.restore_failed(),
                        },
                        Some(backup::RestoreAction::Confirm(prepared)) => {
                            if !b.apply_restore(prepared) {
                                self.backup_pane.restore_failed();
                            }
                        }
                        None => {}
                    }
                    if ui
                        .button(tr("返回高级设置", "Back to advanced settings"))
                        .clicked()
                    {
                        self.backup_open = false;
                        self.backup_pane.close();
                    }
                    return;
                }

                if ui.button(tr("播报规则", "Announcement rules")).clicked() {
                    self.rule_toggles_open = true;
                }
                if ui.button(tr("配置备份", "Configuration backup")).clicked() {
                    self.backup_open = true;
                }
                b.profile_clear_control(ui, english);
                settings::diagnostics(ui, b, english);
            }
            Page::Voices => self.leave.request(Nav::Voice, now),
        }
    }
}

pub(super) fn style(ui: &mut Ui, night: bool) -> Color32 {
    let ink = if night {
        Color32::from_rgb(245, 242, 248)
    } else {
        Color32::from_rgb(42, 35, 64)
    };
    if !night {
        *ui.visuals_mut() = egui::Visuals::light();
    }
    ui.visuals_mut().override_text_color = Some(ink);
    ink
}

pub(super) fn page_body(ui: &mut Ui, pose: Pose) -> Ui {
    let rect = ui
        .available_rect_before_wrap()
        .translate(vec2(pose.page_x, 0.));
    let mut body = ui.new_child(egui::UiBuilder::new().id_salt("page-body").max_rect(rect));
    body.multiply_opacity(pose.page_alpha);
    body
}

pub(super) fn heading(
    ui: &mut Ui,
    page: Page,
    back: bool,
    english: bool,
    ink: Color32,
    pose: Pose,
) -> Option<Nav> {
    let mut action = None;
    let (title, subtitle) = page.labels(english);
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let mut left = header.left_center();
    if back {
        if header_button(ui, left + vec2(10., 0.), true, english, ink) {
            action = Some(Nav::Back);
        }
        left.x += 34.;
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.,
        egui::TextFormat {
            font_id: display(22.),
            color: ink,
            extra_letter_spacing: 1.76,
            coords: egui::epaint::text::VariationCoords::new([("wght", 900.)]),
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let mut title_painter = ui.painter().clone();
    if pose.page_x != 0. {
        title_painter.multiply_opacity(pose.page_alpha);
    }
    let title_rect = Align2::LEFT_CENTER.anchor_size(left + vec2(pose.page_x, 0.), galley.size());
    title_painter.galley(title_rect.min, galley, ink);
    if !english || !title.eq_ignore_ascii_case(subtitle) {
        title_painter.text(
            title_rect.right_center() + vec2(12., 2.),
            Align2::LEFT_CENTER,
            subtitle,
            italic(16.),
            ink.gamma_multiply(0.55),
        );
    }
    if header_button(
        ui,
        header.right_center() - vec2(14., 0.),
        false,
        english,
        ink,
    ) {
        action = Some(Nav::CloseDrawer);
    }
    ui.add_space(12. - ui.spacing().item_spacing.y);
    action
}

fn display(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(crate::fonts::DISPLAY.into()))
}

fn italic(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(crate::fonts::ITALIC.into()))
}

fn button(ui: &Ui, rect: Rect, label: &str, id: impl egui::AsIdSalt) -> egui::Response {
    let response = ui.interact(rect, ui.make_persistent_id(id), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn header_button(ui: &Ui, center: Pos2, back: bool, english: bool, ink: Color32) -> bool {
    let label = match (back, english) {
        (true, true) => "Back to settings",
        (true, false) => "返回设置",
        (false, true) => "Close settings",
        (false, false) => "关闭设置",
    };
    let response = button(
        ui,
        Rect::from_center_size(center, vec2(28., 28.)),
        label,
        back,
    );
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.circle_filled(center, 14., ink.gamma_multiply(0.12));
    }
    let stroke = Stroke::new(1.2, ink.gamma_multiply(0.7));
    if back {
        painter.line_segment([center + vec2(2., -5.), center + vec2(-3., 0.)], stroke);
        painter.line_segment([center + vec2(-3., 0.), center + vec2(2., 5.)], stroke);
    } else {
        for dy in [-4., 4.] {
            painter.line_segment([center + vec2(-4., dy), center + vec2(4., -dy)], stroke);
        }
    }
    response.on_hover_text(label).clicked()
}

fn home(ui: &mut Ui, v: &View, english: bool, ink: Color32, height: f32) -> Option<Page> {
    let tr = |zh, en| if english { en } else { zh };
    let room_label = if v.onboarding.account_uid().is_some() {
        v.console
            .lake_room
            .strip_suffix(if english {
                "'s live room"
            } else {
                "的直播间"
            })
            .unwrap_or(&v.console.lake_room)
    } else {
        tr("还没登录", "Not signed in")
    };
    let voice = format!(
        "{} · {}",
        v.voices
            .current_name()
            .unwrap_or(tr("还没有默认声音", "No default voice yet")),
        v.voices.count()
    );
    let obs = if v.overlay.obs_connected {
        tr("已连接", "Connected")
    } else if v.obs_settings.enabled || v.overlay.settings.enabled {
        tr("已配置", "Configured")
    } else {
        tr("还没连上", "Not connected")
    };
    let mut destination = None;
    let width = ui.available_width();
    // Secondary links, footer and gaps reserve 172 points beneath the four primary rows.
    let row_height = ((height - 172.) / 4.).clamp(76., 116.);
    let night = ui.visuals().dark_mode;
    let muted = ink.gamma_multiply(if night { 0.66 } else { 0.72 });
    let dim = ink.gamma_multiply(if night { 0.42 } else { 0.52 });
    let lilac = if night {
        Color32::from_rgb(200, 182, 240)
    } else {
        Color32::from_rgb(106, 88, 176)
    };
    let pink = if night {
        Color32::from_rgb(242, 167, 195)
    } else {
        Color32::from_rgb(184, 74, 122)
    };
    ui.spacing_mut().item_spacing.y = 0.;
    for (page, detail) in [
        (Page::Room, room_label),
        (Page::Voices, voice.as_str()),
        (Page::Obs, obs),
        (
            Page::Readings,
            tr("观众名字、词和表情", "Viewer names, words and emoticons"),
        ),
        (Page::General, ""),
        (Page::Advanced, ""),
    ] {
        let primary = !matches!(page, Page::General | Page::Advanced);
        if page == Page::General {
            ui.add_space((height - 4. * row_height - 154.).max(18.));
        }
        let (r, _) = ui.allocate_exact_size(
            vec2(width, if primary { row_height } else { 46. }),
            Sense::hover(),
        );
        let title = page.labels(english).0;
        let response = button(ui, r, title, page);
        let active = response.hovered() || response.has_focus();
        let p = ui.painter();
        let color = if active { ink } else { muted };
        let c = r.left_center() + vec2(20., 0.);
        let left = r.left_center() + vec2(if primary { 56. } else { 0. }, 0.);
        p.text(
            left + vec2(0., if primary { -10. } else { 0. }),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(if primary { 14.5 } else { 13. }),
            if primary { ink } else { color },
        );
        if primary {
            let detail_rect =
                Rect::from_min_max(left + vec2(0., 0.), pos2(r.right() - 22., r.bottom()));
            let detail_color = if active { muted } else { dim };
            let galley = p.layout(
                detail.to_owned(),
                FontId::proportional(12.),
                detail_color,
                f32::INFINITY,
            );
            p.with_clip_rect(detail_rect.intersect(ui.clip_rect()))
                .galley(
                    left + vec2(0., 12. - galley.size().y / 2.),
                    galley,
                    detail_color,
                );
        }
        match page {
            Page::Room => {
                p.circle_filled(c, 19.5, ink.gamma_multiply(0.07));
                p.circle_stroke(c, 19.5, Stroke::new(1., ink.gamma_multiply(0.20)));
                let initial = if v.onboarding.account_uid().is_some() {
                    room_label.chars().next().unwrap_or('·')
                } else {
                    if english { 'D' } else { '超' }
                };
                p.text(c, Align2::CENTER_CENTER, initial, display(16.), color);
            }
            Page::Voices => {
                let mut last = c + vec2(-17., 0.);
                for (x, y) in [
                    (-12., 0.),
                    (-9., -4.),
                    (-6., 6.),
                    (-2., -7.),
                    (2., 7.),
                    (6., -4.),
                    (10., 2.),
                    (13., 0.),
                    (17., 0.),
                ] {
                    let next = c + vec2(x, y);
                    p.line_segment([last, next], Stroke::new(1.2, color));
                    last = next;
                }
            }
            Page::Obs => {
                p.rect_stroke(
                    Rect::from_center_size(c, vec2(35., 25.)),
                    4.,
                    Stroke::new(1., ink.gamma_multiply(0.23)),
                    egui::StrokeKind::Inside,
                );
                p.line_segment(
                    [c + vec2(-9., -7.), c + vec2(-9., 7.)],
                    Stroke::new(1., color),
                );
                for (y, end) in [(-5., 12.), (0., 7.), (5., 11.)] {
                    p.line_segment([c + vec2(-5., y), c + vec2(end, y)], Stroke::new(1., color));
                }
            }
            Page::Readings => {
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    v.readings.count(),
                    italic(30.),
                    color,
                );
            }
            _ => {}
        }
        if active || primary {
            let tip = r.right_center() - vec2(if active { 3. } else { 6. }, 0.);
            for dy in [-4., 4.] {
                p.line_segment(
                    [tip + vec2(-4., dy), tip],
                    Stroke::new(1., if active { lilac } else { dim }),
                );
            }
        }
        p.line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1., ink.gamma_multiply(0.12)),
        );
        if active {
            let mut line = egui::Mesh::default();
            for (fraction, color) in [(0., lilac), (0.42, pink), (0.92, Color32::TRANSPARENT)] {
                let x = r.left() + fraction * r.width();
                line.colored_vertex(pos2(x, r.bottom() - 1.), color.gamma_multiply(0.8));
                line.colored_vertex(pos2(x, r.bottom()), color.gamma_multiply(0.8));
            }
            line.indices.extend([0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
            p.add(line);
        }
        if response.clicked() {
            destination = Some(page);
        }
    }
    ui.add_space(22.);
    let (r, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
    let response = button(ui, r, Page::About.labels(english).0, Page::About)
        .on_hover_text(Page::About.labels(english).0);
    let color = ink.gamma_multiply(if response.hovered() || response.has_focus() {
        0.85
    } else {
        0.48
    });
    let title = ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        tr("超绝可爱弹幕姬", "DanmakuVoice"),
        FontId::proportional(11.),
        color,
    );
    ui.painter().text(
        title.right_center() + vec2(8., 0.),
        Align2::LEFT_CENTER,
        &v.about.version,
        italic(15.),
        color,
    );
    if response.clicked() {
        destination = Some(Page::About);
    }
    destination
}
