//! From skeletons to triangles, in as much detail as there is room for.
//!
//! Coarser levels are not simplified meshes: each is built from the same [`Skeleton`] with fewer
//! sides per stem, fewer stems, and fewer but larger leaves (Cook et al., "Stochastic
//! Simplification of Aggregate Detail", 2007).

mod canopy;
mod moss;
mod organ;
mod stem;

use std::cmp::Reverse;

use bytemuck::{Pod, Zeroable};
use canopy::Canopy;
use glam::Vec3;

use crate::grow::grow;
use crate::land::Placement;
use crate::math::{self, count, float, index};
use crate::seed::Seed;
use crate::skeleton::{Organ, OrganKind, Skeleton, Stem};
use crate::species::{Habit, Species};
use crate::surface::Host;

/// Number of meshes per plant, from the finest to the coarsest.
pub const LEVELS: usize = 3;

/// Texture coordinates are stored as a share of this, so they can go up to it.
pub const UV_RANGE: f32 = 16.0;

/// The most triangles of each level of a tree.
const NATURAL: [u32; LEVELS] = [24_000, 5_000, 1_100];
/// The same for [`Finish::Pixel`].
const PIXEL: [u32; LEVELS] = [3_600, 900, 220];
/// The share of the finest level's triangles that the coarser ones have at most. It matters for
/// plants with few triangles.
const SHARES: [f32; LEVELS] = [1.0, 0.34, 0.09];

/// The look of a plant: both come from the same skeleton.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Finish {
    /// Detailed and natural.
    #[default]
    Natural,
    /// Few triangles with small pixel-art textures in a fixed palette.
    Pixel,
}

/// A corner of a triangle, in 28 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct Vertex {
    /// Position in metres.
    pub pos: [f32; 3],
    /// Normal as signed shares of 127. The fourth is one of the `KIND_` constants.
    pub normal: [i8; 4],
    /// Texture coordinates as shares of [`UV_RANGE`].
    pub uv: [u16; 2],
    /// How the wind moves it: with the trunk, with its limb, the limb's phase, as a leaf.
    /// For moss, the last one is how densely it grows.
    pub wind: [u8; 4],
    /// Colour variation, how much of the sky it sees, the texture layer, and for moss the height
    /// within the strands.
    pub tint: [u8; 4],
}

/// [`Vertex::normal`] of a stem.
pub const KIND_STEM: i8 = 0;
/// [`Vertex::normal`] of a leaf or petal.
pub const KIND_LEAF: i8 = 127;
/// [`Vertex::normal`] of moss.
pub const KIND_MOSS: i8 = -127;

/// The triangles of a plant in one level of detail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlantMesh {
    /// The corners.
    pub vertices: Vec<Vertex>,
    /// Three per triangle.
    pub indices: Vec<u32>,
    /// The lowest and the highest corner of the box around the plant, the same in each level.
    pub bounds: [Vec3; 2],
}

/// How much of a skeleton a mesh shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    /// The share of the stems, the most important ones first.
    pub stems: f32,
    /// The share of the organs. The others become larger, so the crown stays as dense.
    pub organs: f32,
    /// Number of sides of the thickest stems. The thinnest have 3.
    pub sides: u32,
    /// Use every how many-th point of the stems.
    pub step: u32,
    /// Whether leaves are folded and bent. They are flat otherwise.
    pub curved: bool,
}

impl Detail {
    /// Everything that the skeleton has.
    pub const FULL: Self = Self {
        stems: 1.0,
        organs: 1.0,
        sides: 12,
        step: 1,
        curved: true,
    };

    /// The detail for a `quality` from 0 to 1.
    #[must_use]
    pub fn of_quality(quality: f32) -> Self {
        let q = quality.clamp(0.0, 1.0);

        Self {
            stems: math::powf(q, 0.7),
            organs: math::powf(q, 0.85),
            sides: 3 + math::round(9.0 * q.sqrt(), 9),
            step: if q > 0.45 {
                1
            } else if q > 0.12 {
                2
            } else {
                4
            },
            curved: q > 0.55,
        }
    }

    /// The best detail with at most `budget` triangles, or the least there is.
    #[must_use]
    pub fn fit(skeleton: &Skeleton, budget: u32) -> Self {
        if Self::FULL.triangles(skeleton) <= budget {
            return Self::FULL;
        }

        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..10 {
            let quality = f32::midpoint(low, high);
            if Self::of_quality(quality).triangles(skeleton) <= budget {
                low = quality;
            } else {
                high = quality;
            }
        }

        Self::of_quality(low)
    }

