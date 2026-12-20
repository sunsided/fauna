//! Clumps: plants of one species that grow close together and are drawn as one. A patch of ferns
//! is one instance with its own levels of detail, and from afar one impostor instead of one for
//! each fern.

use glam::Vec3;

use crate::land::Placement;
use crate::math::{self, float};
use crate::seed::{Key, Purpose};

/// Tries for each member to find a free place.
const TRIES: u32 = 24;

/// The radius of a clump of `count` plants, each about `width` metres across.
#[must_use]
pub fn radius(count: u32, width: f32) -> f32 {
    0.38 * width.max(0.01) * float(count.max(1)).sqrt()
}

/// Where the `count` members of a clump stand around its foot, for plants about `width` metres
/// across: denser and larger in the middle, smaller towards the edge, and none much closer to
/// another than a third of its width. Fewer, if they find no room.
#[must_use]
pub fn members(key: Key, count: u32, width: f32) -> Vec<Placement> {
    let width = width.max(0.01);
    let outer = radius(count, width);
    let mut placed: Vec<Placement> = Vec::new();
    for i in 0..count * TRIES {
        if placed.len() >= math::index(count) {
            break;
        }
        let key = key.child(i);
        // Denser in the middle than an even spread.
        let t = math::powf(key.unit(Purpose::Place), 0.75);
        let (s, c) = math::sin_cos(key.unit(Purpose::Azimuth) * math::TAU);
        let pos = Vec3::new(c, 0.0, s) * outer * t;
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
                assert!(a.pos.length() <= radius(16, width) + 1e-4);
                assert!(a.pos.y == 0.0 && a.scale > 0.5 && a.scale < 1.2);
                for b in &all[i + 1..] {
                    assert!(a.pos.distance(b.pos) >= width * 0.3 * 0.65 * 0.85);
                }
            }
        }
    }

    #[test]
    fn members_are_the_same_for_the_same_key() {
        let key = Key::new(Seed(3));
        assert_eq!(members(key, 9, 1.0), members(key, 9, 1.0));
    }
}
