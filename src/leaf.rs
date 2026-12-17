//! The outlines of leaves and petals, as functions.
//!
//! Every quality of texture is painted from the same function. Positions are in leaf lengths: `y`
//! runs from 0 at the base to 1 at the tip, `x` from the middle to the right.

use glam::Vec2;

use crate::math::{self, TAU, float};
use crate::species::{Leaf, LeafShape};

/// What a leaf looks like at a point.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// Distance to the edge in leaf lengths, roughly. Above 0 inside.
    pub margin: f32,
    /// How close the nearest vein is, from 0 to 1.
    pub vein: f32,
    /// Height of the surface, from 0 to 1.
    pub height: f32,
}

impl Leaf {
    /// Width of a card with this leaf or sprig, as a share of its length.
    #[must_use]
    pub fn card_width(&self) -> f32 {
        let width = if self.width.is_finite() {
            self.width.clamp(0.01, 2.0)
        } else {
            0.5
        };

        if self.sprig > 1 {
            (0.55 + 0.5 * width).min(1.2)
        } else {
            width
        }
    }
}

impl LeafShape {
    /// Where the stalk joins the leaf, as a share of its length from the base.
    #[must_use]
    pub const fn stalk(self) -> f32 {
        match self {
            Self::Palmate { .. } => 0.24,
            Self::Split { .. } => 0.15,
            Self::Oval { .. } | Self::Lobed { .. } | Self::Needles { .. } => 0.0,
        }
    }

    /// The leaf of the given `width` at a point. `variant` is the age of a leaf that changes its
    /// shape, from 0 to 3.
    pub(crate) fn sample(self, width: f32, variant: u8, x: f32, y: f32) -> Sample {
        let side = x.abs();
        match self {
            Self::Oval { widest, teeth } => {
                let teeth_depth = if teeth == 0 { 0.0 } else { 0.10 };
                let tooth = (y * float(teeth) - side * 2.0).rem_euclid(1.0);
                let half = 0.5 * width * oval(widest, y) * (1.0 - teeth_depth * tooth);
                pinnate(half - side, side, y, 0.6, float(teeth.clamp(6, 9)))
            }
            Self::Lobed { lobes, depth } => {
                let n = float(lobes.max(1));
                let wave = 0.5 - 0.5 * math::cos(TAU * (y - side * 0.45) * n);
                let deep = depth.clamp(0.0, 0.95) * math::smoothstep(1.0, 0.8, y);
                let half =
                    0.5 * width * oval(0.58, y) * (1.0 - deep * (1.0 - math::powf(wave, 0.55)));
                pinnate((half - side) * 0.7, side, y - 0.5 / n, 0.45, n)
            }
            Self::Palmate { lobes, depth } => palmate(lobes, depth, width, side, y),
            Self::Split { splits } => split(splits, width, variant, side, y),
            Self::Needles { count } => needles(count, width, side, y),
        }
    }
}

/// The half width of an oval with a pointed tip at `y`, from 0 to 1.
fn oval(widest: f32, y: f32) -> f32 {
    if !(0.0..=1.0).contains(&y) {
        return -0.2;
    }

    let widest = widest.clamp(0.05, 0.95);
    if y < widest {
        math::powf(math::sin(TAU * 0.25 * y / widest), 0.75)
    } else {
        let t = (y - widest) / (1.0 - widest);
        (1.0 - math::powf(t, 1.9)) * (1.0 - 0.12 * t)
    }
}

/// A leaf with a middle vein and `n` side veins that rise with `slope`.
fn pinnate(margin: f32, side: f32, y: f32, slope: f32, n: f32) -> Sample {
    let middle = math::smoothstep(0.016 * (1.15 - y), 0.004, side);
    let place = ((y - side * slope) * n).rem_euclid(1.0);
    let off = (place - 0.5).abs();
    let branch = math::smoothstep(0.10, 0.02, off) * 0.55;

    Sample {
        margin,
        vein: middle.max(branch),
        // Soft between the veins: a sharp ridge would show as bands of light and shade.
        height: 0.4 + 0.35 * math::smoothstep(0.0, 0.5, off) - 0.35 * middle,
    }
}

/// A leaf with pointed lobes around the end of its stalk.
fn palmate(lobes: u32, depth: f32, width: f32, side: f32, y: f32) -> Sample {
    let center = LeafShape::Palmate { lobes, depth }.stalk();
    let pairs = lobes.clamp(1, 9) / 2;
    let at = Vec2::new(side / width.max(0.1), y - center);
    let body = 0.215 - at.distance(Vec2::new(0.0, 0.03));
    let mut best = Sample {
        margin: body,
        vein: 0.0,
        height: 0.6,
    };
    for k in 0..=pairs {
        let t = float(k) / float(pairs.max(1));
        let dir = Vec2::from(math::sin_cos(t * 1.95));
        let length = math::lerp(1.0 - center, 0.36, math::powf(t, 0.8));
        let along = at.dot(dir);
        let across = at.perp_dot(dir).abs();
        let slim = math::lerp(0.46, 0.22, depth.clamp(0.0, 1.0)) * length;
        let u = along / length;
        let half = if u < 0.0 {
            0.0
        } else {
            slim * (1.0 - u) * (0.75 + 1.1 * u)
        };
        let margin = if (0.0..1.0).contains(&u) {
            (half - across) * 0.8
        } else {
            -1.0
        };
        let vein = math::smoothstep(0.016 * (1.0 - u), 0.003, across)
            * f32::from((0.0..0.95).contains(&u));
        best.margin = best.margin.max(margin);
        best.vein = best.vein.max(vein);
        best.height = best.height.min(0.35 + across * 5.0);
    }

    best
}

