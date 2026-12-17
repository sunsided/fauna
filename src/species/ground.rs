//! Moss and grass.

use super::{Bark, Grass, Habit, Leaf, LeafShape, Moss, Palette, Species, Wind};

/// The leaf of plants that have none of their own.
const NO_LEAF: Leaf = Leaf {
    shape: LeafShape::Oval {
        widest: 0.4,
        teeth: 0,
    },
    width: 0.1,
    sprig: 1,
    fold: 0.0,
    droop: 0.0,
};

/// Moss `name` that grows like `moss`.
fn moss(name: &str, moss: Moss, palette: Palette) -> Species {
    Species {
        name: name.into(),
        habit: Habit::Moss(moss),
        leaf: NO_LEAF,
        bark: Bark::green(palette.leaf, palette.shade),
        palette,
        wind: Wind {
            sway: 0.0,
            branch: 0.0,
            flutter: 0.0,
        },
    }
}

/// Flat moss that spreads over stone and wood.
#[must_use]
pub fn sheet_moss() -> Species {
    let growth = Moss {
        radius: 0.6,
        pile: 0.016,
        cushion: 0.012,
        cushion_size: 0.14,
        cover: 0.72,
        skyward: 0.3,
    };
    let palette = Palette {
        leaf: [0.50, 0.60, 0.18],
        shade: [0.17, 0.25, 0.07],
        accent: [0.62, 0.62, 0.24],
        ..Palette::default()
    };

    moss("Sheet moss", growth, palette)
}

/// Round, dense cushions.
#[must_use]
pub fn cushion_moss() -> Species {
    let growth = Moss {
        radius: 0.45,
        pile: 0.011,
        cushion: 0.075,
        cushion_size: 0.20,
        cover: 0.55,
        skyward: 0.75,
    };
    let palette = Palette {
        leaf: [0.44, 0.62, 0.28],
        shade: [0.14, 0.28, 0.12],
        accent: [0.56, 0.68, 0.36],
        ..Palette::default()
    };

    moss("Cushion moss", growth, palette)
}

/// Grass `name` that grows like `grass`.
fn grass(name: &str, grass: Grass, palette: Palette, wind: f32) -> Species {
    Species {
        name: name.into(),
        habit: Habit::Grass(grass),
        leaf: NO_LEAF,
        bark: Bark::green(palette.leaf, palette.shade),
        palette,
        wind: Wind {
            sway: wind,
            branch: 0.0,
            flutter: wind,
        },
    }
}

/// Short, even grass.
#[must_use]
pub fn lawn() -> Species {
    let growth = Grass {
        density: 900.0,
        height: 0.09,
        height_spread: 0.25,
        width: 0.006,
        bend: 0.35,
        clumping: 0.1,
    };
    let palette = Palette {
        leaf: [0.42, 0.62, 0.20],
        shade: [0.12, 0.25, 0.07],
        accent: [0.58, 0.66, 0.28],
        ..Palette::default()
    };

    grass("Lawn", growth, palette, 0.25)
}

/// Tall, uneven grass with dry blades in between.
#[must_use]
pub fn meadow() -> Species {
    let growth = Grass {
        density: 420.0,
        height: 0.42,
        height_spread: 0.5,
        width: 0.009,
        bend: 0.65,
        clumping: 0.6,
    };
    let palette = Palette {
        leaf: [0.50, 0.62, 0.24],
        shade: [0.14, 0.24, 0.08],
        accent: [0.78, 0.70, 0.40],
        accent_share: 0.22,
        ..Palette::default()
    };

    grass("Meadow", growth, palette, 0.6)
}

/// Reed: tall, stiff blades in dense stands.
#[must_use]
pub fn reed() -> Species {
    let growth = Grass {
        density: 110.0,
        height: 1.7,
        height_spread: 0.3,
        width: 0.022,
        bend: 0.35,
        clumping: 0.75,
    };
    let palette = Palette {
        leaf: [0.52, 0.60, 0.30],
        shade: [0.20, 0.27, 0.12],
        accent: [0.76, 0.66, 0.42],
        accent_share: 0.35,
        ..Palette::default()
    };

    grass("Reed", growth, palette, 0.5)
}

/// Tall, pale grass in sparse clumps, as on dunes.
#[must_use]
pub fn dune_grass() -> Species {
    let growth = Grass {
        density: 70.0,
        height: 0.7,
        height_spread: 0.45,
        width: 0.006,
        bend: 0.55,
        clumping: 0.95,
    };
    let palette = Palette {
        leaf: [0.70, 0.68, 0.42],
        shade: [0.30, 0.32, 0.16],
        accent: [0.85, 0.78, 0.52],
        accent_share: 0.45,
        ..Palette::default()
    };

    grass("Dune grass", growth, palette, 0.7)
}

/// Short, dry tufts with bare ground between them.
#[must_use]
pub fn bunchgrass() -> Species {
    let growth = Grass {
        density: 260.0,
        height: 0.25,
        height_spread: 0.4,
        width: 0.004,
        bend: 0.6,
        clumping: 0.9,
    };
    let palette = Palette {
        leaf: [0.72, 0.62, 0.36],
        shade: [0.28, 0.26, 0.14],
        accent: [0.86, 0.76, 0.50],
        accent_share: 0.5,
        ..Palette::default()
    };

    grass("Bunchgrass", growth, palette, 0.5)
}
