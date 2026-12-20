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

/// A square picture of bark that repeats, as `assets/textures` holds them: for each texel its
/// sRGB colour and, in alpha, the height of the surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    /// Width and height, a power of two.
    pub size: u32,
    /// The rows, `size` by `size`.
    pub texels: Vec<[u8; 4]>,
}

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
        Self::paint_with_bark(species, finish, None)
    }

    /// Paint the textures of `species`, with `bark` in place of its painted bark, if given. A
    /// moss or grass has no bark to replace.
    #[must_use]
    pub fn paint_with_bark(species: &Species, finish: Finish, bark: Option<&Photo>) -> Self {
        let size = texture_size(species, finish);
        let layers = canvases(
            species,
            finish,
            size * if finish == Finish::Pixel {
                PIXEL_SCALE
            } else {
                1
            },
            bark,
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

/// The layers of `species` in `finish`, `size` texels wide, with the bark of `photo` if given.
fn canvases(species: &Species, finish: Finish, size: u32, photo: Option<&Photo>) -> Vec<Canvas> {
    let key = Key::new(Seed(0xfa0a));
    let bark = match photo {
        Some(photo) => bark::photo(&species.bark, photo, size),
        None => bark::paint(&species.bark, key, size),
    };
    let mut layers = vec![bark];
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
    fn a_photo_of_bark_is_averaged_down_to_the_texture() {
        // Black and white texels as on a chessboard, twice as fine as the texture.
        let size = 2 * texture_size(&species::oak(), Finish::Natural);
        let texels = (0..size * size)
            .map(|i| match (i % size + i / size) % 2 {
                0 => [0; 4],
                _ => [255; 4],
            })
            .collect();
        let photo = Photo { size, texels };
        let textures = Textures::paint_with_bark(&species::oak(), Finish::Natural, Some(&photo));
        let grey = 127..=128;

        for (color, normal) in textures.color[0][..16]
            .chunks(4)
            .zip(textures.normal[0].chunks(4))
        {
            assert!(color[..3].iter().all(|c| grey.contains(c)), "{color:?}");
            assert_eq!(color[3], 255, "bark is opaque");
            assert!(grey.contains(&normal[2]), "the height comes from alpha");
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
