//! Mushrooms: a clump of stalks with a cap on each.

use glam::Vec3;

use super::{Course, MAX_CHILDREN, lean, radians, size};
use crate::math::{self, GOLDEN_ANGLE, float};
use crate::seed::{Key, Purpose};
use crate::skeleton::{Organ, OrganKind, Skeleton};
use crate::species::Mushroom;

/// Number of segments of a stalk.
const SEGMENTS: u32 = 3;

/// Grow the clump of mushrooms at `key`.
pub(super) fn grow(growth: &Mushroom, key: Key) -> Skeleton {
    let mut skeleton = Skeleton::default();
    let n = growth.count.clamp(1, MAX_CHILDREN);
    for i in 0..n {
        grow_one(growth, (i, n), key.child(i), &mut skeleton);
    }

    skeleton
}

/// Grow mushroom number `i` of `n`: the first ones are in the middle, the largest and most
/// upright.
fn grow_one(growth: &Mushroom, (i, n): (u32, u32), key: Key, skeleton: &mut Skeleton) {
    let outward = if n == 1 {
        0.0
    } else {
        (float(i) / float(n - 1)).sqrt()
    };
    let azimuth = float(i) * GOLDEN_ANGLE + 0.5 * key.signed(Purpose::Azimuth);
    let (s, c) = math::sin_cos(azimuth);
    let grown = key.vary(
        Purpose::Length,
        1.0 - 0.35 * outward,
        size(growth.size_spread).min(0.9),
    );
    let dir = lean(
        Vec3::Y,
        azimuth,
        radians(growth.lean) * outward * key.vary(Purpose::Angle, 1.0, 0.3),
    );
    let points = Course {
        pos: Vec3::new(c, 0.0, s) * (size(growth.spread) * outward),
        dir,
        length: size(growth.height) * grown,
        radius: size(growth.radius) * grown,
        tip: 0.85,
        lift: 0.0,
        gnarl: 4.0,
        segments: SEGMENTS,
        sway: [0.0, 0.0],
    }
    .points(key);
    let Some(id) = skeleton.add_stem(None, 0, key.bits(), &points) else {
        return;
    };

    let [.., below, top] = points[..] else {
        return;
    };
    let axis = (top.pos - below.pos).normalize_or(Vec3::Y);
    let radius = size(growth.cap) * grown;
    skeleton.add_organ(Organ {
        kind: OrganKind::Cap,
        stem: id,
        pos: top.pos,
        dir: axis,
        normal: math::perpendicular(axis),
        length: radius,
        width: radius,
        // Caps never go: a stalk without one is no mushroom.
        rank: 0.0,
        age: 1.0,
        variant: 0,
        sway: 0.0,
        tint: key.unit(Purpose::Tint),
    });
}
