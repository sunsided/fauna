//! The colour of the sky: sunlight scattered by air and haze on its way to the eye.
//!
//! Single scattering in a planet's atmosphere, after Hillaire (2020), "A Scalable and
//! Production Ready Sky and Atmosphere Rendering Technique": light from the sun is dimmed on its
//! way to each point of a ray, scattered towards the eye by air (Rayleigh) and haze (Mie), and
//! dimmed again on the way to the eye. The result is a picture of the sky as seen from the
//! ground, [`Daylight::sky_view`], which shaders look up by direction with [`sky_uv`].
//!
//! The moon lights the air the same way, only weaker. [`Daylight::at`] places the sun, the moon
//! and the stars for an hour of the day, on a sky that turns around a tilted pole.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use glam::{Mat3, Vec3};

use crate::math::{self, float};

/// The radius of the ground, in metres.
const GROUND: f32 = 6_360_000.0;
/// The radius of the top of the atmosphere, in metres.
const TOP: f32 = 6_460_000.0;
/// How much air scatters per metre at the ground, for red, green and blue.
const AIR: Vec3 = Vec3::new(5.802e-6, 13.558e-6, 33.1e-6);
/// How fast air thins with height: by e every this many metres.
const AIR_HEIGHT: f32 = 8_000.0;
/// How much haze scatters per metre at the ground, on a clear day.
const HAZE: f32 = 3.996e-6;
/// How much haze takes away per metre at the ground: what it scatters and what it absorbs.
const HAZE_EXTINCTION: f32 = 4.4e-6 + HAZE;
/// How fast haze thins with height.
const HAZE_HEIGHT: f32 = 1_200.0;
/// How much haze throws light forward, from 0 (all ways) to 1 (straight on).
const HAZE_FORWARD: f32 = 0.8;
/// How much ozone absorbs per metre at its densest, 25 km up.
const OZONE: Vec3 = Vec3::new(0.650e-6, 1.881e-6, 0.085e-6);
/// The brightness of sunlight, so that the sky at noon is about as bright as a lit leaf.
const SUN: f32 = 14.0;
/// Moonlight against sunlight.
const MOON: f32 = 0.025;
/// How bright the moon's face looks, against its light on the ground.
const MOON_FACE: f32 = 0.6;
/// The colour of moonlight, which looks blue to tired eyes.
const MOON_TINT: Vec3 = Vec3::new(0.6, 0.72, 1.0);
/// The faint light of a night sky without a moon: stars and distant towns.
const NIGHT_GLOW: Vec3 = Vec3::new(0.006, 0.009, 0.02);
/// Steps along a ray of the eye. Mirrored in `sky_view.wgsl`.
const STEPS: u32 = 32;
/// Steps along a ray to the sun, in the table of [`Transmittance`].
const SUN_STEPS: u32 = 40;
/// Heights and angles in the table of [`Transmittance`].
pub(crate) const TABLE: [u32; 2] = [32, 64];
/// The celestial pole, which the sky turns around: north, towards -z, 37° up.
const POLE: Vec3 = Vec3::new(0.0, 0.6, -0.8);
/// Where the sun stands at noon: due south, towards +z, on the celestial equator.
const NOON_SKY: Vec3 = Vec3::new(0.0, 0.8, 0.6);
/// A light lower than this on the sky lights nothing; its picture of the sky stays dark.
const SET: f32 = -0.3;
/// The lowest a scene's light comes from, as the sine of its angle above the horizon: lower, its
/// shadows would stretch without end.
const LOWEST: f32 = 0.05;

