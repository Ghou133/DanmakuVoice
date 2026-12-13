//! Independent native capture viewport. No page, OBS client or localhost
//! service is needed to draw it. Only the artwork is included in the surface.
use super::{NativeOverlaySource, OverlayView, paint_artwork, spine::Spine};
use eframe::egui::{self, Rect, ViewportBuilder, ViewportId, vec2};

pub(super) use danmakuvoice::preview_obs::NATIVE_OVERLAY_TITLE as TITLE;

#[cfg(all(windows, not(test)))]
#[path = "capture_window.rs"]
mod capture_window;

pub(super) fn toggle(ui: &mut egui::Ui, source: Option<&NativeOverlaySource>, english: bool) {
    let Some(source) = source else { return };
    overview_toggle(ui, source, english, false);
}

pub(super) fn overview_toggle(
    ui: &mut egui::Ui,
    source: &NativeOverlaySource,
    english: bool,
    full_row: bool,
) {
    let open = source.is_open();
    let label = match (english, open) {
        (false, false) => "打开透明窗",
        (false, true) => "关闭透明窗",
        (true, false) => "Open overlay window",
        (true, true) => "Close overlay window",
    };
    let supported = !ui.ctx().embed_viewports();
    let help = match (english, supported) {
        (false, true) => "仅本次打开，不显示在桌面。可手动用 Windows 图形捕获，按窗口标题匹配。",
        (false, false) => "当前环境不支持独立透明窗口。",
        (true, true) => {
            "Off desktop for this session. For manual setup, use Windows Graphics Capture and match the window title."
        }
        (true, false) => "This environment does not support separate windows.",
    };
    let ink = crate::settings_ui::Ink::new(ui);
    let supported = supported || open;
    let change = if full_row {
        ui.add_enabled_ui(supported, |ui| {
            use crate::settings_ui::{line, section_font, switch_track};
            let height = if ui.ctx().content_rect().height() <= 600. {
                51.
            } else {
                62.
            };
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
            let status = match (open, english) {
                (true, false) => "本次已开启",
                (false, false) => "本次未开启",
                (true, true) => "On this session",
                (false, true) => "Off this session",
            };
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
            });
            ui.ctx().accesskit_node_builder(r.id, |node| {
                node.set_description(format!("{status} · {TITLE}"))
            });
            let fade = ui.ctx().animate_bool_with_time(
                r.id.with("light"),
                r.hovered() || r.has_focus(),
                ui.style().animation_time,
            );
            if fade > 0. {
                ui.painter()
                    .rect_filled(rect, 11., ink.wash.gamma_multiply(fade));
            }
            ink.focus(ui, rect, &r);
            let point = rect.left_center() + vec2(4., -10.);
            let title = if english {
                "Overlay window"
            } else {
                "透明窗"
            };
            let name = line(
                ui.painter(),
                point,
                rect.width() - 155.,
                title,
                section_font(ui, 16.),
                ink.text,
            );
            let color = if open { ink.live } else { ink.secondary };
            let center = name.right_center() + vec2(12., 1.);
            ui.painter().circle_filled(center, 2., color);
            // Use the measured ink width. Ui::place otherwise centers these
            // labels over the whole row, detached from the title on the left.
            for (value, size, brush, origin) in [
                (status, 12., color, center + vec2(7., 0.)),
                (
                    TITLE,
                    12.5,
                    ink.secondary,
                    rect.left_center() + vec2(4., 11.),
                ),
            ] {
                let ink_width = ui
                    .painter()
                    .layout_no_wrap(value.to_owned(), egui::FontId::proportional(size), brush)
                    .size()
                    .x;
                let width = (ink_width + 2.).min(rect.right() - origin.x - 49.).max(1.);
                let band = Rect::from_min_size(origin - vec2(0., 10.), vec2(width, 20.));
                ui.place(
                    band,
                    egui::Label::new(egui::RichText::new(value).size(size).color(brush))
                        .truncate()
                        .sense(egui::Sense::hover()),
                );
            }
            switch_track(ui, &r, rect.right_center() - vec2(22., 0.), open);
            r.on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner
    } else {
        let button = if open {
            egui::Button::new(label)
                .min_size(vec2(96., 34.))
                .corner_radius(17)
        } else {
            ink.primary(label)
        };
        ui.add_enabled(supported, button)
    };
    if change
        .on_hover_text(help)
        .on_disabled_hover_text(help)
        .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.remove::<bool>(egui::Id::new("native-output-error")));
        source.set_open(!open);
        ui.ctx().request_repaint();
    }
    if ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::new("native-output-error")))
        .is_some()
    {
        ui.colored_label(
            ui.visuals().error_fg_color,
            if english {
                "Could not create the capture window. Try again."
            } else {
                "透明窗创建失败，请重试。"
            },
        );
    }
}

