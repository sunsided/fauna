// Draws stems, leaves and moss. The toolkit's `MATERIAL_WGSL` and `common.wgsl` come before this
// file.

// A species. Mirrors `Params` in `src/render/look.rs`.
// The side of a trunk where moss grows most: the north, which the sun never reaches (-z, see
// `src/sky.rs`), turned a little to the west, where the rain comes from.
const DAMP_SIDE: vec3<f32> = vec3<f32>(-0.38, 0.0, -0.92);

struct Params {
    // How far it moves in metres: the whole plant, its limbs, its leaves. w: how much moss grows
    // on the bark.
    motion: vec4<f32>,
    // Linear colour of that moss. w: 1 for pixel art.
    moss: vec4<f32>,
    // x: how glossy leaves are; y: how far up the trunk moss grows, in metres; z: 1 if light
    // leaks through the shadow of the crown; w: how much fine grain near bark gets.
    surface: vec4<f32>,
};

@group(2) @binding(1) var<uniform> params: Params;
@group(2) @binding(2) var plant_color: texture_2d_array<f32>;
@group(2) @binding(3) var plant_normal: texture_2d_array<f32>;
@group(2) @binding(4) var plant_sampler: sampler;

struct PlantIn {
    @location(0) pos: vec3<f32>,
    // w: above 0.5 for leaves, below -0.5 for moss.
    @location(1) normal: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) wind: vec4<f32>,
    @location(4) tint: vec4<f32>,
    // xyz: where the plant stands; w: its scale.
    @location(5) place: vec4<f32>,
    // x: turn around y; y: fade, see `faded`; z: random number; w: level of detail.
    @location(6) look: vec4<f32>,
};

struct PlantOut {
    // The same in the depth prepass as when shading, so that the depths match exactly.
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Colour variation, sky, height within moss, density of moss.
    @location(3) tint: vec4<f32>,
    // Layer, kind, fade, level of detail.
    @location(4) @interpolate(flat) what: vec4<f32>,
    // Height above the foot of the plant.
    @location(5) height: f32,
};

const UV_RANGE: f32 = 16.0;

// How far the wind moves a vertex, in world space.
fn wind_offset(world: vec3<f32>, normal: vec3<f32>, weights: vec4<f32>, place: vec4<f32>, random: f32) -> vec3<f32> {
    let t = scene.eye_time.w;
    let blow = vec3<f32>(globals.wind.x, 0.0, globals.wind.y);
    let strength = globals.wind.z;
    let g = gust(place.xz);
    let phase = weights.z * 6.2832 + random * 6.2832;
    let trunk = blow * (g + 0.12 * sin(t * 1.7 + random * 6.28)) * weights.x * params.motion.x;
    let limb = (blow * (0.45 * g + 0.4 * sin(t * 1.9 + phase)) + vec3<f32>(0.0, 0.35 * sin(t * 2.6 + phase * 1.7), 0.0))
        * weights.y * params.motion.y;
    let quick = sin(t * 6.1 + phase * 3.0 + dot(world, vec3<f32>(5.1, 3.7, 4.3)));
    let leaf = (normal * quick + blow * 0.4 * g) * weights.w * params.motion.z * (0.4 + 0.6 * abs(g));
    return (trunk + limb + leaf) * strength * place.w;
}

fn place_plant(in: PlantIn) -> PlantOut {
    var out: PlantOut;
    let is_moss = in.normal.w < -0.5;
    let normal = turn_y(in.normal.xyz, in.look.x);
    var world = turn_y(in.pos, in.look.x) * in.place.w + in.place.xyz;
    if !is_moss {
        world += wind_offset(world, normal, in.wind, in.place, in.look.z);
    }
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normal;
    out.uv = in.uv * UV_RANGE;
    out.tint = vec4<f32>(in.tint.xy, in.tint.w, in.wind.w);
    out.what = vec4<f32>(round(in.tint.z * 255.0), in.normal.w, in.look.y, in.look.w);
    out.height = in.pos.y;
    return out;
}

@vertex
fn vs_plant(in: PlantIn) -> PlantOut {
    return place_plant(in);
}

// `n` bent by the normal map, with the surface directions from how the texture lies on screen.
fn bend_normal(n: vec3<f32>, world: vec3<f32>, uv: vec2<f32>, bump: vec2<f32>) -> vec3<f32> {
    let dx = dpdx(world);
    let dy = dpdy(world);
    let du = vec2<f32>(dpdx(uv.x), dpdy(uv.x));
    let dv = vec2<f32>(dpdx(uv.y), dpdy(uv.y));
    let a = cross(dy, n);
    let b = cross(n, dx);
    let t = a * du.x + b * du.y;
    let s = a * dv.x + b * dv.y;
    let scale = 1.0 / sqrt(max(max(dot(t, t), dot(s, s)), 1e-20));
    return normalize(n + (t * bump.x + s * bump.y) * scale);
}

