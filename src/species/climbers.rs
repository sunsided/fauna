//! Plants that grow on walls, rocks and trees.

use super::{Bark, BarkKind, Climber, Habit, Leaf, LeafShape, Palette, Species, Wind};

/// Common ivy: covers a wall with overlapping leaves.
#[must_use]
pub fn ivy() -> Species {
    Species {
        name: "Ivy".into(),
        habit: Habit::Climber(Climber {
            shoots: 5,
            length: 4.2,
            internode: 0.048,
            radius: 0.011,
            climb: 0.30,
            wander: 26.0,
            branching: 0.15,
            hang: false,
            crowding: 4,
            leaf_size: 0.13,
            leaf_young: 0.35,
            petiole: 0.0,
            roots: 0.0,
        }),
        leaf: Leaf {
            shape: LeafShape::Palmate {
                lobes: 5,
                depth: 0.5,
            },
            width: 1.0,
            sprig: 1,
            fold: 0.16,
            droop: 0.3,
        },
        bark: Bark {
            kind: BarkKind::Furrowed,
            light: [0.46, 0.38, 0.29],
            dark: [0.24, 0.18, 0.13],
            tile: 0.4,
            moss: 0.0,
        },
        palette: Palette {
            leaf: [0.26, 0.45, 0.26],
            shade: [0.09, 0.22, 0.12],
            accent: [0.50, 0.62, 0.36],
            accent_share: 0.2,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.0,
            branch: 0.0,
            flutter: 0.35,
        },
    }
}

/// Monstera deliciosa: few thick stems with large leaves, which split as they age.
#[must_use]
pub fn monstera() -> Species {
    Species {
        name: "Monstera deliciosa".into(),
        habit: Habit::Climber(Climber {
            shoots: 2,
            length: 2.6,
            internode: 0.125,
            radius: 0.021,
            climb: 0.75,
            wander: 13.0,
            branching: 0.035,
            hang: false,
            crowding: 4,
            leaf_size: 0.56,
            leaf_young: 0.32,
            petiole: 0.46,
            roots: 0.35,
        }),
        leaf: Leaf {
            shape: LeafShape::Split { splits: 4 },
            width: 0.95,
            sprig: 1,
            fold: 0.10,
            droop: 0.22,
        },
        bark: Bark::green([0.40, 0.51, 0.25], [0.25, 0.32, 0.16]),
        palette: Palette {
            leaf: [0.21, 0.45, 0.26],
            shade: [0.06, 0.24, 0.13],
            accent: [0.46, 0.64, 0.38],
            accent_share: 0.1,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.0,
            branch: 0.1,
            flutter: 0.15,
        },
    }
}

/// A liana: long, woody vines that hang from where they lose their hold.
#[must_use]
pub fn liana() -> Species {
    Species {
        name: "Liana".into(),
        habit: Habit::Climber(Climber {
            shoots: 7,
            length: 7.5,
            internode: 0.12,
            radius: 0.021,
            climb: 0.8,
            wander: 22.0,
            branching: 0.05,
            hang: true,
            crowding: 5,
            leaf_size: 0.14,
            leaf_young: 0.5,
            petiole: 0.0,
            roots: 0.04,
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.35,
                teeth: 0,
            },
            width: 0.6,
            sprig: 1,
            fold: 0.2,
            droop: 0.4,
        },
        bark: Bark {
            kind: BarkKind::Furrowed,
            light: [0.45, 0.35, 0.25],
            dark: [0.20, 0.14, 0.10],
            tile: 0.5,
            moss: 0.3,
        },
        palette: Palette {
            leaf: [0.34, 0.54, 0.32],
            shade: [0.13, 0.29, 0.16],
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.0,
            branch: 0.6,
            flutter: 0.4,
        },
    }
}
