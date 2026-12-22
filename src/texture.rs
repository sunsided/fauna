//! Textures of leaves, petals and bark, painted from the [`Species`].

mod bark;
mod canvas;
mod foliage;
mod mushroom;

use crate::math::{self, float, index};
use crate::mesh::Finish;
use crate::seed::{Key, Seed};
use crate::species::{BarkKind, Habit, Species};
use canvas::{Canvas, Detail};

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

/// How much of the colour of a photo laid over bark or moss shows; the rest is the painted colour.
const PHOTO_HUE: f32 = 0.35;

/// How much of the colour of a photo shows over the bark of `species`: little over pale or green
/// bark, whose colour no photo has, such as the white of a birch.
fn bark_hue(species: &Species) -> f32 {
    match (&species.habit, species.bark.kind) {
        (Habit::Moss(_) | Habit::Grass(_), _) => PHOTO_HUE,
        (_, BarkKind::Papery) => 0.1,
        (_, BarkKind::Smooth) => 0.2,
        _ => PHOTO_HUE,
    }
}

/// How much of the colour of a photo laid over a leaf shows: little, so that autumn colours and
/// the colours of each species stay.
const LEAF_HUE: f32 = 0.15;
/// How much of the light and dark of a photo laid over a leaf shows: the pale veins of a photo
/// at full strength would make every leaf look variegated.
const LEAF_CONTRAST: f32 = 0.6;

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

impl Photo {
    /// The texel at column `x` and row `y`, from 0 to 1, the last where they reach beyond.
    fn texel(&self, x: u32, y: u32) -> [f32; 4] {
        let last = self.size - 1;
        self.texels[index(y.min(last) * self.size + x.min(last))].map(|c| f32::from(c) / 255.0)
    }

    /// The photo at `x` and `y` from 0 to 1, between its texels, the edges where they reach beyond.
    fn between(&self, x: f32, y: f32) -> [f32; 4] {
        let at = |t: f32| t.clamp(0.0, 1.0) * float(self.size - 1);
        let (x, y) = (at(x), at(y));
        let (column, row) = (math::whole(x, self.size - 1), math::whole(y, self.size - 1));
        let (right, down) = (x - float(column), y - float(row));
        let mix =
            |a: [f32; 4], b: [f32; 4], t: f32| std::array::from_fn(|c| math::lerp(a[c], b[c], t));
        let top = mix(self.texel(column, row), self.texel(column + 1, row), right);
        let bottom = mix(
            self.texel(column, row + 1),
            self.texel(column + 1, row + 1),
            right,
        );

        mix(top, bottom, down)
    }
}

/// Photos to lay over the painted textures of a species.
#[derive(Clone, Copy, Debug, Default)]
pub struct Photos<'a> {
    /// Over the bark, or the strands of a moss; it repeats like them.
    pub bark: Option<&'a Photo>,
    /// Over each leaf: the surface of one leaf, its midrib upright, its base at the bottom.
    pub leaf: Option<&'a Photo>,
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
        Self::paint_with_photos(species, finish, Photos::default())
    }

    /// Paint the textures of `species` with `photos` laid over them: the painted colours and
    /// shapes stay, the photos give the fine detail.
    #[must_use]
    pub fn paint_with_photos(species: &Species, finish: Finish, photos: Photos<'_>) -> Self {
        let size = texture_size(species, finish);
        let layers = canvases(
            species,
            finish,
            size * if finish == Finish::Pixel {
                PIXEL_SCALE
            } else {
                1
            },
            photos,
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

/// The layers of `species` in `finish`, `size` texels wide, with `photos` laid over them.
fn canvases(species: &Species, finish: Finish, size: u32, photos: Photos<'_>) -> Vec<Canvas> {
    let key = Key::new(Seed(0xfa0a));
    let first = match &species.habit {
        Habit::Moss(_) | Habit::Grass(_) => bark::moss(&species.palette, key, size),
        _ => bark::paint(&species.bark, key, size),
    };
    let leaf_detail = photos
        .leaf
        .map(|photo| Detail::new(photo, LEAF_HUE, LEAF_CONTRAST));
    let mut layers = vec![match photos.bark {
        Some(photo) => first.overlay(photo, bark_hue(species)),
        None => first,
    }];
    match &species.habit {
        Habit::Mushroom(growth) => {
            layers.push(mushroom::cap(&species.palette, growth, key, size));
            layers.push(mushroom::gills(&species.palette, key, size));
        }
        Habit::Cactus(_) | Habit::Moss(_) | Habit::Grass(_) => {
            // The skin or the strands once more, to get a second layer.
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
                    leaf_detail.as_ref(),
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
    fn a_photo_of_bark_is_averaged_down_and_laid_over_the_paint() {
        // Black and white texels as on a chessboard, twice as fine as the texture: averaged, a
        // plain grey of the photo's own mean lightness, so the painted light and dark stay.
        let oak = species::oak();
        let size = 2 * texture_size(&oak, Finish::Natural);
        let texels = (0..size * size)
            .map(|i| match (i % size + i / size) % 2 {
                0 => [0; 4],
                _ => [255; 4],
            })
            .collect();
        let photo = Photo { size, texels };
        let painted = Textures::paint(&oak, Finish::Natural);
        let both = Textures::paint_with_photos(
            &oak,
            Finish::Natural,
            Photos {
                bark: Some(&photo),
                leaf: None,
            },
        );
        let close = |byte: u8, expected: f32| (f32::from(byte) - expected * 255.0).abs() <= 1.5;
        let channel = |bytes: &[Vec<u8>], i: usize| f32::from(bytes[0][i]) / 255.0;

        for i in (0..64).step_by(4) {
            for (c, &byte) in both.color[0].iter().enumerate().skip(i).take(3) {
                let color = math::lerp(channel(&painted.color, c), 0.5, PHOTO_HUE);
                assert!(close(byte, color), "colour {c}");
            }
            assert_eq!(both.color[0][i + 3], 255, "bark is opaque");
            let height = math::lerp(channel(&painted.normal, i + 2), 0.5, canvas::PHOTO_HEIGHT);
            assert!(close(both.normal[0][i + 2], height), "height {i}");
        }
    }

    #[test]
    fn a_photo_smaller_than_the_bark_is_stretched_over_it() {
        // One plain grey, two texels wide: every texel of the bark sees that grey.
        let oak = species::oak();
        let photo = Photo {
            size: 2,
            texels: vec![[128; 4]; 4],
        };
        let painted = Textures::paint(&oak, Finish::Natural);
        let both = Textures::paint_with_photos(
            &oak,
            Finish::Natural,
            Photos {
                bark: Some(&photo),
                leaf: None,
            },
        );
        let grey = 128.0 / 255.0;

        for c in (0..both.color[0].len()).step_by(4 * 97).take(32) {
            let color = math::lerp(f32::from(painted.color[0][c]) / 255.0, grey, PHOTO_HUE);
            assert!(
                (f32::from(both.color[0][c]) - color * 255.0).abs() <= 1.5,
                "colour {c}"
            );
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
