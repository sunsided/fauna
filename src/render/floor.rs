//! The [`Floor`]s as a game-toolkit material.

use game_toolkit::prelude::{Graphics, MaterialDesc, MaterialId, MeshVertex};

use crate::floor::Floor;

/// The shader of the material, after the toolkit's own.
const FLOOR_WGSL: &str = concat!(
    include_str!("../shaders/hash.wgsl"),
    include_str!("../shaders/floor.wgsl")
);

/// A material that paints the ground with the [`Floor`]s that [`floor_vertex`] gives each vertex.
/// Draw the ground with it through `Painter::mesh_ex`.
pub fn floor_material(gfx: &mut Graphics) -> MaterialId {
    gfx.create_material(&MaterialDesc::new("fauna.floor", FLOOR_WGSL))
}

/// A vertex of the ground for [`floor_material`], with the shares of the floors there, as
/// [`crate::floor::weights`] gives them. Uses the vertex's `uv` and `data`.
#[must_use]
pub fn floor_vertex(
    pos: [f32; 3],
    normal: [f32; 3],
    weights: [f32; Floor::ALL.len()],
) -> MeshVertex {
    // The seventh is what is left of 1.
    let mut vertex = MeshVertex::new(pos, normal).with_uv([weights[4], weights[5]]);
    vertex.data = [weights[0], weights[1], weights[2], weights[3]];

    vertex
}
