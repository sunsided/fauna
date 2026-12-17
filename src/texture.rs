//! Textures of leaves, petals and bark, painted from the [`Species`].

mod bark;
mod canvas;
mod foliage;
mod mushroom;

use crate::math::{self, float, index};
use crate::mesh::Finish;
use crate::seed::{Key, Seed};
use crate::species::{Habit, Species};
use canvas::Canvas;

/// The layer with the bark.
pub const BARK: u8 = 0;
/// The first of the four layers with leaves.
pub const LEAF: u8 = 1;
/// The layer with a petal.
pub const PETAL: u8 = 5;
/// The layer with the middle of a flower.
pub const DISC: u8 = 6;
/// The layer with the top of a mushroom's cap.
pub const CAP: u8 = 1;
/// The layer with the gills under a mushroom's cap.
pub const GILLS: u8 = 2;

/// How much larger than the result a texture for [`Finish::Pixel`] is painted.
const PIXEL_SCALE: u32 = 4;

/// The textures of a species: two texture arrays with the same layers and all mip levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Textures {
    /// Width and height of the largest mip level.
    pub size: u32,
    /// Number of layers: never 1 and never a multiple of 6, because wgpu takes such arrays for
    /// something else on WebGL2.
    pub layers: u32,
    /// For each mip level, all layers as sRGB colour with linear alpha, 4 bytes per texel.
    pub color: Vec<Vec<u8>>,
    /// For each mip level, all layers as the normal's x and y, the height, and how much light
    /// shines through.
    pub normal: Vec<Vec<u8>>,
}

impl Textures {
    /// Paint the textures of `species`.
    #[must_use]
    pub fn paint(species: &Species, finish: Finish) -> Self {
        let size = texture_size(species, finish);
        let layers = canvases(
            species,
            finish,
            size * if finish == Finish::Pixel {
                PIXEL_SCALE
            } else {
                1
            },
        );
        let layers: Vec<_> = match finish {
            Finish::Natural => layers,
            Finish::Pixel => layers
                .iter()
                .map(|layer| layer.pixelate(PIXEL_SCALE))
                .collect(),
        };

        let chains: Vec<_> = layers.iter().map(Canvas::mip_chain).collect();
        let levels = size.ilog2() + 1;
        let collect = |part: fn(&Canvas) -> Vec<u8>| {
            (0..index(levels))
                .map(|level| {
                    chains
                        .iter()
                        .flat_map(|chain| part(&chain[level]))
                        .collect()
                })
                .collect()
        };

        Self {
            size,
            layers: math::count(chains.len()),
            color: collect(Canvas::color_bytes),
            normal: collect(Canvas::normal_bytes),
        }
    }
}

/// Width and height of the textures.
const fn texture_size(species: &Species, finish: Finish) -> u32 {
    match (finish, &species.habit) {
        (Finish::Natural, Habit::Moss(_)) => 256,
        (Finish::Natural, _) => 512,
        (Finish::Pixel, _) if species.leaf.sprig > 1 => 64,
        (Finish::Pixel, _) => 32,
    }
}

/// The key of the textures of every species.
const KEY: Key = Key::new(Seed(0xfa0a));

/// Rows of a leaf's outline, see [`leaf_outline`].
pub const OUTLINE: usize = 32;

/// How wide the leaf picture `variant` of `species` is, in each of [`OUTLINE`] rows from its
/// base to its tip, as a share of half the card: so that cards can be cut to the leaf.
/// A little wider than the leaf, so that its blurred edge stays.
#[must_use]
pub fn leaf_outline(species: &Species, variant: u8) -> [f32; OUTLINE] {
    let size = math::count(OUTLINE);
    let canvas = foliage::leaf(species, variant, KEY.child(u32::from(variant)), size, false);
    let mut half = [0.0; OUTLINE];
    for (row, texels) in half.iter_mut().zip(canvas.texels.chunks(OUTLINE)) {
        *row = texels
            .iter()
            .enumerate()
            .filter(|(_, t)| t.alpha > 0.02)
            .map(|(x, _)| ((float(math::count(x)) + 0.5) / float(size) * 2.0 - 1.0).abs())
            .fold(-1.0, f32::max);
    }
    // One row and a texel and a half of room around the leaf.
    let pad = 3.0 / float(size);
    let mut padded = [0.0; OUTLINE];
    for (i, out) in padded.iter_mut().enumerate() {
        let near = half[i.saturating_sub(1)..(i + 2).min(OUTLINE)]
            .iter()
            .copied();
        let widest = near.fold(-1.0, f32::max);
        *out = if widest < 0.0 {
            0.0
        } else {
            (widest + pad).min(1.0)
        };
    }

    padded
}

/// The layers of `species` in `finish`, `size` texels wide.
fn canvases(species: &Species, finish: Finish, size: u32) -> Vec<Canvas> {
    let key = KEY;
    let mut layers = vec![bark::paint(&species.bark, key, size)];
    match &species.habit {
        Habit::Mushroom(growth) => {
            layers.push(mushroom::cap(&species.palette, growth, key, size));
            layers.push(mushroom::gills(&species.palette, key, size));
        }
        Habit::Cactus(_) => {
            // Only the skin, once more to get a second layer.
            layers.push(layers[0].clone());
        }
        Habit::Moss(_) | Habit::Grass(_) => {
            // The strands, once more to get a second layer.
            layers[0] = bark::moss(&species.palette, key, size);
            layers.push(layers[0].clone());
        }
        habit => {
            for variant in 0..4 {
                layers.push(foliage::leaf(
                    species,
                    variant,
                    key.child(u32::from(variant)),
                    size,
                    // Small marks only flicker at the size of pixel art.
                    finish == Finish::Natural,
                ));
            }
            if matches!(habit, Habit::Flower(_)) {
                layers.push(foliage::petal(species, size));
                layers.push(foliage::disc(&species.palette, size));
            }
        }
    }

    layers
}

/// The middle of texel `i` of `n`, from 0 to 1.
fn middle(i: u32, n: u32) -> f32 {
    (float(i) + 0.5) / float(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::species;

    #[test]
    fn arrays_have_a_shape_webgl_understands() {
        for species in Species::presets() {
            let textures = Textures::paint(&species, Finish::Pixel);
            assert!(textures.layers > 1 && !textures.layers.is_multiple_of(6));
            assert_eq!(textures.color.len(), index(textures.size.ilog2() + 1));
            for (level, bytes) in (0..).zip(&textures.color) {
                let edge = index(textures.size >> level);
                assert_eq!(bytes.len(), edge * edge * 4 * index(textures.layers));
                assert_eq!(bytes.len(), textures.normal[index(level)].len());
            }
        }
    }

    #[test]
    fn mips_keep_the_coverage() {
        let textures = Textures::paint(&species::oak(), Finish::Natural);
        let coverage = |level: usize| {
            let edge = index(textures.size) >> level;
            let texels = edge * edge;
            let layer = &textures.color[level][texels * 4..texels * 8];
            let solid = layer
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|t| t[3] >= 128)
                .count();
            float(math::count(solid)) / float(math::count(texels))
        };
        let full = coverage(0);
        for level in 1..5 {
            assert!((coverage(level) - full).abs() < 0.04, "level {level}");
        }
    }
}
