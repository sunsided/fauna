//! How long it takes to grow plants, on one thread. Run with `task bench`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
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

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = growing, painting
}
criterion_main!(benches);
