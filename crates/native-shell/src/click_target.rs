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
        let Some(&Event::PointerMoved(last)) = events.last() else {
            return;
        };
        // Split off only a trailing hover. Keep all motion preceding the
        // release in this batch, so the final drag position is preserved.
        let Some(up) = events
            .iter()
            .rposition(|e| !matches!(e, Event::PointerMoved(_)))
        else {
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
        if last == pos {
            return;
        }
        let held = events[..up]
            .iter()
            .rev()
            .find(|e| !matches!(e, Event::PointerMoved(_)));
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
            events.truncate(up + 1);
            self.after = Some(last);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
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
    #[test]
    fn a_following_hover_cannot_activate_the_neighbour_instead_of_the_pressed_control() {
        let ctx = egui::Context::default();
        let mut target = ClickTarget::default();
        let mut run = |events| {
            let mut raw = RawInput {
                events,
                ..Default::default()
            };
            target.prepare(&ctx, &mut raw);
            let mut hits = Vec::new();
            let mut out = ctx.run_ui(raw, |ui| {
                hits.clear();
                for label in ["First", "Next"] {
                    let r = ui.add_sized([120., 35.], egui::Button::new(label));
                    hits.push((r.rect.center(), r.clicked(), r.hovered()));
                }
            });
            out.textures_delta.clear();
            hits
        };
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
            vec![
                button(a, true),
                button(a, false),
                Event::PointerMoved(b),
                Event::PointerGone,
            ],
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
