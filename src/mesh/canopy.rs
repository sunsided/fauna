//! How much sky each place in a crown sees, from how much leaf lies between it and the sky.
//!
//! The leaves are spread over a grid of cells as leaf area per volume. For each cell, rays go
//! up through the grid in a dozen directions, and the light that comes through falls off with
//! the leaf area it meets (the law of Beer and Lambert). Vertices take the value of the cells
//! around them.

use glam::Vec3;

use crate::math::{self, float, index};
use crate::skeleton::Skeleton;

/// Cells along each side of the grid.
const CELLS: u32 = 12;

/// Directions to the sky in which rays go, about evenly over the upper half of the sky.
const RAYS: u32 = 12;

/// Share of its area that a leaf at a random angle shows to a ray.
const FACING: f32 = 0.5;

/// The sky that each cell of a crown sees.
#[derive(Clone, Debug)]
pub(super) struct Canopy {
    /// The lowest corner of the grid.
    low: Vec3,
    /// The size of a cell.
    cell: Vec3,
    /// How much of the sky each cell sees, from 0 to 1, x fastest, then y, then z.
    sky: Vec<f32>,
}

impl Canopy {
    /// The canopy of the leaves of `skeleton` in the box `bounds`.
    pub(super) fn new(skeleton: &Skeleton, [low, high]: [Vec3; 2]) -> Self {
        let cell = ((high - low) / float(CELLS)).max(Vec3::splat(1e-3));
        let volume = cell.x * cell.y * cell.z;
        let mut density = vec![0.0; index(CELLS * CELLS * CELLS)];
        for organ in &skeleton.organs {
            let middle = organ.pos + organ.dir * organ.length * 0.5;
            if let Some(i) = cell_of(middle, low, cell) {
                // A leaf is about two thirds of the box around it.
                density[i] += organ.length * organ.width * 0.65 / volume;
            }
        }
        let paths: Vec<_> = rays().into_iter().map(|dir| Path::new(dir, cell)).collect();
        let mut sky = Vec::with_capacity(density.len());
        for z in 0..CELLS {
            for y in 0..CELLS {
                for x in 0..CELLS {
                    let open: f32 = paths
                        .iter()
                        .map(|path| path.clear(&density, [x, y, z]))
                        .sum();
                    sky.push(open / float(RAYS));
                }
            }
        }

        Self { low, cell, sky }
    }

    /// How much of the sky the place `p` sees, from 0 to 1.
    pub(super) fn sky(&self, p: Vec3) -> f32 {
        // The middles of the cells, from the lowest, as whole and fractional cells.
        let at =
            ((p - self.low) / self.cell - 0.5).clamp(Vec3::ZERO, Vec3::splat(float(CELLS - 1)));
        let base = at.to_array().map(|v| math::whole(v, CELLS - 1));
        let within = at - Vec3::from(base.map(float));
        let mut sum = 0.0;
        for corner in 0..8_u32 {
            let step = [corner & 1, (corner >> 1) & 1, corner >> 2];
            let [x, y, z] = [0, 1, 2].map(|i| (base[i] + step[i]).min(CELLS - 1));
            let weight = Vec3::from(step.map(float)).to_array();
            let share: f32 = (0..3)
                .map(|i| math::lerp(1.0 - within[i], within[i], weight[i]))
                .product();
            sum += share * self.sky[index((z * CELLS + y) * CELLS + x)];
        }

        sum
    }
}

/// The number of the cell that holds `p`, if any.
fn cell_of(p: Vec3, low: Vec3, cell: Vec3) -> Option<usize> {
    let at = (p - low) / cell;
    let inside = at.cmpge(Vec3::ZERO).all() && at.cmplt(Vec3::splat(float(CELLS))).all();
    let [x, y, z] = at.to_array().map(|v| math::whole(v, CELLS - 1));

    inside.then(|| index((z * CELLS + y) * CELLS + x))
}

