//! Preserve the full-travel curves. Reversals start at the current glass and veil
//! opacities and take only the outstanding fraction of a full transition.
use super::drawer::Page;

#[derive(Default, Clone, Copy)]
pub(super) struct Pose {
    pub sheet: f32,
    pub scrim: f32,
    pub page_x: f32,
    pub page_alpha: f32,
    pub wind_age: f32,
}

#[derive(Default)]
pub(super) struct Motion {
    open: bool,
    start: Option<f64>,
    sheet_from: f32,
    scrim_from: f32,
    page: Option<(Page, u8)>,
    page_start: f64,
    direction: f32,
    width: WidthTransition,
}

// CSS width .28s ease, including the shortening factor when reversed.
// Animate the normalized width so resizing the window preserves its right inset.
#[derive(Default)]
struct WidthTransition {
    wide: bool,
    from: f32,
    start: f64,
}

impl WidthTransition {
    fn value(&self, now: f64) -> f32 {
        let to = u8::from(self.wide) as f32;
        let distance = (to - self.from).abs();
        if distance == 0. {
            return to;
        }
        let t = progress(now, self.start, 0.280 * f64::from(distance));
        self.from + (to - self.from) * ease(t, (0.25, 0.1), (0.25, 1.))
    }

    fn update(&mut self, now: f64, wide: bool, snap: bool) -> f32 {
        if snap || wide != self.wide {
            self.from = if snap {
                u8::from(wide) as f32
            } else {
                self.value(now)
            };
            self.start = now;
            self.wide = wide;
        }
        self.value(now)
    }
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
    pub fn panel(
        &mut self,
        window: eframe::egui::Rect,
        now: f64,
        wide: Option<bool>,
        reduced: bool,
    ) -> (eframe::egui::Rect, bool) {
        use danmaku_native_scene::{Panel, panel_rect};
        // Keep the current editor width during its sheet exit.
        let target = wide.unwrap_or(self.width.wide);
        let fraction = self.width.update(
            now,
            target,
            reduced || !self.blocks_lake(now) && wide.is_some(),
        );
        let mut panel = panel_rect(window, Panel::Settings);
        let expanded = panel_rect(window, Panel::ConnectedObs);
        panel.min.x += (expanded.min.x - panel.min.x) * fraction;
        (panel, fraction != u8::from(target) as f32)
    }

    pub fn blocks_lake(&self, now: f64) -> bool {
        self.open || self.sheet(now).sheet > 0.
    }

    fn sheet(&self, now: f64) -> Pose {
        let to = u8::from(self.open) as f32;
        let distance = (to - self.sheet_from)
            .abs()
            .max((to - self.scrim_from).abs());
        let t = self.start.map_or(1., |start| {
            let full = if self.open { 0.300 } else { 0.220 };
            progress(now, start, full * f64::from(distance.max(0.1)))
        });
        let sheet = if self.open {
            ease(t, (0.2, 0.8), (0.2, 1.))
        } else {
            ease(t, (0.4, 0.), (1., 1.))
        };
        let amount = |from, p| if t == 1. { to } else { from + (to - from) * p };
        Pose {
            sheet: amount(self.sheet_from, sheet),
            scrim: amount(self.scrim_from, ease(t, (0.25, 0.1), (0.25, 1.))),
            ..Default::default()
        }
    }

    pub fn frame(&mut self, now: f64, page: Option<(Page, u8)>, reduced: bool) -> Pose {
        let open = page.is_some();
        if open != self.open {
            let current = self.sheet(now);
            self.sheet_from = current.sheet;
            self.scrim_from = current.scrim;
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
        pose.wind_age = if page == Some((Page::Home, 0)) && !reduced {
            let origin = self.start.unwrap_or(f64::NEG_INFINITY).max(self.page_start);
            (now - origin).clamp(0., 2.) as f32
        } else {
            2.
        };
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
    fn obs_preview_width_matches_css_at_both_sizes_and_reverses_in_place() {
        use eframe::egui::{Rect, pos2, vec2};
        for (width, height, expanded) in [(1040., 740., 908.), (780., 580., 756.)] {
            let window = Rect::from_min_size(pos2(7., 3.), vec2(width, height));
            let mut m = Motion::default();
            m.frame(0., Some((Page::Obs, 0)), false);
            let mut sample = |now, wide, reduced| {
                let (rect, moving) = m.panel(window, now, Some(wide), reduced);
                assert_eq!(rect.right(), window.right() - 12.);
                assert_eq!(rect.top(), window.top() + 48.);
                assert_eq!(rect.height(), height - 60.);
                (rect.width(), moving)
            };
            assert_eq!(sample(0., true, false), (380., true));
            let (mid, moving) = sample(0.140, true, false);
            assert!(moving && (mid - (380. + 0.802403 * (expanded - 380.))).abs() < 0.01);
            assert_eq!(sample(0.140, false, false), (mid, true));
            assert_eq!(sample(0.365, false, false), (380., false));
            assert_eq!(sample(1., true, false), (380., true));
            assert_eq!(sample(1.280, true, false), (expanded, false));
            assert_eq!(sample(1.281, false, true), (380., false));
        }
    }

    #[test]
    fn css_midpoints_reversal_and_reduced_motion() {
        let mut m = Motion::default();
        let home = Some((Page::Home, 0));
        assert_eq!(m.frame(1., home, false).sheet, 0.);
        let mid = m.frame(1.15, home, false);
        assert!((mid.sheet - 0.946079).abs() < 0.0001);
        assert!((mid.scrim - 0.802403).abs() < 0.0001);
        let start_exit = m.frame(1.15, None, false);
        assert_eq!((start_exit.sheet, start_exit.scrim), (mid.sheet, mid.scrim));
        let when = 1.15 + 0.110 * f64::from(mid.sheet);
        let reversed = m.frame(when, None, false);
        assert!((reversed.sheet - mid.sheet * 0.675185).abs() < 0.0001);
        assert!((reversed.scrim - mid.scrim * 0.197597).abs() < 0.0001);
        let reentry = m.frame(when, home, false);
        assert_eq!(
            (reentry.sheet, reentry.scrim),
            (reversed.sheet, reversed.scrim)
        );
        assert_eq!(m.frame(1.60, home, false).sheet, 1.);
        assert_eq!(m.frame(1.60, None, false).sheet, 1.);
        let exit = m.frame(1.71, None, false);
        assert!((exit.sheet - 0.675185).abs() < 0.0001);
        assert!((exit.scrim - 0.197597).abs() < 0.0001);
        assert_eq!(m.frame(1.83, None, false).sheet, 0.);
        m.frame(1.85, home, false);
        assert_eq!(m.frame(2., Some((Page::Readings, 1)), false).page_x, 18.);
        assert_eq!(m.frame(2.1, home, false).page_x, -18.);
        assert_eq!(m.frame(2.12, None, true).sheet, 0.);
        assert_eq!(m.frame(2.13, home, true).sheet, 1.);
    }
}
