//! One camera for the lake and its archive. Navigation can reverse while the
//! waterline is in flight. Cached paint is never a second interactive surface.
use eframe::egui;

#[derive(Default)]
pub(super) struct Motion {
    previous: Option<bool>,
    start: Option<(f64, f32)>,
    exit: Option<Exit>,
}

struct Exit {
    paint: super::panel_motion::Exit,
    window: egui::Rect,
    dpi: f32,
    session: Option<String>,
    deep: bool,
    night: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub changed: bool,
    pub moving: bool,
    pub position: f32,
}

impl Pose {
    pub fn layer(self, deep: bool, window: egui::Rect) -> (egui::Rect, f32) {
        let t = if deep {
            (self.position - 0.36) / 0.56
        } else {
            1. - (self.position - 0.025) / 0.46
        }
        .clamp(0., 1.);
        let shift = if deep {
            1. - self.position
        } else {
            -self.position
        };
        (
            window.translate(egui::vec2(0., 380. * window.height() / 740. * shift)),
            t * t * (3. - 2. * t),
        )
    }
}

impl Motion {
    fn sample(&self, now: f64) -> (f32, bool) {
        let target = if self.previous == Some(true) { 1. } else { 0. };
        let Some((start, from)) = self.start else {
            return (target, false);
        };
        let distance = target - from;
        let span = 0.56 * distance.abs().sqrt();
        if span < 0.01 || now - start >= f64::from(span) {
            return (target, false);
        }
        let t = ((now - start) as f32 / span).clamp(0., 1.);
        let travel = super::drawer_motion::ease(t, (0.31, 0.), (0.24, 1.));
        ((from + distance * travel).clamp(0., 1.), true)
    }

    pub fn frame(&mut self, deep: bool, now: f64, reduced: bool) -> Pose {
        let changed = self.previous.is_some_and(|was| was != deep);
        if reduced {
            self.start = None;
        } else if changed {
            self.start = Some((now, self.sample(now).0));
        }
        self.previous = Some(deep);
        let (position, moving) = self.sample(now);
        if !moving {
            self.start = None;
            self.exit = None;
        }
        Pose {
            changed,
            moving,
            position,
        }
    }

    pub fn depart(
        &mut self,
        ui: &egui::Ui,
        first: usize,
        window: egui::Rect,
        scene: danmaku_native_scene::Scene,
        session: Option<&str>,
        pose: Pose,
    ) {
        let (rect, alpha) = pose.layer(scene.deep, window);
        self.exit = (alpha > 0.).then(|| Exit {
            paint: super::panel_motion::Exit::capture(ui, first, rect.min),
            window,
            dpi: ui.painter().pixels_per_point(),
            session: session.map(str::to_owned),
            deep: scene.deep,
            night: scene.night,
        });
    }

    pub fn paint_exit(
        &mut self,
        ui: &egui::Ui,
        window: egui::Rect,
        scene: danmaku_native_scene::Scene,
        session: Option<&str>,
        pose: Pose,
    ) {
        let Some(exit) = &self.exit else { return };
        let (rect, alpha) = pose.layer(exit.deep, window);
        if alpha <= 0.
            || exit.deep == scene.deep
            || exit.night != scene.night
            || exit.window != window
            || exit.dpi != ui.painter().pixels_per_point()
            || exit.session.as_deref() != session
        {
            self.exit = None;
            return;
        }
        exit.paint.paint(ui.painter(), rect.min, alpha);
    }
}

/// Use fresh wheel input so inertial smoothing cannot undo a keyboard reversal.
pub(super) fn wheel(input: &egui::InputState) -> f32 {
    input
        .events
        .iter()
        .filter_map(|e| match e {
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if modifiers.is_none() => Some(
                delta.y
                    * match unit {
                        egui::MouseWheelUnit::Point => 1.,
                        egui::MouseWheelUnit::Line => 16.,
                        egui::MouseWheelUnit::Page => input.content_rect().height(),
                    },
            ),
            _ => None,
        })
        .sum()
}

pub(super) fn archive_ink(night: bool) -> (egui::Color32, egui::Color32) {
    use egui::Color32 as C;
    if night {
        (C::from_rgb(231, 227, 249), C::from_rgb(169, 160, 192))
    } else {
        (C::from_rgb(250, 247, 255), C::from_rgb(224, 229, 255))
    }
}

