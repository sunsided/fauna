//! Endless ground for the landscape scene: hills, valleys with marshes, and biomes by climate.

use std::collections::BTreeMap;

use fauna::math::{float, index, lerp, smoothstep};
use fauna::render::{FloorMaterials, floor_vertex};
use fauna::seed::Key;
use fauna::{Floor, Seed, Spot, floor};
use game_toolkit::prelude::{
    Frame, Graphics, MeshId, MeshInstance, MeshVertex, TextureId, transform,
};
use glam::{Vec2, Vec3};

/// How far the land can be seen in metres.
pub const VIEW: f32 = 1500.0;
/// Edge of the smallest pieces of ground in metres.
const PIECE: f32 = 48.0;
/// How often a piece can double in size.
const SIZES: u32 = 5;
/// Squares along an edge of a piece.
const STEPS: u32 = 24;
/// How far the hem of a piece hangs down, in squares.
const HEM: f32 = 0.25;
/// Pieces made per frame, at most.
const BUDGET: usize = 2;

/// The numbers of the biomes, in the order of [`fauna::Biome::presets`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Oaks and birches.
    Woodland,
    /// Spruces.
    Taiga,
    /// Flowers and high grass.
    Meadows,
    /// Reed and willows.
    Wetland,
    /// Palms.
    PalmGrove,
    /// Cacti.
    Desert,
}

/// The floor of each [`Kind`], as [`fauna::Biome::presets`] has them.
const FLOORS: [Floor; 6] = [
    Floor::Litter,
    Floor::Needles,
    Floor::Soil,
    Floor::Mud,
    Floor::Sand,
    Floor::Sand,
];

/// A piece of ground: its size as a power of two, and its place in multiples of that size.
type Piece = (u32, [i32; 2]);

/// The shape of the land.
#[derive(Clone, Copy, Debug)]
pub struct Land {
    /// Its random numbers.
    key: Key,
}

impl Land {
    /// The land with the number `seed`.
    pub const fn new(seed: u32) -> Self {
        Self {
            key: Key::new(Seed(seed)),
        }
    }

    /// Smooth noise from 0 to 1 with blobs `size` metres wide. Each `layer` is another noise.
    fn noise(self, layer: u32, p: Vec2, size: f32) -> f32 {
        self.key.child(layer).noise2(p / size)
    }

    /// Height of the ground in metres.
    pub fn height(self, p: Vec2) -> f32 {
        let broad = self.noise(0, p, 520.0);
        let hills = self.noise(1, p, 170.0);
        let bumps = self.noise(2, p, 48.0);
        let rough = smoothstep(0.35, 0.75, broad);

        lerp(-6.0, 95.0, smoothstep(0.15, 0.95, broad))
            + hills * lerp(6.0, 48.0, rough)
            + bumps * lerp(1.0, 7.0, rough)
    }

    /// The biome at a place with the given height.
    fn kind(self, p: Vec2, height: f32) -> Kind {
        let warm = self.noise(3, p, 700.0) - height * 0.0035;
        let wet = self.noise(4, p, 330.0);
        if height < 13.0 && wet > 0.42 {
            Kind::Wetland
        } else if warm < 0.27 {
            Kind::Taiga
        } else if warm > 0.56 && wet < 0.4 {
            Kind::Desert
        } else if warm > 0.56 {
            Kind::PalmGrove
        } else if wet > 0.5 {
            Kind::Woodland
        } else {
            Kind::Meadows
        }
    }

    /// An open place to start at: the nearest meadow to the middle that is some way across.
    pub fn clearing(self) -> Vec2 {
        /// Metres between the places to try.
        const STEP: f32 = 40.0;
        let is_open = |p: Vec2| {
            let around = [Vec2::ZERO, Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y].map(|d| p + d * 60.0);
            around
                .iter()
                .all(|&p| self.kind(p, self.height(p)) == Kind::Meadows)
        };
        let places = (0..80_u16)
            .flat_map(|z| (0..80_u16).map(move |x| Vec2::new(f32::from(x), f32::from(z)) - 40.0));
        let open = places.map(|p| p * STEP).filter(|&p| is_open(p));

        open.min_by(|a, b| a.length().total_cmp(&b.length()))
            .unwrap_or_default()
    }

