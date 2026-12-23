// What the shaders for plants and for grass share.

// What all plants share. Mirrors `Globals` in `src/render/look.rs`.
struct Globals {
    // xy: direction of the wind on the ground, unit length; z: its strength; w: gusts.
    wind: vec4<f32>,
    // x: 1 to show the levels of detail in colours; y: the samples per pixel of the target; z: the
    // distance up to which impostors cast shadows into the shadow maps.
    debug: vec4<f32>,
    // rgb: how much more of the sky's light falls on what faces the light of the scene sideways
    // than on what faces up, and as much less on what faces away, as a share.
    sky_sides: vec4<f32>,
};

@group(2) @binding(0) var<uniform> globals: Globals;
// The map of `canopy.wgsl`.
@group(3) @binding(0) var canopy_map: texture_2d<f32>;
@group(3) @binding(1) var canopy_sampler: sampler;

// The share of the sky that the crowns above `world` let through.
fn open_sky(world: vec3<f32>) -> f32 {
    return canopy_open(textureSampleLevel(canopy_map, canopy_sampler, canopy_uv(world), 0.0), world);
}

// How strong the wind is at a place now, from about -0.3 to 1: waves that travel with it.
fn gust(at: vec2<f32>) -> f32 {
    let t = scene.eye_time.w;
    let along = dot(at, globals.wind.xy);
    let wave = sin(along * 0.35 - t * 1.1) * 0.5 + sin(along * 0.11 - t * 0.43 + at.y * 0.07) * 0.5;
    return 0.35 + 0.65 * globals.wind.w * wave;
}

// What a plant's surface is like where it is lit.
struct Look {
    // Its colour, linear.
    color: vec3<f32>,
    // Its normal, facing the viewer.
    normal: vec3<f32>,
    // Share of the light that comes through to the other side.
    glow: f32,
    // How waxy it is: 0 for matt, about 0.2 for a cactus. Sets how sharp the highlight is.
    gloss: f32,
    // How strong the highlight is, from 0 to 1.
    shine: f32,
    // 1 if the light through leaves leaks through the shadow of the crown, see `plant_shade`.
    leak: f32,
    // How much of the sky it sees, from 0 to 1.
    sky: f32,
    // How much the normal changes from one pixel to the next, to blur highlights that would flicker.
    spread: f32,
    // How deep light goes into it before it comes out on the other side, in metres: where the
    // shadow of the light that comes through is looked up. 0 for where it is lit, which saves a
    // look-up into the shadow maps: for a blade of grass, which is thinner than that.
    depth: f32,
};

// How deep light goes into a leaf before it comes out on the other side, in metres; see
// `Look.depth`.
const LEAF_DEPTH: f32 = 0.05;

// The light that `look` at `world` sends to the eye, before fog, under crowns that let `open` of
// the sky through.
fn plant_shade(look: Look, world: vec3<f32>, open: f32) -> vec3<f32> {
    let view = normalize(scene.eye_time.xyz - world);
    let n = look.normal;
    var light = canopy_ambient(n, open) * look.sky;
    // The sky glows around the sun: warm on the side facing it, blue on the other.
    let flat = vec3<f32>(scene.dir_direction.x, 0.0, scene.dir_direction.z);
    let towards = dot(n, flat) / max(length(flat), 1e-4);
    light += canopy_sky(open) * globals.sky_sides.rgb * towards * look.sky;
    // Light that comes through a leaf takes on its colour.
    let through = min(look.color * 2.2, vec3<f32>(1.0)) * look.glow;
    var shine = vec3<f32>(0.0);
    if scene.dir_color.r + scene.dir_color.g + scene.dir_color.b > 0.0 {
        let l = scene.dir_direction.xyz;
        let sun = dot(n, l);
        // A leaf turned away from the sun looks up its shadow towards it, as the toolkit's
        // `scene_shadow_normal` does for scattering surfaces: along its normal it would find
        // its own shadow.
        let lit = scene_dir_lit(world, select(n, l, look.glow > 0.0 && sun < 0.0));
        // Light scattered in a leaf reaches past the shadow line, the further the more a channel
        // scatters: green in a leaf (`scene_shade_pbr`'s wrapped diffuse).
        let wrap = look.glow * 0.5 * look.color / max(max(look.color.r, max(look.color.g, look.color.b)), 1e-4);
        let facing = clamp((vec3<f32>(sun) + wrap) / (1.0 + wrap), vec3<f32>(0.0), vec3<f32>(1.0));
        // Light that comes through is shadowed where it enters, on the far side
        // (`scene_direct_lit`): a leaf that the sun reaches from behind glows.
        var behind = lit;
        if look.depth > 0.0 {
            behind = scene_dir_lit(world - n * look.depth, -n);
        }
        // Most light goes on through a leaf in about the direction it came from.
        let ahead = 1.0 + 2.0 * pow(max(dot(-view, l), 0.0), 8.0);
        // Shadow maps take leaves for opaque, but light still comes through a few layers of them:
        // less deep inside the crown, where less sky shows.
        let glowing = max(behind, 0.6 * look.sky * look.sky * look.leak);
        light += scene.dir_color.rgb
            * (facing * lit + through * max(0.35 - sun * 0.65, 0.0) * ahead * glowing)
            * (0.45 + 0.55 * look.sky);
        if look.shine > 0.0 {
            shine = scene.dir_color.rgb * lit * look.sky * look.shine
                * waxy(n, view, l, look.gloss, look.spread);
        }
    }
    for (var i = 0u; i < min(scene.counts.x, 8u); i++) {
        let p = scene.points[i];
        let d = p.pos_range.xyz - world;
        let dist = length(d);
        let window = clamp(1.0 - dist / p.pos_range.w, 0.0, 1.0);
        let falloff = window * window / (1.0 + dist * dist);
        if falloff > 0.0 {
            let facing = dot(n, d / max(dist, 1e-4));
            light += p.color.rgb * falloff * scene_point_lit(p, world, n)
                * (max(facing, 0.0) + through * max(-facing, 0.0));
        }
    }
    return look.color * light + shine;
}

