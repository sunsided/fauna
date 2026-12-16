//! Flowers: a rosette of leaves, stems, and a head of petals or a spike of blossoms.
//!
//! Petals and leaves follow each other at the golden angle (Vogel, "A better way to construct
//! the sunflower head", 1979).

use glam::Vec3;

use super::{Course, MAX_CHILDREN, lean, radians, size};
use crate::math::{self, GOLDEN_ANGLE, TAU, float};
use crate::seed::{Key, Purpose};
use crate::skeleton::{Organ, OrganKind, Skeleton, StemPoint, rank, sample};
use crate::species::{Flower, Head, Leaf};

/// Number of segments of a flower stem.
const SEGMENTS: u32 = 6;
/// Where the numbers for the rosette start, after those for the stems.
const ROSETTE: u32 = 1 << 16;
/// Where the numbers for the heads start.
const HEAD: u32 = 1 << 17;

/// Grow the flower at `key`.
pub(super) fn grow(growth: &Flower, leaf: &Leaf, key: Key) -> Skeleton {
    let mut skeleton = Skeleton::default();
    let stems = growth.stems.clamp(1, MAX_CHILDREN);
    for i in 0..stems {
        grow_stem(growth, leaf, (i, stems), key.child(i), &mut skeleton);
    }

    grow_rosette(growth, leaf, key.child(ROSETTE), &mut skeleton);

    skeleton
}

/// Grow stem number `i` of `n` with its leaves and its head.
fn grow_stem(growth: &Flower, leaf: &Leaf, (i, n): (u32, u32), key: Key, skeleton: &mut Skeleton) {
    let outward = if n == 1 {
        1.0
    } else {
        ((float(i) + 0.5) / float(n)).sqrt()
    };
    let azimuth = float(i) * GOLDEN_ANGLE + 0.5 * key.signed(Purpose::Azimuth);
    let dir = lean(
        Vec3::Y,
        azimuth,
        radians(growth.lean) * outward * key.vary(Purpose::Angle, 0.8, 0.25),
    );
    let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
    let radius = size(growth.radius);
    let points = Course {
        pos: flat * (size(growth.spread) * outward * 0.6),
        dir,
        length: key.vary(Purpose::Length, size(growth.height), growth.height_spread),
        radius,
        tip: 0.65,
        lift: 0.35,
        gnarl: growth.gnarl,
        segments: SEGMENTS,
        sway: [0.0, 0.0],
    }
    .points(key);
    let Some(id) = skeleton.add_stem(None, 0, key.bits(), &points) else {
        return;
    };

    for leaf_number in 0..growth.leaves.min(MAX_CHILDREN) {
        let up = (float(leaf_number) + 0.5) / float(growth.leaves);
        let (at, along) = sample(&points, 0.08 + 0.68 * up);
        let key = key.child(leaf_number);
        let azimuth = float(leaf_number) * GOLDEN_ANGLE + azimuth;
        let dir = lean(
            along,
            azimuth,
            key.vary(Purpose::Angle, radians(growth.leaf_angle), 0.2),
        );
        let length = size(growth.leaf_size) * (1.0 - 0.55 * up);
        skeleton.add_organ(foliage(leaf, key, (id, leaf_number), at, dir, length));
    }

    grow_head(growth, (id, &points), key.child(HEAD), skeleton);
}

/// Grow the leaves around the base.
fn grow_rosette(growth: &Flower, leaf: &Leaf, key: Key, skeleton: &mut Skeleton) {
    let leaves = growth.rosette.min(MAX_CHILDREN);
    for i in 0..leaves {
        let key = key.child(i);
        // The youngest leaves are in the middle: short and upright.
        let t = (float(i) + 0.5) / float(leaves);
        let angle = radians(growth.leaf_angle) * (0.35 + 1.0 * t);
        let dir = lean(
            Vec3::Y,
            float(i) * GOLDEN_ANGLE,
            key.vary(Purpose::Angle, angle, 0.15),
        );
        let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        let at = StemPoint {
            pos: flat * (size(growth.spread) * 0.5 * t.sqrt()),
            radius: 0.0,
            along: 0.0,
            sway: 0.0,
        };
        let length = size(growth.leaf_size) * (0.65 + 0.45 * t);
        skeleton.add_organ(foliage(leaf, key, (0, i), at, dir, length));
    }
}

