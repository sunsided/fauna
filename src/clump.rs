//! Clumps: plants of one species that grow close together and are drawn as one. A patch of ferns
//! is one instance with its own levels of detail, and from afar one impostor instead of one for
//! each fern. Clumps differ in size, and their members stand in groups, as in a real meadow.

use glam::Vec3;

use crate::land::Placement;
use crate::math::{self, float};
use crate::seed::{Key, Purpose};

/// Tries for each member to find a free place.
const TRIES: u32 = 24;
/// Spread of the logarithm of the number of members: many clumps are small, a few large.
const SIZES: f32 = 0.7;
/// How far, in standard deviations, a member or a mother plant can stand from its middle.
const TAIL: f32 = 2.5;

/// The radius of a clump of `count` plants, each about `width` metres across.
#[must_use]
pub fn radius(count: u32, width: f32) -> f32 {
    0.38 * width.max(0.01) * float(count.max(1)).sqrt()
}

/// The number of members of a clump, about `mean` on average: log-normal, as the sizes of plant
/// patches are, from 1 up to four times `mean`.
#[must_use]
pub fn size(key: Key, mean: u32) -> u32 {
    let z = normal(key).x;
    let factor = math::exp(SIZES * z - SIZES * SIZES * 0.5);

    math::round(float(mean.max(1)) * factor, mean.max(1) * 4).max(1)
}

/// Where the `count` members of a clump stand around its foot, for plants about `width` metres
/// across. They grow as seedlings do around mother plants (a Thomas process): in a few groups
/// with soft edges, so that a large clump is no disc. Members far from their group are smaller.
/// None stands much closer to another than a third of its width; fewer, if they find no room.
#[must_use]
pub fn members(key: Key, count: u32, width: f32) -> Vec<Placement> {
    let width = width.max(0.01);
    let outer = radius(count, width);
    let mothers = 1 + count / 10;
    let spread = outer * 0.5 / float(mothers).sqrt();
    let mother = |j: u32| {
        if j == 0 {
            Vec3::ZERO
        } else {
            normal(key.child(0x1_0000 + j)) * outer * 0.4
        }
    };
    let mut placed: Vec<Placement> = Vec::new();
    for i in 0..count * TRIES {
        if placed.len() >= math::index(count) {
            break;
        }
        let key = key.child(i);
        let offset = normal(key);
        let pos = mother(key.bits() % mothers) + offset * spread;
        let t = offset.length() / TAIL;
        let scale = key.vary(Purpose::Length, 1.0, 0.15) * (1.0 - 0.35 * t * t);
        let room = width * 0.3 * scale;
        if placed.iter().all(|p| p.pos.distance(pos) >= room) {
            placed.push(Placement {
                pos,
                yaw: key.unit(Purpose::Roll) * math::TAU,
                scale,
                seed: key.bits(),
            });
        }
    }

    placed
}

/// A point on the ground from a standard normal distribution (Box and Muller), cut at [`TAIL`].
fn normal(key: Key) -> Vec3 {
    let u = 1.0 - key.unit(Purpose::Place);
    let r = (-2.0 * math::ln(u)).sqrt().min(TAIL);
    let (s, c) = math::sin_cos(key.unit(Purpose::Azimuth) * math::TAU);

    Vec3::new(c * r, 0.0, s * r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::Seed;

    #[test]
    fn members_fill_the_clump_without_crowding() {
        for seed in 0..20 {
            let width = 0.8;
            let all = members(Key::new(Seed(seed)), 16, width);
            assert_eq!(all.len(), 16, "seed {seed}");
            for (i, a) in all.iter().enumerate() {
                // The mothers and their seedlings stand at most `TAIL` deviations out.
                let reach = (0.4 + 0.5 / 2.0_f32.sqrt()) * TAIL * radius(16, width);
                assert!(
                    a.pos.length() <= reach + 1e-4,
                    "{} > {reach}",
                    a.pos.length()
                );
                assert!(a.pos.y == 0.0 && a.scale > 0.5 && a.scale < 1.2);
                for b in &all[i + 1..] {
                    assert!(a.pos.distance(b.pos) >= width * 0.3 * 0.65 * 0.85);
                }
            }
        }
    }

    #[test]
    fn sizes_average_the_mean_with_many_small_clumps() {
        let sizes: Vec<_> = (0..4000).map(|i| size(Key::new(Seed(i)), 10)).collect();
        let mean = float(sizes.iter().sum::<u32>()) / 4000.0;
        assert!((mean - 10.0).abs() < 1.0, "{mean}");
        assert!(sizes.iter().all(|&n| (1..=40).contains(&n)));
        let small = sizes.iter().filter(|&&n| n < 10).count();
        assert!(small > 2200, "{small} of 4000 below the mean");
    }

    #[test]
    fn members_are_the_same_for_the_same_key() {
        let key = Key::new(Seed(3));
        assert_eq!(members(key, 9, 1.0), members(key, 9, 1.0));
    }
}
