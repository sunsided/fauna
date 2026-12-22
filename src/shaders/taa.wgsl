// Temporal antialiasing: each pixel blends the scene of this frame, drawn with the camera moved by
// a fraction of a pixel, into its history, followed back along the motion vectors. The history is
// held to the colours of the pixel's neighbours, so that what moves or comes into view leaves no
// trail. Colours are weighed by their brightness (Karis 2014), so that one bright pixel does not
// flicker through the average. Where the film grade is on, it grades the picture on its way out,
// which spares a pass: `grade_look.wgsl` comes first. The history stays ungraded.

struct Params {
    // width and height in pixels, the share of this frame in the blend, and 1 to start afresh
    size_blend_reset: vec4<f32>,
    // 1 to grade the picture by `look`
    grade: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var motion: texture_2d<f32>;
@group(0) @binding(3) var history: texture_2d<f32>;
@group(0) @binding(4) var smooth_sampler: sampler;
@group(0) @binding(5) var<uniform> look: Look;

struct Out {
    @location(0) color: vec4<f32>,
    @location(1) history: vec4<f32>,
}

// How far the history may stray from the mean of the neighbours, in standard deviations.
const SPREAD: f32 = 1.25;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// `c` squeezed below 1, brighter colours more: averages of it do not flicker.
fn weigh(c: vec3<f32>) -> vec3<f32> {
    return c / (1.0 + dot(c, LUMINANCE));
}

// The colour that `weigh` turned into `c`.
fn unweigh(c: vec3<f32>) -> vec3<f32> {
    return c / max(1.0 - dot(c, LUMINANCE), 1e-4);
}

// Brightness and two colour differences: a box around colours in it fits them more tightly.
fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * c.r - 0.5 * c.b,
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b,
    );
}

fn from_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

// The scene's colour at pixel `p`, weighed, in YCoCg; pixels off the edge repeat the edge.
fn neighbour(p: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(params.size_blend_reset.xy) - 1;
    return to_ycocg(weigh(textureLoad(scene, clamp(p, vec2<i32>(0), last), 0).rgb));
}

// The history at (`x`, `y`), bilinear.
fn history_texel(x: f32, y: f32) -> vec3<f32> {
    return textureSampleLevel(history, smooth_sampler, vec2<f32>(x, y), 0.0).rgb;
}

// The history at `uv`, filtered with a Catmull-Rom spline in five bilinear samples (Jimenez
// 2016), which keeps it sharper than one bilinear sample would over many frames.
fn history_at(uv: vec2<f32>) -> vec3<f32> {
    let size = params.size_blend_reset.xy;
    let at = uv * size;
    let middle = floor(at - 0.5) + 0.5;
    let f = at - middle;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (middle - 1.0) / size;
    let p3 = (middle + 2.0) / size;
    let p12 = (middle + w2 / w12) / size;
    let sum = history_texel(p12.x, p0.y) * (w12.x * w0.y)
        + history_texel(p0.x, p12.y) * (w0.x * w12.y)
        + history_texel(p12.x, p12.y) * (w12.x * w12.y)
        + history_texel(p3.x, p12.y) * (w3.x * w12.y)
        + history_texel(p12.x, p3.y) * (w12.x * w3.y);
    let weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    // The spline overshoots near hard edges: no colour falls below black.
    return max(sum / weight, vec3<f32>(0.0));
}

// `c` moved toward the middle of the box from `low` to `high` until it lies in it.
fn clip(c: vec3<f32>, low: vec3<f32>, high: vec3<f32>) -> vec3<f32> {
    let half = max((high - low) * 0.5, vec3<f32>(1e-5));
    let centre = (high + low) * 0.5;
    let away = (c - centre) / half;
    let most = max(abs(away.x), max(abs(away.y), abs(away.z)));
    if most <= 1.0 {
        return c;
    }
    return centre + (c - centre) / most;
}

@fragment
fn fs_taa(@builtin(position) position: vec4<f32>) -> Out {
    let p = vec2<i32>(position.xy);
    let now = textureLoad(scene, p, 0);
    // The neighbourhood: its mean, spread and bounds, in weighed YCoCg.
    var sum = vec3<f32>(0.0);
    var squares = vec3<f32>(0.0);
    var low = vec3<f32>(1e9);
    var high = vec3<f32>(-1e9);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = neighbour(p + vec2<i32>(x, y));
            sum += c;
            squares += c * c;
            low = min(low, c);
            high = max(high, c);
        }
    }
    let mean = sum / 9.0;
    let spread = sqrt(max(squares / 9.0 - mean * mean, vec3<f32>(0.0))) * SPREAD;
    low = max(low, mean - spread);
    high = min(high, mean + spread);

    let current = to_ycocg(weigh(now.rgb));
    let before = (position.xy + textureLoad(motion, p, 0).xy) / params.size_blend_reset.xy;
    let is_new = params.size_blend_reset.w > 0.5 || any(before < vec2<f32>(0.0)) || any(before > vec2<f32>(1.0));
    var color = now.rgb;
    if !is_new {
        let kept = clip(to_ycocg(weigh(history_at(before))), low, high);
        color = unweigh(from_ycocg(mix(kept, current, params.size_blend_reset.z)));
    }

    var out: Out;
    var shown = color;
    if params.grade.x > 0.5 {
        shown = graded(color, position.xy, params.size_blend_reset.xy);
    }
    out.color = vec4<f32>(shown, now.a);
    out.history = vec4<f32>(color, 1.0);
    return out;
}
