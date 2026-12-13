//! Full-window setup uses the ordinary scene, chrome and account controller.
use crate::{App, Nav, chrome, drawer, onboarding, settings};
use danmaku_native_scene::{Panel, panel_rect};
use eframe::egui::{self, Rect, Ui, UiBuilder, pos2, vec2};
use std::time::Instant;

fn leave_doubao(b: &mut crate::bridge::Bridge) {
    b.doubao_scan.retire();
    if let Some(cancel) = &b.lake_cancel {
        cancel.cancel();
    }
    b.lake_result = None;
}

#[derive(Default, Clone, Copy)]
pub(super) struct SetupPose {
    pub scene: f32,
    sheet: f32,
    body: f32,
}

#[derive(Default)]
pub(super) struct SetupMotion {
    last: Option<(onboarding::Step, egui::Vec2)>,
    scene_from: f32,
    scene_at: f64,
    body_at: Option<f64>,
}

fn progress(now: f64, at: Option<f64>, duration: f64) -> f32 {
    at.map_or(1., |at| {
        crate::drawer_motion::ease(
            ((now - at) / duration).clamp(0., 1.) as f32,
            (0.2, 0.8),
            (0.2, 1.),
        )
    })
}

impl SetupMotion {
    // Reversing a CSS transition shortens its duration to the distance
    // remaining between the interrupted position and the new endpoint.
    fn scene_position(&self, now: f64, target: f32) -> f32 {
        let distance = (target - self.scene_from).abs();
        if distance == 0. {
            return target;
        }
        let amount = progress(now, Some(self.scene_at), 0.7 * f64::from(distance));
        egui::lerp(self.scene_from..=target, amount)
    }

    pub fn frame(
        &mut self,
        step: onboarding::Step,
        size: egui::Vec2,
        now: f64,
        reduced: bool,
    ) -> SetupPose {
        let drawer = |step| {
            if step == onboarding::Step::Welcome {
                0.
            } else {
                1.
            }
        };
        let target = drawer(step);
        if reduced || self.last.is_none_or(|(_, old_size)| old_size != size) {
            self.scene_from = target;
            self.body_at = None;
        } else if let Some((old, _)) = self.last
            && old != step
        {
            let previous = drawer(old);
            if previous != target {
                self.scene_from = self.scene_position(now, previous);
                self.scene_at = now;
                self.body_at = None;
            } else {
                self.body_at = Some(now);
            }
        }
        self.last = Some((step, size));
        let scene = self.scene_position(now, target);
        SetupPose {
            scene,
            sheet: scene,
            body: progress(now, self.body_at, 0.34),
        }
    }
}

