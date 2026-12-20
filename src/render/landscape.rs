//! Endless landscapes in [`Plants`]: a [`Land`] that game-toolkit draws.

use std::ops::{Deref, DerefMut};

use game_toolkit::prelude::Graphics;

use super::grass::LawnId;
use super::{Plants, SpeciesId};
use crate::biome::Biome;
use crate::horizon::Hill;
use crate::land::{Garden, Groundwork, Land, Nursery, Placement};
use crate::seed::Seed;
use crate::species::Species;

/// A [`Land`] that grows its plants in [`Plants`]. Call [`Land::update`] with the plants once per
/// frame, before [`Plants::prepare`].
pub struct Landscape(Land<SpeciesId, LawnId>);

impl Landscape {
    /// Grow the species of `biomes` and add them to `plants`, for a view up to `reach` metres.
    /// Grows all variants and paints their textures, so do it while loading.
    pub fn new(
        gfx: &Graphics,
        plants: &mut Plants,
        biomes: &[Biome],
        seed: Seed,
        reach: f32,
    ) -> Self {
        Self(Land::new(&mut Sowing { gfx, plants }, biomes, seed, reach))
    }

    /// Grow the next species of `work` into `plants`; see [`Groundwork::step`]. Returns whether
    /// all are grown.
    pub fn grow(
        work: &mut Groundwork<SpeciesId, LawnId>,
        gfx: &Graphics,
        plants: &mut Plants,
    ) -> bool {
        work.step(&mut Sowing { gfx, plants })
    }

    /// The landscape that `work` has grown.
    #[must_use]
    pub fn from_groundwork(work: Groundwork<SpeciesId, LawnId>) -> Self {
        Self(work.finish())
    }
}

impl Deref for Landscape {
    type Target = Land<SpeciesId, LawnId>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Landscape {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// [`Plants`] while a land is made: growing needs the GPU.
struct Sowing<'a> {
    /// The GPU.
    gfx: &'a Graphics,
    /// Where the plants go.
    plants: &'a mut Plants,
}

impl Nursery for Sowing<'_> {
    type Stand = SpeciesId;
    type Lawn = LawnId;

    fn add_stand(&mut self, species: &Species, variants: &[Seed]) -> (SpeciesId, f32) {
        let id = self.plants.add_species(self.gfx, species, variants);

        (id, self.plants.largest(id))
    }

    fn add_clumps(
        &mut self,
        species: &Species,
        variants: &[Seed],
        members: u32,
    ) -> (SpeciesId, f32) {
        let id = self.plants.add_clumps(self.gfx, species, variants, members);

        (id, self.plants.largest(id))
    }

    fn set_reach(&mut self, stand: SpeciesId, metres: f32) {
        self.plants.set_reach(stand, metres);
    }

    fn add_lawn(&mut self, species: &Species, seed: Seed) -> Option<(LawnId, [f32; 2])> {
        let id = self.plants.add_lawn(self.gfx, species, seed)?;

        Some((id, self.plants.lawn_extent(id)))
    }
}

impl Garden for Plants {
    type Stand = SpeciesId;
    type Lawn = LawnId;

    fn place(&mut self, stand: SpeciesId, square: [i32; 2], placements: &[Placement]) {
        self.place_patch(stand, square, placements);
    }

    fn sow(
        &mut self,
        lawn: LawnId,
        square: [i32; 2],
        height: &dyn Fn(f32, f32) -> f32,
        grows: &dyn Fn(f32, f32) -> bool,
    ) {
        self.sow_patch(lawn, square, height, grows);
    }

    fn unsow(&mut self, lawn: LawnId, square: [i32; 2]) {
        self.remove_grass(lawn, square);
    }

    fn set_hills(&mut self, hills: Vec<Hill>) {
        Plants::set_hills(self, hills);
    }
}
