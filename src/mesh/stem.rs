//! Tubes around stems.

use glam::Vec3;

use super::{Detail, Frame, KIND_STEM, PlantMesh, UV_RANGE, Vertex, pack_normal, pack_uv, phase};
use crate::math::{self, TAU, count, float, index};
use crate::skeleton::{Skeleton, Stem, StemPoint};
use crate::species::Bark;
use crate::texture;

/// Number of sides of a stem of the given radius.
fn sides(radius: f32, detail: &Detail, thickest: f32) -> u32 {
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
pub(super) fn triangles(points: &[StemPoint], detail: &Detail, thickest: f32) -> u32 {
    let segments = count(rings(points.len(), detail.step).count()) - 1;

    segments * 2 * sides(points[0].radius, detail, thickest)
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
    let around = sides(points[0].radius, detail, thickest);
    let scale = uv_scale(points, bark);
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
        for k in 0..=around {
            let t = float(k) / float(around);
            let (s, c) = math::sin_cos(t * TAU);
            let out = across * c + dir.cross(across) * s;
            let uv = [t * scale[0], points[i].along * scale[1]];
            mesh.vertices
                .push(vertex(&points[i], out, uv, (stem, frame)));
        }
        if let Some(before) = before {
            for k in 0..around {
                mesh.quad([before + k, before + k + 1, first + k + 1, first + k]);
            }
        }
        before = Some(first);
    }
}

/// The vertex at `point`, on the side `out`.
fn vertex(
    point: &StemPoint,
    out: Vec3,
    [u, v]: [f32; 2],
    (stem, frame): (&Stem, &Frame),
) -> Vertex {
    let sway = frame.sway(point.pos);

    Vertex {
        pos: (point.pos + out * point.radius).to_array(),
        normal: pack_normal(out, KIND_STEM),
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

/// How often the bark repeats around the stem, and per metre along it.
fn uv_scale(points: &[StemPoint], bark: &Bark) -> [f32; 2] {
    let tile = if bark.tile.is_finite() {
        bark.tile.clamp(0.01, 100.0)
    } else {
        1.0
    };
    let around = points[0].radius * TAU / tile;
    let turns = math::round(around, 8).max(1);
    // Thin stems show the pattern smaller, but not as much as they are thinner.
    let along = 1.0 / (tile * around.clamp(0.3, 1.0));
    let length = points[points.len() - 1].along.max(1e-3);

    [float(turns), along.min(UV_RANGE / length)]
}
