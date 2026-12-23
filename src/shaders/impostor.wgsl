// Draws pictures of plants in the place of plants that are far away, with the light of the scene.
// `MATERIAL_WGSL`, `common.wgsl` and `hemi.wgsl` come before this file.

// Mirrors `Params` in `src/render/impostor.rs`.
struct Params {
    // The middle of the ball around the plant, and its radius.
    ball: vec4<f32>,
    // x: 1 for pixel art; y: size of a picture in texels.
    look: vec4<f32>,
    // Half the size of the box around the plant, in radii of the ball, with the same middle.
    half: vec4<f32>,
};

@group(2) @binding(1) var<uniform> params: Params;
@group(2) @binding(2) var baked_color: texture_2d<f32>;
@group(2) @binding(3) var baked_normal: texture_2d<f32>;
@group(2) @binding(4) var baked_extra: texture_2d<f32>;
@group(2) @binding(5) var baked_sampler: sampler;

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
    // The direction the card faces, and the radius of the ball around the plant in metres.
    @location(8) @interpolate(flat) toward: vec4<f32>,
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
    // Only as large as the box around the plant looks from there, which seen from the sun above a
    // tree is a fraction of the ball: the pixels outside show nothing, but cost as much. A little
    // more for the texels at the edge of the plant.
    let reach = min(vec2<f32>(dot(abs(axes[0]), params.half.xyz), dot(abs(axes[1]), params.half.xyz)) + 0.04, vec2<f32>(1.0));
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u)) * 2.0 - 1.0;
    let p = axes[0] * corner.x * reach.x + axes[1] * corner.y * reach.y;

    var out: CardOut;
    out.world = center + turn_y(p, look.x) * params.ball.w * place.w;
    out.clip = camera.view_proj * vec4<f32>(out.world, 1.0);
    out.look = look.xy;
    out.toward = vec4<f32>(toward, params.ball.w * place.w);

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
    extra: vec4<f32>,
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
        sum.extra + textureSample(baked_extra, baked_sampler, uv) * w,
    );
}

