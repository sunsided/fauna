//! The camera moved by a fraction of a pixel each frame, for antialiasing that gathers several
//! frames into one ([`super::Taa`], and DLAA).

use game_toolkit::prelude::Camera3D;

use crate::math::float;

/// Frames until the jitter repeats.
const PHASES: u32 = 8;

/// Where in the pixel the next frames look.
#[derive(Default)]
pub(super) struct Jitter {
    /// Frames drawn.
    frame: u32,
}

impl Jitter {
    /// The jitter of the next frame, in pixels from -0.5 to 0.5.
    pub fn next(&mut self) -> [f32; 2] {
        self.frame = self.frame.wrapping_add(1);
        // Halton from 1: index 0 would be the corner of the pixel on every axis.
        let i = self.frame % PHASES + 1;
        [halton(i, 2) - 0.5, halton(i, 3) - 0.5]
    }
}

/// Element `i` of the Halton sequence of `base`, from 0 to 1.
fn halton(mut i: u32, base: u32) -> f32 {
    let mut fraction = 1.0;
    let mut result = 0.0;
    while i > 0 {
        fraction /= float(base);
        result += fraction * float(i % base);
        i /= base;
    }
    result
}

/// The lens shift that moves the picture of `camera`, `size` pixels large, by `by` pixels (right
/// and down). The picture moves in proportion to the shift, and the target stays where it is in
/// the view, so the move of the target for a shift of one tells the scale.
pub(super) fn shift_for(camera: &Camera3D, by: [f32; 2], size: [u32; 2]) -> [f32; 2] {
    let size = size.map(float);
    let mut probe = *camera;
    probe.shift = [0.0; 2];
    let centre = probe.world_to_screen(probe.target, size);
    probe.shift = [1.0; 2];
    let moved = probe.world_to_screen(probe.target, size);
    let (Some(centre), Some(moved)) = (centre, moved) else {
        return [0.0; 2];
    };
    [0, 1].map(|axis| {
        let scale = moved[axis] - centre[axis];
        if scale.abs() > f32::EPSILON {
            by[axis] / scale
        } else {
            0.0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halton_fills_the_pixel_evenly() {
        assert!((halton(1, 2) - 0.5).abs() < 1e-6);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-6);
        let points: Vec<_> = (1..=PHASES).map(|i| [halton(i, 2), halton(i, 3)]).collect();
        // Every quarter of the pixel gets two of the eight points.
        for quarter in 0..4 {
            let inside = points
                .iter()
                .filter(|[x, y]| (*x >= 0.5) == (quarter & 1 == 1) && (*y >= 0.5) == (quarter >= 2))
                .count();
            assert_eq!(inside, 2, "quarter {quarter}");
        }
    }

    #[test]
    fn the_shift_moves_the_picture_by_the_pixels_asked_for() {
        let mut camera = Camera3D::new(1.6);
        camera.eye = [3.0, 2.0, 5.0];
        camera.target = [0.0, 1.0, 0.0];
        let size = [1600, 1000];
        let place = [0.4, 1.3, -0.2];
        let before = camera
            .world_to_screen(place, [1600.0, 1000.0])
            .expect("in view");
        camera.shift = shift_for(&camera, [0.25, -0.4], size);
        let after = camera
            .world_to_screen(place, [1600.0, 1000.0])
            .expect("in view");
        assert!(
            (after[0] - before[0] - 0.25).abs() < 1e-3,
            "{before:?} {after:?}"
        );
        assert!(
            (after[1] - before[1] + 0.4).abs() < 1e-3,
            "{before:?} {after:?}"
        );
    }
}