pub(super) fn output_id() -> ViewportId {
    ViewportId::from_hash_of("danmakuvoice-native-overlay")
}

/// Aggregate bursts on the controller runtime. Windows may defer the paint
/// behind a busy sibling, so arm that sibling's starvation check as well.
pub(crate) async fn wake_output(ctx: egui::Context, source: NativeOverlaySource) {
    let Some(mut changes) = source.output_changes() else {
        return;
    };
    while changes.changed().await.is_ok() {
        if source.is_open() {
            #[cfg(all(windows, not(test)))]
            capture_window::dirty(&ctx);
            crate::pacing::data_ready(&ctx, output_id());
        }
    }
}

impl OverlayView {
    pub(crate) fn output_window(
        &self,
        ctx: &egui::Context,
        source: &NativeOverlaySource,
        english: bool,
    ) {
        let state_id = egui::Id::new("native-overlay-spine");
        if !source.is_open() || ctx.embed_viewports() {
            ctx.data_mut(|data| data.remove::<Spine>(state_id));
            #[cfg(all(windows, not(test)))]
            capture_window::forget(ctx);
            return;
        }
        #[cfg(all(windows, not(test)))]
        capture_window::wake_due(ctx);
        let canvas = vec2(self.canvas[0], self.canvas[1]);
        if !canvas.is_finite() || canvas.min_elem() <= 0. {
            return;
        }
        // OBS canvas size is in physical pixels. Avoid runaway window sizes
        // from unusual scene reports and preserve the aspect ratio throughout.
        let limit =
            (danmakuvoice::preview_obs::NATIVE_OVERLAY_EDGE as f32 / canvas.max_elem()).min(1.);
        let size = canvas * limit / ctx.pixels_per_point();
        let source = source.clone();
        let viewport = ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(size)
            .with_transparent(true)
            .with_decorations(false)
            .with_has_shadow(false)
            .with_active(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_mouse_passthrough(true);
        // First paint installs the owner and non-activation style before
        // showing the surface. Never flash a full canvas across the desktop.
        #[cfg(all(windows, not(test)))]
        let viewport = viewport
            .with_visible(false)
            .with_position(capture_window::origin());
        ctx.show_viewport_deferred(output_id(), viewport, move |ui, class| {
            let ctx = ui.ctx().clone();
            #[cfg(feature = "qa-resident")]
            let _frame_sample = crate::resident::Frame::begin(true);
            if class != egui::ViewportClass::Deferred
                || ctx.input(|i| i.viewport().close_requested())
            {
                source.set_open(false);
                ctx.request_repaint_of(ViewportId::ROOT);
                return;
            }
            #[cfg(all(windows, not(test)))]
            let Some(hwnd) = capture_window::present(&ctx) else {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("native-output-error"), true));
                source.set_open(false);
                ctx.request_repaint_of(ViewportId::ROOT);
                return;
            };
            let Some((mut settings, replay)) = source.shared_frame() else {
                // The worker may have closed between scheduling and painting.
                ctx.request_repaint_of(ViewportId::ROOT);
                return;
            };
            let available = ctx.content_rect();
            let ratio = (available.width() / canvas.x).min(available.height() / canvas.y);
            let stage = Rect::from_center_size(available.center(), canvas * ratio);
            let now_ms = (ui.input(|i| i.time) * 1000.) as u64;
            let wall_ms = chrono::Utc::now().timestamp_millis();
            let feed = ctx.data_mut(|data| {
                data.get_temp_mut_or_default::<Spine>(state_id)
                    .frame(&replay, &settings, english, now_ms, wall_ms)
            });
            paint_artwork(ui, &mut settings, &feed, stage, ratio, None);
            #[cfg(all(windows, not(test)))]
            {
                // Time-based artwork shares the system refresh clock.
                // Discrete expiry, data and minute changes wake independently.
                let minute = (60000 - wall_ms.rem_euclid(60000)) as u64;
                let delay = feed.next_frame_ms(ui.style().animation_time > 0.);
                let animating =
                    delay.is_some_and(|ms| ms == 0 || (!feed.tickets.is_empty() && ms < minute));
                let clocked = capture_window::painted(
                    &ctx,
                    std::time::Duration::from_millis(delay.unwrap_or(minute).min(minute)),
                    animating,
                );
                super::layered::finish(ui, hwnd, source.clone(), clocked);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmakuvoice::OfflinePreview;
    use danmakuvoice::preview_obs::{OverlayAction, OverlaySettings};
    use egui::{Context, RawInput, Shape};

    #[tokio::test]
    async fn output_is_transparent_nonactivating_and_refreshes_without_root_paint() {
        let root = tempfile::tempdir().unwrap();
        let profile = OfflinePreview::open_account_profile(Some(root.path())).unwrap();
        let source = profile.native_overlay_source().unwrap();
        let snapshot = profile.snapshot_since(None).unwrap();
        let overlay = OverlayView::read(&snapshot).unwrap();
        let ctx = Context::default();
        super::super::install_preview_test_fonts(&ctx);
        ctx.set_embed_viewports(false);
        let run_root = || {
            let mut frame = ctx.run_ui(RawInput::default(), |ui| {
                overlay.output_window(ui.ctx(), &source, true);
            });
            frame.textures_delta.clear();
            frame
        };
        assert!(!run_root().viewport_output.contains_key(&output_id()));
        // Drive the same bilingual settings control the user clicks, not
        // just the underlying handle. It must not also enable the web source.
        let click_toggle = |label: &str| {
            let render = |events| {
                let mut frame = ctx.run_ui(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| toggle(ui, Some(&source), true),
                );
                frame.textures_delta.clear();
                frame
            };
            let frame = render(vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("visible window action");
            for pressed in [true, false] {
                let _ = render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        click_toggle("Open overlay window");
        assert!(source.is_open());
        click_toggle("Close overlay window");
        assert!(!source.is_open());
        click_toggle("Open overlay window");
        let root_frame = run_root();
        let viewport = &root_frame.viewport_output[&output_id()];
        let builder = &viewport.builder;
        assert_eq!(builder.title.as_deref(), Some(TITLE));
        assert_eq!(builder.transparent, Some(true));
        assert_eq!(builder.active, Some(false));
        assert_eq!(builder.decorations, Some(false));
        assert_eq!(builder.mouse_passthrough, Some(true));
        let repaint = viewport.viewport_ui_cb.clone().unwrap();
        let run_child = |closing: bool| {
            let mut raw = RawInput {
                viewport_id: output_id(),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.))),
                focused: false,
                ..Default::default()
            };
            let mut window = egui::ViewportInfo::default();
            if closing {
                window.events.push(egui::ViewportEvent::Close);
            }
            raw.viewports.insert(output_id(), window);
            let mut frame = ctx.run_ui(raw, |ui| repaint(ui));
            frame.textures_delta.clear();
            frame
        };
        let first = run_child(false);
        assert!(
            first
                .shapes
                .iter()
                .all(|item| !matches!(item.shape, Shape::Rect(_)))
        );
        let settings = OverlaySettings {
            title: "INDEPENDENT".into(),
            ..Default::default()
        };
        let saved = profile
            .overlay_action(
                snapshot["config_revision"].as_u64().unwrap(),
                OverlayAction::Save(settings),
            )
            .await
            .unwrap();
        let sample = profile
            .overlay_action(
                saved["config_revision"].as_u64().unwrap(),
                OverlayAction::Sample(false),
            )
            .await
            .unwrap();
        let message = sample["overlay"]["preview"]["items"][0]["message"]
            .as_str()
            .unwrap();
        // Use the very same child callback: the main window did not paint again.
        let refreshed = run_child(false);
        let labels = refreshed
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"INDEPENDENT"), "{labels:?}");
        assert!(labels.contains(&message), "{labels:?}");
        assert!(!labels.contains(&"Open overlay window"));
        assert!(!labels.iter().any(|s| s.contains("127.0.0.1")));
        assert!(!sample["overlay"]["running"].as_bool().unwrap());
        let _closed = run_child(true);
        assert!(!source.is_open());
        assert!(!run_root().viewport_output.contains_key(&output_id()));
    }
}
