//! Paid messages use the same canvas units in the editor and the capture
//! viewport. Only the newest ticket is expanded. The previous three retain
//! their own tier, clock and privacy state without retaining arbitrary history.
use super::{face, light_words, spine};
use crate::fonts::{BOLD, DISPLAY, NUMERAL};
use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};
use serde_json::Value;

pub(super) const LIMIT: usize = 4;

#[derive(Clone, Debug)]
pub(super) struct Ticket {
    start: i64,
    pub name: String,
    message: String,
    price: u32,
    duration: i64,
    demo_ms: i64,
    pub progress: Option<f32>,
}

impl Ticket {
    pub fn new(start: i64, name: &str, message: &str, item: &Value) -> Self {
        let price = item["price"].as_f64().unwrap_or_default().round() as u32;
        Self {
            start,
            name: name.to_owned(),
            message: message.to_owned(),
            price,
            duration: spine::ticket_duration(price as f64),
            demo_ms: item["demo_read_ms"]
                .as_i64()
                .unwrap_or_default()
                .clamp(0, 60_000),
            progress: None,
        }
    }

    #[cfg(test)]
    pub fn headline(&self) -> (i64, String, String) {
        (self.start, self.name.clone(), self.message.clone())
    }

    fn palette(&self) -> (Color32, Color32) {
        let rgb = Color32::from_rgb;
        let tinted = |r, g, b| Color32::from_rgba_unmultiplied(r, g, b, 243);
        match self.price {
            1000.. => (rgb(255, 154, 138), tinted(50, 25, 28)),
            500.. => (rgb(244, 179, 200), tinted(48, 24, 34)),
            50.. => (rgb(235, 203, 147), tinted(42, 32, 22)),
            _ => (rgb(188, 208, 245), tinted(26, 32, 48)),
        }
    }

    pub fn next_frame_ms(&self, motion: bool, full: bool, wall: i64) -> Option<u64> {
        let elapsed = self.time(wall)?;
        let remaining = self.duration - elapsed;
        if (motion && (full && elapsed < 900 || remaining <= 600))
            || full && (900..900 + self.demo_ms).contains(&elapsed)
        {
            return Some(0);
        }
        // The web source uses a four-decimal remaining-time track.
        let step = (self.duration / 10_000).max(1);
        let mut next = (step - elapsed.rem_euclid(step)).min(remaining);
        if motion {
            next = next.min(remaining - 600);
        }
        if full && self.demo_ms > 0 && elapsed < 900 {
            next = next.min(900 - elapsed);
        }
        Some(next as u64)
    }

    fn time(&self, wall: i64) -> Option<i64> {
        let elapsed = wall.saturating_sub(self.start);
        (0..self.duration).contains(&elapsed).then_some(elapsed)
    }
}

fn star(p: &Painter, center: Pos2, r: f32, color: Color32) {
    for arm in 0..4 {
        let dir = egui::Vec2::angled(arm as f32 * std::f32::consts::FRAC_PI_2);
        let wing = dir.rot90() * (r * 0.23);
        p.add(egui::Shape::convex_polygon(
            vec![center - wing, center + dir * r, center + wing],
            color,
            Stroke::NONE,
        ));
    }
}

