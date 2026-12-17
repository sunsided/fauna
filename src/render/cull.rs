//! Which plants to draw, and in which level of detail.

use std::ops::Range;

use game_toolkit::prelude::{Camera, Graphics, Mat4};
use glam::{Vec3, Vec4};

use super::horizon::Horizon;
use super::{Instance, Placement, SHOWN, Settings, variant_of};
use crate::math::{self, count, float};

/// Height on screen in pixels below which each level of detail gives way to the next. After the
/// last, plants vanish.
pub const SWITCH: [f32; SHOWN] = [520.0, 220.0, 90.0, 4.0];
/// The same for plants without impostors.
pub const SWITCH_MESH: [f32; SHOWN - 1] = [520.0, 220.0, 8.0];
/// The share of a switch height over which both levels blend.
const BAND: f32 = 0.15;
/// The share of the reach of a species over which its plants appear.
const EDGE: f32 = 0.12;
/// The most cells along an axis.
const MAX_CELLS: u32 = 64;
/// How many plants a cell should have on average.
const PER_CELL: f32 = 24.0;

/// What the camera sees.
#[derive(Clone, Copy, Debug)]
pub(super) struct View {
    /// Where the camera is.
    eye: Vec3,
    /// Planes around the visible space, with normals to the inside.
    planes: [Vec4; 5],
    /// Height in pixels of something 1 m high at a distance of 1 m.
    scale: f32,
    /// Whether things look smaller in the distance.
    perspective: bool,
    /// The largest height in pixels of something 1 m high, as the shadow map has no more.
    sharpest: f32,
    /// The distance up to which to show plants.
    reach: f32,
    /// How early meshes get coarser: 0.5 for half the usual distance.
    ease: f32,
}

/// How to change from one level of detail to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Blend {
    /// Draw both for a while, each with some of the pixels.
    Dither,
    /// All at once, and one level coarser: shadows are soft, and a shadow map has few pixels.
    Shadow,
}

/// Planes around the space that `m` shows, with normals to the inside: the sides, and the front.
fn planes(m: &Mat4) -> [Vec4; 5] {
    let row = |i: usize| Vec4::new(m[0][i], m[1][i], m[2][i], m[3][i]);
    let [right, up, near, depth] = [row(0), row(1), row(2), row(3)];

    [depth + right, depth - right, depth + up, depth - up, near]
        .map(|p| p / p.truncate().length().max(1e-12))
}

impl View {
    /// The view of the toolkit's 3D camera. See [`Self::ease`] for `ease`.
    pub fn new(gfx: &Graphics, ease: f32) -> Self {
        let camera = &gfx.camera3d;
        let m = camera.view_proj();
        let height = float(gfx.size().1);
        // The second row's length is the focal length, with everything that changes it.
        let focal = Vec3::new(m[0][1], m[1][1], m[2][1]).length();

        Self {
            eye: Vec3::from(camera.eye),
            planes: planes(&m),
            scale: focal * height * 0.5,
            perspective: camera.ortho_height.is_none(),
            sharpest: f32::INFINITY,
            reach: f32::INFINITY,
            ease,
        }
    }

    /// The same view up to a distance.
    pub const fn up_to(&self, reach: f32) -> Self {
        Self {
            reach: self.reach.min(reach),
            ..*self
        }
    }