    /// What plants need to know about a place.
    pub fn spot(self, x: f32, z: f32) -> Spot {
        let p = Vec2::new(x, z);
        let height = self.height(p);

        Spot {
            height,
            biome: Some(self.kind(p, height) as usize),
        }
    }

    /// The mesh of a piece, with an edge that hangs down to cover gaps to coarser ones.
    fn mesh(self, (size, at): Piece) -> (Vec<MeshVertex>, Vec<u32>) {
        let edge = edge(size);
        let step = edge / float(STEPS);
        let low = corner(at) * edge;
        let row = STEPS + 3;
        let biomes = fauna::Biome::presets();
        let mut vertices = Vec::with_capacity(index(row * row));
        for z in 0..row {
            for x in 0..row {
                let inner = Vec2::new(
                    float(x.clamp(1, STEPS + 1) - 1),
                    float(z.clamp(1, STEPS + 1) - 1),
                );
                let p = low + inner * step;
                let height = self.height(p);
                let slope = |d: Vec2| (self.height(p + d) - height) / d.length();
                let normal =
                    Vec3::new(-slope(Vec2::X * step), 1.0, -slope(Vec2::Y * step)).normalize();
                let is_hem = x == 0 || z == 0 || x == row - 1 || z == row - 1;
                // The gap to a finer piece is below a tenth of a step. A longer hem only costs: the
                // far pieces' hems would be walls tens of metres high under the ground.
                let drop = if is_hem { step * HEM } else { 0.0 };
                let weights = floor::weights(&FLOORS, p.x, p.y, &|x, z| self.spot(x, z));
                let grass = biomes[self.kind(p, height) as usize].grass.as_ref();
                vertices.push(floor_vertex(
                    [p.x, height - drop, p.y],
                    normal.to_array(),
                    weights,
                    grass,
                ));
            }
        }
        let quads = (0..row - 1).flat_map(|z| (0..row - 1).map(move |x| z * row + x));
        let indices = quads.flat_map(|i| [i, i + row, i + 1, i + 1, i + row, i + row + 1]);

        (vertices, indices.collect())
    }
}

/// The edge of a piece in metres.
fn edge(size: u32) -> f32 {
    PIECE * float(1 << size)
}

/// The lowest corner of a piece with the edge 1.
#[expect(clippy::cast_precision_loss, reason = "pieces are few")]
const fn corner(at: [i32; 2]) -> Vec2 {
    Vec2::new(at[0] as f32, at[1] as f32)
}

/// The pieces of ground around the camera.
#[derive(Default)]
pub struct Ground {
    /// The meshes that are there, each with its steepest slope (rise over run).
    meshes: BTreeMap<Piece, (MeshId, f32)>,
    /// The pieces to draw, each with its steepest slope.
    shown: Vec<(MeshId, f32)>,
}

impl Ground {
    /// Remove all ground.
    pub fn clear(&mut self, gfx: &mut Graphics) {
        self.shown.clear();
        for (mesh, _) in std::mem::take(&mut self.meshes).into_values() {
            gfx.remove_mesh(mesh);
        }
    }

    /// Make the ground around `eye`, coarser in the distance. Returns whether all of it is there.
    pub fn update(&mut self, gfx: &mut Graphics, land: Land, eye: Vec3) -> bool {
        let eye = Vec2::new(eye.x, eye.z);
        let mut wanted = Vec::new();
        let size = SIZES - 1;
        let middle = (eye / edge(size)).floor();
        #[expect(clippy::cast_possible_truncation, reason = "floats saturate")]
        let [x, z] = [middle.x as i32, middle.y as i32];
        for dz in -2..=2 {
            for dx in -2..=2 {
                split(
                    (size, [x.saturating_add(dx), z.saturating_add(dz)]),
                    eye,
                    &mut wanted,
                );
            }
        }

        let missing: Vec<_> = wanted
            .iter()
            .filter(|p| !self.meshes.contains_key(p))
            .copied()
            .collect();
        for &piece in missing.iter().take(if self.shown.is_empty() {
            usize::MAX
        } else {
            BUDGET
        }) {
            let (vertices, indices) = land.mesh(piece);
            let mesh = gfx.create_mesh(&vertices, &indices);
            self.meshes.insert(piece, (mesh, steepest(&vertices)));
        }
        if missing.len() > BUDGET && !self.shown.is_empty() {
            // Keep the old ground until the new one is complete.
            return false;
        }

        self.shown = wanted
            .iter()
            .filter_map(|p| self.meshes.get(p))
            .copied()
            .collect();
        self.meshes.retain(|piece, (mesh, _)| {
            let keep = wanted.contains(piece);
            if !keep {
                gfx.remove_mesh(*mesh);
            }
            keep
        });

        true
    }

