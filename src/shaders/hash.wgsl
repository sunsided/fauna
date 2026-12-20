// The hash of `src/seed.rs`: keep both in step. A test compares them.

// The PCG output permutation (Jarzynski and Olano, JCGT 2020).
fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// Mixes `value` into `key`.
fn mix_key(key: u32, value: u32) -> u32 {
    return pcg(key + pcg(value));
}

// A hash as a number from 0 up to, not including, 1.
fn unit(hash: u32) -> f32 {
    return f32(hash >> 8u) / 16777216.0;
}

// The bits of `v` for a key, with -0 as 0: `Key::noise2` hashes them the same way.
fn float_key(v: f32) -> u32 {
    return select(bitcast<u32>(v), 0u, v == 0.0);
}

// Smooth noise from 0 to 1 on a plane, with blobs of the size 1: `Key::noise2` of `key`.
fn noise2(key: u32, p: vec2<f32>) -> f32 {
    let cell = floor(p);
    var t = p - cell;
    t = t * t * (3.0 - 2.0 * t);
    // `Purpose::Chance`.
    let chance = 0x80000009u;
    let low = mix_key(key, float_key(cell.y));
    let high = mix_key(key, float_key(cell.y + 1.0));
    let a = unit(mix_key(mix_key(low, float_key(cell.x)), chance));
    let b = unit(mix_key(mix_key(low, float_key(cell.x + 1.0)), chance));
    let c = unit(mix_key(mix_key(high, float_key(cell.x)), chance));
    let d = unit(mix_key(mix_key(high, float_key(cell.x + 1.0)), chance));
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}
