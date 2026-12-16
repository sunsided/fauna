//! Flowers.

use super::{Bark, Flower, Habit, Head, Leaf, LeafShape, Palette, Species, Wind};

/// How soft flowers are in the wind.
const WIND: Wind = Wind {
    sway: 0.8,
    branch: 0.0,
    flutter: 0.3,
};

/// A clump of daisies.
#[must_use]
pub fn daisy() -> Species {
    Species {
        name: "Daisy".into(),
        habit: Habit::Flower(Flower {
            stems: 9,
            height: 0.30,
            height_spread: 0.3,
            spread: 0.09,
            radius: 0.0022,
            lean: 16.0,
            gnarl: 7.0,
            rosette: 22,
            leaves: 3,
            leaf_size: 0.085,
            leaf_angle: 55.0,
            head: Head::Rays {
                petals: 24,
                rows: 2,
                length: 0.026,
                width: 0.0085,
                open: 84.0,
                disc: 0.0095,
                nod: 14.0,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Lobed {
                lobes: 5,
                depth: 0.25,
            },
            width: 0.34,
            sprig: 1,
            fold: 0.2,
            droop: 0.3,
        },
        bark: Bark::green([0.40, 0.54, 0.22], [0.25, 0.38, 0.14]),
        palette: Palette {
            leaf: [0.34, 0.52, 0.18],
            shade: [0.18, 0.34, 0.10],
            petal: [0.97, 0.97, 0.95],
            petal_base: [0.88, 0.89, 0.80],
            disc: [0.95, 0.72, 0.10],
            ..Palette::default()
        },
        wind: WIND,
    }
}

/// A clump of poppies with wide, red cups.
#[must_use]
pub fn poppy() -> Species {
    Species {
        name: "Poppy".into(),
        habit: Habit::Flower(Flower {
            stems: 6,
            height: 0.48,
            height_spread: 0.3,
            spread: 0.08,
            radius: 0.0022,
            lean: 17.0,
            gnarl: 9.0,
            rosette: 16,
            leaves: 4,
            leaf_size: 0.15,
            leaf_angle: 46.0,
            head: Head::Rays {
                petals: 5,
                rows: 1,
                length: 0.046,
                width: 0.058,
                open: 60.0,
                disc: 0.008,
                nod: 18.0,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Lobed {
                lobes: 6,
                depth: 0.75,
            },
            width: 0.42,
            sprig: 1,
            fold: 0.15,
            droop: 0.35,
        },
        bark: Bark::green([0.44, 0.54, 0.27], [0.28, 0.38, 0.17]),
        palette: Palette {
            leaf: [0.40, 0.54, 0.26],
            shade: [0.20, 0.34, 0.14],
            petal: [0.90, 0.17, 0.09],
            petal_base: [0.32, 0.03, 0.04],
            disc: [0.20, 0.22, 0.14],
            ..Palette::default()
        },
        wind: WIND,
    }
}

/// A group of tulips.
#[must_use]
pub fn tulip() -> Species {
    Species {
        name: "Tulip".into(),
        habit: Habit::Flower(Flower {
            stems: 5,
            height: 0.40,
            height_spread: 0.15,
            spread: 0.10,
            radius: 0.0042,
            lean: 6.0,
            gnarl: 2.0,
            rosette: 11,
            leaves: 1,
            leaf_size: 0.27,
            leaf_angle: 24.0,
            head: Head::Rays {
                petals: 6,
                rows: 2,
                length: 0.066,
                width: 0.046,
                open: 34.0,
                disc: 0.006,
                nod: 4.0,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.4,
                teeth: 0,
            },
            width: 0.21,
            sprig: 1,
            fold: 0.5,
            droop: 0.35,
        },
        bark: Bark::green([0.48, 0.62, 0.33], [0.36, 0.50, 0.25]),
        palette: Palette {
            leaf: [0.38, 0.56, 0.30],
            shade: [0.20, 0.38, 0.20],
            petal: [0.91, 0.25, 0.37],
            petal_base: [0.97, 0.76, 0.36],
            disc: [0.82, 0.78, 0.32],
            ..Palette::default()
        },
        wind: Wind { sway: 0.5, ..WIND },
    }
}

/// A lavender bush in bloom.
#[must_use]
pub fn lavender() -> Species {
    Species {
        name: "Lavender".into(),
        habit: Habit::Flower(Flower {
            stems: 38,
            height: 0.52,
            height_spread: 0.2,
            spread: 0.13,
            radius: 0.0016,
            lean: 34.0,
            gnarl: 4.0,
            rosette: 90,
            leaves: 6,
            leaf_size: 0.105,
            leaf_angle: 28.0,
            head: Head::Spike {
                blossoms: 30,
                size: 0.0155,
                share: 0.24,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.5,
                teeth: 0,
            },
            width: 0.11,
            sprig: 1,
            fold: 0.2,
            droop: 0.1,
        },
        bark: Bark::green([0.54, 0.61, 0.43], [0.38, 0.46, 0.30]),
        palette: Palette {
            leaf: [0.52, 0.60, 0.42],
            shade: [0.30, 0.40, 0.26],
            petal: [0.56, 0.43, 0.84],
            petal_base: [0.34, 0.24, 0.58],
            ..Palette::default()
        },
        wind: WIND,
    }
}

/// A single, tall sunflower.
#[must_use]
pub fn sunflower() -> Species {
    Species {
        name: "Sunflower".into(),
        habit: Habit::Flower(Flower {
            stems: 1,
            height: 1.9,
            height_spread: 0.2,
            spread: 0.0,
            radius: 0.016,
            lean: 3.0,
            gnarl: 2.5,
            rosette: 0,
            leaves: 15,
            leaf_size: 0.30,
            leaf_angle: 66.0,
            head: Head::Rays {
                petals: 38,
                rows: 2,
                length: 0.15,
                width: 0.05,
                open: 80.0,
                disc: 0.12,
                nod: 62.0,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.28,
                teeth: 12,
            },
            width: 0.72,
            sprig: 1,
            fold: 0.25,
            droop: 0.55,
        },
        bark: Bark::green([0.50, 0.60, 0.28], [0.34, 0.44, 0.18]),
        palette: Palette {
            leaf: [0.38, 0.54, 0.18],
            shade: [0.20, 0.36, 0.10],
            petal: [0.98, 0.76, 0.08],
            petal_base: [0.88, 0.52, 0.05],
            disc: [0.30, 0.18, 0.08],
            ..Palette::default()
        },
        wind: Wind { sway: 0.35, ..WIND },
    }
}
