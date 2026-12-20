//! Bakes the photo textures of fauna's bark, moss, leaves and floors from the CC0 example sets of
//! [seamsmith](https://github.com/sunsided/seamsmith).
//!
//! ```text
//! git clone https://github.com/sunsided/seamsmith && (cd seamsmith && git lfs pull)
//! cargo run -p fauna-bake --release -- seamsmith/examples
//! ```
//!
//! Each set becomes one PNG in `assets/textures`, [`SIZE`] texels wide, [`SMALL`] for leaves, moss and stems: sRGB colour, and the
//! height of the surface in alpha, from its displacement map or, without one, from its
//! lightness. Fauna derives the normals from the height, as for its painted textures.

use std::error::Error;
use std::path::{Path, PathBuf};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use seamsmith::material::{self, MaterialSettings};
use seamsmith::{Image, Texture};

/// Width and height of a baked texture that repeats.
const SIZE: usize = 512;
/// Width and height of a baked leaf, which covers a few hundred texels on a card at most, and of
/// moss and smooth stems, which fauna paints that small or which have little fine detail.
const SMALL: usize = 256;

/// The name of each baked texture, the colour file of its set under seamsmith's `examples`, and
/// its width and height.
const SETS: [(&str, &str, usize); 18] = [
    (
        "oak_bark",
        "forest/mossy-oak/bark_brown_02_diff_1k.jpg",
        SIZE,
    ),
    ("pine_bark", "forest/pine-trunk/pine_bark_diff_1k.jpg", SIZE),
    (
        "pale_bark",
        "flora/pale-bark/Bark009_1K-JPG_Color.jpg",
        SIZE,
    ),
    (
        "palm_trunk",
        "flora/palm-trunk/palm_tree_bark_diff_1k.jpg",
        SIZE,
    ),
    ("palm_bark", "flora/palm-bark/palm_bark_diff_1k.jpg", SIZE),
    (
        "green_stem",
        "flora/green-stem/Bark005_1K-JPG_Color.jpg",
        SMALL,
    ),
    (
        "leaf_litter",
        "flora/leaf-litter/dry_decay_leaves_diff_1k.jpg",
        SIZE,
    ),
    (
        "forest_leaves",
        "forest/pine-needles/forest_leaves_04_diff_1k.jpg",
        SIZE,
    ),
    (
        "meadow_soil",
        "flora/meadow-soil/forrest_ground_01_diff_1k.jpg",
        SIZE,
    ),
    ("wet_mud", "flora/wet-mud/mud_forest_diff_1k.jpg", SIZE),
    (
        "beach_sand",
        "coast/sandy-beach/aerial_beach_01_diff_1k.jpg",
        SIZE,
    ),
    ("moss", "forest/moss-ring/Moss002_1K-JPG_Color.jpg", SIZE),
    (
        "bark_chips",
        "flora/bark-chips/wood_chips_diff_1k.jpg",
        SIZE,
    ),
    (
        "cushion_moss",
        "flora/cushion-moss/Moss004_1K-JPG_Color.jpg",
        SMALL,
    ),
    (
        "sheet_moss",
        "flora/sheet-moss/Moss001_1K-JPG_Color.jpg",
        SMALL,
    ),
    (
        "oak_leaf",
        "flora/oak-leaf-surface/LeafSet016_crop_Color.jpg",
        SMALL,
    ),
    (
        "birch_leaf",
        "flora/birch-leaf-surface/LeafSet014_crop_Color.jpg",
        SMALL,
    ),
    (
        "ivy_leaf",
        "flora/ivy-leaf-surface/LeafSet017_crop_Color.jpg",
        SMALL,
    ),
];

fn main() -> Result<(), Box<dyn Error>> {
    let examples: PathBuf = std::env::args()
        .nth(1)
        .ok_or("give the path to seamsmith's examples folder")?
        .into();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/textures");
    std::fs::create_dir_all(&out)?;
    for (name, color, size) in SETS {
        let path = examples.join(color);
        let texture = Texture::load(&path).map_err(|e| {
            format!(
                "{}: {e}; is it a seamsmith checkout after `git lfs pull`?",
                path.display()
            )
        })?;
        let baked = bake(&texture, size);
        let path = out.join(format!("{name}.png"));
        save(&baked, &path)?;
        println!("{}", path.display());
    }

    Ok(())
}

/// The colour of `texture` with its height in alpha, `size` texels wide and high.
fn bake(texture: &Texture, size: usize) -> Image {
    let maps = material::derive(texture, &MaterialSettings::default());
    let color = &texture.color;
    let mut baked = Image::from_fn(color.width(), color.height(), |x, y| {
        let [r, g, b, _] = color.get(x, y);
        [r, g, b, maps.height.get(x, y)[0]]
    });
    while baked.width() >= 2 * size && baked.height() >= 2 * size {
        baked = baked.half();
    }

    shrink(&baked, size)
}

/// `image` squeezed to `size` by `size`, each texel the average of those it covers: for sizes
/// that are not twice the next, and for images that are not square.
fn shrink(image: &Image, size: usize) -> Image {
    let (width, height) = (image.width(), image.height());
    let span = |i: usize, across: usize| {
        i * across / size..((i + 1) * across / size).max(i * across / size + 1)
    };
    Image::from_fn(size, size, |x, y| {
        let (columns, rows) = (span(x, width), span(y, height));
        let mut sum = [0.0; 4];
        let mut count = 0.0;
        for row in rows {
            for column in columns.clone() {
                for (sum, channel) in sum.iter_mut().zip(image.get(column, row)) {
                    *sum += channel;
                }
                count += 1.0;
            }
        }
        sum.map(|c| c / count)
    })
}

/// Bits kept of each colour channel: photos are grainy enough to hide the steps, and the PNGs get
/// much smaller.
const COLOR_BITS: u32 = 5;
/// Bits kept of the height, from which fauna derives the normals: more than of colour, since steps
/// in it would show as ridges.
const HEIGHT_BITS: u32 = 7;

/// Write `image` to `path` as an sRGB PNG with [`COLOR_BITS`] and [`HEIGHT_BITS`], squeezed by
/// oxipng: the textures go into the repository and into every build for the web.
fn save(image: &Image, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut texels = image.to_rgba8_srgb();
    for texel in texels.as_chunks_mut::<4>().0 {
        let [red, green, blue, height] = *texel;
        *texel = [
            keep(red, COLOR_BITS),
            keep(green, COLOR_BITS),
            keep(blue, COLOR_BITS),
            keep(height, HEIGHT_BITS),
        ];
    }
    let mut png = Vec::new();
    let size = |n: usize| u32::try_from(n);
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            &texels,
            size(image.width())?,
            size(image.height())?,
            ExtendedColorType::Rgba8,
        )?;
    let mut options = oxipng::Options::from_preset(4);
    options.deflater = oxipng::Deflater::Zopfli(oxipng::ZopfliOptions::default());
    std::fs::write(path, oxipng::optimize_from_memory(&png, &options)?)?;

    Ok(())
}

/// `value` with only its highest `bits`, in the middle of the step it stands for.
fn keep(value: u8, bits: u32) -> u8 {
    let step = 1u16 << (8 - bits);
    let kept = u16::from(value) / step * step + step / 2;
    u8::try_from(kept.min(255)).unwrap_or(u8::MAX)
}
