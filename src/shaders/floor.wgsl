// The ground under the plants: seven floors, blended by the weights of each vertex. The toolkit's
// `MATERIAL_WGSL` and `hash.wgsl` come before this file.
//
// The weights of `Floor::ALL` are in `data.xyzw` and `uv.xy`; the seventh is what is left of 1.
// Colours are sRGB. Detail finer than a pixel fades to its mean, so the ground does not shimmer.

// What a floor looks like at a pixel.
struct Patch {
    // sRGB colour.
    color: vec3<f32>,
    // From 0 for low to 1 for high: it bumps the normal, and decides which floor shows where two
    // blend.
    height: f32,
};

// A random number from 0 to 1 for a cell of the plane.
fn cell_hash(c: vec2<f32>, salt: u32) -> f32 {
    let i = vec2<u32>(bitcast<u32>(i32(c.x)), bitcast<u32>(i32(c.y)));
    return unit(mix_key(mix_key(salt, i.x), i.y));
}

// The slope of `noise` at the corner `c` of a cell, and how far `f` lies from it.
fn ramp(c: vec2<f32>, f: vec2<f32>, salt: u32) -> f32 {
    let angle = cell_hash(c, salt) * 6.2831853;
    return dot(vec2<f32>(cos(angle), sin(angle)), f);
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

// The nearest of random points, one per unit cell of `p`: x is the distance to it, y the
// distance to the second nearest, z a random number of its cell.
fn cells(p: vec2<f32>, salt: u32) -> vec3<f32> {
    let c = floor(p);
    var near = vec3<f32>(9.0, 9.0, 0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let cell = c + vec2<f32>(f32(i), f32(j));
            let at = cell + vec2<f32>(cell_hash(cell, salt), cell_hash(cell, salt + 1u));
            let d = length(p - at);
            if d < near.x {
                near = vec3<f32>(d, near.x, cell_hash(cell, salt + 2u));
            } else if d < near.y {
                near.y = d;
            }
        }
    }
    return near;
}

// The leaf of the nearest cell to `p`, with one leaf per unit cell lying at a random angle: x is
// how far `p` is from its middle, 1 at its edge; y how far from its midrib, 1 at its edge; z a
// random number of the leaf.
fn leaves(p: vec2<f32>, salt: u32) -> vec3<f32> {
    let c = floor(p);
    var best = vec3<f32>(9.0, 9.0, 0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let cell = c + vec2<f32>(f32(i), f32(j));
            let at = cell + vec2<f32>(cell_hash(cell, salt), cell_hash(cell, salt + 1u));
            let random = cell_hash(cell, salt + 2u);
            let angle = random * 31.4;
            let along = vec2<f32>(cos(angle), sin(angle));
            let d = p - at;
            let size = mix(0.6, 0.95, fract(random * 7.0));
            let local = vec2<f32>(dot(d, along), dot(d, vec2<f32>(-along.y, along.x))) / size;
            // Pointed at both ends: narrower towards the tips.
            let half_width = 0.45 * (1.0 - local.x * local.x);
            let reach = max(abs(local.x), abs(local.y) / max(half_width, 0.05) * 0.999);
            if reach < best.x {
                best = vec3<f32>(reach, abs(local.y) / max(half_width, 0.05), random);
            }
        }
    }
    return best;
}

// How much of a detail of `size` metres shows at a pixel `width` metres wide.
fn shows(size: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(0.25, 0.8, width / size);
}

// Moss that grows over the floor in patches a few metres across, more of it where `damp` is high:
// the share of it at `p`, and its colour.
fn moss_patches(p: vec2<f32>, width: f32, damp: f32) -> vec4<f32> {
    let patches = fbm(p * 0.45, width * 0.45, 3, 81u);
    // Ragged edges: finer noise eats into each patch.
    let ragged = patches + (fbm(p * 2.2, width * 2.2, 3, 83u) - 0.5) * 0.35;
    let share = smoothstep(0.58 - 0.2 * damp, 0.78 - 0.2 * damp, ragged);
    let tufts = fbm(p * 7.0, width * 7.0, 3, 82u);
    let color = mix(vec3<f32>(0.11, 0.16, 0.05), vec3<f32>(0.27, 0.34, 0.10), tufts);
    return vec4<f32>(color, share);
}