pub(super) fn archive_header(
    ui: &egui::Ui,
    id: egui::Id,
    window: egui::Rect,
    english: bool,
    night: bool,
    enabled: bool,
) -> Option<egui::Response> {
    use egui::{Align2, FontId, Rect, Stroke, vec2};
    let (ink, _) = archive_ink(night);
    let label = if english {
        "Back to the surface"
    } else {
        "回到水面"
    };
    let title = if english {
        "Under the surface"
    } else {
        "湖底"
    };
    let p = ui.painter();
    let text = p.layout_no_wrap(label.to_owned(), FontId::proportional(14.), ink);
    let sx = window.width() / 1040.;
    let center = window.min + vec2(96. * sx, 124. * window.height() / 740.);
    let bounds = Rect::from_min_size(center - vec2(8., 17.), vec2(text.size().x + 42., 34.));
    p.text(
        bounds.right_center() + vec2(28. * sx, -1.),
        Align2::LEFT_CENTER,
        title,
        FontId::new(24., egui::FontFamily::Name(crate::fonts::DISPLAY.into())),
        ink,
    );
    if !enabled {
        return None;
    }
    let response = ui.interact(bounds, id, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let active = response.hovered() || response.has_focus();
    if active {
        p.rect_filled(bounds, 17., ink.gamma_multiply(0.08));
    }
    if response.has_focus() {
        p.rect_stroke(
            bounds,
            17.,
            Stroke::new(1., ink.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
    let c = center + vec2(9., if active { -1. } else { 0. });
    p.add(egui::Shape::line(
        vec![c + vec2(-5., 2.), c - vec2(0., 3.), c + vec2(5., 2.)],
        Stroke::new(1.5, ink),
    ));
    let mut painter = p.clone();
    if !active {
        painter.multiply_opacity(0.82);
    }
    painter.galley(center + vec2(23., -text.size().y / 2.), text, ink);
    Some(response.on_hover_cursor(egui::CursorIcon::PointingHand))
}

pub(super) fn link(
    ui: &egui::Ui,
    id: egui::Id,
    label: &str,
    bottom_left: egui::Pos2,
    color: egui::Color32,
    visible: bool,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(14.), color);
    let bounds = egui::Align2::LEFT_BOTTOM.anchor_size(bottom_left, galley.size());
    let response = ui.interact(bounds.expand(3.), id, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if visible || response.hovered() || response.has_focus() {
        ui.painter().galley(bounds.min, galley, color);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            3.,
            egui::Stroke::new(1., color),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversal_follows_the_same_waterline_and_foreground_in_both_directions() {
        let mut motion = Motion::default();
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1040., 740.));
        let initial = motion.frame(false, 0., false);
        assert_eq!(initial.layer(false, window), (window, 1.));
        assert!(!initial.moving && !initial.changed);
        let dive = motion.frame(true, 1., false);
        assert!(dive.changed && dive.moving);
        assert_eq!(dive.position, 0.);
        let partial = motion.frame(true, 1.14, false);
        assert!((0.01..0.96).contains(&partial.position));
        let reverse = motion.frame(false, 1.14, false);
        assert_eq!(reverse.position, partial.position);
        assert!(reverse.moving && reverse.changed);
        assert!(motion.frame(false, 1.23, false).position < partial.position);
        let up = motion.frame(false, 1.74, false);
        assert_eq!(up.layer(false, window), (window, 1.));
        assert!(!up.moving);
        let reduced = motion.frame(true, 2., true);
        assert_eq!(reduced.layer(true, window), (window, 1.));
        assert!(!reduced.moving);
        motion.frame(false, 3., false);
        let back = motion.frame(false, 3.21, false);
        let again = motion.frame(true, 3.21, false);
        assert_eq!(back.position, again.position);
        assert_eq!(motion.frame(true, 3.98, false).position, 1.);
    }

    #[test]
    fn archive_and_surface_stay_attached_to_water_without_overlapping_text() {
        for size in [egui::vec2(780., 580.), egui::vec2(1040., 740.)] {
            let window = egui::Rect::from_min_size(egui::pos2(14., 28.), size);
            for i in 0..=100 {
                let position = i as f32 / 100.;
                let pose = Pose {
                    changed: false,
                    moving: true,
                    position,
                };
                let (sky, a) = pose.layer(false, window);
                let (water, b) = pose.layer(true, window);
                let y = |r: egui::Rect, at: f32| r.top() + at * r.height() / 740.;
                assert!((y(sky, 476.) - y(water, 96.)).abs() < 0.001);
                assert!(a.min(b) < 0.08);
            }
        }
    }
}
