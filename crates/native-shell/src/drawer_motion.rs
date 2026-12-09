//! Settings-only timelines from lake-redesign-settings.css. The legacy dialog finishes an
//! interrupted close before starting a fresh entrance from the hidden pose.
use super::drawer::Page;

#[derive(Default, Clone, Copy)]
pub(super) struct Pose {
    pub sheet: f32,
    pub scrim: f32,
    pub page_x: f32,
    pub page_alpha: f32,
}

#[derive(Default)]
pub(super) struct Motion {
    open: bool,
    start: Option<f64>,
    page: Option<(Page, u8)>,
    page_start: f64,
    direction: f32,
}

fn progress(now: f64, start: f64, duration: f64) -> f32 {
    ((now - start) / duration).clamp(0., 1.) as f32
}

// CSS cubic-bezier specifies time on the x axis.
pub(super) fn ease(x: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    if x == 0. || x == 1. {
        return x;
    }
    let cubic = |t: f32, a, b| {
        let s = 1. - t;
        3. * s * t * (s * a + t * b) + t * t * t
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let t = (lo + hi) * 0.5;
        if cubic(t, a.0, b.0) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    cubic((lo + hi) * 0.5, a.1, b.1)
}

impl Motion {
    pub fn blocks_lake(&self, now: f64) -> bool {
        self.open || self.sheet(now).sheet > 0.
    }

    fn sheet(&self, now: f64) -> Pose {
        let t = self.start.map_or(1., |start| {
            progress(now, start, if self.open { 0.300 } else { 0.220 })
        });
        let sheet = if self.open {
            ease(t, (0.2, 0.8), (0.2, 1.))
        } else {
            ease(t, (0.4, 0.), (1., 1.))
        };
        let amount = |p| if self.open { p } else { 1. - p };
        Pose {
            sheet: amount(sheet),
            scrim: amount(ease(t, (0.25, 0.1), (0.25, 1.))),
            ..Default::default()
        }
    }

    pub fn frame(&mut self, now: f64, page: Option<(Page, u8)>, reduced: bool) -> Pose {
        let open = page.is_some();
        if open != self.open {
            self.start = Some(now);
            self.open = open;
        }
        if self.page != page {
            self.page_start = match (self.page, page) {
                (Some((_, old)), Some((_, new))) => {
                    self.direction = match new.cmp(&old) {
                        std::cmp::Ordering::Greater => 1.,
                        std::cmp::Ordering::Less => -1.,
                        std::cmp::Ordering::Equal => 0.,
                    };
                    now
                }
                _ => f64::NEG_INFINITY,
            };
            self.page = page;
        }
        if reduced {
            self.start = None;
            self.page_start = f64::NEG_INFINITY;
        }
        let mut pose = self.sheet(now);
        let swap = self.direction == 0.;
        let t = progress(now, self.page_start, if swap { 0.420 } else { 0.340 });
        pose.page_alpha = if swap {
            ease(t, (0.25, 0.1), (0.25, 1.))
        } else {
            ease(t, (0.2, 0.8), (0.2, 1.))
        };
        pose.page_x = self.direction * 18. * (1. - pose.page_alpha);
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn css_midpoints_reversal_and_reduced_motion() {
        let mut m = Motion::default();
        let home = Some((Page::Home, 0));
        assert_eq!(m.frame(1., home, false).sheet, 0.);
        let mid = m.frame(1.15, home, false);
        assert!((mid.sheet - 0.946079).abs() < 0.0001);
        assert!((mid.scrim - 0.802403).abs() < 0.0001);
        assert_eq!(m.frame(1.15, None, false).sheet, 1.);
        let reversed = m.frame(1.26, None, false);
        assert!((reversed.sheet - 0.675185).abs() < 0.0001);
        assert!((reversed.scrim - 0.197597).abs() < 0.0001);
        assert_eq!(m.frame(1.26, home, false).sheet, 0.);
        assert_eq!(m.frame(2., Some((Page::Readings, 1)), false).page_x, 18.);
        assert_eq!(m.frame(2.1, home, false).page_x, -18.);
        assert_eq!(m.frame(2.12, None, true).sheet, 0.);
        assert_eq!(m.frame(2.13, home, true).sheet, 1.);
    }
}
