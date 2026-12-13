use eframe::egui;
use std::time::Duration;

/// Timers fire *at* a discrete boundary (commit, expiry, clock tick). egui
/// 0.36 normally subtracts one predicted frame from every delay. An early
/// frame can't do any work here and would keep re-arming a zero-delay timer.
/// Leave continuous animations and immediate input invalidations alone.
pub fn deadline(ctx: &egui::Context, after: Duration) {
    if after.is_zero() {
        ctx.request_repaint();
    } else {
        let lead = ctx.input(|i| Duration::try_from_secs_f32(i.predicted_dt).unwrap_or_default());
        ctx.request_repaint_after(after.saturating_add(lead));
    }
}

/// TextEdit owns its caret timer. Restrict the compensation to just this
/// editor so surrounding animations still get the predicted frame interval.
/// Keep egui in charge of cursor shape, selection, IME and blink phase.
pub fn show_text(ui: &mut egui::Ui, edit: egui::TextEdit<'_>) -> egui::text_edit::TextEditOutput {
    let predicted = ui.input_mut(|input| std::mem::take(&mut input.predicted_dt));
    let output = edit.show(ui);
    ui.input_mut(|input| input.predicted_dt = predicted);
    output
}

pub fn text<'a>(edit: egui::TextEdit<'a>) -> impl egui::Widget + 'a {
    move |ui: &mut egui::Ui| show_text(ui, edit).response.response
}

/// Fresh data can be drawn completely in one pass. egui 0.36 gives zero
/// delay requests a second pass for widgets whose geometry must settle.
/// Its shortest positive delay is due immediately after the predicted
/// frame time is subtracted, without scheduling that extra settling pass.
/// Never use this for input, widget layout, timers or animation clocks.
pub fn data_ready(ctx: &eframe::egui::Context, viewport: eframe::egui::ViewportId) {
    ctx.request_repaint_after_for(Duration::from_nanos(1), viewport);
}

// egui 0.36 subtracts one predicted 60 Hz frame before scheduling.
// This leaves ~16.3 ms between animation turns on the native integration.
// Avoid the extra immediate pass and uncapped repaint loop while input
// and worker notifications can still invalidate a frame immediately.
const ANIMATION_DELAY: Duration = Duration::from_millis(33);

pub fn animate(ctx: &egui::Context) {
    ctx.request_repaint_after(ANIMATION_DELAY);
}

