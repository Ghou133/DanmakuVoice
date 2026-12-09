use crate::drawer_motion::ease;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, vec2};

#[derive(Clone, Copy)]
pub(super) enum Panel {
    Audience,
    Viewer,
}

#[derive(Default)]
pub(super) struct Motion {
    open: bool,
    start: Option<f64>,
}

pub(super) struct Pose {
    pub opacity: f32,
    pub scrim: f32,
    pub shift: Vec2,
    pub scale: f32,
    pub moving: bool,
}

impl Motion {
    pub fn frame(&mut self, panel: Panel, open: bool, now: f64, reduced: bool) -> Pose {
        if self.open != open {
            self.open = open;
            self.start = Some(now);
        }
        if reduced {
            self.start = None;
        }
        let (ms, a, b) = match (panel, open) {
            (Panel::Audience, true) => (300., (0.3, 1.3), (0.5, 1.)),
            (Panel::Viewer, true) => (450., (0.2, 0.8), (0.2, 1.)),
            (Panel::Audience, false) => (190., (0.4, 0.), (1., 1.)),
            (Panel::Viewer, false) => (280., (0.4, 0.), (1., 1.)),
        };
        let elapsed = self
            .start
            .map_or(f64::INFINITY, |start| (now - start) * 1000.);
        let t = (elapsed / ms).clamp(0., 1.) as f32;
        let progress = ease(t, a, b);
        let amount = if open { progress } else { 1. - progress };
        let (shift, scale) = match panel {
            Panel::Viewer => (vec2((1. - amount) * if open { 26. } else { 30. }, 0.), 1.),
            Panel::Audience => (
                vec2(0., (1. - amount) * if open { 8. } else { -6. }),
                1. - (1. - amount) * if open { 0.02 } else { 0.03 },
            ),
        };
        let scrim = ease(
            (elapsed / if open { 300. } else { 280. }).clamp(0., 1.) as f32,
            (0.25, 0.1),
            (0.25, 1.),
        );
        Pose {
            opacity: amount.clamp(0., 1.),
            shift,
            scale,
            scrim: if open { scrim } else { 1. - scrim },
            moving: t < 1.,
        }
    }
}

impl Pose {
    pub fn transform(&self, rect: Rect) -> egui::emath::TSTransform {
        egui::emath::TSTransform::new(
            rect.center().to_vec2() * (1. - self.scale) + self.shift,
            self.scale,
        )
    }
}

// Dismissed controls retain only clipped paint until their exit completes.
#[derive(Default)]
pub(super) struct Exit {
    shapes: Vec<egui::epaint::ClippedShape>,
    origin: Pos2,
}

impl Exit {
    pub fn capture(ui: &egui::Ui, first: usize, origin: Pos2) -> Self {
        let shapes = ui.ctx().graphics(|g| {
            g.get(ui.layer_id())
                .into_iter()
                .flat_map(|l| l.all_entries().skip(first))
                .cloned()
                .collect()
        });
        Self { shapes, origin }
    }
    pub fn paint(&self, p: &egui::Painter, origin: Pos2, opacity: f32) {
        let delta = origin - self.origin;
        for item in &self.shapes {
            let mut painter = p.with_clip_rect(item.clip_rect.translate(delta));
            painter.set_opacity(opacity);
            let mut shape = item.shape.clone();
            shape.translate(delta);
            painter.add(shape);
        }
    }
}

pub(super) fn first(ui: &egui::Ui) -> usize {
    ui.ctx()
        .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0))
}
pub(super) fn fade(ui: &egui::Ui, first: usize, opacity: f32) {
    if opacity >= 1. {
        return;
    }
    ui.ctx().graphics_mut(|g| {
        if let Some(list) = g.get_mut(ui.layer_id()) {
            for i in first..list.next_idx().0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                    egui::epaint::shape_transform::adjust_colors(&mut entry.shape, move |color| {
                        if *color != Color32::PLACEHOLDER {
                            *color = color.gamma_multiply(opacity);
                        }
                    })
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_keyframes_restart_on_reversal_and_snap_for_reduced_motion() {
        for (panel, ms, open_alpha, exit_ms) in [
            (Panel::Viewer, 135., 0.827631, 280.),
            (Panel::Audience, 90., 0.865178, 190.),
        ] {
            let mut motion = Motion::default();
            assert_eq!(motion.frame(panel, true, 0., false).opacity, 0.);
            assert!(
                (motion.frame(panel, true, ms / 1000., false).opacity - open_alpha).abs() < 0.0001
            );
            assert_eq!(motion.frame(panel, false, 0.2, false).opacity, 1.);
            assert!(
                (motion
                    .frame(panel, false, 0.2 + exit_ms / 2000., false)
                    .opacity
                    - 0.675185)
                    .abs()
                    < 0.0001
            );
            assert_eq!(motion.frame(panel, true, 0.4, false).opacity, 0.);
            let p = motion.frame(panel, true, 0.401, true);
            assert_eq!(
                (p.opacity, p.shift, p.scale, p.moving),
                (1., Vec2::ZERO, 1., false)
            );
            assert_eq!(motion.frame(panel, false, 0.402, true).opacity, 0.);
        }
    }
}
