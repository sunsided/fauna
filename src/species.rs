//! Species: what kind of plant it is, as plain data.
//!
//! The presets cover the common plants. Change any field to get another one; with the feature
//! `serde` a species can be stored in a file.

mod bushes;
mod cacti;
mod climbers;
mod flowers;
mod ground;
mod mushrooms;
mod trees;

pub use bushes::{boxwood, fern, hazel};
pub use cacti::{barrel_cactus, organ_pipe, saguaro};
pub use climbers::{ivy, liana, monstera};
pub use flowers::{daisy, lavender, poppy, sunflower, tulip};
pub use ground::{bunchgrass, cushion_moss, dune_grass, lawn, meadow, reed, sheet_moss};
pub use mushrooms::{chanterelle, fly_agaric, porcini};
pub use trees::{birch, oak, palm, spruce, willow};

/// An sRGB colour with components from 0 to 1.
pub type Rgb = [f32; 3];

/// Derives what all parts of a species have in common.
macro_rules! data {
    ($(#[$meta:meta])* pub $kind:ident $name:ident $body:tt) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub $kind $name $body
    };
}

data! {
    /// A kind of plant. Lengths are in metres, angles in degrees.
    pub struct Species {
        /// Its name.
        pub name: String,
        /// How it grows.
        pub habit: Habit,
        /// The look of its leaves.
        pub leaf: Leaf,
        /// The look of its stems.
        pub bark: Bark,
        /// Its colours.
        pub palette: Palette,
        /// How it moves in the wind.
        pub wind: Wind,
    }
}

data! {
    /// How a plant grows.
    pub enum Habit {
        /// Trees, bushes and ferns: stems on stems.
        Branching(Branching),
        /// Flowers.
        Flower(Flower),
        /// Vines that grow on a surface.
        Climber(Climber),
        /// Moss that covers a surface.
        Moss(Moss),
        /// Grass, which the GPU grows by itself.
        Grass(Grass),
        /// Mushrooms: caps on stalks.
        Mushroom(Mushroom),
        /// Cacti: ribbed columns with round tops.
        Cactus(Cactus),
    }
}

data! {
    /// A clump of mushrooms. The stalks take their look from the bark; the caps are
    /// [`Palette::petal`] in the middle and [`Palette::petal_base`] at the rim, with spots of
    /// [`Palette::accent`], and the gills below are [`Palette::disc`].
    pub struct Mushroom {
        /// Number of mushrooms in a clump.
        pub count: u32,
        /// Radius of the ground that the clump grows on.
        pub spread: f32,
        /// Height of a stalk.
        pub height: f32,
        /// Share by which the sizes differ between mushrooms.
        pub size_spread: f32,
        /// Radius of a stalk.
        pub radius: f32,
        /// Radius of a cap.
        pub cap: f32,
        /// Height of the middle of a cap over its rim, as a share of its radius. Below 0 the
        /// cap is a funnel.
        pub rise: f32,
        /// How far the outer stalks lean outwards.
        pub lean: f32,
        /// How much of a cap has spots, from 0 to 1.
        pub spots: f32,
    }
}

data! {
    /// A cactus: a ribbed column with a round top, and arms that grow out from it and bend up. The
    /// stems take their look from the bark, best [`BarkKind::Spiny`].
    pub struct Cactus {
        /// Height of the column, without its arms.
        pub height: f32,
        /// Share by which the height differs between plants.
        pub height_spread: f32,
        /// Radius of the column.
        pub radius: f32,
        /// Share by which the column is wider in the middle than at its foot and top, like a barrel.
        pub swell: f32,
        /// Number of ribs along the stems. Below 3 the stems are round.
        pub ribs: u32,
        /// Depth of the grooves between the ribs, as a share of the radius.
        pub groove: f32,
        /// Number of arms, at most.
        pub arms: u32,
        /// Where on the column the arms start, lowest and highest, as shares of its height.
        pub arm_place: [f32; 2],
        /// Radius of an arm, as a share of the column's.
        pub arm_radius: f32,
        /// Height that an arm reaches over its start, as a share of the column's height.
        pub arm_length: f32,
        /// How far the column leans.
        pub lean: f32,
    }
}

data! {
    /// The growth of trees and bushes.
    pub struct Branching {
        /// Height of the plant.
        pub height: f32,
        /// Share by which the height differs between plants.
        pub height_spread: f32,
        /// Radius of the trunk at the ground.
        pub radius: f32,
        /// How much the trunk widens at the ground, as a share of `radius`.
        pub flare: f32,
        /// Number of trunks.
        pub trunks: u32,
        /// How far several trunks lean outwards.
        pub lean: f32,
        /// The outline of the crown.
        pub crown: Crown,
        /// The trunk, its branches, their twigs and so on.
        pub levels: Vec<Level>,
        /// Where the leaves are.
        pub foliage: Foliage,
    }
}

data! {
    /// The outline of a crown: how long the branches are from its bottom to its top.
    #[derive(Copy, Eq)]
    pub enum Crown {
        /// The same length everywhere.
        Column,
        /// Widest in the middle.
        Round,
        /// Widest below the middle, like half a ball.
        Dome,
        /// Widest at the bottom.
        Cone,
        /// Widest at the top.
        Vase,
    }
}

data! {
    /// Stems of one generation. The first level of a plant is the trunk, for which only the
    /// fields on its own shape count.
    pub struct Level {
        /// Number of these stems on each parent.
        pub count: u32,
        /// Where on the parent they start, as a share of its length.
        pub start: f32,
        /// How many grow at the same height. 1 for a spiral.
        pub whorl: u32,
        /// Whether they grow to the left and right only, like the leaflets of a fern.
        pub flat: bool,
        /// Length as a share of the parent's.
        pub length: f32,
        /// Share by which the length differs.
        pub length_spread: f32,
        /// Angle to the parent at the lowest of these stems.
        pub angle: f32,
        /// Angle to the parent at the highest.
        pub angle_top: f32,
        /// Radius as a share of the parent's at that place.
        pub radius: f32,
        /// How strongly the stem bends up to the light, or down with its weight if negative.
        pub lift: f32,
        /// How crooked it is: the largest random bend per segment.
        pub gnarl: f32,
        /// Number of straight pieces.
        pub segments: u32,
    }
}

data! {
    /// Where leaves grow on a tree or bush.
    pub struct Foliage {
        /// The first level with leaves. The trunk is level 0.
        pub level: u32,
        /// Number of leaves on each stem.
        pub count: u32,
        /// Where on the stem they start, as a share of its length.
        pub start: f32,
        /// Angle between leaf and stem.
        pub angle: f32,
        /// Whether leaves grow to the left and right only.
        pub flat: bool,
        /// Length of a leaf.
        pub size: f32,
        /// Share by which the length differs.
        pub size_spread: f32,
        /// How much leaves turn to the sky, from 0 to 1.
        pub skyward: f32,
    }
}

data! {
    /// The growth of flowers.
    pub struct Flower {
        /// Number of flower stems.
        pub stems: u32,
        /// Height of the stems.
        pub height: f32,
        /// Share by which the height differs.
        pub height_spread: f32,
        /// Radius of the ground that the stems come from.
        pub spread: f32,
        /// Radius of a stem.
        pub radius: f32,
        /// How far the stems lean outwards.
        pub lean: f32,
        /// How crooked they are.
        pub gnarl: f32,
        /// Leaves around the base of the plant.
        pub rosette: u32,
        /// Leaves on each stem.
        pub leaves: u32,
        /// Length of the leaves.
        pub leaf_size: f32,
        /// Angle between the leaves and the stem.
        pub leaf_angle: f32,
        /// What is on top.
        pub head: Head,
    }
}

data! {
    /// What a flower stem ends in.
    pub enum Head {
        /// Petals around a middle.
        Rays {
            /// Number of petals.
            petals: u32,
            /// Number of rows that the petals stand in.
            rows: u32,
            /// Length of a petal.
            length: f32,
            /// Width of a petal.
            width: f32,
            /// Angle between the petals and the stem: 0 for closed, 90 for flat.
            open: f32,
            /// Radius of the middle.
            disc: f32,
            /// How far the head nods to the side.
            nod: f32,
        },
        /// Many small blossoms along the top of the stem.
        Spike {
            /// Number of blossoms.
            blossoms: u32,
            /// Length of a blossom.
            size: f32,
            /// The share of the stem that they cover.
            share: f32,
        },
    }
}

data! {
    /// The growth of climbing plants.
    pub struct Climber {
        /// Number of shoots from the root.
        pub shoots: u32,
        /// Length of the longest shoot.
        pub length: f32,
        /// Distance between two leaves.
        pub internode: f32,
        /// Radius of the oldest part of a vine.
        pub radius: f32,
        /// How strongly it grows up.
        pub climb: f32,
        /// How far it strays from its way at each leaf.
        pub wander: f32,
        /// The chance for a new shoot at each leaf.
        pub branching: f32,
        /// What a shoot does where there is nothing to hold on to: hang on until its length is
        /// used up if `true`, stop after a short droop if `false`.
        pub hang: bool,
        /// How many leaves can grow on the same spot.
        pub crowding: u32,
        /// Length of a fully grown leaf.
        pub leaf_size: f32,
        /// Length of a leaf at the tip of a shoot, as a share of the fully grown.
        pub leaf_young: f32,
        /// Length of the leaf stalks.
        pub petiole: f32,
        /// The chance for an aerial root at each leaf.
        pub roots: f32,
    }
}

data! {
    /// The growth of moss.
    pub struct Moss {
        /// Radius of the patch.
        pub radius: f32,
        /// Length of the strands.
        pub pile: f32,
        /// Height of the cushions below the strands.
        pub cushion: f32,
        /// Size of the cushions.
        pub cushion_size: f32,
        /// The share of the patch that is covered.
        pub cover: f32,
        /// How much it prefers surfaces that face up, from 0 to 1.
        pub skyward: f32,
    }
}

data! {
    /// The growth of grass.
    pub struct Grass {
        /// Number of blades per square metre.
        pub density: f32,
        /// Height of the blades.
        pub height: f32,
        /// Share by which the height differs.
        pub height_spread: f32,
        /// Width of a blade at its base.
        pub width: f32,
        /// How far the blades bend over, from 0 to 1.
        pub bend: f32,
        /// How much blades stand in tufts, from 0 to 1.
        pub clumping: f32,
    }
}

data! {
    /// The look of a leaf, or of a sprig with several.
    pub struct Leaf {
        /// The outline of a leaf.
        pub shape: LeafShape,
        /// Width of the outline as a share of its length.
        pub width: f32,
        /// Number of leaves on one card. Above 1, a card shows a twig with leaves, so a tree
        /// needs far fewer triangles than leaves.
        pub sprig: u32,
        /// How far a leaf is folded along its middle, from 0 to 1.
        pub fold: f32,
        /// How far its tip hangs down, from 0 to 1.
        pub droop: f32,
    }
}

data! {
    /// The outline of a leaf.
    #[derive(Copy)]
    pub enum LeafShape {
        /// An oval with a tip.
        Oval {
            /// Where it is widest, from 0 at the base to 1 at the tip.
            widest: f32,
            /// Number of teeth on each side. 0 for a smooth edge.
            teeth: u32,
        },
        /// Rounded lobes on both sides, like oak.
        Lobed {
            /// Number of lobes on each side.
            lobes: u32,
            /// How deep the cuts between them are, from 0 to 1.
            depth: f32,
        },
        /// Pointed lobes around the stalk, like ivy.
        Palmate {
            /// Number of lobes.
            lobes: u32,
            /// How deep the cuts between them are, from 0 to 1.
            depth: f32,
        },
        /// A heart that gets splits and holes with age, like Monstera deliciosa.
        Split {
            /// Number of splits on each side of a fully grown leaf.
            splits: u32,
        },
        /// Needles on both sides of a twig.
        Needles {
            /// Number of needles on each side.
            count: u32,
        },
    }
}

data! {
    /// The look of stems.
    pub struct Bark {
        /// Its pattern.
        pub kind: BarkKind,
        /// Colour of the raised parts.
        pub light: Rgb,
        /// Colour of the cracks.
        pub dark: Rgb,
        /// Height of one tile of the pattern.
        pub tile: f32,
        /// How much green grows on it, from 0 to 1.
        pub moss: f32,
    }
}

data! {
    /// The pattern of bark.
    #[derive(Copy, Eq)]
    pub enum BarkKind {
        /// Deep cracks along the stem, like oak.
        Furrowed,
        /// Smooth and pale with dark marks, like birch.
        Papery,
        /// Small plates, like spruce.
        Scaly,
        /// Rings of old leaf bases, like palms.
        Ringed,
        /// Fine lines, like green stems.
        Smooth,
        /// Green skin with tufts of spines along the crest of each rib, like cacti. One tile is one
        /// rib wide.
        Spiny,
    }
}

data! {
    /// The colours of leaves and blossoms.
    pub struct Palette {
        /// Leaves in the light.
        pub leaf: Rgb,
        /// Leaves in the shade.
        pub shade: Rgb,
        /// The colour that some leaves turn to.
        pub accent: Rgb,
        /// How many do, from 0 to 1.
        pub accent_share: f32,
        /// Outer part of the petals.
        pub petal: Rgb,
        /// Inner part of the petals.
        pub petal_base: Rgb,
        /// The middle of a flower.
        pub disc: Rgb,
    }
}

data! {
    /// How a plant moves in the wind. All from 0 for stiff to 1 for soft.
    pub struct Wind {
        /// The plant as a whole.
        pub sway: f32,
        /// Its branches.
        pub branch: f32,
        /// Its leaves.
        pub flutter: f32,
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            leaf: [0.36, 0.52, 0.18],
            shade: [0.16, 0.30, 0.10],
            accent: [0.62, 0.60, 0.22],
            accent_share: 0.06,
            petal: [0.95, 0.95, 0.92],
            petal_base: [0.85, 0.86, 0.70],
            disc: [0.90, 0.68, 0.12],
        }
    }
}

impl Bark {
    /// The skin of soft green stems in `light`, with `dark` lines.
    #[must_use]
    pub const fn green(light: Rgb, dark: Rgb) -> Self {
        Self {
            kind: BarkKind::Smooth,
            light,
            dark,
            tile: 0.3,
            moss: 0.0,
        }
    }
}

impl Species {
    /// All presets.
    #[must_use]
    pub fn presets() -> Vec<Self> {
        vec![
            oak(),
            birch(),
            spruce(),
            willow(),
            palm(),
            boxwood(),
            hazel(),
            fern(),
            daisy(),
            poppy(),
            tulip(),
            lavender(),
            sunflower(),
            ivy(),
            monstera(),
            liana(),
            sheet_moss(),
            cushion_moss(),
            lawn(),
            meadow(),
            reed(),
            dune_grass(),
            bunchgrass(),
            fly_agaric(),
            porcini(),
            chanterelle(),
            saguaro(),
            organ_pipe(),
            barrel_cactus(),
        ]
    }
}