/// The light and the air of a moment: where the sun, the moon and the stars are, and how hazy it
/// is. [`Self::at`] places them for an hour of the day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// Towards the sun; unit length. Below the horizon at night.
    pub sun: Vec3,
    /// Towards the moon; unit length.
    pub moon: Vec3,
    /// Turns the sky of the stars, as it stands at noon, to where it stands now.
    pub stars: Mat3,
    /// How hazy it is: 1 as usual, 0 for clean air.
    pub haze: f32,
    /// How bright the moon is against the real one: 1 as it is. Brighter makes moonlit nights
    /// easier to see: its light, its glow in the haze and its face all scale.
    pub moonlight: f32,
}

impl Daylight {
    /// The sky at `hour`, from 0 to 24, on a day at the equinox: the sun rises in the east
    /// (+x) at 6, stands 53° up in the south (+z) at noon and sets in the west at 18. The moon is
    /// `moon_age` of its cycle behind the sun: 0 for new, 0.5 for full.
    #[must_use]
    pub fn at(hour: f32, moon_age: f32, haze: f32) -> Self {
        let turn = |share: f32| rotation(POLE, -share * std::f32::consts::TAU);
        let stars = turn(hour / 24.0 - 0.5);
        Self {
            sun: stars * NOON_SKY,
            // A little south of the sun's path, as the moon's tilted orbit takes it.
            moon: stars * turn(moon_age) * (NOON_SKY - POLE * 0.05).normalize(),
            stars,
            haze,
            moonlight: 1.0,
        }
    }

    /// The same sky turned around the vertical by `angle` radians, from +z towards +x.
    #[must_use]
    pub fn turned(self, angle: f32) -> Self {
        let turn = rotation(Vec3::Y, angle);
        Self {
            sun: turn * self.sun,
            moon: turn * self.moon,
            stars: turn * self.stars,
            ..self
        }
    }

    /// The sky seen from the ground, twice `width` by `height` texels, row by row, as linear
    /// red, green and blue with 1 for alpha: first what the sun lights, then what the moon
    /// lights. In each, columns go from towards its light to away from it, and rows from the
    /// horizon up to the zenith (see [`sky_uv`]).
    #[must_use]
    pub fn sky_view(&self, width: u32, height: u32) -> Vec<[f32; 4]> {
        self.view(&Air::new(self), width, height, height)
    }

    /// The lights of the sky: the sun, with the glow of the night that needs no light, and the
    /// moon. Each is where it is, how bright it is and how much glow it adds.
    pub(crate) fn lights(&self) -> [(Vec3, Vec3, Vec3); 2] {
        [
            (self.sun.normalize_or(Vec3::Y), Vec3::splat(SUN), NIGHT_GLOW),
            (
                self.moon.normalize_or(Vec3::Y),
                self.moon_brightness(),
                Vec3::ZERO,
            ),
        ]
    }

    /// How much haze scatters per metre at the ground.
    pub(crate) fn haze_scatter(&self) -> f32 {
        HAZE * self.haze.clamp(0.2, 4.0)
    }

    /// The table of light let through towards the sun: rows by height, columns by angle, as in
    /// `sky_view.wgsl`.
    pub(crate) fn transmittance(&self) -> Vec<Vec3> {
        Air::new(self).table.texels.clone()
    }

    /// [`Self::sky_view`] in `air`, only its lowest `rows` rows of each picture.
    fn view(&self, air: &Air, width: u32, height: u32, rows: u32) -> Vec<[f32; 4]> {
        let mut texels = Vec::with_capacity(math::index(width * rows * 2));
        for (layer, (light, brightness, glow)) in self.lights().into_iter().enumerate() {
            let is_moon = layer == 1;
            // In a frame where the light lies in the x-y plane.
            let light = Vec3::new((light.x * light.x + light.z * light.z).sqrt(), light.y, 0.0);
            let is_dark = light.y < SET || brightness.max_element() <= 0.0;
            for row in 0..rows {
                let v = (float(row) + 0.5) / float(height);
                let up = v * v * std::f32::consts::FRAC_PI_2;
                for column in 0..width {
                    let around = (float(column) + 0.5) / float(width) * std::f32::consts::PI;
                    let (sin_up, cos_up) = math::sin_cos(up);
                    let (sin_around, cos_around) = math::sin_cos(around);
                    let look = Vec3::new(cos_up * cos_around, sin_up, cos_up * sin_around);
                    let scattered = if is_dark {
                        Vec3::ZERO
                    } else if is_moon {
                        night_vision(air.scattered(look, light) * brightness, brightness)
                    } else {
                        air.scattered(look, light) * brightness
                    };
                    let light = scattered + glow;
                    texels.push([light.x, light.y, light.z, 1.0]);
                }
            }
        }
        texels
    }

