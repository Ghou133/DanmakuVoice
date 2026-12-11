use crate::drawer_motion::ease;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, vec2};

#[derive(Clone, Copy)]
pub(super) enum Panel {
    Audience,
    Viewer,
    Picker,
}

#[derive(Default)]
pub(super) struct Motion {
    open: bool,
    start: Option<(f64, Pose)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub opacity: f32,
    pub scrim: f32,
    pub shift: Vec2,
    pub scale: f32,
    pub moving: bool,
}

impl Panel {
    fn settled(self, open: bool, entering: bool) -> Pose {
        let (shift, scale) = if open {
            (Vec2::ZERO, 1.)
        } else {
            match self {
                Self::Viewer => (vec2(if entering { 26. } else { 30. }, 0.), 1.),
                Self::Audience if !entering => (vec2(0., -6.), 0.97),
                _ => (vec2(0., 8.), if entering { 0.98 } else { 0.97 }),
            }
        };
        let opacity = u8::from(open) as f32;
        Pose {
            opacity,
            scrim: opacity,
            shift,
            scale,
            moving: false,
        }
    }
}

impl Motion {
    fn sample(&self, panel: Panel, now: f64) -> Pose {
        let target = panel.settled(self.open, false);
        let Some((start, from)) = self.start else {
            return target;
        };
        let (ms, a, b) = match (panel, self.open) {
            (Panel::Audience | Panel::Picker, true) => (300., (0.3, 1.3), (0.5, 1.)),
            (Panel::Viewer, true) => (450., (0.2, 0.8), (0.2, 1.)),
            (Panel::Audience, false) => (190., (0.4, 0.), (1., 1.)),
            (Panel::Picker, false) => (180., (0.4, 0.), (1., 1.)),
            (Panel::Viewer, false) => (280., (0.4, 0.), (1., 1.)),
        };
        let distance = (from.opacity - target.opacity)
            .abs()
            .max((from.scrim - target.scrim).abs());
        let elapsed = (now - start) * 1000. / f64::from(distance.max(0.1));
        if elapsed >= ms {
            return target;
        }
        let t = (elapsed / ms).clamp(0., 1.) as f32;
        let amount = ease(t, a, b);
        let scrim = ease(
            (elapsed / ms.min(300.)).clamp(0., 1.) as f32,
            (0.25, 0.1),
            (0.25, 1.),
        );
        Pose {
            opacity: (from.opacity + (target.opacity - from.opacity) * amount).clamp(0., 1.),
            shift: from.shift + (target.shift - from.shift) * amount,
            scale: from.scale + (target.scale - from.scale) * amount,
            scrim: from.scrim + (target.scrim - from.scrim) * scrim,
            moving: true,
        }
    }

    pub fn frame(&mut self, panel: Panel, open: bool, now: f64, reduced: bool) -> Pose {
        if reduced {
            self.open = open;
            self.start = None;
        } else if self.open != open {
            let current = self.sample(panel, now);
            let from = if current.moving {
                current
            } else {
                panel.settled(!open, open)
            };
            self.start = Some((now, from));
            self.open = open;
        }
        self.sample(panel, now)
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
    fn panel_keyframes_reverse_in_place_and_snap_for_reduced_motion() {
        for (panel, ms, open_alpha, exit_ms) in [
            (Panel::Viewer, 135., 0.827631, 280.),
            (Panel::Audience, 90., 0.865178, 190.),
            (Panel::Picker, 90., 0.865178, 180.),
        ] {
            let mut motion = Motion::default();
            assert_eq!(motion.frame(panel, true, 0., false).opacity, 0.);
            assert!(
                (motion.frame(panel, true, ms / 1000., false).opacity - open_alpha).abs() < 0.0001
            );
            let entering = motion.frame(panel, true, ms / 1000., false);
            assert_eq!(motion.frame(panel, false, ms / 1000., false), entering);
            let leaving = motion.frame(panel, false, ms / 1000. + 0.05, false);
            assert!(leaving.opacity < entering.opacity);
            assert_eq!(motion.frame(panel, true, ms / 1000. + 0.05, false), leaving);
            assert_eq!(motion.frame(panel, false, 1., false).opacity, 1.);
            assert!(
                (motion
                    .frame(panel, false, 1. + exit_ms / 2000., false)
                    .opacity
                    - 0.675185)
                    .abs()
                    < 0.0001
            );
            assert_eq!(motion.frame(panel, true, 1.4, false).opacity, 0.);
            let p = motion.frame(panel, true, 1.401, true);
            assert_eq!(
                (p.opacity, p.shift, p.scale, p.moving),
                (1., Vec2::ZERO, 1., false)
            );
            assert_eq!(motion.frame(panel, false, 1.402, true).opacity, 0.);
        }
    }
}
