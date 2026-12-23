// Ambient occlusion from the depth of the scene: how much of the sky nearby surfaces hide from
// each pixel, at half the size of the picture, then laid over the scene with a blur that keeps
// edges. Mirrors `Uniform` in `src/render/occlusion.rs`.

struct Occlusion {
    // World to clip space, and back.
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // xyz: the eye. w: 1 if depth is reversed.
    eye: vec4<f32>,
    // x: the radius in metres in which surfaces hide the sky; y: how dark it gets, 0 to 1; z: the
    // distance at which it is gone; w: 1 if there is depth.
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> occ: Occlusion;
@group(0) @binding(1) var depth: texture_2d<f32>;
@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var half_ao: texture_2d<f32>;

struct FullOut {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: FullOut;
    out.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.5, 1.0);
    return out;
}

// Whether depth `d` is the clear value, where only the sky is.
fn is_sky(d: f32) -> bool {
    return select(d >= 1.0, d <= 0.0, occ.eye.w > 0.5);
}

// The world position of the full-size pixel `at`, and its depth in w.
fn world_at(at: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(depth));
    let p = clamp(at, vec2<i32>(0), size - 1);
    let d = textureLoad(depth, p, 0).x;
    let ndc = (vec2<f32>(p) + 0.5) / vec2<f32>(size) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let h = occ.inv_view_proj * vec4<f32>(ndc, d, 1.0);
    return vec4<f32>(h.xyz / h.w, d);
}

// The nearer of two steps from `p` to its neighbours `a` and `b`, so that edges do not bend the
// normal.
fn nearer(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return select(p - b, a - p, distance(a, p) < distance(b, p));
}

// Interleaved gradient noise (Jimenez 2014): a different turn for each pixel.
fn noise(at: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(at, vec2<f32>(0.06711056, 0.00583715))));
}

// A pixel of the half-size map: r is how much sky is left, g the distance from the eye.
@fragment
fn fs_ao(in: FullOut) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.clip.xy) * 2;
    let here = world_at(at);
    let far = distance(here.xyz, occ.eye.xyz);
    if is_sky(here.w) || far > occ.params.z {
        return vec4<f32>(1.0, far, 0.0, 1.0);
    }
    let p = here.xyz;
    let dx = nearer(p, world_at(at + vec2<i32>(1, 0)).xyz, world_at(at - vec2<i32>(1, 0)).xyz);
    let dy = nearer(p, world_at(at + vec2<i32>(0, 1)).xyz, world_at(at - vec2<i32>(0, 1)).xyz);
    var n = normalize(cross(dy, dx));
    n = select(n, -n, dot(n, occ.eye.xyz - p) < 0.0);
    let help = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    let t = normalize(cross(help, n));
    let b = cross(n, t);

    let radius = occ.params.x;
    let turn = noise(in.clip.xy) * 6.2831853;
    let size = vec2<f32>(textureDimensions(depth));
    var hidden = 0.0;
    const SAMPLES: i32 = 12;
    for (var i = 0; i < SAMPLES; i++) {
        let k = f32(i) + 0.5;
        // A spiral over the half ball, more samples near the middle.
        let angle = turn + k * 2.3999632;
        let reach = radius * mix(0.15, 1.0, k / f32(SAMPLES));
        let up = sqrt(1.0 - k / f32(SAMPLES));
        let side = sqrt(1.0 - up * up);
        let dir = (t * cos(angle) + b * sin(angle)) * side + n * up;
        let s = p + dir * reach;
        let clip = occ.view_proj * vec4<f32>(s, 1.0);
        if clip.w <= 0.0 {
            continue;
        }
        let uv = clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5;
        let q = world_at(vec2<i32>(uv * size));
        if is_sky(q.w) {
            continue;
        }
        // Something stands between the eye and the sample: it hides the sky, if it is near.
        let behind = distance(occ.eye.xyz, s) - distance(occ.eye.xyz, q.xyz);
        let near = 1.0 - smoothstep(0.5, 1.0, distance(p, q.xyz) / (radius * 2.0));
        hidden += select(0.0, near, behind > 0.03 * reach + 0.02);
    }
    let fade = 1.0 - smoothstep(occ.params.z * 0.6, occ.params.z, far);
    let left = 1.0 - hidden / f32(SAMPLES) * fade;
    return vec4<f32>(left, far, 0.0, 1.0);
}

// The scene darkened by the half-size map, blurred where the distance is about the same.
@fragment
fn fs_apply(in: FullOut) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.clip.xy);
    let color = textureLoad(scene, at, 0);
    if occ.params.w < 0.5 {
        return color;
    }
    let far = distance(world_at(at).xyz, occ.eye.xyz);
    let half_size = vec2<i32>(textureDimensions(half_ao)) - 1;
    let middle = at / 2;
    var sum = 0.0;
    var weights = 0.0;
    // `smoothstep(0, 0.08, x)` with x as a share of `far`, its scale worked out once.
    let scale = 1.0 / (0.08 * max(far, 0.1));
    // The texel under the pixel and the four beside it.
    let around = array<vec2<i32>, 5>(
        vec2<i32>(0, 0),
        vec2<i32>(1, 0),
        vec2<i32>(-1, 0),
        vec2<i32>(0, 1),
        vec2<i32>(0, -1),
    );
    for (var i = 0; i < 5; i++) {
        let p = clamp(middle + around[i], vec2<i32>(0), half_size);
        let v = textureLoad(half_ao, p, 0);
        let t = clamp(abs(v.g - far) * scale, 0.0, 1.0);
        let w = 1.0 - t * t * (3.0 - 2.0 * t);
        sum += v.r * w;
        weights += w;
    }
    let left = select(1.0, sum / weights, weights > 1e-3);
    let shade = mix(1.0, left, occ.params.y);
    return vec4<f32>(color.rgb * shade, color.a);
}
