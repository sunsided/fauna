//! The [`Floor`]s as a game-toolkit material.

use game_toolkit::prelude::{Graphics, MaterialDesc, MaterialId, MeshVertex, wgpu};

use super::grass::reach;
use crate::floor::Floor;
use crate::math;
use crate::species::{Habit, Species};

/// The shader of the material, after the toolkit's own.
const FLOOR_WGSL: &str = concat!(
    include_str!("../shaders/hash.wgsl"),
    include_str!("../shaders/canopy.wgsl"),
    include_str!("../shaders/lawn.wgsl"),
    include_str!("../shaders/floor.wgsl")
);

/// A material that paints the ground with the [`Floor`]s that [`floor_vertex`] gives each vertex.
/// Draw the ground with it through `Painter::mesh_textured`, with the texture of
/// [`Plants::canopy`](super::Plants::canopy) so that it is darker under the crowns of plants; or
/// through `Painter::mesh_ex`, under an open sky.
pub fn floor_material(gfx: &mut Graphics) -> MaterialId {
    // The ground is seen from above only, and the hems of its pieces face outwards.
    let look = MaterialDesc::new("fauna.floor", FLOOR_WGSL)
        .with_cull_mode(Some(wgpu::Face::Back))
        .with_texture();
    gfx.create_material(&look)
}

/// A vertex of the ground for [`floor_material`], with the shares of the floors there, as
/// [`crate::floor::weights`] gives them, and the grass that grows there, if any. Beyond the
/// distance at which that grass is no longer drawn, the ground takes on its colour, so that far
/// hills look green and not bare. Uses all of the vertex's `uv`, `data` and `color`, so draw the
/// ground with a white tint.
#[must_use]
pub fn floor_vertex(
    pos: [f32; 3],
    normal: [f32; 3],
    weights: [f32; Floor::ALL.len()],
    grass: Option<&Species>,
) -> MeshVertex {
    // The seventh is what is left of 1.
    let mut vertex = MeshVertex::new(pos, normal).with_uv([weights[4], weights[5]]);
    vertex.data = [weights[0], weights[1], weights[2], weights[3]];

    vertex.with_color(grass.map_or([0.0; 4], far_grass))
}

/// The colour of `grass` from afar, in sRGB as the toolkit wants vertex colours, and the distance at which its last blades
/// vanish; all 0 if it is no grass.
fn far_grass(grass: &Species) -> [f32; 4] {
    let Habit::Grass(growth) = &grass.habit else {
        return [0.0; 4];
    };
    let palette = &grass.palette;
    // From afar, the tips show more than the bases; some blades are dry.
    let turned = palette.accent_share.clamp(0.0, 1.0) * 0.5;
    let blade = |i: usize| {
        let base = math::lerp(palette.shade[i], palette.leaf[i], 0.65);
        // Blades shade each other.
        math::lerp(base, palette.accent[i], turned) * 0.8
    };
    [blade(0), blade(1), blade(2), reach(growth)[1]]
}
