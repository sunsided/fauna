//! The caps of mushrooms, and the gills below them.

use super::bark::{fractal, plates};
use super::canvas::{Canvas, Texel, mix, ramp};
use crate::math::{self, TAU};
use crate::seed::Key;
use crate::species::{Mushroom, Palette};

/// Paint the top of a cap: around it from left to right, from its middle at the top row to its
/// rim at the bottom.
pub(super) fn cap(palette: &Palette, growth: &Mushroom, key: Key, size: u32) -> Canvas {
    let spots = if growth.spots.is_finite() {
        growth.spots.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut colors = ramp(palette.petal, palette.petal_base).to_vec();
    colors.push(palette.accent);

    Canvas::tile(size, 0.03, &colors, |x, y| {
        let fine = fractal(key, x, y, [16, 8]);
        let [near, _] = plates(key.child(1), x, y, [9, 6]);
        // Fewer and smaller spots towards the middle, where the cap is stretched the least.
        let reach = 0.08 + 0.22 * spots;
        let spot = if spots > 0.0 {
            math::smoothstep(reach, reach * 0.6, near) * math::smoothstep(0.05, 0.3, y)
        } else {
            0.0
        };
        let rim = math::smoothstep(0.45, 1.0, y);
        let base = mix(
            palette.petal,
            palette.petal_base,
            rim * 0.8 + (fine - 0.5) * 0.25,
        );

        Texel {
            color: base.lerp(mix(palette.accent, palette.accent, 0.0), spot),
            alpha: 1.0,
            height: 0.45 + 0.4 * spot + 0.2 * (fine - 0.5),
            glow: 0.0,
        }
    })
}

/// Paint the gills: fine lines out from the stalk to the rim.
pub(super) fn gills(palette: &Palette, key: Key, size: u32) -> Canvas {
    let dark = palette.disc.map(|c| c * 0.55);

    Canvas::tile(size, 0.04, &ramp(dark, palette.disc), |x, y| {
        let wobble = (fractal(key.child(2), x, y, [8, 4]) - 0.5) * 0.6;
        let lines = 0.5 + 0.5 * math::cos((x * 48.0 + wobble) * TAU);
        // Darker deep under the cap, near the stalk.
        let deep = 0.75 + 0.25 * y;

        Texel {
            color: mix(dark, palette.disc, lines) * deep,
            alpha: 1.0,
            height: lines,
            glow: 0.0,
        }
    })
}