// The surface of a plant at a pixel.
struct Surface {
    // Linear colour.
    color: vec3<f32>,
    // Coverage, sharp at the edges.
    alpha: f32,
    normal: vec3<f32>,
    sky: f32,
    glow: f32,
    gloss: f32,
};

// How deep the furrows of bark look, in metres.
const FURROWS: f32 = 0.004;

// The mip level of the plant textures for a pixel whose uv changes by `ddx` and `ddy` across it:
// between the long and the short side of its footprint. An explicit level is much cheaper than
// explicit gradients, though not anisotropic; gradients are needed as the bark samples in branches.
fn mip_level(ddx: vec2<f32>, ddy: vec2<f32>) -> f32 {
    let texels = vec2<f32>(textureDimensions(plant_color));
    let footprint = sqrt(length(ddx * texels) * length(ddy * texels));
    return max(log2(max(footprint, 1e-6)), 0.0);
}

// `uv` moved to where the eye meets the bark's height map, so that furrows look deep: parallax
// mapping with offset limiting (Kaneko et al. 2001, Welsh 2004), in two steps. The surface
// directions come from how the texture lies on screen, as in `bend_normal`.
fn bark_parallax(uv: vec2<f32>, world: vec3<f32>, eye: vec3<f32>, n: vec3<f32>, layer: i32, level: f32, ddx: vec2<f32>, ddy: vec2<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec2<f32> {
    let a = cross(dy, n);
    let b = cross(n, dx);
    let det = dot(dx, a);
    if abs(det) < 1e-12 {
        return uv;
    }
    // How u and v change along the surface, per metre.
    let along_u = (a * ddx.x + b * ddy.x) / det;
    let along_v = (a * ddx.y + b * ddy.y) / det;
    let view = normalize(eye - world);
    let facing = max(dot(view, n), 0.3);
    // Where a point one metre deep shows on the surface, as a change of uv.
    let away = -(view - n * dot(view, n)) / facing;
    let per_depth = vec2<f32>(dot(along_u, away), dot(along_v, away));
    var at = uv;
    for (var i = 0; i < 2; i++) {
        let height = textureSampleLevel(plant_normal, plant_sampler, at, layer, level).b;
        at = uv + per_depth * FURROWS * (1.0 - height);
    }
    return at;
}

// The surface at a pixel seen from `eye`. Bark near it gets deep furrows if `is_deep`.
fn plant_surface(in: PlantOut, eye: vec3<f32>, is_deep: bool) -> Surface {
    let layer = i32(in.what.x);
    let is_pixel = params.moss.w > 0.5;
    // Browsers want derivatives outside of all branches.
    let ddx = dpdx(in.uv);
    let ddy = dpdy(in.uv);
    let dx = dpdx(in.world);
    let dy = dpdy(in.world);
    let level = mip_level(ddx, ddy);
    let is_near_bark = is_deep && abs(in.what.y) < 0.5 && in.what.w < 0.5 && !is_pixel;
    var uv = in.uv;
    if is_near_bark {
        uv = bark_parallax(in.uv, in.world, eye, normalize(in.normal), layer, level, ddx, ddy, dx, dy);
    }
    let color = textureSampleLevel(plant_color, plant_sampler, uv, layer, level);
    var bump = textureSampleLevel(plant_normal, plant_sampler, uv, layer, level);
    if is_near_bark && params.surface.w > 0.0 {
        // Fine grain: the bark once more, five times smaller. Its mip levels flatten it with
        // distance. Five keeps the tile repeating; the offset keeps it off the coarse pattern.
        let grain = textureSampleLevel(plant_normal, plant_sampler, uv * 5.0 + vec2<f32>(0.37, 0.61), layer, level + log2(5.0));
        let strength = params.surface.w;
        bump = vec4<f32>(bump.xy + (grain.xy - 0.5) * strength, bump.b + (grain.b - 0.5) * 0.25 * strength, bump.a);
    }

    var out: Surface;
    let smooth_normal = normalize(in.normal);
    let bent = bend_normal(smooth_normal, in.world, in.uv, bump.xy * 2.0 - 1.0);
    out.normal = select(bent, smooth_normal, is_pixel);
    out.sky = in.tint.y;
    out.gloss = 0.0;

    // Each leaf is a little brighter or darker, and warmer or cooler.
    let vary = in.tint.x * 2.0 - 1.0;
    out.color = color.rgb * (1.0 + 0.16 * vary) * vec3<f32>(1.0 + 0.10 * vary, 1.0, 1.0 - 0.12 * vary);

    // A strand of moss shows up to its own height.
    let reach = bump.b * in.tint.w;
    let shell = in.tint.z;
    let cut = select(reach - shell * 0.95, in.tint.w - 0.25 * bump.b - 0.05, shell < 0.01);
    // Browsers want derivatives outside of all branches.
    let leaf_alpha = sharpen(color.a, fwidth(color.a));
    let moss_alpha = sharpen(cut + 0.5, fwidth(cut));

    if in.what.y > 0.5 {
        out.alpha = leaf_alpha;
        out.glow = bump.a;
        out.gloss = params.surface.x;
    } else if in.what.y < -0.5 {
        out.alpha = moss_alpha;
        out.color *= mix(0.40, 1.15, sqrt(shell)) * mix(0.7, 1.0, in.tint.w);
        out.glow = 0.35 * shell;
        out.sky = mix(0.55, 1.0, shell);
    } else {
        out.alpha = 1.0;
        out.glow = 0.0;
        // Furrows are darker and ridges lighter, so that bark shows its relief in the shade too.
        // Around 1 on average, so that distant bark, where the height evens out, stays as bright.
        let cavity = select(1.0 + 0.7 * (bump.b - 0.5), 1.0, is_pixel);
        out.color *= cavity;
        out.sky *= cavity;
        let low = 1.0 - smoothstep(0.0, max(params.surface.y, 0.01), in.height);
        let damp = dot(smooth_normal, DAMP_SIDE);
        let cover = smoothstep(0.35, 0.8, 0.45 * out.normal.y + 0.55 * low + 0.35 * (1.0 - bump.b) + 0.3 * damp);
        out.color = mix(out.color, params.moss.rgb * (0.6 + 0.6 * bump.b), cover * params.motion.w);
    }
    return out;
}

@fragment
fn fs_plant(in: PlantOut) -> @location(0) vec4<f32> {
    return shade_plant(in, true);
}

// `fs_plant` for several samples per pixel: a level of detail fades a sample at a time.
@fragment
fn fs_plant_masked(in: PlantOut) -> Masked {
    let color = shade_plant(in, false);
    let mask = fade_mask(in.clip.xy, in.what.z, globals.debug.y);
    if mask == 0u {
        discard;
    }
    return Masked(color, mask);
}

// Only the depth of stems, leaves and moss, for a pass before `fs_plant`: that then shades each
// pixel once, not every leaf that a nearer one hides. Cuts out the same pixels as `shade_plant`.
@fragment
fn fs_plant_depth(in: PlantOut) -> @location(0) vec4<f32> {
    // The outline does not depend on the furrows of bark, which is never cut out.
    let s = plant_surface(in, scene.eye_time.xyz, false);
    if is_cut(in, s.alpha, true) {
        discard;
    }
    return vec4<f32>(0.0);
}

// Whether a pixel of a plant with coverage `alpha` is left out; whole pixels fade if `dither`.
fn is_cut(in: PlantOut, alpha: f32, dither: bool) -> bool {
    return (dither && faded(in.clip.xy, in.what.z)) || alpha <= 0.0
        || (globals.debug.y < 1.5 && alpha < 0.5);
}

// The colour of a stem, leaf or moss, with its coverage in alpha; whole pixels fade if `dither`.
fn shade_plant(in: PlantOut, dither: bool) -> vec4<f32> {
    let s = plant_surface(in, scene.eye_time.xyz, true);
    // Browsers want derivatives outside of all branches.
    let spread = length(fwidth(s.normal));
    if is_cut(in, s.alpha, dither) {
        discard;
    }

    let view = normalize(scene.eye_time.xyz - in.world);
    let is_leaf = in.what.y > 0.5;
    let normal = select(s.normal, toward(s.normal, view), is_leaf);
    // Coarser levels lose their highlights, so that they meet the impostor, which has none. Full
    // strength from about the gloss of ivy.
    let fade = 1.0 - smoothstep(0.5, 2.0, in.what.w);
    let shine = min(s.gloss * 8.0, 1.0) * fade;
    let look = Look(s.color, normal, s.glow, s.gloss, shine, params.surface.z, s.sky, spread, LEAF_DEPTH);
    // A plant's own leaves are in the map too, and in its `sky` already: count them half.
    var color = plant_shade(look, in.world, sqrt(open_sky(in.world)));
    if globals.debug.x > 0.5 {
        color = mix(color, level_color(in.what.w) * (0.2 + dot(color, vec3<f32>(0.6))), 0.75);
    }
    return vec4<f32>(scene_fog(in.world, color), s.alpha);
}

@vertex
fn vs_plant_shadow(in: PlantIn) -> PlantOut {
    var out = place_plant(in);
    if in.normal.w < -0.5 {
        // Moss is too thin for a shadow of its own.
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

@fragment
fn fs_plant_shadow(in: PlantOut) {
    if faded(in.clip.xy, in.what.z) {
        discard;
    }
    let alpha = textureSample(plant_color, plant_sampler, in.uv, i32(in.what.x)).a;
    if in.what.y > 0.5 && alpha < 0.5 {
        discard;
    }
}
