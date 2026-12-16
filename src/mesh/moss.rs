//! Moss: a patch that follows the surface, once for each of several heights of its strands.
//!
//! Each of these shells shows the strands that reach up to it (Lengyel, "Real-Time Fur over
//! Arbitrary Surfaces", 2001).

use glam::Vec3;

use super::{Finish, KIND_MOSS, LEVELS, PlantMesh, UV_RANGE, Vertex, pack_normal, pack_uv};
use crate::math::{self, TAU, float, index};
use crate::seed::{Key, Seed};
use crate::species::Moss;
use crate::surface::{Host, Surface};
use crate::texture;

/// Metres per repeat of the strands' texture.
const TILE: f32 = 0.16;

/// The grid of a patch.
#[derive(Clone, Copy)]
struct Grid {
    /// Number of rings around the root.
    rings: u32,
    /// Number of sectors.
    sectors: u32,
    /// Number of shells.
    shells: u32,
}

/// The grids of each level.
const fn grids(finish: Finish) -> [Grid; LEVELS] {
    const fn grid(rings: u32, sectors: u32, shells: u32) -> Grid {
        Grid {
            rings,
            sectors,
            shells,
        }
    }

    match finish {
        Finish::Natural => [grid(24, 44, 12), grid(14, 26, 5), grid(8, 16, 2)],
        Finish::Pixel => [grid(12, 24, 3), grid(8, 16, 2), grid(6, 12, 1)],
    }
}

/// A point of the patch.
#[derive(Clone, Copy, Debug)]
struct Point {
    /// Its position on top of the cushion.
    pos: Vec3,
    /// The normal of the surface below, later that of the cushion.
    normal: Vec3,
    /// How densely moss grows there. 0 for not at all.
    density: f32,
    /// Its position on the unrolled patch.
    flat: [f32; 2],
}

/// The patch at `host`, or on flat ground, in all levels of detail.
pub(super) fn levels(
    growth: &Moss,
    seed: Seed,
    host: Option<&Host<'_>>,
    finish: Finish,
) -> [PlantMesh; LEVELS] {
    let ground = Surface::ground(40.0);
    let flat = Host {
        surface: &ground,
        root: Vec3::Y * 0.01,
    };
    let host = host.unwrap_or(&flat);
    let key = Key::new(seed);

    let mut levels = grids(finish).map(|grid| build(growth, key, host, grid));
    let bounds = levels[0].bounds;
    for level in &mut levels {
        level.bounds = bounds;
    }

    levels
}

/// The patch as one mesh.
fn build(growth: &Moss, key: Key, host: &Host<'_>, grid: Grid) -> PlantMesh {
    let mut mesh = PlantMesh::default();
    let points = patch(growth, key, host, grid);
    for shell in 0..grid.shells {
        let first = mesh.next();
        let up = float(shell) / float(grid.shells);
        for point in &points {
            mesh.vertices.push(vertex(point, up, growth.pile));
        }

        for ring in 0..grid.rings {
            for sector in 0..grid.sectors {
                let next = (sector + 1) % grid.sectors;
                let corner = |ring: u32, sector: u32| ring * grid.sectors + sector;
                let quad = [
                    corner(ring, sector),
                    corner(ring, next),
                    corner(ring + 1, next),
                    corner(ring + 1, sector),
                ];
                if quad.iter().any(|&i| points[index(i)].density > 0.0) {
                    mesh.quad(quad.map(|i| first + i));
                }
            }
        }
    }

    let used = || points.iter().filter(|p| p.density > 0.0).map(|p| p.pos);
    if let (Some(low), Some(high)) = (used().reduce(Vec3::min), used().reduce(Vec3::max)) {
        let pile = Vec3::splat(growth.pile);
        mesh.bounds = [low - pile, high + pile];
    }

    mesh
}

/// The vertex at `point`, `up` of the way to the ends of strands of length `pile`.
fn vertex(point: &Point, up: f32, pile: f32) -> Vertex {
    let [u, v] = point.flat.map(|x| x / TILE + UV_RANGE * 0.5);

    Vertex {
        pos: (point.pos + point.normal * (pile * up)).to_array(),
        normal: pack_normal(point.normal, KIND_MOSS),
        uv: pack_uv(u, v),
        wind: [0, 0, 0, math::unorm8(point.density)],
        tint: [128, 255, texture::BARK, math::unorm8(up)],
    }
}

