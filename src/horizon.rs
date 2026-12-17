//! What hides behind hills. The ground itself is the occluder, so this needs nothing from the GPU
//! and works everywhere, also in the first frame after a jump. [`Land`](crate::land::Land) gives
//! the [`Hill`]s; any renderer can ask [`Horizon`] before it draws something.

use glam::{Vec2, Vec3};

use crate::math::{float, index, round};

/// Number of directions around the camera.
const BINS: u32 = 512;
/// Number of distances.
const RINGS: u32 = 32;

/// A rectangle of ground that nothing can be seen through below a height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hill {
    /// Its lowest x and z in metres.
    pub low: [f32; 2],
    /// Its highest x and z.
    pub high: [f32; 2],
    /// The lowest height of the ground in it.
    pub height: f32,
}

/// The slope up to which the ground covers the view, by direction and distance.
#[derive(Debug, Default)]
pub struct Horizon {
    /// Where the camera is.
    eye: Vec3,
    /// [`BINS`] slopes for each of [`RINGS`]. Ring `i` holds the ground nearer than `i` widths.
    slopes: Vec<f32>,
    /// Width of a ring in metres.
    ring: f32,
}

/// What a rectangle looks like from above, seen from the camera.
struct Seen {
    /// The nearest and the farthest distance.
    distances: [f32; 2],
    /// The lowest and the highest direction, in bins. They may lie outside `0..BINS`.
    directions: [f32; 2],
}

impl Seen {
    /// The rectangle `[low, high]`, unless the camera is in or above it.
    fn new(eye: Vec2, [low, high]: [Vec2; 2]) -> Option<Self> {
        let near = eye.distance(eye.clamp(low, high));
        if near <= 1e-3 {
            return None;
        }

        let corners = [
            low,
            Vec2::new(high.x, low.y),
            high,
            Vec2::new(low.x, high.y),
        ];
        let middle = direction((low + high) * 0.5 - eye);
        let bins = float(BINS);
        let mut seen = Self {
            distances: [near, near],
            directions: [middle, middle],
        };
        for corner in corners {
            let turn = direction(corner - eye) - middle;
            // The short way around.
            let turn = turn - bins * (turn / bins).round();
            seen.distances[1] = seen.distances[1].max(eye.distance(corner));
            seen.directions = [
                seen.directions[0].min(middle + turn),
                seen.directions[1].max(middle + turn),
            ];
        }

        Some(seen)
    }
}

/// The direction of `d` in bins. Not an angle, but it grows with the angle and needs no
/// trigonometry.
fn direction(d: Vec2) -> f32 {
    let p = d.x / (d.x.abs() + d.y.abs()).max(1e-6);

    (if d.y >= 0.0 { 1.0 - p } else { 3.0 + p }) * float(BINS / 4)
}

/// A bin for a number that may be outside `0..BINS`, by at most one turn.
fn bin(i: f32) -> usize {
    index(round(i + float(BINS), BINS * 3) % BINS)
}

impl Horizon {
    /// Forget what was seen, as the hills are others now.
    pub fn clear(&mut self) {
        self.slopes.clear();
    }

    /// Look at `hills` from `eye`. Does nothing if that has been done.
    pub fn look(&mut self, eye: Vec3, hills: &[Hill]) {
        if !self.slopes.is_empty() && self.eye == eye {
            return;
        }
        self.eye = eye;
        self.slopes.clear();
        if hills.is_empty() {
            return;
        }

        let from = Vec2::new(eye.x, eye.z);
        let seen: Vec<_> = hills
            .iter()
            .filter_map(|hill| {
                Some((
                    Seen::new(from, [hill.low.into(), hill.high.into()])?,
                    hill.height - eye.y,
                ))
            })
            .collect();
        let farthest = seen.iter().map(|(s, _)| s.distances[1]).fold(1.0, f32::max);
        self.ring = farthest / float(RINGS - 1);
        self.slopes.resize(index(BINS * RINGS), f32::MIN);
        for (seen, height) in &seen {
            // A ray that gets this low is in the ground before it leaves the rectangle.
            let slope = height / seen.distances[usize::from(*height > 0.0)];
            let ring = round((seen.distances[1] / self.ring).ceil(), RINGS - 1);
            let [low, high] = seen.directions;
            // Only directions that the rectangle fills.
            let mut at = low.ceil();
            while at + 1.0 <= high {
                let slot = &mut self.slopes[index(ring * BINS) + bin(at)];
                *slot = slot.max(slope);
                at += 1.0;
            }
        }
        for i in index(BINS)..self.slopes.len() {
            self.slopes[i] = self.slopes[i].max(self.slopes[i - index(BINS)]);
        }
    }

