// The sky behind everything, with its sun, moon, stars and clouds, and the fog over the 3D scene
// with the shadows of the clouds, all coloured by the sky view of `sky_view.wgsl`. Mirrors
// `Uniform` in `src/render/atmosphere.rs`.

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
    // xy: the lamp of the shafts of light on the screen, in clip space. z: how strong they are.
    shafts: vec4<f32>,
    // xyz: towards that lamp, the sun or the moon, whichever is brighter.
    shaft_lamp: vec4<f32>,
    // rgb: the light of that lamp on the ground.
    shaft_light: vec4<f32>,
    // xyz: towards the moon. w: the cosine of its radius on the sky.
    moon: vec4<f32>,
    // rgb: the light of the moon's face where the sun lights it. w: how bright the moon is
    // against the real one.
    moon_face: vec4<f32>,
    // xyz: towards the light of the scene. w: how much the shadow of a cloud dims the scene.
    lamp: vec4<f32>,
    // xyz: towards the light of the clouds. w: how far they have changed, in cells of their noise.
    cloud_lamp: vec4<f32>,
    // rgb: that light. w: how much the eye brightens everything, adapted to the dark.
    cloud_light: vec4<f32>,
    // rgb: the light of the whole sky. w: how blind to colour the eye is in it, from 0 by day to 1
    // by the moon.
    sky_light: vec4<f32>,
    // x: how much of the sky the clouds cover. yz: how far the wind has carried them, in km. w: how
    // overcast the sky is: how much of the sun's light the clouds take from all the land.
    clouds: vec4<f32>,
    // Turns directions in the world into directions on the sky of the stars.
    stars: mat3x4<f32>,
};

@group(0) @binding(0) var<uniform> air: Atmosphere;
// What the sun lights in the upper half, what the moon lights in the lower half.
@group(0) @binding(1) var sky_view: texture_2d<f32>;
@group(0) @binding(2) var sky_sampler: sampler;
// Smooth noise that repeats after `NOISE_CELLS` cells: what the clouds are made of.
@group(0) @binding(3) var cloud_noise_volume: texture_3d<f32>;
@group(0) @binding(4) var repeat_sampler: sampler;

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

// How much the eye brightens everything, adapted to the dark.
fn exposure() -> f32 {
    return air.cloud_light.w;
}

// The place of `look` in a half of the sky view, with its light towards `light`. Mirrors `sky_uv`
// in `src/sky.rs`.
fn sky_uv(look: vec3<f32>, light: vec3<f32>) -> vec2<f32> {
    let y = max(look.y, 0.0);
    let up = atan2(y, sqrt(max(1.0 - y * y, 0.0)));
    let flat = look.xz / max(length(look.xz), 1e-6);
    let light_flat = select(vec2<f32>(1.0, 0.0), light.xz / max(length(light.xz), 1e-6), length(light.xz) > 1e-6);
    let around = acos(clamp(dot(flat, light_flat), -1.0, 1.0));
    return vec2<f32>(around / 3.14159265, sqrt(up / 1.57079633));
}

// The sky in direction `look` as the eye sees it, without the sun, the moon, the stars and the
// clouds: the light of the sun and of the moon, each from its half of the sky view.
fn sky(look: vec3<f32>) -> vec3<f32> {
    // Kept off the edge between the halves.
    let rows = f32(textureDimensions(sky_view).y) * 0.5;
    let inside = vec2<f32>(0.0, 0.5 / rows);
    let sun = clamp(sky_uv(look, air.sun.xyz), inside, 1.0 - inside) * vec2<f32>(1.0, 0.5);
    let moon = clamp(sky_uv(look, air.moon.xyz), inside, 1.0 - inside) * vec2<f32>(1.0, 0.5) + vec2<f32>(0.0, 0.5);
    let light = textureSampleLevel(sky_view, sky_sampler, sun, 0.0).rgb + textureSampleLevel(sky_view, sky_sampler, moon, 0.0).rgb;
    return light * exposure();
}

// The colour of the haze along `look`: that of the sky, greyer and darker under a closed layer of
// clouds, which keeps the sunlight from the air below it. Mirrors `Atmosphere::horizon`.
fn haze(look: vec3<f32>) -> vec3<f32> {
    let clear = sky(look);
    let grey = vec3<f32>(dot(clear, vec3<f32>(0.2126, 0.7152, 0.0722)));
    return mix(clear, grey, air.clouds.w) * (1.0 - 0.8 * air.clouds.w);
}

