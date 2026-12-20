//! Levels of detail: which meshes to show for a plant of a height on screen. The renderer of
//! game-toolkit uses this, and so can any other.

use crate::mesh::LEVELS;

/// Levels to show: the meshes of [`LEVELS`], and an impostor after them.
pub const SHOWN: usize = LEVELS + 1;

/// Height on screen in pixels below which each level of detail gives way to the next. After the
/// last, plants vanish.
pub const SWITCH: [f32; SHOWN] = [520.0, 220.0, 150.0, 4.0];
/// The same for plants without impostors.
pub const SWITCH_MESH: [f32; SHOWN - 1] = [520.0, 220.0, 8.0];
/// The share of a switch height over which both levels blend.
pub const BAND: f32 = 0.15;
/// Plants lower than this in metres switch between levels where a plant this high would, though they
/// vanish where they are too small to see. A small plant has few triangles anyway, and its switches
/// would otherwise come within a few steps of the eye.
pub const SMALLEST: f32 = 1.5;
/// The switch heights in [`SWITCH`] or [`SWITCH_MESH`] for a plant `size` metres high, all but the
/// last divided by `ease`. Give [`levels`] its height in pixels with them.
///
/// A clump of plants is `whole` metres across and its members `size` high: its meshes switch as a
/// member would, but its impostor shows no sooner than the whole clump is as small as a plant's
/// would be. For a single plant, `whole` is `size`.
#[must_use]
pub fn limits_for(limits: &[f32], [size, whole]: [f32; 2], ease: f32) -> [f32; SHOWN] {
    let last = limits.len().saturating_sub(1);
    let mut mine = [0.0; SHOWN];
    for (i, (mine, &limit)) in mine.iter_mut().zip(limits).enumerate() {
        // The pictures of an impostor are as sharp as its whole is large.
        let measure = if i == SHOWN - 2 {
            whole.max(size)
        } else {
            size
        };
        let small = size.max(1e-3) / measure.max(SMALLEST);
        // Plants still vanish where they always do.
        *mine = if i < last {
            limit / ease.clamp(0.2, 1.0) * small
        } else {
            limit
        };
    }

    mine
}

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

    wanted.clamp(ease * 0.98, ease * 1.01).clamp(0.2, 1.0)
}

/// The one or two levels of detail for a plant `pixels` high on screen, each with its share from 0
/// to 1. `limits` come from [`limits_for`]. Within [`BAND`] of a switch both levels are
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
    // Right at the switch the next level is all there is: its share of -0 would draw nothing.
    if share <= 0.0 && level + 1 < limits.len() {
        return [Some((level + 1, 1.0)), None];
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
    fn small_plants_switch_like_larger_ones_but_vanish_as_before() {
        let flower = limits_for(&SWITCH, [0.5; 2], 1.0);
        let tree = limits_for(&SWITCH, [10.0; 2], 1.0);
        // Seen at the same distance, the flower has a tenth of the tree's pixels.
        for level in 0..SHOWN - 1 {
            assert!(
                (flower[level] * 3.0 - tree[level]).abs() < 1e-3,
                "{flower:?}"
            );
        }
        assert_eq!(flower[SHOWN - 1], SWITCH[SHOWN - 1]);
        assert_eq!(tree, SWITCH);
        let eased = limits_for(&SWITCH, [10.0; 2], 0.5);
        for level in 0..SHOWN - 1 {
            assert!(
                (eased[level] - SWITCH[level] * 2.0).abs() < 1e-3,
                "{eased:?}"
            );
        }
        assert_eq!(eased[SHOWN - 1], SWITCH[SHOWN - 1]);
    }

    #[test]
    fn clumps_switch_meshes_like_a_member_and_to_the_impostor_like_the_whole() {
        let fern = limits_for(&SWITCH, [1.0; 2], 1.0);
        let clump = limits_for(&SWITCH, [1.0, 6.0], 1.0);
        assert_eq!(clump[..SHOWN - 2], fern[..SHOWN - 2]);
        // Seen at the same distance, the whole has six times the pixels of a member.
        assert!((clump[SHOWN - 2] * 6.0 - SWITCH[SHOWN - 2]).abs() < 1e-3);
        assert!(clump.is_sorted_by(|a, b| a > b), "{clump:?}");
        assert_eq!(
            limits_for(&SWITCH_MESH, [1.0, 6.0], 1.0),
            limits_for(&SWITCH_MESH, [1.0; 2], 1.0)
        );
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