    /// Draw it with `looks`, which sample `canopy`, under the light from the unit direction
    /// `toward`. Only pieces with slopes steeper than the light cast shadows: where a ray towards
    /// the light first goes into the ground, the ground climbs at least as steeply as the ray, so
    /// those pieces stop every ray that the ground stops.
    pub fn draw(
        &self,
        gfx: &mut Graphics,
        frame: &mut Frame,
        (looks, toward): (FloorMaterials, Vec3),
        canopy: TextureId,
    ) {
        let mut painter = frame.painter(gfx);
        let instance = MeshInstance::new(transform::identity(), [1.0; 4]);
        for &(mesh, steepest) in &self.shown {
            let look = looks.for_light(toward, steepest);
            painter.mesh_textured(mesh, instance, look, canopy);
        }
    }
}

/// The steepest slope of the ground at the corners of a piece, as rise over run, from their
/// normals.
fn steepest(vertices: &[MeshVertex]) -> f32 {
    vertices
        .iter()
        .map(|v| {
            let [x, y, z] = v.normal;
            x.hypot(z) / y.max(1e-3)
        })
        .fold(0.0, f32::max)
}

/// Add `piece` to `wanted`, or its four quarters if it is close to the camera.
fn split(piece: Piece, eye: Vec2, wanted: &mut Vec<Piece>) {
    let (size, [x, z]) = piece;
    let low = corner([x, z]) * edge(size);
    let distance = eye.distance(eye.clamp(low, low + edge(size)));
    if distance > VIEW {
        return;
    }
    if size == 0 || distance > edge(size) * 0.9 {
        wanted.push(piece);
        return;
    }

    for [dx, dz] in [[0, 0], [1, 0], [0, 1], [1, 1]] {
        split((size - 1, [x * 2 + dx, z * 2 + dz]), eye, wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors_are_those_of_the_presets() {
        let presets: Vec<_> = fauna::Biome::presets().iter().map(|b| b.floor).collect();
        assert_eq!(presets, FLOORS);
    }

    #[test]
    fn hems_cover_the_gaps_to_finer_pieces() {
        let land = Land::new(7);
        for size in 1..SIZES {
            let step = edge(size) / float(STEPS);
            for i in 0..20_000_u32 {
                let a = Vec2::new(
                    float(i % 149) * 41.3 - 3000.0,
                    float(i / 149) * 43.7 - 3000.0,
                );
                for along in [Vec2::X, Vec2::Y] {
                    let b = a + along * step;
                    // A finer piece has a vertex in the middle of this edge.
                    let middle = land.height(a.midpoint(b));
                    let gap = (middle - land.height(a).midpoint(land.height(b))).abs();
                    assert!(gap < step * HEM * 0.5, "size {size}: {gap} m at {a}");
                }
            }
        }
    }

    #[test]
    fn pieces_cover_the_view_once() {
        let eye = Vec2::new(13.0, -700.0);
        let mut wanted = Vec::new();
        let size = SIZES - 1;
        for z in -4..=3 {
            for x in -3..=3 {
                split((size, [x, z]), eye, &mut wanted);
            }
        }
        for p in [eye, eye + 100.0, eye + Vec2::new(-900.0, 500.0)] {
            let covering = wanted.iter().filter(|(size, at)| {
                let low = corner(*at) * edge(*size);
                p.cmpge(low).all() && p.cmplt(low + edge(*size)).all()
            });
            assert_eq!(covering.count(), 1, "{p}");
        }
        assert!(wanted.len() < 400, "{}", wanted.len());
    }

    #[test]
    fn all_biomes_occur() {
        let land = Land::new(42);
        let mut seen = [0_u32; FLOORS.len()];
        for i in 0..40_u16 {
            for j in 0..40_u16 {
                let spot = land.spot(f32::from(i) * 120.0, f32::from(j) * 120.0);
                seen[spot.biome.unwrap_or(0)] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n > 40), "{seen:?}");
    }
}
