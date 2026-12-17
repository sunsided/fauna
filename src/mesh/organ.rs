//! Cards for leaves and petals, the middle of flowers, and the caps of mushrooms.

use glam::Vec3;

use super::{Detail, Frame, KIND_LEAF, PlantMesh, Vertex, card, pack_normal, pack_uv, phase};
use crate::math::{self, TAU, count, float, index};
use crate::skeleton::{Organ, OrganKind, Skeleton};
use crate::species::{Habit, Species, Wind};
use crate::texture;

/// Number of triangles of an organ in a plant with `total` organs.
pub(super) const fn triangles(kind: OrganKind, detail: &Detail, total: u32) -> u32 {
    match kind {
        OrganKind::Disc => return disc_sides(detail),
        OrganKind::Cap => {
            let (sides, rings) = cap_grid(detail);
            // A fan at the top, bands down to the rim, and one band of gills below.
            return sides * (2 * rings + 3);
        }
        OrganKind::Leaf | OrganKind::Petal => {}
    }
    let (rows, columns) = card(kind, detail, total);

    (rows - 1) * (columns - 1) * 2
}

/// Number of sides of the middle of a flower.
const fn disc_sides(detail: &Detail) -> u32 {
    if detail.curved { 14 } else { 6 }
}

/// Sides around a mushroom cap, and rings from its top to its rim.
const fn cap_grid(detail: &Detail) -> (u32, u32) {
    if detail.curved { (16, 4) } else { (7, 1) }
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
            OrganKind::Petal | OrganKind::Disc | OrganKind::Cap => Self {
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
        if organ.kind == OrganKind::Cap {
            let rise = match &species.habit {
                Habit::Mushroom(growth) if growth.rise.is_finite() => growth.rise.clamp(-1.0, 2.0),
                _ => 0.4,
            };
            add_cap(mesh, organ, rise, cap_grid(detail));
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
        OrganKind::Petal | OrganKind::Disc | OrganKind::Cap => texture::PETAL,
    };
    let sway = math::unorm8(frame.sway(organ.pos));
    // Once for the whole organ: it is small next to the cells of the canopy.
    let sky = math::unorm8(frame.sky(organ.pos + organ.dir * organ.length * 0.5));
    let outline = match (organ.kind, &frame.outlines) {
        (OrganKind::Leaf, Some(outlines)) => outlines.get(usize::from(organ.variant)),
        _ => None,
    };
    for [v, half] in cut(outline, rows) {
        // A parabola down, shortened so that the leaf keeps its length.
        let ahead = v - shape.stalk;
        let drop = shape.droop * ahead * ahead.abs();
        let reach = ahead * (1.0 - 0.35 * (shape.droop * ahead).abs());
        let spine = organ.pos + (organ.dir * reach - organ.normal * drop) * organ.length;
        let up = (organ.normal + organ.dir * (2.0 * shape.droop * ahead.abs()))
            .normalize_or(organ.normal);
        for column in 0..columns {
            let aside = (float(column) / float(columns - 1) * 2.0 - 1.0) * half;
            let u = aside * 0.5 + 0.5;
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
                tint: [math::unorm8(organ.tint), sky, layer, 0],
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

/// Where the `rows` of a card lie from base to tip, and how wide each is as a share of the
/// card, so that the card holds the leaf of `outline` and little else. Without an outline, or
/// with fewer than three rows, the card stays whole.
fn cut(outline: Option<&[f32; texture::OUTLINE]>, rows: u32) -> Vec<[f32; 2]> {
    let even = |row: u32| float(row) / float(rows - 1);
    let Some(outline) = outline.filter(|_| rows >= 3) else {
        return (0..rows).map(|row| [even(row), 1.0]).collect();
    };
    let at = |i: usize| (float(count(i)) + 0.5) / float(count(texture::OUTLINE));
    let widest = (0..texture::OUTLINE)
        .max_by(|&a, &b| outline[a].total_cmp(&outline[b]))
        .unwrap_or(0);
    let places: Vec<f32> = if rows == 3 {
        // The middle row where the leaf is widest.
        vec![0.0, at(widest).clamp(0.2, 0.8), 1.0]
    } else {
        (0..rows).map(even).collect()
    };
    let width_at = |v: f32| {
        outline[index(math::round(
            v * float(count(texture::OUTLINE)) - 0.5,
            count(texture::OUTLINE) - 1,
        ))]
    };
    let mut halves: Vec<f32> = places.iter().map(|&v| width_at(v)).collect();
    // Widen the rows wherever the leaf reaches past the straight edge between two of them.
    for (i, pair) in places.windows(2).enumerate() {
        for (j, &half) in outline.iter().enumerate() {
            let t = (at(j) - pair[0]) / (pair[1] - pair[0]);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let short = half.min(1.0) - math::lerp(halves[i], halves[i + 1], t);
            if short > 0.0 {
                let wider = widen([halves[i], halves[i + 1]], t, short);
                halves[i..=i + 1].copy_from_slice(&wider);
            }
        }
    }

    places
        .into_iter()
        .zip(halves)
        .map(|(v, half)| [v, half.min(1.0)])
        .collect()
}

/// Two rows `[a, b]` widened so that the edge between them is `short` further out at `t`, the
/// share of the way from `a` to `b`; neither wider than the card.
fn widen([a, b]: [f32; 2], t: f32, short: f32) -> [f32; 2] {
    let need = math::lerp(a, b, t) + short;
    let [a, b] = [a + short, b + short];
    if b > 1.0 {
        [
            ((need - t) / (1.0 - t).max(1e-6)).clamp(a - short, 1.0),
            1.0,
        ]
    } else if a > 1.0 {
        [
            1.0,
            ((need - (1.0 - t)) / t.max(1e-6)).clamp(b - short, 1.0),
        ]
    } else {
        [a, b]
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

/// Add the cap of a mushroom: a dome, or a funnel if `rise` is below 0, on a ring of gills.
fn add_cap(mesh: &mut PlantMesh, organ: &Organ, rise: f32, (sides, rings): (u32, u32)) {
    let (axis, radius) = (organ.dir, organ.length);
    // How thick the cap is at its rim, and how high its top is over that.
    let (thick, high) = (radius * 0.06, radius * rise);

    // The top, from the middle out to the rim: the height falls with the square of the radius.
    let top = mesh.next();
    for j in 0..=rings {
        let t = float(j + 1) / float(rings + 1);
        for k in 0..=sides {
            let (out, u) = around(organ, k, sides);
            let normal = out * (2.0 * high * t) + axis * radius;
            let y = thick + high * (1.0 - t * t);
            let at = [radius * t, y];
            mesh.vertices
                .push(cap_vertex(organ, (out, at, normal), [u, t], texture::CAP));
        }
    }
    let middle = mesh.next();
    let apex = (Vec3::ZERO, [0.0, thick + high], axis);
    mesh.vertices
        .push(cap_vertex(organ, apex, [0.0, 0.0], texture::CAP));
    for k in 0..sides {
        mesh.indices.extend([middle, top + k, top + k + 1]);
    }
    let row = sides + 1;
    for j in 0..rings {
        let (a, b) = (top + j * row, top + (j + 1) * row);
        for k in 0..sides {
            mesh.quad([a + k, a + k + 1, b + k + 1, b + k]);
        }
    }

    add_gills(mesh, organ, thick + high.max(0.0) * 0.45, sides);
}

/// Add the gills of a cap, from the rim in and up to `inner` under the cap, facing down, so that
/// they hide behind the rim from the side.
fn add_gills(mesh: &mut PlantMesh, organ: &Organ, inner: f32, sides: u32) {
    let rim = mesh.next();
    for (r, y, v) in [(organ.length, 0.0, 1.0), (organ.length * 0.22, inner, 0.0)] {
        for k in 0..=sides {
            let (out, u) = around(organ, k, sides);
            let normal = -organ.dir + out * 0.2;
            mesh.vertices.push(cap_vertex(
                organ,
                (out, [r, y], normal),
                [u, v],
                texture::GILLS,
            ));
        }
    }
    let row = sides + 1;
    for k in 0..sides {
        mesh.quad([rim + k + 1, rim + k, rim + row + k, rim + row + k + 1]);
    }
}

/// The direction out from the axis of a cap at side `k` of `sides`, and the texture coordinate
/// around it there.
fn around(organ: &Organ, k: u32, sides: u32) -> (Vec3, f32) {
    let t = float(k) / float(sides);
    let (s, c) = math::sin_cos(t * TAU);
    let other = organ.dir.cross(organ.normal);

    (organ.normal * c + other * s, t * 2.0)
}

/// A corner of a cap: `r` out along `out` and `y` up its axis, facing `normal`.
fn cap_vertex(
    organ: &Organ,
    (out, [r, y], normal): (Vec3, [f32; 2], Vec3),
    [u, v]: [f32; 2],
    layer: u8,
) -> Vertex {
    Vertex {
        pos: (organ.pos + out * r + organ.dir * y).to_array(),
        normal: pack_normal(normal.normalize_or(organ.dir), KIND_LEAF),
        uv: pack_uv(u, v),
        wind: [0; 4],
        tint: [math::unorm8(organ.tint), 255, layer, 0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_cards_hold_their_leaves() {
        for species in Species::presets() {
            if !super::super::has_leaves(&species) {
                continue;
            }
            let outline = texture::leaf_outline(&species, 1);
            for rows in [3, 4, 7] {
                let rows = cut(Some(&outline), rows);
                for (j, &half) in outline.iter().enumerate() {
                    let v = (float(count(j)) + 0.5) / float(count(texture::OUTLINE));
                    let pair = rows
                        .windows(2)
                        .find(|pair| (pair[0][0]..=pair[1][0]).contains(&v))
                        .expect("rows reach from base to tip");
                    let t = (v - pair[0][0]) / (pair[1][0] - pair[0][0]);
                    let edge = math::lerp(pair[0][1], pair[1][1], t);
                    assert!(
                        edge >= half.min(1.0) - 1e-4,
                        "{}: {edge} < {half}",
                        species.name
                    );
                }
            }
        }
        assert_eq!(cut(None, 2), vec![[0.0, 1.0], [1.0, 1.0]]);
    }
}