// Integer PCG hash on the bits of `p`: no stripes far out, unlike `fract(sin(x) * k)`.
fn hash3(p: vec3<f32>) -> vec3<f32> {
    var v = bitcast<vec3<u32>>(p) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3<u32>(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3<f32>(v) / 4294967295.0;
}

// Smooth value noise from 0 to 1.
fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i).x, hash3(i + vec3<f32>(1.0, 0.0, 0.0)).x, u.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)).x, hash3(i + vec3<f32>(1.0, 1.0, 0.0)).x, u.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)).x, hash3(i + vec3<f32>(1.0, 0.0, 1.0)).x, u.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)).x, hash3(i + vec3<f32>(1.0, 1.0, 1.0)).x, u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// How bright stars and the Milky Way are against the glow of the night sky.
const STARS: f32 = 0.012;

// One layer of stars on the sky of the stars: each cell holds one star, kept inside it. `pixel`
// is the size of a pixel on the sky, in radians.
fn star_layer(on_sky: vec3<f32>, scale: f32, pixel: f32) -> vec3<f32> {
    let p = on_sky * scale;
    let cell = floor(p);
    let h = hash3(cell);
    if h.x > 0.35 {
        return vec3<f32>(0.0);
    }
    let star = cell + 0.25 + 0.5 * hash3(cell + 31.0);
    let dist = length(p - star) / scale;
    // Most stars are points; a few bright ones are a little larger.
    let size = pixel * (0.6 + 0.8 * h.y * h.y);
    let brightness = pow(h.y, 8.0) * 8.0 + 0.04;
    let colour = mix(vec3<f32>(0.65, 0.78, 1.0), vec3<f32>(1.0, 0.8, 0.6), h.z);
    return colour * brightness * exp(-dist * dist / (size * size));
}

// The stars and the Milky Way in direction `look`.
fn stars(look: vec3<f32>, pixel: f32) -> vec3<f32> {
    let on_sky = normalize((air.stars * look).xyz);
    var light = star_layer(on_sky, 60.0, pixel) + star_layer(on_sky, 140.0, pixel) * 0.3;
    let band = exp(-pow(dot(on_sky, normalize(vec3<f32>(0.4, 0.3, 0.86))), 2.0) * 25.0);
    let dust = smoothstep(0.35, 0.7, noise3(on_sky * 9.0) * 0.6 + noise3(on_sky * 23.0) * 0.4);
    let glow = band * (0.35 + 0.65 * noise3(on_sky * 5.0)) * (1.0 - dust * 0.8);
    light += vec3<f32>(0.55, 0.55, 0.7) * glow * 0.25;
    light += star_layer(on_sky, 300.0, pixel) * band * 0.4;
    return light * STARS * smoothstep(-0.02, 0.1, look.y);
}

// The moon's disc in direction `look`, lit on the side of the sun: its light, and how much of the
// sky it hides.
fn moon(look: vec3<f32>) -> vec4<f32> {
    let m = air.moon.xyz;
    let radius = sqrt(max(1.0 - air.moon.w * air.moon.w, 0.0));
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), m));
    let up = cross(m, right);
    let o = vec2<f32>(dot(look - m, right), dot(look - m, up)) / radius;
    let r2 = dot(o, o);
    if r2 >= 1.0 || dot(look, m) <= 0.0 {
        return vec4<f32>(0.0);
    }
    let n = right * o.x + up * o.y - m * sqrt(1.0 - r2);
    let lit = smoothstep(-0.05, 0.1, dot(n, air.sun.xyz));
    let maria = 0.75 + 0.25 * noise3(n * 4.0) - 0.15 * smoothstep(0.55, 0.7, noise3(n * 2.0 + 3.0));
    // Earthshine lights the dark side a little.
    let face = air.moon_face.rgb * maria * (lit + 0.03);
    let edge = smoothstep(1.0, 0.9, r2) * smoothstep(-0.01, 0.01, m.y);
    return vec4<f32>(face, edge);
}

// Cells along each edge of `cloud_noise_volume`: `NOISE_CELLS` in `src/render/atmosphere.rs`.
const NOISE_CELLS: f32 = 16.0;

// Smooth noise from 0 to 1 at `p`, in cells: `noise3`, looked up.
fn cloud_noise(p: vec3<f32>) -> f32 {
    return textureSampleLevel(cloud_noise_volume, repeat_sampler, p / NOISE_CELLS, 0.0).r;
}

