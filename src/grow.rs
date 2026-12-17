//! Growth: from a species and a seed to a [`Skeleton`].

mod branch;
mod cactus;
mod climb;
mod flower;
mod mushroom;

use glam::Vec3;

use crate::math::{self, float};
use crate::seed::{Key, Purpose, Seed};
use crate::skeleton::{Skeleton, StemPoint};
use crate::species::{Habit, Species};
use crate::surface::{Host, Surface};

/// The most children a stem can have, whatever the species says.
const MAX_CHILDREN: u32 = 2000;
/// The most segments a stem can have.
const MAX_SEGMENTS: u32 = 64;
/// Edge length of the ground that a climber without a surface creeps over, in metres.
const GROUND: f32 = 40.0;

/// Grow a plant. The same `species`, `seed` and `host` always give the same skeleton, bit for
/// bit, on every platform.
///
/// `host` is the surface for climbers; without one, they creep over flat ground. Other plants
/// ignore it. Moss and grass have no skeleton, so theirs is empty: see
/// [`PlantMesh::levels`](crate::PlantMesh::levels) and the renderer.
#[must_use]
pub fn grow(species: &Species, seed: Seed, host: Option<&Host<'_>>) -> Skeleton {
    let key = Key::new(seed);
    let mut skeleton = match &species.habit {
        Habit::Branching(growth) => branch::grow(growth, &species.leaf, key),
        Habit::Flower(growth) => flower::grow(growth, &species.leaf, key),
        Habit::Climber(growth) => {
            let ground = Surface::ground(GROUND);
            let flat = Host {
                surface: &ground,
                root: Vec3::ZERO,
            };
            climb::grow(growth, &species.leaf, key, host.unwrap_or(&flat))
        }
        Habit::Mushroom(growth) => mushroom::grow(growth, key),
        Habit::Cactus(growth) => cactus::grow(growth, key),
        Habit::Moss(_) | Habit::Grass(_) => Skeleton::default(),
    };
    skeleton.settle_importance();

    skeleton
}

/// The course of a stem that is about to grow.
#[derive(Clone, Copy, Debug)]
struct Course {
    /// Where it starts.
    pos: Vec3,
    /// The direction it starts in, as a unit vector.
    dir: Vec3,
    /// Its length.
    length: f32,
    /// Its radius at the start.
    radius: f32,
    /// Its radius at the end, as a share of `radius`.
    tip: f32,
    /// How strongly it bends up, see [`Level::lift`](crate::species::Level::lift).
    lift: f32,
    /// The largest random bend per segment, in degrees.
    gnarl: f32,
    /// Number of segments.
    segments: u32,
    /// [`StemPoint::sway`] at the start and at the end.
    sway: [f32; 2],
}

impl Course {
    /// The points of the stem.
    fn points(&self, key: Key) -> Vec<StemPoint> {
        let segments = self.segments.clamp(1, MAX_SEGMENTS);
        let step = self.length / float(segments);
        let (mut pos, mut dir) = (self.pos, self.dir);
        let mut points = Vec::with_capacity(math::index(segments) + 1);
        for i in 0..=segments {
            let t = float(i) / float(segments);
            points.push(StemPoint {
                pos,
                // Branches keep their girth for a while and then run out quickly.
                radius: self.radius * math::lerp(1.0, self.tip, math::powf(t, 1.2)),
                along: step * float(i),
                sway: math::lerp(self.sway[0], self.sway[1], t),
            });
            dir = self.bend(dir, key.child(i), 1.0 / float(segments));
            pos += dir * step;
        }

        points
    }

    /// `dir` after one more segment, which is a share of `part` of the stem.
    fn bend(&self, dir: Vec3, key: Key, part: f32) -> Vec3 {
        let side = math::perpendicular(dir);
        let gnarl = radians(self.gnarl);
        let bent = math::rotate(dir, side, gnarl * key.signed(Purpose::BendX));
        let bent = math::rotate(bent, dir.cross(side), gnarl * key.signed(Purpose::BendZ));

        (bent + Vec3::Y * (signed(self.lift) * part))
            .try_normalize()
            .unwrap_or(dir)
    }
}

/// `dir` leaned by `angle` radians away from itself, towards `azimuth` radians around it.
fn lean(dir: Vec3, azimuth: f32, angle: f32) -> Vec3 {
    let side = math::rotate(math::perpendicular(dir), dir, azimuth);
    let (s, c) = math::sin_cos(angle);

    dir * c + side * s
}

/// A number of either sign that a species gives, safe to calculate with.
fn signed(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-1000.0, 1000.0)
    } else {
        0.0
    }
}

/// An angle that a species gives in degrees, in radians.
fn radians(degrees: f32) -> f32 {
    signed(degrees).to_radians()
}

/// A value that a species gives for a length or share, safe to calculate with.
fn size(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 1000.0)
    } else {
        0.0
    }
}
