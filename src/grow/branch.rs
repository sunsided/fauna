//! Trees, bushes and ferns: stems that carry stems, described by a few numbers per generation.
//!
//! The approach is that of Weber and Penn, "Creation and Rendering of Realistic Trees", 1995.

use std::collections::VecDeque;

use glam::Vec3;

use super::{Course, MAX_CHILDREN, lean, radians, size};
use crate::math::{self, GOLDEN_ANGLE, TAU, count, float};
use crate::seed::{Key, Purpose};
use crate::skeleton::{Organ, OrganKind, Skeleton, StemPoint, rank, sample};
use crate::species::{Branching, Crown, Leaf, Level};

/// The most generations of stems.
const MAX_LEVELS: usize = 5;
/// Height of the trunk as a share of the plant's: the top branches reach above it.
const TRUNK_SHARE: f32 = 0.87;
/// The child of a trunk's key for its roots, after those of its branches.
const ROOTS: u32 = MAX_CHILDREN + 1;

impl Level {
    /// A trunk, to fill in the fields that do not count for one.
    pub const TRUNK: Self = Self {
        count: 1,
        start: 0.0,
        whorl: 1,
        flat: false,
        length: 1.0,
        length_spread: 0.0,
        angle: 0.0,
        angle_top: 0.0,
        radius: 1.0,
        lift: 0.0,
        gnarl: 0.0,
        segments: 8,
    };

    /// A branch, to fill in the fields that rarely differ.
    pub const BRANCH: Self = Self {
        count: 10,
        radius: 0.5,
        length: 0.4,
        angle: 60.0,
        angle_top: 40.0,
        segments: 5,
        ..Self::TRUNK
    };
}

impl Crown {
    /// How long the branches are at the height `t`, from 0 at the bottom to 1 at the top of the
    /// crown, as a share of the longest.
    fn reach(self, t: f32) -> f32 {
        match self {
            Self::Column => 1.0,
            Self::Round => 0.35 + 0.65 * (1.0 - (2.0 * t - 0.8) * (2.0 * t - 0.8) / 1.44).max(0.0),
            Self::Dome => 0.2 + 0.8 * (1.0 - t * t).max(0.0).sqrt(),
            Self::Cone => 1.0 - 0.93 * t,
            Self::Vase => 0.35 + 0.65 * t,
        }
    }
}

/// A stem that still has to grow.
struct Pending {
    /// The stem it grows from.
    parent: Option<u32>,
    /// Its generation.
    level: usize,
    /// Its place for random numbers.
    key: Key,
    /// Its course.
    course: Course,
    /// The limb it belongs to.
    limb: u32,
}

/// Grows one plant.
struct Grower<'a> {
    /// The rules.
    growth: &'a Branching,
    /// The shape of the leaves.
    leaf: &'a Leaf,
    /// The plant so far.
    skeleton: Skeleton,
    /// Stems that still have to grow, parents before children.
    queue: VecDeque<Pending>,
}

/// Grow the plant at `key`.
pub(super) fn grow(growth: &Branching, leaf: &Leaf, key: Key) -> Skeleton {
    let mut grower = Grower {
        growth,
        leaf,
        skeleton: Skeleton::default(),
        queue: VecDeque::new(),
    };
    grower.plant_trunks(key);
    while let Some(stem) = grower.queue.pop_front() {
        grower.grow_stem(&stem);
    }

    grower.skeleton
}