    /// The light of the sun on the ground, after the air has dimmed and reddened it.
    #[must_use]
    pub fn sun_light(&self) -> Vec3 {
        let air = Air::new(self);
        air.table.at(0.0, self.sun.normalize_or(Vec3::Y).y) * SUN
    }

    /// The light of the moon on the ground, after the air.
    #[must_use]
    pub fn moon_light(&self) -> Vec3 {
        let air = Air::new(self);
        let brightness = self.moon_brightness();
        night_vision(
            air.table.at(0.0, self.moon.normalize_or(Vec3::Y).y) * brightness,
            brightness,
        )
    }

    /// The light of the moon's face where the sun lights it, after the air: for its disc.
    #[must_use]
    pub fn moon_face(&self) -> Vec3 {
        let air = Air::new(self);
        air.table.at(0.0, self.moon.normalize_or(Vec3::Y).y)
            * MOON_TINT
            * SUN
            * MOON
            * self.moonlight.max(0.0)
            * MOON_FACE
    }

    /// The light of the sun and of the moon `height` metres up, after the air: what lights
    /// clouds there.
    #[must_use]
    pub fn light_above(&self, height: f32) -> [Vec3; 2] {
        let air = Air::new(self);
        let [sun, (moon, brightness, _)] = self.lights();
        [
            air.table.at(height, sun.0.y) * sun.1,
            night_vision(air.table.at(height, moon.y) * brightness, brightness),
        ]
    }

    /// The share of the moon's face that the sun lights, from 0 when new to 1 when full.
    #[must_use]
    pub fn moon_phase(&self) -> f32 {
        let (sun, moon) = (
            self.sun.normalize_or(Vec3::Y),
            self.moon.normalize_or(Vec3::Y),
        );
        (1.0 - sun.dot(moon)) * 0.5
    }

    /// Towards the light of a scene: the sun, or the moon when it is brighter, never lower on the
    /// sky than a few degrees.
    #[must_use]
    pub fn lamp(&self) -> Vec3 {
        let toward = if self.is_moonlit() {
            self.moon
        } else {
            self.sun
        };
        let toward = toward.normalize_or(Vec3::Y);
        let flat = Vec3::new(toward.x, 0.0, toward.z).normalize_or(Vec3::X);
        if toward.y >= LOWEST {
            toward
        } else {
            flat * (1.0 - LOWEST * LOWEST).sqrt() + Vec3::Y * LOWEST
        }
    }

    /// The light of [`Self::lamp`] on the ground.
    #[must_use]
    pub fn lamp_light(&self) -> Vec3 {
        if self.is_moonlit() {
            self.moon_light()
        } else {
            self.sun_light()
        }
    }

    /// The light from the sun or the moon, whichever is brighter, and from the whole sky, each
    /// against the light of a sun 60° up: 1 in brightness there, less when it is lower and far
    /// less at night. Scale the strengths of a scene's lights by them, so that it keeps its look
    /// at that height and reddens towards evening.
    #[must_use]
    pub fn light(&self) -> Light {
        let air = Air::new(self);
        let brightness = |c: Vec3| c.dot(LUMINANCE).max(1e-9);
        // The same for any time of day: kept with the air.
        let [sun, sky] = *air.reference.get_or_init(|| {
            let reference = Self {
                sun: Vec3::new(0.5, 0.866_025_4, 0.0),
                moon: -Vec3::Y,
                ..*self
            };
            let sun = air.table.at(0.0, reference.sun.y) * SUN;
            [brightness(sun), brightness(reference.sky_light_in(&air))]
        });
        Light {
            sun: self.lamp_light() / sun,
            sky: self.sky_light_in(&air) / sky,
        }
    }

