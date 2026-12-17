//! The colour of the sky: sunlight scattered by air and haze on its way to the eye.
//!
//! Single scattering in a planet's atmosphere, after Hillaire (2020), "A Scalable and
//! Production Ready Sky and Atmosphere Rendering Technique": light from the sun is dimmed on its
//! way to each point of a ray, scattered towards the eye by air (Rayleigh) and haze (Mie), and
//! dimmed again on the way to the eye. The result is a picture of the sky as seen from the
//! ground, [`Daylight::sky_view`], which shaders look up by direction with [`sky_uv`].

use glam::Vec3;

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
/// The colour of moonlight, which looks blue to tired eyes.
const MOON_TINT: Vec3 = Vec3::new(0.6, 0.72, 1.0);
/// The faint light of a night sky without a moon: stars and distant towns.
const NIGHT_GLOW: Vec3 = Vec3::new(0.006, 0.009, 0.02);
/// Steps along a ray of the eye.
const STEPS: u32 = 32;
/// Steps along a ray to the sun, in the table of [`Transmittance`].
const SUN_STEPS: u32 = 40;
/// Heights and angles in the table of [`Transmittance`].
const TABLE: [u32; 2] = [32, 64];

/// The light and the air of a moment: where the sun is and how hazy it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// Direction towards the sun, or the moon at night; unit length.
    pub sun: Vec3,
    /// How hazy it is: 1 as usual, 0 for clean air.
    pub haze: f32,
    /// Moonlight in the place of the sun.
    pub night: bool,
}

impl Daylight {
    /// The sky seen from the ground, `width` by `height` texels, row by row, as linear red,
    /// green and blue with 1 for alpha. Columns go from towards the sun to away from it; rows
    /// from the horizon up to the zenith (see [`sky_uv`]).
    #[must_use]
    pub fn sky_view(&self, width: u32, height: u32) -> Vec<[f32; 4]> {
        let air = Air::new(self);
        let sun = self.sun.normalize_or(Vec3::Y);
        // In a frame where the sun lies in the x-y plane.
        let sun = Vec3::new((sun.x * sun.x + sun.z * sun.z).sqrt(), sun.y, 0.0);
        let mut texels = Vec::with_capacity(math::index(width * height));
        for row in 0..height {
            let v = (float(row) + 0.5) / float(height);
            let up = v * v * std::f32::consts::FRAC_PI_2;
            for column in 0..width {
                let around = (float(column) + 0.5) / float(width) * std::f32::consts::PI;
                let (sin_up, cos_up) = math::sin_cos(up);
                let (sin_around, cos_around) = math::sin_cos(around);
                let look = Vec3::new(cos_up * cos_around, sin_up, cos_up * sin_around);
                let light = air.scattered(look, sun) * self.brightness() + self.glow();
                texels.push([light.x, light.y, light.z, 1.0]);
            }
        }
        texels
    }

    /// The light of the sun on the ground, after the air has dimmed and reddened it.
    #[must_use]
    pub fn sun_light(&self) -> Vec3 {
        let air = Air::new(self);
        let sun = self.sun.normalize_or(Vec3::Y);
        air.table.at(0.0, sun.y) * self.brightness()
    }

    /// The light from the sun and from the whole sky, each against the same light with the sun
    /// 60° up: 1 in brightness there, less when it is lower. Scale the strengths of a scene's
    /// lights by them, so that it keeps its look at that height and reddens towards evening.
    #[must_use]
    pub fn light(&self) -> Light {
        let reference = Self {
            sun: Vec3::new(0.5, 0.866_025_4, 0.0),
            ..*self
        };
        let brightness = |c: Vec3| c.dot(LUMINANCE).max(1e-9);
        Light {
            sun: self.sun_light() / brightness(reference.sun_light()),
            sky: self.sky_light() / brightness(reference.sky_light()),
        }
    }

    /// The light the whole sky sheds on ground that faces up: its colour, weighted by how
    /// steeply it falls.
    #[must_use]
    pub fn sky_light(&self) -> Vec3 {
        let (width, height) = (16, 16);
        let view = self.sky_view(width, height);
        let mut sum = Vec3::ZERO;
        let mut weights = 0.0;
        for (row, texels) in (0..height).zip(view.chunks(math::index(width))) {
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
        sum / weights
    }

    /// The colour of the horizon, averaged all the way round: the colour of distant things.
    #[must_use]
    pub fn horizon(&self) -> Vec3 {
        let row = self.sky_view(16, 8);
        row[..16]
            .iter()
            .map(|t| Vec3::new(t[0], t[1], t[2]))
            .sum::<Vec3>()
            / 16.0
    }

    /// How bright the sun or the moon is, and in what colour.
    fn brightness(&self) -> Vec3 {
        if self.night {
            MOON_TINT * SUN * MOON
        } else {
            Vec3::splat(SUN)
        }
    }

    /// Light that comes from no sun at all.
    fn glow(&self) -> Vec3 {
        if self.night { NIGHT_GLOW } else { Vec3::ZERO }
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
}

impl Air {
    /// The air of `daylight`.
    fn new(daylight: &Daylight) -> Self {
        let haze = HAZE * daylight.haze.clamp(0.2, 4.0);
        Self {
            haze,
            table: Transmittance::new(haze),
        }
    }

    /// The light scattered towards the eye along `look`, from the sun towards `sun`, for a
    /// sun of brightness 1.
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

    const NOON: Daylight = Daylight {
        sun: Vec3::Y,
        haze: 1.0,
        night: false,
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
    fn the_night_is_dark() {
        let night = Daylight {
            night: true,
            ..NOON
        };
        assert!(night.horizon().max_element() < NOON.horizon().max_element() * 0.1);
        let below = Daylight {
            sun: Vec3::new(1.0, -0.3, 0.0).normalize(),
            ..NOON
        };
        assert_eq!(below.sun_light(), Vec3::ZERO);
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