// The cloud layer, in km.
const CLOUD_LOW: f32 = 1.5;
const CLOUD_HIGH: f32 = 4.0;
// The size of the clouds: noise per km.
const CLOUD_SCALE: f32 = 0.45;

// Where in the noise the clouds at `p` (km) are, carried by the wind.
fn cloud_place(p: vec3<f32>) -> vec3<f32> {
    return (p + vec3<f32>(air.clouds.y, 0.0, air.clouds.z)) * CLOUD_SCALE;
}

// How high in the cloud layer `y` (km) is, from 0 at its base to 1 at its top, shaped so that
// clouds are flat below and round above.
fn cloud_profile(y: f32) -> f32 {
    let h = (y - CLOUD_LOW) / (CLOUD_HIGH - CLOUD_LOW);
    return smoothstep(0.0, 0.2, h) * smoothstep(1.0, 0.5, h);
}

// The density of cloud at `p` (km), per km: billows, their edges eroded.
fn cloud_density(p: vec3<f32>) -> f32 {
    let cover = air.clouds.x;
    let profile = cloud_profile(p.y);
    let q = cloud_place(p);
    // The first octave alone tells clear air: even with the others at their most it stays
    // under the cover.
    // The octaves slide through each other as the clouds age, so that they form, merge and fade.
    let age = air.cloud_lamp.w;
    let first = cloud_noise(q + vec3<f32>(0.0, age, 0.0)) * 0.6;
    if (first + 0.4) * profile <= 1.0 - cover {
        return 0.0;
    }
    let base = first + cloud_noise(q * 2.1 + vec3<f32>(age * 1.6, -age, 0.0)) * 0.3 + cloud_noise(q * 4.3 + vec3<f32>(0.0, age * 2.3, age)) * 0.1;
    let shape = smoothstep(1.0 - cover, 1.0 - cover + 0.25, base * profile);
    if shape <= 0.0 {
        return 0.0;
    }
    if shape >= 0.97 {
        return shape * 4.0;
    }
    let erode = cloud_noise(q * 9.1 + vec3<f32>(age * 3.0, 0.0, -age * 2.0)) * 0.6 + cloud_noise(q * 19.0 + vec3<f32>(0.0, age * 4.0, 0.0)) * 0.4;
    return max(shape - erode * 0.35 * (1.0 - shape), 0.0) * 4.0;
}

// A cheaper, blurrier `cloud_density`, for light and shadow.
fn cloud_shade(p: vec3<f32>) -> f32 {
    let q = cloud_place(p);
    let age = air.cloud_lamp.w;
    let base = cloud_noise(q + vec3<f32>(0.0, age, 0.0)) * 0.65 + cloud_noise(q * 2.1 + vec3<f32>(age * 1.6, -age, 0.0)) * 0.35;
    let cover = air.clouds.x;
    return smoothstep(1.0 - cover, 1.0 - cover + 0.25, base * cloud_profile(p.y)) * 4.0;
}

// The radius of the planet, in km.
const PLANET: f32 = 6360.0;

// How far along a ray from `eye` km up, rising by `up` per km, the height `height` km is, on a
// round planet; 0 if the eye is above it.
fn to_layer(eye: f32, up: f32, height: f32) -> f32 {
    if eye >= height {
        return 0.0;
    }
    let b = (PLANET + eye) * up;
    // (PLANET + eye)² - (PLANET + height)², without losing its digits.
    let c = (eye - height) * (2.0 * PLANET + eye + height);
    return -b + sqrt(b * b - c);
}

// The place `offset` km from `eye`, with its height above the round planet in place of y.
fn on_layer(eye: vec3<f32>, offset: vec3<f32>) -> vec3<f32> {
    let p = eye + offset;
    let drop = dot(offset.xz, offset.xz) / (2.0 * PLANET);
    return vec3<f32>(p.x, p.y + drop, p.z);
}

// The clouds along a ray.
struct Cloud {
    // Their light.
    light: vec3<f32>,
    // How much of what lies behind them shows through.
    through: f32,
    // How much of them shows through the haze in front of them.
    shown: f32,
};

