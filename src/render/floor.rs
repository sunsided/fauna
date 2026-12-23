//! The [`Floor`]s as a game-toolkit material.

use game_toolkit::prelude::{Graphics, MaterialDesc, MaterialId, MeshVertex, TextureArrayId, wgpu};
use glam::{Vec2, Vec3};

use super::grass::reach;
use super::photo::FLOORS;
use crate::floor::Floor;
use crate::math;
use crate::seed::{Key, Purpose, Seed};
use crate::species::{Habit, Species};

/// Texels along an edge of [`noise_texture`].
const NOISE_SIZE: u32 = 512;
/// The noise in the channels of [`noise_texture`]: cells of the lattice along an edge, and
/// octaves. `far_noise` and `floor_noise` in `shaders/floor.wgsl` mirror them.
const NOISE: [(u32, u32); 4] = [(8, 3), (4, 2), (4, 1), (32, 2)];

/// The shader of the material, after the toolkit's own.
const FLOOR_WGSL: &str = concat!(
    include_str!("../shaders/hash.wgsl"),
    include_str!("../shaders/canopy.wgsl"),
    include_str!("../shaders/lawn.wgsl"),
    include_str!("../shaders/floor.wgsl")
);

/// A material that paints the ground with the [`Floor`]s that [`floor_vertex`] gives each vertex.
/// Draw the ground with it through `Painter::mesh_textured`, with the texture of
/// [`Plants::canopy`](super::Plants::canopy) so that it is darker under the crowns of plants; or
/// through `Painter::mesh_ex`, under an open sky. Each floor is a photo from `assets/textures`;
/// each call uploads them anew, so make the material once.
///
/// # Panics
///
/// If the device does not take a texture array of seven layers of 512 by 512 texels, which every
/// device wgpu runs on does.
pub fn floor_material(gfx: &mut Graphics) -> MaterialId {
    let textures = floor_textures(gfx);
    material(gfx, true, textures)
}

/// [`floor_material`] twice, with the same textures: `casting` draws the ground into the shadow
/// maps, `flat` does not. Pick one each frame with [`Self::for_light`]: under a light higher than
/// the steepest slope the ground shades nothing, and leaving it out of every shadow map spares
/// filling each of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloorMaterials {
    /// The ground casts shadows.
    pub casting: MaterialId,
    /// The ground casts none.
    pub flat: MaterialId,
}

impl FloorMaterials {
    /// Make both, uploading the textures once.
    ///
    /// # Panics
    ///
    /// As [`floor_material`].
    pub fn new(gfx: &mut Graphics) -> Self {
        let textures = floor_textures(gfx);
        Self {
            casting: material(gfx, true, textures),
            flat: material(gfx, false, textures),
        }
    }

    /// The material for ground whose slopes are at most `steepest` (rise over run) under a
    /// directional light from the unit direction `toward`: `casting` while the ground could
    /// shade itself or what stands on it.
    #[must_use]
    pub fn for_light(self, toward: Vec3, steepest: f32) -> MaterialId {
        if shades_itself(toward, steepest) {
            self.casting
        } else {
            self.flat
        }
    }
}

/// How much steeper than the steepest slope a light has to be for ground to cast no shadow: for
/// slopes between the samples of its mesh.
const SLOPE_MARGIN: f32 = 1.25;

/// Whether ground with slopes of at most `steepest` (rise over run) can shade a place on it, or
/// something standing on it, under a light from the unit direction `toward`. Between two places
/// on the ground the rise over the run is never more than the steepest slope, so a light that
/// climbs steeper reaches every place.
fn shades_itself(toward: Vec3, steepest: f32) -> bool {
    let run = Vec2::new(toward.x, toward.z).length();
    toward.y <= 0.0 || toward.y < run * steepest.max(0.0) * SLOPE_MARGIN
}

/// The material of [`floor_material`] with `textures` from [`floor_textures`], casting shadows
/// if `casts`.
fn material(gfx: &mut Graphics, casts: bool, textures: [TextureArrayId; 2]) -> MaterialId {
    // The ground is seen from above only, and the hems of its pieces face outwards.
    let look = MaterialDesc::new("fauna.floor", FLOOR_WGSL)
        .with_cull_mode(Some(wgpu::Face::Back))
        .with_texture()
        .with_material_textures(2)
        .with_casts_shadows(casts);
    let material = gfx.create_material(&look);
    gfx.set_material_textures(material, &textures);

    material
}

/// The photos of the floors and [`noise_texture`], for [`material`].
fn floor_textures(gfx: &mut Graphics) -> [TextureArrayId; 2] {
    let size = FLOORS[0].size;
    let layers: Vec<&[u8]> = FLOORS
        .iter()
        .map(|photo| bytemuck::cast_slice(&photo.texels))
        .collect();
    let photos = gfx
        .create_texture_array([size, size], &layers, Some("fauna.floor"))
        .expect("the photos of the floors are all of one size, which every device takes");
    let noise = gfx
        .create_texture_array_linear(
            [NOISE_SIZE; 2],
            &[&noise_texture()],
            Some("fauna.floor.noise"),
        )
        .expect("every device takes a texture of 512 by 512 texels");

    [photos, noise]
}

