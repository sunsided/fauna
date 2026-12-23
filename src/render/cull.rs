//! Which plants to draw, and in which level of detail.

use std::ops::Range;

use game_toolkit::prelude::{Camera, Graphics, Mat4};
use glam::{Vec2, Vec3, Vec4};

use super::{Instance, Placement, Settings, variant_of};
use crate::horizon::Horizon;
use crate::lod::{self, BAND, SHOWN, SMALLEST, SWITCH, SWITCH_MESH};
use crate::math::{self, count, float};
use crate::mesh::LEVELS;

/// The share of the reach of a species over which its plants appear.
const EDGE: f32 = 0.12;
/// The most cells along an axis.
const MAX_CELLS: u32 = 64;
/// How many plants a cell should have on average.
const PER_CELL: f32 = 24.0;
/// How much further than to level ground below a shadow may fall, as on a slope down.
const SLOPE: f32 = 1.5;
/// The least steepness of the light taken for the length of shadows, as the sine of its height:
/// at sunrise, shadows would get endless.
const LOW_SUN: f32 = 0.2;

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
    /// For the map of a parallel light: the planes around what the camera sees, and the way the
    /// light goes. Only what casts a shadow into that needs drawing.
    camera: Option<([Vec4; 5], Vec3)>,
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
            camera: None,
        }
    }

    /// Where the camera is.
    pub const fn eye(&self) -> Vec3 {
        self.eye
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
        within(distance, self.reach)
    }

    /// What a light sees through `view_proj`, in the size that this view shows it.
    pub fn for_shadows(&self, view_proj: &Mat4) -> Self {
        let m = view_proj;
        // Half the size of the toolkit's maps for directional lights.
        let half_map = 1024.0;
        // Parallel light has no perspective.
        let is_directional = Vec3::new(m[0][3], m[1][3], m[2][3]).length() < 1e-6;
        let across = Vec3::new(m[0][0], m[1][0], m[2][0]).length();
        // Depth grows away from the light.
        let away = Vec3::new(m[0][2], m[1][2], m[2][2]).normalize_or_zero();

        Self {
            planes: planes(m),
            camera: (is_directional && self.camera.is_none()).then_some((self.planes, away)),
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

    /// Whether a ball reaches into the view and, in the map of a parallel light, casts a shadow
    /// where the camera sees. The shadow is that of the ball, down to below its foot.
    fn casts(&self, center: Vec3, radius: f32) -> bool {
        let Some((camera, away)) = &self.camera else {
            return self.sees(center, radius);
        };
        let steep = (-away.y).max(LOW_SUN);
        let end = center + *away * (2.0 * radius * SLOPE / steep);
        // Of a capsule from the ball to where its shadow ends, some is inside each plane.
        self.sees(center, radius)
            && camera.iter().all(|p| {
                let side = |at: Vec3| p.truncate().dot(at) + p.w;
                side(center).max(side(end)) >= -radius
            })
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
    /// The height of the smallest plant, and the largest extent of the largest plant or clump.
    sizes: [f32; 2],
    /// The plants in [`Cells::plants`].
    plants: Range<usize>,
}

/// The box around a variant, and the height of the plants it is made of: its own, or for a clump,
/// that of its largest member.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shape {
    /// The lowest and the highest corner of the box.
    pub bounds: [Vec3; 2],
    /// The height of a plant in it, which its meshes switch by.
    pub part: f32,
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
    /// The height of the plants it is made of, which its meshes switch by: for a single plant, its
    /// largest extent up or to a side.
    size: f32,
    /// Its largest extent, up or to a side, which its impostor switches by.
    whole: f32,
    /// Its variant.
    variant: usize,
    /// How dark its spot of shade is, from 0 to 1: see [`Instance::level`].
    spot: f32,
    /// Its data for the GPU, without the fade and the level.
    instance: Instance,
}

impl Plant {
    /// The plant at `placement`, with the shapes of all variants.
    fn new(placement: &Placement, shapes: &[Shape]) -> Self {
        let variant = variant_of(placement, shapes.len());
        let Shape {
            bounds: [low, high],
            part,
        } = shapes[variant];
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
            size: part * placement.scale,
            whole: (high - low).max_element() * placement.scale,
            variant,
            spot: 1.0,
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

impl Plant {
    /// [`Instance::level`] for this plant in `level`.
    fn level(&self, level: usize) -> f32 {
        if level == SHOWN - 1 {
            self.spot
        } else {
            float(count(level))
        }
    }
}

/// How dark the spots of shade of `plants` that stand together are: none where their crowns cover
/// most of the ground, as in a wood. There the ground hardly shows, and a flat spot on a slope would
/// float in front of the crowns below it.
fn spot(plants: &[Plant]) -> f32 {
    let xz = |v: Vec3| Vec2::new(v.x, v.z);
    let low = plants
        .iter()
        .map(|p| xz(p.center - p.half))
        .reduce(Vec2::min);
    let high = plants
        .iter()
        .map(|p| xz(p.center + p.half))
        .reduce(Vec2::max);
    let Some((low, high)) = low.zip(high) else {
        return 1.0;
    };
    let ground = (high - low).max(Vec2::splat(1.0));
    let crowns: f32 = plants
        .iter()
        .map(|p| p.half.x * p.half.z * std::f32::consts::PI)
        .sum();

    1.0 - math::smoothstep(0.35, 0.6, crowns / (ground.x * ground.y))
}

impl Cells {
    /// Sort the plants at `placements`, with the shapes of the variants.
    pub fn new(placements: &[Placement], shapes: &[Shape]) -> Self {
        let valid = placements
            .iter()
            .filter(|p| p.pos.is_finite() && p.scale.is_finite());
        let mut plants: Vec<_> = valid.map(|p| Plant::new(p, shapes)).collect();
        let Some(low) = plants.iter().map(|p| p.center).reduce(Vec3::min) else {
            return Self::default();
        };
        let spot = spot(&plants);
        for plant in &mut plants {
            plant.spot = spot;
        }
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

    /// The variant of each plant, and where and how it stands.
    pub fn feet(&self) -> impl Iterator<Item = (usize, &Instance)> {
        self.plants.iter().map(|p| (p.variant, &p.instance))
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
                plants.iter().map(|p| p.whole).fold(0.0, f32::max),
            ],
            plants: start..start + plants.len(),
        }
    }

    /// Whether all plants are in view and need nothing but an impostor that is there to stay.
    fn is_far(&self, view: &View, detail: f32) -> bool {
        let distance = view.distance(self.center);
        let near = (distance - self.radius).max(1e-3);
        let pixels = |distance: f32, size: f32| size * view.scale_at(distance) * detail;

        // As in `lod::limits_for`, small plants switch late.
        pixels(near, self.sizes[1].max(SMALLEST)) < SWITCH[SHOWN - 2] / view.ease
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
        let limits: &[f32] = if has_impostor { &SWITCH } else { &SWITCH_MESH };
        for cell in &cells.squares {
            let distance = view.distance(cell.center);
            let is_gone = distance - cell.radius > view.reach;
            if is_gone
                || !view.casts(cell.center, cell.radius)
                || horizon.is_some_and(|h| h.hides_ball(cell.center, cell.radius))
            {
                continue;
            }

            let plants = &cells.plants[cell.plants.clone()];
            if settings.level.is_none() && has_impostor && cell.is_far(view, settings.detail) {
                self.add_impostors(plants, view);
                continue;
            }
            for plant in plants.iter().filter(|p| view.casts(p.center, p.radius)) {
                self.add(plant, view, settings, (limits, has_impostor), blend);
            }
        }
    }

    /// Add plants that are all far away, fewer of them near the reach of `view`.
    fn add_impostors(&mut self, plants: &[Plant], view: &View) {
        for same in plants.chunk_by(|a, b| a.variant == b.variant) {
            let bucket = &mut self.buckets[same[0].variant * SHOWN + SHOWN - 1];
            let present = same.iter().filter_map(|plant| {
                let fade = view.presence(view.distance(plant.center));
                (fade > 0.0).then_some(Instance {
                    fade,
                    level: plant.level(SHOWN - 1),
                    ..plant.instance
                })
            });
            bucket.extend(present);
        }
    }

    /// Add a plant to a shadow map in `level`: as a mesh up to the shadow reach of `settings`, and
    /// as an impostor, if it has one, from there up to the reach of `view`. Both fade, dithered,
    /// so that no shadow appears or changes all at once.
    fn add_shadow(
        &mut self,
        plant: &Plant,
        (level, has_impostor): (usize, bool),
        view: &View,
        settings: &Settings,
    ) {
        let distance = view.distance(plant.center);
        let mesh = within(distance, settings.shadow_reach);
        let impostor = SHOWN - 1;
        let has_impostor = level == impostor || has_impostor;
        let mut push = |level: usize, fade: f32| {
            self.buckets[plant.variant * SHOWN + level].push(Instance {
                fade,
                level: float(count(level)),
                ..plant.instance
            });
        };
        if level < impostor && mesh > 0.0 {
            push(level, mesh);
        }
        let rest = match (level < impostor && mesh > 0.0, has_impostor) {
            // The pixels that the mesh leaves.
            (true, true) if mesh < 1.0 => -mesh,
            (false, true) => view.presence(distance),
            (_, false) | (true, true) => return,
        };
        if rest != 0.0 {
            push(impostor, rest);
        }
    }

    /// Add a plant in the one or two levels of detail that it needs.
    fn add(
        &mut self,
        plant: &Plant,
        view: &View,
        settings: &Settings,
        (limits, has_impostor): (&[f32], bool),
        blend: Blend,
    ) {
        let presence = view.presence(view.distance(plant.center));
        if presence <= 0.0 {
            return;
        }
        let pixels = view.pixels(plant.center, plant.radius, plant.size) * settings.detail;
        let last = limits.len() - 1;
        let mine = lod::limits_for(limits, [plant.size, plant.whole], view.ease);
        let shown = levels(pixels, settings.level, &mine[..limits.len()]);
        let shown = shown.into_iter().flatten();
        for (level, fade) in shown {
            let (level, fade) = match blend {
                Blend::Dither => (level, if fade > 0.0 { fade.min(presence) } else { fade }),
                // Of two, the one with more pixels; but a mesh casts as a mesh, as an impostor would
                // not shade the mesh's own leaves, and it would look much lighter.
                Blend::Shadow if fade >= 0.5 || (-0.5..0.0).contains(&fade) => {
                    let coarser = if level < LEVELS { LEVELS - 1 } else { last };
                    let level = (level + 1).min(coarser);
                    self.add_shadow(plant, (level, has_impostor), view, settings);
                    continue;
                }
                Blend::Shadow => continue,
            };
            if fade != 0.0 {
                let instance = Instance {
                    fade,
                    level: plant.level(level),
                    ..plant.instance
                };
                self.buckets[plant.variant * SHOWN + level].push(instance);
            }
        }
    }

    /// Move the plants of the current group to [`Self::instances`]. Gives the variant, the level
    /// and the place of each bucket that has any. With an `eye`, the plants of a bucket nearest
    /// to it come first, as they hide the others.
    pub fn take_buckets(&mut self, eye: Option<Vec3>) -> Vec<(usize, usize, Range<u32>)> {
        let mut taken = Vec::new();
        for (i, bucket) in self
            .buckets
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
        {
            if let Some(eye) = eye {
                let distance = |instance: &Instance| Vec3::from(instance.pos).distance_squared(eye);
                bucket.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
            }
            let start = count(self.instances.len());
            self.instances.append(bucket);
            taken.push((i / SHOWN, i % SHOWN, start..count(self.instances.len())));
        }

        taken
    }
}

/// The one or two levels of detail for a plant of the given height on screen, each with its fade.
/// `forced` shows that level everywhere.
fn levels(pixels: f32, forced: Option<usize>, limits: &[f32]) -> [Option<(usize, f32)>; 2] {
    match forced {
        Some(level) => [Some((level.min(limits.len() - 1), 1.0)), None],
        None => lod::levels(pixels, limits),
    }
}

/// How much of something at `distance` to show with a `reach`: less and less over the last
/// [`EDGE`] of it.
fn within(distance: f32, reach: f32) -> f32 {
    if reach.is_finite() {
        ((reach - distance) / (reach * EDGE)).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_can_be_forced() {
        assert_eq!(levels(2.0, Some(9), &SWITCH_MESH), [Some((2, 1.0)), None]);
    }

    /// A view of everything with x of at least 0, and the map of a light going along `away`.
    fn shadow_view(away: Vec3) -> View {
        let front = Vec4::new(1.0, 0.0, 0.0, 0.0);
        let camera = View {
            eye: Vec3::ZERO,
            planes: [front; 5],
            scale: 1.0,
            perspective: true,
            sharpest: f32::INFINITY,
            reach: f32::INFINITY,
            ease: 1.0,
            camera: None,
        };
        // Columns: 100 m across each way, depth along `away`, no perspective.
        let map = [
            [0.01, 0.0, away.x, 0.0],
            [0.0, 0.0, away.y, 0.0],
            [0.0, 0.01, away.z, 0.0],
            [0.0, 0.0, 1000.0, 1.0],
        ];
        camera.for_shadows(&map)
    }

    #[test]
    fn only_plants_that_shade_what_the_camera_sees_cast() {
        let down = shadow_view(Vec3::NEG_Y);
        assert!(down.casts(Vec3::new(-2.0, 5.0, 0.0), 3.0));
        assert!(!down.casts(Vec3::new(-5.0, 5.0, 0.0), 3.0));

        // A low sun throws the shadow of a tree behind the camera into view.
        let slanted = shadow_view(Vec3::new(1.0, -1.0, 0.0).normalize());
        assert!(slanted.casts(Vec3::new(-20.0, 5.0, 0.0), 5.0));
        assert!(!slanted.casts(Vec3::new(-40.0, 5.0, 0.0), 5.0));
    }

    #[test]
    fn cells_hold_every_plant_once() {
        let placements = crate::render::scatter(1000, [5.0, 80.0], crate::Seed(1));
        let cells = Cells::new(
            &placements,
            &[Shape {
                bounds: [Vec3::ZERO, Vec3::ONE],
                part: 1.0,
            }; 3],
        );
        let total: usize = cells.squares.iter().map(|c| c.plants.len()).sum();
        assert_eq!(total, 1000);
        for cell in &cells.squares {
            for plant in &cells.plants[cell.plants.clone()] {
                assert!(plant.center.distance(cell.center) <= cell.radius);
            }
        }
    }
}
