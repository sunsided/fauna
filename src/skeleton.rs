//! What a plant grows into before it becomes triangles: stems and the organs on them.
//!
//! Every growth algorithm gives a [`Skeleton`], and every mesh, from the finest to the
//! coarsest, comes from one. That is what keeps the levels of detail alike.

use std::ops::Range;

use glam::Vec3;

use crate::math::{count, index};
use crate::seed::{Key, Purpose};

/// The most stems a plant can have. Growth stops there, whatever the species asks for.
pub const MAX_STEMS: usize = 20_000;

/// The most organs a plant can have.
pub const MAX_ORGANS: usize = 60_000;

/// The most stem points a plant can have.
pub const MAX_POINTS: usize = 200_000;

/// The stems and organs of one plant, in metres. The plant stands at the origin and grows along
/// +Y, unless it grows on a [`Surface`](crate::Surface): then it is where the surface is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    /// The stems. A parent comes before its children.
    pub stems: Vec<Stem>,
    /// The points of all stems, see [`Stem::points`].
    pub points: Vec<StemPoint>,
    /// Leaves, petals and the like.
    pub organs: Vec<Organ>,
    /// The ribs along all stems, as on a cactus; `None` for round stems.
    pub ribs: Option<Ribs>,
}

/// Ribs along the stems of a [`Skeleton`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ribs {
    /// Their number around a stem, 3 or more.
    pub count: u32,
    /// The depth of the grooves between them, as a share of the radius, from 0 to 1.
    pub depth: f32,
}

/// One stem: a trunk, a branch, a twig, a vine.
#[derive(Clone, Debug, PartialEq)]
pub struct Stem {
    /// The stem it grows from, or `None` if it grows from the ground.
    pub parent: Option<u32>,
    /// Its points in [`Skeleton::points`], at least two.
    pub points: Range<u32>,
    /// 0 for a trunk, 1 for its branches and so on.
    pub level: u8,
    /// How much the stem matters for the look of the plant, above 0. Never more than its parent's.
    pub importance: f32,
    /// The limb that the stem moves with in the wind, as a hash.
    pub limb: u32,
}

/// A point on the axis of a stem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StemPoint {
    /// Its position.
    pub pos: Vec3,
    /// Radius of the stem there.
    pub radius: f32,
    /// Distance from the start of the stem, along it.
    pub along: f32,
    /// How far the wind moves the point with its limb, from 0 at the trunk to about 1 at the tips.
    pub sway: f32,
}

/// What an [`Organ`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrganKind {
    /// A leaf, a sprig with several leaves, or a leaflet.
    Leaf,
    /// A petal, or a whole small blossom.
    Petal,
    /// The middle of a flower head.
    Disc,
    /// The cap of a mushroom, round [`Organ::dir`] with [`Organ::length`] as its radius.
    Cap,
}

/// A flat part on a stem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Organ {
    /// What it is.
    pub kind: OrganKind,
    /// The stem it grows from, in [`Skeleton::stems`].
    pub stem: u32,
    /// Where it is attached.
    pub pos: Vec3,
    /// Unit vector from its base to its tip.
    pub dir: Vec3,
    /// Unit vector that its upper side faces, perpendicular to `dir`.
    pub normal: Vec3,
    /// Length along `dir`. For a [`OrganKind::Disc`], its radius.
    pub length: f32,
    /// Width across.
    pub width: f32,
    /// The order in which organs go as the plant gets further away: those near 1 go first.
    pub rank: f32,
    /// How old it is, from 0 for fresh to 1 for fully grown.
    pub age: f32,
    /// Which of the species' looks it has.
    pub variant: u8,
    /// How far the wind moves its base with the limb, see [`StemPoint::sway`].
    pub sway: f32,
    /// A random number from 0 to 1 for colour differences.
    pub tint: f32,
}

impl Skeleton {
    /// The smallest box around the stems and organs, as its lowest and highest corner. Both are
    /// zero for an empty skeleton.
    #[must_use]
    pub fn bounds(&self) -> [Vec3; 2] {
        let stems = self.points.iter().map(|p| (p.pos, p.radius));
        let bases = self.organs.iter().map(|o| (o.pos, 0.0));
        let tips = self.organs.iter().map(|o| (o.pos + o.dir * o.length, 0.0));

        stems
            .chain(bases)
            .chain(tips)
            .map(|(p, r)| [p - Vec3::splat(r), p + Vec3::splat(r)])
            .reduce(|[a, b], [c, d]| [a.min(c), b.max(d)])
            .unwrap_or([Vec3::ZERO; 2])
    }

