//! Bakes the photo textures of fauna's bark and floors from the CC0 example sets of
//! [seamsmith](https://github.com/sunsided/seamsmith).
//!
//! ```text
//! git clone https://github.com/sunsided/seamsmith && (cd seamsmith && git lfs pull)
//! cargo run -p fauna-bake --release -- seamsmith/examples
//! ```
//!
//! Each set becomes one PNG in `assets/textures`, [`SIZE`] texels wide: sRGB colour, and the
//! height of the surface in alpha, from its displacement map or, without one, from its
//! lightness. Fauna derives the normals from the height, as for its painted textures.

use std::error::Error;
use std::path::{Path, PathBuf};

use seamsmith::material::{self, MaterialSettings};
use seamsmith::{Image, Texture};

/// Width and height of a baked texture.
const SIZE: usize = 512;

/// The name of each baked texture, and the colour file of its set under seamsmith's `examples`.
const SETS: [(&str, &str); 7] = [
    ("oak_bark", "forest/mossy-oak/bark_brown_02_diff_1k.jpg"),
    ("pine_bark", "forest/pine-trunk/pine_bark_diff_1k.jpg"),
    (
        "forest_leaves",
        "forest/pine-needles/forest_leaves_04_diff_1k.jpg",
    ),
    ("rocky_trail", "forest/forest-trail/rocky_trail_diff_1k.jpg"),
    (
        "mud_leaves",
        "forest/muddy-leaves/brown_mud_leaves_01_diff_1k.jpg",
    ),
    (
        "beach_sand",
        "coast/sandy-beach/aerial_beach_01_diff_1k.jpg",
    ),
    ("moss", "forest/moss-ring/Moss002_1K-JPG_Color.jpg"),
];

fn main() -> Result<(), Box<dyn Error>> {
    let examples: PathBuf = std::env::args()
        .nth(1)
        .ok_or("give the path to seamsmith's examples folder")?
        .into();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/textures");
    std::fs::create_dir_all(&out)?;
    for (name, color) in SETS {
        let baked = bake(&Texture::load(&examples.join(color))?);
        let path = out.join(format!("{name}.png"));
        baked.save_png(&path, false)?;
        println!("{}", path.display());
    }

    Ok(())
}

/// The colour of `texture` with its height in alpha, halved until it is [`SIZE`] wide.
fn bake(texture: &Texture) -> Image {
    let maps = material::derive(texture, &MaterialSettings::default());
    let color = &texture.color;
    let mut baked = Image::from_fn(color.width(), color.height(), |x, y| {
        let [r, g, b, _] = color.get(x, y);
        [r, g, b, maps.height.get(x, y)[0]]
    });
    while baked.width() > SIZE {
        baked = baked.half();
    }

    baked
}
