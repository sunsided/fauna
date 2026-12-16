//! Climbers: shoots that feel their way over a surface.
//!
//! Each shoot moves from leaf to leaf, pulled up by the light, kept straight by its own growth
//! and led astray by chance, and holds on to the closest surface. Luft described growth from such
//! forces in "An Ivy Generator", 2007; this is an implementation of its own.

use std::collections::BTreeMap;

use glam::Vec3;

use super::{MAX_CHILDREN, radians, size};
use crate::math::{self, TAU, count, float};
use crate::seed::{Key, Purpose};
use crate::skeleton::{MAX_POINTS, MAX_STEMS, Organ, OrganKind, Skeleton, StemPoint, rank};
use crate::species::{Climber, Leaf};
use crate::surface::{Hit, Host};

/// The most leaves along a shoot.
const MAX_NODES: u32 = 600;
/// Number of leaves after which a shoot without a hold stops, if it does not hang.
const DROOP: u32 = 3;
/// The angles at which a shoot looks for free space, in radians.
const FEELERS: [f32; 3] = [0.0, 0.6, -0.6];

/// One shoot.
struct Shoot {
    /// Its place for random numbers.
    key: Key,
    /// The shoot it grew from, and at which of its nodes.
    parent: Option<(usize, usize)>,
    /// Number of nodes it will have at most.
    nodes: u32,
    /// The nodes so far.
    path: Vec<Node>,
    /// Where it is heading.
    heading: Vec3,
    /// Number of nodes since it lost its hold.
    loose: u32,
    /// Whether it has stopped.
    done: bool,
}

/// A place on a shoot where a leaf can grow.
#[derive(Clone, Copy)]
struct Node {
    /// Where it is.
    pos: Vec3,
    /// The unit vector away from the surface.
    normal: Vec3,
    /// Whether it has no hold.
    loose: bool,
}

/// Grows one plant.
struct Walker<'a> {
    /// The rules.
    growth: &'a Climber,
    /// The shape of the leaves.
    leaf: &'a Leaf,
    /// What it grows on.
    host: &'a Host<'a>,
    /// All shoots. Parents come first.
    shoots: Vec<Shoot>,
    /// Number of leaves per cell of space.
    crowd: BTreeMap<[i32; 3], u32>,
    /// Number of nodes of all shoots.
    total: usize,
}

/// Grow the climber at `key` on `host`.
pub(super) fn grow(growth: &Climber, leaf: &Leaf, key: Key, host: &Host<'_>) -> Skeleton {
    let mut walker = Walker {
        growth,
        leaf,
        host,
        shoots: Vec::new(),
        crowd: BTreeMap::new(),
        total: 0,
    };
    walker.plant(key);
    // All shoots grow at the same pace, so that they compete for space like real ones.
    for _ in 0..MAX_NODES {
        let mut growing = false;
        for i in 0..walker.shoots.len() {
            growing |= walker.advance(i);
        }

        if !growing {
            break;
        }
    }

    walker.finish()
}

