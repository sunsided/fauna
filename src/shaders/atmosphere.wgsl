// The sky behind everything, and the fog over the 3D scene, both coloured by the sky view of
// `src/sky.rs`. Mirrors `Uniform` in `src/render/atmosphere.rs`.

struct Atmosphere {
    // Clip space to world space.
    inv_view_proj: mat4x4<f32>,
    // xyz: the eye. w: 1 if depth is reversed.
    eye: vec4<f32>,
    // xyz: towards the sun, unit length. w: the cosine of the sun's radius on the sky.
    sun: vec4<f32>,
    // rgb: the light of the sun's disc. w: 1 if the fog is on.
    disc: vec4<f32>,
    // How dense the fog is per metre; the height of the mist's base; how fast the mist thins
    // with height, in metres; how dense the mist is at its base.
    fog: vec4<f32>,
};

@group(0) @binding(0) var<uniform> air: Atmosphere;
@group(0) @binding(1) var sky_view: texture_2d<f32>;
@group(0) @binding(2) var sky_sampler: sampler;

struct FullOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: FullOut;
    out.ndc = vec2<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0);
    // At the far plane, behind everything.
    out.clip = vec4<f32>(out.ndc, select(1.0, 0.0, air.eye.w > 0.5), 1.0);
    return out;
}

// The world position at `ndc` and depth `depth`.
fn unproject(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let h = air.inv_view_proj * vec4<f32>(ndc, depth, 1.0);
    return h.xyz / h.w;
}

// The direction from the eye through `ndc`.
fn look_at(ndc: vec2<f32>) -> vec3<f32> {
    // The near plane: the far one may be infinitely far.
    let near = select(0.0, 1.0, air.eye.w > 0.5);
    return normalize(unproject(ndc, near) - air.eye.xyz);
}

// The sky in direction `look`, without the sun's disc. Mirrors `sky_uv` in `src/sky.rs`.
fn sky(look: vec3<f32>) -> vec3<f32> {
    let y = max(look.y, 0.0);
    let up = atan2(y, sqrt(max(1.0 - y * y, 0.0)));
    let flat = look.xz / max(length(look.xz), 1e-6);
    let sun_flat = select(vec2<f32>(1.0, 0.0), air.sun.xz / max(length(air.sun.xz), 1e-6), length(air.sun.xz) > 1e-6);
    let around = acos(clamp(dot(flat, sun_flat), -1.0, 1.0));
    let uv = vec2<f32>(around / 3.14159265, sqrt(up / 1.57079633));
    return textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb;
}

@fragment
fn fs_sky(in: FullOut) -> @location(0) vec4<f32> {
    let look = look_at(in.ndc);
    var color = sky(look);
    // The sun's disc, with a soft rim; none below the horizon.
    let rim = smoothstep(air.sun.w - 0.00002, air.sun.w + 0.00002, dot(look, air.sun.xyz));
    color += air.disc.rgb * rim * step(0.0, look.y);
    return vec4<f32>(color, 1.0);
}

// How much of what lies at `world` the fog hides. Mirrors `scene_fog_amount` of game-toolkit.
fn fog_amount(world: vec3<f32>) -> f32 {
    let eye = air.eye.xyz;
    let d = world - eye;
    let dist = length(d);
    var depth = dist * air.fog.x;
    if air.fog.w > 0.0 {
        // The density integrated along the ray; exponents capped so that an eye high above thin
        // mist does not overflow.
        let at_eye = exp(min(-(eye.y - air.fog.y) / air.fog.z, 80.0));
        let k = d.y / air.fog.z;
        var column = dist * at_eye;
        if abs(k) > 0.001 {
            let at_world = exp(min(-(world.y - air.fog.y) / air.fog.z, 80.0));
            column = dist * (at_eye - at_world) / k;
        }
        depth += air.fog.w * column;
    }
    return 1.0 - exp(-depth);
}

@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var depth: texture_2d<f32>;

// Whether depth `d` is the clear value, where only the sky is.
fn is_sky(d: f32) -> bool {
    return select(d >= 1.0, d <= 0.0, air.eye.w > 0.5);
}

// How much fog lies over the pixel `at` at `ndc`.
fn fog_at(at: vec2<i32>, ndc: vec2<f32>) -> f32 {
    let d = textureLoad(depth, at, 0).x;
    if !is_sky(d) {
        return fog_amount(unproject(ndc, d));
    }
    // With MSAA, depth is the first sample: an edge pixel that reads as sky may still hold some
    // of the thing in front of it, unfogged. Fog it as much as its neighbours; for the sky
    // itself that changes nothing, as the fog has the sky's colour.
    let size = vec2<i32>(textureDimensions(depth)) - 1;
    let texel = 2.0 / vec2<f32>(textureDimensions(depth));
    var amount = 0.0;
    for (var i = 0; i < 9; i++) {
        let step = vec2<i32>(i % 3 - 1, i / 3 - 1);
        let near = textureLoad(depth, clamp(at + step, vec2<i32>(0), size), 0).x;
        if !is_sky(near) {
            let ndc_near = ndc + vec2<f32>(f32(step.x), -f32(step.y)) * texel;
            amount = max(amount, fog_amount(unproject(ndc_near, near)));
        }
    }
    return amount;
}

@fragment
fn fs_fog(in: FullOut) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.clip.xy);
    let color = textureLoad(scene, at, 0);
    if air.disc.w < 0.5 {
        return color;
    }
    let amount = fog_at(at, in.ndc);
    if amount <= 0.0 {
        return color;
    }
    // Far away, things fade into the sky behind them.
    let haze = sky(look_at(in.ndc));
    return vec4<f32>(mix(color.rgb, haze, amount), color.a);
}