impl App {
    pub(super) fn show_onboarding(
        &mut self,
        ui: &mut Ui,
        orb: Rect,
        pose: SetupPose,
        night: bool,
        english: bool,
        now: Instant,
    ) {
        let window = ui.max_rect();
        let mut settings_open = false;
        chrome::controls(ui, window, night, english, &mut settings_open);
        if settings_open {
            self.leave.request(Nav::Back, now);
        }

        let toggle = ui.interact(orb, ui.id().with("setup-orb"), egui::Sense::click());
        toggle.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                if english {
                    "Toggle light or dark theme"
                } else {
                    "切换深浅色"
                },
            )
        });
        if toggle.clicked()
            && let Some(b) = &mut self.bridge
            && !b.pending
        {
            use danmakuvoice::AppearancePreference::{Dark, Light};
            b.submit(danmakuvoice::PreviewAction::Appearance(if night {
                Light
            } else {
                Dark
            }));
        }

        let guide = self.guide.as_mut().expect("active setup guide");
        let step = guide.step();
        let welcome = step == onboarding::Step::Welcome;
        let panel = panel_rect(window, Panel::Settings);
        if pose.body < 1. || (pose.scene - if welcome { 0. } else { 1. }).abs() > 0.00001 {
            crate::pacing::animate(ui.ctx());
        }
        let compact = window.width() <= 800.;
        let left = window.left()
            + window.width()
                * if compact {
                    egui::lerp(0.0885..=0.05, pose.scene)
                } else {
                    0.0885
                };
        let right = if welcome {
            window.right() - 24.
        } else {
            panel.left() - 24.
        };
        let top = window.top()
            + 40.
            + (window.height() - 40.) * if window.height() <= 620. { 0.27 } else { 0.3 };
        let brand = Rect::from_min_max(pos2(left, top), pos2(right, window.bottom() - 90.));
        let mut brand_ui = ui.new_child(UiBuilder::new().id_salt("welcome-brand").max_rect(brand));
        drawer::style(&mut brand_ui, night);

        let Some(b) = &mut self.bridge else {
            onboarding::brand(&mut brand_ui, english, compact);
            brand_ui.label(&self.controller_status);
            return;
        };
        if b.view.is_none() {
            onboarding::brand(&mut brand_ui, english, compact);
            if let Some(error) = &b.error {
                brand_ui.label(error);
            } else {
                brand_ui.spinner();
            }
            return;
        }

        let mut voice_action = None;
        let mut show_step = |ui: &mut Ui| {
            let v = b.view.as_ref()?;
            let entry = if let Some(login) = &b.login {
                guide.check_doubao(&v.voices);
                guide.show_account(ui, &v.onboarding, english, login, v.revision)
            } else {
                guide.show(ui, &v.onboarding, english);
                None
            };
            if b.login.is_some()
                && step == onboarding::Step::Doubao
                && guide.step() == onboarding::Step::Doubao
            {
                let scanning = b.doubao_scan.active();
                if scanning {
                    onboarding::Guide::doubao_authorizing(ui, english);
                }
                ui.vertical_centered(|ui| b.doubao_scan.show(ui, english));
                crate::voices::audition_status(ui, b, english);
                if !scanning {
                    voice_action = guide.choose_doubao(
                        ui,
                        &v.onboarding,
                        &v.voices,
                        english,
                        v.revision,
                        !b.pending && b.lake_cancel.is_none(),
                    );
                }
            } else if let Some(error) = &b.error {
                ui.label(error);
            }
            entry
        };
        let entry = if welcome {
            if pose.sheet > 0. {
                // Return the empty glass to the edge with the sky. Never
                // retain a frame of a QR challenge after its owner retires.
                let mut p = ui.painter().clone();
                p.multiply_opacity(pose.sheet);
                self.glass.paint_sheet(
                    &p,
                    panel.translate(vec2(24. * (1. - pose.sheet), 0.)),
                    night,
                );
            }
            show_step(&mut brand_ui)
        } else {
            onboarding::brand(&mut brand_ui, english, compact);
            let panel = panel.translate(vec2(24. * (1. - pose.sheet), 0.));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(pose.sheet);
            self.glass.paint_sheet(&painter, panel, night);
            let inner = panel.shrink2(if window.height() <= 720. {
                vec2(23., 17.)
            } else {
                vec2(25., 25.)
            });
            let mut card = ui.new_child(UiBuilder::new().id_salt("setup-card").max_rect(inner));
            card.set_clip_rect(inner.intersect(window));
            card.multiply_opacity(pose.sheet);
            drawer::style(&mut card, night);
            crate::settings_ui::apply(&mut card);
            card.spacing_mut().scroll.floating_allocated_width = 12.;
            egui::ScrollArea::vertical()
                .id_salt(step)
                .auto_shrink([false, false])
                .show(&mut card, |ui| {
                    onboarding::step_rail(ui, step, english);
                    let mut body = ui.available_rect_before_wrap();
                    body.set_width(inner.width().min(body.width()));
                    let body = body.translate(vec2(18. * (1. - pose.body), 0.));
                    let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body));
                    body_ui.multiply_opacity(pose.body);
                    let entry = show_step(&mut body_ui);
                    ui.advance_cursor_after_rect(body_ui.min_rect());
                    if matches!(step, onboarding::Step::Voice | onboarding::Step::Summary) {
                        let note = if english {
                            "Logins and keys stay on this computer and are excluded from backups."
                        } else {
                            "登录和密钥只存在这台电脑上，不会跟着备份导出。"
                        };
                        let note = ui.painter().layout(
                            note.to_owned(),
                            egui::FontId::proportional(11.),
                            ui.visuals().weak_text_color(),
                            inner.width(),
                        );
                        ui.add_space(
                            (inner.bottom() - note.size().y - 22. - ui.cursor().top()).max(16.),
                        );
                        ui.separator();
                        ui.add_space(10.);
                        ui.label(note);
                    }
                    entry
                })
                .inner
        };
        if let Some(entry) = entry {
            b.enter_room(entry);
            return;
        }
        if guide.step() != step {
            ui.ctx().request_repaint();
            if b.login.is_some() {
                if step == onboarding::Step::Doubao {
                    leave_doubao(b);
                } else if guide.step() == onboarding::Step::Doubao {
                    b.doubao_scan.retire();
                    b.lake_result = None;
                }
            }
        }
        if let Some(action) = voice_action {
            use crate::voices::VoiceAction;
            match action {
                VoiceAction::BeginDoubao(rev) => b.begin_doubao(rev, false),
                VoiceAction::WebDoubao(rev) => b.begin_doubao(rev, true),
                VoiceAction::ResumeDoubao(rev) => b.resume_doubao(rev),
                VoiceAction::Audition(target) => {
                    if let Some(v) = &b.view {
                        b.audition_lake(target, v.revision);
                    }
                }
                VoiceAction::AddCatalog(rev, connection, voice) => {
                    b.add_catalog(rev, connection, voice)
                }
                VoiceAction::Default(edit) => b.select_default_preset(edit),
                _ => return,
            }
            ui.ctx().request_repaint();
            return;
        }
        let stacked = panel.left() - 24. - left < 460.;
        let footer = Rect::from_min_max(
            pos2(left, window.bottom() - if stacked { 103. } else { 79. }),
            pos2(right, window.bottom() - 5.),
        );
        let mut footer = ui.new_child(UiBuilder::new().id_salt("setup-options").max_rect(footer));
        drawer::style(&mut footer, night);
        crate::settings_ui::apply(&mut footer);
        let row = footer.available_rect_before_wrap();
        let mut choice = footer.new_child(
            UiBuilder::new()
                .id_salt("language")
                .max_rect(Rect::from_min_size(row.min, vec2(178., 36.))),
        );
        let language = choice
            .add_enabled_ui(!b.pending, |ui| {
                settings::language_choices(ui, english, |_, _| {})
            })
            .inner;
        if let Some(action) = language {
            b.submit(action);
            return;
        }
        let origin = row.min
            + if stacked {
                vec2(0., 42.)
            } else {
                vec2(188., 0.)
            };
        let mut footer = footer.new_child(
            UiBuilder::new()
                .id_salt("skip")
                .max_rect(Rect::from_min_max(origin, row.max)),
        );
        if self.options.setup {
            let Some(v) = &b.view else { return };
            let landing = guide.open_lake(
                &mut footer,
                &v.onboarding,
                self.options.local_profile.is_some(),
                b.pending,
                english,
            );
            if landing.is_some() && guide.step() == onboarding::Step::Doubao && b.login.is_some() {
                leave_doubao(b);
            }
            match landing {
                Some(onboarding::LakeAction::SaveLanding) => {
                    b.submit(danmakuvoice::PreviewAction::DismissNativeWelcome)
                }
                Some(onboarding::LakeAction::Enter) => self.leave.request(Nav::CloseDrawer, now),
                None => {}
            }
        } else if footer
            .button(if english {
                "Back to settings"
            } else {
                "返回设置"
            })
            .clicked()
        {
            if let Some(login) = &b.login {
                login.dismiss();
                if guide.step() == onboarding::Step::Doubao {
                    leave_doubao(b);
                }
            }
            self.guide = None;
        }
    }
}