    /// How much of something at a distance to show: less and less near the reach.
    fn presence(&self, distance: f32) -> f32 {
        if self.reach.is_finite() {
            ((self.reach - distance) / (self.reach * EDGE)).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// What a light sees through `view_proj`, in the size that this view shows it.
    pub fn for_shadows(&self, view_proj: &Mat4) -> Self {
        let m = view_proj;
        // Half the size of the toolkit's maps for directional lights.
        let half_map = 1024.0;
        // Parallel light has no perspective.
        let is_directional = Vec3::new(m[0][3], m[1][3], m[2][3]).length() < 1e-6;
        let across = Vec3::new(m[0][0], m[1][0], m[2][0]).length();

        Self {
            planes: planes(m),
            sharpest: if is_directional {
                across * half_map
            } else {
                f32::INFINITY
            },
            ..*self
        }
    }

    /// The distance of the camera from `p`.
    pub fn distance(&self, p: Vec3) -> f32 {
        p.distance(self.eye)
    }

    /// Whether a ball reaches into the view.
    pub fn sees(&self, center: Vec3, radius: f32) -> bool {
        self.planes
            .iter()
            .all(|p| p.truncate().dot(center) + p.w >= -radius)
    }

    /// The height on screen in pixels of something `size` metres high at a place, seen from the
    /// near side of a ball with the given radius around it.
    pub fn pixels(&self, center: Vec3, radius: f32, size: f32) -> f32 {
        let distance = (center.distance(self.eye) - radius * 0.5).max(radius * 0.1 + 1e-3);

        size * self.scale_at(distance)
    }

    /// The height on screen in pixels of something 1 m high at a distance.
    fn scale_at(&self, distance: f32) -> f32 {
        (if self.perspective {
            self.scale / distance
        } else {
            self.scale
        })
        .min(self.sharpest)
    }
}

/// Plants sorted into cells on the ground, so that whole cells can be skipped.
#[derive(Debug, Default)]
pub(super) struct Cells {
    /// The plants, cell by cell.
    plants: Vec<Plant>,
    /// The cells with plants.
    squares: Vec<Cell>,
    /// The box around all plants.
    bounds: Option<[Vec3; 2]>,
}

/// Some plants that stand together.
#[derive(Clone, Debug)]
struct Cell {
    /// The middle of the ball around them.
    center: Vec3,
    /// The radius of that ball.
    radius: f32,
    /// The largest extents of the smallest and the largest plant.
    sizes: [f32; 2],
    /// The plants in [`Cells::plants`].
    plants: Range<usize>,
}

/// A plant with what culling needs.
#[derive(Clone, Copy, Debug)]
struct Plant {
    /// The middle of the ball around it.
    center: Vec3,
    /// The radius of that ball.
    radius: f32,
    /// Half the size of the box around it, before it is turned.
    half: Vec3,
    /// Its largest extent, up or to a side.
    size: f32,
    /// Its variant.
    variant: usize,
    /// Its data for the GPU, without the fade and the level.
    instance: Instance,
}

impl Plant {
    /// The plant at `placement`, with the boxes around all variants.
    fn new(placement: &Placement, bounds: &[[Vec3; 2]]) -> Self {
        let variant = variant_of(placement, bounds.len());
        let [low, high] = bounds[variant];
        let (s, c) = math::sin_cos(placement.yaw);
        let middle = (low + high) * 0.5;
        let turned = Vec3::new(
            c * middle.x + s * middle.z,
            middle.y,
            c * middle.z - s * middle.x,
        );

        Self {
            center: placement.pos + turned * placement.scale,
            radius: (high - low).length() * 0.5 * placement.scale,
            half: (high - low) * 0.5 * placement.scale,
            size: (high - low).max_element() * placement.scale,
            variant,
            instance: Instance {
                pos: placement.pos.to_array(),
                scale: placement.scale,
                yaw: placement.yaw,
                fade: 1.0,
                random: float(placement.seed >> 8) / 16_777_216.0,
                level: 0.0,
            },
        }
    }
}

impl Cells {
    /// Sort the plants at `placements`. `bounds` are the boxes around the variants.
    pub fn new(placements: &[Placement], bounds: &[[Vec3; 2]]) -> Self {
        let valid = placements
            .iter()
            .filter(|p| p.pos.is_finite() && p.scale.is_finite());
        let mut plants: Vec<_> = valid.map(|p| Plant::new(p, bounds)).collect();
        let Some(low) = plants.iter().map(|p| p.center).reduce(Vec3::min) else {
            return Self::default();
        };
        let high = plants
            .iter()
            .map(|p| p.center)
            .reduce(Vec3::max)
            .unwrap_or(low);

        let wanted = (float(count(plants.len())) / PER_CELL).sqrt();
        let across = math::round(wanted, MAX_CELLS).max(1);
        let extent = (high - low).max(Vec3::splat(1e-3));
        let cell = |p: &Plant| {
            let t = (p.center - low) / extent * float(across) - Vec3::splat(0.5);
            math::round(t.z, across - 1) * across + math::round(t.x, across - 1)
        };
        plants.sort_by_cached_key(|p| (cell(p), p.variant));

        let mut cells = Vec::new();
        let mut start = 0;
        for chunk in plants.chunk_by(|a, b| cell(a) == cell(b)) {
            cells.push(Cell::new(chunk, start));
            start += chunk.len();
        }

        let low = plants.iter().map(|p| p.center - p.half).reduce(Vec3::min);
        let high = plants.iter().map(|p| p.center + p.half).reduce(Vec3::max);

        Self {
            bounds: low.zip(high).map(|(low, high)| [low, high]),
            plants,
            squares: cells,
        }
    }

    /// The box around all plants.
    pub const fn bounds(&self) -> Option<[Vec3; 2]> {
        self.bounds
    }

    /// The distance of the camera from the plants' middle.
    pub fn distance(&self, view: &View) -> f32 {
        self.bounds.map_or(f32::INFINITY, |[low, high]| {
            view.distance((low + high) * 0.5)
        })
    }

    /// Whether any of the plants may be seen.
    pub fn is_seen(&self, view: &View, horizon: Option<&Horizon>) -> bool {
        let Some([low, high]) = self.bounds else {
            return false;
        };
        let center = (low + high) * 0.5;
        // The boxes are not turned with the plants.
        let radius = (high - low).length() * 0.5 * 1.42;

        view.sees(center, radius)
            && view.distance(center) - radius < view.reach
            && !horizon.is_some_and(|h| h.hides_ball(center, radius))
    }
}

impl Cell {
    /// The cell with `plants`, which start at number `start`.
    fn new(plants: &[Plant], start: usize) -> Self {
        let low = plants
            .iter()
            .map(|p| p.center - Vec3::splat(p.radius))
            .fold(Vec3::MAX, Vec3::min);
        let high = plants
            .iter()
            .map(|p| p.center + Vec3::splat(p.radius))
            .fold(Vec3::MIN, Vec3::max);

        Self {
            center: (low + high) * 0.5,
            radius: (high - low).length() * 0.5,
            sizes: [
                plants.iter().map(|p| p.size).fold(f32::MAX, f32::min),
                plants.iter().map(|p| p.size).fold(0.0, f32::max),
            ],
            plants: start..start + plants.len(),
        }
    }

    /// Whether all plants are in view and need nothing but an impostor that is there to stay.
    fn is_far(&self, view: &View, detail: f32) -> bool {
        let distance = view.distance(self.center);
        let near = (distance - self.radius).max(1e-3);
        let pixels = |distance: f32, size: f32| size * view.scale_at(distance) * detail;

        pixels(near, self.sizes[1]) < SWITCH[SHOWN - 2] / view.ease
            && pixels(distance + self.radius, self.sizes[0]) >= SWITCH[SHOWN - 1] * (1.0 + BAND)
            && distance + self.radius < view.reach * (1.0 - EDGE)
            && view.sees(self.center, -self.radius)
    }
}

/// The plants to draw this frame.
#[derive(Debug, Default)]
pub(super) struct Shown {
    /// The plants of the current group, by variant and level.
    buckets: Vec<Vec<Instance>>,
    /// All plants, bucket by bucket.
    instances: Vec<Instance>,
}

impl Shown {
    /// Start a frame.
    pub fn clear(&mut self) {
        self.instances.clear();
    }

    /// All plants to draw.
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// Choose from the plants in `cells`, which have the given number of variants, with or without
    /// impostors.
    pub fn choose(
        &mut self,
        cells: &Cells,
        (variants, has_impostor): (usize, bool),
        (view, horizon): (&View, Option<&Horizon>),
        settings: &Settings,
        blend: Blend,
    ) {
        self.buckets
            .resize_with(self.buckets.len().max(variants * SHOWN), Vec::new);
        let mut limits = SWITCH;
        let limits = if has_impostor {
            &mut limits[..]
        } else {
            limits[..SHOWN - 1].copy_from_slice(&SWITCH_MESH);
            &mut limits[..SHOWN - 1]
        };
        // Plants still vanish where they always do.
        let last = limits.len() - 1;
        limits[..last]
            .iter_mut()
            .for_each(|limit| *limit /= view.ease);
        for cell in &cells.squares {
            let distance = view.distance(cell.center);
            let is_gone = distance - cell.radius > view.reach;
            if is_gone
                || !view.sees(cell.center, cell.radius)
                || horizon.is_some_and(|h| h.hides_ball(cell.center, cell.radius))
            {
                continue;
            }

            let plants = &cells.plants[cell.plants.clone()];
            if settings.level.is_none() && has_impostor && cell.is_far(view, settings.detail) {
                self.add_impostors(plants);
                continue;
            }
            for plant in plants.iter().filter(|p| view.sees(p.center, p.radius)) {
                self.add(plant, view, settings, limits, blend);
            }
        }
    }

    /// Add plants that are all far away.
    fn add_impostors(&mut self, plants: &[Plant]) {
        for same in plants.chunk_by(|a, b| a.variant == b.variant) {
            let bucket = &mut self.buckets[same[0].variant * SHOWN + SHOWN - 1];
            bucket.extend(same.iter().map(|plant| Instance {
                level: float(count(SHOWN - 1)),
                ..plant.instance
            }));
        }
    }

    /// Add a plant in the one or two levels of detail that it needs.
    fn add(
        &mut self,
        plant: &Plant,
        view: &View,
        settings: &Settings,
        limits: &[f32],
        blend: Blend,
    ) {
        let presence = view.presence(view.distance(plant.center));
        let pixels = view.pixels(plant.center, plant.radius, plant.size) * settings.detail;
        let last = limits.len() - 1;
        let shown = levels(pixels, settings.level, limits).into_iter().flatten();
        for (level, fade) in shown {
            let (level, fade) = match blend {
                Blend::Dither => (level, if fade > 0.0 { fade.min(presence) } else { fade }),
                // Of two, the one with more pixels.
                Blend::Shadow if fade >= 0.5 || (-0.5..0.0).contains(&fade) => {
                    ((level + 1).min(last), 1.0)
                }
                Blend::Shadow => continue,
            };
            if fade != 0.0 && presence > 0.0 {
                let instance = Instance {
                    fade,
                    level: float(count(level)),
                    ..plant.instance
                };
                self.buckets[plant.variant * SHOWN + level].push(instance);
            }
        }
    }

    /// Move the plants of the current group to [`Self::instances`]. Gives the variant, the level
    /// and the place of each bucket that has any.
    pub fn take_buckets(&mut self) -> Vec<(usize, usize, Range<u32>)> {
        let mut taken = Vec::new();
        for (i, bucket) in self
            .buckets
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
        {
            let start = count(self.instances.len());
            self.instances.append(bucket);
            taken.push((i / SHOWN, i % SHOWN, start..count(self.instances.len())));
        }

        taken
    }
}

/// The ease for the next frame, after one with `ease` had that many `triangles`. It changes slowly, so
/// that nobody sees it.
pub(super) fn next_ease(ease: f32, triangles: u64, limit: u64) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "it only steers")]
    let load = triangles as f32 / limit.max(1) as f32;
    // The triangles in view grow with about the square of the distance.
    let wanted = ease / load.max(1e-3).sqrt();
    // Not for a small difference, which would go back and forth.
    if (0.9..=1.0).contains(&load) {
        return ease;
    }

    wanted.clamp(ease * 0.96, ease * 1.01).clamp(0.2, 1.0)
}

