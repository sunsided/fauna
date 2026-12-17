//! Cacti: a ribbed column with a round top, and arms that run out from it and bend up.

use std::f32::consts::FRAC_PI_2;

use glam::Vec3;

use super::{MAX_CHILDREN, lean, radians, size};
use crate::math::{self, GOLDEN_ANGLE, TAU, float};
use crate::seed::{Key, Purpose};
use crate::skeleton::{Ribs, Skeleton, StemPoint};
use crate::species::Cactus;

/// Segments of the straight part of a stem.
const STRAIGHT: u32 = 10;
/// Segments of a round top, and of the elbow of an arm.
const ROUND: u32 = 4;

/// Grow the cactus at `key`.
pub(super) fn grow(growth: &Cactus, key: Key) -> Skeleton {
    let mut skeleton = Skeleton {
        ribs: (growth.ribs >= 3).then(|| Ribs {
            count: growth.ribs.min(48),
            depth: size(growth.groove).min(0.6),
        }),
        ..Skeleton::default()
    };
    let height =
        size(growth.height) * key.vary(Purpose::Length, 1.0, size(growth.height_spread).min(0.9));
    let radius = size(growth.radius).min(height * 0.5).max(1e-3);
    let azimuth = key.unit(Purpose::Azimuth) * TAU;
    let axis = lean(
        Vec3::Y,
        azimuth,
        radians(growth.lean) * key.unit(Purpose::Angle),
    );
    let foot = Vec3::ZERO;
    let mut points = Vec::new();
    rise(
        &mut points,
        foot,
        axis,
        height,
        radius,
        size(growth.swell).min(1.0),
    );
    let Some(column) = skeleton.add_stem(None, 0, key.bits(), &points) else {
        return skeleton;
    };

    let arms = growth.arms.min(MAX_CHILDREN);
    let n = math::round(key.unit(Purpose::Chance) * float(arms + 1) - 0.5, arms);
    for i in 0..n {
        let key = key.child(i);
        let around = azimuth + float(i) * GOLDEN_ANGLE + 0.6 * key.signed(Purpose::Azimuth);
        let out = math::reject(math::rotate(math::perpendicular(axis), axis, around), axis);
        let [low, high] = growth.arm_place.map(size);
        let place = math::lerp(low.min(1.0), high.min(1.0), key.unit(Purpose::Place));
        let start = foot + axis * (height - radius) * place;
        let arm = radius * size(growth.arm_radius).min(1.0);
        let reach = size(growth.arm_length) * height * key.vary(Purpose::Length, 1.0, 0.3);
        if arm < 1e-3 || reach < arm * 2.0 {
            continue;
        }
        let points = elbow(start, (out, axis), [radius, arm], reach);
        skeleton.add_stem(Some(column), 1, key.bits(), &points);
    }

    skeleton
}

/// The points of an arm from `start` on the axis of the column: out along `out` past the column's
/// radius, round an elbow, and up along `up` until `reach` over `start`.
fn elbow(
    start: Vec3,
    (out, up): (Vec3, Vec3),
    [column, arm]: [f32; 2],
    reach: f32,
) -> Vec<StemPoint> {
    let bend = arm * 1.4;
    let mut points = Vec::new();
    add(&mut points, start, arm);
    let corner = start + out * (column + arm * 0.2);
    add(&mut points, corner, arm);
    let center = corner + up * bend;
    for k in 1..=ROUND {
        let (s, c) = math::sin_cos(float(k) / float(ROUND) * FRAC_PI_2);
        add(
            &mut points,
            center - up * (bend * c) + out * (bend * s),
            arm,
        );
    }
    let [.., last] = points[..] else {
        return points;
    };
    rise(&mut points, last.pos, up, (reach - bend).max(arm), arm, 0.0);

    points
}

/// Add a straight stem from `foot` up `axis` that is `length` long with a round top, with the
/// given radius, wider in the middle by `swell`.
fn rise(points: &mut Vec<StemPoint>, foot: Vec3, axis: Vec3, length: f32, radius: f32, swell: f32) {
    let straight = (length - radius).max(0.0);
    for j in 0..=STRAIGHT {
        let t = float(j) / float(STRAIGHT);
        let wide = 1.0 + swell * 4.0 * t * (1.0 - t);
        add(points, foot + axis * (straight * t), radius * wide);
    }
    let top = foot + axis * straight;
    for k in 1..=ROUND {
        let (s, c) = math::sin_cos(float(k) / float(ROUND) * FRAC_PI_2);
        add(
            points,
            top + axis * (radius * s),
            (radius * c).max(radius * 0.02),
        );
    }
}

/// Add a point at `pos` with `radius`, measuring how far along the stem it is.
fn add(points: &mut Vec<StemPoint>, pos: Vec3, radius: f32) {
    let along = points
        .last()
        .map_or(0.0, |last: &StemPoint| last.along + last.pos.distance(pos));
    if points
        .last()
        .is_some_and(|last| last.pos.distance(pos) < 1e-5)
    {
        return;
    }
    points.push(StemPoint {
        pos,
        radius,
        along,
        sway: 0.0,
    });
}