// The highlight of the sun on a waxy surface with the normal `n`: GGX with Smith visibility and
// Schlick's Fresnel. Wax reflects about 4 % head-on. Smoother with more `gloss`; `spread` widens it.
fn waxy(n: vec3<f32>, view: vec3<f32>, l: vec3<f32>, gloss: f32, spread: f32) -> f32 {
    let nl = dot(n, l);
    let nv = max(dot(n, view), 1e-3);
    if nl <= 0.0 {
        return 0.0;
    }
    let h = normalize(view + l);
    let rough = clamp(0.65 - 2.0 * gloss, 0.2, 0.65);
    let a2 = min(rough * rough * rough * rough + spread * spread, 1.0);
    let nh = max(dot(n, h), 0.0);
    let d = a2 / (3.14159265 * pow(nh * nh * (a2 - 1.0) + 1.0, 2.0));
    let k = rough * rough * 0.5;
    let visible = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let fresnel = 0.04 + 0.96 * pow(1.0 - max(dot(view, h), 0.0), 5.0);
    return d * visible * fresnel * nl;
}

// `n` turned to face `view`: the back of a leaf is seen from below.
fn toward(n: vec3<f32>, view: vec3<f32>) -> vec3<f32> {
    return select(n, -n, dot(n, view) < 0.0);
}

// `v` turned around the vertical axis.
fn turn_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(c * v.x + s * v.z, v.y, c * v.z - s * v.x);
}

// A number per pixel from 0 to 1, evenly spread among neighbours (Jimenez, "Next Generation
// Post Processing in Call of Duty: Advanced Warfare", 2014).
fn pixel_noise(at: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(at), vec2<f32>(0.06711056, 0.00583715))));
}

// Whether a pixel belongs to the other level of detail in a transition. `fade` is the share of
// the pixels to draw; a negative one draws exactly those that its positive counterpart leaves.
fn faded(at: vec2<f32>, fade: f32) -> bool {
    let n = pixel_noise(at);
    if fade >= 0.0 {
        return n >= fade;
    }
    return n < -fade;
}

// The samples of the pixel at `at` that a plant fading with `fade` covers, of `samples` per pixel:
// as `faded`, but a sample at a time, so that the samples blend two levels of detail where they
// meet instead of a pattern of whole pixels.
fn fade_mask(at: vec2<f32>, fade: f32, samples: f32) -> u32 {
    let covered = u32(clamp(floor(abs(fade) * samples + pixel_noise(at)), 0.0, samples));
    let mask = (1u << covered) - 1u;
    let all = (1u << u32(samples)) - 1u;
    return select(mask, all & ~mask, fade < 0.0);
}

// A colour and the samples it covers.
struct Masked {
    @location(0) color: vec4<f32>,
    @builtin(sample_mask) mask: u32,
};

// The colours of the levels of detail in the debug view.
fn level_color(level: f32) -> vec3<f32> {
    if level < 0.5 { return vec3<f32>(0.10, 0.75, 0.30); }
    if level < 1.5 { return vec3<f32>(0.95, 0.75, 0.10); }
    if level < 2.5 { return vec3<f32>(0.95, 0.35, 0.10); }
    return vec3<f32>(0.75, 0.15, 0.65);
}

// Coverage with an edge about one pixel wide, from alpha that is cut at a half.
fn sharpen(alpha: f32, width: f32) -> f32 {
    return clamp((alpha - 0.5) / max(width, 1e-4) + 0.5, 0.0, 1.0);
}