    /// The light the whole sky sheds on ground that faces up: its colour, weighted by how
    /// steeply it falls.
    #[must_use]
    pub fn sky_light(&self) -> Vec3 {
        self.sky_light_in(&Air::new(self))
    }

    /// [`Self::sky_light`] in `air`.
    fn sky_light_in(&self, air: &Air) -> Vec3 {
        let (width, height) = (16, 8);
        let view = self.view(air, width, height, height);
        let mut sum = Vec3::ZERO;
        let mut weights = 0.0;
        let rows = view.chunks(math::index(width));
        for (row, texels) in (0..height).chain(0..height).zip(rows) {
            let v = (float(row) + 0.5) / float(height);
            let up = v * v * std::f32::consts::FRAC_PI_2;
            let (sin_up, cos_up) = math::sin_cos(up);
            // Rows are closer together near the horizon: up = v² π/2.
            let weight = sin_up * cos_up * v;
            for t in texels {
                sum += Vec3::new(t[0], t[1], t[2]) * weight;
                weights += weight;
            }
        }
        // Both pictures cover the whole sky; their light adds up.
        sum / weights * 2.0
    }

    /// How much more of the sky's light falls on what faces sideways towards [`Self::lamp`] than
    /// on what faces up, per channel, and as much less on what faces away from it: the sky glows
    /// around its light. Half the difference between the two sides, as a share of
    /// [`Self::sky_light`].
    #[must_use]
    pub fn sky_sides(&self) -> Vec3 {
        let (width, height) = (16, 8);
        let view = self.view(&Air::new(self), width, height, height);
        let lamp = usize::from(self.is_moonlit());
        let [mut up, mut side] = [Vec3::ZERO; 2];
        let rows = view.chunks(math::index(width));
        for (layer, (row, texels)) in (0..height).chain(0..height).zip(rows).enumerate() {
            let v = (float(row) + 0.5) / float(height);
            let (sin_up, cos_up) = math::sin_cos(v * v * std::f32::consts::FRAC_PI_2);
            // As in `sky_light_in`: rows are closer together near the horizon.
            let weight = cos_up * v;
            for (column, t) in (0..width).zip(texels) {
                let light = Vec3::new(t[0], t[1], t[2]) * weight;
                up += light * sin_up;
                if layer / math::index(height) == lamp {
                    let around = (float(column) + 0.5) / float(width) * std::f32::consts::PI;
                    // Towards the lamp minus away from it, each lit only from its own side.
                    side += light * cos_up * math::cos(around);
                }
            }
        }
        (side * 0.5 / up.max(Vec3::splat(1e-9))).max(Vec3::ZERO)
    }

    /// The colour of the horizon, averaged all the way round: the colour of distant things.
    #[must_use]
    pub fn horizon(&self) -> Vec3 {
        // The lowest row of both pictures, which add up.
        let width = 16;
        let row = self.view(&Air::new(self), width, 8, 1);
        row.iter()
            .map(|t| Vec3::new(t[0], t[1], t[2]))
            .sum::<Vec3>()
            / float(width)
    }

    /// How bright the moon is, and in what colour.
    fn moon_brightness(&self) -> Vec3 {
        MOON_TINT * SUN * MOON * self.moonlight.max(0.0) * self.moon_phase()
    }

    /// Whether the moon lights the ground more than the sun.
    fn is_moonlit(&self) -> bool {
        self.moon_light().dot(LUMINANCE) > self.sun_light().dot(LUMINANCE)
    }
}

