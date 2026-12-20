//! Biomes: which plants grow together, and how densely.

use crate::floor::Floor;
use crate::species::{self, Species};

/// Plants of one species in a [`Biome`].
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Stand {
    /// The species. Trees, bushes and flowers.
    pub species: Species,
    /// Plants per hectare (100 m by 100 m), where they grow densest.
    pub density: f32,
    /// 0 for evenly spread plants, 1 for groups with empty ground between them.
    pub clumping: f32,
    /// The size of the smallest and the largest plants relative to the species'.
    pub scale: [f32; 2],
    /// Plants that grow together in one clump on average, drawn as one, as ferns do in patches; 1
    /// for plants that stand alone. Clumps differ in size. [`Self::density`] still counts plants.
    #[cfg_attr(feature = "serde", serde(default = "alone"))]
    pub clump: u32,
}

/// [`Stand::clump`] for plants that stand alone.
#[cfg(feature = "serde")]
const fn alone() -> u32 {
    1
}

/// What grows in a kind of landscape.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Biome {
    /// Its name.
    pub name: String,
    /// Trees, bushes and flowers.
    pub stands: Vec<Stand>,
    /// What covers the ground between them.
    pub grass: Option<Species>,
    /// What the ground looks like.
    pub floor: Floor,
}

/// A stand with sizes from 70 % to 125 %.
const fn stand(species: Species, density: f32, clumping: f32) -> Stand {
    Stand {
        species,
        density,
        clumping,
        scale: [0.7, 1.25],
        clump: 1,
    }
}

/// `stand` in clumps of about `members` plants.
fn clumped(stand: Stand, members: u32) -> Stand {
    Stand {
        clump: members,
        ..stand
    }
}

/// A stand of ferns in patches of about a dozen.
fn ferns(density: f32) -> Stand {
    clumped(stand(species::fern(), density, 0.8), 12)
}

/// Oaks and birches with bushes, ferns and mushrooms below.
#[must_use]
pub fn woodland() -> Biome {
    Biome {
        name: "Woodland".into(),
        stands: vec![
            stand(species::oak(), 110.0, 0.4),
            stand(species::birch(), 90.0, 0.8),
            stand(species::hazel(), 90.0, 0.7),
            ferns(2200.0),
            stand(species::fly_agaric(), 150.0, 0.9),
            stand(species::porcini(), 150.0, 0.9),
        ],
        grass: Some(species::lawn()),
        floor: Floor::Litter,
    }
}

/// Spruces close to each other, with mushrooms between them.
#[must_use]
pub fn taiga() -> Biome {
    Biome {
        name: "Taiga".into(),
        stands: vec![
            stand(species::spruce(), 330.0, 0.5),
            stand(species::birch(), 25.0, 0.9),
            ferns(1300.0),
            stand(species::porcini(), 150.0, 0.9),
            stand(species::chanterelle(), 250.0, 0.9),
        ],
        grass: Some(species::lawn()),
        floor: Floor::Needles,
    }
}

/// High grass with flowers and a tree here and there.
#[must_use]
pub fn meadows() -> Biome {
    Biome {
        name: "Meadows".into(),
        stands: vec![
            stand(species::oak(), 3.0, 0.2),
            stand(species::boxwood(), 12.0, 0.9),
            clumped(stand(species::daisy(), 3000.0, 0.9), 10),
            clumped(stand(species::poppy(), 2200.0, 0.95), 7),
            clumped(stand(species::lavender(), 900.0, 0.95), 4),
        ],
        grass: Some(species::meadow()),
        floor: Floor::Soil,
    }
}

/// Willows and reed on wet ground.
#[must_use]
pub fn wetland() -> Biome {
    Biome {
        name: "Wetland".into(),
        stands: vec![
            stand(species::willow(), 22.0, 0.7),
            stand(species::hazel(), 30.0, 0.8),
            ferns(1300.0),
        ],
        grass: Some(species::reed()),
        floor: Floor::Mud,
    }
}

/// Palms on dry, open ground.
#[must_use]
pub fn palm_grove() -> Biome {
    Biome {
        name: "Palm grove".into(),
        stands: vec![
            stand(species::palm(), 60.0, 0.9),
            stand(species::boxwood(), 40.0, 0.8),
            stand(species::sunflower(), 300.0, 0.97),
        ],
        grass: Some(species::bunchgrass()),
        floor: Floor::Sand,
    }
}

/// Cacti and pale grass on sand.
#[must_use]
pub fn desert() -> Biome {
    Biome {
        name: "Desert".into(),
        stands: vec![
            stand(species::saguaro(), 20.0, 0.6),
            stand(species::organ_pipe(), 10.0, 0.8),
            stand(species::barrel_cactus(), 50.0, 0.85),
        ],
        grass: Some(species::dune_grass()),
        floor: Floor::Sand,
    }
}

impl Biome {
    /// All biomes that come with the crate.
    #[must_use]
    pub fn presets() -> Vec<Self> {
        vec![
            woodland(),
            taiga(),
            meadows(),
            wetland(),
            palm_grove(),
            desert(),
        ]
    }
}
