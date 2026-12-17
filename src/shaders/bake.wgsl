// Takes pictures of a plant from all directions of the grid in `hemi.wgsl`, one per instance, side
// by side. `plant.wgsl` comes before this file.

// place: the middle of the ball around the plant, and its radius. look.xy: column and row.
@vertex
fn vs_bake(in: PlantIn) -> PlantOut {
    let d = view_direction(in.look.xy);
    let axes = view_axes(d);
    let local = (in.pos - in.place.xyz) / in.place.w;
    let tile = (in.look.xy + vec2<f32>(dot(local, axes[0]), -dot(local, axes[1])) * 0.5 + 0.5) / VIEWS;

    var out: PlantOut;
    out.clip = vec4<f32>(tile.x * 2.0 - 1.0, 1.0 - tile.y * 2.0, 0.5 - 0.5 * dot(local, d), 1.0);
    out.world = in.pos;
    // Unlike in `fs_plant`, leaves keep their normals: turned to face each picture, the impostors
    // came out further from the meshes.
    out.normal = in.normal.xyz;
    out.uv = in.uv * UV_RANGE;
    out.tint = vec4<f32>(in.tint.xy, in.tint.w, in.wind.w);
    out.what = vec4<f32>(round(in.tint.z * 255.0), in.normal.w, 1.0, 0.0);
    out.height = in.pos.y;
    return out;
}

struct Baked {
    // Linear colour, and 1: the average over the samples is coverage.
    @location(0) color: vec4<f32>,
    // Normal and sky.
    @location(1) normal: vec4<f32>,
    // How much light comes through, and how far towards the camera the surface lies: 0 at the
    // far side of the ball around the plant, 1 at the near side.
    @location(2) extra: vec4<f32>,
};

@fragment
fn fs_bake(in: PlantOut) -> Baked {
    // Impostors are seen from afar, where furrows are flat.
    let s = plant_surface(in, vec3<f32>(0.0), false);
    if s.alpha < 0.5 {
        discard;
    }
    return Baked(vec4<f32>(s.color, 1.0), vec4<f32>(s.normal * 0.5 + 0.5, s.sky), vec4<f32>(s.glow, 1.0 - in.clip.z, 0.0, 0.0));
}
