// The ground under the plants: seven floors, blended by the weights of each vertex. The toolkit's
// `MATERIAL_WGSL` and `hash.wgsl` come before this file.
//
// The weights of `Floor::ALL` are in `data.xyzw` and `uv.xy`; the seventh is what is left of 1.
// Each floor is a photo, the layer of `material_texture_0` of its own number (sRGB colour, height
// in alpha; see `FLOORS` in `src/render/photo.rs`), varied over metres by painted noise so that
// it does not repeat to the eye.

// The layers of the photos.
const LITTER: i32 = 0;
const NEEDLES: i32 = 1;
const SOIL: i32 = 2;
const MUD: i32 = 3;
const SAND: i32 = 4;
const MOSS: i32 = 5;
const MULCH: i32 = 6;

// What a floor looks like at a pixel.
struct Patch {
    // Linear colour.
    color: vec3<f32>,
    // From 0 for low to 1 for high: it bumps the normal, and decides which floor shows where two
    // blend.
    height: f32,
};

// The slope of `noise` at the corner `c` of a cell, and how far `f` lies from it. One hash of the
// corner gives the direction of the slope, its halves as x and y: no sine and cosine.
fn ramp(c: vec2<f32>, f: vec2<f32>, salt: u32) -> f32 {
    let i = vec2<u32>(bitcast<u32>(i32(c.x)), bitcast<u32>(i32(c.y)));
    let h = pcg(i.x * 0x8da6b343u + i.y * 0xd8163841u + salt * 0xcb1ab31fu);
    let g = vec2<f32>(f32(h & 0xffffu), f32(h >> 16u)) / 32767.5 - 1.0;
    return dot(g * inverseSqrt(max(dot(g, g), 1e-6)), f);
}

// Smooth noise from about 0 to 1 with features about one unit of `p` wide. Gradient noise (Perlin,
// "Improving Noise", 2002): random values per corner would line up with the grid, and patches cut
// out of them would look square.
fn noise(p: vec2<f32>, salt: u32) -> f32 {
    let c = floor(p);
    let f = p - c;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = ramp(c, f, salt);
    let b = ramp(c + vec2<f32>(1.0, 0.0), f - vec2<f32>(1.0, 0.0), salt);
    let d = ramp(c + vec2<f32>(0.0, 1.0), f - vec2<f32>(0.0, 1.0), salt);
    let e = ramp(c + vec2<f32>(1.0, 1.0), f - vec2<f32>(1.0, 1.0), salt);
    return clamp(0.5 + 0.9 * mix(mix(a, b, u.x), mix(d, e, u.x), u.y), 0.0, 1.0);
}

// Noise in `octaves` octaves, without those finer than `width`, a pixel in units of `p`.
fn fbm(p: vec2<f32>, width: f32, octaves: i32, salt: u32) -> f32 {
    var sum = 0.0;
    var gain = 0.5;
    var q = p;
    var w = width;
    for (var i = 0; i < octaves; i++) {
        if w >= 1.0 {
            // This octave and all finer ones are flat: their sum is known.
            sum += gain * (1.0 - exp2(f32(i - octaves)));
            break;
        }
        sum += gain * mix(noise(q, salt + u32(i)), 0.5, smoothstep(0.3, 1.0, w));
        gain *= 0.5;
        // Turned by 37° each time, so that the octaves do not share a grid.
        q = mat2x2<f32>(0.8, 0.6, -0.6, 0.8) * q * 2.03 + vec2<f32>(17.3, 9.1);
        w *= 2.03;
    }
    return sum / (1.0 - exp2(f32(-octaves)));
}

// How the place on the ground changes over a pixel: its x and z along the screen's x, then y.
struct Steps {
    x: vec2<f32>,
    y: vec2<f32>,
};

// Photo `layer` at `p`, a copy every `size` metres, turned by `turn` radians: linear colour, height
// in alpha. Floors are picked in branches, so the level of detail comes from the steps of the
// pixel; an explicit level is much cheaper than explicit gradients, though not anisotropic.
fn photo(layer: i32, p: vec2<f32>, steps: Steps, size: f32, turn: f32) -> vec4<f32> {
    let r = mat2x2<f32>(cos(turn), sin(turn), -sin(turn), cos(turn)) * (1.0 / size);
    let texels = f32(textureDimensions(material_texture_0).x) / size;
    // Between the long and the short side of the pixel's footprint on the ground.
    let footprint = sqrt(length(steps.x) * length(steps.y)) * texels;
    let level = max(log2(max(footprint, 1e-6)), 0.0);
    return textureSampleLevel(material_texture_0, material_sampler, r * p, layer, level);
}

