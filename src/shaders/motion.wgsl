// Motion vectors for DLSS: for each pixel, how many pixels it has to go to where its place was on
// the frame before, with the jitter of both frames taken out. They follow the camera only: what
// moves by itself, such as leaves in the wind, gets the motion of the place behind it.

struct Motion {
    // Clip space of this frame to clip space of the frame before, both as drawn, with jitter.
    to_before: mat4x4<f32>,
    // Width and height of the scene in pixels.
    size: vec4<f32>,
    // How far the jitter moved the picture, in pixels: xy on this frame, zw on the one before.
    shift: vec4<f32>,
}

@group(0) @binding(0) var<uniform> motion: Motion;
@group(0) @binding(1) var depth: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_motion(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let d = textureLoad(depth, vec2<i32>(at.xy), 0).x;
    let uv = at.xy / motion.size.xy;
    let before = motion.to_before * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    // Behind the camera of the frame before: no motion is better than a wild one.
    if before.w <= 1e-6 {
        return vec4<f32>(0.0);
    }
    let ndc = before.xy / before.w;
    let then = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * motion.size.xy;
    return vec4<f32>((then - motion.shift.zw) - (at.xy - motion.shift.xy), 0.0, 0.0);
}
