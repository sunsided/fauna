// Grows grass: each instance is a square tile, and each blade a few vertices. `MATERIAL_WGSL`,
// `common.wgsl` and `hash.wgsl` come before this file.

// A kind of grass. Mirrors `Params` in `src/render/grass.rs`.
struct Params {
    // Height, spread of the height, width, bend.
    shape: vec4<f32>,
    // Linear colour of the tips. w: how much blades stand in tufts.
    leaf: vec4<f32>,
    // Linear colour near the ground. w: 1 for pixel art.
    shade: vec4<f32>,
    // Linear colour of dry blades. w: their share.
    accent: vec4<f32>,
    // x: movement in the wind; y: number of blades in a tile; z: distance up to which all are
    // drawn; w: the distance at which the last vanish.
    more: vec4<f32>,
};

@group(2) @binding(1) var<uniform> params: Params;

struct TileIn {
    // Lowest corner, size.
    @location(0) place: vec3<f32>,
    @location(1) key: u32,
    // Height of the ground at the corners (0, 0), (1, 0), (0, 1) and (1, 1).
    @location(2) corners: vec4<f32>,
    // Whether grass grows at those corners, one bit each.
    @location(3) cover: u32,
};

// How much grass grows at `uv` in a tile with `cover`, from its corners: 1 inside the lawn, 0
// outside it, in between along its border.
fn covered(cover: u32, uv: vec2<f32>) -> f32 {
    let c = vec4<f32>(vec4<u32>(cover, cover >> 1u, cover >> 2u, cover >> 3u) & vec4<u32>(1u));
    return mix(mix(c.x, c.y, uv.x), mix(c.z, c.w, uv.x), uv.y);
}

struct BladeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // Height on the blade from 0 to 1, and from -1 to 1 across it.
    @location(3) at: vec2<f32>,
};

// Vertices per blade in the index buffer. Mirrors `STRIDE` in `src/render/grass.rs`.
const STRIDE: u32 = 8u;

// The share of the blades to draw at a distance.
fn kept(distance: f32) -> f32 {
    let near = params.more.z;
    let thin = min(near / max(distance, 1e-3), 1.0);
    return thin * sqrt(thin) * (1.0 - smoothstep(0.7, 1.0, distance / params.more.w));
}

