//! How long it takes to grow plants on one thread, and to lay out a land on all cores. Run with
//! `task bench`.

use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use fauna::{Finish, Host, PlantMesh, Seed, Species, Surface, Textures, grow, species};
use glam::Vec3;

/// A wall 2.5 m wide and 2 m high at z = 0.
fn wall() -> Surface {
    let corners = [(-1.25, 0.0), (1.25, 0.0), (1.25, 2.0), (-1.25, 2.0)];

    Surface::new(
        &corners.map(|(x, y)| Vec3::new(x, y, 0.0)),
        &[0, 1, 2, 0, 2, 3],
    )
}

/// Skeletons, and skeletons with the meshes of all levels of detail.
fn growing(c: &mut Criterion) {
    let wall = wall();
    let host = Host {
        surface: &wall,
        root: Vec3::new(0.0, 0.05, 0.0),
    };
    let cases: [(Species, Option<&Host<'_>>); 5] = [
        (species::oak(), None),
        (species::spruce(), None),
        (species::daisy(), None),
        (species::ivy(), Some(&host)),
        (species::monstera(), Some(&host)),
    ];
    for (species, host) in &cases {
        c.bench_function(&format!("skeleton/{}", species.name), |b| {
            b.iter(|| grow(black_box(species), Seed(42), *host));
        });
        c.bench_function(&format!("levels/{}", species.name), |b| {
            b.iter(|| PlantMesh::levels(black_box(species), Seed(42), *host, Finish::Natural));
        });
    }
}

/// Textures of a species.
fn painting(c: &mut Criterion) {
    let oak = species::oak();
    for finish in [Finish::Natural, Finish::Pixel] {
        c.bench_function(&format!("textures/{finish:?}"), |b| {
            b.iter(|| Textures::paint(black_box(&oak), finish));
        });
    }
}

/// A renderer that grows nothing and only counts the plants it is given.
#[derive(Default)]
struct Tally(usize);

impl fauna::Nursery for Tally {
    type Stand = ();
    type Lawn = ();

    fn add_stand(&mut self, species: &Species, _: &[Seed]) -> ((), f32) {
        // Trees and the rest, so that only the land is measured.
        ((), if species.name == "Oak" { 12.0 } else { 0.6 })
    }

    fn set_reach(&mut self, (): (), _: f32) {}

    fn add_lawn(&mut self, _: &Species, _: Seed) -> Option<((), [f32; 2])> {
        None
    }
}

impl fauna::Garden for Tally {
    type Stand = ();
    type Lawn = ();

    fn place(&mut self, (): (), _: [i32; 2], placements: &[fauna::Placement]) {
        self.0 += placements.len();
    }

    fn sow(
        &mut self,
        (): (),
        _: [i32; 2],
        _: &dyn Fn(f32, f32) -> f32,
        _: &dyn Fn(f32, f32) -> bool,
    ) {
    }

    fn unsow(&mut self, (): (), _: [i32; 2]) {}
}

/// Where the plants of a whole land stand, around a camera: on all cores but on wasm.
fn placing(c: &mut Criterion) {
    let biomes = [fauna::biome::woodland(), fauna::biome::meadows()];
    // Noise in a few octaves, as a game's terrain would have.
    let key = fauna::seed::Key::new(Seed(1));
    let noise = |i: u32, p: glam::Vec2, size: f32| key.child(i).noise2(p / size);
    let ground = |x: f32, z: f32| {
        let p = glam::Vec2::new(x, z);
        fauna::Spot {
            height: noise(0, p, 520.0) * 90.0 + noise(1, p, 170.0) * 30.0 + noise(2, p, 48.0) * 5.0,
            biome: Some(usize::from(
                noise(3, p, 300.0) + noise(4, p, 90.0) * 0.2 > 0.6,
            )),
        }
    };
    c.bench_function("land", |b| {
        b.iter_batched(
            || {
                let mut tally = Tally::default();
                let mut land = fauna::Land::new(&mut tally, &biomes, Seed(5), 1500.0);
                land.budget = u32::MAX;
                (tally, land)
            },
            |(mut tally, mut land)| {
                land.update(&mut tally, Vec3::new(10.0, 2.0, -5.0), &ground);
                black_box(tally.0)
            },
            BatchSize::SmallInput,
        );
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = growing, painting, placing
}
criterion_main!(benches);