// Fallen leaves in dark browns, some ochre, a little dull red and grey where they rot, on dark
// humus, with twigs and patches of moss.
fn litter(p: vec2<f32>, width: f32) -> Patch {
    let earth = vec3<f32>(0.12, 0.09, 0.065);
    let leaf_mean = vec3<f32>(0.25, 0.18, 0.11);
    let near = leaves(p / 0.09, 11u);
    let tone = near.z;
    // Most leaves are old and dark; fresh ochre ones are few.
    var leaf = mix(vec3<f32>(0.20, 0.14, 0.085), vec3<f32>(0.30, 0.21, 0.12), smoothstep(0.1, 0.7, tone));
    leaf = mix(leaf, vec3<f32>(0.40, 0.30, 0.15), smoothstep(0.82, 0.9, tone));
    leaf = mix(leaf, vec3<f32>(0.32, 0.14, 0.08), smoothstep(0.93, 0.97, tone));
    // Rotting leaves turn grey.
    leaf = mix(leaf, vec3<f32>(0.19, 0.17, 0.14), smoothstep(0.75, 0.9, fract(tone * 13.0)) * 0.7);
    // Some places have more leaves than others.
    let cover = fbm(p * 0.8, width * 0.8, 2, 16u);
    let is_leaf = smoothstep(1.0, 0.9, near.x) * step(mix(0.25, 0.0, cover), tone);
    let edge = smoothstep(1.0, 0.7, near.x);
    let rib = smoothstep(0.08, 0.0, near.y) * 0.25;
    var color = mix(earth, leaf * mix(0.7, 1.0, edge) * (1.0 - rib), is_leaf);
    var height = 0.25 + 0.6 * is_leaf * edge;

    // Twigs: thin dark lines.
    let bent = p + vec2<f32>(noise(p * 0.7, 12u), noise(p * 0.7, 13u)) * 2.0;
    let twig = smoothstep(0.035, 0.0, abs(noise(bent * vec2<f32>(0.6, 7.0), 14u) - 0.5)) * step(0.62, noise(p * 0.4, 15u));
    color = mix(color, vec3<f32>(0.20, 0.16, 0.11), twig);
    height = max(height, twig);

    let near_share = shows(0.11, width);
    let mean = mix(earth, leaf_mean, 0.85);
    color = mix(mean, color, near_share) * mix(0.75, 1.1, cover);
    height = mix(0.5, height, near_share);
    let moss = moss_patches(p, width, 1.0 - cover);
    return Patch(mix(color, moss.rgb, moss.a * 0.85), mix(height, 0.6, moss.a));
}

// Reddish brown needles lying in all directions, darker where the ground is damp, with moss.
fn needles(p: vec2<f32>, width: f32) -> Patch {
    let base = vec3<f32>(0.21, 0.13, 0.08);
    let angle = noise(p * 1.3, 21u) * 6.2832;
    let r = vec2<f32>(cos(angle), sin(angle));
    let q = vec2<f32>(dot(p, r), dot(p, vec2<f32>(-r.y, r.x)));
    let streak = noise(q * vec2<f32>(4.0, 90.0), 22u);
    let near_share = shows(0.02, width);
    let line = mix(0.5, streak, near_share);
    let patches = fbm(p * 0.5, width * 0.5, 3, 23u);
    var color = base * mix(0.7, 1.2, line) * mix(0.6, 1.2, patches);
    color = mix(color, vec3<f32>(0.34, 0.24, 0.14), smoothstep(0.72, 0.9, line) * 0.5);
    let moss = moss_patches(p, width, 1.0 - patches);
    return Patch(mix(color, moss.rgb, moss.a), mix(line * 0.7 + patches * 0.3, 0.6, moss.a));
}

// Green-brown earth under grass: roots and old blades, bare here and there, with a few stones.
fn soil(p: vec2<f32>, width: f32) -> Patch {
    let earth = fbm(p * 3.0, width * 3.0, 4, 31u);
    let roots = mix(vec3<f32>(0.25, 0.27, 0.12), vec3<f32>(0.42, 0.43, 0.19), earth);
    let bare = smoothstep(0.55, 0.8, fbm(p * 0.35, width * 0.35, 3, 32u));
    var color = mix(roots, vec3<f32>(0.33, 0.25, 0.15) * mix(0.8, 1.1, earth), bare * 0.8);
    let stone = cells(p / 0.4, 33u);
    let is_stone = smoothstep(0.16, 0.1, stone.x) * step(0.9, stone.z) * shows(0.06, width);
    color = mix(color, vec3<f32>(0.47, 0.45, 0.41) * mix(0.8, 1.1, stone.z), is_stone);
    return Patch(color, earth * 0.6 + is_stone * 0.5);
}

// Dark wet earth with flat puddles that mirror the sky a little.
fn mud(p: vec2<f32>, width: f32) -> Patch {
    let earth = fbm(p * 1.5, width * 1.5, 4, 41u);
    var color = mix(vec3<f32>(0.14, 0.11, 0.08), vec3<f32>(0.25, 0.20, 0.13), earth);
    let wet = fbm(p * 0.25, width * 0.25, 3, 42u);
    let puddle = smoothstep(0.56, 0.6, wet);
    color = mix(color, vec3<f32>(0.20, 0.22, 0.22), puddle);
    return Patch(color, mix(earth * 0.8, 0.05, puddle));
}

