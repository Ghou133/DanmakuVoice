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
}