    /// Number of triangles that a mesh of `skeleton` has.
    #[must_use]
    pub fn triangles(&self, skeleton: &Skeleton) -> u32 {
        let thickest = thickest(skeleton);
        let stems: u32 = self
            .kept_stems(skeleton)
            .iter()
            .map(|&i| {
                let stem = &skeleton.stems[index(i)];
                stem::triangles(skeleton.points_of(stem), self, thickest, skeleton.ribs)
            })
            .sum();
        let total = count(skeleton.organs.len());
        let organs: u32 = self
            .kept_organs(skeleton)
            .map(|organ| organ::triangles(organ.kind, self, total))
            .sum();

        stems + organs
    }

    /// The numbers of the stems to show.
    fn kept_stems(&self, skeleton: &Skeleton) -> Vec<u32> {
        let mut order: Vec<_> = (0..count(skeleton.stems.len())).collect();
        // A cactus has few stems, each a large part of its shape: it keeps them all.
        if self.stems >= 1.0 || skeleton.ribs.is_some() {
            return order;
        }

        // Positive floats sort like their bits. The sort is stable and parents come first, so a
        // parent goes before a child of the same importance.
        order.sort_by_key(|&i| Reverse(skeleton.stems[index(i)].importance.to_bits()));
        let kept = math::round(
            float(count(order.len())) * self.stems + 0.5,
            count(order.len()),
        );
        order.truncate(index(kept));

        order
    }

    /// The organs to show.
    fn kept_organs<'a>(&self, skeleton: &'a Skeleton) -> impl Iterator<Item = &'a Organ> {
        let share = self.organs;

        skeleton
            .organs
            .iter()
            .filter(move |organ| organ.rank < share || organ.rank <= 0.0)
    }
}

/// The largest radius of any stem.
fn thickest(skeleton: &Skeleton) -> f32 {
    skeleton
        .points
        .iter()
        .map(|p| p.radius)
        .fold(1e-6, f32::max)
}

/// What the vertices of a plant have in common.
#[derive(Clone, Debug)]
struct Frame {
    /// The middle of the crown, or of the plant.
    center: Vec3,
    /// Half the size of the box around it.
    half: Vec3,
    /// How much the shading of leaves follows the shape of the crown, from 0 to 1.
    round: f32,
    /// Height of the plant, or 0 if it does not stand on its own.
    height: f32,
    /// The colour variation of stems, as a byte.
    neutral: u8,
    /// How much sky each place in the crown of a tree sees.
    canopy: Option<Canopy>,
}

impl Frame {
    /// The frame for a plant in the box `bounds`.
    fn new(species: &Species, skeleton: &Skeleton, bounds: [Vec3; 2]) -> Self {
        let first = skeleton
            .organs
            .iter()
            .map(|o| o.pos.y)
            .fold(f32::MAX, f32::min);
        let is_tree = matches!(species.habit, Habit::Branching(_));
        let low = if is_tree {
            bounds[0].with_y(first.min(bounds[1].y))
        } else {
            bounds[0]
        };
        let stands = !matches!(species.habit, Habit::Climber(_) | Habit::Moss(_));

        Self {
            center: (low + bounds[1]) * 0.5,
            half: ((bounds[1] - low) * 0.5).max(Vec3::splat(1e-3)),
            round: if is_tree { 0.6 } else { 0.0 },
            height: if stands { bounds[1].y.max(1e-3) } else { 0.0 },
            neutral: 128,
            canopy: is_tree.then(|| Canopy::new(skeleton, bounds)),
        }
    }

    /// How much of the sky the place `p` sees, from 0 to 1. In a crown, from the leaves above it;
    /// otherwise a guess from its height.
    fn sky(&self, p: Vec3) -> f32 {
        if let Some(canopy) = &self.canopy {
            // Light from the ground and from leaves around still reaches the darkest places.
            return math::lerp(0.3, 1.0, canopy.sky(p));
        }
        if self.height > 0.0 {
            return 0.5 + 0.5 * math::smoothstep(0.0, 0.6, p.y / self.height);
        }

        1.0
    }

    /// The direction from the middle of the crown to `p`.
    fn outward(&self, p: Vec3) -> Vec3 {
        ((p - self.center) / self.half).normalize_or(Vec3::Y)
    }

    /// How much the place `p` moves with the whole plant.
    fn sway(&self, p: Vec3) -> f32 {
        if self.height > 0.0 {
            let t = (p.y / self.height).clamp(0.0, 1.0);
            t * t
        } else {
            0.0
        }
    }
}

/// A unit vector as bytes, followed by `kind`.
fn pack_normal(n: Vec3, kind: i8) -> [i8; 4] {
    [
        math::snorm8(n.x),
        math::snorm8(n.y),
        math::snorm8(n.z),
        kind,
    ]
}

/// Texture coordinates as shares of [`UV_RANGE`].
fn pack_uv(u: f32, v: f32) -> [u16; 2] {
    [math::unorm16(u / UV_RANGE), math::unorm16(v / UV_RANGE)]
}

