//! Levels of detail: which meshes to show for a plant of a height on screen. The renderer of
//! game-toolkit uses this, and so can any other.

use crate::mesh::LEVELS;

/// Levels to show: the meshes of [`LEVELS`], and an impostor after them.
pub const SHOWN: usize = LEVELS + 1;

/// Height on screen in pixels below which each level of detail gives way to the next. After the
/// last, plants vanish.
pub const SWITCH: [f32; SHOWN] = [520.0, 220.0, 90.0, 4.0];
/// The same for plants without impostors.
pub const SWITCH_MESH: [f32; SHOWN - 1] = [520.0, 220.0, 8.0];
/// The share of a switch height over which both levels blend.
pub const BAND: f32 = 0.15;
/// A renderer that keeps to a budget of `limit` triangles divides the switch heights by an ease from
/// 0.2 to 1. This is the ease for the next frame, after one with `ease` had that many `triangles`. It changes slowly, so
/// that nobody sees it.
#[must_use]
pub fn next_ease(ease: f32, triangles: u64, limit: u64) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "it only steers")]
    let load = triangles as f32 / limit.max(1) as f32;
    // The triangles in view grow with about the square of the distance.
    let wanted = ease / load.max(1e-3).sqrt();
    // Not for a small difference, which would go back and forth.
    if (0.9..=1.0).contains(&load) {
        return ease;
    }

    wanted.clamp(ease * 0.96, ease * 1.01).clamp(0.2, 1.0)
}

/// The one or two levels of detail for a plant `pixels` high on screen, each with its share from 0
/// to 1. `limits` are [`SWITCH`] or [`SWITCH_MESH`]. Within [`BAND`] of a switch both levels are
/// shown: draw the first where a per-pixel noise in `0..1` is below its share, and the second where
/// the noise is at or above the share of the first (its share is given negated). None for plants too
/// small to draw.
#[must_use]
pub fn levels(pixels: f32, limits: &[f32]) -> [Option<(usize, f32)>; 2] {
    let Some(level) = limits.iter().position(|&limit| pixels >= limit) else {
        return [None, None];
    };

    let share = (pixels - limits[level]) / (limits[level] * BAND);
    if share >= 1.0 {
        return [Some((level, 1.0)), None];
    }

    let next = (level + 1 < limits.len()).then_some((level + 1, -share));

    [Some((level, share)), next]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;

    #[test]
    fn blended_levels_complement_each_other() {
        for pixels in [1000.0, 560.0, 521.0, 519.0, 240.0, 221.0, 150.0, 95.0, 30.0] {
            let shown: Vec<_> = levels(pixels, &SWITCH).into_iter().flatten().collect();
            let share: f32 = shown
                .iter()
                .map(|&(_, f)| if f < 0.0 { 1.0 + f } else { f })
                .sum();
            assert!((share - 1.0).abs() < 1e-5, "{pixels}: {shown:?}");
        }
        assert_eq!(levels(2.0, &SWITCH), [None, None]);
    }

    #[test]
    fn detail_settles_within_the_limit() {
        // A view with 4 million triangles at full detail.
        let mut ease = 1.0_f32;
        let triangles = |ease: f32| u64::from(math::round(4e6 * ease * ease, u32::MAX));
        for _ in 0..300 {
            ease = next_ease(ease, triangles(ease), 1_000_000);
        }
        assert!((0.44..=0.5).contains(&ease), "{ease}");
        assert_eq!(
            next_ease(ease, triangles(ease), 1_000_000).to_bits(),
            ease.to_bits()
        );
        for _ in 0..300 {
            ease = next_ease(ease, 10_000, 1_000_000);
        }
        assert_eq!(ease.to_bits(), 1.0_f32.to_bits());
    }
}
