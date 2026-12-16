//! Trees.

#![expect(clippy::too_many_lines, reason = "each function is a table of numbers")]

use super::{
    Bark, BarkKind, Branching, Crown, Foliage, Habit, Leaf, LeafShape, Level, Palette, Species,
    Wind,
};

/// A broad oak with a short, thick trunk and crooked branches.
#[must_use]
pub fn oak() -> Species {
    Species {
        name: "Oak".into(),
        habit: Habit::Branching(Branching {
            height: 10.0,
            height_spread: 0.15,
            radius: 0.34,
            flare: 0.55,
            trunks: 1,
            lean: 4.0,
            crown: Crown::Round,
            levels: vec![
                Level {
                    lift: 0.25,
                    gnarl: 9.0,
                    segments: 12,
                    ..Level::TRUNK
                },
                Level {
                    count: 24,
                    start: 0.22,
                    length: 0.60,
                    length_spread: 0.2,
                    angle: 82.0,
                    angle_top: 38.0,
                    radius: 0.52,
                    lift: 0.35,
                    gnarl: 15.0,
                    segments: 7,
                    ..Level::BRANCH
                },
                Level {
                    count: 15,
                    start: 0.18,
                    length: 0.36,
                    length_spread: 0.3,
                    angle: 58.0,
                    angle_top: 36.0,
                    radius: 0.5,
                    lift: 0.15,
                    gnarl: 18.0,
                    segments: 4,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 2,
                count: 15,
                start: 0.12,
                angle: 52.0,
                flat: false,
                size: 0.44,
                size_spread: 0.25,
                skyward: 0.55,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Lobed {
                lobes: 3,
                depth: 0.8,
            },
            width: 0.58,
            sprig: 15,
            fold: 0.15,
            droop: 0.25,
        },
        bark: Bark {
            kind: BarkKind::Furrowed,
            light: [0.47, 0.40, 0.32],
            dark: [0.17, 0.13, 0.10],
            tile: 1.1,
            moss: 0.35,
        },
        palette: Palette {
            leaf: [0.40, 0.53, 0.17],
            shade: [0.17, 0.30, 0.09],
            accent: [0.66, 0.55, 0.18],
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.15,
            branch: 0.4,
            flutter: 0.5,
        },
    }
}

/// A slim birch with white bark and fine, hanging twigs.
#[must_use]
pub fn birch() -> Species {
    Species {
        name: "Birch".into(),
        habit: Habit::Branching(Branching {
            height: 11.0,
            height_spread: 0.15,
            radius: 0.13,
            flare: 0.4,
            trunks: 1,
            lean: 5.0,
            crown: Crown::Dome,
            levels: vec![
                Level {
                    lift: 0.3,
                    gnarl: 4.0,
                    segments: 12,
                    ..Level::TRUNK
                },
                Level {
                    count: 34,
                    start: 0.25,
                    length: 0.28,
                    length_spread: 0.25,
                    angle: 58.0,
                    angle_top: 26.0,
                    radius: 0.4,
                    lift: 0.1,
                    gnarl: 9.0,
                    segments: 6,
                    ..Level::BRANCH
                },
                Level {
                    count: 10,
                    start: 0.2,
                    length: 0.46,
                    length_spread: 0.3,
                    angle: 50.0,
                    angle_top: 30.0,
                    radius: 0.45,
                    lift: -1.5,
                    gnarl: 9.0,
                    segments: 5,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 2,
                count: 12,
                start: 0.1,
                angle: 42.0,
                flat: false,
                size: 0.34,
                size_spread: 0.25,
                skyward: 0.2,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.3,
                teeth: 9,
            },
            width: 0.72,
            sprig: 13,
            fold: 0.1,
            droop: 0.35,
        },
        bark: Bark {
            kind: BarkKind::Papery,
            light: [0.90, 0.88, 0.83],
            dark: [0.14, 0.12, 0.11],
            tile: 1.3,
            moss: 0.05,
        },
        palette: Palette {
            leaf: [0.50, 0.64, 0.22],
            shade: [0.24, 0.40, 0.12],
            accent: [0.86, 0.74, 0.22],
            accent_share: 0.1,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.4,
            branch: 0.7,
            flutter: 0.9,
        },
    }
}

/// A spruce: a straight trunk with whorls of branches that hang and turn up at their ends.
#[must_use]
pub fn spruce() -> Species {
    Species {
        name: "Spruce".into(),
        habit: Habit::Branching(Branching {
            height: 13.0,
            height_spread: 0.15,
            radius: 0.22,
            flare: 0.35,
            trunks: 1,
            lean: 1.0,
            crown: Crown::Cone,
            levels: vec![
                Level {
                    lift: 0.5,
                    gnarl: 1.0,
                    segments: 14,
                    ..Level::TRUNK
                },
                Level {
                    count: 130,
                    start: 0.07,
                    whorl: 5,
                    length: 0.29,
                    length_spread: 0.14,
                    angle: 102.0,
                    angle_top: 42.0,
                    radius: 0.22,
                    lift: 0.25,
                    gnarl: 5.0,
                    segments: 5,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 1,
                count: 34,
                start: 0.06,
                angle: 56.0,
                flat: true,
                size: 0.62,
                size_spread: 0.2,
                skyward: 0.65,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Needles { count: 34 },
            width: 0.5,
            sprig: 7,
            fold: 0.25,
            droop: 0.45,
        },
        bark: Bark {
            kind: BarkKind::Scaly,
            light: [0.44, 0.33, 0.26],
            dark: [0.18, 0.12, 0.09],
            tile: 0.9,
            moss: 0.2,
        },
        palette: Palette {
            leaf: [0.24, 0.40, 0.22],
            shade: [0.07, 0.17, 0.11],
            accent: [0.38, 0.52, 0.28],
            accent_share: 0.12,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.2,
            branch: 0.35,
            flutter: 0.15,
        },
    }
}

/// A weeping willow: its twigs hang down like curtains.
#[must_use]
pub fn willow() -> Species {
    Species {
        name: "Willow".into(),
        habit: Habit::Branching(Branching {
            height: 8.5,
            height_spread: 0.12,
            radius: 0.36,
            flare: 0.5,
            trunks: 1,
            lean: 6.0,
            crown: Crown::Round,
            levels: vec![
                Level {
                    lift: 0.2,
                    gnarl: 10.0,
                    segments: 9,
                    ..Level::TRUNK
                },
                Level {
                    count: 18,
                    start: 0.3,
                    length: 0.52,
                    length_spread: 0.2,
                    angle: 56.0,
                    angle_top: 24.0,
                    radius: 0.46,
                    lift: 0.1,
                    gnarl: 12.0,
                    segments: 8,
                    ..Level::BRANCH
                },
                Level {
                    count: 20,
                    start: 0.25,
                    length: 0.85,
                    length_spread: 0.3,
                    angle: 46.0,
                    angle_top: 30.0,
                    radius: 0.22,
                    lift: -5.5,
                    gnarl: 5.0,
                    segments: 9,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 2,
                count: 17,
                start: 0.06,
                angle: 24.0,
                flat: false,
                size: 0.42,
                size_spread: 0.2,
                skyward: 0.0,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.35,
                teeth: 0,
            },
            width: 0.17,
            sprig: 12,
            fold: 0.1,
            droop: 0.2,
        },
        bark: Bark {
            kind: BarkKind::Furrowed,
            light: [0.50, 0.43, 0.33],
            dark: [0.20, 0.16, 0.12],
            tile: 1.2,
            moss: 0.3,
        },
        palette: Palette {
            leaf: [0.55, 0.66, 0.30],
            shade: [0.27, 0.40, 0.16],
            accent: [0.74, 0.72, 0.32],
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.2,
            branch: 1.0,
            flutter: 0.6,
        },
    }
}

/// A palm: one slender trunk with a crown of fronds.
#[must_use]
pub fn palm() -> Species {
    Species {
        name: "Palm".into(),
        habit: Habit::Branching(Branching {
            height: 7.5,
            height_spread: 0.25,
            radius: 0.15,
            flare: 0.6,
            trunks: 1,
            lean: 11.0,
            crown: Crown::Column,
            levels: vec![
                Level {
                    lift: 0.35,
                    gnarl: 2.5,
                    segments: 12,
                    ..Level::TRUNK
                },
                Level {
                    count: 26,
                    start: 0.975,
                    length: 0.40,
                    length_spread: 0.12,
                    angle: 112.0,
                    angle_top: 12.0,
                    radius: 0.24,
                    lift: -0.95,
                    gnarl: 2.0,
                    segments: 9,
                    ..Level::BRANCH
                },
            ],
            foliage: Foliage {
                level: 1,
                count: 72,
                start: 0.12,
                angle: 58.0,
                flat: true,
                size: 0.62,
                size_spread: 0.08,
                skyward: 0.55,
            },
        }),
        leaf: Leaf {
            shape: LeafShape::Oval {
                widest: 0.3,
                teeth: 0,
            },
            width: 0.075,
            sprig: 1,
            fold: 0.35,
            droop: 0.5,
        },
        bark: Bark {
            kind: BarkKind::Ringed,
            light: [0.56, 0.49, 0.40],
            dark: [0.27, 0.22, 0.17],
            tile: 0.8,
            moss: 0.0,
        },
        palette: Palette {
            leaf: [0.40, 0.56, 0.20],
            shade: [0.16, 0.33, 0.12],
            accent: [0.70, 0.62, 0.30],
            accent_share: 0.08,
            ..Palette::default()
        },
        wind: Wind {
            sway: 0.4,
            branch: 0.6,
            flutter: 0.4,
        },
    }
}
