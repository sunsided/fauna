// Earth and stone. params.x is 1 for the ground, and 2 for that of the landscape.

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// Noise without the octaves that are too fine for the size of a pixel, `width`.
fn fbm(p: vec3<f32>, width: f32) -> f32 {
    var sum = 0.0;
    var gain = 0.5;
    var q = p;
    var w = width;
    for (var i = 0; i < 6; i++) {
        sum += gain * mix(noise3(q), 0.5, smoothstep(0.3, 1.0, w));
        gain *= 0.5;
        q = q * 2.03 + vec3<f32>(17.3, 9.1, 4.7);
        w *= 2.03;
    }
    return sum;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let width = length(fwidth(in.world));
    let is_ground = in.params.x > 0.5;
    let scale = select(9.0, 5.0, is_ground);
    let p = in.world * scale;
    let height = fbm(p, width * scale);
    let patches = fbm(in.world * select(2.5, 0.45, is_ground) + 40.0, width);

    // Bumps from how the height changes over the screen.
    let dx = dpdx(in.world);
    let dy = dpdy(in.world);
    var n = normalize(in.normal);
    let a = cross(dy, n);
    let b = cross(n, dx);
    let det = dot(dx, a);
    let slope = (a * dpdx(height) + b * dpdy(height)) * sign(det) / max(abs(det), 1e-9);
    let strength = select(0.030, 0.045, is_ground);
    n = normalize(n - slope * strength / (1.0 + length(slope) * strength));

    var color = in.color.rgb * (0.45 + 1.1 * height);
    if in.params.x > 1.5 {
        // Bare earth shows here and there.
        let earth = vec3<f32>(0.10, 0.075, 0.045);
        let bare = smoothstep(0.52, 0.66, patches) * 0.5 + smoothstep(0.80, 0.65, n.y) * 0.5;
        color = mix(in.color.rgb * 0.8, earth, bare) * (0.5 + height);
    } else if is_ground {
        let green = vec3<f32>(0.075, 0.105, 0.030) * (0.5 + height);
        color = mix(color, green, smoothstep(0.42, 0.58, patches + 0.25 * (height - 0.5)));
    } else {
        // Lichen.
        let lichen = smoothstep(0.60, 0.70, patches + 0.3 * (height - 0.5));
        color = mix(color, vec3<f32>(0.30, 0.31, 0.22), lichen * 0.5);
    }
    // Rough, not metal: a faint sheen where the sun grazes the stones, none on earth.
    let roughness = select(0.75 + 0.2 * height, 0.95, is_ground);
    return vec4<f32>(scene_fog(in.world, scene_pbr(in.world, n, color, 0.0, roughness, 1.0)), 1.0);
}
