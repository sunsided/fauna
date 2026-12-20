//! Seeded plants for [game-toolkit](https://github.com/sunsided/game-toolkit).
//!
//! A [`Species`] and a [`Seed`] give a [`Skeleton`], and that gives meshes and textures in any
//! quality. The same numbers always give the same plant.
//!
//! ```
//! use fauna::{Finish, PlantMesh, Seed, species};
//!
//! let oak = species::oak();
//! let levels = PlantMesh::levels(&oak, Seed(42), None, Finish::Natural);
//! assert!(levels[0].triangles() > levels[2].triangles());
//! ```

pub mod biome;
pub mod clump;
pub mod floor;
pub mod grow;
pub mod horizon;
pub mod land;
mod leaf;
pub mod lod;
pub mod math;
pub mod mesh;
#[cfg(feature = "toolkit")]
pub mod render;
pub mod seed;
pub mod skeleton;
pub mod sky;
pub mod species;
pub mod surface;
pub mod texture;

pub use biome::{Biome, Stand};
pub use floor::Floor;
pub use grow::grow;
pub use horizon::Hill;
pub use land::{Garden, Groundwork, Land, Nursery, Placement, Spot};
pub use mesh::{Detail, Finish, LEVELS, PlantMesh, Vertex};
#[cfg(feature = "toolkit")]
pub use render::{
    Atmosphere, Breeze, Clouds, Field, Grade, Landscape, Look, Occlusion, Plants, Quality,
    Settings, SpeciesId, Stats,
};
pub use seed::{GENERATION_VERSION, Seed};
pub use skeleton::{Organ, OrganKind, Skeleton, Stem, StemPoint};
pub use sky::{Daylight, Light};
pub use species::Species;
pub use surface::{Hit, Host, Surface};
pub use texture::{Photo, Photos, Textures};
