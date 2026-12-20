//! Bark and moss: patterns that repeat in both directions.

use glam::Vec3;

use super::canvas::{Canvas, Texel, mix, ramp};
use crate::math::{self, TAU, float, index};
use crate::seed::{Key, Purpose};
use crate::species::{Bark, BarkKind, Palette};
use crate::texture::Photo;

/// Smooth noise from 0 to 1 that repeats after 1 in both directions, with `nx` by `ny` blobs.
pub(super) fn noise(key: Key, x: f32, y: f32, [nx, ny]: [u32; 2]) -> f32 {
    let split = |at: f32, n: u32| {
        let at = at.rem_euclid(1.0) * float(n);
        let cell = math::round(at - 0.5, n - 1);
        let t = at - float(cell);
        (cell, (cell + 1) % n, t * t * (3.0 - 2.0 * t))
    };
    let ((x0, x1, u), (y0, y1, v)) = (split(x, nx), split(y, ny));
    let corner = |x: u32, y: u32| key.child(y * nx + x).unit(Purpose::Tint);
    let low = math::lerp(corner(x0, y0), corner(x1, y0), u);
    let high = math::lerp(corner(x0, y1), corner(x1, y1), u);

    math::lerp(low, high, v)
}

/// Three layers of [`noise`], each twice as fine as the one before.
pub(super) fn fractal(key: Key, x: f32, y: f32, [nx, ny]: [u32; 2]) -> f32 {
    let layer = |i: u32| noise(key.child(1000 + i), x, y, [nx << i, ny << i]);

    layer(0) * 0.57 + layer(1) * 0.29 + layer(2) * 0.14
}

/// The distances to the two nearest of `nx` by `ny` scattered points, in cells. The pattern
/// repeats (Worley 1996).
pub(super) fn plates(key: Key, x: f32, y: f32, [nx, ny]: [u32; 2]) -> [f32; 2] {
    let (px, py) = (x * float(nx), y * float(ny));
    let cell = |at: f32, n: u32| math::round(at - 0.5, n - 1);
    let (cx, cy) = (cell(px, nx), cell(py, ny));
    let mut near = [f32::MAX; 2];
    for i in 0..9 {
        let (gx, gy) = (cx + i % 3 + nx - 1, cy + i / 3 + ny - 1);
        let point = key.child(gy % ny * nx + gx % nx);
        let dx = float(gx) - float(nx) + point.unit(Purpose::BendX) - px;
        let dy = float(gy) - float(ny) + point.unit(Purpose::BendZ) - py;
        let distance = (dx * dx + dy * dy).sqrt();
        if distance < near[0] {
            near = [distance, near[0]];
        } else {
            near[1] = near[1].min(distance);
        }
    }

    near
}

/// How strongly the heights of `kind` show.
const fn relief(kind: BarkKind) -> f32 {
    match kind {
        BarkKind::Furrowed | BarkKind::Scaly => 0.05,
        BarkKind::Ringed => 0.035,
        BarkKind::Papery | BarkKind::Smooth => 0.012,
        BarkKind::Spiny => 0.02,
    }
}

/// How much of the colour of a photo of bark shows; the rest is the painted colour of the species.
pub(super) const PHOTO_HUE: f32 = 0.35;
/// How much of the height of a photo of bark shows; the rest is the painted pattern.
pub(super) const PHOTO_HEIGHT: f32 = 0.5;

/// The painted pattern of `bark` with the detail of `photo`, `size` texels wide: the colours and
/// the large shapes of the species, the fine light and dark and the relief of the photo. Each
/// texel of the photo's averages the texels of `photo` under it.
pub(super) fn photo(bark: &Bark, photo: &Photo, key: Key, size: u32) -> Canvas {
    let scale = (photo.size / size).max(1);
    let texel = |x: u32, y: u32| photo.texels[index(y % photo.size * photo.size + x % photo.size)];
    let lightness = |c: [u8; 4]| (f32::from(c[0]) + f32::from(c[1]) + f32::from(c[2])) / 765.0;
    let mean = photo.texels.iter().copied().map(lightness).sum::<f32>()
        / float(math::count(photo.texels.len()));

    Canvas::tile(
        size,
        relief(bark.kind),
        &ramp(bark.dark, bark.light),
        |x, y| {
            let first = |t: f32| math::whole(t * float(size), size - 1) * photo.size / size;
            let (column, row) = (first(x), first(y));
            let mut sum = [0.0; 4];
            for i in 0..scale * scale {
                let channels = texel(column + i % scale, row + i / scale);
                for (sum, channel) in sum.iter_mut().zip(channels) {
                    *sum += f32::from(channel);
                }
            }
            let [red, green, blue, height] = sum.map(|c| c / (255.0 * float(scale * scale)));
            let seen = Vec3::new(red, green, blue);
            let detail = (seen.element_sum() / 3.0) / mean.max(1e-3);
            let (painted, light) = pattern(bark.kind, key, x, y);
            let color = mix(bark.dark, bark.light, light) * detail;
            Texel {
                color: color.lerp(seen, PHOTO_HUE).clamp(Vec3::ZERO, Vec3::ONE),
                alpha: 1.0,
                height: math::lerp(painted, height, PHOTO_HEIGHT),
                glow: 0.0,
            }
        },
    )
}

