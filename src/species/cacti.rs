//! Cacti.

use super::{Bark, BarkKind, Cactus, Habit, Leaf, LeafShape, Palette, Species, Wind};

/// Cacti do not move in the wind.
const STIFF: Wind = Wind {
    sway: 0.0,
    branch: 0.0,
    flutter: 0.0,
};

/// Cacti have no leaves; this is what a species needs all the same.
const NO_LEAF: Leaf = Leaf {
    shape: LeafShape::Oval {
        widest: 0.5,
        teeth: 0,
    },
    width: 0.5,
    sprig: 1,
    fold: 0.0,
    droop: 0.0,
};

/// Green skin of `skin` with spines of `spines`, a tile of one rib's width.
const fn spiny(skin: [f32; 3], spines: [f32; 3], rib: f32) -> Bark {
    Bark {
        kind: BarkKind::Spiny,
        light: spines,
        dark: skin,
        tile: rib,
        moss: 0.0,
    }
}

/// A cactus called `name` that grows as `growth`.
fn cactus(name: &str, growth: Cactus, bark: Bark) -> Species {
    Species {
        name: name.into(),
        habit: Habit::Cactus(growth),
        leaf: NO_LEAF,
        bark,
        palette: Palette::default(),
        wind: STIFF,
    }
}

/// Saguaro: a tall column with a few arms that bend up.
#[must_use]
pub fn saguaro() -> Species {
    let growth = Cactus {
        height: 7.0,
        height_spread: 0.3,
        radius: 0.24,
        swell: 0.04,
        ribs: 14,
        groove: 0.12,
        arms: 4,
        arm_place: [0.35, 0.65],
        arm_radius: 0.75,
        arm_length: 0.35,
        lean: 3.0,
    };

    cactus(
        "Saguaro",
        growth,
        spiny([0.30, 0.42, 0.24], [0.84, 0.80, 0.68], 0.11),
    )
}

/// Organ pipe cactus: many thin columns that rise from near the ground.
#[must_use]
pub fn organ_pipe() -> Species {
    let growth = Cactus {
        height: 3.2,
        height_spread: 0.25,
        radius: 0.09,
        swell: 0.0,
        ribs: 12,
        groove: 0.14,
        arms: 9,
        arm_place: [0.0, 0.1],
        arm_radius: 0.95,
        arm_length: 0.85,
        lean: 6.0,
    };

    cactus(
        "Organ pipe",
        growth,
        spiny([0.33, 0.44, 0.28], [0.62, 0.56, 0.48], 0.05),
    )
}

/// Barrel cactus: a squat ball with many deep ribs and golden spines.
#[must_use]
pub fn barrel_cactus() -> Species {
    let growth = Cactus {
        height: 0.6,
        height_spread: 0.35,
        radius: 0.28,
        swell: 0.18,
        ribs: 21,
        groove: 0.16,
        arms: 0,
        arm_place: [0.0, 0.0],
        arm_radius: 0.0,
        arm_length: 0.0,
        lean: 6.0,
    };

    cactus(
        "Barrel cactus",
        growth,
        spiny([0.24, 0.40, 0.20], [0.93, 0.78, 0.32], 0.085),
    )
}