// The clouds along `look`. `start` varies the steps from pixel to pixel.
fn clouds(look: vec3<f32>, start: f32) -> Cloud {
    if air.clouds.x <= 0.0 || look.y <= -0.02 {
        return Cloud(vec3<f32>(0.0), 1.0, 0.0);
    }
    let eye = air.eye.xyz / 1000.0;
    // The layer curves with the planet, so that rays towards the horizon meet it too.
    let near = to_layer(eye.y, look.y, CLOUD_LOW);
    const STEPS: i32 = 64;
    // Steps no longer than the clouds are small, so that none show in slices; low rays end before
    // they leave the layer, where the haze hides the clouds anyway.
    let step = min((to_layer(eye.y, look.y, CLOUD_HIGH) - near) / f32(STEPS), 0.3);
    let far = near + step * f32(STEPS);
    let lamp = air.cloud_lamp.xyz;
    let towards = max(dot(look, lamp), 0.0);
    // Lit mostly from the front of the light, as water drops throw light forwards.
    let sun = air.cloud_light.rgb * 0.2 * (0.5 + 1.5 * pow(towards, 6.0));
    let sky = air.sky_light.rgb;
    var through = 1.0;
    var light = vec3<f32>(0.0);
    // Through clear air the march takes double strides; on meeting cloud it steps back and goes
    // on in single steps, so that tops do not come out sliced.
    var along = near + start * step;
    var striding = false;
    for (var i = 0; i < STEPS; i++) {
        if along > far {
            break;
        }
        let p = on_layer(eye, look * along);
        let d = cloud_density(p);
        if d > 0.001 && striding {
            along -= step;
            striding = false;
            continue;
        }
        striding = d <= 0.001;
        along += step * select(1.0, 2.0, striding);
        if d > 0.001 {
            // Three taps towards the light, spaced wider further out.
            var shade = 0.0;
            for (var j = 1; j <= 3; j++) {
                let reach = f32(j * j) * 0.16 + 0.19;
                shade += cloud_shade(p + lamp * reach) * (0.9 + 0.3 * f32(j - 1));
            }
            // Light scattered many times inside a cloud gets deeper than a straight ray would
            // (Hillaire, "Physically Based Sky, Atmosphere and Cloud Rendering in Frostbite",
            // 2016): it keeps the undersides of a closed layer grey, not black.
            let beer = max(exp(-shade * 0.9), 0.3 * exp(-shade * 0.2));
            let powder = 1.0 - exp(-d * 2.0);
            let height = clamp((p.y - CLOUD_LOW) / (CLOUD_HIGH - CLOUD_LOW), 0.0, 1.0);
            let lit = sun * beer * powder + sky * 0.5 * (0.4 + 0.6 * height);
            let absorb = exp(-d * step);
            light += through * (1.0 - absorb) * lit;
            through *= absorb;
            if through < 0.01 {
                break;
            }
        }
    }
    return Cloud(light, through, cloud_shown(look));
}

// The clouds at `ndc` along `look`, from their picture.
fn cloud_at(ndc: vec2<f32>, look: vec3<f32>) -> Cloud {
    if air.clouds.x <= 0.0 || look.y <= -0.02 {
        return Cloud(vec3<f32>(0.0), 1.0, 0.0);
    }
    let at = textureSampleLevel(cloud_picture, cloud_sampler, ndc * vec2<f32>(0.5, -0.5) + 0.5, 0.0);
    return Cloud(at.rgb, at.a, cloud_shown(look));
}

// How much of the clouds along `look` shows through the haze in front of them.
fn cloud_shown(look: vec3<f32>) -> f32 {
    return exp(-to_layer(air.eye.y / 1000.0, look.y, CLOUD_LOW) * 0.02);
}

// The clouds marched at half the resolution, for `fs_sky`: their light, and how much shows
// through them (`CloudPass` in `src/render/atmosphere/cloud_pass.rs`).
@fragment
fn fs_clouds(in: FullOut) -> @location(0) vec4<f32> {
    // Starts that differ from each pixel to the next, so that the smoothing of the upscale averages
    // the steps away.
    let cloud = clouds(look_at(in.ndc), pixel_noise(in.clip.xy));
    return vec4<f32>(cloud.light, cloud.through);
}

// The picture of `fs_clouds`, for the sky and the fog, after the scene and its depth in group 1
// of the fog.
@group(1) @binding(2) var cloud_picture: texture_2d<f32>;
@group(1) @binding(3) var cloud_sampler: sampler;

// How much the clouds shade `world` from the light of the scene, from 0 to 1.
fn cloud_shadow(world: vec3<f32>) -> f32 {
    let lamp = air.lamp.xyz;
    if air.clouds.x <= 0.0 || lamp.y <= 0.0 {
        return 0.0;
    }
    let p = world / 1000.0;
    var depth = 0.0;
    for (var i = 0; i < 4; i++) {
        let y = mix(CLOUD_LOW, CLOUD_HIGH, (f32(i) + 0.5) / 4.0);
        depth += cloud_shade(p + lamp * (y - p.y) / lamp.y);
    }
    let path = (CLOUD_HIGH - CLOUD_LOW) / max(lamp.y, 0.25);
    return 1.0 - exp(-depth / 4.0 * path * 0.6);
}

