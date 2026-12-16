// A grid of directions in the upper half of a sphere, at the corners of a square grid (hemi-
// octahedral mapping; Cigolle et al., "A Survey of Efficient Representations for Independent Unit
// Vectors", JCGT 2014).

// Views along an edge of the grid. Mirrors `VIEWS` in `src/render/impostor.rs`.
const VIEWS: f32 = 8.0;

// The direction at a place on the square from -1 to 1.
fn hemi_direction(e: vec2<f32>) -> vec3<f32> {
    let p = vec2<f32>(e.x + e.y, e.x - e.y) * 0.5;
    return normalize(vec3<f32>(p.x, 1.0 - abs(p.x) - abs(p.y), p.y));
}

// The place of a direction with y of at least 0 on the square from -1 to 1.
fn hemi_place(d: vec3<f32>) -> vec2<f32> {
    let p = d.xz / (abs(d.x) + abs(d.y) + abs(d.z));
    return vec2<f32>(p.x + p.y, p.x - p.y);
}

// The right and the up direction of a picture taken from the direction `d`.
fn view_axes(d: vec3<f32>) -> mat2x3<f32> {
    let help = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, -1.0), d.y > 0.999);
    let right = normalize(cross(help, d));
    return mat2x3<f32>(right, cross(d, right));
}

// The direction of the view in column and row `cell`.
fn view_direction(cell: vec2<f32>) -> vec3<f32> {
    return hemi_direction(cell / (VIEWS - 1.0) * 2.0 - 1.0);
}
