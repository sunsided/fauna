//! Bushes and ferns.

#![expect(clippy::too_many_lines, reason = "each function is a table of numbers")]

use super::{
    Bark, BarkKind, Branching, Crown, Foliage, Habit, Leaf, LeafShape, Level, Palette, Species,
    Wind,
};

/// A dense, round bush with small, dark leaves.
#[must_use]
pub fn boxwood() -> Species {
    Species {
        name: "Boxwood".into(),
        habit: Habit::Branching(Branching {
            height: 1.1,
            height_spread: 0.2,
            radius: 0.022,
            flare: 0.2,
            trunks: 11,
            lean: 52.0,
            crown: Crown::Round,
            levels: vec![
                Level {
                    lift: 0.35,
                    gnarl: 14.0,
                    segments: 5,
                    ..Level::TRUNK
                },
                Level {
                    count: 14,
                    start: 0.15,
                    length: 0.42,
                    length_spread: 0.25,
                    angle: 55.0,
                    angle_top: 30.0,
                    radius: 0.5,
                    lift: 0.2,
                    gnarl: 14.0,
                    segments: 3,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 1,
                count: 14,
                start: 0.1,
                angle: 48.0,
                flat: false,
                size: 0.15,
                size_spread: 0.25,
                skyward: 0.4,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.5,
                teeth: 0,
            },
            width: 0.55,
            sprig: 13,
            fold: 0.1,
            droop: 0.1,
        },
        bark: Bark {
            kind: BarkKind::Furrowed,
            light: [0.50, 0.43, 0.32],
            dark: [0.24, 0.19, 0.14],
            tile: 0.5,
            moss: 0.1,
        },
        palette: Palette {
            leaf: [0.32, 0.48, 0.17],
            shade: [0.10, 0.22, 0.08],
            accent: [0.52, 0.62, 0.24],
            accent_share: 0.18,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.1,
            branch: 0.25,
            flutter: 0.3,
        },
    }
}

/// A tall, open bush with broad leaves on many stems.
#[must_use]
pub fn hazel() -> Species {
    Species {
        name: "Hazel".into(),
        habit: Habit::Branching(Branching {
            height: 3.4,
            height_spread: 0.2,
            radius: 0.035,
            flare: 0.2,
            trunks: 9,
            lean: 30.0,
            crown: Crown::Round,
            levels: vec![
                Level {
                    lift: 0.2,
                    gnarl: 7.0,
                    segments: 7,
                    ..Level::TRUNK
                },
                Level {
                    count: 13,
                    start: 0.22,
                    length: 0.34,
                    length_spread: 0.3,
                    angle: 55.0,
                    angle_top: 32.0,
                    radius: 0.45,
                    lift: 0.0,
                    gnarl: 12.0,
                    segments: 4,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 1,
                count: 11,
                start: 0.12,
                angle: 55.0,
                flat: false,
                size: 0.30,
                size_spread: 0.3,
                skyward: 0.6,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.55,
                teeth: 11,
            },
            width: 0.82,
            sprig: 4,
            fold: 0.12,
            droop: 0.35,
        },
        bark: Bark {
            kind: BarkKind::Papery,
            light: [0.50, 0.41, 0.31],
            dark: [0.28, 0.21, 0.15],
            tile: 0.6,
            moss: 0.1,
        },
        palette: Palette {
            leaf: [0.46, 0.60, 0.22],
            shade: [0.20, 0.35, 0.12],
            accent: [0.72, 0.66, 0.26],
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.2,
            branch: 0.4,
            flutter: 0.6,
        },
    }
}

/// A fern: a rosette of arching fronds.
#[must_use]
pub fn fern() -> Species {
    Species {
        name: "Fern".into(),
        habit: Habit::Branching(Branching {
            height: 0.07,
            height_spread: 0.1,
            radius: 0.03,
            flare: 0.0,
            trunks: 1,
            lean: 0.0,
            crown: Crown::Column,
            levels: vec![
                Level {
                    lift: 0.0,
                    gnarl: 0.0,
                    segments: 2,
                    ..Level::TRUNK
                },
                Level {
                    count: 17,
                    start: 0.3,
                    length: 12.5,
                    length_spread: 0.22,
                    angle: 66.0,
                    angle_top: 14.0,
                    radius: 0.14,
                    lift: -0.85,
                    gnarl: 3.0,
                    segments: 9,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 1,
                count: 44,
                start: 0.16,
                angle: 72.0,
                flat: true,
                size: 0.17,
                size_spread: 0.05,
                skyward: 0.75,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Lobed {
                lobes: 11,
                depth: 0.8,
            },
            width: 0.27,
            sprig: 1,
            fold: 0.1,
            droop: 0.3,
        },
        bark: Bark::green([0.46, 0.44, 0.20], [0.28, 0.22, 0.11]),
        palette: Palette {
            leaf: [0.42, 0.62, 0.20],
            shade: [0.15, 0.32, 0.09],
            accent: [0.60, 0.64, 0.24],
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.0,
            branch: 0.35,
            flutter: 0.25,
        },
    }
}