/// Light from the sun and from the sky, as [`Daylight::light`] gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// The light of the sun, linear.
    pub sun: Vec3,
    /// The light of the sky, linear.
    pub sky: Vec3,
}

/// The rotation by `angle` radians around the unit `axis` (Rodrigues).
fn rotation(axis: Vec3, angle: f32) -> Mat3 {
    let (sin, cos) = math::sin_cos(angle);
    let k = Mat3::from_cols(
        Vec3::new(0.0, axis.z, -axis.y),
        Vec3::new(-axis.z, 0.0, axis.x),
        Vec3::new(axis.y, -axis.x, 0.0),
    );
    Mat3::IDENTITY + k * sin + k * k * (1.0 - cos)
}

/// `light` as eyes see it by the moon, which is `moon`: as bright, but in the moon's colour.
/// Weak light leaves the eye almost blind to colour, so a rising moon does not redden the sky
/// as the rising sun does. Mirrored in `sky_view.wgsl`.
fn night_vision(light: Vec3, moon: Vec3) -> Vec3 {
    moon * light.dot(LUMINANCE) / moon.dot(LUMINANCE).max(1e-12)
}

/// How bright red, green and blue look (Rec. 709).
pub(crate) const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The place of `look` in [`Daylight::sky_view`], both from 0 to 1, with the sun towards `sun`.
/// Directions below the horizon get the horizon. Mirrored in `atmosphere.wgsl`.
#[must_use]
pub fn sky_uv(look: Vec3, sun: Vec3) -> [f32; 2] {
    let look = look.normalize_or(Vec3::Y);
    let y = look.y.max(0.0);
    let up = math::atan2(y, (1.0 - y * y).max(0.0).sqrt());
    let flat = Vec3::new(look.x, 0.0, look.z).normalize_or(Vec3::X);
    let sun_flat = Vec3::new(sun.x, 0.0, sun.z).normalize_or(Vec3::X);
    let around = math::acos(flat.dot(sun_flat));
    [
        around / std::f32::consts::PI,
        (up / std::f32::consts::FRAC_PI_2).sqrt(),
    ]
}

/// The air of a moment, and its table of how much light gets through.
struct Air {
    /// How much haze scatters, at the ground.
    haze: f32,
    /// Light let through on the way to the sun, by height and angle.
    table: Transmittance,
    /// The brightness of the sun and of the sky with the sun 60° up, for [`Daylight::light`].
    reference: OnceCell<[f32; 2]>,
}

thread_local! {
    /// The air last made: its table takes a while, and the haze seldom changes.
    static LAST_AIR: RefCell<Option<Rc<Air>>> = const { RefCell::new(None) };
}

impl Air {
    /// The air of `daylight`.
    fn new(daylight: &Daylight) -> Rc<Self> {
        let haze = daylight.haze_scatter();
        LAST_AIR.with_borrow_mut(|kept| {
            let air = kept
                .take()
                .filter(|air| air.haze.to_bits() == haze.to_bits());
            let air = air.unwrap_or_else(|| {
                Rc::new(Self {
                    haze,
                    table: Transmittance::new(haze),
                    reference: OnceCell::new(),
                })
            });
            *kept = Some(Rc::clone(&air));
            air
        })
    }

