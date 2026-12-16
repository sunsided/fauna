//! Leaves, sprigs and petals.

use glam::{Vec2, Vec3};

use super::canvas::{Canvas, Texel, mix, ramp};
use crate::leaf;
use crate::math::{self, GOLDEN_ANGLE, float};
use crate::seed::{Key, Purpose};
use crate::species::{LeafShape, Palette, Rgb, Species};

/// The most leaves on a sprig.
const MAX_SPRIG: u32 = 40;

/// A leaf on a card. The card is 1 high, and its middle is at `x = 0`.
#[derive(Clone, Copy)]
struct Placed {
    /// Its base.
    base: Vec2,
    /// Unit vector from its base to its tip.
    dir: Vec2,
    /// Its length.
    length: f32,
    /// Its place for random numbers.
    key: Key,
}

/// Paint leaf or sprig number `variant` of `species`.
pub(super) fn leaf(species: &Species, variant: u8, key: Key, size: u32) -> Canvas {
    let palette = &species.palette;
    let mut colors = ramp(palette.shade, palette.leaf).to_vec();
    colors.push(palette.accent);
    if species.leaf.sprig > 1 {
        colors.push(species.bark.dark);
    }
    let mut canvas = Canvas::new(
        size,
        mix(palette.shade, palette.leaf, 0.6).to_array(),
        &colors,
    );

    if species.leaf.sprig <= 1 {
        let whole = Placed {
            base: Vec2::ZERO,
            dir: Vec2::Y,
            length: 1.0,
            key,
        };
        paint_leaf(&mut canvas, species, variant, whole);
        return canvas;
    }

    for placed in sprig(species, key) {
        paint_leaf(&mut canvas, species, variant, placed);
    }

    canvas
}

/// The leaves of a sprig, the lowest first. Its twig comes as bare stalks in front.
fn sprig(species: &Species, key: Key) -> Vec<Placed> {
    let n = species.leaf.sprig.clamp(2, MAX_SPRIG);
    let half = species.leaf.card_width() * 0.5;
    // Slim leaves stand closer to the twig, and there can be longer ones.
    let slim = 1.0 - species.leaf.width.clamp(0.0, 1.0);
    let longest = math::lerp(0.40, 0.58, slim) * math::powf(7.0 / float(n), 0.25);

    (0..n)
        .map(|i| {
            let key = key.child(i);
            let up = float(i) / float(n - 1);
            let bend = 0.05 * math::sin(up * 4.0 + key.unit(Purpose::Tint) * 0.2);
            let length = key.vary(Purpose::Length, longest * (1.0 - 0.18 * up), 0.12);
            let top = 0.985 - length;
            let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            let angle = math::lerp(1.25, 0.65, slim) * (1.0 - math::powf(up, 2.5));
            let (s, c) = math::sin_cos(side * key.vary(Purpose::Angle, angle, 0.2));
            // No further than the card reaches.
            let fit = (half * 0.97 / (s.abs() * length + 1e-3)).min(1.0);
            Placed {
                base: Vec2::new(bend, (0.04 + 0.96 * up * top).min(top)),
                dir: Vec2::new(s, c),
                length: length * fit.max(0.6),
                key,
            }
        })
        .collect()
}

/// Paint one leaf, and the piece of twig below it.
fn paint_leaf(canvas: &mut Canvas, species: &Species, variant: u8, placed: Placed) {
    let Placed {
        base,
        dir,
        length,
        key,
    } = placed;
    let width = species.leaf.width.clamp(0.01, 2.0);
    let card = species.leaf.card_width();
    let right = Vec2::new(dir.y, -dir.x);
    let reach = length * (width * 0.5 + 0.02);
    let tip = base + dir * length;
    let low = base.min(tip) - Vec2::splat(reach);
    let high = base.max(tip) + Vec2::splat(reach);
    let size = canvas.size;
    let edge = float(size) * length;
    let paint = LeafPaint::new(species, key);
    let is_sprig = species.leaf.sprig > 1;

    let column = |x: f32| math::round((x / card + 0.5) * float(size), size - 1);
    let row = |y: f32| math::round(y * float(size), size - 1);
    for y in row(low.y)..=row(high.y) {
        for x in column(low.x)..=column(high.x) {
            let at = Vec2::new(
                (super::middle(x, size) - 0.5) * card,
                super::middle(y, size),
            );
            if is_sprig {
                canvas.blend(x, y, twig(species, base, at, size));
            }
            let (u, v) = (
                (at - base).dot(right) / length,
                (at - base).dot(dir) / length,
            );
            let sample = species.leaf.shape.sample(width, variant, u, v);
            let alpha = (sample.margin * edge + 0.5).clamp(0.0, 1.0);
            canvas.blend(x, y, paint.texel(sample, alpha, v));
        }
    }
}