/// Smooth noise that tiles, in the channels that [`NOISE`] gives, from 0 to 1 around 0.5 as the
/// shader's `fbm`. The far look of lawns and the patches of the floors read it: one look-up in
/// place of several octaves of noise per pixel, and the mip levels fade the fine ones with
/// distance.
fn noise_texture() -> Vec<u8> {
    let size = math::float(NOISE_SIZE);
    let mut texels = Vec::with_capacity(math::index(NOISE_SIZE * NOISE_SIZE * 4));
    for y in 0..NOISE_SIZE {
        for x in 0..NOISE_SIZE {
            let at = Vec2::new(math::float(x), math::float(y)) / size;
            for (channel, &(cells, octaves)) in (0..).zip(&NOISE) {
                let key = Key::new(Seed(0x6e6f_0000 + channel));
                let value = tiled_fbm(at, cells, octaves, key);
                texels.push(math::unorm8(value));
            }
        }
    }

    texels
}

/// Gradient noise as `fbm` in `shaders/floor.wgsl`, at `at` from 0 to 1 across a tile of `cells`
/// cells for the first of `octaves`, twice as many for each next.
fn tiled_fbm(at: Vec2, cells: u32, octaves: u32, key: Key) -> f32 {
    let (mut sum, mut total, mut gain) = (0.0, 0.0, 0.5);
    for octave in 0..octaves {
        let cells = cells << octave;
        sum += gain * tiled_noise(at * math::float(cells), cells, key.child(octave));
        total += gain;
        gain *= 0.5;
    }

    sum / total
}

/// Gradient noise from 0 to 1 at `p`, in cells of a lattice that repeats every `cells`.
fn tiled_noise(p: Vec2, cells: u32, key: Key) -> f32 {
    let c = p.floor();
    let f = p - c;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let ramp = |dx: u32, dy: u32| {
        let wrap = |v: f32, d: u32| (math::whole(v, cells) + d) % cells;
        let angle = key
            .child(wrap(c.x, dx))
            .child(wrap(c.y, dy))
            .unit(Purpose::Angle)
            * std::f32::consts::TAU;
        Vec2::from_angle(angle).dot(f - Vec2::new(math::float(dx), math::float(dy)))
    };
    let low = math::lerp(ramp(0, 0), ramp(1, 0), u.x);
    let high = math::lerp(ramp(0, 1), ramp(1, 1), u.x);

    (0.5 + 0.9 * math::lerp(low, high, u.y)).clamp(0.0, 1.0)
}

/// A vertex of the ground for [`floor_material`], with the shares of the floors there, as
/// [`crate::floor::weights`] gives them, and the grass that grows there, if any. Beyond the
/// distance at which that grass is no longer drawn, the ground takes on its colour, so that far
/// hills look green and not bare. Uses all of the vertex's `uv`, `data` and `color`, so draw the
/// ground with a white tint.
#[must_use]
pub fn floor_vertex(
    pos: [f32; 3],
    normal: [f32; 3],
    weights: [f32; Floor::ALL.len()],
    grass: Option<&Species>,
) -> MeshVertex {
    // The seventh is what is left of 1.
    let mut vertex = MeshVertex::new(pos, normal).with_uv([weights[4], weights[5]]);
    vertex.data = [weights[0], weights[1], weights[2], weights[3]];

    vertex.with_color(grass.map_or([0.0; 4], far_grass))
}

/// The colour of `grass` from afar, in sRGB as the toolkit wants vertex colours, and the distance at which its last blades
/// vanish; all 0 if it is no grass.
fn far_grass(grass: &Species) -> [f32; 4] {
    let Habit::Grass(growth) = &grass.habit else {
        return [0.0; 4];
    };
    let palette = &grass.palette;
    // From afar, the tips show more than the bases; some blades are dry.
    let turned = palette.accent_share.clamp(0.0, 1.0) * 0.5;
    let blade = |i: usize| {
        let base = math::lerp(palette.shade[i], palette.leaf[i], 0.65);
        // Blades shade each other.
        math::lerp(base, palette.accent[i], turned) * 0.8
    };
    [blade(0), blade(1), blade(2), reach(growth)[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_casts_only_under_lights_lower_than_its_slopes() {
        let at = |degrees: f32| {
            let (s, c) = math::sin_cos(degrees.to_radians());
            Vec3::new(c, s, 0.0)
        };
        // Slopes of up to 45°.
        assert!(shades_itself(at(30.0), 1.0));
        assert!(shades_itself(at(50.0), 1.0), "within the margin");
        assert!(!shades_itself(at(60.0), 1.0));
        assert!(!shades_itself(Vec3::Y, 1.0));
        assert!(shades_itself(at(-5.0), 0.0), "below the horizon");
        assert!(!shades_itself(at(5.0), 0.0), "flat ground");
    }

    #[test]
    fn the_noise_tiles_and_spans_most_of_its_range() {
        let key = Key::new(Seed(1));
        for &(cells, octaves) in &NOISE {
            for step in 0..16 {
                let along = math::float(step) / 16.0;
                let at = |x: f32, y: f32| tiled_fbm(Vec2::new(x, y), cells, octaves, key);
                assert!((at(0.0, along) - at(1.0, along)).abs() < 1e-4);
                assert!((at(along, 0.0) - at(along, 1.0)).abs() < 1e-4);
            }
        }
        let texels = noise_texture();
        let reds = texels.iter().step_by(4);
        let (low, high) = reds.fold((255, 0), |(l, h), &v| (v.min(l), v.max(h)));
        assert!(low < 80 && high > 175, "{low}..{high}");
    }
}