// Pale sand in soft ripples across the wind.
fn sand(p: vec2<f32>, width: f32) -> Patch {
    let warp = fbm(p * 0.25, width * 0.25, 3, 51u) * 1.2;
    let turn = (noise(p * 0.01, 53u) - 0.5) * 1.2;
    let across = vec2<f32>(cos(0.6 + turn), sin(0.6 + turn));
    let wave = sin(dot(p, across) * 11.0 + warp) * 0.5 + 0.5;
    let calm = smoothstep(0.3, 0.7, noise(p * 0.15, 54u));
    // Ripples 0.57 m apart, gone before a pixel spans a quarter of that: finer, they beat.
    let ripples = mix(0.5, wave, shows(0.18, width) * calm);
    let grain = fbm(p * 7.0, width * 7.0, 3, 52u);
    let color = vec3<f32>(0.70, 0.62, 0.45) * mix(0.96, 1.03, ripples) * mix(0.94, 1.04, grain);
    return Patch(color, ripples * 0.5 + grain * 0.3 + 0.1);
}

// A soft green cushion with light tips and dark gaps.
fn moss(p: vec2<f32>, width: f32) -> Patch {
    let tufts = fbm(p * 9.0, width * 9.0, 4, 61u);
    let patches = fbm(p * 0.5, width * 0.5, 3, 62u);
    var color = mix(vec3<f32>(0.10, 0.17, 0.05), vec3<f32>(0.33, 0.45, 0.13), tufts);
    color = mix(color, vec3<f32>(0.42, 0.44, 0.14), smoothstep(0.55, 0.8, patches) * 0.5);
    return Patch(color, tufts);
}

// Chips of bark in reddish browns with dark gaps between them.
fn mulch(p: vec2<f32>, width: f32) -> Patch {
    let near = cells(p * vec2<f32>(9.0, 14.0), 71u);
    let gap = smoothstep(0.0, 0.18, near.y - near.x);
    let chip = mix(vec3<f32>(0.30, 0.17, 0.10), vec3<f32>(0.50, 0.31, 0.18), near.z);
    let near_share = shows(0.08, width);
    let color = mix(vec3<f32>(0.33, 0.20, 0.12), chip * mix(0.35, 1.0, gap), near_share);
    return Patch(color, mix(0.5, gap * (0.5 + 0.5 * near.z), near_share));
}

// A lawn of the linear colour `grass` seen from too far for its blades: tufts with the `ground`
// between them where they are thin, lush and sparse stretches, and wide drier ones.
fn far_lawn(p: vec2<f32>, width: f32, grass: vec3<f32>, ground: vec3<f32>) -> vec3<f32> {
    let tufts = fbm(p * 2.5, width * 2.5, 3, 91u);
    let stretches = fbm(p * 0.18, width * 0.18, 3, 92u);
    let dry = smoothstep(0.55, 0.8, fbm(p * 0.05 + 3.1, width * 0.05, 2, 93u));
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
fn floor_patch(i: i32, p: vec2<f32>, width: f32) -> Patch {
    switch i {
        case 0: { return litter(p, width); }
        case 1: { return needles(p, width); }
        case 2: { return soil(p, width); }
        case 3: { return mud(p, width); }
        case 4: { return sand(p, width); }
        case 5: { return moss(p, width); }
        default: { return mulch(p, width); }
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Browsers want derivatives outside of all branches.
    let width = length(fwidth(in.world));
    let dx = dpdx(in.world);
    let dy = dpdy(in.world);
    let p = in.world.xz;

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
            let look = floor_patch(i, p, width);
            let weight = pow(share, 1.5) * (look.height + jitter + 0.2);
            color += look.color * weight;
            height += look.height * weight;
            total += weight;
        }
    }
    color /= max(total, 1e-4);
    height /= max(total, 1e-4);
    // Broad light and dark stretches, so that wide areas do not look flat.
    color *= mix(0.85, 1.1, noise(p * 0.02, 2u));

    // Bumps from how the height changes over the screen.
    var n = normalize(in.normal);
    let a = cross(dy, n);
    let b = cross(n, dx);
    let det = dot(dx, a);
    let slope = (a * dpdx(height) + b * dpdy(height)) * sign(det) / max(abs(det), 1e-9);
    n = normalize(n - slope * 0.02 / (1.0 + length(slope) * 0.02));

    var linear = srgb_to_linear(color) * (0.75 + 0.25 * height);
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
    let lawn = far_lawn(p, width, in.color.rgb * mix(0.85, 1.1, noise(p * 0.02, 2u)), linear);
    linear = mix(linear, lawn, grassy);
    let light = scene_light(in.world, n) - scene.ambient.rgb + canopy_ambient(n, open);
    return vec4<f32>(scene_fog(in.world, linear * light), 1.0);
}