/// Winit/egui draw on demand. Only schedule another frame for a visible
/// animation. A visible, unfocused lake still animates. An obscured lake,
/// minimization, reduced motion and static frames do not arm this clock.
pub fn next_frame(
    exposed: bool,
    minimized: bool,
    reduced: bool,
    animating: bool,
) -> Option<Duration> {
    (exposed && !minimized && !reduced && animating).then_some(ANIMATION_DELAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_animation_clocks_do_not_rearm_an_immediate_frame() {
        let ctx = egui::Context::default();
        for _ in 0..4 {
            ctx.run_ui(Default::default(), |_| {})
                .textures_delta
                .clear();
        }
        let mut out = ctx.run_ui(Default::default(), |ui| {
            animate(ui.ctx());
            animate(ui.ctx());
            ui.ctx()
                .request_repaint_after(next_frame(true, false, false, true).unwrap());
        });
        out.textures_delta.clear();
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            (Duration::from_millis(16)..Duration::from_millis(17)).contains(&delay),
            "{delay:?}"
        );
    }

    #[test]
    fn caret_and_save_do_not_spin_or_retime_surrounding_motion() {
        let ctx = egui::Context::default();
        let mut edit = String::from("10");
        let mut frame = |time: f64, motion: bool, save: Option<u64>| {
            let input = egui::RawInput {
                time: Some(time),
                predicted_dt: 0.016,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let id = ui.make_persistent_id("amount");
                ui.memory_mut(|m| m.request_focus(id));
                let r = ui.add(text(egui::TextEdit::singleline(&mut edit).id(id)));
                assert!(r.has_focus());
                assert_eq!(ui.input(|i| i.predicted_dt), 0.016);
                if let Some(ms) = save {
                    deadline(ui.ctx(), Duration::from_millis(ms));
                }
                if motion {
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                }
            });
            output.textures_delta.clear();
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..5 {
            frame(0., false, None);
        }
        for (now, expected) in [(0.25, 250), (0.495, 5), (0.5, 500), (0.996, 4)] {
            let actual = frame(now, false, None);
            assert!(
                actual.abs_diff(Duration::from_millis(expected)) < Duration::from_micros(1),
                "{now}: {actual:?}"
            );
        }
        assert_eq!(frame(1.1, false, Some(6)), Duration::from_millis(6));
        assert_eq!(
            frame(1.2, true, Some(100)),
            Duration::from_millis(33) - Duration::from_secs_f32(0.016)
        );
    }

    #[test]
    fn data_wakes_now_once_and_preserves_animation_requests() {
        use eframe::egui::{Context, ViewportId};
        let ctx = Context::default();
        let run = |animate| {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                if animate {
                    ui.ctx().request_repaint();
                }
            });
            frame.textures_delta.clear();
            frame.viewport_output[&ViewportId::ROOT].repaint_delay
        };
        for _ in 0..3 {
            run(false);
        }
        let due = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = due.clone();
        ctx.set_request_repaint_callback(move |request| {
            observed
                .lock()
                .unwrap()
                .push((request.viewport_id, request.delay));
        });
        for _ in 0..10 {
            data_ready(&ctx, ViewportId::ROOT);
        }
        assert_eq!(*due.lock().unwrap(), [(ViewportId::ROOT, Duration::ZERO)]);
        assert_eq!(run(false), Duration::MAX);
        data_ready(&ctx, ViewportId::ROOT);
        assert_eq!(run(true), Duration::ZERO);
        assert_eq!(run(false), Duration::ZERO);
        assert_eq!(run(false), Duration::MAX);
    }
    #[test]
    fn wake_only_visible_animation() {
        for exposed in [false, true] {
            for min in [false, true] {
                for reduced in [false, true] {
                    for anim in [false, true] {
                        assert_eq!(
                            next_frame(exposed, min, reduced, anim).is_some(),
                            exposed && !min && !reduced && anim
                        );
                    }
                }
            }
        }
    }

    /// Replay only app-driven decorative wakeups with a logical clock.
    /// A previously requested frame cannot be unscheduled by returning None;
    /// it may be delivered once, but gated frames must never arm a new timer.
    #[test]
    fn logical_timer_drains_and_rearms_across_visibility_and_accessibility_transitions() {
        #[derive(Clone, Copy, Debug, Default)]
        struct State {
            exposed: bool,
            minimized: bool,
            reduced: bool,
            animating: bool,
        }

        enum Wake {
            Event(State),
            Timer,
        }

        let mut state = State::default();
        let mut pending = None;
        let mut last_time = 0;
        let mut play = |ms: u64, wake, schedules: bool, expected_pending, reason| {
            assert!(ms >= last_time, "{reason}: timeline moved backwards");
            last_time = ms;
            match wake {
                Wake::Event(new_state) => {
                    assert!(
                        pending.is_none_or(|deadline| deadline > ms),
                        "{reason}: replay skipped a pending wake"
                    );
                    state = new_state;
                }
                Wake::Timer => {
                    assert_eq!(pending.take(), Some(ms), "{reason}: unexpected timer");
                }
            }
            let delay = next_frame(
                state.exposed,
                state.minimized,
                state.reduced,
                state.animating,
            );
            // The current caller collapses exposure/minimize into `active` before
            // passing it along. Keep that host input shape in the replay, too.
            let active = state.exposed && !state.minimized;
            assert_eq!(
                next_frame(active, false, state.reduced, state.animating),
                delay,
                "{reason}: host's active projection differs for {state:?}"
            );
            assert_eq!(
                delay,
                schedules.then_some(Duration::from_millis(33)),
                "{reason}: wrong render delay"
            );
            if delay.is_some() {
                let requested = ms + 33;
                pending = Some(pending.map_or(requested, |old| old.min(requested)));
            }
            assert_eq!(pending, expected_pending, "{reason}: wrong pending wake");
        };

        let idle = State {
            exposed: true,
            ..State::default()
        };
        let active = State {
            animating: true,
            ..idle
        };
        let inactive = State {
            exposed: false,
            ..active
        };
        // An old visibility event and minimization can coexist for one OS-state update; minimized
        // wins even if the exposure field still contains its former value.
        let minimized = State {
            minimized: true,
            ..active
        };
        let reduced = State {
            reduced: true,
            ..active
        };

        play(
            0,
            Wake::Event(State::default()),
            false,
            None,
            "initial background idle",
        );
        play(10, Wake::Event(idle), false, None, "expose a static page");
        play(
            20,
            Wake::Event(active),
            true,
            Some(53),
            "start visible animation",
        );
        play(42, Wake::Event(inactive), false, Some(53), "fully covered");
        play(
            53,
            Wake::Timer,
            false,
            None,
            "drain the final covered frame",
        );
        play(
            70,
            Wake::Event(active),
            true,
            Some(103),
            "uncover without focus during animation",
        );
        play(
            103,
            Wake::Timer,
            true,
            Some(136),
            "continue visible animation",
        );
        play(
            116,
            Wake::Event(minimized),
            false,
            Some(136),
            "minimize with stale visibility",
        );
        play(
            136,
            Wake::Timer,
            false,
            None,
            "drain pending minimized frame",
        );
        play(
            153,
            Wake::Event(active),
            true,
            Some(186),
            "restore during animation",
        );
        play(
            170,
            Wake::Event(reduced),
            false,
            Some(186),
            "reduce motion during animation",
        );
        play(
            186,
            Wake::Timer,
            false,
            None,
            "drain pending reduced-motion frame",
        );
        play(
            193,
            Wake::Event(reduced),
            false,
            None,
            "unrelated invalidation under reduced motion",
        );
        play(
            211,
            Wake::Event(active),
            true,
            Some(244),
            "allow motion again while animation is live",
        );
        play(230, Wake::Event(idle), false, Some(244), "animation ends");
        play(244, Wake::Timer, false, None, "drain final animation frame");
        play(
            999,
            Wake::Event(idle),
            false,
            None,
            "unrelated invalidation during static idle",
        );
    }
}
