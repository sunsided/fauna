//! Everything a renderer of its own needs from fauna, without game-toolkit: meshes and textures of
//! a species, plants placed by biome around a camera, and the level of detail for each plant.
//!
//! Run it with `cargo run --release --example own_renderer --no-default-features`.

use std::collections::{BTreeMap, BTreeSet};

use fauna::land::largest;
use fauna::lod::{self, SWITCH};
use fauna::{
    Biome, Finish, Garden, Land, Nursery, Placement, PlantMesh, Seed, Species, Spot, Textures,
};
use glam::Vec3;

/// Stands in for a renderer: it keeps the meshes of each species and the plants of each square.
#[derive(Default)]
struct Renderer {
    /// For each stand: the size of its largest variant, and its meshes of each variant.
    species: Vec<(f32, Vec<[PlantMesh; fauna::LEVELS]>)>,
    /// The plants of each stand and square.
    plants: BTreeMap<(usize, [i32; 2]), Vec<Placement>>,
    /// Squares with grass, by kind of grass.
    grass: BTreeSet<(usize, [i32; 2])>,
}

impl Nursery for Renderer {
    type Stand = usize;
    type Lawn = usize;

    fn add_stand(&mut self, species: &Species, variants: &[Seed]) -> (usize, f32) {
        let meshes = variants
            .iter()
            .map(|&seed| PlantMesh::levels(species, seed, None, Finish::Pixel));
        let size = largest(species, variants);
        self.species.push((size, meshes.collect()));

        (self.species.len() - 1, size)
    }

    fn set_reach(&mut self, _: usize, _: f32) {}

    fn add_lawn(&mut self, _: &Species, _: Seed) -> Option<(usize, [f32; 2])> {
        // A renderer's own grass, in squares of 16 m, shown up to 80 m away.
        Some((0, [16.0, 80.0]))
    }
}

impl Garden for Renderer {
    type Stand = usize;
    type Lawn = usize;

    fn place(&mut self, stand: usize, square: [i32; 2], placements: &[Placement]) {
        if placements.is_empty() {
            self.plants.remove(&(stand, square));
        } else {
            self.plants.insert((stand, square), placements.to_vec());
        }
    }

    fn sow(
        &mut self,
        lawn: usize,
        square: [i32; 2],
        _: &dyn Fn(f32, f32) -> f32,
        _: &dyn Fn(f32, f32) -> bool,
    ) {
        self.grass.insert((lawn, square));
    }

    fn unsow(&mut self, lawn: usize, square: [i32; 2]) {
        self.grass.remove(&(lawn, square));
    }
}

/// Rolling hills: woodland in the west, meadows in the east.
fn ground(x: f32, z: f32) -> Spot {
    Spot {
        height: fauna::math::sin(x * 0.01) * 8.0 + fauna::math::sin(z * 0.013) * 5.0,
        biome: Some(usize::from(x > 0.0)),
    }
}

fn main() {
    let oak = fauna::species::oak();
    let textures = Textures::paint(&oak, Finish::Pixel);
    println!(
        "Oak textures: {} layers of {} px",
        textures.layers, textures.size
    );

    let mut renderer = Renderer::default();
    let biomes: [Biome; 2] = [fauna::biome::woodland(), fauna::biome::meadows()];
    let mut land = Land::new(&mut renderer, &biomes, Seed(42), 300.0);
    let eye = Vec3::new(0.0, 12.0, 0.0);
    // The first call places what is nearest; later frames fill in the rest.
    while !land.update(&mut renderer, eye, &ground) {}

    // How a renderer picks levels of detail: the height on screen of each plant, for a camera with
    // a vertical field of view of 60 degrees on a screen 1080 pixels high.
    // tan(30°) is 0.577.
    let pixels_per_metre_at_1m = 1080.0 / (2.0 * 0.577_35);
    let mut shown = [0_u32; lod::SHOWN];
    for ((stand, _), placements) in &renderer.plants {
        let size = renderer.species[*stand].0;
        for plant in placements {
            let pixels = size * plant.scale * pixels_per_metre_at_1m / plant.pos.distance(eye);
            for (level, _) in lod::levels(pixels, &SWITCH).into_iter().flatten() {
                shown[level] += 1;
            }
        }
    }
    let squares = renderer.plants.len();
    println!(
        "{squares} squares of plants, {} of grass",
        renderer.grass.len()
    );
    println!("plants per level of detail, the last are impostors: {shown:?}");
}