    /// Whether the ground hides all of a ball.
    #[must_use]
    pub fn hides_ball(&self, center: Vec3, radius: f32) -> bool {
        self.hides(center - radius, center + radius)
    }

    /// Whether the ground hides all of the box `[low, high]`.
    #[must_use]
    pub fn hides(&self, low: Vec3, high: Vec3) -> bool {
        if self.slopes.is_empty() {
            return false;
        }
        let from = Vec2::new(self.eye.x, self.eye.z);
        let Some(seen) = Seen::new(from, [Vec2::new(low.x, low.z), Vec2::new(high.x, high.z)])
        else {
            return false;
        };

        let height = high.y - self.eye.y;
        let slope = height / seen.distances[usize::from(height < 0.0)];
        let ring = round((seen.distances[0] / self.ring).floor(), RINGS - 1);
        let start = index(ring * BINS);
        let [first, last] = seen.directions.map(f32::floor);
        let bins = round(last - first, BINS) + 1;

        (0..bins).all(|i| self.slopes[start + bin(first + float(i))] >= slope)
    }
}

/// Splits the ground into squares with the edge `size`, for tests of [`Horizon`].
#[cfg(test)]
fn squares(n: i16, size: f32, height: impl Fn(Vec2) -> f32) -> Vec<Hill> {
    let edges =
        (-n..n).flat_map(|z| (-n..n).map(move |x| Vec2::new(f32::from(x), f32::from(z)) * size));

    edges
        .map(|low| {
            let steps =
                (0..=4).flat_map(|z| (0..=4).map(move |x| Vec2::new(float(x), float(z)) / 4.0));
            Hill {
                low: low.to_array(),
                high: (low + size).to_array(),
                height: steps
                    .map(|t| height(low + t * size))
                    .fold(f32::MAX, f32::min),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ridge 60 m high along the x axis at z = 200, on flat ground.
    fn ridge(p: Vec2) -> f32 {
        60.0 * (1.0 - (p.y - 200.0).abs() / 80.0).max(0.0)
    }

    #[test]
    fn a_ridge_hides_what_is_behind_it_only() {
        let mut horizon = Horizon::default();
        horizon.look(Vec3::Y * 2.0, &squares(20, 32.0, ridge));
        let tree = |x: f32, z: f32, height: f32| {
            let foot = Vec3::new(x, 0.0, z);
            horizon.hides(
                foot - Vec3::new(4.0, 0.0, 4.0),
                foot + Vec3::new(4.0, height, 4.0),
            )
        };
        assert!(tree(0.0, 400.0, 10.0));
        assert!(tree(150.0, 400.0, 10.0));
        assert!(!tree(0.0, 100.0, 10.0), "in front of the ridge");
        assert!(!tree(0.0, 400.0, 150.0), "higher than the ridge");
        assert!(!tree(0.0, -400.0, 10.0), "on the other side");
        assert!(!tree(0.0, 0.0, 10.0), "around the camera");
    }

    #[test]
    fn nothing_visible_is_hidden() {
        let height =
            |p: Vec2| 14.0 * (crate::math::sin(p.x * 0.021) + crate::math::cos(p.y * 0.017 + 1.0));
        let mut horizon = Horizon::default();
        let eye = Vec3::new(13.0, height(Vec2::new(13.0, 7.0)) + 3.0, 7.0);
        horizon.look(eye, &squares(20, 32.0, height));
        let mut hidden = 0;
        for i in 0_u16..3000 {
            let key = crate::seed::Key::new(crate::Seed(3)).child(i.into());
            let at = Vec2::new(
                key.signed(crate::seed::Purpose::BendX),
                key.signed(crate::seed::Purpose::BendZ),
            ) * 600.0;
            let foot = Vec3::new(at.x, height(at), at.y);
            let reach = Vec3::new(2.0, 0.0, 2.0);
            let top = foot + Vec3::Y * 6.0;
            if !horizon.hides(foot - reach, top + reach) {
                continue;
            }
            hidden += 1;
            let is_blocked = (1_u16..800).any(|step| {
                let p = eye.lerp(top, f32::from(step) / 800.0);
                p.y < height(Vec2::new(p.x, p.z))
            });
            assert!(is_blocked, "{foot} can be seen");
        }
        assert!(hidden > 100, "{hidden}");
    }
}
