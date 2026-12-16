//! Cards for leaves and petals, and the middle of flowers.

use glam::Vec3;

use super::{Detail, Frame, KIND_LEAF, PlantMesh, Vertex, card, pack_normal, pack_uv, phase};
use crate::math::{self, TAU, count, float, index};
use crate::skeleton::{Organ, OrganKind, Skeleton};
use crate::species::{Species, Wind};
use crate::texture;

/// Number of triangles of an organ in a plant with `total` organs.
pub(super) const fn triangles(kind: OrganKind, detail: &Detail, total: u32) -> u32 {
    if let OrganKind::Disc = kind {
        return disc_sides(detail);
    }
    let (rows, columns) = card(kind, detail, total);

    (rows - 1) * (columns - 1) * 2
}

/// Number of sides of the middle of a flower.
const fn disc_sides(detail: &Detail) -> u32 {
    if detail.curved { 14 } else { 6 }
}

/// How a card is shaped.
#[derive(Clone, Copy)]
struct Shape {
    /// How far the sides are raised, as a share of half the width.
    fold: f32,
    /// How far the tip hangs down, as a share of the length.
    droop: f32,
    /// Where the stalk joins it, as a share of the length.
    stalk: f32,
    /// How strongly it flutters in the wind.
    flutter: f32,
}

impl Shape {
    /// The shape of an organ of `kind`.
    fn new(species: &Species, kind: OrganKind, curved: bool) -> Self {
        let leaf = &species.leaf;
        let Wind { flutter, .. } = species.wind;
        let curve = f32::from(curved);
        match kind {
            OrganKind::Leaf => Self {
                fold: leaf.fold * curve,
                droop: leaf.droop * curve * 0.5,
                stalk: if leaf.sprig > 1 {
                    0.0
                } else {
                    leaf.shape.stalk()
                },
                flutter,
            },
            // Petals curve in like a spoon.
            OrganKind::Petal | OrganKind::Disc => Self {
                fold: 0.22 * curve,
                droop: -0.16 * curve,
                stalk: 0.0,
                flutter: flutter * 0.3,
            },
        }
    }
}

/// Add the organs of a plant.
pub(super) fn build(
    mesh: &mut PlantMesh,
    skeleton: &Skeleton,
    species: &Species,
    frame: &Frame,
    detail: &Detail,
) {
    let total = count(skeleton.organs.len());
    // The organs that are left take over the area of those that are not.
    let grow = 1.0 / detail.organs.max(0.01).sqrt();
    for organ in detail.kept_organs(skeleton) {
        let phase = skeleton.stems.get(index(organ.stem)).map_or(0, phase);
        if organ.kind == OrganKind::Disc {
            add_disc(mesh, organ, frame, disc_sides(detail));
            continue;
        }

        let scaled = match organ.kind {
            // Petals must not outgrow their flower, so they only get wider.
            OrganKind::Petal => Organ {
                width: organ.width * grow * grow,
                ..*organ
            },
            _ => Organ {
                width: organ.width * grow,
                length: organ.length * grow,
                ..*organ
            },
        };
        let shape = Shape::new(species, organ.kind, detail.curved);
        add_card(
            mesh,
            &scaled,
            &shape,
            (frame, phase),
            card(organ.kind, detail, total),
        );
    }
}

/// Add the card of a leaf or petal.
fn add_card(
    mesh: &mut PlantMesh,
    organ: &Organ,
    shape: &Shape,
    (frame, phase): (&Frame, u8),
    (rows, columns): (u32, u32),
) {
    let first = mesh.next();
    let across = organ.dir.cross(organ.normal);
    let layer = match organ.kind {
        OrganKind::Leaf => texture::LEAF + organ.variant.min(3),
        OrganKind::Petal | OrganKind::Disc => texture::PETAL,
    };
    let sway = math::unorm8(frame.sway(organ.pos));
    for row in 0..rows {
        let v = float(row) / float(rows - 1);
        // A parabola down, shortened so that the leaf keeps its length.
        let ahead = v - shape.stalk;
        let drop = shape.droop * ahead * ahead.abs();
        let reach = ahead * (1.0 - 0.35 * (shape.droop * ahead).abs());
        let spine = organ.pos + (organ.dir * reach - organ.normal * drop) * organ.length;
        let up = (organ.normal + organ.dir * (2.0 * shape.droop * ahead.abs()))
            .normalize_or(organ.normal);
        for column in 0..columns {
            let u = float(column) / float(columns - 1);
            let aside = u * 2.0 - 1.0;
            let raise = shape.fold * aside.abs() * organ.width * 0.5;
            let pos = spine + across * (aside * organ.width * 0.5) + up * raise;
            let face = (up - across * (shape.fold * aside)).normalize_or(up);
            let normal = face
                .lerp(frame.outward(pos), frame.round)
                .normalize_or(face);
            mesh.vertices.push(Vertex {
                pos: pos.to_array(),
                normal: pack_normal(normal, KIND_LEAF),
                uv: pack_uv(u, v),
                wind: [
                    sway,
                    math::unorm8(organ.sway),
                    phase,
                    math::unorm8(shape.flutter * (0.15 + 0.85 * v)),
                ],
                tint: [
                    math::unorm8(organ.tint),
                    math::unorm8(frame.sky(pos)),
                    layer,
                    0,
                ],
            });
        }
    }

    for row in 0..rows - 1 {
        for column in 0..columns - 1 {
            let a = first + row * columns + column;
            mesh.quad([a, a + 1, a + columns + 1, a + columns]);
        }
    }
}

/// Add the middle of a flower: a flat cone.
fn add_disc(mesh: &mut PlantMesh, organ: &Organ, frame: &Frame, sides: u32) {
    let first = mesh.next();
    let (axis, across) = (organ.dir, organ.normal);
    let other = axis.cross(across);
    let sway = math::unorm8(frame.sway(organ.pos));
    let mut add = |out: Vec3, raise: f32, [u, v]: [f32; 2]| {
        let normal = (axis + out * 0.7).normalize_or(axis);
        mesh.vertices.push(Vertex {
            pos: (organ.pos + out * organ.length + axis * (organ.length * raise)).to_array(),
            normal: pack_normal(normal, KIND_LEAF),
            uv: pack_uv(u, v),
            wind: [sway, 0, 0, 0],
            tint: [128, 255, texture::DISC, 0],
        });
    };
    add(Vec3::ZERO, 0.32, [0.5, 0.5]);
    for k in 0..sides {
        let (s, c) = math::sin_cos(float(k) / float(sides) * TAU);
        add(
            across * c + other * s,
            0.06,
            [0.5 + 0.48 * c, 0.5 + 0.48 * s],
        );
    }

    for k in 0..sides {
        mesh.indices
            .extend([first, first + 1 + k, first + 1 + (k + 1) % sides]);
    }
}