    /// The light scattered towards the eye along `look`, from the sun towards `sun`, for a
    /// sun of brightness 1. Mirrored in `sky_view.wgsl`.
    fn scattered(&self, look: Vec3, sun: Vec3) -> Vec3 {
        let from = Vec3::new(0.0, GROUND + 1.0, 0.0);
        let length = to_sphere(from, look, TOP).unwrap_or(0.0);
        let step = length / float(STEPS);
        let turn = look.dot(sun);
        let (air_phase, haze_phase) = (rayleigh(turn), cornette_shanks(turn));
        let mut through = Vec3::ONE;
        let mut light = Vec3::ZERO;
        for i in 0..STEPS {
            let at = from + look * (float(i) + 0.5) * step;
            let radius = at.length();
            let height = radius - GROUND;
            let [air, haze, ozone] = densities(height);
            let extinction = extinction([air, haze, ozone], self.haze);
            let to_sun = self.table.at(height, at.dot(sun) / radius);
            let scatter = AIR * air * air_phase + Vec3::splat(self.haze * haze * haze_phase);
            // Light that scatters in this step and gets through the rest of it to the eye.
            let kept = (Vec3::ONE - (-extinction * step).map(math::exp))
                / extinction.max(Vec3::splat(1e-12));
            light += through * scatter * to_sun * kept;
            through *= (-extinction * step).map(math::exp);
        }
        light
    }
}

/// How much light gets through to the top of the atmosphere, by height and by the cosine of
/// the angle above the horizon; none where the ground is in the way.
struct Transmittance {
    /// Rows by height, columns by angle.
    texels: Vec<Vec3>,
}

impl Transmittance {
    /// The table for haze that scatters `haze` per metre at the ground.
    fn new(haze: f32) -> Self {
        let [heights, angles] = TABLE;
        let mut texels = Vec::with_capacity(math::index(heights * angles));
        for row in 0..heights {
            let height = Self::height(float(row) / float(heights - 1));
            for column in 0..angles {
                let cos = Self::angle(float(column) / float(angles - 1));
                texels.push(Self::march(height, cos, haze));
            }
        }
        Self { texels }
    }

    /// The height for a place from 0 to 1 in the table: more rows near the ground.
    fn height(t: f32) -> f32 {
        t * t * (TOP - GROUND)
    }

    /// The cosine for a place from 0 to 1 in the table.
    fn angle(t: f32) -> f32 {
        t * 2.0 - 1.0
    }

    /// The light let through from `height` along the cosine `cos` above the horizon.
    fn march(height: f32, cos: f32, haze: f32) -> Vec3 {
        let from = Vec3::new(0.0, GROUND + height, 0.0);
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        let look = Vec3::new(sin, cos, 0.0);
        if to_sphere(from, look, GROUND).is_some() {
            return Vec3::ZERO;
        }
        let length = to_sphere(from, look, TOP).unwrap_or(0.0);
        let step = length / float(SUN_STEPS);
        let depth: Vec3 = (0..SUN_STEPS)
            .map(|i| {
                let at = from + look * (float(i) + 0.5) * step;
                extinction(densities(at.length() - GROUND), haze) * step
            })
            .sum();
        (-depth).map(math::exp)
    }

    /// The light let through from `height` along the cosine `cos`, read from the table.
    fn at(&self, height: f32, cos: f32) -> Vec3 {
        let [heights, angles] = TABLE;
        let row = (height.max(0.0) / (TOP - GROUND)).sqrt().min(1.0) * float(heights - 1);
        let column = (cos.clamp(-1.0, 1.0) * 0.5 + 0.5) * float(angles - 1);
        let (r0, c0) = (
            math::whole(row, heights - 2),
            math::whole(column, angles - 2),
        );
        let (fr, fc) = (row - float(r0), column - float(c0));
        let texel = |r: u32, c: u32| self.texels[math::index(r * angles + c)];
        let low = texel(r0, c0).lerp(texel(r0, c0 + 1), fc);
        let high = texel(r0 + 1, c0).lerp(texel(r0 + 1, c0 + 1), fc);
        low.lerp(high, fr)
    }
}

/// How dense air, haze and ozone are at `height` metres, against air and haze at the ground and
/// ozone at its densest.
fn densities(height: f32) -> [f32; 3] {
    let height = height.max(0.0);
    [
        math::exp(-height / AIR_HEIGHT),
        math::exp(-height / HAZE_HEIGHT),
        (1.0 - (height - 25_000.0).abs() / 15_000.0).max(0.0),
    ]
}

