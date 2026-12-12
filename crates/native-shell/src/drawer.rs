use super::drawer_motion::Pose;
use super::{App, Nav, settings, sound_file};
mod home;
mod tide;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, vec2};
use std::time::Instant;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Page {
    #[default]
    Home,
    Room,
    Voices,
    AddVoice,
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
            Self::AddVoice => ("添加声音", "Add voice", "new voice"),
            Self::Voices => ("声音", "Voices", "voices"),
            Self::Obs => ("OBS 叠加层", "OBS overlay", "overlay"),
            Self::Readings => ("观众与读法", "Viewers & readings", "readings"),
            Self::General => ("通用", "General", "general"),
            Self::Advanced => ("播报规则", "Speech rules", "speech rules"),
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
                if ui.is_sizing_pass() {
                    ui.ctx()
                        .request_discard("measure settings surface before presenting its editor");
                }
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
                glass.paint_settings_sheet(&sheet, panel, night);
                let pointer_only = Sense::click() - Sense::focusable_noninteractive();
                let outside = ui
                    .interact(veil, ui.id().with("scrim"), pointer_only)
                    .clicked();
                ui.interact(panel, ui.id().with("sheet"), pointer_only);
                let first = ui
                    .ctx()
                    .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0));
                let top_inset = if window.height() <= 600. { 13. } else { 21. };
                let inner = Rect::from_min_max(
                    panel.min + vec2(25., top_inset),
                    panel.max - vec2(25., 19.),
                );
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings-drawer")
                        .max_rect(inner),
                );
                content.set_clip_rect(veil.intersect(inner));

                Self {
                    ui: content,
                    panel,
                    outside,
                    first,
                }
            })
            .inner
    }
    // Capture unmodulated shapes once so reversing mid-flight never compounds alpha.
    pub fn fade_contents(&self, alpha: f32) {
        crate::panel_motion::fade(&self.ui, self.first, alpha);
    }
}

#[derive(Default)]
pub(super) struct ExitPaint(crate::panel_motion::Exit);
impl ExitPaint {
    pub fn remember(&mut self, surface: &Surface) {
        self.0 = crate::panel_motion::Exit::capture(&surface.ui, surface.first, surface.panel.min);
    }
    pub fn show(&self, surface: &Surface, alpha: f32) {
        self.0.paint(surface.ui.painter(), surface.panel.min, alpha);
    }

    pub fn depart(&self, surface: &mut Surface, pose: Pose) {
        // This is paint only. The incoming page owns input immediately. Exclude
        // this paint from subsequent captures even on rapid navigation.
        let left = (1. - pose.page_alpha).powi(2);
        if left > 0.001 {
            let shift = vec2(-pose.page_x.signum() * 10. * (1. - left), 0.);
            self.0.paint(
                surface.ui.painter(),
                surface.panel.min + shift,
                left * pose.sheet,
            );
            surface.first = crate::panel_motion::first(&surface.ui);
        }
    }
}

