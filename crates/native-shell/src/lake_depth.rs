//! The legacy lake changes its horizon immediately and animates the arriving layer.
use eframe::egui;

#[derive(Default)]
pub(super) struct Motion {
    previous: Option<bool>,
    start: Option<f64>,
}

pub(super) struct Pose {
    pub changed: bool,
    pub scenery: f32,
    pub content: f32,
    pub offset: f32,
}

impl Motion {
    pub fn frame(&mut self, deep: bool, now: f64, reduced: bool) -> Pose {
        let changed = self.previous.replace(deep).is_some_and(|old| old != deep);
        if changed {
            self.start = Some(now);
        }
        if reduced || self.start.is_some_and(|at| now - at >= 0.5) {
            self.start = None;
        }
        let age = self.start.map_or(0.5, |at| now - at);
        let phase = |duration: f64| (age / duration).clamp(0., 1.) as f32;
        let content = super::drawer_motion::ease(phase(0.46), (0.2, 0.8), (0.2, 1.));
        Pose {
            changed,
            scenery: 0.55 + 0.45 * super::drawer_motion::ease(phase(0.5), (0.25, 0.1), (0.25, 1.)),
            content,
            offset: (1. - content) * if deep { 28. } else { -22. },
        }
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
    fn reversal_restarts_the_arriving_layer_and_reduced_motion_settles_it() {
        let mut motion = Motion::default();
        assert_eq!(motion.frame(false, 0., false).content, 1.);
        let dive = motion.frame(true, 1., false);
        assert!(dive.changed);
        assert_eq!((dive.offset, dive.content, dive.scenery), (28., 0., 0.55));
        assert!((0. ..28.).contains(&motion.frame(true, 1.12, false).offset));
        let reverse = motion.frame(false, 1.12, false);
        assert_eq!((reverse.offset, reverse.content), (-22., 0.));
        assert_eq!(motion.frame(false, 1.63, false).scenery, 1.);
        let reduced = motion.frame(true, 2., true);
        assert_eq!(
            (reduced.offset, reduced.content, reduced.scenery),
            (0., 1., 1.)
        );
    }
}
