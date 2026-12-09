//! Frameless native chrome. Old CSS uses a 40dp titlebar, 46dp system buttons,
//! and a 34dp settings hit target. Views, fonts and hitboxes use logical points.
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, ResizeDirection as D, Sense, Stroke,
    ViewportCommand as V, WidgetInfo, WidgetType, pos2, vec2,
};
fn resize_at(r: Rect, p: Pos2) -> Option<D> {
    if !r.contains(p) {
        return None;
    }
    let x = if p.x - r.left() < 5. {
        -1
    } else if r.right() - p.x < 5. {
        1
    } else {
        0
    };
    let y = if p.y - r.top() < 5. {
        -1
    } else if r.bottom() - p.y < 5. {
        1
    } else {
        0
    };
    Some(match (x, y) {
        (-1, -1) => D::NorthWest,
        (1, -1) => D::NorthEast,
        (-1, 1) => D::SouthWest,
        (1, 1) => D::SouthEast,
        (0, -1) => D::North,
        (0, 1) => D::South,
        (-1, 0) => D::West,
        (1, 0) => D::East,
        _ => return None,
    })
}
pub fn show(ui: &mut egui::Ui, r: Rect, night: bool, en: bool, drawer: &mut bool, lake: bool) {
    paint(ui, r, night, en, drawer, Some(lake));
}
pub fn controls(ui: &mut egui::Ui, r: Rect, night: bool, en: bool, drawer: &mut bool) {
    paint(ui, r, night, en, drawer, None);
}
fn paint(ui: &mut egui::Ui, r: Rect, night: bool, en: bool, drawer: &mut bool, lake: Option<bool>) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let ink = if night {
        Color32::from_rgb(191, 184, 208)
    } else {
        Color32::from_rgb(75, 63, 86)
    };
    let bar = Rect::from_min_max(r.min, pos2(r.right(), r.top() + 40.));
    let p = ui.painter().clone();
    if lake == Some(false) {
        p.rect_filled(
            bar,
            0,
            if night {
                Color32::from_rgb(17, 14, 28)
            } else {
                Color32::from_rgb(237, 229, 236)
            },
        );
    } else if lake == Some(true) {
        let key = egui::Id::new("lake-titlebar-logo");
        let icon = ctx
            .data_mut(|d| d.get_temp::<egui::TextureHandle>(key))
            .unwrap_or_else(|| {
                let rgba = include_bytes!("../../desktop/icons/tray.rgba");
                let handle = ctx.load_texture(
                    "DanmakuVoice",
                    egui::ColorImage::from_rgba_unmultiplied([32, 32], rgba),
                    Default::default(),
                );
                ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
                handle
            });
        p.image(
            icon.id(),
            Rect::from_min_size(bar.min + vec2(14., 11.), vec2(18., 18.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    let text = if en {
        "DanmakuVoice"
    } else {
        "超绝可爱弹幕姬"
    };
    p.text(
        bar.min + vec2(if lake == Some(true) { 42. } else { 14. }, 20.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.5),
        ink,
    );
    let drag = Rect::from_min_max(bar.min + vec2(5., 5.), pos2(r.right() - 182., bar.bottom()));
    let resp = ui.interact(drag, ui.id().with("window-drag"), Sense::click_and_drag());
    if resp.double_clicked() {
        ctx.send_viewport_cmd(V::Maximized(!max));
    } else if resp.drag_started() {
        ctx.send_viewport_cmd(V::StartDrag);
    }
    let labels = if en {
        [
            "Settings",
            "Minimize",
            if max { "Restore" } else { "Maximize" },
            "Close",
        ]
    } else {
        [
            "设置",
            "最小化",
            if max { "还原" } else { "最大化" },
            "关闭",
        ]
    };
    for (i, name) in labels.iter().enumerate() {
        let x = if i == 0 {
            r.right() - 176.
        } else {
            r.right() - (4 - i) as f32 * 46.
        };
        let b = Rect::from_min_size(
            pos2(x, bar.top()),
            vec2(if i == 0 { 34. } else { 46. }, 40.),
        );
        let resp = ui
            .interact(b, ui.id().with(("win-control", i)), Sense::click())
            .on_hover_text(*name);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, *name));
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(
                b,
                0,
                if i == 3 {
                    Color32::from_rgb(196, 43, 28)
                } else {
                    ink.gamma_multiply(0.15)
                },
            );
        }
        let c = b.center();
        let st = Stroke::new(1.3, ink);
        match i {
            0 => {
                p.circle_stroke(c, 6., st);
                p.circle_stroke(c, 2., st);
                for k in 0..8 {
                    let (s, x) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let v = vec2(x, s);
                    p.line_segment([c + v * 6., c + v * 8.], st);
                }
            }
            1 => {
                p.line_segment([c + vec2(-5., 0.), c + vec2(5., 0.)], st);
            }
            2 if max => {
                let front = Rect::from_center_size(c + vec2(-1., 1.), vec2(8., 7.));
                let back = front.translate(vec2(2., -2.));
                p.line_segment([front.left_top() + vec2(2., 0.), back.left_top()], st);
                p.line_segment([back.left_top(), back.right_top()], st);
                p.line_segment([back.right_top(), back.right_bottom()], st);
                p.line_segment(
                    [back.right_bottom(), front.right_bottom() - vec2(0., 2.)],
                    st,
                );
                p.rect_stroke(front, 0, st, egui::StrokeKind::Inside);
            }
            2 => {
                p.rect_stroke(
                    Rect::from_center_size(c, vec2(10., 9.)),
                    0,
                    st,
                    egui::StrokeKind::Inside,
                );
            }
            _ => {
                p.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], st);
                p.line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], st);
            }
        }
        if resp.clicked() {
            match i {
                0 => *drawer = !*drawer,
                1 => ctx.send_viewport_cmd(V::Minimized(true)),
                2 => ctx.send_viewport_cmd(V::Maximized(!max)),
                _ => ctx.send_viewport_cmd(V::Close),
            }
        }
    }
    if !max && let Some(dir) = ctx.pointer_hover_pos().and_then(|p| resize_at(r, p)) {
        let cursor = match dir {
            D::North | D::South => CursorIcon::ResizeVertical,
            D::West | D::East => CursorIcon::ResizeHorizontal,
            D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(V::BeginResize(dir));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn click_titlebar(
        ctx: &egui::Context,
        size: egui::Vec2,
        scale: f32,
        offset: f32,
        maximized: bool,
        drawer: &mut bool,
    ) -> Vec<V> {
        let pt = pos2(size.x - offset, 20.);
        let mut commands = Vec::new();
        for pressed in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            viewport.native_pixels_per_point = Some(scale);
            viewport.maximized = Some(maximized);
            if let Some(pressed) = pressed {
                input.events = vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ];
            }
            let mut out = ctx.run_ui(input, |ui| {
                show(ui, ui.max_rect(), false, true, drawer, false)
            });
            out.textures_delta.clear();
            commands.extend(
                out.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .clone(),
            );
        }
        commands
    }

    #[cfg(windows)]
    #[test]
    fn titlebar_clicks_toggle_settings_and_request_window_commands() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let mut drawer = false;
        let size = vec2(1040., 740.);
        for (offset, maximized, expected) in [
            (115., false, V::Minimized(true)),
            (69., false, V::Maximized(true)),
            (69., true, V::Maximized(false)),
            (23., false, V::Close),
        ] {
            assert_eq!(
                click_titlebar(&ctx, size, 1., offset, maximized, &mut drawer),
                [expected]
            );
        }
        for opened in [true, false] {
            assert!(click_titlebar(&ctx, size, 1., 159., false, &mut drawer).is_empty());
            assert_eq!(drawer, opened);
        }
    }
    #[cfg(windows)]
    #[test]
    fn chrome_hit_targets_survive_dpi_changes_on_the_same_viewport() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let mut drawer = false;
        // Move the same logical window across simulated displays. At the
        // narrowest supported window, hit each control in physical pixels.
        for scale in [1., 1.25, 1.5, 2., 1.] {
            let physical = vec2(780., 580.) * scale;
            for (offset, command) in [
                (115., V::Minimized(true)),
                (69., V::Maximized(true)),
                (23., V::Close),
            ] {
                let pixel_x = (physical.x - offset * scale).round();
                let offset_points = (physical.x - pixel_x) / scale;
                let commands = click_titlebar(
                    &ctx,
                    physical / scale,
                    scale,
                    offset_points,
                    false,
                    &mut drawer,
                );
                assert_eq!(commands, [command], "scale {scale}");
                assert_eq!(ctx.pixels_per_point(), scale);
            }
            let before = drawer;
            click_titlebar(&ctx, physical / scale, scale, 159., false, &mut drawer);
            assert_ne!(before, drawer);
        }
    }
    #[test]
    fn logical_resize_hits_edges_only() {
        let r = Rect::from_min_size(pos2(100., 80.), vec2(1040., 740.));
        assert!(matches!(
            resize_at(r, r.min + vec2(1., 1.)),
            Some(D::NorthWest)
        ));
        assert!(matches!(
            resize_at(r, r.max - vec2(1., 1.)),
            Some(D::SouthEast)
        ));
        assert!(resize_at(r, r.center()).is_none());
        assert!(resize_at(r, r.min - vec2(2., 2.)).is_none());
    }
}
