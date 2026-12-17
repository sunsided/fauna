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
    let rings = rings(points.len(), detail.step);
    let scale = uv_scale(points, bark, ribs, rings.clone());
    let columns = columns(around, ribs, scale[0]);
    let ring = Ring {
        columns: &columns,
        ribs,
        stem,
        frame,
    };
    let mut side = None;
    // The last ring: its point, its axes, its first vertex and its texture coordinate along.
    let mut last: Option<(usize, [Vec3; 2], u32, f32)> = None;
    // Where the texture coordinate along the stem starts, so that it stays below `UV_RANGE`.
    let mut start = 0.0;
    for i in rings {
        let next = points[(i + 1).min(points.len() - 1)].pos;
        let previous = points[i.saturating_sub(1)].pos;
        let dir = (next - previous).normalize_or(Vec3::Y);
        // Carried along from ring to ring, so that the tube does not twist.
        let across = math::reject(side.unwrap_or(Vec3::X), dir);
        side = Some(across);

        let v = points[i].along * scale[1];
        let mut before = last.map(|(_, _, first, _)| first);
        if let Some((j, axes, _, was)) = last.filter(|_| v - start > UV_RANGE) {
            // Repeat the last ring with the coordinate started again.
            start = was.floor();
            before = Some(ring.add(mesh, &points[j], axes, was - start));
        }
        let first = ring.add(mesh, &points[i], [across, dir], v - start);
        last = Some((i, [across, dir], first, v));
        if let Some(before) = before {
            for k in 0..count(columns.len()) - 1 {
                // With ribs, each starts its own run of the texture.
                if columns[index(k + 1)].1 > columns[index(k)].1 {
                    mesh.quad([before + k, before + k + 1, first + k + 1, first + k]);
                }
            }
        }
    }
}

/// What the rings of one stem share.
struct Ring<'a> {
    /// The columns of vertices around, see [`columns`].
    columns: &'a [(f32, f32)],
    /// The ribs, if any.
    ribs: Option<Ribs>,
    /// The stem.
    stem: &'a Stem,
    /// The plant's frame.
    frame: &'a Frame,
}

impl Ring<'_> {
    /// Add the ring around `point` with the axes `across` and `dir`, at the texture coordinate
    /// `v` along the stem. Gives its first vertex.
    fn add(
        &self,
        mesh: &mut PlantMesh,
        point: &StemPoint,
        [across, dir]: [Vec3; 2],
        v: f32,
    ) -> u32 {
        let first = mesh.next();
        for &(t, u) in self.columns {
            let (s, c) = math::sin_cos(t * TAU);
            let out = across * c + dir.cross(across) * s;
            let tangent = dir.cross(across) * c - across * s;
            let shape = ribbed(self.ribs, t * TAU, out, tangent);
            mesh.vertices
                .push(vertex(point, shape, [u, v], (self.stem, self.frame)));
        }

        first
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
/// Along the stem, no step between two of `rings` may span more than half of [`UV_RANGE`].
fn uv_scale(
    points: &[StemPoint],
    bark: &Bark,
    ribs: Option<Ribs>,
    rings: impl Iterator<Item = usize> + Clone,
) -> [f32; 2] {
    let tile = if bark.tile.is_finite() {
        bark.tile.clamp(0.01, 100.0)
    } else {
        1.0
    };
    let around = points[0].radius * TAU / tile;
    let turns = ribs.map_or(math::round(around, 8).max(1), |ribs| ribs.count);
    // Thin stems show the pattern smaller, but not as much as they are thinner.
    let along = 1.0 / (tile * around.clamp(0.3, 1.0));
    let longest = rings
        .clone()
        .zip(rings.skip(1))
        .map(|(a, b)| points[b].along - points[a].along)
        .fold(1e-3, f32::max);

    [float(turns), along.min(UV_RANGE * 0.5 / longest)]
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

    #[test]
    fn long_stems_keep_the_size_of_their_bark() {
        // A 7 m column with a point every 70 cm, longer than `UV_RANGE` tiles.
        let points: Vec<_> = (0..11_u8)
            .map(|i| StemPoint {
                pos: Vec3::Y * f32::from(i) * 0.7,
                radius: 0.24,
                along: f32::from(i) * 0.7,
                sway: 0.0,
            })
            .collect();
        let bark = Bark {
            kind: crate::species::BarkKind::Spiny,
            light: [0.8; 3],
            dark: [0.3; 3],
            tile: 0.11,
            moss: 0.0,
        };
        let [_, along] = uv_scale(&points, &bark, None, 0..points.len());
        assert!((along - 1.0 / 0.11).abs() < 1e-3, "{along}");
        assert!(7.0 * along > UV_RANGE);
    }
}