// Patches of about `1 / scale` metres in two octaves, from `material_texture_1`'s alpha
// (`noise_texture` in `src/render/floor.rs`): one look-up in place of `fbm`. `salt` moves them, so
// that each floor has its own. Floors are picked in branches, so the level of detail comes from
// the steps of the pixel, as in `photo`.
fn floor_noise(p: vec2<f32>, steps: Steps, scale: f32, salt: f32) -> f32 {
    // The lattice has 32 cells along the texture.
    let per_texture = scale / 32.0;
    let texels = f32(textureDimensions(material_texture_1).x) * per_texture;
    let footprint = sqrt(length(steps.x) * length(steps.y)) * texels;
    let level = max(log2(max(footprint, 1e-6)), 0.0);
    let offset = fract(vec2<f32>(0.6180339, 0.7548776) * salt);
    return textureSampleLevel(material_texture_1, material_sampler, p * per_texture + offset, 0, level).w;
}

// Moss that grows over the floor in patches a few metres across, more of it where `damp` is high:
// the share of it at `p`, and its linear colour.
fn moss_patches(p: vec2<f32>, steps: Steps, width: f32, damp: f32) -> vec4<f32> {
    let patches = floor_noise(p, steps, 0.45, 81.0);
    // Ragged edges: finer noise eats into each patch.
    let ragged = patches + (floor_noise(p, steps, 2.2, 83.0) - 0.5) * 0.3;
    let share = smoothstep(0.58 - 0.2 * damp, 0.78 - 0.2 * damp, ragged);
    return vec4<f32>(photo(MOSS, p, steps, 1.3, 0.7).rgb * 0.8, share);
}

// Fallen leaves, more in some places than in others, with moss.
fn litter(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let leaves = photo(LITTER, p, steps, 2.2, 0.0);
    let cover = floor_noise(p, steps, 0.8, 16.0);
    // Where fewer leaves lie, the humus shows darker.
    let color = leaves.rgb * mix(0.65, 1.1, cover);
    let moss = moss_patches(p, steps, width, 1.0 - cover);
    return Patch(mix(color, moss.rgb, moss.a * 0.85), mix(leaves.a, 0.6, moss.a));
}

// Needles and a few leaves, darker where the ground is damp, with moss.
fn needles(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let needles = photo(NEEDLES, p, steps, 1.8, 0.0);
    let patches = floor_noise(p, steps, 0.5, 23.0);
    let color = needles.rgb * mix(0.65, 1.1, patches);
    let moss = moss_patches(p, steps, width, 1.0 - patches);
    return Patch(mix(color, moss.rgb, moss.a), mix(needles.a, 0.6, moss.a));
}

// Earth under grass, with old blades, barer here and there.
fn soil(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let earth = photo(SOIL, p, steps, 2.0, 0.0);
    let bare = smoothstep(0.55, 0.8, floor_noise(p, steps, 0.35, 32.0));
    return Patch(earth.rgb * mix(1.0, 0.8, bare), earth.a);
}

// Dark wet earth with flat puddles that mirror the sky a little.
fn mud(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let earth = photo(MUD, p, steps, 1.8, 0.0);
    let wet = floor_noise(p, steps, 0.25, 42.0);
    let puddle = smoothstep(0.56, 0.6, wet);
    return Patch(mix(earth.rgb, vec3<f32>(0.033, 0.040, 0.040), puddle), mix(earth.a, 0.05, puddle));
}

// Pale sand, lighter and darker over metres.
fn sand(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let sand = photo(SAND, p, steps, 4.0, 0.0);
    let drift = noise(p * 0.15, 54u);
    return Patch(sand.rgb * mix(0.9, 1.08, drift), sand.a);
}

// A soft green cushion, lighter where it is dry.
fn moss(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let moss = photo(MOSS, p, steps, 1.5, 0.0);
    let patches = floor_noise(p, steps, 0.5, 62.0);
    let color = mix(moss.rgb, moss.rgb * vec3<f32>(1.3, 1.2, 0.7), smoothstep(0.55, 0.8, patches) * 0.5);
    return Patch(color, moss.a);
}

// Chips of bark, darker in some places than in others.
fn mulch(p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    let chips = photo(MULCH, p, steps, 1.2, 0.0);
    let patches = floor_noise(p, steps, 0.5, 72.0);
    return Patch(chips.rgb * mix(0.8, 1.1, patches), chips.a);
}

// Slow noise that tiles, from `material_texture_1` (`noise_texture` in `src/render/floor.rs`):
// stretches of a few tens of metres in x, wider ones in y, and broad light and dark in z. Each is
// one look-up, not some octaves of `noise`.
fn far_noise(p: vec2<f32>) -> vec3<f32> {
    // The lattice cells of each channel along the texture, by the size of their features.
    let stretches = textureSample(material_texture_1, material_sampler, p * (0.18 / 8.0), 0).x;
    let dry = textureSample(material_texture_1, material_sampler, p * (0.05 / 4.0) + 0.31, 0).y;
    let broad = textureSample(material_texture_1, material_sampler, p * (0.02 / 4.0) + 0.57, 0).z;
    return vec3<f32>(stretches, dry, broad);
}