impl Walker<'_> {
    /// Distance between two nodes.
    fn step(&self) -> f32 {
        size(self.growth.internode).max(0.01)
    }

    /// Start the shoots at the root.
    fn plant(&mut self, key: Key) {
        let Some(root) = self.host.surface.closest(self.host.root, 5.0) else {
            return;
        };
        // The search can start on the surface itself or behind it: look again from the front.
        let normal = root.normal;
        let nodes = math::round(size(self.growth.length) / self.step(), MAX_NODES);
        let shoots = self.growth.shoots.clamp(1, MAX_CHILDREN);
        for i in 0..shoots {
            let key = key.child(i);
            let up = math::reject(Vec3::Y, normal);
            let fan = if normal.y > 0.7 { TAU } else { 2.2 };
            let angle =
                fan * ((float(i) + 0.5) / float(shoots) - 0.5) + 0.3 * key.signed(Purpose::Azimuth);
            let start = Node {
                pos: root.pos + normal * size(self.growth.radius),
                normal,
                loose: false,
            };
            self.shoots.push(Shoot {
                key,
                parent: None,
                nodes: math::round(
                    key.vary(Purpose::Length, float(nodes) * 0.8, 0.25),
                    MAX_NODES,
                ),
                path: vec![start],
                heading: math::rotate(up, normal, angle),
                loose: 0,
                done: false,
            });
        }
    }

    /// Grow shoot number `i` by one node. Returns whether it is still growing.
    fn advance(&mut self, i: usize) -> bool {
        let shoot = &self.shoots[i];
        let number = count(shoot.path.len());
        let full = self.total >= MAX_POINTS / 2;
        if shoot.done || number > shoot.nodes || full {
            return false;
        }

        let key = shoot.key.child(number);
        let last = *shoot.path.last().expect("a shoot starts with a node");
        let (node, heading) = self.next_node(shoot, last, key);
        let crowd = self.crowd.entry(self.cell(node.pos)).or_default();
        *crowd += 1;
        let crowded = *crowd > self.growth.crowding.max(1);

        self.total += 1;
        let shoot = &mut self.shoots[i];
        shoot.heading = heading;
        shoot.loose = if node.loose { shoot.loose + 1 } else { 0 };
        shoot.path.push(node);
        shoot.done = crowded || (!self.growth.hang && shoot.loose >= DROOP);
        if !node.loose && number > 2 && key.unit(Purpose::Chance) < self.growth.branching {
            self.branch(i, key);
        }

        true
    }

    /// The cell of space that `p` is in, for counting leaves.
    fn cell(&self, p: Vec3) -> [i32; 3] {
        let edge = (size(self.growth.leaf_size) * 0.5).max(0.02);
        let cell = (p / edge).floor();

        #[expect(clippy::cast_possible_truncation, reason = "the cast saturates")]
        cell.to_array().map(|x| x as i32)
    }

    /// The node after `last` and the heading there.
    fn next_node(&self, shoot: &Shoot, last: Node, key: Key) -> (Node, Vec3) {
        let wander = radians(self.growth.wander) * key.signed(Purpose::BendX);
        if last.loose {
            return self.hang(shoot.heading, last, key);
        }

        let up = math::reject(Vec3::Y, last.normal);
        // On flat ground there is no way up.
        let pull = size(self.growth.climb) * (1.0 - last.normal.y.abs()).clamp(0.0, 1.0);
        let wish = (shoot.heading + up * pull * 0.5)
            .try_normalize()
            .unwrap_or(shoot.heading);
        let wish = math::rotate(math::reject(wish, last.normal), last.normal, wander);
        let free = FEELERS
            .map(|angle| math::rotate(wish, last.normal, angle))
            .into_iter()
            .min_by_key(|dir| {
                self.crowd
                    .get(&self.cell(last.pos + dir * self.step() * 1.5))
                    .copied()
                    .unwrap_or(0)
            })
            .expect("three feelers");

        self.hold(last, free)
            .unwrap_or_else(|| self.hang(free, last, key))
    }

    /// The node one step from `last` along `heading` with a hold on the surface, if it has one.
    fn hold(&self, last: Node, heading: Vec3) -> Option<(Node, Vec3)> {
        let step = self.step();
        let lift = size(self.growth.radius);
        let surface = self.host.surface;
        // Inner corners first: the next wall is in the way.
        let wall = surface.ray(last.pos, heading, step + lift * 2.0);
        let Hit { pos, normal } =
            wall.or_else(|| surface.closest(last.pos + heading * step, step * 0.95))?;
        let node = Node {
            pos: pos + normal * lift,
            normal,
            loose: false,
        };
        // Around a corner, what was away from the old wall becomes along the new one.
        let ahead = if wall.is_some() {
            heading * 0.2 + last.normal
        } else {
            heading
        };

        Some((node, math::reject(ahead, normal)))
    }

    /// The node one step from `last` without a hold: the shoot bends down with its weight.
    fn hang(&self, heading: Vec3, last: Node, key: Key) -> (Node, Vec3) {
        let stray = Vec3::new(key.signed(Purpose::BendX), 0.0, key.signed(Purpose::BendZ)) * 0.15;
        let heading = (heading * 0.75 - Vec3::Y * 0.4 + stray).normalize_or(-Vec3::Y);
        let hit = self.host.surface.ray(last.pos, heading, self.step() * 1.5);
        if let Some(hit) = hit {
            let lift = size(self.growth.radius);
            let node = Node {
                pos: hit.pos + hit.normal * lift,
                normal: hit.normal,
                loose: false,
            };
            return (node, math::reject(heading, hit.normal));
        }

        let normal = math::reject(last.normal, heading);

        (
            Node {
                pos: last.pos + heading * self.step(),
                normal,
                loose: true,
            },
            heading,
        )
    }

    /// Start a new shoot at the last node of shoot number `i`.
    fn branch(&mut self, i: usize, key: Key) {
        let parent = &self.shoots[i];
        let (at, node) = (
            parent.path.len() - 1,
            *parent.path.last().expect("has nodes"),
        );
        let left = parent.nodes.saturating_sub(count(at));
        if self.shoots.len() >= MAX_STEMS / 2 || left < 4 {
            return;
        }

        let side = if key.unit(Purpose::Azimuth) < 0.5 {
            1.0
        } else {
            -1.0
        };
        let angle = side * key.vary(Purpose::Angle, 0.95, 0.35);
        self.shoots.push(Shoot {
            key: key.child(0),
            parent: Some((i, at)),
            nodes: math::round(
                float(left) * key.vary(Purpose::Length, 0.75, 0.3),
                MAX_NODES,
            ),
            path: vec![node],
            heading: math::rotate(parent.heading, node.normal, angle),
            loose: 0,
            done: false,
        });
    }

    /// Turn the shoots into stems and leaves.
    fn finish(self) -> Skeleton {
        let mut skeleton = Skeleton::default();
        // The radius and the stem number of each shoot, for its children.
        let mut stems: Vec<(Vec<StemPoint>, Option<u32>)> = Vec::with_capacity(self.shoots.len());
        for shoot in &self.shoots {
            let (radius, sway, parent) = match shoot.parent {
                Some((i, node)) => {
                    let at = stems[i].0[node];
                    (at.radius * 0.8, at.sway, stems[i].1)
                }
                None => (size(self.growth.radius), 0.0, None),
            };
            let points = shoot_points(shoot, radius, sway);
            let id = skeleton.add_stem(
                parent,
                u8::from(parent.is_some()),
                shoot.key.bits(),
                &points,
            );
            if let Some(id) = id {
                self.dress(shoot, (id, &points), &mut skeleton);
            }
            stems.push((points, id));
        }

        skeleton
    }

    /// Grow the leaves and roots of a shoot that has become the stem `id` through `points`.
    fn dress(&self, shoot: &Shoot, (id, points): (u32, &[StemPoint]), skeleton: &mut Skeleton) {
        let last = points.len() - 1;
        for (i, (node, point)) in shoot.path.iter().zip(points).enumerate().skip(1) {
            let number = count(i);
            let key = shoot.key.child(number).child(1);
            let ahead = (points[(i + 1).min(last)].pos - points[i - 1].pos).normalize_or(Vec3::Y);
            let age =
                (float(count(last - i)) * self.step() / (size(self.growth.length) * 0.35)).min(1.0);
            let side = if number.is_multiple_of(2) { 1.0 } else { -1.0 };
            let across = ahead.cross(node.normal) * side;
            let place = LeafPlace {
                key,
                number,
                node: *node,
                point: *point,
                across,
                age,
                stem: id,
            };
            self.grow_leaf(&place, skeleton);
            if key.unit(Purpose::Chance) < self.growth.roots && !node.loose {
                grow_root(&place, self.step(), skeleton);
            }
        }
    }

    /// Grow the leaf at `place`, with its stalk if the species has one.
    fn grow_leaf(&self, place: &LeafPlace, skeleton: &mut Skeleton) {
        let LeafPlace {
            key,
            number,
            node,
            point,
            across,
            age,
            stem,
        } = *place;
        let young = size(self.growth.leaf_young).min(1.0);
        let grown = math::lerp(young, 1.0, age);
        let length = key.vary(Purpose::Length, size(self.growth.leaf_size) * grown, 0.18);
        let petiole = size(self.growth.petiole) * math::lerp(0.5, 1.0, age);

        let mut base = point.pos + node.normal * (length * 0.14);
        let mut holder = stem;
        if petiole > 0.0 {
            let reach = across * 0.9 + node.normal * 0.75 + Vec3::Y * 0.65;
            let start = reach.normalize_or(node.normal);
            let points = stalk(&place.point, start, key.vary(Purpose::Place, petiole, 0.2));
            base = points[points.len() - 1].pos;
            holder = skeleton
                .add_stem(Some(stem), 2, key.bits(), &points)
                .unwrap_or(stem);
        }

        // Leaves turn their faces to the light and their tips down and outwards.
        let sky = if petiole > 0.0 { 0.75 } else { 0.35 };
        let tilt = across * (0.22 * key.signed(Purpose::Roll));
        let face = (node.normal + Vec3::Y * sky + tilt).normalize_or(node.normal);
        let down = if node.normal.y > 0.7 {
            across
        } else {
            across * 0.55 - Vec3::Y * 0.85
        };
        let dir = math::reject(down + node.normal * 0.2, face);
        skeleton.add_organ(Organ {
            kind: OrganKind::Leaf,
            stem: holder,
            pos: base,
            dir,
            normal: face,
            length,
            width: length * self.leaf.card_width(),
            rank: rank(place.key, number),
            age,
            // Older leaves are the more elaborate ones.
            variant: u8::try_from(math::round(age * 4.0 - 0.5, 3)).expect("at most 3"),
            sway: point.sway,
            tint: key.unit(Purpose::Tint),
        });
    }
}

