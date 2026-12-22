// The grade as an effect of its own; the look is in `grade_look.wgsl`, which comes first.

@group(0) @binding(0) var<uniform> look: Look;
@group(1) @binding(0) var scene: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_grade(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(scene));
    let c = textureLoad(scene, vec2<i32>(at.xy), 0).rgb;
    return vec4<f32>(graded(c, at.xy, size), 1.0);
}