    /// The points of `stem`.
    #[must_use]
    pub fn points_of(&self, stem: &Stem) -> &[StemPoint] {
        &self.points[index(stem.points.start)..index(stem.points.end)]
    }

    /// Add a stem through `points`. Returns its number, or `None` if it has fewer than two points
    /// or the plant is full.
    pub(crate) fn add_stem(
        &mut self,
        parent: Option<u32>,
        level: u8,
        limb: u32,
        points: &[StemPoint],
    ) -> Option<u32> {
        let full = self.stems.len() >= MAX_STEMS || self.points.len() + points.len() > MAX_POINTS;
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return None;
        };
        if full || points.len() < 2 {
            return None;
        }

        // A stem's area as seen from the side: what would be missing without it.
        let own = (first.radius + last.radius) * last.along;
        let start = count(self.points.len());
        self.points.extend_from_slice(points);
        self.stems.push(Stem {
            parent,
            points: start..count(self.points.len()),
            level,
            importance: own.max(f32::MIN_POSITIVE),
            limb,
        });

        Some(count(self.stems.len()) - 1)
    }

    /// Add an organ, unless the plant is full or the organ has no size.
    pub(crate) fn add_organ(&mut self, organ: Organ) {
        if self.organs.len() < MAX_ORGANS && organ.length > 0.0 && organ.width > 0.0 {
            self.organs.push(organ);
        }
    }

    /// Raise the importance of parents to that of their children, so that a stem never goes
    /// before something that grows on it.
    pub(crate) fn settle_importance(&mut self) {
        for i in (0..self.stems.len()).rev() {
            let importance = self.stems[i].importance;
            if let Some(parent) = self.stems[i].parent {
                let parent = &mut self.stems[index(parent)];
                parent.importance = parent.importance.max(importance);
            }
        }
    }
}

/// The [`Organ::rank`] of organ number `i` on the stem at `stem`. The ranks of neighbours are far
/// apart, so a stem thins out evenly.
pub(crate) fn rank(stem: Key, i: u32) -> f32 {
    // The bits of `i` mirrored at the binary point: 0, 1/2, 1/4, 3/4, 1/8, ...
    let spread = crate::math::float(i.reverse_bits() >> 8) / 16_777_216.0;

    (spread + stem.unit(Purpose::Rank)).fract()
}

/// The point at the share `t` of the way from the first to the last of `points`, and the
/// direction of the stem there.
pub(crate) fn sample(points: &[StemPoint], t: f32) -> (StemPoint, Vec3) {
    let last = points.len() - 1;
    let place = t.clamp(0.0, 1.0) * crate::math::float(count(last));
    let i = index(crate::math::round(place - 0.5, count(last - 1)));
    let (a, b) = (points[i], points[i + 1]);
    let mix = place - crate::math::float(count(i));
    let point = StemPoint {
        pos: a.pos.lerp(b.pos, mix),
        radius: crate::math::lerp(a.radius, b.radius, mix),
        along: crate::math::lerp(a.along, b.along, mix),
        sway: crate::math::lerp(a.sway, b.sway, mix),
    };

    (point, (b.pos - a.pos).normalize_or(Vec3::Y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::Seed;

    /// A straight stem of two segments.
    fn line(radius: f32) -> [StemPoint; 3] {
        [0.0, 1.0, 2.0].map(|y| StemPoint {
            pos: Vec3::Y * y,
            radius,
            along: y,
            sway: 0.0,
        })
    }

    #[test]
    fn sampling_interpolates() {
        let points = line(0.1);
        for (t, y) in [(0.0, 0.0), (0.25, 0.5), (0.75, 1.5), (1.0, 2.0)] {
            let (point, dir) = sample(&points, t);
            assert!((point.pos.y - y).abs() < 1e-6);
            assert!(dir.abs_diff_eq(Vec3::Y, 1e-6));
        }
    }

    #[test]
    fn parents_outrank_children() {
        let mut skeleton = Skeleton::default();
        let parent = skeleton.add_stem(None, 0, 0, &line(0.01)).unwrap();
        let _ = skeleton.add_stem(Some(parent), 1, 0, &line(0.5)).unwrap();
        skeleton.settle_importance();

        assert!(skeleton.stems[0].importance >= skeleton.stems[1].importance);
    }

    #[test]
    fn ranks_are_spread_within_a_stem() {
        let stem = Key::new(Seed(3));
        let mut ranks: Vec<_> = (0..8).map(|i| rank(stem, i)).collect();
        ranks.sort_by(f32::total_cmp);
        assert!(ranks.windows(2).all(|w| w[1] - w[0] > 0.1), "{ranks:?}");
    }
}