/// Where a leaf of a climber grows.
#[derive(Clone, Copy)]
struct LeafPlace {
    /// Its place for random numbers.
    key: Key,
    /// Its number on the shoot.
    number: u32,
    /// The node.
    node: Node,
    /// The stem there.
    point: StemPoint,
    /// The unit vector along the surface to the leaf's side of the stem.
    across: Vec3,
    /// How old it is, from 0 to 1.
    age: f32,
    /// The stem it grows from.
    stem: u32,
}

/// The stem points of a shoot that starts with `radius` and `sway`.
fn shoot_points(shoot: &Shoot, radius: f32, sway: f32) -> Vec<StemPoint> {
    let last = float(count(shoot.path.len().max(2) - 1));
    let mut along = 0.0;
    let mut sway = sway;
    let mut before = shoot.path[0].pos;

    (0_u32..)
        .zip(&shoot.path)
        .map(|(i, node)| {
            let step = node.pos.distance(before);
            along += step;
            before = node.pos;
            if node.loose {
                sway = (sway + step * 0.35).min(1.0);
            } else {
                sway = 0.0;
            }
            StemPoint {
                pos: node.pos,
                radius: radius * math::lerp(1.0, 0.22, float(i) / last),
                along,
                sway,
            }
        })
        .collect()
}