/// A leaf of `length` that grows from `at` along `dir`. `stem` is the number of its stem and its
/// own number there.
fn foliage(
    leaf: &Leaf,
    key: Key,
    stem: (u32, u32),
    at: StemPoint,
    dir: Vec3,
    length: f32,
) -> Organ {
    let length = key.vary(Purpose::Length, length, 0.2);

    Organ {
        kind: OrganKind::Leaf,
        stem: stem.0,
        pos: at.pos,
        dir,
        normal: math::reject(Vec3::Y, dir),
        length,
        width: length * leaf.card_width(),
        rank: rank(key, stem.1),
        age: 1.0,
        variant: u8::try_from(stem.1 % 4).expect("at most 3"),
        sway: at.sway,
        tint: key.unit(Purpose::Tint),
    }
}

/// Grow what the stem `id` through `points` ends in.
fn grow_head(
    growth: &Flower,
    (id, points): (u32, &[StemPoint]),
    key: Key,
    skeleton: &mut Skeleton,
) {
    let mut top = Top { id, key, skeleton };
    match growth.head {
        Head::Rays { .. } => top.grow_rays(&growth.head, points),
        Head::Spike {
            blossoms,
            size,
            share,
        } => top.grow_spike(points, blossoms, [size, share]),
    }
}

/// The end of a flower stem.
struct Top<'a> {
    /// The number of the stem.
    id: u32,
    /// Its place for random numbers.
    key: Key,
    /// The plant.
    skeleton: &'a mut Skeleton,
}

impl Top<'_> {
    /// Add organ number `i` at `pos` along `dir`, which faces `normal`.
    fn add(
        &mut self,
        kind: OrganKind,
        i: u32,
        [pos, dir, normal]: [Vec3; 3],
        [length, width]: [f32; 2],
    ) {
        self.skeleton.add_organ(Organ {
            kind,
            stem: self.id,
            pos,
            dir,
            normal: math::reject(normal, dir),
            length,
            width,
            // The middle of a flower never goes.
            rank: if kind == OrganKind::Disc {
                0.0
            } else {
                rank(self.key, i)
            },
            age: 1.0,
            variant: 0,
            sway: 0.0,
            tint: self.key.child(i).unit(Purpose::Tint),
        });
    }

    /// Grow petals around a middle.
    fn grow_rays(&mut self, head: &Head, points: &[StemPoint]) {
        let &Head::Rays {
            petals,
            rows,
            length,
            width,
            open,
            disc,
            nod,
        } = head
        else {
            return;
        };
        let (top, along) = sample(points, 1.0);
        let nod = radians(nod) * self.key.vary(Purpose::Angle, 0.8, 0.25);
        // The heads of a plant look the same way, more or less, as they follow the light.
        let light = math::rotate(Vec3::Z, Vec3::Y, 0.9 * self.key.signed(Purpose::Azimuth));
        let (s, c) = math::sin_cos(nod);
        let axis = along * c + math::reject(light, along) * s;
        let disc = size(disc);
        self.add(
            OrganKind::Disc,
            0,
            [top.pos, axis, math::perpendicular(axis)],
            [disc, disc],
        );

        let (petals, rows) = (petals.clamp(1, MAX_CHILDREN), rows.max(1));
        for i in 0..petals {
            let key = self.key.child(i);
            let row = float(i % rows) / float(rows);
            let azimuth = float(i) / float(petals) * TAU + 0.1 * key.signed(Purpose::Azimuth);
            let angle = radians(open) * (1.0 - 0.14 * row) * key.vary(Purpose::Angle, 1.0, 0.06);
            let dir = lean(axis, azimuth, angle);
            let out = math::reject(dir, axis);
            let pos = top.pos + out * (disc * 0.82) + axis * (disc * 0.1 * row);
            let petal = [key.vary(Purpose::Length, size(length), 0.08), size(width)];
            self.add(OrganKind::Petal, i + 1, [pos, dir, axis], petal);
        }
    }

    /// Grow blossoms of a size along the upper share of the stem.
    fn grow_spike(&mut self, points: &[StemPoint], blossoms: u32, [blossom, share]: [f32; 2]) {
        let blossoms = blossoms.clamp(1, MAX_CHILDREN);
        for i in 0..blossoms {
            let key = self.key.child(i);
            let up = float(i) / float(blossoms);
            let (at, along) = sample(points, 1.0 - size(share).min(1.0) * (1.0 - up));
            let angle = key.vary(Purpose::Angle, 0.85, 0.3);
            let dir = lean(along, float(i) * GOLDEN_ANGLE, angle);
            let length = key.vary(Purpose::Length, size(blossom) * (1.0 - 0.45 * up), 0.2);
            self.add(
                OrganKind::Petal,
                i,
                [at.pos, dir, along],
                [length, length * 0.8],
            );
        }
    }
}
