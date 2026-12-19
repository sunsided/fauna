// How much of the sky the crowns of plants leave to what is beneath them: the map of
// `src/render/canopy.rs`, seen from above, which wraps around the world.

// Texels along an edge of the map. Mirrors `TEXELS` in `src/render/canopy.rs`.
const CANOPY_TEXELS: f32 = 512.0;
// The edge of a texel in metres. Mirrors `TEXEL` in `src/render/canopy.rs`.
const CANOPY_TEXEL: f32 = 1.5;
// The largest optical depth in the map. Mirrors `MOST` in `src/render/canopy.rs`.
const CANOPY_MOST: f32 = 16.0;
// How much of the light that the crowns hold back reaches the ground anyway, through the leaves
// and from leaf to leaf: green.
const CANOPY_GLOW: vec3<f32> = vec3<f32>(0.16, 0.26, 0.08);
// The colour of the ground and of what grows low on it, linear, for the light it throws back up.
const GROUND_ALBEDO: vec3<f32> = vec3<f32>(0.10, 0.11, 0.06);

// Where in the map `world` is.
fn canopy_uv(world: vec3<f32>) -> vec2<f32> {
    return (world.xz + 0.5 * CANOPY_TEXEL) / (CANOPY_TEXELS * CANOPY_TEXEL);
}

// The share of the sky that the crowns above `world` let through, from the texel `c` of the map
// there. Fades to an open sky towards the edge of the map, which follows the camera.
fn canopy_open(c: vec4<f32>, world: vec3<f32>) -> f32 {
    let depth = (1.0 - c.r) * CANOPY_MOST;
    if depth < 1e-3 {
        return 1.0;
    }
    let base = c.g / depth;
    let top = c.b / depth;
    // Only what is above counts: the top of a tree sees the whole sky.
    let above = clamp((top - world.y) / max(top - base, 0.5), 0.0, 1.0);
    // Some sky shows from the side even under a closed canopy.
    let open = 0.12 + 0.88 * exp(-0.35 * depth * above);
    let away = abs(world.xz - scene.eye_time.xz) / (CANOPY_TEXELS * CANOPY_TEXEL);
    return mix(open, 1.0, smoothstep(0.36, 0.43, max(away.x, away.y)));
}

// The light of the sky under crowns that let `open` of it through.
fn canopy_sky(open: f32) -> vec3<f32> {
    return scene.ambient.rgb * (open + (1.0 - open) * CANOPY_GLOW);
}

// The light of the sky and of the ground on a surface facing `n`, under crowns that let `open` of
// the sky through. The sky lights what faces up, the ground, lit by the sun and the sky, what
// faces down.
fn canopy_ambient(n: vec3<f32>, open: f32) -> vec3<f32> {
    let up = n.y * 0.5 + 0.5;
    let sky = canopy_sky(open);
    let sun = scene.dir_color.rgb * max(scene.dir_direction.y, 0.0) * mix(0.15, 1.0, open);
    let ground = GROUND_ALBEDO * (sun + sky);
    return sky * (0.45 + 0.55 * up) + ground * (1.0 - up);
}
