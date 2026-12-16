//! Surfaces that plants grow on: walls, rocks, trunks, whatever the game has triangles for.

use std::ops::RangeInclusive;

use glam::Vec3;

use crate::math::{count, float, index, round};

/// The most cells of the search grid along an axis.
const MAX_CELLS: u32 = 48;

/// Triangles to grow on, sorted into a grid for quick searches.
///
/// The game has to supply them, because game-toolkit keeps no copy of a mesh on the CPU. They can
/// be coarser than what is drawn, as collision meshes are.
#[derive(Clone, Debug)]
pub struct Surface {
    /// The corners of each triangle.
    triangles: Vec<[Vec3; 3]>,
    /// The lowest corner of the grid.
    origin: Vec3,
    /// Edge length of a cell.
    cell: f32,
    /// Number of cells along each axis.
    size: [u32; 3],
    /// Where each cell's triangles start in `members`, and at last the length of `members`.
    starts: Vec<u32>,
    /// The triangles of each cell.
    members: Vec<u32>,
}

/// A place on a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Where it is.
    pub pos: Vec3,
    /// Unit vector away from the surface, towards the side that the search came from.
    pub normal: Vec3,
}

/// Where a climbing plant grows.
#[derive(Clone, Copy, Debug)]
pub struct Host<'a> {
    /// What it grows on.
    pub surface: &'a Surface,
    /// Where it starts: the closest place on the surface is taken.
    pub root: Vec3,
}

impl Surface {
    /// The surface of a triangle list: three indices into `positions` per triangle. Triangles
    /// with a missing or infinite corner, or without an area, are left out.
    #[must_use]
    pub fn new(positions: &[Vec3], indices: &[u32]) -> Self {
        let corner = |i: u32| positions.get(index(i)).copied().filter(|p| p.is_finite());
        let triangles: Vec<[Vec3; 3]> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| Some([corner(t[0])?, corner(t[1])?, corner(t[2])?]))
            .filter(|[a, b, c]| (b - a).cross(c - a).length_squared() > 1e-16)
            .collect();

        let low = triangles
            .iter()
            .flatten()
            .copied()
            .reduce(Vec3::min)
            .unwrap_or_default();
        let high = triangles
            .iter()
            .flatten()
            .copied()
            .reduce(Vec3::max)
            .unwrap_or_default();
        let extent = high - low;
        let cell = (extent.max_element() / float(MAX_CELLS - 1)).max(1e-3);
        let size = extent
            .to_array()
            .map(|e| round(e / cell + 0.5, MAX_CELLS).max(1));
        let mut surface = Self {
            triangles,
            origin: low,
            cell,
            size,
            starts: Vec::new(),
            members: Vec::new(),
        };
        surface.fill_grid();

        surface
    }

    /// Flat ground at the height 0: a square around the origin with edges of `size` metres.
    #[must_use]
    pub fn ground(size: f32) -> Self {
        let h = size * 0.5;
        let corners = [[-h, -h], [-h, h], [h, h], [h, -h]].map(|[x, z]| Vec3::new(x, 0.0, z));

        Self::new(&corners, &[0, 1, 2, 0, 2, 3])
    }

    /// Whether there is nothing to grow on.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// Sort the triangles into the cells.
    fn fill_grid(&mut self) {
        let cells = self.size.iter().map(|&n| index(n)).product::<usize>();
        let mut lists = vec![Vec::new(); cells];
        for (i, [a, b, c]) in self.triangles.iter().enumerate() {
            for cell in self.cells(a.min(*b).min(*c), a.max(*b).max(*c)) {
                lists[cell].push(count(i));
            }
        }

        for list in lists {
            self.starts.push(count(self.members.len()));
            self.members.extend(list);
        }
        self.starts.push(count(self.members.len()));
    }

    /// The cells that a box touches. Outside the grid, the cells at its border are taken.
    fn cells(&self, low: Vec3, high: Vec3) -> impl Iterator<Item = usize> + use<> {
        let range = |axis: usize| -> RangeInclusive<u32> {
            let cell = |x: f32| {
                round(
                    (x - self.origin[axis]) / self.cell - 0.5,
                    self.size[axis] - 1,
                )
            };
            cell(low[axis])..=cell(high[axis])
        };
        let [nx, ny, _] = self.size;
        let (xs, ys, zs) = (range(0), range(1), range(2));

        zs.flat_map(move |z| {
            let xs = xs.clone();
            ys.clone()
                .flat_map(move |y| xs.clone().map(move |x| index((z * ny + y) * nx + x)))
        })
    }

    /// The triangles in the cells that a box touches. Some come more than once.
    fn triangles_in(&self, low: Vec3, high: Vec3) -> impl Iterator<Item = &[Vec3; 3]> {
        self.cells(low, high)
            .flat_map(|cell| index(self.starts[cell])..index(self.starts[cell + 1]))
            .map(|i| &self.triangles[index(self.members[i])])
    }

    /// The place on the surface closest to `p`, if one is within `reach`.
    #[must_use]
    pub fn closest(&self, p: Vec3, reach: f32) -> Option<Hit> {
        let mut best = None;
        let mut limit = reach * reach;
        for triangle in self.triangles_in(p - Vec3::splat(reach), p + Vec3::splat(reach)) {
            let pos = closest_on_triangle(p, triangle);
            let distance = pos.distance_squared(p);
            if distance < limit {
                limit = distance;
                best = Some((pos, triangle));
            }
        }

        best.map(|(pos, triangle)| {
            let away = p - pos;
            let flat = geometric_normal(triangle);
            // At an edge, the way to `p` is a smooth mix of the normals on both sides of it.
            let normal = if away.length_squared() > 1e-10 {
                away.normalize()
            } else {
                flat
            };
            Hit { pos, normal }
        })
    }

    /// The first place on the surface that a ray from `origin` along the unit vector `dir` meets
    /// within `max` metres.
    #[must_use]
    pub fn ray(&self, origin: Vec3, dir: Vec3, max: f32) -> Option<Hit> {
        let end = origin + dir * max;
        let mut best = None;
        let mut limit = max;
        for triangle in self.triangles_in(origin.min(end), origin.max(end)) {
            if let Some(t) = ray_triangle(origin, dir, triangle).filter(|&t| t < limit) {
                limit = t;
                best = Some(triangle);
            }
        }

        best.map(|triangle| {
            let normal = geometric_normal(triangle);
            Hit {
                pos: origin + dir * limit,
                normal: if normal.dot(dir) > 0.0 {
                    -normal
                } else {
                    normal
                },
            }
        })
    }
}

