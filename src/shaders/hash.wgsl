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
