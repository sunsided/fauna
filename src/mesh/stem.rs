//! Tubes around stems.

use glam::Vec3;

use super::{Detail, Frame, KIND_STEM, PlantMesh, UV_RANGE, Vertex, pack_normal, pack_uv, phase};
use crate::math::{self, TAU, count, float, index};
use crate::skeleton::{Ribs, Skeleton, Stem, StemPoint};
use crate::species::Bark;
use crate::texture;

/// Number of sides of a stem of the given radius: with ribs, four per rib for shading, two for a
/// crest and a groove, or one for a round stem as wide as the crests.
fn sides(radius: f32, detail: &Detail, thickest: f32, ribs: Option<Ribs>) -> u32 {
    if let Some(ribs) = ribs.filter(|_| detail.sides >= 5) {
        let per = match detail.sides {
            10.. => 4,
            7..=9 => 2,
            _ => 1,
        };
        return ribs.count * per;
    }
    let share = (radius / thickest).clamp(0.0, 1.0).sqrt();

    math::round(
        math::lerp(2.6, float(detail.sides.max(3)), share),
        detail.sides,
    )
    .max(3)
}

/// The points that a mesh uses: every `step`-th, and always the first and the last.
fn rings(n: usize, step: u32) -> impl Iterator<Item = usize> + Clone {
    let step = index(step.max(1));

    (0..n - 1).step_by(step).chain([n - 1])
}

/// Number of triangles of the stem through `points`.
pub(super) fn triangles(
    points: &[StemPoint],
    detail: &Detail,
    thickest: f32,
    ribs: Option<Ribs>,
) -> u32 {
    let segments = count(rings(points.len(), detail.step).count()) - 1;

    segments * 2 * sides(points[0].radius, detail, thickest, ribs)
}

/// Add the tube of `stem`.
pub(super) fn build(
    mesh: &mut PlantMesh,
    skeleton: &Skeleton,
    stem: &Stem,
    (frame, bark): (&Frame, &Bark),
    detail: &Detail,
    thickest: f32,
) {
    let points = skeleton.points_of(stem);
    let ribs = skeleton.ribs.filter(|_| detail.sides >= 5);
    let around = sides(points[0].radius, detail, thickest, ribs);
    let scale = uv_scale(points, bark, ribs);
    let columns = columns(around, ribs, scale[0]);
    let mut side = None;
    let mut before = None;
    for i in rings(points.len(), detail.step) {
        let next = points[(i + 1).min(points.len() - 1)].pos;
        let previous = points[i.saturating_sub(1)].pos;
        let dir = (next - previous).normalize_or(Vec3::Y);
        // Carried along from ring to ring, so that the tube does not twist.
        let across = math::reject(side.unwrap_or(Vec3::X), dir);
        side = Some(across);

        let first = mesh.next();
        for &(t, u) in &columns {
            let (s, c) = math::sin_cos(t * TAU);
            let out = across * c + dir.cross(across) * s;
            let tangent = dir.cross(across) * c - across * s;
            let uv = [u, points[i].along * scale[1]];
            let shape = ribbed(ribs, t * TAU, out, tangent);
            mesh.vertices
                .push(vertex(&points[i], shape, uv, (stem, frame)));
        }
        if let Some(before) = before {
            for k in 0..count(columns.len()) - 1 {
                // With ribs, each starts its own run of the texture.
                if columns[index(k + 1)].1 > columns[index(k)].1 {
                    mesh.quad([before + k, before + k + 1, first + k + 1, first + k]);
                }
            }
        }
        before = Some(first);
    }
}

/// Where the columns of vertices around a stem with `around` sides are, as a share of the way
/// round, and their texture coordinate, with `turns` tiles around. With ribs, each rib has a
/// run of its own from 0 to 1, so that the coordinate never grows past [`UV_RANGE`].
fn columns(around: u32, ribs: Option<Ribs>, turns: f32) -> Vec<(f32, f32)> {
    let Some(ribs) = ribs else {
        let t = |k| float(k) / float(around);
        return (0..=around).map(|k| (t(k), t(k) * turns)).collect();
    };
    let per = around / ribs.count;
    (0..ribs.count)
        .flat_map(|r| (0..=per).map(move |j| (r * per + j, j)))
        .map(|(k, j)| (float(k) / float(around), float(j) / float(per)))
        .collect()
}

/// The side `out` of a stem at the angle `angle` around it, with `tangent` the way round it: the
/// direction to the surface, the share of the radius there, and the normal there.
fn ribbed(ribs: Option<Ribs>, angle: f32, out: Vec3, tangent: Vec3) -> (Vec3, f32, Vec3) {
    let Some(Ribs { count, depth }) = ribs else {
        return (out, 1.0, out);
    };
    let (s, c) = math::sin_cos(float(count) * angle);
    // 1 on the crest of a rib, 1 - depth in the groove.
    let share = 1.0 - depth * 0.5 * (1.0 - c);
    let slope = -depth * 0.5 * float(count) * s;
    let normal = (out * share - tangent * slope).normalize_or(out);

    (out, share, normal)
}

/// The vertex at `point`, on the side `out` at `share` of the radius, facing `normal`.
fn vertex(
    point: &StemPoint,
    (out, share, normal): (Vec3, f32, Vec3),
    [u, v]: [f32; 2],
    (stem, frame): (&Stem, &Frame),
) -> Vertex {
    let sway = frame.sway(point.pos);

    Vertex {
        pos: (point.pos + out * (point.radius * share)).to_array(),
        normal: pack_normal(normal, KIND_STEM),
        uv: pack_uv(u, v),
        wind: [math::unorm8(sway), math::unorm8(point.sway), phase(stem), 0],
        tint: [
            frame.neutral,
            math::unorm8(frame.sky(point.pos)),
            texture::BARK,
            0,
        ],
    }
}

/// How often the bark repeats around the stem, and per metre along it. With ribs, once per rib.
fn uv_scale(points: &[StemPoint], bark: &Bark, ribs: Option<Ribs>) -> [f32; 2] {
    let tile = if bark.tile.is_finite() {
        bark.tile.clamp(0.01, 100.0)
    } else {
        1.0
    };
    let around = points[0].radius * TAU / tile;
    let turns = ribs.map_or(math::round(around, 8).max(1), |ribs| ribs.count);
    // Thin stems show the pattern smaller, but not as much as they are thinner.
    let along = 1.0 / (tile * around.clamp(0.3, 1.0));
    let length = points[points.len() - 1].along.max(1e-3);

    [float(turns), along.min(UV_RANGE / length)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rib_has_its_own_run_of_the_texture() {
        let ribs = Some(Ribs {
            count: 21,
            depth: 0.2,
        });
        let ribbed = columns(84, ribs, 21.0);
        assert_eq!(ribbed.len(), 21 * 5);
        assert!(ribbed.iter().all(|&(_, u)| (0.0..=1.0).contains(&u)));
        assert_eq!(ribbed.first(), Some(&(0.0, 0.0)));
        assert_eq!(ribbed.last(), Some(&(1.0, 1.0)));
        assert_eq!(columns(4, None, 2.0)[4], (1.0, 2.0));
    }
}
