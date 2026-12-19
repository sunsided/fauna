// The sky view of `src/sky.rs` on the GPU, so that it can follow the sun each frame: the light of
// the sun and of the moon, scattered by air and haze towards the eye. The upper half is what the
// sun lights, the lower half what the moon lights. Mirrors `Daylight::sky_view` and
// `Air::scattered` there.

struct View {
    // xyz: towards the sun. w: how much haze scatters per metre at the ground.
    sun: vec4<f32>,
    // rgb: how bright the sun is.
    sun_light: vec4<f32>,
    // xyz: towards the moon.
    moon: vec4<f32>,
    // rgb: how bright the moon is.
    moon_light: vec4<f32>,
    // rgb: the glow of the night, which needs no light.
    glow: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;
// Light let through towards the sun: rows by height, columns by angle (`Transmittance`).
@group(0) @binding(1) var table: texture_2d<f32>;
@group(0) @binding(2) var table_sampler: sampler;

const PI: f32 = 3.14159265;
const GROUND: f32 = 6360000.0;
const TOP: f32 = 6460000.0;
const AIR: vec3<f32> = vec3<f32>(5.802e-6, 13.558e-6, 33.1e-6);
const AIR_HEIGHT: f32 = 8000.0;
const HAZE: f32 = 3.996e-6;
const HAZE_EXTINCTION: f32 = 4.4e-6 + HAZE;
const HAZE_HEIGHT: f32 = 1200.0;
const HAZE_FORWARD: f32 = 0.8;
const OZONE: vec3<f32> = vec3<f32>(0.650e-6, 1.881e-6, 0.085e-6);
const STEPS: i32 = 32;
// A light lower than this lights nothing.
const SET: f32 = -0.3;
// Columns, and rows of each half: `VIEW` in `src/render/atmosphere/view.rs`.
const COLUMNS: f32 = 128.0;
const ROWS: f32 = 64.0;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// How dense air, haze and ozone are at `height`.
fn densities(height: f32) -> vec3<f32> {
    let h = max(height, 0.0);
    return vec3<f32>(exp(-h / AIR_HEIGHT), exp(-h / HAZE_HEIGHT), max(1.0 - abs(h - 25000.0) / 15000.0, 0.0));
}

fn extinction(d: vec3<f32>, haze: f32) -> vec3<f32> {
    return AIR * d.x + vec3<f32>(haze / HAZE * HAZE_EXTINCTION * d.y) + OZONE * d.z;
}

fn rayleigh(cos: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + cos * cos);
}

fn cornette_shanks(cos: f32) -> f32 {
    let g = HAZE_FORWARD;
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    return k * (1.0 + cos * cos) / pow(1.0 + g * g - 2.0 * g * cos, 1.5);
}

// How far along `dir` from `origin` the sphere of `radius` is; negative if the ray misses it.
fn to_sphere(origin: vec3<f32>, dir: vec3<f32>, radius: f32) -> f32 {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - radius * radius;
    let d = b * b - c;
    if d < 0.0 {
        return -1.0;
    }
    let root = sqrt(d);
    if -b - root > 0.0 {
        return -b - root;
    }
    return -b + root;
}

// Light let through from `height` along the cosine `cos`: `Transmittance::at`.
fn through_at(height: f32, cos: f32) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(table));
    let row = min(sqrt(max(height, 0.0) / (TOP - GROUND)), 1.0) * (size.y - 1.0);
    let column = (clamp(cos, -1.0, 1.0) * 0.5 + 0.5) * (size.x - 1.0);
    let uv = (vec2<f32>(column, row) + 0.5) / size;
    return textureSampleLevel(table, table_sampler, uv, 0.0).rgb;
}

fn scattered(look: vec3<f32>, sun: vec3<f32>, haze: f32) -> vec3<f32> {
    let origin = vec3<f32>(0.0, GROUND + 1.0, 0.0);
    let span = max(to_sphere(origin, look, TOP), 0.0);
    let step = span / f32(STEPS);
    let turn = dot(look, sun);
    let air_phase = rayleigh(turn);
    let haze_phase = cornette_shanks(turn);
    var through = vec3<f32>(1.0);
    var light = vec3<f32>(0.0);
    for (var i = 0; i < STEPS; i++) {
        let at = origin + look * (f32(i) + 0.5) * step;
        let radius = length(at);
        let height = radius - GROUND;
        let d = densities(height);
        let e = extinction(d, haze);
        let to_sun = through_at(height, dot(at, sun) / radius);
        let scatter = AIR * d.x * air_phase + vec3<f32>(haze * d.y * haze_phase);
        let fade = exp(-e * step);
        light += through * scatter * to_sun * (1.0 - fade) / max(e, vec3<f32>(1e-12));
        through *= fade;
    }
    return light;
}

@fragment
fn fs_view(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let is_moon = at.y >= ROWS;
    let row = select(at.y, at.y - ROWS, is_moon);
    let v = row / ROWS;
    let up = v * v * PI * 0.5;
    let around = at.x / COLUMNS * PI;
    let look = vec3<f32>(cos(up) * cos(around), sin(up), cos(up) * sin(around));
    let toward = select(view.sun.xyz, view.moon.xyz, is_moon);
    let brightness = select(view.sun_light.rgb, view.moon_light.rgb, is_moon);
    let glow = select(view.glow.rgb, vec3<f32>(0.0), is_moon);
    // In a frame where the light lies in the x-y plane.
    let light = vec3<f32>(length(toward.xz), toward.y, 0.0);
    if light.y < SET || max(brightness.r, max(brightness.g, brightness.b)) <= 0.0 {
        return vec4<f32>(glow, 1.0);
    }
    var color = scattered(look, light, view.sun.w) * brightness;
    if is_moon {
        // Weak light leaves the eye almost blind to colour: the moon's light keeps its
        // brightness, in the moon's colour. Mirrors `night_vision` in `src/sky.rs`.
        let luminance = vec3<f32>(0.2126, 0.7152, 0.0722);
        color = brightness * dot(color, luminance) / max(dot(brightness, luminance), 1e-12);
    }
    return vec4<f32>(color + glow, 1.0);
}
