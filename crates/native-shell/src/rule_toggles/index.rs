use super::Section;
use crate::settings_ui::Ink;
use eframe::egui::{Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

pub(super) fn caption(section: Section, english: bool) -> &'static str {
    let (zh, en) = match section {
        Section::Events => ("选择想听的消息类型", "Choose which messages to read"),
        Section::Templates => (
            "修改每种消息的播报文案",
            "Edit the wording for each message type",
        ),
        Section::Group => (
            "同一观众送相同礼物，合成一句",
            "Group matching gifts from one viewer",
        ),
        Section::Sounds => (
            "弹幕里出现指定词时播放音效",
            "Play a sound for a word in chat",
        ),
        Section::Sample => (
            "用示例消息查看实际文案",
            "See how sample messages will read",
        ),
    };
    if english { en } else { zh }
}

pub(super) fn mark(p: &Painter, c: Pos2, section: Section, ink: Ink) {
    let at = |x, y| c + vec2(x, y);
    let s = Stroke::new(1.4, ink.accent);
    let r = Stroke::new(1.4, ink.rose);
    let line = |x, y, u, v| p.line_segment([at(x, y), at(u, v)], s);
    match section {
        Section::Events => {
            for (y, w) in [(-6., 9.), (0., 6.), (6., 2.)] {
                line(-w, y, w, y);
            }
            p.circle_filled(at(9., 0.), 1.4, ink.rose);
        }
        Section::Templates => {
            p.add(Shape::line(
                vec![
                    at(-6., 2.),
                    at(4., -8.),
                    at(8., -4.),
                    at(-2., 6.),
                    at(-7., 7.),
                    at(-6., 2.),
                ],
                s,
            ));
            line(1., -5., 5., -1.);
            p.line_segment([at(1., 8.), at(9., 8.)], r);
        }
        Section::Sounds => {
            p.add(Shape::line(
                vec![at(-4., 4.), at(-4., -6.), at(7., -9.), at(7., 2.)],
                s,
            ));
            line(-4., -2., 7., -5.);
            p.circle_filled(at(-6.5, 5.), 3., ink.rose);
            p.circle_filled(at(4.5, 3.), 3., ink.accent);
        }
        Section::Group => {
            p.rect_stroke(
                Rect::from_min_max(at(-8., -1.), at(8., 9.)),
                1.7,
                s,
                StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(at(-9.5, -5.), at(9.5, -1.)),
                1.3,
                s,
                StrokeKind::Middle,
            );
            p.line_segment([at(0., -5.), at(0., 9.)], r);
            for sign in [-1., 1.] {
                p.add(Shape::line(
                    vec![
                        at(0., -5.),
                        at(3. * sign, -9.),
                        at(5.5 * sign, -9.),
                        at(6. * sign, -6.5),
                        at(4. * sign, -5.),
                    ],
                    r,
                ));
            }
        }
        Section::Sample => {
            p.add(Shape::closed_line(
                (0..32)
                    .map(|i| {
                        let x = std::f32::consts::TAU * i as f32 / 32.;
                        at(10. * x.cos(), 6.4 * x.sin() * (1. - 0.32 * x.cos().abs()))
                    })
                    .collect(),
                s,
            ));
            p.circle_stroke(c, 2.8, r);
        }
    }
}
