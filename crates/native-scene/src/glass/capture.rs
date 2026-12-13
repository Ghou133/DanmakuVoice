//! Maintain a single GPU-only blur source. A level-one texel is the average
//! of four framebuffer pixels. A 2:1 linear blit computes it directly at
//! the centre of that exact 2x2 block, without a full-sized temporary image.
use egui_glow::glow::{self, HasContext};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Layout {
    w: i32,
    h: i32,
    first: i32,
}

impl Layout {
    fn new(w: i32, h: i32, sigma: f32, blit: bool) -> Self {
        // The shader's first LOD is log2(sigma / 2). Keep level zero
        // whenever a tap might need it or an edge would lose a texel.
        let first = i32::from(blit && sigma >= 4. && w % 2 == 0 && h % 2 == 0);
        Self {
            w: w >> first,
            h: h >> first,
            first,
        }
    }
}

pub(super) struct Capture {
    texture: glow::Texture,
    target: Option<glow::Framebuffer>,
    allocated: Option<Layout>,
}

impl Capture {
    pub(super) unsafe fn create(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            Ok(Self {
                texture: gl.create_texture()?,
                target: gl.create_framebuffer().ok(),
                allocated: None,
            })
        }
    }

    pub(super) unsafe fn destroy(self, gl: &glow::Context) {
        unsafe {
            if let Some(target) = self.target {
                gl.delete_framebuffer(target);
            }
            gl.delete_texture(self.texture);
        }
    }

    unsafe fn allocate(&mut self, gl: &glow::Context, layout: Layout) -> bool {
        if self.allocated == Some(layout) {
            return true;
        }
        self.allocated = None;
        unsafe {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                layout.w,
                layout.h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for (param, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
            }
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, 5 - layout.first);
            if gl.get_error() != glow::NO_ERROR {
                return false;
            }
            self.allocated = Some(layout);
            true
        }
    }

    unsafe fn blit(
        &self,
        gl: &glow::Context,
        target: glow::Framebuffer,
        x: i32,
        y: i32,
        layout: Layout,
    ) -> bool {
        unsafe {
            // Keep READ_FRAMEBUFFER pointing at the application's currently
            // composited viewport. Its scissor coordinates don't apply to the FBO.
            let draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let clip = gl.is_enabled(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(target));
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.texture),
                0,
            );
            let complete =
                gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            if complete {
                if clip {
                    gl.disable(glow::SCISSOR_TEST);
                }
                gl.blit_framebuffer(
                    x,
                    y,
                    x + 2 * layout.w,
                    y + 2 * layout.h,
                    0,
                    0,
                    layout.w,
                    layout.h,
                    glow::COLOR_BUFFER_BIT,
                    glow::LINEAR,
                );
                if clip {
                    gl.enable(glow::SCISSOR_TEST);
                }
            }
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.get_error() == glow::NO_ERROR && complete
        }
    }

    /// Leaves the texture bound for the shader and returns its absolute
    /// first LOD. Restore the ordinary copy path if blitting isn't supported.
    pub(super) unsafe fn bind(
        &mut self,
        gl: &glow::Context,
        [x, y, w, h]: [i32; 4],
        sigma: f32,
    ) -> Option<i32> {
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            loop {
                let layout = Layout::new(w, h, sigma, self.target.is_some());
                if !self.allocate(gl, layout) {
                    break;
                }
                if layout.first == 1
                    && let Some(target) = self.target
                {
                    if !self.blit(gl, target, x, y, layout) {
                        gl.delete_framebuffer(target);
                        self.target = None;
                        continue;
                    }
                } else {
                    gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, w, h);
                }
                gl.generate_mipmap(glow::TEXTURE_2D);
                if gl.get_error() == glow::NO_ERROR {
                    return Some(layout.first);
                }
                break;
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_sampled_levels_keep_their_dimensions_and_fractional_weight() {
        for (w, h) in [
            (904, 1480),
            (678, 1110),
            (452, 740),
            (903, 1480),
            (904, 1479),
        ] {
            for sigma in [2_f32, 3.99, 4., 24., 36., 48., 96.] {
                let a = Layout::new(w, h, sigma, true);
                let b = Layout::new(w, h, sigma, false);
                let lod = (sigma * 0.5).log2().clamp(0., 5.);
                for i in [lod.floor() as i32, lod.ceil() as i32] {
                    assert!(i >= a.first);
                    assert_eq!(
                        (a.w >> (i - a.first), a.h >> (i - a.first)),
                        (b.w >> i, b.h >> i)
                    );
                }
                assert_eq!(lod.fract(), (lod - a.first as f32).fract());
                assert_eq!(a.first, i32::from(w % 2 == 0 && h % 2 == 0 && sigma >= 4.));
                assert_eq!(b.first, 0);
            }
        }
    }
}