#[cfg(all(test, windows, feature = "qa-fixtures"))]
mod tests {
    use super::*;
    use crate::bridge::{Bridge, Cleanup};
    use crate::navigation_tests::{click_settings_control, scene_frame, scene_harness};
    use danmakuvoice::{OfflinePreview, preview_sounds::AuditionOutput};
    use danmakuvoice_engine::audio::AudioWriter;
    use std::time::Duration;

    #[test]
    fn setup_motion_tracks_the_css_samples_and_resets_on_resize_or_reduction() {
        use onboarding::Step::*;
        let mut motion = SetupMotion::default();
        let size = vec2(1040., 740.);
        assert_eq!(motion.frame(Welcome, size, 0., false).scene, 0.);
        assert_eq!(motion.frame(Room, size, 1., false).sheet, 0.);
        let mid = motion.frame(Room, size, 1.35, false);
        assert!((24. * (1. - mid.sheet) - 1.294).abs() < 0.001);
        assert_eq!(mid.scene, mid.sheet);
        let reverse = motion.frame(Welcome, size, 1.35, false);
        assert_eq!(reverse.scene, mid.scene);
        assert_eq!(reverse.sheet, mid.sheet);
        let still = motion.frame(Welcome, size, 1.46, false);
        assert!(still.sheet > 0. && still.sheet < reverse.sheet);
        let mut flip = SetupMotion::default();
        flip.frame(Welcome, size, 0., false);
        flip.frame(Room, size, 1., false);
        flip.frame(Welcome, size, 1.35, false);
        assert_eq!(flip.frame(Room, size, 1.46, false).sheet, still.sheet);
        assert_eq!(motion.frame(Welcome, size, 2.014, false).scene, 0.);
        assert_eq!(
            motion.frame(Welcome, vec2(780., 580.), 2.02, false).scene,
            0.
        );
        assert_eq!(motion.frame(Voice, size, 2.05, false).scene, 1.);
        assert_eq!(motion.frame(Summary, size, 2.1, false).body, 0.);
        let mid = motion.frame(Summary, size, 2.27, false);
        assert!((18. * (1. - mid.body) - 0.971).abs() < 0.001);
        assert_eq!(mid.sheet, 1.);
        assert_eq!(motion.frame(Voice, size, 2.28, true).body, 1.);
        assert_eq!(motion.frame(Welcome, size, 2.29, true).scene, 0.);
    }
    #[test]
    fn ordinary_setup_changes_language_goes_back_and_saves_landing() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().to_owned();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        app.options.local_profile = Some(crate::ProfileHome::Directory(path.clone()));
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open_worker(
            ctx.clone(),
            cleanup.clone(),
            false,
            AuditionOutput::Memory(AudioWriter::memory_fixture(24000, 16384)),
            false,
            move || OfflinePreview::open_saved(Some(&path)),
        );
        let (host, _worker) = crate::native_login_trial_host::NativeLoginTrialHost::saved();
        bridge.login = Some(host);
        app.bridge = Some(bridge);

