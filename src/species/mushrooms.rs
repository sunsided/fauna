//! Mushrooms.

use super::{Bark, BarkKind, Habit, Leaf, LeafShape, Mushroom, Palette, Species, Wind};

/// Mushrooms do not move in the wind.
const STIFF: Wind = Wind {
    sway: 0.0,
    branch: 0.0,
    flutter: 0.0,
};

/// Mushrooms have no leaves; this is what a species needs all the same.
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

/// A pale, smooth stalk.
const fn stalk(light: [f32; 3], dark: [f32; 3]) -> Bark {
    Bark {
        kind: BarkKind::Smooth,
        light,
        dark,
        tile: 0.08,
        moss: 0.0,
    }
}

/// Fly agaric: a red cap with white spots on a white stalk.
#[must_use]
pub fn fly_agaric() -> Species {
    Species {
        name: "Fly agaric".into(),
        habit: Habit::Mushroom(Mushroom {
            count: 3,
            spread: 0.12,
            height: 0.14,
            size_spread: 0.3,
            radius: 0.011,
            cap: 0.055,
            rise: 0.45,
            lean: 12.0,
            spots: 0.7,
        }),
        leaf: NO_LEAF,
        bark: stalk([0.93, 0.92, 0.86], [0.78, 0.76, 0.68]),
        palette: Palette {
            petal: [0.82, 0.10, 0.05],
            petal_base: [0.90, 0.38, 0.10],
            accent: [0.96, 0.95, 0.90],
            disc: [0.95, 0.94, 0.88],
            ..Palette::default()
        },
        wind: STIFF,
    }
}

/// Porcini: a thick bulbous stalk under a brown cap.
#[must_use]
pub fn porcini() -> Species {
    Species {
        name: "Porcini".into(),
        habit: Habit::Mushroom(Mushroom {
            count: 2,
            spread: 0.1,
            height: 0.09,
            size_spread: 0.35,
            radius: 0.022,
            cap: 0.07,
            rise: 0.5,
            lean: 8.0,
            spots: 0.0,
        }),
        leaf: NO_LEAF,
        bark: stalk([0.86, 0.80, 0.66], [0.66, 0.58, 0.44]),
        palette: Palette {
            petal: [0.40, 0.24, 0.12],
            petal_base: [0.56, 0.38, 0.20],
            accent: [0.40, 0.24, 0.12],
            disc: [0.86, 0.80, 0.52],
            ..Palette::default()
        },
        wind: STIFF,
    }
}

/// Chanterelles: small yellow funnels in a group.
#[must_use]
pub fn chanterelle() -> Species {
    Species {
        name: "Chanterelle".into(),
        habit: Habit::Mushroom(Mushroom {
            count: 7,
            spread: 0.14,
            height: 0.05,
            size_spread: 0.35,
            radius: 0.008,
            cap: 0.028,
            rise: -0.3,
            lean: 18.0,
            spots: 0.0,
        }),
        leaf: NO_LEAF,
        bark: stalk([0.96, 0.74, 0.22], [0.86, 0.60, 0.14]),
        palette: Palette {
            petal: [0.95, 0.68, 0.12],
            petal_base: [0.98, 0.78, 0.25],
            accent: [0.95, 0.68, 0.12],
            disc: [0.94, 0.70, 0.18],
            ..Palette::default()
        },
        wind: STIFF,
    }
}