/// The points of the patch, ring by ring from the root.
fn patch(growth: &Moss, key: Key, host: &Host<'_>, grid: Grid) -> Vec<Point> {
    let Some(root) = host.surface.closest(host.root, 5.0) else {
        return Vec::new();
    };
    // The texture coordinates reach no further than this.
    let radius = growth.radius.clamp(0.01, TILE * UV_RANGE * 0.49);
    let step = radius / float(grid.rings);
    let start = math::perpendicular(root.normal);

    // Each sector walks outwards on its own and bends with the surface.
    let mut walkers: Vec<_> = (0..grid.sectors)
        .map(|sector| {
            let angle = float(sector) / float(grid.sectors) * TAU;
            (
                root.pos,
                root.normal,
                math::rotate(start, root.normal, angle),
                true,
            )
        })
        .collect();
    let mut points = Vec::with_capacity(index((grid.rings + 1) * grid.sectors));
    for ring in 0..=grid.rings {
        let distance = step * float(ring);
        for (sector, (pos, normal, heading, held)) in (0..).zip(&mut walkers) {
            let (s, c) = math::sin_cos(float(sector) / float(grid.sectors) * TAU);
            let density = if *held {
                density(growth, key, *pos, *normal, distance / radius)
            } else {
                0.0
            };
            let bump = cushion(growth, key, *pos) * math::smoothstep(0.0, 0.5, density);
            points.push(Point {
                pos: *pos + *normal * (bump + 0.001),
                normal: *normal,
                density,
                flat: [c * distance, s * distance],
            });

            let wall = host.surface.ray(*pos + *normal * 0.002, *heading, step);
            let next = wall.or_else(|| host.surface.closest(*pos + *heading * step, step * 0.9));
            if let Some(hit) = next.filter(|_| *held) {
                let ahead = if wall.is_some() {
                    *heading * 0.2 + *normal
                } else {
                    *heading
                };
                (*pos, *normal, *heading) = (hit.pos, hit.normal, math::reject(ahead, hit.normal));
            } else {
                *held = false;
            }
        }
    }
    smooth_normals(&mut points, grid);

    points
}

/// Replace the normals by those of the cushions.
fn smooth_normals(points: &mut [Point], grid: Grid) {
    let at =
        |points: &[Point], ring: u32, sector: u32| points[index(ring * grid.sectors + sector)].pos;
    let normals: Vec<_> = (0..=grid.rings)
        .flat_map(|ring| (0..grid.sectors).map(move |sector| (ring, sector)))
        .map(|(ring, sector)| {
            let outward = at(points, (ring + 1).min(grid.rings), sector)
                - at(points, ring.saturating_sub(1), sector);
            let around = at(points, ring.max(1), (sector + 1) % grid.sectors)
                - at(
                    points,
                    ring.max(1),
                    (sector + grid.sectors - 1) % grid.sectors,
                );
            let flat = points[index(ring * grid.sectors + sector)].normal;
            let normal = outward.cross(around).normalize_or(flat);
            if normal.dot(flat) < 0.0 {
                -normal
            } else {
                normal
            }
        })
        .collect();

    // All points of the innermost ring are the same one.
    let middle = normals[..index(grid.sectors)].iter().copied().sum::<Vec3>();
    for (i, (point, normal)) in points.iter_mut().zip(normals).enumerate() {
        let normal = if i < index(grid.sectors) {
            middle
        } else {
            normal
        };
        point.normal = normal.normalize_or(point.normal);
    }
}

/// How densely moss grows at `p`, `out` of the way to the edge of the patch.
fn density(growth: &Moss, key: Key, p: Vec3, normal: Vec3, out: f32) -> f32 {
    let scale = (growth.cushion_size * 1.5).max(0.02);
    let patchy = key.noise(p / scale) * 0.65 + key.child(1).noise(p / (scale * 0.4)) * 0.35;
    let sky = math::lerp(1.0, 0.5 + 0.5 * normal.y, growth.skyward.clamp(0.0, 1.0));
    let edge = math::smoothstep(1.0, 0.55, out);
    let threshold = 0.85 - 0.8 * growth.cover.clamp(0.0, 1.0);

    math::smoothstep(
        threshold - 0.06,
        threshold + 0.16,
        patchy * sky * (0.35 + 0.65 * edge),
    ) * edge.min(0.2)
        * 5.0
}

/// Height of the cushion at `p`.
fn cushion(growth: &Moss, key: Key, p: Vec3) -> f32 {
    let bumps = key.child(2).noise(p / growth.cushion_size.max(0.02));

    growth.cushion * math::smoothstep(0.1, 0.9, bumps)
}