        let wait = |app: &mut App, label| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let (labels, _) = scene_frame(app, &ctx, vec![]);
                if labels.iter().any(|s| s == label) {
                    return labels;
                }
                assert!(Instant::now() < deadline, "missing {label}: {labels:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let labels = wait(&mut app, "开始");
        assert!(
            !labels
                .iter()
                .any(|s| s == "settings" || s == "waiting for the first word…")
        );
        click_settings_control(&mut app, &ctx, "开始");
        wait(&mut app, "开始哔哩哔哩登录");
        click_settings_control(&mut app, &ctx, "English");
        wait(&mut app, "Start Bilibili sign-in");
        assert!(matches!(
            app.bridge
                .as_ref()
                .unwrap()
                .login
                .as_ref()
                .unwrap()
                .snapshot()
                .phase,
            crate::native_login_trial_host::Phase::Idle
        ));
        click_settings_control(&mut app, &ctx, "Back");
        wait(&mut app, "Start");
        click_settings_control(&mut app, &ctx, "Open lake and start here next time");
        wait(&mut app, "waiting for the first word…");
        assert!(app.guide.is_none() && !app.drawer);
        drop(app);
        cleanup.finish(Duration::from_secs(3)).unwrap();
        let snapshot = OfflinePreview::open_saved(Some(parent.path()))
            .unwrap()
            .snapshot_since(None)
            .unwrap();
        assert_eq!(snapshot["preferences"]["native_welcome_dismissed"], true);
        assert_eq!(snapshot["onboarding_done"], false);
        assert_eq!(snapshot["preferences"]["language"], "en");
    }
}