impl Grower<'_> {
    /// Put the trunks into the queue.
    fn plant_trunks(&mut self, key: Key) {
        let Some(level) = self.growth.levels.first() else {
            return;
        };
        let trunks = self.growth.trunks.clamp(1, MAX_CHILDREN);
        let height = key.vary(
            Purpose::Length,
            size(self.growth.height)
                * if self.growth.crown == Crown::Cone {
                    0.96
                } else {
                    TRUNK_SHARE
                },
            self.growth.height_spread,
        );
        for i in 0..trunks {
            let key = key.child(i);
            let azimuth = float(i) * GOLDEN_ANGLE + key.unit(Purpose::Azimuth);
            // The first trunks stand upright, the last lean the most.
            let outward = if trunks == 1 {
                1.0
            } else {
                ((float(i) + 0.5) / float(trunks)).sqrt()
            };
            let angle = radians(self.growth.lean) * outward * key.vary(Purpose::Angle, 0.8, 0.25);
            let dir = lean(Vec3::Y, azimuth, angle);
            let radius = size(self.growth.radius);
            let base = Vec3::new(dir.x, 0.0, dir.z) * if trunks == 1 { 0.0 } else { radius * 3.0 };
            let shorter = if trunks == 1 {
                1.0
            } else {
                1.0 - 0.25 * outward
            };
            self.queue.push_back(Pending {
                parent: None,
                level: 0,
                key,
                course: Course {
                    pos: base,
                    dir,
                    length: key.vary(Purpose::Length, height * shorter, 0.08 * outward),
                    radius,
                    tip: 0.12,
                    lift: level.lift,
                    gnarl: level.gnarl,
                    segments: level.segments,
                    sway: [0.0, 0.0],
                },
                limb: key.bits(),
            });
        }
    }

    /// Grow a stem with its leaves, and put its children into the queue.
    fn grow_stem(&mut self, stem: &Pending) {
        let mut points = stem.course.points(stem.key);
        if stem.level == 0 {
            self.flare(&mut points);
        }

        let level = u8::try_from(stem.level).expect("at most MAX_LEVELS levels");
        let Some(id) = self
            .skeleton
            .add_stem(stem.parent, level, stem.limb, &points)
        else {
            return;
        };
        if stem.level == 0 {
            self.grow_roots(stem, id, &points);
        }
        if count(stem.level) >= self.growth.foliage.level {
            self.grow_leaves(stem, id, &points);
        } else if self.growth.crown == Crown::Cone {
            self.grow_leader(stem, id, &points);
        }

        let next = stem.level + 1;
        if next < self.growth.levels.len().min(MAX_LEVELS) {
            self.queue_children(stem, id, &points);
        }
    }

    /// Widen the foot of a trunk.
    fn flare(&self, points: &mut [StemPoint]) {
        let height = size(self.growth.radius) * 5.0 + 1e-3;
        for point in points {
            let near = (1.0 - point.along / height).max(0.0);
            point.radius *= 1.0 + size(self.growth.flare) * near * near;
        }
    }

    /// Let roots run out from the foot of a tree's trunk `id` and into the ground, so that the tree
    /// stands in the ground and not on it. Trees with several trunks, with a slight flare or with
    /// leaves only at the top (a palm) have none that show.
    fn grow_roots(&mut self, trunk: &Pending, id: u32, points: &[StemPoint]) {
        let flare = size(self.growth.flare);
        let has_limbs = self.growth.levels.get(1).is_some_and(|l| l.start < 0.9);
        if self.growth.trunks != 1 || flare < 0.3 || !has_limbs {
            return;
        }
        let radius = size(self.growth.radius) * (1.0 + flare);
        let key = trunk.key.child(ROOTS);
        // From the axis, so that no gap shows at the joint.
        let (foot, _) = sample(
            points,
            (radius * 1.1 / trunk.course.length.max(1e-3)).min(1.0),
        );
        // Wider flares spread on more roots.
        let roots = 4 + math::round(flare * 5.0, 3);
        for i in 0..roots {
            let key = key.child(i);
            let azimuth = (float(i) + 0.6 * key.signed(Purpose::Azimuth)) * TAU / float(roots);
            let (s, c) = math::sin_cos(azimuth);
            let out = Vec3::new(c, 0.0, s);
            let dip = radians(key.vary(Purpose::Angle, 22.0, 0.3));
            let course = Course {
                pos: foot.pos,
                dir: out * math::cos(dip) - Vec3::Y * math::sin(dip),
                length: key.vary(Purpose::Length, radius * 6.0, 0.3),
                radius: key.vary(Purpose::Radius, radius * 0.42, 0.25),
                tip: 0.15,
                // They bend down, into the ground.
                lift: -0.8,
                gnarl: 14.0,
                segments: 5,
                sway: [0.0, 0.0],
            };
            self.skeleton
                .add_stem(Some(id), 1, trunk.limb, &course.points(key));
        }
    }

    /// Put the children of `stem` into the queue.
    fn queue_children(&mut self, stem: &Pending, id: u32, points: &[StemPoint]) {
        let level = &self.growth.levels[stem.level + 1];
        let children = level.count.min(MAX_CHILDREN);
        let whorl = level.whorl.max(1);
        for i in 0..children {
            let key = stem.key.child(i);
            // Members of a whorl share a height. Others are shifted a little.
            let turn = float(i / whorl) * float(whorl) / float(children);
            let shift = stem.key.child(i / whorl).unit(Purpose::Place) * 0.8 * float(whorl)
                / float(children);
            let up = (turn + shift).min(1.0);
            let start = size(level.start).min(1.0);
            let (at, along) = sample(points, start + (1.0 - start) * up);
            let angle = radians(math::lerp(level.angle, level.angle_top, up));
            let angle = key.vary(Purpose::Angle, angle, 0.14);
            let dir = direction(along, (i, whorl), level.flat, angle, key);
            let reach = if stem.level == 0 {
                self.growth.crown.reach(up)
            } else {
                1.0 - 0.55 * up
            };
            let length = key.vary(
                Purpose::Length,
                stem.course.length * size(level.length) * reach,
                level.length_spread,
            );
            let is_limb = stem.level == 0;
            let sway = if is_limb { 0.0 } else { at.sway };
            self.queue.push_back(Pending {
                parent: Some(id),
                level: stem.level + 1,
                key,
                course: Course {
                    // From the axis, so that no gap shows at the joint.
                    pos: at.pos,
                    dir,
                    length,
                    radius: (at.radius * size(level.radius)).min(at.radius) * (0.55 + 0.45 * reach),
                    tip: 0.2,
                    lift: level.lift,
                    gnarl: level.gnarl,
                    segments: level.segments,
                    sway: [sway, if is_limb { 0.8 } else { sway + 0.2 }],
                },
                limb: if is_limb { key.bits() } else { stem.limb },
            });
        }
    }

    /// Let a conifer end in a leaf that points up.
    fn grow_leader(&mut self, stem: &Pending, id: u32, points: &[StemPoint]) {
        let (at, along) = sample(points, 1.0);
        let length = size(self.growth.foliage.size) * 0.7;
        for i in 0..3 {
            let key = stem.key.child(i).child(0);
            let side = math::perpendicular(along);
            self.skeleton.add_organ(Organ {
                kind: OrganKind::Leaf,
                stem: id,
                pos: at.pos - along * (length * 0.35),
                dir: along,
                normal: math::rotate(side, along, float(i) * TAU / 6.0),
                length,
                width: length * self.leaf.card_width() * 0.6,
                rank: 0.0,
                age: 0.5,
                variant: variant(key),
                sway: at.sway,
                tint: key.unit(Purpose::Tint),
            });
        }
    }

    /// Grow the leaves of `stem`, whose number is `id`.
    fn grow_leaves(&mut self, stem: &Pending, id: u32, points: &[StemPoint]) {
        let foliage = &self.growth.foliage;
        let leaves = foliage.count.min(MAX_CHILDREN);
        let key = stem.key.child(u32::MAX);
        for i in 0..leaves {
            let leaf = key.child(i);
            let up = if leaves == 1 {
                1.0
            } else {
                float(i) / float(leaves - 1)
            };
            let start = size(foliage.start).min(1.0);
            let (at, along) = sample(points, start + (1.0 - start) * up);
            // Towards the tip, leaves point ahead more and more; the last one ends the stem.
            let angle = radians(foliage.angle) * (1.0 - 0.75 * up * up * up);
            let dir = direction(
                along,
                (i, 1),
                foliage.flat,
                leaf.vary(Purpose::Angle, angle, 0.15),
                leaf,
            );
            // The leaflets of a frond are longest in the middle.
            let outline = if foliage.flat { frond_outline(up) } else { 1.0 };
            let length = leaf.vary(
                Purpose::Length,
                size(foliage.size).min(stem.course.length * 0.8) * outline,
                foliage.size_spread,
            );
            let face = along.lerp(Vec3::Y, size(foliage.skyward).min(1.0));
            let roll = if foliage.flat { 0.15 } else { 0.5 } * leaf.signed(Purpose::Roll);
            self.skeleton.add_organ(Organ {
                kind: OrganKind::Leaf,
                stem: id,
                pos: at.pos,
                dir,
                normal: math::rotate(math::reject(face, dir), dir, roll),
                length,
                width: length * self.leaf.card_width(),
                rank: rank(key, i),
                age: 1.0 - 0.5 * up,
                variant: variant(leaf),
                sway: at.sway,
                tint: leaf.unit(Purpose::Tint),
            });
        }
    }
}

