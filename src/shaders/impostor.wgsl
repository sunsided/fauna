// Draws pictures of plants in the place of plants that are far away, with the light of the scene.
// `MATERIAL_WGSL`, `common.wgsl` and `hemi.wgsl` come before this file.

// Mirrors `Params` in `src/render/impostor.rs`.
struct Params {
    // The middle of the ball around the plant, and its radius.
    ball: vec4<f32>,
    // x: 1 for pixel art; y: size of a picture in texels.
    look: vec4<f32>,
};

@group(2) @binding(1) var<uniform> params: Params;
@group(2) @binding(2) var baked_color: texture_2d<f32>;
@group(2) @binding(3) var baked_normal: texture_2d<f32>;
@group(2) @binding(4) var baked_sampler: sampler;

struct CardOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // Places in the three nearest pictures, from 0 to 1.
    @location(1) a: vec2<f32>,
    @location(2) b: vec2<f32>,
    @location(3) c: vec2<f32>,
    // Column and row of each of them.
    @location(4) @interpolate(flat) cells: vec4<f32>,
    @location(5) @interpolate(flat) cell_c: vec2<f32>,
    // The share of each in the result.
    @location(6) @interpolate(flat) weights: vec3<f32>,
    // Turn around the vertical axis, fade.
    @location(7) @interpolate(flat) look: vec2<f32>,
};

// Where the ray through `p` along `v` meets the picture in `cell`, from 0 to 1. `p` is relative to
// the middle of the ball, in radii.
fn picture_place(p: vec3<f32>, v: vec3<f32>, cell: vec2<f32>) -> vec2<f32> {
    let d = view_direction(cell);
    let axes = view_axes(d);
    let hit = p - v * (dot(p, d) / max(dot(v, d), 0.2));
    return vec2<f32>(dot(hit, axes[0]), -dot(hit, axes[1])) * 0.5 + 0.5;
}

// The middle of a plant in the world.
fn card_center(place: vec4<f32>, look: vec4<f32>) -> vec3<f32> {
    return turn_y(params.ball.xyz, look.x) * place.w + place.xyz;
}

// Corner number `index` of the card at `center` that faces the direction `toward`.
fn card(index: u32, center: vec3<f32>, toward: vec3<f32>, place: vec4<f32>, look: vec4<f32>) -> CardOut {
    // The direction to the camera as the plant sees it. There are no pictures from below.
    let seen = turn_y(toward, -look.x);
    let v = normalize(vec3<f32>(seen.x, max(seen.y, 0.0), seen.z) + vec3<f32>(0.0, 1e-4, 0.0));
    let axes = view_axes(v);
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u)) * 2.0 - 1.0;
    let p = axes[0] * corner.x + axes[1] * corner.y;

    var out: CardOut;
    out.world = center + turn_y(p, look.x) * params.ball.w * place.w;
    out.clip = camera.view_proj * vec4<f32>(out.world, 1.0);
    out.look = look.xy;

    // The triangle of pictures around this direction.
    let grid = clamp((hemi_place(v) * 0.5 + 0.5) * (VIEWS - 1.0), vec2<f32>(0.0), vec2<f32>(VIEWS - 1.001));
    let cell = floor(grid);
    let f = grid - cell;
    let b = cell + vec2<f32>(1.0, 0.0);
    let c = cell + vec2<f32>(0.0, 1.0);
    var a = cell;
    if f.x + f.y < 1.0 {
        out.weights = vec3<f32>(1.0 - f.x - f.y, f.x, f.y);
    } else {
        a = cell + vec2<f32>(1.0, 1.0);
        out.weights = vec3<f32>(f.x + f.y - 1.0, 1.0 - f.y, 1.0 - f.x);
    }
    if params.look.x > 0.5 {
        // Pixel art shows one picture as it is.
        let most = max(out.weights.x, max(out.weights.y, out.weights.z));
        out.weights = vec3<f32>(step(most, out.weights.x), step(most, out.weights.y), step(most, out.weights.z));
    }
    out.a = picture_place(p, v, a);
    out.b = picture_place(p, v, b);
    out.c = picture_place(p, v, c);
    out.cells = vec4<f32>(a, b);
    out.cell_c = c;
    return out;
}

@vertex
fn vs_impostor(@builtin(vertex_index) index: u32, @location(5) place: vec4<f32>, @location(6) look: vec4<f32>) -> CardOut {
    let center = card_center(place, look);
    return card(index, center, normalize(scene.eye_time.xyz - center), place, look);
}

@vertex
fn vs_impostor_shadow(@builtin(vertex_index) index: u32, @location(5) place: vec4<f32>, @location(6) look: vec4<f32>) -> CardOut {
    // Away from the light: along depth in parallel light, along w in the view of a point light.
    let m = camera.view_proj;
    let w = vec3<f32>(m[0].w, m[1].w, m[2].w);
    let z = vec3<f32>(m[0].z, m[1].z, m[2].z);
    let away = normalize(select(z, w, dot(w, w) > 0.0));
    // Behind the middle, so that the near half of the plant stays lit.
    let center = card_center(place, look) + away * params.ball.w * place.w * 0.4;
    return card(index, center, -away, place, look);
}

// What the pictures show at a pixel, multiplied by its coverage.
struct Sum {
    color: vec4<f32>,
    normal: vec4<f32>,
};

fn add_picture(sum: Sum, place: vec2<f32>, cell: vec2<f32>, weight: f32) -> Sum {
    // Stay half a texel away from the neighbours.
    let border = 0.5 / params.look.y;
    let uv = (cell + clamp(place, vec2<f32>(border), vec2<f32>(1.0 - border))) / VIEWS;
    let inside = step(0.0, min(min(place.x, place.y), 1.0 - max(place.x, place.y)));
    let w = weight * inside;
    return Sum(
        sum.color + textureSample(baked_color, baked_sampler, uv) * w,
        sum.normal + textureSample(baked_normal, baked_sampler, uv) * w,
    );
}

fn blend_pictures(in: CardOut) -> Sum {
    var sum = Sum(vec4<f32>(0.0), vec4<f32>(0.0));
    sum = add_picture(sum, in.a, in.cells.xy, in.weights.x);
    sum = add_picture(sum, in.b, in.cells.zw, in.weights.y);
    return add_picture(sum, in.c, in.cell_c, in.weights.z);
}

@fragment
fn fs_impostor_shadow(in: CardOut) {
    if blend_pictures(in).color.a < 0.4 {
        discard;
    }
}

@fragment
fn fs_impostor(in: CardOut) -> @location(0) vec4<f32> {
    let sum = blend_pictures(in);
    let alpha = sharpen(sum.color.a + 0.1, max(fwidth(sum.color.a), 0.15));
    if faded(in.clip.xy, in.look.y) || alpha <= 0.0 || (globals.debug.y < 0.5 && alpha < 0.5) {
        discard;
    }

    let share = max(sum.color.a, 1e-3);
    let baked = sum.normal / share;
    let n = normalize(turn_y(baked.xyz * 2.0 - 1.0, in.look.x) + vec3<f32>(0.0, 1e-4, 0.0));
    var color = sum.color.rgb / share * plant_light(in.world, n, 0.5, baked.w);
    if globals.debug.x > 0.5 {
        color = mix(color, level_color(3.0) * (0.2 + dot(color, vec3<f32>(0.6))), 0.75);
    }
    return vec4<f32>(scene_fog(in.world, color), alpha);
}