// A lawn of the linear colour `grass` seen from too far for its blades: tufts with the `ground`
// between them where they are thin, lush and sparse stretches, and wide drier ones, as `slow`
// from `far_noise` has them.
fn far_lawn(p: vec2<f32>, width: f32, slow: vec3<f32>, grass: vec3<f32>, ground: vec3<f32>) -> vec3<f32> {
    let tufts = fbm(p * 2.5, width * 2.5, 3, 91u);
    let stretches = slow.x;
    let dry = smoothstep(0.55, 0.8, slow.y);
    // Blades seen from afar shade each other.
    var color = grass * 0.8 * mix(0.6, 1.15, stretches) * mix(0.8, 1.1, tufts);
    color = mix(color, grass * vec3<f32>(1.3, 1.12, 0.55), dry * 0.45);
    // Where the grass is thin, the ground shows between its tufts, in their shade.
    let thin = smoothstep(0.62, 0.3, stretches);
    let gap = mix(0.25, 1.0, smoothstep(0.55, 0.35, tufts)) * thin;
    return mix(color, ground * 0.75, gap * 0.85);
}

// How much of the ground the blades of a grass that vanishes at `reach` metres leave to `far_lawn`
// at `distance`: none where all are drawn, all where none are. Mirrors `reach` and `kept` in
// `src/render/grass.rs`; drawn blades get wider as they thin, by the square root of their share.
fn lawn_share(distance: f32, reach: f32) -> f32 {
    let height = max(reach - 60.0, 0.0) / 190.0;
    let thin = min((2.5 + height * 4.5) / max(distance, 1e-3), 1.0);
    let kept = thin * sqrt(thin) * (1.0 - smoothstep(0.7, 1.0, distance / reach));
    return 1.0 - sqrt(kept);
}

// Floor number `i` of `Floor::ALL`.
fn floor_patch(i: i32, p: vec2<f32>, steps: Steps, width: f32) -> Patch {
    switch i {
        case 0: { return litter(p, steps, width); }
        case 1: { return needles(p, steps, width); }
        case 2: { return soil(p, steps, width); }
        case 3: { return mud(p, steps, width); }
        case 4: { return sand(p, steps, width); }
        case 5: { return moss(p, steps, width); }
        default: { return mulch(p, steps, width); }
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Browsers want derivatives outside of all branches.
    let width = length(fwidth(in.world));
    let dx = dpdx(in.world);
    let dy = dpdy(in.world);
    let p = in.world.xz;
    let steps = Steps(dx.xz, dy.xz);

    var given = array<f32, 7>(
        in.data.x, in.data.y, in.data.z, in.data.w, in.uv.x, in.uv.y,
        1.0 - in.data.x - in.data.y - in.data.z - in.data.w - in.uv.x - in.uv.y,
    );
    // Where two floors meet, the higher one shows: leaves lie on the mud, not beside it.
    let jitter = noise(p * 0.9, 1u) * 0.6;
    var color = vec3<f32>(0.0);
    var height = 0.0;
    var total = 0.0;
    for (var i = 0; i < 7; i++) {
        let share = given[i];
        if share > 0.01 {
            let look = floor_patch(i, p, steps, width);
            let weight = pow(share, 1.5) * (look.height + jitter + 0.2);
            color += look.color * weight;
            height += look.height * weight;
            total += weight;
        }
    }
    color /= max(total, 1e-4);
    height /= max(total, 1e-4);
    // Broad light and dark stretches, so that wide areas do not look flat.
    let slow = far_noise(p);
    let broad = mix(0.85, 1.1, slow.z);
    color *= broad;

    // Bumps from how the height changes over the screen.
    var n = normalize(in.normal);
    let a = cross(dy, n);
    let b = cross(n, dx);
    let det = dot(dx, a);
    let slope = (a * dpdx(height) + b * dpdy(height)) * sign(det) / max(abs(det), 1e-9);
    n = normalize(n - slope * 0.02 / (1.0 + length(slope) * 0.02));

    var linear = color * (0.75 + 0.25 * height);
    // The sky light of the toolkit, under the crowns of the plants (`Plants::canopy`).
    let c = textureSampleLevel(mesh_texture, mesh_sampler, canopy_uv(in.world), 0.0);
    let open = canopy_open(c, in.world);
    // As the blades of the grass thin out, the ground takes on their look; `in.color.a` is the
    // distance at which the last vanish, 0 for no grass. In the shade, the ground stays bare where
    // the blades leave it bare; `far_lawn` makes its own gaps in the open.
    let reach = in.color.a;
    let far = distance(in.world, scene.eye_time.xyz);
    let grows = lawn_growth(in.world.xz, open, 0.0);
    let grassy = select(0.0, lawn_share(far, reach), reach > 0.0) * grows;
    let lawn = far_lawn(p, width, slow, in.color.rgb * broad, linear);
    linear = mix(linear, lawn, grassy);
    // The sun, as the toolkit's `scene_light` gives it less its ambient: fauna lights with no
    // lamps, probes or the toolkit's occlusion, which `scene_light` would look up at every pixel.
    let l = scene.dir_direction.xyz;
    let facing = dot(n, l);
    var sun = vec3<f32>(0.0);
    if facing > 0.0 {
        sun = scene.dir_color.rgb * facing * scene_dir_lit(in.world, n);
    }
    let light = sun + canopy_ambient(n, open);
    return vec4<f32>(scene_fog(in.world, linear * light), 1.0);
}