// Half the width of the map of `fs_cloud_shadow`, in km, and its texels along an edge. Mirrors
// `SHADOW_TEXELS` in `src/render/atmosphere/cloud_pass.rs`.
const SHADOW_REACH: f32 = 2.5;
const SHADOW_TEXELS: f32 = 512.0;

// Where the ray towards the lamp through `p` (km) meets the height 0, across x and z. All along
// that ray the clouds shade alike: `cloud_shadow` looks along it.
fn on_ground(p: vec3<f32>) -> vec2<f32> {
    let lamp = air.lamp.xyz;
    return p.xz - lamp.xz / max(lamp.y, 1e-3) * p.y;
}

// The middle of the map of `fs_cloud_shadow`, in km: under the eye along the lamp's ray, on a
// texel of its own, so that the map does not crawl as the eye moves.
fn shadow_middle() -> vec2<f32> {
    let texel = 2.0 * SHADOW_REACH / SHADOW_TEXELS;
    return floor(on_ground(air.eye.xyz / 1000.0) / texel) * texel;
}

// `cloud_shadow` around the eye, for the fog: x and z where the lamp's ray meets the height 0.
// The shadows of clouds are soft and wide, and a texel of 10 m costs a fraction of working
// them out for each pixel (`CloudPass` in `src/render/atmosphere/cloud_pass.rs`).
@fragment
fn fs_cloud_shadow(in: FullOut) -> @location(0) vec4<f32> {
    let at = shadow_middle() + vec2<f32>(in.ndc.x, -in.ndc.y) * SHADOW_REACH;
    return vec4<f32>(cloud_shadow(vec3<f32>(at.x, 0.0, at.y) * 1000.0), 0.0, 0.0, 1.0);
}

@fragment
fn fs_sky(in: FullOut) -> @location(0) vec4<f32> {
    let look = look_at(in.ndc);
    let pixel = length(dpdy(look));
    let color = sky(look) / exposure();
    // Stars fade as the day breaks.
    let night = 1.0 - smoothstep(-0.2, 0.05, air.sun.y);
    var behind = vec3<f32>(0.0);
    if night > 0.0 {
        behind = stars(look, pixel) * night * night;
    }
    let moon = moon(look);
    behind = mix(behind, moon.rgb, moon.a);
    // The sun's disc, with a soft rim; none below the horizon.
    let rim = smoothstep(air.sun.w - 0.00002, air.sun.w + 0.00002, dot(look, air.sun.xyz));
    behind += air.disc.rgb * rim;
    let cloud = cloud_at(in.ndc, look);
    // The haze has the colour of the sky; the sun, the moon and the stars stay behind the clouds
    // however far they are.
    let clouded = mix(haze(look) / exposure(), color * cloud.through + cloud.light, cloud.shown);
    let light = clouded + behind * cloud.through * step(0.0, look.y);
    return vec4<f32>(light * exposure(), 1.0);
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
// The ambient occlusion at half size, from `occlusion.wgsl`: how much sky is left, and the
// distance from the eye.
@group(1) @binding(4) var half_ao: texture_2d<f32>;
// x: how dark the most hidden places get, from 0 to 1; 0 for no occlusion.
@group(1) @binding(5) var<uniform> shade: vec4<f32>;
// The map of `fs_cloud_shadow`, sampled with `cloud_sampler`.
@group(1) @binding(6) var cloud_shadows: texture_2d<f32>;

// `cloud_shadow` from its map, or worked out where `world` is beyond it.
fn cloud_shadow_at(world: vec3<f32>) -> f32 {
    if air.clouds.x <= 0.0 || air.lamp.y <= 0.0 {
        return 0.0;
    }
    let uv = (on_ground(world / 1000.0) - shadow_middle()) / (2.0 * SHADOW_REACH) + 0.5;
    let edge = 0.5 / SHADOW_TEXELS;
    if any(uv < vec2<f32>(edge)) || any(uv > vec2<f32>(1.0 - edge)) {
        return cloud_shadow(world);
    }
    return textureSampleLevel(cloud_shadows, cloud_sampler, uv, 0.0).x;
}

// How much light the occlusion leaves the pixel `at`, `far` metres from the eye: the half-size map
// blurred where its distance is about the same, as `fs_apply` in `occlusion.wgsl` does.
fn occlusion_at(at: vec2<i32>, far: f32) -> f32 {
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
    return mix(1.0, left, shade.x);
}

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

// Interleaved gradient noise (Jimenez 2014): a different start for each pixel.
fn pixel_noise(at: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(at, vec2<f32>(0.06711056, 0.00583715))));
}