/// How much light is taken away per metre with these densities, for haze that scatters `haze`.
fn extinction([air, haze_density, ozone]: [f32; 3], haze: f32) -> Vec3 {
    AIR * air + Vec3::splat(haze / HAZE * HAZE_EXTINCTION * haze_density) + OZONE * ozone
}

/// The share of light air throws at the angle whose cosine is `cos`.
fn rayleigh(cos: f32) -> f32 {
    3.0 / (16.0 * std::f32::consts::PI) * (1.0 + cos * cos)
}

/// The share of light haze throws at the angle whose cosine is `cos` (Cornette and Shanks 1992).
fn cornette_shanks(cos: f32) -> f32 {
    let g = HAZE_FORWARD;
    let k = 3.0 / (8.0 * std::f32::consts::PI) * (1.0 - g * g) / (2.0 + g * g);
    k * (1.0 + cos * cos) / math::powf(1.0 + g * g - 2.0 * g * cos, 1.5)
}

/// How far from `from` along the unit `dir` a sphere of `radius` around the centre of the
/// planet is, where the ray leaves it or first meets it from outside; `None` if it misses.
fn to_sphere(from: Vec3, dir: Vec3, radius: f32) -> Option<f32> {
    let b = from.dot(dir);
    let c = from.length_squared() - radius * radius;
    let d = b * b - c;
    if d < 0.0 {
        return None;
    }
    let root = d.sqrt();
    let (near, far) = (-b - root, -b + root);
    if near > 0.0 {
        Some(near)
    } else if far > 0.0 {
        Some(far)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_glows_warmer_towards_a_low_sun() {
        let evening = Daylight::at(17.5, 0.5, 1.0).sky_sides();
        let noon = Daylight::at(12.0, 0.5, 1.0).sky_sides();
        assert!(evening.x > evening.z, "{evening}");
        assert!(evening.x > 0.1 && evening.x < 1.0, "{evening}");
        assert!(noon.max_element() < 1.0, "{noon}");
    }

    const NOON: Daylight = Daylight {
        sun: Vec3::Y,
        moon: Vec3::NEG_Y,
        stars: Mat3::IDENTITY,
        haze: 1.0,
        moonlight: 1.0,
    };

    /// The colour at `look` with the sun at `sun`.
    fn sky(daylight: Daylight, look: Vec3) -> Vec3 {
        let (width, height) = (64, 32);
        let view = daylight.sky_view(width, height);
        let [u, v] = sky_uv(look, daylight.sun);
        let column = math::whole(u * float(width), width - 1);
        let row = math::whole(v * float(height), height - 1);
        let t = view[math::index(row * width + column)];
        Vec3::new(t[0], t[1], t[2])
    }

    #[test]
    fn the_sky_at_noon_is_blue_and_not_too_bright() {
        let up = sky(NOON, Vec3::new(0.3, 1.0, 0.0));
        assert!(up.z > up.x * 1.5, "{up}");
        assert!(up.max_element() < 1.5, "{up}");
        assert!(NOON.horizon().max_element() > 0.2, "{}", NOON.horizon());
    }

    #[test]
    fn the_setting_sun_is_red() {
        let evening = Daylight {
            sun: Vec3::new(1.0, 0.03, 0.0).normalize(),
            ..NOON
        };
        let light = evening.sun_light();
        assert!(light.x > light.z * 2.0, "{light}");
        assert!(NOON.sun_light().z > light.z * 3.0);
        // The sky near the sun glows warmer than the sky away from it.
        let toward = sky(evening, Vec3::new(1.0, 0.05, 0.0));
        let away = sky(evening, Vec3::new(-1.0, 0.05, 0.0));
        assert!(toward.x / toward.z > away.x / away.z, "{toward} {away}");
    }

    #[test]
    fn the_night_is_dark_and_lit_by_the_moon() {
        let night = Daylight::at(0.0, 0.5, 1.0);
        assert!(night.sun.y < -0.5 && night.moon.y > 0.5, "{night:?}");
        assert!(night.horizon().max_element() < NOON.horizon().max_element() * 0.1);
        assert_eq!(night.sun_light(), Vec3::ZERO);
        assert!(night.moon_phase() > 0.99);
        assert!((night.lamp() - night.moon).length() < 1e-6);
        assert!(
            night.light().sun.dot(LUMINANCE) < 0.05,
            "{:?}",
            night.light()
        );
        assert!(
            night.light().sun.dot(LUMINANCE) > 0.0,
            "{:?}",
            night.light()
        );
        // Without the moon, only the glow of the night is left.
        let dark = Daylight::at(0.0, 0.0, 1.0);
        assert!(dark.moon_phase() < 0.01);
        assert!(dark.horizon().max_element() < night.horizon().max_element());
    }

    #[test]
    fn the_sun_rises_in_the_east_and_stands_south_at_noon() {
        let sun = |hour| Daylight::at(hour, 0.5, 1.0).sun;
        assert!(sun(6.0).y.abs() < 1e-5 && sun(6.0).x > 0.99, "{}", sun(6.0));
        assert!(
            sun(18.0).y.abs() < 1e-5 && sun(18.0).x < -0.99,
            "{}",
            sun(18.0)
        );
        assert!((sun(12.0) - NOON_SKY).length() < 1e-5, "{}", sun(12.0));
        // The stars turn with the sun.
        let at = Daylight::at(15.0, 0.5, 1.0);
        assert!((at.stars * NOON_SKY - at.sun).length() < 1e-5);
        // A turned sky keeps the sun's height.
        let turned = at.turned(1.0);
        assert!((turned.sun.y - at.sun.y).abs() < 1e-6);
        assert!((turned.stars * NOON_SKY - turned.sun).length() < 1e-5);
    }

    #[test]
    fn the_lamp_stays_above_the_horizon() {
        let low = Daylight {
            sun: Vec3::new(1.0, 0.001, 0.0).normalize(),
            ..NOON
        };
        assert!((low.lamp().y - LOWEST).abs() < 1e-6, "{}", low.lamp());
        assert!((low.lamp().length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn light_is_one_with_the_sun_high_and_redder_and_weaker_low() {
        let high = Daylight {
            sun: Vec3::new(0.5, 0.866_025_4, 0.0),
            ..NOON
        };
        let light = high.light();
        assert!((light.sun.dot(LUMINANCE) - 1.0).abs() < 1e-3, "{light:?}");
        assert!((light.sky.dot(LUMINANCE) - 1.0).abs() < 1e-3, "{light:?}");
        // The sky's light is bluer than the sun's.
        assert!(
            light.sky.z / light.sky.x > light.sun.z / light.sun.x,
            "{light:?}"
        );
        let low = Daylight {
            sun: Vec3::new(1.0, 0.08, 0.0).normalize(),
            ..NOON
        }
        .light();
        assert!(low.sun.dot(LUMINANCE) < 0.7, "{low:?}");
        assert!(
            low.sun.x / low.sun.z > light.sun.x / light.sun.z * 2.0,
            "{low:?}"
        );
        assert!(low.sky.dot(LUMINANCE) < 1.0, "{low:?}");
    }

    #[test]
    fn places_in_the_sky_view_cover_the_sky() {
        let sun = Vec3::new(1.0, 0.5, 0.0);
        assert_eq!(sky_uv(Vec3::X, sun)[0], 0.0);
        assert!((sky_uv(-Vec3::X, sun)[0] - 1.0).abs() < 1e-6);
        assert_eq!(sky_uv(Vec3::new(1.0, -0.5, 0.0), sun)[1], 0.0);
        assert!((sky_uv(Vec3::Y, sun)[1] - 1.0).abs() < 1e-6);
    }
}
