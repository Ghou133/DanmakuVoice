//! Request the next animated frame on the compositing clock without
//! blocking the event thread. A new message can always wake it earlier.
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub(super) struct Cadence {
    next: Option<Instant>,
    refresh: Option<(Instant, Duration)>,
}

impl Cadence {
    /// True only after sampling a usable display clock. A failed mode
    /// change makes the renderer fall back to its original swap interval.
    pub fn clocked(&self) -> bool {
        self.refresh.is_some_and(|(_, period)| !period.is_zero())
    }

    pub fn until(
        &mut self,
        now: Instant,
        delay: Duration,
        animation: bool,
        read: impl FnOnce() -> Option<Duration>,
    ) -> Instant {
        if !animation {
            self.next = None;
            return now + delay;
        }
        // Display changes are rare. Poll only during active animation, never
        // while waiting for a new message or the next clock / expiry event.
        let period = match self.refresh {
            Some((checked, period)) if now.duration_since(checked) < Duration::from_secs(1) => {
                period
            }
            _ => {
                let period = read().unwrap_or_default();
                self.refresh = Some((now, period));
                period
            }
        };
        if period.is_zero() || delay >= period {
            self.next = None;
            return now + delay;
        }
        // Keep the original phase across timer jitter and intervening data.
        // Do not render a burst of intermediate frames after a late resume.
        let tick = match self.next {
            Some(due) if due > now => due,
            Some(due) if due + period > now => due + period,
            _ => now + period,
        };
        self.next = Some(tick);
        tick
    }
}

pub(super) fn refresh_period(numerator: u32, denominator: u32) -> Option<Duration> {
    if denominator == 0 || numerator == 0 {
        return None;
    }
    let duration = Duration::from_secs_f64(denominator as f64 / numerator as f64);
    // Ignore an unavailable or malformed report, e.g. a placeholder 1 Hz.
    (duration <= Duration::from_millis(100) && !duration.is_zero()).then_some(duration)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_is_the_actual_rational_rate_and_not_a_fixed_limit() {
        assert_eq!(refresh_period(0, 1), None);
        assert_eq!(refresh_period(1, 0), None);
        assert_eq!(refresh_period(1, 1), None);
        assert_eq!(
            refresh_period(60_000, 1_001),
            Some(Duration::from_nanos(16_683_333))
        );
        assert_eq!(
            refresh_period(144, 1),
            Some(Duration::from_nanos(6_944_444))
        );
    }

    #[test]
    fn animation_can_be_interrupted_without_postponing_an_existing_tick() {
        let mut clock = Cadence::default();
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert!(!clock.clocked());
        assert_eq!(clock.until(t, ms(0), true, || Some(ms(8))), t + ms(8));
        assert!(clock.clocked());
        assert_eq!(clock.until(t + ms(3), ms(0), true, || panic!()), t + ms(8));
        assert_eq!(clock.until(t + ms(9), ms(0), true, || panic!()), t + ms(16));
        assert_eq!(
            clock.until(t + ms(252), ms(0), true, || panic!()),
            t + ms(260)
        );
        assert_eq!(
            clock.until(t + ms(253), ms(2), false, || panic!()),
            t + ms(255)
        );
        assert_eq!(
            clock.until(t + ms(255), ms(13000), false, || panic!()),
            t + ms(13255)
        );
        assert_eq!(
            clock.until(t + ms(14100), ms(0), true, || Some(ms(5))),
            t + ms(14105)
        );
        assert_eq!(
            clock.until(t + ms(14101), ms(10), true, || panic!()),
            t + ms(14111)
        );
        assert_eq!(
            clock.until(t + ms(16000), ms(0), true, || None),
            t + ms(16000)
        );
        assert!(!clock.clocked());
        assert_eq!(
            clock.until(t + ms(17100), ms(0), true, || Some(ms(7))),
            t + ms(17107)
        );
        assert!(clock.clocked());
    }
}
