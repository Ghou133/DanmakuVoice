//! A button release and the subsequent hover can arrive together at
//! 60 Hz. egui 0.36 hit-tests the whole input batch at one position.
//! A later mouse move (including WM_MOUSEMOVE on capture release) must not
//! redirect a click or change the last value of a dragged control.
use eframe::egui::{self, Event, PointerButton, Pos2, RawInput};

#[derive(Default)]
pub(crate) struct ClickTarget {
    after: Option<Pos2>,
}

impl ClickTarget {
    pub(crate) fn prepare(&mut self, ctx: &egui::Context, input: &mut RawInput) {
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        if !input.focused {
            self.after = None;
            return;
        }
        let events = &mut input.events;
        if let Some(after) = self.after.take()
            && !events.iter().any(|e| {
                matches!(
                    e,
                    Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. }
                )
            })
        {
            events.insert(0, Event::PointerMoved(after));
        }
        // A leave clears egui's hover, but not its hit-test position. Include
        // the entire trailing hover sequence, even if it ends in a leave.
        let Some(up) = events.iter().rposition(|e| {
            !matches!(
                e,
                Event::PointerMoved(_) | Event::PointerGone | Event::MouseMoved(_)
            )
        }) else {
            return;
        };
        let Event::PointerButton {
            button: PointerButton::Primary,
            pressed: false,
            pos,
            ..
        } = events[up]
        else {
            return;
        };
        let tail = &events[up + 1..];
        let mut moved = None;
        let mut left = false;
        for event in tail {
            match event {
                Event::PointerMoved(p) => {
                    moved = Some(*p);
                    left = false;
                }
                Event::PointerGone => left = true,
                _ => {}
            }
        }
        if moved.is_none_or(|last| last == pos) {
            return;
        }
        let held = events[..up]
            .iter()
            .rev()
            .find(|e| !matches!(e, Event::PointerMoved(_) | Event::MouseMoved(_)));
        let completing = match held {
            Some(Event::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                pos: down,
                ..
            }) => down.distance(pos) <= ctx.options(|o| o.input_options.max_click_dist),
            // A press on a previous frame can be a slow click or a drag.
            // Never infer a new gesture from an orphaned button-up.
            None => ctx.input(|i| i.pointer.primary_down()),
            _ => false,
        };
        if completing {
            // Only remove positions after release. Keep previous drag movement,
            // raw deltas and the actual leave. A later re-entry is a new hover.
            events
                .extract_if(up + 1.., |e| matches!(e, Event::PointerMoved(_)))
                .for_each(drop);
            if !left {
                self.after = moved;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }
    fn buttons(
        ctx: &egui::Context,
        target: &mut ClickTarget,
        events: Vec<Event>,
    ) -> Vec<(Pos2, bool, bool)> {
        let mut raw = RawInput {
            events,
            ..Default::default()
        };
        target.prepare(ctx, &mut raw);
        let mut hits = Vec::new();
        ctx.run_ui(raw, |ui| {
            hits.clear();
            for label in ["Room", "Voice"] {
                let r = ui.add_sized([120., 35.], egui::Button::new(label));
                hits.push((r.rect.center(), r.clicked(), r.hovered()));
            }
        })
        .textures_delta
        .clear();
        hits
    }
    #[test]
    fn a_following_hover_cannot_activate_the_neighbour_instead_of_the_pressed_control() {
        let ctx = egui::Context::default();
        let mut target = ClickTarget::default();
        let mut run = |events| buttons(&ctx, &mut target, events);
        let hits = run(vec![]);
        let (a, b) = (hits[0].0, hits[1].0);
        let click = run(vec![
            Event::PointerMoved(a),
            button(a, true),
            button(a, false),
            Event::PointerMoved(b),
        ]);
        assert!(click[0].1 && !click[1].1);
        let hover = run(vec![]);
        assert!(!hover[0].1 && !hover[1].1 && hover[1].2);
    }
    #[test]
    fn leaving_after_a_quick_click_does_not_send_it_to_another_control() {
        let ctx = egui::Context::default();
        let mut target = ClickTarget::default();
        let mut draw = |events| buttons(&ctx, &mut target, events);
        let hits = draw(vec![]);
        let (room, other) = (hits[0].0, hits[1].0);
        let hits = draw(vec![
            Event::PointerMoved(room),
            button(room, true),
            button(room, false),
            Event::PointerMoved(other),
            Event::PointerGone,
        ]);
        assert!(
            hits[0].1 && !hits[1].1,
            "a leave redirected the click: {hits:?}"
        );
        assert_eq!(ctx.pointer_hover_pos(), None);
        let next = draw(vec![]);
        assert!(
            next.iter()
                .all(|&(_, clicked, hovered)| !clicked && !hovered)
        );
        assert_eq!(ctx.pointer_hover_pos(), None);
    }
    #[test]
    fn leave_and_reentry_keep_raw_deltas_and_only_replay_the_final_hover() {
        let ctx = egui::Context::default();
        let mut target = ClickTarget::default();
        let a = egui::pos2(20., 20.);
        let b = egui::pos2(130., 45.);
        let c = egui::pos2(145., 15.);
        let delta = Event::MouseMoved(egui::vec2(1., -1.));
        let mut raw = RawInput {
            events: vec![
                button(a, true),
                delta.clone(),
                button(a, false),
                Event::PointerMoved(b),
                Event::PointerGone,
                Event::PointerMoved(c),
                delta.clone(),
            ],
            ..Default::default()
        };
        target.prepare(&ctx, &mut raw);
        assert_eq!(
            raw.events,
            vec![
                button(a, true),
                delta.clone(),
                button(a, false),
                Event::PointerGone,
                delta
            ]
        );
        let mut next = RawInput::default();
        target.prepare(&ctx, &mut next);
        assert_eq!(next.events, vec![Event::PointerMoved(c)]);
        assert!(target.after.is_none());
    }
    #[test]
    fn preserve_single_batch_drags_pointer_leave_and_unmatched_releases() {
        let ctx = egui::Context::default();
        let mut target = ClickTarget::default();
        let a = egui::pos2(10., 20.);
        let b = egui::pos2(420., 230.);
        for seq in [
            vec![
                button(a, true),
                Event::PointerMoved(b),
                button(b, false),
                Event::PointerMoved(a),
            ],
            vec![button(a, true), button(a, false), Event::PointerGone],
            vec![button(a, false), Event::PointerMoved(b), Event::PointerGone],
            vec![button(a, false), Event::PointerMoved(b)],
        ] {
            let mut raw = RawInput {
                events: seq.clone(),
                ..Default::default()
            };
            target.prepare(&ctx, &mut raw);
            assert_eq!(raw.events, seq);
            assert!(target.after.is_none());
        }
    }
}