@vertex
fn vs_grass(tile: TileIn, @builtin(vertex_index) index: u32) -> BladeOut {
    let blade = index / STRIDE;
    let corner = index % STRIDE;
    let key = mix_key(tile.key, blade);

    // Stand in tufts: some of the way to the middle of one.
    var uv = vec2<f32>(unit(mix_key(key, 1u)), unit(mix_key(key, 2u)));
    let tuft = mix_key(tile.key, 0x10000u + (key >> 5u) % 24u);
    let middle = vec2<f32>(unit(mix_key(tuft, 1u)), unit(mix_key(tuft, 2u)));
    let tight = params.leaf.w * 0.85 * unit(mix_key(tuft, 3u));
    // Around the middle of the tuft, wrapped at the edges of the tile: pulling inwards would thin
    // out every edge, and the tiles would show as a grid.
    uv = fract(middle + (uv - 0.5) * (1.0 - tight));
    let low = mix(tile.corners.x, tile.corners.y, uv.x);
    let high = mix(tile.corners.z, tile.corners.w, uv.x);
    let foot = vec3<f32>(tile.place.x + uv.x * tile.place.z, mix(low, high, uv.y), tile.place.y + uv.y * tile.place.z);

    // Blades shrink into the ground one after the other as they get further away.
    let distance = length(scene.eye_time.xyz - foot);
    let share = kept(distance);
    let rank = (f32(blade) + 0.5) / params.more.y;
    // Along the border of the lawn, blades stand where it covers more than a ragged half.
    let border = covered(tile.cover, uv) > 0.35 + 0.3 * unit(mix_key(key, 9u));
    let grown = clamp((share - rank) / max(share * 0.25, 1e-4), 0.0, 1.0) * f32(border);

    let tuft_height = mix(1.0, 0.55 + 0.9 * unit(mix_key(tuft, 4u)), params.leaf.w);
    let spread = params.shape.y * (unit(mix_key(key, 3u)) * 2.0 - 1.0);
    let height = params.shape.x * (1.0 + spread) * tuft_height * grown;

    // The blade is a quadratic curve from the foot to the tip (Jahrmann and Wimmer, "Responsive
    // Real-Time Grass Rendering for General 3D Scenes", 2017).
    let angle = unit(mix_key(key, 4u)) * 6.2832;
    let face = vec3<f32>(cos(angle), 0.0, sin(angle));
    let bend = params.shape.w * (0.4 + unit(mix_key(key, 5u)));
    let t = scene.eye_time.w;
    let flicker = sin(t * 3.3 + unit(mix_key(key, 6u)) * 6.2832) * 0.18;
    let push = (gust(foot.xz) + flicker) * globals.wind.z * params.more.x;
    let lean = face * bend * 0.8 + vec3<f32>(globals.wind.x, 0.0, globals.wind.y) * push;
    let tip = foot + normalize(vec3<f32>(0.0, 1.0, 0.0) + lean) * height;
    let knee = foot + vec3<f32>(0.0, 0.55 * height, 0.0) + lean * height * 0.1;

    let v = min(f32(corner / 2u) / 3.0, 1.0);
    let side = select(select(-1.0, 1.0, corner % 2u == 1u), 0.0, corner >= 6u);
    let a = mix(foot, knee, v);
    let b = mix(knee, tip, v);
    let along = normalize(b - a + vec3<f32>(0.0, 1e-5, 0.0));
    let across = normalize(cross(face, along));

    // The blades that are left get wider, and none is much narrower than a pixel.
    let pixel = distance * 2.0 / (length(vec3<f32>(camera.view_proj[0].y, camera.view_proj[1].y, camera.view_proj[2].y)) * 1000.0);
    let width = max(params.shape.z / max(sqrt(share), 0.15), pixel) * (1.0 - 0.75 * v * v) * min(grown * 2.0, 1.0);

    var out: BladeOut;
    out.world = mix(a, b, v) + across * side * width * 0.5;
    out.clip = camera.view_proj * vec4<f32>(out.world, 1.0);
    // Seen from afar, grass is a surface that looks up.
    let own = normalize(cross(across, along) + across * side * 0.5);
    let facing = select(-own, own, dot(own, scene.eye_time.xyz - out.world) > 0.0);
    out.normal = normalize(facing * 0.45 + vec3<f32>(0.0, 1.0, 0.0));

    let dry = unit(mix_key(key, 7u)) < params.accent.w;
    let patches = 0.5 + 0.5 * sin(foot.x * 0.83 + sin(foot.z * 0.61) * 1.7) * sin(foot.z * 0.47 + foot.x * 0.21);
    let tone = 0.80 + 0.30 * unit(mix_key(key, 8u)) + 0.15 * (patches - 0.5);
    let green = mix(params.leaf.rgb, params.accent.rgb, 0.22 * patches);
    out.color = select(green, params.accent.rgb, dry) * tone;
    out.at = vec2<f32>(v, side);
    return out;
}

@fragment
fn fs_grass(in: BladeOut) -> @location(0) vec4<f32> {
    let is_pixel = params.shade.w > 0.5;
    let v = select(in.at.x, floor(in.at.x * 4.0 + 0.5) / 4.0, is_pixel);
    let sky = mix(0.35, 1.0, v);
    var color = mix(params.shade.rgb, in.color, smoothstep(0.0, 0.65, v));
    if !is_pixel {
        // A fold along the middle.
        color *= 1.0 - 0.18 * (1.0 - smoothstep(0.0, 0.35, abs(in.at.y)));
    }
    let view = normalize(scene.eye_time.xyz - in.world);
    color = plant_shade(Look(color, toward(normalize(in.normal), view), 0.7 * v, 0.0, 0.0, 0.0, sky, 0.0), in.world, open_sky(in.world));
    if globals.debug.x > 0.5 {
        color = mix(color, vec3<f32>(0.2, 0.5, 0.9) * (0.2 + dot(color, vec3<f32>(0.6))), 0.75);
    }
    return vec4<f32>(scene_fog(in.world, color), 1.0);
}