/// The one or two levels of detail for a plant of the given height on screen, each with its fade.
fn levels(pixels: f32, forced: Option<usize>, limits: &[f32]) -> [Option<(usize, f32)>; 2] {
    if let Some(level) = forced {
        return [Some((level.min(limits.len() - 1), 1.0)), None];
    }
    let Some(level) = limits.iter().position(|&limit| pixels >= limit) else {
        return [None, None];
    };

    let share = (pixels - limits[level]) / (limits[level] * BAND);
    if share >= 1.0 {
        return [Some((level, 1.0)), None];
    }

    let next = (level + 1 < limits.len()).then_some((level + 1, -share));

    [Some((level, share)), next]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blended_levels_complement_each_other() {
        for pixels in [1000.0, 560.0, 521.0, 519.0, 240.0, 221.0, 150.0, 95.0, 30.0] {
            let shown: Vec<_> = levels(pixels, None, &SWITCH)
                .into_iter()
                .flatten()
                .collect();
            let share: f32 = shown
                .iter()
                .map(|&(_, f)| if f < 0.0 { 1.0 + f } else { f })
                .sum();
            assert!((share - 1.0).abs() < 1e-5, "{pixels}: {shown:?}");
        }
        assert_eq!(levels(2.0, None, &SWITCH), [None, None]);
        assert_eq!(levels(2.0, Some(9), &SWITCH_MESH), [Some((2, 1.0)), None]);
    }

    #[test]
    fn detail_settles_within_the_limit() {
        // A view with 4 million triangles at full detail.
        let mut ease = 1.0_f32;
        let triangles = |ease: f32| u64::from(math::round(4e6 * ease * ease, u32::MAX));
        for _ in 0..300 {
            ease = next_ease(ease, triangles(ease), 1_000_000);
        }
        assert!((0.44..=0.5).contains(&ease), "{ease}");
        assert_eq!(
            next_ease(ease, triangles(ease), 1_000_000).to_bits(),
            ease.to_bits()
        );
        for _ in 0..300 {
            ease = next_ease(ease, 10_000, 1_000_000);
        }
        assert_eq!(ease.to_bits(), 1.0_f32.to_bits());
    }

    #[test]
    fn cells_hold_every_plant_once() {
        let placements = crate::render::scatter(1000, [5.0, 80.0], crate::Seed(1));
        let cells = Cells::new(&placements, &[[Vec3::ZERO, Vec3::ONE]; 3]);
        let total: usize = cells.squares.iter().map(|c| c.plants.len()).sum();
        assert_eq!(total, 1000);
        for cell in &cells.squares {
            for plant in &cells.plants[cell.plants.clone()] {
                assert!(plant.center.distance(cell.center) <= cell.radius);
            }
        }
    }
}
