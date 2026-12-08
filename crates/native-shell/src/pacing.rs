use std::time::Duration;

/// Winit/egui draw on demand. Only schedule another frame for a visible
/// animation. Losing focus, minimizing, reduced-motion and static frames must
/// not create an app-driven polling/repaint loop.
pub fn next_frame(
    focused: bool,
    minimized: bool,
    reduced: bool,
    animating: bool,
) -> Option<Duration> {
    (focused && !minimized && !reduced && animating).then(|| Duration::from_millis(33))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_only_visible_animation() {
        for focus in [false, true] {
            for min in [false, true] {
                for reduced in [false, true] {
                    for anim in [false, true] {
                        assert_eq!(
                            next_frame(focus, min, reduced, anim).is_some(),
                            focus && !min && !reduced && anim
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
            focused: bool,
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
                state.focused,
                state.minimized,
                state.reduced,
                state.animating,
            );
            // The current caller collapses focus/minimize into `active` before
            // passing it along. Keep that host input shape in the replay, too.
            let active = state.focused && !state.minimized;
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
            focused: true,
            ..State::default()
        };
        let active = State {
            animating: true,
            ..idle
        };
        let inactive = State {
            focused: false,
            ..active
        };
        // Focus and minimized can coexist for one OS-state update; minimized
        // wins even if the focus field still contains its former value.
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
        play(10, Wake::Event(idle), false, None, "focus while static");
        play(
            20,
            Wake::Event(active),
            true,
            Some(53),
            "start visible animation",
        );
        play(42, Wake::Event(inactive), false, Some(53), "lose focus");
        play(
            53,
            Wake::Timer,
            false,
            None,
            "drain pending focus-loss frame",
        );
        play(
            70,
            Wake::Event(active),
            true,
            Some(103),
            "refocus during animation",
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
            "minimize with stale focus",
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
