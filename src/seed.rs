//! Randomness without state: each random number is a hash of the seed, of where in the plant it
//! is needed, and of what for.
//!
//! A stream of random numbers would shift whenever one part of a plant asks for one number more,
//! and the whole plant would change. With hashes, a change of one setting leaves everything else
//! in its place. `shaders/hash.wgsl` has the same functions for the GPU.

use glam::{Vec2, Vec3};

/// The number of a plant: the same species and seed always give the same plant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Seed(pub u32);

/// The version of the algorithms that turn a seed into a plant. It goes up when an update changes
/// what existing seeds give, so a game can tell that its stored plants will look different.
pub const GENERATION_VERSION: u32 = 2;

/// The PCG output permutation (Jarzynski and Olano, JCGT 2020).
const fn pcg(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);

    (word >> 22) ^ word
}

/// A place in the plant that random numbers hang on: the plant itself, a stem, a leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(u32);

impl Key {
    /// The place of the plant as a whole.
    #[must_use]
    pub const fn new(seed: Seed) -> Self {
        Self(pcg(seed.0))
    }

    /// The place number `i` within this one, or the hash for the purpose `i`.
    #[must_use]
    pub const fn child(self, i: u32) -> Self {
        Self(pcg(self.0.wrapping_add(pcg(i))))
    }

    /// The hash itself.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// A number in `0.0..1.0` for `purpose`.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "24 bits fit an f32 exactly")]
    pub const fn unit(self, purpose: Purpose) -> f32 {
        (self.child(purpose as u32).0 >> 8) as f32 / 16_777_216.0
    }

    /// A number in `-1.0..1.0` for `purpose`.
    #[must_use]
    pub const fn signed(self, purpose: Purpose) -> f32 {
        self.unit(purpose) * 2.0 - 1.0
    }

    /// `value`, up to a share of `spread` smaller or larger.
    #[must_use]
    pub const fn vary(self, purpose: Purpose, value: f32, spread: f32) -> f32 {
        value * (1.0 + spread * self.signed(purpose))
    }

    /// Smooth noise from 0 to 1 with blobs of the size 1.
    #[must_use]
    pub fn noise(self, p: Vec3) -> f32 {
        let cell = p.floor();
        let t = p - cell;
        let t = t * t * (Vec3::splat(3.0) - t * 2.0);
        let corner = |dx: u8, dy: u8, dz: u8| {
            let at = cell + Vec3::new(f32::from(dx), f32::from(dy), f32::from(dz));
            self.child(at.x.to_bits())
                .child(at.y.to_bits())
                .child(at.z.to_bits())
                .unit(Purpose::Chance)
        };
        let edge = |dy, dz| crate::math::lerp(corner(0, dy, dz), corner(1, dy, dz), t.x);
        let side = |dz| crate::math::lerp(edge(0, dz), edge(1, dz), t.y);

        crate::math::lerp(side(0), side(1), t.z)
    }

    /// Smooth noise from 0 to 1 on a plane, with blobs of the size 1.
    #[must_use]
    pub fn noise2(self, p: Vec2) -> f32 {
        let cell = p.floor();
        let t = p - cell;
        let t = t * t * (Vec2::splat(3.0) - t * 2.0);
        // Adding 0 turns -0 into 0, which has other bits.
        let row = |dy: f32| {
            let key = self.child((cell.y + dy + 0.0).to_bits());
            let corner = |dx: f32| {
                key.child((cell.x + dx + 0.0).to_bits())
                    .unit(Purpose::Chance)
            };

            crate::math::lerp(corner(0.0), corner(1.0), t.x)
        };

        crate::math::lerp(row(0.0), row(1.0), t.y)
    }
}

/// What a random number is for. Purposes at the same place are independent of each other.
///
/// The numbers are part of the generator's output: add new ones at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Purpose {
    /// How long or tall something is.
    Length = 0x8000_0000,
    /// The angle between a part and what it grows from.
    Angle,
    /// The direction around the parent.
    Azimuth,
    /// Where along the parent something grows.
    Place,
    /// The first axis of a random bend.
    BendX,
    /// The second axis of a random bend.
    BendZ,
    /// The order in which parts disappear in the distance.
    Rank,
    /// Which of several looks a part has.
    Variant,
    /// Colour differences.
    Tint,
    /// Whether something happens at all.
    Chance,
    /// How thick something is.
    Radius,
    /// Turning around the part's own axis.
    Roll,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_frozen() {
        // Changing these changes every plant: see `GENERATION_VERSION`.
        assert_eq!([pcg(0), pcg(1), pcg(u32::MAX)], PCG_VECTORS);
        assert_eq!(Key::new(Seed(7)).child(3).bits(), CHILD_VECTOR);
    }

    /// `pcg` of 0, 1 and the largest `u32`.
    const PCG_VECTORS: [u32; 3] = [129_708_002, 2_831_084_092, 3_861_530_882];
    /// Child 3 of seed 7.
    const CHILD_VECTOR: u32 = 345_473_066;

    #[test]
    fn numbers_are_spread_evenly() {
        let root = Key::new(Seed(1));
        let mut bins = [0_u32; 10];
        for i in 0..10_000 {
            let x = root.child(i).unit(Purpose::Length);
            assert!((0.0..1.0).contains(&x));
            bins[crate::math::index(crate::math::round(x * 10.0 - 0.5, 9))] += 1;
        }

        assert!(bins.iter().all(|n| (850..1150).contains(n)), "{bins:?}");
    }

    #[test]
    fn purposes_and_children_are_independent() {
        let key = Key::new(Seed(5));
        assert_ne!(key.child(1), key.child(2));
        assert_ne!(key.child(1).child(2), key.child(2).child(1));
        let (a, b) = (key.unit(Purpose::Length), key.unit(Purpose::Angle));
        assert!((a - b).abs() > 1e-6);
    }
}
