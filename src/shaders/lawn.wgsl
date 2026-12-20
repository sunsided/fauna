// Where grass grows: the blades of `grass.wgsl` and the far lawn of `floor.wgsl` both follow it, so
// that the ground stays bare where the blades leave gaps. `hash.wgsl` comes before this file.

// How densely grass grows at `at`, from 0 to 1, where crowns leave `open` of the sky: in patches
// that crowd together, as strongly as the grass `clumping`; in the shade, in fewer patches with bare
// ground between them.
fn lawn_growth(at: vec2<f32>, open: f32, clumping: f32) -> f32 {
    // The same field for every lawn.
    let key = 0x6a55u;
    let n = 0.65 * noise2(key, at / 3.5) + 0.35 * noise2(mix_key(key, 1u), at / 1.2);
    let shade = 1.0 - smoothstep(0.25, 0.85, open);
    let edge = 0.4 + 0.25 * shade;
    return mix(1.0, smoothstep(edge, edge + 0.2, n), max(clumping, shade));
}