/// A heart-shaped leaf that has more splits and holes the higher its `variant` is.
fn split(splits: u32, width: f32, variant: u8, side: f32, y: f32) -> Sample {
    let n = float(splits.clamp(1, 12));
    let stalk = LeafShape::Split { splits }.stalk();
    let outline = if (0.0..=1.0).contains(&y) {
        math::powf(math::sin(TAU * 0.5 * math::powf(y, 0.66)), 0.62)
    } else {
        -0.2
    };
    let half = 0.5 * width * outline;
    let notch = side - (stalk - y) * 0.42;
    let mut margin = (half - side).min(if y < stalk { notch } else { 1.0 });

    // Side veins and the cuts between them rise towards the edge.
    let rise = y - side * 0.62 - stalk - 0.03;
    let place = rise * n / 0.78;
    let cut = ((place.rem_euclid(1.0) - 0.5).abs()) * 0.78 / n;
    let has_cut = place > 0.0 && place < n;
    let reach = side / half.max(1e-3);
    let start = [2.0, 0.64, 0.52, 0.44][usize::from(variant.min(3))];
    if has_cut && reach > start - 0.05 {
        let open = 0.026 * math::smoothstep(start, 1.0, reach)
            + 0.009 * math::smoothstep(start - 0.02, start + 0.06, reach);
        margin = margin.min(cut - open);
    }

    // Holes lie close to the middle vein, on the same lines as the cuts.
    if has_cut && variant >= 2 {
        let hole = [(side - 0.072) / 0.034, cut / 0.013];
        let open = if variant == 2 { 0.8 } else { 1.0 };
        let round = (hole[0] * hole[0] + hole[1] * hole[1]).sqrt();
        margin = margin.min((round - open) * 0.015);
    }

    let middle = math::smoothstep(0.013 * (1.2 - y), 0.004, side) * f32::from(y > stalk);
    let to_vein = 0.39 / n - cut;
    let branch = math::smoothstep(0.007, 0.001, to_vein) * 0.6;

    Sample {
        margin,
        vein: middle.max(branch),
        // A soft rise from each vein, flat where it meets the next: a straight ramp would show
        // as bands of light and shade.
        height: 0.3 + 0.6 * math::smoothstep(0.0, 0.4, to_vein * n) - 0.3 * middle,
    }
}

/// A twig with needles on both sides.
fn needles(count: u32, width: f32, side: f32, y: f32) -> Sample {
    let n = float(count.max(1));
    let base = y - side * 0.95;
    let off = ((base * n).rem_euclid(1.0) - 0.5).abs();
    let half = 0.5 * width * math::smoothstep(1.06, 0.72, y) * math::smoothstep(-0.12, 0.1, y);
    let slim = 0.30 * (1.0 - 0.6 * side / half.max(1e-3));
    let needle = ((slim - off) / n).min((half - side) * 0.7);
    let inside = (0.0..0.97).contains(&base);
    let twig = if (0.0..0.96).contains(&y) {
        0.011 - side
    } else {
        -1.0
    };

    Sample {
        margin: if inside { needle.max(twig) } else { twig },
        vein: f32::from(twig > 0.0) * 0.5,
        height: (1.0 - off * 2.5).clamp(0.0, 1.0),
    }
}

/// A petal of the given width: broad and blunt at the end.
pub(crate) fn petal(width: f32, x: f32, y: f32) -> Sample {
    let side = x.abs();
    let inside = (0.0..=1.0).contains(&y);
    let outline = if inside {
        (0.22 + 0.78 * math::smoothstep(0.0, 0.6, y))
            * math::powf((1.0 - math::powf(y, 7.0)).max(0.0), 0.5)
    } else {
        -0.2
    };
    let lines = 0.5 + 0.5 * math::cos(x / width.max(0.01) * TAU * 5.0);

    Sample {
        margin: 0.49 * width * outline - side,
        vein: lines * 0.5,
        height: 0.4 + 0.3 * lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The share of the card that a leaf covers.
    fn coverage(shape: LeafShape, width: f32, variant: u8) -> f32 {
        let n = 100;
        let inside = (0..n * n)
            .filter(|i| {
                let x = (float(i % n) / float(n) - 0.5) * width;
                shape
                    .sample(width, variant, x, float(i / n) / float(n))
                    .margin
                    > 0.0
            })
            .count();

        float(math::count(inside)) / float(n * n)
    }

    #[test]
    fn leaves_fill_a_good_part_of_their_card() {
        for shape in [
            LeafShape::Oval {
                widest: 0.4,
                teeth: 8,
            },
            LeafShape::Lobed {
                lobes: 4,
                depth: 0.5,
            },
            LeafShape::Palmate {
                lobes: 5,
                depth: 0.5,
            },
            LeafShape::Split { splits: 6 },
            LeafShape::Needles { count: 30 },
        ] {
            let share = coverage(shape, 0.6, 0);
            assert!((0.25..0.9).contains(&share), "{shape:?} covers {share}");
        }
    }

    #[test]
    fn monstera_leaves_open_with_age() {
        let shape = LeafShape::Split { splits: 6 };
        let shares = [0, 1, 2, 3].map(|age| coverage(shape, 0.9, age));
        assert!(shares.windows(2).all(|w| w[1] < w[0]), "{shares:?}");
        assert!(shares[3] > 0.35, "{shares:?}");
    }
}
