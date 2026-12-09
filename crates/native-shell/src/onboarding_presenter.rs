//! Full-window setup uses the ordinary scene, chrome and account controller.
use crate::{App, Nav, chrome, drawer, onboarding, settings};
use danmaku_native_scene::{Layout, Panel, Scene, paint, panel_rect};
use eframe::egui::{self, Rect, Ui, UiBuilder, pos2, vec2};
use std::time::Instant;

/// Keep the lake horizon fixed while moving the orb into the exposed sky. Draw
/// adjacent portions of the shared landscape with the same scale and phase.
pub(super) fn paint_lake(ui: &mut Ui, window: Rect, scene: Scene, welcome: bool) -> Layout {
    let scene = Scene {
        deep: false,
        ..scene
    };
    if welcome {
        return paint(ui.painter(), window, scene);
    }
    let sy = window.height() / 740.;
    let diameter = (120. * sy).clamp(92., 120.);
    let scale = diameter / 140.;
    let horizon = window.top() + 476. * sy;
    let orb_top = window.top() + 96. * sy;
    let height = (horizon - orb_top) * 740. / (476. - 136.);
    let panel = panel_rect(window, Panel::Settings);
    let center = (window.left() + panel.left() - 12.) * 0.5;
    // Keep the tile join behind the card, including at minimum window width.
    let width = (panel.left() + 64. - center + diameter * 0.5) * 1040. / 320.;
    let size = vec2(width.max(window.width()), height) / scale;
    let tile = Rect::from_min_size(egui::Pos2::ZERO, size);
    let mut layout = Layout::new(tile, false);
    let origin = pos2(center, orb_top) - layout.orb.center_top().to_vec2() * scale;
    let transform = egui::emath::TSTransform::new(origin.to_vec2(), scale);
    let clip = transform.inverse() * window;
    ui.with_visual_transform(transform, |ui| {
        let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), clip);
        paint(&painter, tile, scene);
        if clip.right() > tile.right() {
            paint(&painter, tile.translate(vec2(tile.width(), 0.)), scene);
        }
    });
    layout.orb = transform * layout.orb;
    layout.horizon_y = horizon;
    layout
}

impl App {
    pub(super) fn show_onboarding(
        &mut self,
        ui: &mut Ui,
        window: Rect,
        orb: Rect,
        night: bool,
        english: bool,
        now: Instant,
    ) {
        let mut settings_open = false;
        chrome::show(ui, window, night, english, &mut settings_open, false);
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
        let compact = !welcome && window.width() <= 800.;
        let left = window.left() + window.width() * if compact { 0.05 } else { 0.0885 };
        let right = if welcome {
            window.right() - 24.
        } else {
            panel.left() - 24.
        };
        let top = window.top() + 40. + (window.height() - 40.) * if compact { 0.32 } else { 0.3 };
        let brand = Rect::from_min_max(pos2(left, top), pos2(right, window.bottom() - 90.));
        let mut brand_ui = ui.new_child(UiBuilder::new().id_salt("welcome-brand").max_rect(brand));
        drawer::style(&mut brand_ui, night);

        let Some(b) = &mut self.bridge else {
            onboarding::welcome(&mut brand_ui, english);
            brand_ui.label(&self.controller_status);
            return;
        };
        let Some(v) = &b.view else {
            onboarding::welcome(&mut brand_ui, english);
            if let Some(error) = &b.error {
                brand_ui.label(error);
            } else {
                brand_ui.spinner();
            }
            return;
        };

        let mut show_step = |ui: &mut Ui| {
            let entry = if let Some(login) = &b.login {
                guide.show_account(ui, &v.onboarding, english, login, v.revision)
            } else {
                guide.show(ui, &v.onboarding, english);
                None
            };
            if let Some(error) = &b.error {
                ui.label(error);
            }
            entry
        };
        let entry = if welcome {
            show_step(&mut brand_ui)
        } else {
            onboarding::welcome(&mut brand_ui, english);
            self.glass.paint_sheet(ui.painter(), panel, night);
            let inner = panel.shrink(25.);
            let mut card = ui.new_child(UiBuilder::new().id_salt("setup-card").max_rect(inner));
            card.set_clip_rect(inner);
            drawer::style(&mut card, night);
            egui::ScrollArea::vertical()
                .id_salt(step)
                .auto_shrink([false, false])
                .show(&mut card, show_step)
                .inner
        };
        if let Some(entry) = entry {
            b.enter_room(entry);
            return;
        }
        let footer = Rect::from_min_max(
            pos2(left, window.bottom() - 88.),
            pos2(right, window.bottom() - 4.),
        );
        let mut footer = ui.new_child(UiBuilder::new().id_salt("setup-options").max_rect(footer));
        drawer::style(&mut footer, night);
        footer.visuals_mut().selection.bg_fill = if night {
            egui::Color32::from_rgb(65, 55, 82)
        } else {
            egui::Color32::from_rgb(221, 210, 233)
        };
        let language = footer
            .add_enabled_ui(!b.pending, |ui| {
                settings::language_choices(ui, english, |_, _| {})
            })
            .inner;
        if let Some(action) = language {
            b.submit(action);
            return;
        }
        if self.options.setup {
            match guide.open_lake(
                &mut footer,
                &v.onboarding,
                self.options.local_profile.is_some(),
                b.pending,
                english,
            ) {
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
