// What the shaders for plants and for grass share.

// What all plants share. Mirrors `Globals` in `src/render/look.rs`.
struct Globals {
    // xy: direction of the wind on the ground, unit length; z: its strength; w: gusts.
    wind: vec4<f32>,
    // x: 1 to show the levels of detail in colours; y: 1 if the target has several samples; z: the
    // distance up to which plants cast shadows into the shadow maps.
    debug: vec4<f32>,
};

@group(2) @binding(0) var<uniform> globals: Globals;

// How strong the wind is at a place now, from about -0.3 to 1: waves that travel with it.
fn gust(at: vec2<f32>) -> f32 {
    let t = scene.eye_time.w;
    let along = dot(at, globals.wind.xy);
    let wave = sin(along * 0.35 - t * 1.1) * 0.5 + sin(along * 0.11 - t * 0.43 + at.y * 0.07) * 0.5;
    return 0.35 + 0.65 * globals.wind.w * wave;
}

// Light on a surface that lets the share `glow` of the light through to its other side.
fn plant_light(world: vec3<f32>, n: vec3<f32>, glow: f32, sky: f32) -> vec3<f32> {
    var light = scene.ambient.rgb * sky * (0.8 + 0.2 * n.y);
    let sun = dot(n, scene.dir_direction.xyz);
    let through = vec3<f32>(0.62, 0.72, 0.28) * glow;
    if scene.dir_color.r + scene.dir_color.g + scene.dir_color.b > 0.0 {
        let lit = scene_dir_lit(world, n);
        light += scene.dir_color.rgb * lit * (max(sun, 0.0) + through * max(0.35 - sun * 0.65, 0.0))
            * (0.45 + 0.55 * sky);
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
    return light;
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
