//! A draft belongs to its editor. Moving to connection settings, using the
//! drawer header and clicking the lake all ask the same question. Keep the
//! actual fields alive off-screen and never put their contents in this view.
use crate::{Nav, settings_ui::Ink};
use eframe::egui::{self, Color32, FontId, Sense, Stroke, Ui, vec2};

pub(crate) struct Review {
    destination: Nav,
    initial: bool,
}

pub(crate) enum Decision {
    Waiting,
    Keep,
    Discard(Nav),
}

impl Review {
    pub(crate) fn new(destination: Nav) -> Self {
        Self {
            destination,
            initial: true,
        }
    }

    /// No decision until the user picks one of the two commands. Dismissing
    /// this question (including another Back/Escape) always keeps the draft.
    pub(crate) fn show(&mut self, ui: &mut Ui, english: bool, cancel: bool) -> Decision {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        let mut keep = cancel;
        let mut discard = false;
        let close = self.destination == Nav::CloseDrawer;
        let caption = if close {
            tr("放弃草稿并关闭", "Discard and close")
        } else {
            tr("放弃草稿并返回", "Discard draft and return")
        };
        ui.vertical_centered(|ui| {
            manuscript(ui, ink);
            ui.label(
                egui::RichText::new(tr("声音草稿还没保存", "Unsaved voice changes"))
                    .font(FontId::new(
                        if english { 19. } else { 21. },
                        egui::FontFamily::Name(crate::fonts::BOLD.into()),
                    ))
                    .color(ink.text),
            );
            ui.add_space(2.);
            ui.label(
                egui::RichText::new(tr(
                    "放弃后，只会丢失本次未保存的内容。",
                    "Only your unsaved changes here will be lost.",
                ))
                .size(13.)
                .color(ink.secondary),
            );
            ui.add_space(14.);
            let w = ui.available_width().min(218.);
            let button = ui.add_sized([w, 37.], ink.primary(tr("继续编辑", "Keep editing")));
            if self.initial {
                button.request_focus();
                self.initial = false;
            }
            keep |= button.clicked();
            discard = ui
                .add_sized(
                    [w, 35.],
                    egui::Button::new(egui::RichText::new(caption).color(ink.rose))
                        .frame_when_inactive(false),
                )
                .clicked();
        });
        if keep {
            Decision::Keep
        } else if discard {
            Decision::Discard(self.destination)
        } else {
            Decision::Waiting
        }
    }
}

// Pen, score and reflected ink. Geometry stays in points at every DPI.
fn manuscript(ui: &mut Ui, ink: Ink) {
    let compact = ui.ctx().content_rect().height() <= 600.;
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 101. } else { 148. }),
        Sense::hover(),
    );
    let c = rect.center();
    let p = ui.painter();
    let pt = |x, y| c + vec2(x, y);
    let stroke = Stroke::new(1.5, ink.accent);
    for (y, end) in [(-13., 3.), (-4., -4.), (5., -11.)] {
        p.line_segment([pt(-27., y), pt(end, y)], stroke);
    }
    let poly = |points: &[(f32, f32)], color: Color32| {
        p.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    poly(
        &[(-4., 7.), (-1., -1.), (20., -22.), (25., -17.), (4., 4.)],
        ink.accent,
    );
    poly(
        &[(22., -24.), (25., -27.), (30., -22.), (27., -19.)],
        ink.rose,
    );
    p.circle_filled(pt(-5., 9.), 1.65, ink.rose);
    for j in 0..4 {
        let y = 18. + 3.25 * j as f32;
        let w = 76. - 12. * j as f32;
        p.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [pt(-w, y), pt(-12., y - 6.), pt(12., y + 7.), pt(w, y)],
            false,
            Color32::TRANSPARENT,
            Stroke::new(
                1.,
                ink.accent
                    .lerp_to_gamma(ink.rose, 0.25 * j as f32)
                    .gamma_multiply(0.6 - 0.09 * j as f32),
            ),
        ));
    }
    for (offset, r) in [(vec2(-52., -17.), 2.2), (vec2(45., -5.), 3.)] {
        let at = c + offset;
        for v in [vec2(r, 0.), vec2(0., r)] {
            p.line_segment([at - v, at + v], Stroke::new(1., ink.rose));
        }
    }
}