impl App {
    pub(super) fn drawer_escape(&self, ctx: &egui::Context) -> Option<Nav> {
        // TextEdit can release focus before rendering the Escape frame. The
        // previous frame's editor still owns that key, including IME cancel.
        if !ctx.input(|i| i.focused && i.key_pressed(egui::Key::Escape))
            || ctx.data(|d| {
                d.get_temp::<bool>("drawer-edit-key".into())
                    .unwrap_or(false)
            })
            || ctx.any_popup_open()
            || self.nested_drawer_editor()
            || self.backup_pane.reviewing()
            || self.leave.dest.is_some()
            || self.leave.review
            || self.bridge.as_ref().is_some_and(|b| {
                b.advanced_review.is_some()
                    || b.room_edit.is_some()
                    || b.room_qr.is_some()
                    || b.fish.is_some()
                    || b.doubao_scan.active()
            })
        {
            return None;
        }
        let take = ctx.input_mut(|i| {
            !i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Ime(_)
                        | egui::Event::Key {
                            key: egui::Key::Escape,
                            repeat: true,
                            ..
                        }
                )
            }) && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        take.then_some(if self.drawer_page == Page::Home {
            Nav::CloseDrawer
        } else {
            Nav::Back
        })
    }

    pub(super) fn nested_drawer_editor(&self) -> bool {
        self.guide.is_some()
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
        self.rule_toggles_open = false;
        let bottom = ui.max_rect().bottom();
        let ink = style(ui, night);
        crate::settings_ui::apply(ui);
        if self.drawer_page == Page::Home
            && self.bridge.as_ref().is_some_and(|b| {
                b.view.is_some()
                    && b.error.is_none()
                    && !b.console_pane.is_open()
                    && b.clear_review.is_none()
                    && b.logout_review.is_none()
            })
            && !self.aliases.has_drafts()
        {
            tide::paint(ui, pose);
        }
        // Nested editors own their own save, discard and back controls.
        let back = self.drawer_page != Page::Home && !self.nested_drawer_editor();
        let feedback = self.drawer_page == Page::Advanced
            && self
                .bridge
                .as_mut()
                .is_some_and(|b| b.rule_status(ui, english));
        if let Some(action) = heading(ui, self.drawer_page, back, english, ink, pose, feedback)
            .or_else(|| {
                (back || self.drawer_page == Page::Home)
                    .then(|| self.drawer_escape(ui.ctx()))
                    .flatten()
            })
        {
            if action == Nav::Back
                && let Some(b) = &mut self.bridge
                && b.room_qr.is_some()
            {
                b.dismiss_room_qr();
            } else {
                self.leave.request(action, now);
            }
        }
        if self.leave.dest.is_some() && self.bridge.as_ref().is_some_and(|b| b.room_qr.is_some()) {
            return;
        }
        let height = (bottom - ui.next_widget_position().y).max(1.);
        let mut body = page_body(ui, pose);
        // A floating scroll bar claims its entire expanded hit target even
        // while drawn as a hairline. Place it in the existing glass margin
        // so it cannot steal the right edge of switches and inline fields.
        let content_width = body.available_width();
        const GUTTER: f32 = 15.;
        body.set_width(content_width + GUTTER);
        let clip = body.clip_rect();
        body.set_clip_rect(clip.with_max_x(clip.max.x + GUTTER));
        body.spacing_mut().scroll.bar_width = 10.;
        body.spacing_mut().scroll.floating_width = 2.;
        body.spacing_mut().scroll.floating_allocated_width = 0.;
        // A short confirmation should open at the top without throwing away
        // the user's scroll position on the underlying General page.
        let review = self.drawer_page == Page::General
            && (self.backup_pane.reviewing()
                || self
                    .bridge
                    .as_ref()
                    .is_some_and(|b| b.clear_review.is_some()));
        egui::ScrollArea::vertical()
            .id_salt(("settings-page", self.drawer_page, review))
            .max_height(height)
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                ui.set_max_width(content_width);
                // Inner lists have no spare glass margin.
                ui.spacing_mut().scroll.floating_allocated_width = 12.;
                self.drawer_contents(ui, frame, english, height, now);
            });
    }

    fn drawer_contents(
        &mut self,
        ui: &mut Ui,
        frame: &mut eframe::Frame,
        english: bool,
        height: f32,
        now: Instant,
    ) {
        let tr = |zh, en| if english { en } else { zh };
        if self.aliases.has_voice_drafts() {
            ui.label(tr(
                "专属声音尚未保存，请回到观众卡核对。",
                "Viewer voice not saved. Review the viewer card.",
            ));
        } else if self.aliases.has_drafts() {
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
        let Some(b) = &mut self.bridge else {
            ui.label(tr("设置暂不可用", "Settings unavailable"));
            return;
        };
        if self.backup_open && self.drawer_page != Page::General {
            self.backup_open = false;
            self.backup_pane.close();
            b.diagnostics.close();
        }
        if b.view.is_none() {
            b.first_read(ui, english);
            return;
        }
        if let Some(error) = &b.error
            && !(self.drawer_page == Page::Room && b.room_edit.is_some())
        {
            if b.rule_failure() {
                if self.drawer_page == Page::Advanced {
                    let message = if crate::rule_toggles::first_draft(ui).is_some() {
                        tr(
                            "保存失败，已保留草稿。可重试或取消。",
                            "Save failed. Your draft is safe. Retry or cancel.",
                        )
                    } else {
                        tr(
                            "未能更改规则，请重试。",
                            "Could not update rules. Please retry.",
                        )
                    };
                    ui.colored_label(crate::settings_ui::Ink::new(ui).rose, message)
                        .on_hover_text(error);
                }
            } else {
                ui.label(error);
            }
        }
        if b.console_pane.is_open() && b.show_console(ui) {
            return;
        }
        let Some(v) = &b.view else { return };
        match self.drawer_page {
            Page::Home => {
                if let Some(next) = home::show(
                    ui,
                    v,
                    b.overlay_open(),
                    b.room.as_deref().is_some_and(|room| room.running),
                    &mut b.version_row,
                    height,
                ) {
                    match next {
                        Page::Voices => {
                            self.drawer_page = next;
                            self.leave.request(Nav::Voice, now);
                        }
                        Page::Readings => {
                            self.readings = Some(Default::default());
                            self.drawer_page = next;
                        }
                        Page::Obs => {
                            self.drawer_page = next;
                            if b.login.is_some()
                                && v.overlay.preview_on_entry(v.obs_settings.enabled)
                            {
                                b.overlay_pane.open(v);
                            }
                        }
                        _ => self.drawer_page = next,
                    }
                }
            }
            Page::About => {
                self.about.show(ui, &v.about, english);
                if !self.about.is_open() {
                    self.drawer_page = Page::General;
                }
            }
            Page::Room => {
                if b.show_room_account(ui, english) {
                    return;
                }
                if b.show_console(ui) {
                    return;
                }
                if crate::settings_ui::route(
                    ui,
                    crate::settings_ui::Mark::Guide,
                    tr("查看首次引导", "Setup guide"),
                    tr(
                        "重新了解登录、播报与湖面操作",
                        "Review sign-in, speech and lake controls",
                    ),
                    true,
                ) {
                    self.guide = Some(Default::default());
                }
            }
            Page::Obs => {
                if !self.obs_pane.is_open() && b.show_overlay(ui) {
                    if std::mem::take(&mut b.overlay_pane.launch_obs_settings)
                        && let Some(view) = &b.view
                    {
                        self.obs_pane.open(&view.obs_settings, view.revision);
                        ui.ctx().request_repaint();
                    }
                    return;
                }
                b.show_obs(&mut self.obs_pane, ui, english);
            }
            Page::Readings => {
                if let Some(page) = &mut self.readings {
                    let ctx = ui.ctx().clone();
                    let room = b.room.as_deref();
                    if let Some(edit) = page.show_with_artwork(
                        ui,
                        &v.readings,
                        english,
                        !b.pending,
                        |name, saved_url| {
                            let url = room.and_then(|r| r.emote_url(name)).or_else(|| {
                                room.is_none_or(|r| r.history.session_id == v.history.session())
                                    .then_some(saved_url)
                                    .flatten()
                            })?;
                            self.history.assets.texture(&ctx, url)
                        },
                    ) {
                        b.edit_reading(edit);
                    }
                }
            }
            Page::General => {
                self.backup_open = true;
                #[cfg(windows)]
                if self.tray.as_ref().is_some_and(|t| !t.registered())
                    && !self.backup_pane.reviewing()
                {
                    ui.weak(tr(
                        "系统托盘暂不可用，可从任务栏还原窗口。",
                        "System tray unavailable. Restore the window from the taskbar.",
                    ));
                }
                if settings::general(
                    ui,
                    b,
                    &mut self.backup_pane,
                    english,
                    height,
                    || sound_file::save_backup(frame),
                    || sound_file::choose_backup(frame),
                ) {
                    self.about.open();
                    self.drawer_page = Page::About;
                }
            }
            Page::Advanced => {
                let top = ui.cursor().top();
                let (edit, sounds_open) = ui
                    .push_id(b.advanced_editor_generation, |ui| {
                        v.rule_toggles
                            .show(ui, v.revision, english, !b.pending, |ui| {
                                if let Some(cancel) = &b.audition_cancel {
                                    if ui.button(tr("停止试听", "Stop sound preview")).clicked()
                                    {
                                        cancel.cancel();
                                    }
                                } else if let Some(result) = &b.audition_result {
                                    let ink = crate::settings_ui::Ink::new(ui);
                                    let (text, tint) = match result {
                                        Ok(()) => {
                                            (tr("试听完成", "Sound preview finished"), ink.live)
                                        }
                                        Err(err) if err == "试听已取消 / Preview cancelled" => {
                                            (tr("已停止试听", "Preview stopped"), ink.secondary)
                                        }
                                        Err(err) => (err.as_str(), ink.rose),
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(text).color(tint).size(13.),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(text);
                                } else {
                                    ui.label(crate::settings_ui::section_text(
                                        ui,
                                        tr("触发规则", "Triggers"),
                                    ));
                                }
                            })
                    })
                    .inner;
                self.rule_toggles_open = sounds_open;
                if let Some(edit) = edit {
                    b.edit_rule_toggle(edit, || sound_file::choose(frame));
                }
                ui.add_space((top + height - ui.cursor().top() - 40.).max(12.));
                b.advanced_reset_footer(ui, english);
            }
            Page::Voices | Page::AddVoice => self.leave.request(Nav::Voice, now),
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
    feedback: bool,
) -> Option<Nav> {
    let mut action = None;
    let (title, subtitle) = page.labels(english);
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let mut left = header.left_center();
    if back {
        // CSS gives the 28-point button a negative eight-point left margin.
        // Its full circle receives input, including the part over the padding.
        let clip = ui.clip_rect();
        ui.set_clip_rect(Rect::from_min_max(clip.min - vec2(8., 0.), clip.max));
        let clicked = header_button(ui, left + vec2(6., 0.), true, english, ink);
        ui.set_clip_rect(clip);
        if clicked {
            action = Some(Nav::Back);
        }
        left.x += 26.;
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.,
        egui::TextFormat {
            font_id: FontId::new(
                if page == Page::Home { 28. } else { 22. },
                egui::FontFamily::Name(crate::fonts::BLACK.into()),
            ),
            color: ink,
            extra_letter_spacing: if english {
                0.55
            } else if page == Page::Home {
                1.76
            } else {
                1.35
            },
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
    if !feedback
        && !english
        && (page == Page::Home || ui.ctx().content_rect().height() > 600.)
        && title_rect.right()
            + 24.
            + title_painter
                .layout_no_wrap(subtitle.into(), italic(16.), ink)
                .size()
                .x
            < header.right() - 32.
    {
        title_painter.text(
            title_rect.right_center() + vec2(12., 2.),
            Align2::LEFT_CENTER,
            subtitle,
            italic(16.),
            ink.gamma_multiply(if page == Page::Home { 0.55 } else { 0.46 }),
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
    let gap = if page == Page::Readings {
        if ui.ctx().content_rect().height() <= 600. {
            2.
        } else {
            10.
        }
    } else {
        12.
    };
    ui.add_space(gap - ui.spacing().item_spacing.y);
    action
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

#[cfg(all(test, windows))]
mod typography_tests;