/// The limb that a stem moves with, as a byte.
const fn phase(stem: &Stem) -> u8 {
    stem.limb.to_le_bytes()[0]
}

impl PlantMesh {
    /// Number of triangles.
    #[must_use]
    pub fn triangles(&self) -> u32 {
        count(self.indices.len() / 3)
    }

    /// The mesh of a skeleton.
    #[must_use]
    pub fn new(skeleton: &Skeleton, species: &Species, detail: &Detail) -> Self {
        let frame = Frame::new(species, skeleton, skeleton.bounds());

        Self::framed(skeleton, species, detail, &frame)
    }

    /// The mesh of a skeleton in `frame`, which all its levels of detail share.
    fn framed(skeleton: &Skeleton, species: &Species, detail: &Detail, frame: &Frame) -> Self {
        let bounds = skeleton.bounds();
        let triangles = index(detail.triangles(skeleton));
        let mut mesh = Self {
            vertices: Vec::with_capacity(triangles * 3 / 2),
            indices: Vec::with_capacity(triangles * 3),
            bounds,
        };
        let widest = thickest(skeleton);
        let mut kept = detail.kept_stems(skeleton);
        kept.sort_unstable();
        for i in kept {
            let stem = &skeleton.stems[index(i)];
            stem::build(
                &mut mesh,
                skeleton,
                stem,
                (frame, &species.bark),
                detail,
                widest,
            );
        }
        organ::build(&mut mesh, skeleton, species, frame, detail);

        mesh
    }

    /// The meshes of a plant from the finest to the coarsest level of detail.
    ///
    /// `host` is what climbers and moss grow on, see [`grow`]. Grass has no meshes: the renderer
    /// makes it on the GPU.
    #[must_use]
    pub fn levels(
        species: &Species,
        seed: Seed,
        host: Option<&Host<'_>>,
        finish: Finish,
    ) -> [Self; LEVELS] {
        if let Habit::Moss(growth) = &species.habit {
            return moss::levels(growth, seed, host, finish);
        }

        let skeleton = grow(species, seed, host);

        Self::levels_of(&skeleton, species, finish)
    }

    /// The meshes of a skeleton from the finest to the coarsest level of detail.
    #[must_use]
    pub fn levels_of(skeleton: &Skeleton, species: &Species, finish: Finish) -> [Self; LEVELS] {
        let budgets = match finish {
            Finish::Natural => NATURAL,
            Finish::Pixel => PIXEL,
        };
        let finest = Detail::fit(skeleton, budgets[0]).triangles(skeleton);
        let frame = Frame::new(species, skeleton, skeleton.bounds());

        std::array::from_fn(|level| {
            let share = math::round(float(finest) * SHARES[level], finest);
            let detail = Detail::fit(skeleton, budgets[level].min(share));
            Self::framed(skeleton, species, &detail, &frame)
        })
    }

    /// One mesh of `parts`, each a mesh standing at a placement, as for a clump of plants. Their
    /// bounds make the bounds of the whole. Each part moves in the wind in its own phase.
    #[must_use]
    pub fn merge<'a>(parts: impl IntoIterator<Item = (&'a Self, &'a Placement)>) -> Self {
        let mut merged = Self {
            bounds: [Vec3::MAX, Vec3::MIN],
            ..Self::default()
        };
        for (mesh, placement) in parts {
            let (sin, cos) = math::sin_cos(placement.yaw);
            // The turn of `turn_y` in `shaders/plant.wgsl`.
            let turn = |v: Vec3| Vec3::new(cos * v.x + sin * v.z, v.y, cos * v.z - sin * v.x);
            let place = |v: Vec3| turn(v) * placement.scale + placement.pos;
            let phase = placement.seed.to_le_bytes()[1];
            let start = merged.next();
            merged.vertices.extend(mesh.vertices.iter().map(|v| {
                let [nx, ny, nz, _] = v.normal.map(|n| f32::from(n) / 127.0);
                let mut wind = v.wind;
                wind[2] = wind[2].wrapping_add(phase);
                Vertex {
                    pos: place(Vec3::from(v.pos)).to_array(),
                    normal: pack_normal(turn(Vec3::new(nx, ny, nz)), v.normal[3]),
                    wind,
                    ..*v
                }
            }));
            merged
                .indices
                .extend(mesh.indices.iter().map(|i| start + i));
            let [low, high] = mesh.bounds;
            for corner in 0..8 {
                let pick = |bit: u32, axis: usize| {
                    if corner & bit == 0 {
                        low[axis]
                    } else {
                        high[axis]
                    }
                };
                let at = place(Vec3::new(pick(1, 0), pick(2, 1), pick(4, 2)));
                merged.bounds = [merged.bounds[0].min(at), merged.bounds[1].max(at)];
            }
        }
        if merged.bounds[0].cmpgt(merged.bounds[1]).any() {
            merged.bounds = [Vec3::ZERO; 2];
        }