/// The unit normal of a triangle, by its winding.
fn geometric_normal([a, b, c]: &[Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a).normalize_or(Vec3::Y)
}

/// The point of a triangle closest to `p` (Ericson, "Real-Time Collision Detection", 5.1.5).
fn closest_on_triangle(p: Vec3, &[a, b, c]: &[Vec3; 3]) -> Vec3 {
    let (ab, ac) = (b - a, c - a);
    let [d1, d2] = [ab, ac].map(|e| e.dot(p - a));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let [d3, d4] = [ab, ac].map(|e| e.dot(p - b));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }

    let [d5, d6] = [ab, ac].map(|e| e.dot(p - c));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }

    let scale = 1.0 / (va + vb + vc);

    a + ab * (vb * scale) + ac * (vc * scale)
}

/// How far along a ray a triangle is (Möller and Trumbore 1997), from either side.
fn ray_triangle(origin: Vec3, dir: Vec3, &[a, b, c]: &[Vec3; 3]) -> Option<f32> {
    let (ab, ac) = (b - a, c - a);
    let side = dir.cross(ac);
    let det = ab.dot(side);
    if det.abs() < 1e-12 {
        return None;
    }

    let from = origin - a;
    let up = from.cross(ab);
    // Where the ray meets the plane, as shares of the two edges.
    let shares = [from.dot(side) / det, dir.dot(up) / det];
    let distance = ac.dot(up) / det;
    let inside = shares[0] >= 0.0 && shares[1] >= 0.0 && shares[0] + shares[1] <= 1.0;

    (inside && distance > 1e-5).then_some(distance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::{Key, Purpose, Seed};

    /// `n` random triangles in a box of 4 m.
    fn soup(n: u32) -> (Vec<Vec3>, Vec<u32>) {
        let key = Key::new(Seed(11));
        let positions = (0..n * 3)
            .map(|i| {
                let center = random_point(key.child(i / 3)) * 2.0;
                center + random_point(key.child(i + n)) * 0.4
            })
            .collect();

        (positions, (0..n * 3).collect())
    }

    /// A point in a box from -1 to 1.
    fn random_point(key: Key) -> Vec3 {
        Vec3::new(
            key.signed(Purpose::BendX),
            key.signed(Purpose::Length),
            key.signed(Purpose::BendZ),
        )
    }

    #[test]
    fn closest_equals_brute_force() {
        let (positions, indices) = soup(200);
        let surface = Surface::new(&positions, &indices);
        for i in 0..300 {
            let p = random_point(Key::new(Seed(99)).child(i)) * 2.5;
            let expected = surface
                .triangles
                .iter()
                .map(|t| closest_on_triangle(p, t).distance(p))
                .fold(f32::MAX, f32::min);
            let found = surface.closest(p, 0.7).map(|hit| hit.pos.distance(p));
            assert_eq!(found, (expected < 0.7).then_some(expected));
        }
    }

    #[test]
    fn rays_equal_brute_force() {
        let (positions, indices) = soup(200);
        let surface = Surface::new(&positions, &indices);
        for i in 0..300 {
            let key = Key::new(Seed(5)).child(i);
            let (origin, dir) = (
                random_point(key) * 2.0,
                random_point(key.child(1)).normalize(),
            );
            let expected = surface
                .triangles
                .iter()
                .filter_map(|t| ray_triangle(origin, dir, t))
                .fold(1.5, f32::min);
            let found = surface
                .ray(origin, dir, 1.5)
                .map_or(1.5, |hit| hit.pos.distance(origin));
            assert!((found - expected).abs() < 1e-4, "{found} {expected}");
        }
    }

    #[test]
    fn bad_triangles_are_left_out() {
        let positions = [Vec3::ZERO, Vec3::X, Vec3::NAN, Vec3::X * 2.0];
        let surface = Surface::new(&positions, &[0, 1, 2, 0, 1, 3, 0, 1, 77]);
        assert!(surface.is_empty());
        assert!(surface.closest(Vec3::ZERO, 10.0).is_none());
        assert!(surface.ray(Vec3::Y, -Vec3::Y, 10.0).is_none());
    }
}
