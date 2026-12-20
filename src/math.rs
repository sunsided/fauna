//! Numbers: math functions that give the same bits on every platform, and checked conversions.
//!
//! `f32::sin` and its relatives use the platform's math library, which rounds differently on
//! Linux, Windows and wasm. The functions here come from `libm`, which is plain Rust. The basic
//! operations and `f32::sqrt` are exact everywhere by IEEE 754.

use glam::Vec3;

/// One full turn in radians.
pub use std::f32::consts::TAU;

/// The golden angle in radians. Organs that follow each other at this angle never line up
/// (Vogel 1979).
pub const GOLDEN_ANGLE: f32 = 2.399_963_2;

/// The sine of `x` radians.
#[must_use]
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// The cosine of `x` radians.
#[must_use]
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

/// The sine and the cosine of `x` radians.
#[must_use]
pub fn sin_cos(x: f32) -> (f32, f32) {
    libm::sincosf(x)
}

/// e to the power of `x`.
#[must_use]
pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}

/// The natural logarithm of `x`.
#[must_use]
pub fn ln(x: f32) -> f32 {
    libm::logf(x)
}

/// The angle in radians, from 0 to π, whose cosine is `x`, clamped to -1 to 1.
#[must_use]
pub fn acos(x: f32) -> f32 {
    libm::acosf(x.clamp(-1.0, 1.0))
}

/// The angle of the point `(x, y)` in radians, from -π to π.
#[must_use]
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// `x` to the power of `y`, for `x >= 0`. A negative `x` counts as 0.
#[must_use]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x.max(0.0), y)
}

/// The mix of `a` and `b` with a share of `t` for `b`.
#[must_use]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A smooth step from 0 at `low` to 1 at `high`. `low` can be the larger one.
#[must_use]
pub fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// `v` turned by `angle` radians around the unit vector `axis`.
#[must_use]
pub fn rotate(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (s, c) = sin_cos(angle);

    v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
}

/// A unit vector perpendicular to the unit vector `v`.
#[must_use]
pub fn perpendicular(v: Vec3) -> Vec3 {
    let other = if v.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };

    v.cross(other).normalize()
}

/// The part of `v` perpendicular to the unit vector `axis`, as a unit vector. Any perpendicular
/// one if `v` is parallel to `axis`.
#[must_use]
pub fn reject(v: Vec3, axis: Vec3) -> Vec3 {
    (v - axis * v.dot(axis))
        .try_normalize()
        .unwrap_or_else(|| perpendicular(axis))
}

/// An integer as a float. Exact up to 2^24.
#[must_use]
#[expect(clippy::cast_precision_loss, reason = "counts here are far below 2^24")]
pub const fn float(n: u32) -> f32 {
    n as f32
}

/// The length of a collection as a `u32`.
///
/// # Panics
///
/// Panics above 2^32 elements, which the limits of the generator rule out.
#[must_use]
pub fn count(n: usize) -> u32 {
    u32::try_from(n).expect("the generator limits collections to far below 2^32 elements")
}

/// A `u32` as an index.
#[must_use]
pub const fn index(n: u32) -> usize {
    // `usize` has at least 32 bits on every platform with a GPU.
    n as usize
}

/// The nearest whole number, from 0 to `max`. NaN counts as 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast saturates, and `min` follows"
)]
pub fn round(x: f32, max: u32) -> u32 {
    let nearest = (x + 0.5).floor() as u32;

    nearest.min(max)
}

/// The whole number at or below `x`, from 0 to `max`. Below 0 and NaN count as 0. Faster than
/// [`round`] where `floor` is not an instruction of the processor.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast saturates and cuts towards 0, which is the floor from 0 up, and `min` follows"
)]
pub fn whole(x: f32, max: u32) -> u32 {
    (x as u32).min(max)
}

/// A share from 0 to 1 as a byte. Values outside are clamped.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=255"
)]
pub fn unorm8(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// A number from -1 to 1 as a signed byte. Values outside are clamped.
#[must_use]
#[expect(clippy::cast_possible_truncation, reason = "clamped to -127..=127")]
pub fn snorm8(x: f32) -> i8 {
    (x.clamp(-1.0, 1.0) * 127.0).round_ties_even() as i8
}

/// A share from 0 to 1 as 16 bits. Values outside are clamped.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=65535"
)]
pub fn unorm16(x: f32) -> u16 {
    (x.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_keeps_length_and_axis() {
        let axis = Vec3::new(1.0, 2.0, -0.5).normalize();
        let v = Vec3::new(0.3, -0.7, 2.0);
        let turned = rotate(v, axis, 1.1);

        assert!((turned.length() - v.length()).abs() < 1e-5);
        assert!((turned.dot(axis) - v.dot(axis)).abs() < 1e-5);
        assert!(rotate(v, axis, TAU).abs_diff_eq(v, 1e-5));
    }

    #[test]
    fn conversions_clamp() {
        assert_eq!([unorm8(-1.0), unorm8(0.5), unorm8(7.0)], [0, 128, 255]);
        assert_eq!([snorm8(-3.0), snorm8(0.0), snorm8(1.0)], [-127, 0, 127]);
        assert_eq!([round(-2.0, 9), round(2.5, 9), round(99.0, 9)], [0, 3, 9]);
        assert_eq!(round(f32::NAN, 9), 0);
    }

    #[test]
    fn reject_survives_parallel_vectors() {
        let side = reject(Vec3::Y * 3.0, Vec3::Y);
        assert!(side.is_normalized() && side.y.abs() < 1e-6);
    }
}
