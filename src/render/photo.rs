//! The photos in `assets/textures`, baked by `tools/bake` from CC0 sets: sRGB colour with the
//! height of the surface in alpha, 512 texels wide.

use std::sync::LazyLock;

use crate::floor::Floor;
use crate::species::{BarkKind, Habit, LeafShape, Species};
use crate::texture::{Photo, Photos};

/// The floors, as layers of the floor's texture array, in the order of [`Floor::ALL`].
pub(super) static FLOORS: LazyLock<[Photo; Floor::ALL.len()]> = LazyLock::new(|| {
    [
        decode(include_bytes!("../../assets/textures/leaf_litter.png")),
        decode(include_bytes!("../../assets/textures/forest_leaves.png")),
        decode(include_bytes!("../../assets/textures/meadow_soil.png")),
        decode(include_bytes!("../../assets/textures/wet_mud.png")),
        decode(include_bytes!("../../assets/textures/beach_sand.png")),
        decode(include_bytes!("../../assets/textures/moss.png")),
        decode(include_bytes!("../../assets/textures/bark_chips.png")),
    ]
});

/// Cushions of moss higher than this, in metres, look like cushion moss; lower, like sheet moss.
const CUSHIONS: f32 = 0.04;

/// The photos that are laid over the textures of `species`.
pub(super) fn photos_for(species: &Species) -> Photos<'static> {
    Photos {
        bark: bark_photo(species),
        leaf: leaf_photo(species),
    }
}

/// The photo that is laid over the bark of `species`, or over its strands if it is a moss.
fn bark_photo(species: &Species) -> Option<&'static Photo> {
    static OAK: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/oak_bark.png")));
    static PINE: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/pine_bark.png")));
    static PALE: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/pale_bark.png")));
    static PALM: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/palm_trunk.png")));
    static FIBRE: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/palm_bark.png")));
    static STEM: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/green_stem.png")));
    static CUSHION: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/cushion_moss.png")));
    static SHEET: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/sheet_moss.png")));

    match &species.habit {
        Habit::Moss(growth) if growth.cushion > CUSHIONS => Some(&CUSHION),
        Habit::Moss(_) => Some(&SHEET),
        Habit::Grass(_) | Habit::Cactus(_) | Habit::Mushroom(_) => None,
        // The woody stems of climbers are fibrous.
        Habit::Climber(_) if species.bark.kind == BarkKind::Furrowed => Some(&FIBRE),
        _ => match species.bark.kind {
            BarkKind::Furrowed => Some(&OAK),
            BarkKind::Scaly => Some(&PINE),
            BarkKind::Papery => Some(&PALE),
            BarkKind::Ringed => Some(&PALM),
            BarkKind::Smooth => Some(&STEM),
            BarkKind::Spiny => None,
        },
    }
}

/// The photo that is laid over each leaf of `species`: waxy for climbers, pale for birches, fresh
/// green for the rest; none for needles.
fn leaf_photo(species: &Species) -> Option<&'static Photo> {
    static FRESH: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/oak_leaf.png")));
    static PALE: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/birch_leaf.png")));
    static WAXY: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/ivy_leaf.png")));

    match (&species.habit, species.leaf.shape, species.bark.kind) {
        (Habit::Moss(_) | Habit::Grass(_) | Habit::Cactus(_) | Habit::Mushroom(_), ..)
        | (_, LeafShape::Needles { .. }, _) => None,
        (Habit::Climber(_), ..) => Some(&WAXY),
        (_, _, BarkKind::Papery) => Some(&PALE),
        _ => Some(&FRESH),
    }
}

/// The square `png` from `assets/textures`.
fn decode(png: &[u8]) -> Photo {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("the baked textures are PNGs")
        .into_rgba8();
    debug_assert_eq!(
        image.width(),
        image.height(),
        "the baked textures are square"
    );

    Photo {
        size: image.width(),
        texels: image.pixels().map(|texel| texel.0).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floors_share_one_size() {
        let size = FLOORS[0].size;
        assert!(size.is_power_of_two());
        for photo in FLOORS.iter() {
            assert_eq!(photo.size, size);
            assert_eq!(photo.texels.len(), (size * size) as usize);
        }
    }
}