/// Paint one tile of `bark`.
pub(super) fn paint(bark: &Bark, key: Key, size: u32) -> Canvas {
    Canvas::tile(
        size,
        relief(bark.kind),
        &ramp(bark.dark, bark.light),
        |x, y| {
            let (height, light) = pattern(bark.kind, key, x, y);
            Texel {
                color: mix(bark.dark, bark.light, light),
                alpha: 1.0,
                height,
                glow: 0.0,
            }
        },
    )
}

/// The height and the brightness of a bark at a point, both from 0 to 1.
fn pattern(kind: BarkKind, key: Key, x: f32, y: f32) -> (f32, f32) {
    let fine = fractal(key, x, y, [16, 16]);
    match kind {
        BarkKind::Furrowed => {
            let bend = (fractal(key.child(1), x, y, [4, 4]) - 0.5) * 0.22;
            let ridges = noise(key.child(2), x + bend, y, [11, 3]);
            let ridge = math::smoothstep(0.02, 0.28, (ridges - 0.5).abs());
            let breaks = math::smoothstep(
                0.03,
                0.12,
                (noise(key.child(3), x, y + bend, [6, 9]) - 0.5).abs(),
            );
            let height = ridge * (0.55 + 0.45 * breaks) * (0.8 + 0.2 * fine);
            (height, 0.12 + 0.68 * height + 0.35 * (fine - 0.4))
        }
        BarkKind::Papery => {
            let streak = noise(key.child(4), x, y, [5, 44]);
            let mark = math::smoothstep(0.74, 0.82, streak);
            let scar = math::smoothstep(0.74, 0.80, fractal(key.child(5), x, y, [4, 5]));
            let dark = mark.max(scar);
            (
                0.7 - 0.5 * dark,
                (1.0 - dark) * (0.80 + 0.30 * (fine - 0.2)),
            )
        }
        BarkKind::Scaly => {
            let [near, next] = plates(key.child(6), x, y, [9, 11]);
            let plate = math::smoothstep(0.03, 0.22, next - near);
            let height = plate * (0.7 + 0.3 * fine);
            (height, 0.1 + 0.7 * height + 0.35 * (fine - 0.4))
        }
        BarkKind::Ringed => {
            let wave = (noise(key.child(7), x, y, [4, 8]) - 0.5) * 0.25;
            let ring = (y * 9.0 + wave).rem_euclid(1.0);
            let height = math::smoothstep(0.0, 0.14, ring) * (1.0 - 0.6 * ring);
            (height, 0.15 + 0.8 * height + 0.5 * (fine - 0.5))
        }
        BarkKind::Smooth => {
            let lines = 0.5 + 0.5 * math::cos(x * TAU * 9.0);
            (lines, 0.55 + 0.25 * lines + 0.5 * (fine - 0.5))
        }
        BarkKind::Spiny => spiny(key, x, y, fine),
    }
}

/// The height and the brightness of cactus skin: [`BarkKind::Spiny`].
fn spiny(key: Key, x: f32, y: f32, fine: f32) -> (f32, f32) {
    /// Tufts of spines along one tile.
    const TUFTS: f32 = 4.0;
    // The crest of the rib is at x = 0, where the tile wraps.
    let dx = (x + 0.5).rem_euclid(1.0) - 0.5;
    let row = (y * TUFTS).rem_euclid(1.0);
    let dy = (row - 0.5) / TUFTS;
    let reach = (dx * dx + dy * dy).sqrt();
    let turn = (y * TUFTS).floor() * 1.7 + fine;
    let angle = math::atan2(dy, dx) + turn;
    let spine = math::smoothstep(0.86, 0.99, math::cos(angle * 4.0).abs())
        * math::smoothstep(0.17, 0.02, reach);
    let tuft = math::smoothstep(0.04, 0.02, reach);
    let spines = spine.max(tuft);
    // Fine lines down the skin, and the groove halfway between two crests.
    let lines = 0.5 + 0.5 * math::cos(x * TAU * 6.0);
    let crest = 1.0 - 2.0 * dx.abs();
    let streak = noise(key.child(11), x, y, [3, 7]);

    (
        0.3 + 0.35 * crest + 0.35 * spines,
        (0.04 + 0.06 * lines + 0.12 * (streak - 0.5) + 0.08 * fine) * (1.0 - spines) + spines,
    )
}

/// Paint one tile of moss strands. The height says how far up each one reaches.
pub(super) fn moss(palette: &Palette, key: Key, size: u32) -> Canvas {
    let mut colors = ramp(palette.shade, palette.leaf).to_vec();
    colors.push(palette.accent);

    Canvas::tile(size, 0.02, &colors, |x, y| {
        let [near, next] = plates(key.child(8), x, y, [30, 30]);
        let strand = math::smoothstep(0.62, 0.0, near);
        let tall = 0.45 + 0.55 * fractal(key.child(9), x, y, [7, 7]);
        let patch = fractal(key.child(10), x, y, [5, 5]);
        let color = mix(palette.shade, palette.leaf, 0.45 + 0.55 * strand);
        let accent = palette.accent_share.max(0.15) * math::smoothstep(0.45, 0.75, patch) * 2.0;
        Texel {
            color: color.lerp(palette.accent.into(), accent.min(0.7)),
            alpha: 1.0,
            height: strand * tall * (0.75 + 0.25 * (next - near).min(1.0)),
            glow: 0.5,
        }
    })
}