// How much of the way from the pixel at `ndc` towards the sun is open sky: the light that the air
// there scatters towards the eye, in shafts through gaps in the leaves (Mitchell, "Volumetric Light
// Scattering as a Post-Process", GPU Gems 3, 2007).
fn shafts(at: vec2<i32>, ndc: vec2<f32>) -> f32 {
    let sun = air.shafts.xy;
    let size = vec2<f32>(textureDimensions(depth));
    let start = pixel_noise(vec2<f32>(at));
    var open = 0.0;
    var weights = 0.0;
    const STEPS: i32 = 20;
    for (var i = 0; i < STEPS; i++) {
        let t = (f32(i) + start) / f32(STEPS);
        let p = mix(ndc, sun, t * 0.7);
        if abs(p.x) > 1.0 || abs(p.y) > 1.0 {
            break;
        }
        let texel = vec2<i32>((p * vec2<f32>(0.5, -0.5) + 0.5) * size);
        // Nearer gaps count more.
        let w = 1.0 - 0.6 * t;
        open += select(0.0, w, is_sky(textureLoad(depth, texel, 0).x));
        weights += w;
    }
    return select(0.0, open / weights, weights > 0.0);
}

@fragment
fn fs_fog(in: FullOut) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.clip.xy);
    var color = textureLoad(scene, at, 0);
    if shade.x > 0.0 {
        let d = textureLoad(depth, at, 0).x;
        let far = distance(unproject(in.ndc, d), air.eye.xyz);
        color = vec4<f32>(color.rgb * occlusion_at(at, far), color.a);
    }
    if air.disc.w < 0.5 {
        return color;
    }
    let amount = fog_at(at, in.ndc);
    let look = look_at(in.ndc);
    let d = textureLoad(depth, at, 0).x;
    if !is_sky(d) {
        // The clouds take away the light of the sun or the moon, not that of the sky.
        let shadow = cloud_shadow_at(unproject(in.ndc, d));
        color = vec4<f32>(color.rgb * (1.0 - shadow * air.lamp.w), color.a);
    }
    // Far away, things fade into the sky behind them. On the edge of the sky, where some of a
    // pixel is sky, that sky holds clouds.
    var behind = haze(look);
    if air.shafts.z > 0.0 && !is_sky(d) {
        // Mostly forwards, towards the lamp; the air scatters more where there is more of it.
        let towards = max(dot(look, air.shaft_lamp.xyz), 0.0);
        let open = shafts(at, in.ndc);
        let phase = 0.02 + pow(towards, 12.0);
        let air_between = 0.08 + amount;
        let light = air.shaft_light.rgb / 70.0 * air.shafts.z * phase * air_between * exposure();
        color = vec4<f32>(color.rgb + light * open, color.a);
        // The haze glows around the lamp with light that crowns and hills keep from the air
        // behind them: dark shafts in their shadow, bright ones through the gaps.
        behind *= 1.0 - air.shafts.z * pow(towards, 2.0) * (1.0 - open);
    }
    if is_sky(d) {
        let cloud = cloud_at(in.ndc, look);
        behind = mix(behind, sky(look) * cloud.through + cloud.light * exposure(), cloud.shown);
    }
    let fogged = mix(color.rgb, behind, amount);
    // By the moon the eye sees little colour: what is left has the moon's blue. Under a grey sky
    // colours are dull.
    let luminance = dot(fogged, vec3<f32>(0.2126, 0.7152, 0.0722));
    // In the dark the eye also tells bright from dim less well, so that pale flowers do not glow.
    let colorless = air.sky_light.w;
    // A brighter moon than the real one (`Daylight::moonlight`) moves that limit up with it.
    let seen = mix(luminance, luminance / (1.0 + 15.0 * luminance / air.moon_face.w), colorless);
    let dimmed = fogged * seen / max(luminance, 1e-5);
    let dull = mix(dimmed, vec3<f32>(seen), air.clouds.w * 0.35);
    let grey = seen * vec3<f32>(0.75, 0.9, 1.25);
    return vec4<f32>(mix(dull, grey, colorless * 0.8), color.a);
}