fn footer(p: &Painter, ticket: &Ticket, rect: Rect, scale: f32, left: f32, small: bool) {
    let ink = ticket.palette().0;
    let mid = rect.center().y;
    let margin = if small { 18. } else { 42. } * scale;
    let price = p.text(
        rect.right_center() - vec2(margin, 0.),
        Align2::RIGHT_CENTER,
        format!("¥{}", ticket.price),
        face(if small { 23. } else { 34. } * scale, NUMERAL),
        ink,
    );
    let edge = rect.left() + margin;
    let start = if small {
        star(p, pos2(edge + 4. * scale, mid), 7. * scale, ink);
        let mut job = egui::text::LayoutJob::simple_singleline(
            ticket.message.replace(['\n', '\r'], " "),
            face(17. * scale, DISPLAY),
            ink,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(250. * scale);
        let words = p.layout_job(job);
        let bound = Align2::LEFT_CENTER.anchor_size(pos2(edge + 21. * scale, mid), words.size());
        p.galley(bound.min, words, ink);
        bound.right()
    } else {
        p.text(
            pos2(edge, mid),
            Align2::LEFT_CENTER,
            "S U P E R   C H A T",
            face(14. * scale, NUMERAL),
            ink,
        )
        .right()
    };
    let l = start + 16. * scale;
    let r = price.left() - 16. * scale;
    if r > l {
        p.hline(
            l..=r,
            mid,
            Stroke::new(1.5 * scale, ink.gamma_multiply(0.26)),
        );
        p.hline(l..=l + (r - l) * left, mid, Stroke::new(1.5 * scale, ink));
    }
}

pub(super) fn paint(
    p: &Painter,
    tickets: &[Ticket],
    stage: Rect,
    block: Rect,
    u: f32,
    motion: bool,
) {
    if tickets.is_empty() {
        return;
    }
    let wall = chrono::Utc::now().timestamp_millis();
    let mut center = stage.center().x;
    let mut top = stage.top() + 68. * u;
    let half = 310. * u;
    // Keep the ticket clear of a corner-aligned mast without letting a custom
    // offset push the ticket off the opposite side of the capture.
    if block.top() < top + 250. * u && block.width() + 2. * half + 64. * u < stage.width() {
        center = if block.center().x < center {
            center.max(block.right() + half + 18. * u)
        } else {
            center.min(block.left() - half - 18. * u)
        };
    }
    center = center.clamp(
        stage.left() + half + 16. * u,
        stage.right() - half - 16. * u,
    );
    let mut full = true;
    for ticket in tickets.iter().rev() {
        let Some(elapsed) = ticket.time(wall) else {
            continue;
        };
        let remaining = ticket.duration - elapsed;
        let fade = if motion {
            (remaining as f32 / 600.).min(1.)
        } else {
            1.
        };
        let intro = if full && motion {
            1. - (1. - (elapsed as f32 / 900.).min(1.)).powi(3)
        } else {
            1.
        };
        let mut p = p.clone();
        p.multiply_opacity(intro * fade);
        let (ink, paper) = ticket.palette();
        let left = remaining as f32 / ticket.duration as f32;
        let demo = full && ticket.demo_ms > 0 && elapsed < ticket.demo_ms + 900;
        if !full {
            let rect = Rect::from_center_size(pos2(center, top + 19. * u), vec2(500., 38.) * u);
            p.rect_filled(rect, 19. * u, paper);
            p.rect_stroke(
                rect,
                19. * u,
                Stroke::new(u, ink.gamma_multiply(0.4)),
                egui::StrokeKind::Inside,
            );
            footer(&p, ticket, rect, u, left, true);
            top = rect.bottom() + 10. * u;
            continue;
        }
        full = false;
        top -= (18. * (1. - intro) + 10. * (1. - fade)) * u;
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = 536. * u;
        job.halign = egui::Align::Center;
        job.append(
            &ticket.message,
            0.,
            egui::TextFormat {
                font_id: face(26. * u, BOLD),
                line_height: Some(41.6 * u),
                extra_letter_spacing: 1.3 * u,
                color: ink,
                ..Default::default()
            },
        );
        let text = p.layout_job(job);
        let pos = pos2(
            center - text.rect.center().x,
            top + 71. * u - text.rect.top(),
        );
        let perforation = top + 93. * u + text.size().y;
        let rect = Rect::from_min_max(
            pos2(center - half, top),
            pos2(center + half, perforation + 54. * u),
        );
        for i in (1..=6).rev() {
            let spread = i as f32 * u * 3.;
            p.rect_filled(
                rect.translate(vec2(0., 12. * u)).expand(spread),
                22. * u + spread,
                Color32::from_black_alpha(17),
            );
        }
        p.rect_filled(rect, 22. * u, paper);
        p.rect_stroke(
            rect,
            22. * u,
            Stroke::new(1.5 * u, ink.gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
        for sign in [-1., 1.] {
            let x = center + sign * (half - 40. * u);
            let c = pos2(x, top + 32. * u);
            star(&p, c, 5.5 * u, ink);
            p.line_segment(
                [c - vec2(12. * sign, 0.) * u, c - vec2(84. * sign, 0.) * u],
                Stroke::new(u, ink.gamma_multiply(0.36)),
            );
        }
        let seal = pos2(center, top);
        p.circle_filled(seal, 26. * u, paper);
        p.circle_stroke(seal, 26. * u, Stroke::new(1.5 * u, ink));
        p.circle_filled(seal, 21. * u, ink);
        star(&p, seal, 14. * u, paper);
        let mut name = egui::text::LayoutJob::simple_singleline(
            ticket.name.clone(),
            face(16. * u, DISPLAY),
            ink,
        );
        name.wrap = egui::text::TextWrapping::truncate_at_width(360. * u);
        let name = p.layout_job(name);
        p.galley(pos2(center - name.size().x * 0.5, top + 40. * u), name, ink);
        let progress = ticket
            .progress
            .or_else(|| demo.then(|| (elapsed - 900).max(0) as f32 / ticket.demo_ms as f32));
        if let Some(progress) = progress {
            p.galley_with_override_text_color(pos, text.clone(), ink.gamma_multiply(0.45));
            light_words(&p, pos, text, Color32::from_rgb(255, 250, 240), progress);
        } else {
            p.galley(pos, text, ink);
        }
        p.extend(egui::Shape::dashed_line(
            &[
                pos2(rect.left() + 16. * u, perforation),
                pos2(rect.right() - 16. * u, perforation),
            ],
            Stroke::new(1.5 * u, ink.gamma_multiply(0.4)),
            6. * u,
            6. * u,
        ));
        footer(
            &p,
            ticket,
            Rect::from_min_max(pos2(rect.left(), perforation), rect.max),
            u,
            left,
            false,
        );
        top = rect.bottom() + 12. * u;
    }
}