fn blend_pictures(in: CardOut) -> Sum {
    var sum = Sum(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
    sum = add_picture(sum, in.a, in.cells.xy, in.weights.x);
    sum = add_picture(sum, in.b, in.cells.zw, in.weights.y);
    return add_picture(sum, in.c, in.cell_c, in.weights.z);
}

@fragment
fn fs_impostor_shadow(in: CardOut) {
    if faded(in.clip.xy, in.look.y) || blend_pictures(in).color.a < 0.4 {
        discard;
    }
}

@fragment
fn fs_impostor(in: CardOut) -> @location(0) vec4<f32> {
    return shade_impostor(in, true);
}

// `fs_impostor` for several samples per pixel: it fades a sample at a time.
@fragment
fn fs_impostor_masked(in: CardOut) -> Masked {
    let color = shade_impostor(in, false);
    let mask = fade_mask(in.clip.xy, in.look.y, globals.debug.y);
    if mask == 0u {
        discard;
    }
    return Masked(color, mask);
}

// The colour of an impostor, with its coverage in alpha; whole pixels fade if `dither`.
fn shade_impostor(in: CardOut, dither: bool) -> vec4<f32> {
    let sum = blend_pictures(in);
    let alpha = sharpen(sum.color.a + 0.1, max(fwidth(sum.color.a), 0.15));
    let gone = dither && faded(in.clip.xy, in.look.y);
    if gone || alpha <= 0.0 || (globals.debug.y < 1.5 && alpha < 0.5) {
        discard;
    }

    let share = max(sum.color.a, 1e-3);
    let baked = sum.normal / share;
    let n = normalize(turn_y(baked.xyz * 2.0 - 1.0, in.look.x) + vec3<f32>(0.0, 1e-4, 0.0));
    let glow = sum.extra.r / share;
    // The card cuts through the middle of the plant. Light the surface where the pictures saw it,
    // but no less than half the radius towards the viewer: blurred over three pictures, the depth
    // of thin stems near the middle falls into their own shadow.
    let near = max(sum.extra.g / share * 2.0 - 1.0, 0.5);
    let surface = in.world + in.toward.xyz * near * in.toward.w;
    let look = Look(sum.color.rgb / share, n, glow, 0.0, 0.0, 1.0, baked.w, 0.0, LEAF_DEPTH);
    var color = plant_shade(look, surface, sqrt(open_sky(surface)));
    if globals.debug.x > 0.5 {
        color = mix(color, level_color(3.0) * (0.2 + dot(color, vec3<f32>(0.6))), 0.75);
    }
    return vec4<f32>(scene_fog(surface, color), alpha);
}

// A spot of shade on the ground, in the place of a shadow.
struct SpotOut {
    @builtin(position) clip: vec4<f32>,
    // Where in the spot, from -1 to 1 on each axis.
    @location(0) at: vec2<f32>,
    // How much darker the ground gets in the middle.
    @location(1) @interpolate(flat) dark: f32,
    @location(2) world: vec3<f32>,
};

// Corner `index` of the spot of the plant at `place`. Spots appear where plants stop casting
// shadows into the shadow maps.
@vertex
fn vs_spot(@builtin(vertex_index) index: u32, @location(5) place: vec4<f32>, @location(6) look: vec4<f32>) -> SpotOut {
    var out: SpotOut;
    let sun = scene.dir_direction.xyz;
    let center = card_center(place, look);
    let eye = scene.eye_time.xyz;
    let distance = length(center - eye);
    let reach = globals.debug.z;
    let start = clamp((distance - reach * 0.88) / (reach * 0.12), 0.0, 1.0);
    let lit = scene.dir_color.rgb * max(sun.y, 0.0);
    // Shade keeps only the light of the sky.
    let ground = scene.ambient.rgb * 0.9;
    let shaded = dot(ground, vec3<f32>(1.0)) / max(dot(ground + lit, vec3<f32>(1.0)), 1e-4);
    let radius = params.ball.w * place.w * 0.8;
    // Small plants would only make dots.
    let size = smoothstep(0.6, 2.0, radius);
    // `look.w`: how dark the spot is, 0 in a closed wood (`Instance::level`).
    out.dark = (1.0 - shaded) * 0.6 * start * size * look.w * f32(sun.y > 0.05);

    // Along the ground, away from the sun, and longer the lower it is.
    let height = center.y - place.y;
    let rise = max(sun.y, 0.25);
    let along = normalize(vec2<f32>(-sun.x, -sun.z) + vec2<f32>(1e-5, 0.0));
    let across = vec2<f32>(-along.y, along.x);
    // From near the foot, where the trunk's shadow starts, to the shadow of the top of the crown.
    let near = 0.25 * height / rise;
    let far = (height + radius) / rise;
    let middle = place.xz + along * (near + far) * 0.5;
    out.at = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u)) * 2.0 - 1.0;
    let flat = middle + along * out.at.x * (far - near) * 0.5 + across * out.at.y * radius;
    var world = vec3<f32>(flat.x, place.y, flat.y);
    // Towards the camera, so that sloped ground does not hide it; but less than the crowns stand
    // above the ground, so that they still hide what lies under them, as of a forest on a hill.
    world += normalize(eye - world) * min(1.5 + distance * 0.015, 0.5 + 0.3 * height);
    out.world = world;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    return out;
}

@fragment
fn fs_spot(in: SpotOut) -> @location(0) vec4<f32> {
    let r = length(in.at);
    let edge = select(1.0 - smoothstep(0.45, 1.0, r), step(r, 0.8), params.look.x > 0.5);
    // Fog hides shade as it hides everything else.
    let clear = scene_fog(in.world, vec3<f32>(1.0)).g - scene_fog(in.world, vec3<f32>(0.0)).g;
    let shade = 1.0 - in.dark * edge * clear;
    if shade > 0.999 {
        discard;
    }
    return vec4<f32>(vec3<f32>(shade), 1.0);
}