/// The twig that ends where a leaf has its `base`, at the point `at`.
fn twig(species: &Species, base: Vec2, at: Vec2, size: u32) -> Texel {
    let inside = at.y > 0.0 && at.y < base.y + 0.005;
    let thick = 0.009 * (1.1 - at.y);
    let axis = base.x * (at.y / base.y.max(0.01)).min(1.0);
    let margin = if inside {
        thick - (at.x - axis).abs()
    } else {
        -1.0
    };

    Texel {
        color: mix(species.bark.dark, species.palette.shade, 0.35),
        alpha: (margin * float(size) + 0.5).clamp(0.0, 1.0),
        height: 0.7,
        glow: 0.0,
    }
}

/// The colours of one leaf.
struct LeafPaint {
    /// In the light.
    light: Vec3,
    /// In the shade.
    dark: Vec3,
    /// Whether it is made of needles.
    needles: bool,
}

impl LeafPaint {
    /// Choose the colours of the leaf at `key`.
    fn new(species: &Species, key: Key) -> Self {
        let Palette {
            leaf,
            shade,
            accent,
            accent_share,
            ..
        } = &species.palette;
        let turned = key.unit(Purpose::Chance) < *accent_share;
        let brighter = 0.88 + 0.24 * key.unit(Purpose::Tint);
        let light = mix(*leaf, *accent, if turned { 0.75 } else { 0.0 }) * brighter;

        Self {
            light,
            dark: light.lerp(Vec3::from(*shade), 0.6),
            needles: matches!(species.leaf.shape, LeafShape::Needles { .. }),
        }
    }

    /// The leaf at a point with the coverage `alpha`, `v` of the way to its tip.
    fn texel(&self, sample: leaf::Sample, alpha: f32, v: f32) -> Texel {
        let light = if self.needles {
            0.35 + 0.65 * v
        } else {
            0.52 + 0.22 * sample.height + 0.22 * sample.vein + 0.15 * v
        };

        Texel {
            color: self.dark.lerp(self.light, light.min(1.1)),
            alpha,
            height: sample.height,
            glow: if self.needles {
                0.25
            } else {
                0.85 - 0.45 * sample.vein
            },
        }
    }
}

/// Paint a petal.
pub(super) fn petal(species: &Species, size: u32) -> Canvas {
    let Palette {
        petal, petal_base, ..
    } = &species.palette;
    let darker = (Vec3::from(*petal) * 0.8).to_array();
    let mut canvas = Canvas::new(
        size,
        *petal,
        &[ramp(*petal_base, *petal).as_slice(), &[darker]].concat(),
    );
    for i in 0..size * size {
        let (x, y) = (i % size, i / size);
        let (u, v) = (super::middle(x, size) - 0.5, super::middle(y, size));
        let sample = leaf::petal(1.0, u, v);
        let blend = math::smoothstep(0.05, 0.55, v + 0.12 * sample.vein);
        let color = mix(*petal_base, *petal, blend) * (0.90 + 0.14 * sample.height + 0.04 * v);
        canvas.blend(
            x,
            y,
            Texel {
                color: color.min(Vec3::ONE),
                alpha: (sample.margin * float(size) + 0.5).clamp(0.0, 1.0),
                height: sample.height,
                glow: 0.7,
            },
        );
    }

    canvas
}

/// Paint the middle of a flower: florets in spirals.
pub(super) fn disc(palette: &Palette, size: u32) -> Canvas {
    /// Number of florets.
    const FLORETS: u32 = 260;
    let dark: Rgb = palette.disc.map(|c| c * 0.45);
    let mut canvas = Canvas::new(size, palette.disc, &ramp(dark, palette.disc));
    let texels = float(size);
    for i in 0..size * size {
        let (x, y) = (i % size, i / size);
        let at = Vec2::new(super::middle(x, size), super::middle(y, size)) - Vec2::splat(0.5);
        let alpha = ((0.485 - at.length()) * texels + 0.5).clamp(0.0, 1.0);
        canvas.blend(
            x,
            y,
            Texel {
                color: Vec3::from(dark),
                alpha,
                height: 0.0,
                glow: 0.0,
            },
        );
    }

    for i in 0..FLORETS {
        let t = (float(i) + 0.5) / float(FLORETS);
        let (s, c) = math::sin_cos(float(i) * GOLDEN_ANGLE);
        let center = Vec2::new(s, c) * (0.465 * t.sqrt());
        let radius = 0.0185 + 0.006 * t;
        let cell = |x: f32| math::round((x + 0.5) * texels - 0.5, size - 1);
        for y in cell(center.y - radius)..=cell(center.y + radius) {
            for x in cell(center.x - radius)..=cell(center.x + radius) {
                let at =
                    Vec2::new(super::middle(x, size), super::middle(y, size)) - Vec2::splat(0.5);
                let off = at.distance(center) / radius;
                let dome = (1.0 - off * off).max(0.0).sqrt();
                canvas.blend(
                    x,
                    y,
                    Texel {
                        color: mix(dark, palette.disc, 0.35 + 0.65 * dome * (0.55 + 0.45 * t)),
                        alpha: ((1.0 - off) * radius * texels + 0.5).clamp(0.0, 1.0),
                        height: dome,
                        glow: 0.1,
                    },
                );
            }
        }
    }

    canvas
}