/// How long leaflets are at the share `t` of a frond.
fn frond_outline(t: f32) -> f32 {
    let rise = math::smoothstep(-0.25, 0.3, t);

    rise * (1.0 - 0.82 * t * t * t)
}

/// One of four looks.
fn variant(key: Key) -> u8 {
    u8::try_from(math::round(key.unit(Purpose::Variant) * 4.0 - 0.5, 3)).expect("at most 3")
}

/// The direction of child number `i` of a stem that runs along `along`, at `angle` radians to it.
fn direction(along: Vec3, (i, whorl): (u32, u32), flat: bool, angle: f32, key: Key) -> Vec3 {
    if flat {
        // Left and right of the plane that the stem bends in.
        let side = along
            .cross(Vec3::Y)
            .try_normalize()
            .unwrap_or_else(|| math::perpendicular(along));
        let side = if i.is_multiple_of(2) { side } else { -side };
        let side = math::rotate(side, along, 0.12 * key.signed(Purpose::Azimuth));
        let (s, c) = math::sin_cos(angle);
        return along * c + side * s;
    }

    let turn = float(i % whorl) / float(whorl) * TAU + float(i / whorl) * GOLDEN_ANGLE;

    lean(along, turn + 0.35 * key.signed(Purpose::Azimuth), angle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::Seed;
    use crate::species::{Habit, oak};

    #[test]
    fn trees_have_the_height_they_should() {
        let species = oak();
        let Habit::Branching(growth) = &species.habit else {
            panic!("an oak branches");
        };
        for seed in 0..20 {
            let oak = grow(growth, &species.leaf, Key::new(Seed(seed)));
            let top = oak.bounds()[1].y;
            let height = growth.height;
            assert!((0.65 * height..1.4 * height).contains(&top), "{top}");
            assert!(oak.stems.len() > 200, "{}", oak.stems.len());
        }
    }

    #[test]
    fn children_start_on_their_parents() {
        let species = oak();
        let Habit::Branching(growth) = &species.habit else {
            panic!("an oak branches");
        };
        let oak = grow(growth, &species.leaf, Key::new(Seed(1)));
        for stem in &oak.stems {
            let Some(parent) = stem.parent else { continue };
            let start = oak.points_of(stem)[0].pos;
            let parent = oak.points_of(&oak.stems[math::index(parent)]);
            let gap = parent
                .windows(2)
                .map(|w| distance(start, w[0].pos, w[1].pos))
                .fold(f32::MAX, f32::min);
            assert!(gap < 1e-3, "{gap}");
        }
    }

    /// The distance of `p` from the line between `a` and `b`.
    fn distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
        let t = (p - a).dot(b - a) / (b - a).length_squared();
        p.distance(a.lerp(b, t.clamp(0.0, 1.0)))
    }
}