/// The cells that a ray passes from the middle of any cell, one cell a step, as offsets from it.
/// They are the same from every cell, so they are worked out once.
struct Path {
    /// The offsets in cells along x, y and z.
    steps: Vec<[i64; 3]>,
    /// Metres per step.
    length: f32,
}

impl Path {
    /// The path in the direction `dir` through cells of the size `cell`.
    fn new(dir: Vec3, cell: Vec3) -> Self {
        let across = dir / cell;
        let towards = across / across.length();
        // Far enough to leave the grid from any cell, whatever the direction.
        let steps = (1..=2 * CELLS)
            .map(|k| {
                let at = Vec3::splat(0.5) + towards * float(k);
                at.to_array().map(whole)
            })
            .collect();

        Self {
            steps,
            length: (towards * cell).length(),
        }
    }

    /// Share of the light along the path that reaches cell `from` through the leaves.
    fn clear(&self, density: &[f32], from: [u32; 3]) -> f32 {
        let size = i64::from(CELLS);
        let mut depth = 0.0;
        for step in &self.steps {
            let [x, y, z] = [0, 1, 2].map(|i| i64::from(from[i]) + step[i]);
            if !(0..size).contains(&x) || !(0..size).contains(&y) || !(0..size).contains(&z) {
                break;
            }
            let i = (z * size + y) * size + x;
            depth += density[usize::try_from(i).unwrap_or_default()];
        }

        math::powf(core::f32::consts::E, -depth * FACING * self.length)
    }
}

/// The whole number at or below `v`, for `v` from -100 to 100.
fn whole(v: f32) -> i64 {
    i64::from(math::whole(v + 100.0, 200)) - 100
}

/// [`RAYS`] directions spread over the upper half of the sky, more of them high up, as more
/// light comes from there onto a level surface.
fn rays() -> Vec<Vec3> {
    (0..RAYS)
        .map(|i| {
            // Equal shares of cosine-weighted light: the sine of the height above the horizon
            // goes as the square root.
            let up = (float(i) + 0.5) / float(RAYS);
            let height = up.sqrt();
            let flat = (1.0 - up).sqrt();
            let (s, c) = math::sin_cos(float(i) * 2.399_963);
            Vec3::new(c * flat, height, s * flat)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeleton::{Organ, OrganKind};

    /// A ball of leaves around the origin.
    fn ball() -> Skeleton {
        let mut skeleton = Skeleton::default();
        for i in 0..4000_u32 {
            let height = float(i) / 4000.0;
            let (sin, cos) = math::sin_cos(float(i) * 2.399_963);
            let radius = height.sqrt() * 0.95 * (1.0 - height).sqrt().max(0.2);
            let pos = Vec3::new(cos * radius, height * 1.8 - 0.9, sin * radius);
            skeleton.organs.push(Organ {
                kind: OrganKind::Leaf,
                pos,
                dir: Vec3::X,
                normal: Vec3::Y,
                length: 0.08,
                width: 0.05,
                stem: 0,
                rank: 0.0,
                age: 1.0,
                variant: 0,
                sway: 0.0,
                tint: 0.5,
            });
        }

        skeleton
    }

    #[test]
    fn the_inside_of_a_crown_sees_less_sky_than_its_top() {
        let canopy = Canopy::new(&ball(), [Vec3::splat(-1.0), Vec3::splat(1.0)]);
        let top = canopy.sky(Vec3::new(0.0, 0.95, 0.0));
        let middle = canopy.sky(Vec3::ZERO);
        let bottom = canopy.sky(Vec3::new(0.0, -0.9, 0.0));
        assert!(top > 0.8, "{top}");
        assert!(middle < top && bottom < middle, "{top} {middle} {bottom}");
        assert!(bottom < 0.4, "{bottom}");
    }

    #[test]
    fn an_empty_crown_sees_all_the_sky() {
        let canopy = Canopy::new(&Skeleton::default(), [Vec3::ZERO, Vec3::ONE]);
        assert!((canopy.sky(Vec3::splat(0.5)) - 1.0).abs() < 1e-6);
    }
}
