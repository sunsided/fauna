//! Bakes the photo textures of fauna's bark, moss, leaves and floors from the CC0 example sets of
//! [seamsmith](https://github.com/sunsided/seamsmith).
//!
//! ```text
//! git clone https://github.com/sunsided/seamsmith && (cd seamsmith && git lfs pull)
//! cargo run -p fauna-bake --release -- seamsmith/examples
//! ```
//!
//! Each set becomes one PNG in `assets/textures`, [`SIZE`] texels wide, [`LEAF_SIZE`] for leaves: sRGB colour, and the
//! height of the surface in alpha, from its displacement map or, without one, from its
//! lightness. Fauna derives the normals from the height, as for its painted textures.

use std::error::Error;
use std::path::{Path, PathBuf};

use seamsmith::material::{self, MaterialSettings};
use seamsmith::{Image, Texture};

/// Width and height of a baked texture that repeats.
const SIZE: usize = 512;
/// Width and height of a baked leaf, which covers a few hundred texels on a card at most.
const LEAF_SIZE: usize = 256;

/// The name of each baked texture, the colour file of its set under seamsmith's `examples`, and
/// its width and height.
const SETS: [(&str, &str, usize); 14] = [
    (
        "oak_bark",
        "forest/mossy-oak/bark_brown_02_diff_1k.jpg",
        SIZE,
    ),
    ("pine_bark", "forest/pine-trunk/pine_bark_diff_1k.jpg", SIZE),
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
        SIZE,
    ),
    (
        "sheet_moss",
        "flora/sheet-moss/Moss001_1K-JPG_Color.jpg",
        SIZE,
    ),
    (
        "oak_leaf",
        "flora/oak-leaf-surface/LeafSet016_crop_Color.jpg",
        LEAF_SIZE,
    ),
    (
        "birch_leaf",
        "flora/birch-leaf-surface/LeafSet014_crop_Color.jpg",
        LEAF_SIZE,
    ),
    (
        "ivy_leaf",
        "flora/ivy-leaf-surface/LeafSet017_crop_Color.jpg",
        LEAF_SIZE,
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
        baked.save_png(&path, false)?;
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