/// An arching leaf stalk of `length` that starts at `from` along `dir`.
fn stalk(from: &StemPoint, dir: Vec3, length: f32) -> [StemPoint; 5] {
    let step = length / 4.0;
    let (mut pos, mut dir) = (from.pos, dir);

    [0, 1, 2, 3, 4].map(|i| {
        let t = float(i) / 4.0;
        let point = StemPoint {
            pos,
            radius: (from.radius * 0.5).min(length * 0.02) * (1.0 - 0.3 * t),
            along: step * float(i),
            sway: from.sway + 0.5 * t,
        };
        dir = (dir - Vec3::Y * 0.1).normalize_or(Vec3::Y);
        pos += dir * step;
        point
    })
}

/// Grow an aerial root that hangs down at `place`.
fn grow_root(place: &LeafPlace, step: f32, skeleton: &mut Skeleton) {
    let length = step * place.key.vary(Purpose::Radius, 3.0, 0.6);
    let mut pos = place.point.pos;
    let mut dir =
        (place.node.normal * 0.8 - place.across * 0.4 - Vec3::Y * 0.5).normalize_or(-Vec3::Y);
    let points = [0, 1, 2, 3, 4, 5].map(|i| {
        let t = float(i) / 5.0;
        let point = StemPoint {
            pos,
            radius: place.point.radius * 0.22 * (1.0 - 0.7 * t),
            along: length * t,
            sway: 0.4 * t,
        };
        dir = (dir - Vec3::Y * 0.55).normalize_or(-Vec3::Y);
        pos += dir * (length / 5.0);
        point
    });
    let _ = skeleton.add_stem(Some(place.stem), 2, place.key.child(2).bits(), &points);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::Seed;
    use crate::species::{Habit, Species, ivy, liana, monstera};
    use crate::surface::Surface;

    /// A box with a lower corner at `low`.
    fn cuboid(low: Vec3, size: Vec3) -> Surface {
        let corners: Vec<_> = (0..8_u32)
            .map(|i| low + size * Vec3::new(float(i & 1), float(i >> 1 & 1), float(i >> 2)))
            .collect();
        let quads = [
            [0, 4, 6, 2],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 2, 3, 1],
            [4, 5, 7, 6],
        ];
        let indices: Vec<_> = quads
            .iter()
            .flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]])
            .collect();

        Surface::new(&corners, &indices)
    }

    /// `species` on a wall of 4 m by 3 m.
    fn on_wall(species: &Species, seed: u32) -> (Skeleton, Surface) {
        let Habit::Climber(growth) = &species.habit else {
            panic!("{} climbs", species.name);
        };
        let wall = cuboid(Vec3::new(-2.0, 0.0, -0.3), Vec3::new(4.0, 3.0, 0.3));
        let host = Host {
            surface: &wall,
            root: Vec3::new(0.0, 0.05, 0.1),
        };
        let skeleton = grow(growth, &species.leaf, Key::new(Seed(seed)), &host);

        (skeleton, wall)
    }

    #[test]
    fn shoots_stay_on_the_wall() {
        for species in [ivy(), monstera()] {
            let (plant, wall) = on_wall(&species, 3);
            assert!(plant.organs.len() > 20, "{} leaves", plant.organs.len());
            for stem in plant.stems.iter().filter(|s| s.level < 2) {
                let points = plant.points_of(stem);
                let held = points
                    .iter()
                    .filter(|p| wall.closest(p.pos, 0.05).is_some())
                    .count();
                assert!(
                    held + math::index(DROOP) >= points.len(),
                    "{held} of {}",
                    points.len()
                );
            }
        }
    }

    #[test]
    fn ivy_covers_the_wall() {
        let (plant, _) = on_wall(&ivy(), 1);
        let [low, high] = plant.bounds();
        assert!(high.y > 1.5, "only {} m high", high.y);
        assert!(high.x - low.x > 1.5, "only {} m wide", high.x - low.x);
    }

    #[test]
    fn lianas_hang_free() {
        let (plant, wall) = on_wall(&liana(), 2);
        let free = plant
            .points
            .iter()
            .filter(|p| wall.closest(p.pos, 0.1).is_none())
            .count();
        assert!(free > 10, "{free} points hang");
    }
}