        merged
    }

    /// Add the two triangles of a quad. `a` to `d` go around it.
    fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// The number of the next vertex.
    fn next(&self) -> u32 {
        count(self.vertices.len())
    }
}

/// Number of vertices along and across the card of an organ.
type Grid = (u32, u32);

/// The card of an organ of `kind` in a plant with `total` organs. Plants with few organs get
/// finer ones.
const fn card(kind: OrganKind, detail: &Detail, total: u32) -> Grid {
    match (detail.curved, kind, total) {
        (false, ..) | (true, OrganKind::Petal, 700..) => (2, 2),
        (true, _, 0..250) => (7, 3),
        (true, _, 250..1200) => (4, 3),
        (true, _, 1200..3000) => (3, 3),
        (true, ..) => (2, 3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_parts_keep_their_triangles_within_the_bounds() {
        let fern = PlantMesh::levels(&crate::species::fern(), Seed(2), None, Finish::Natural);
        let at = |x: f32, yaw: f32, scale: f32| Placement {
            pos: Vec3::new(x, 0.0, 0.5),
            yaw,
            scale,
            seed: 7,
        };
        let placements = [at(0.0, 0.0, 1.0), at(1.5, 2.0, 0.7)];
        let merged = PlantMesh::merge(placements.iter().map(|p| (&fern[1], p)));

        assert_eq!(merged.triangles(), fern[1].triangles() * 2);
        assert!(
            merged
                .indices
                .iter()
                .all(|&i| index(i) < merged.vertices.len())
        );
        // The first part stands unturned, half a metre along z.
        for (a, b) in fern[1].vertices.iter().zip(&merged.vertices) {
            assert_eq!(Vec3::from(a.pos) + Vec3::Z * 0.5, Vec3::from(b.pos));
        }
        let [low, high] = merged.bounds;
        let first = fern[1].bounds.map(|b| b + Vec3::Z * 0.5);
        assert!(low.cmple(first[0]).all() && high.cmpge(first[1]).all());
        assert!(high.x > 1.5, "the second part is inside: {high}");
        // Turned normals stay unit vectors.
        let n = merged.vertices[fern[1].vertices.len()].normal;
        let length = Vec3::new(n[0].into(), n[1].into(), n[2].into()).length() / 127.0;
        assert!((length - 1.0).abs() < 0.03 || length < 0.01, "{length}");
    }

    #[test]
    fn levels_get_coarser_and_stay_in_budget() {
        for species in Species::presets() {
            for (finish, budgets) in [(Finish::Natural, NATURAL), (Finish::Pixel, PIXEL)] {
                let levels = PlantMesh::levels(&species, Seed(3), None, finish);
                let triangles = levels.each_ref().map(PlantMesh::triangles);
                if matches!(species.habit, Habit::Grass(_)) {
                    assert_eq!(triangles, [0; LEVELS]);
                    continue;
                }

                let name = &species.name;
                assert!(triangles[2] > 0, "{name}: {triangles:?}");
                assert!(
                    triangles.is_sorted_by(|a, b| a > b),
                    "{name}: {triangles:?}"
                );
                assert!(triangles[0] <= budgets[0], "{name}: {triangles:?}");
            }
        }
    }

    #[test]
    fn counted_triangles_are_the_built_ones() {
        for species in Species::presets() {
            let skeleton = grow(&species, Seed(1), None);
            for quality in [1.0, 0.5, 0.1] {
                let detail = Detail::of_quality(quality);
                let mesh = PlantMesh::new(&skeleton, &species, &detail);
                assert_eq!(
                    mesh.triangles(),
                    detail.triangles(&skeleton),
                    "{}",
                    species.name
                );
            }
        }
    }

    #[test]
    fn meshes_are_valid() {
        for species in Species::presets() {
            for mesh in PlantMesh::levels(&species, Seed(8), None, Finish::Natural) {
                let n = mesh.next();
                assert!(mesh.indices.iter().all(|&i| i < n), "{}", species.name);
                assert!(
                    mesh.vertices.iter().all(|v| Vec3::from(v.pos).is_finite()),
                    "{}",
                    species.name
                );
            }
        }
    }

    #[test]
    fn coarser_levels_keep_their_parents() {
        let skeleton = grow(&crate::species::oak(), Seed(2), None);
        let kept = Detail::of_quality(0.3).kept_stems(&skeleton);
        for &i in &kept {
            let parent = skeleton.stems[index(i)].parent;
            assert!(parent.is_none_or(|p| kept.contains(&p)));
        }
    }
}
