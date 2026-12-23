//! Drawing plants in a game-toolkit game.
//!
//! ```mermaid
//! flowchart LR
//!     A[add_species / add_hosted] --> B[place]
//!     B --> C[prepare: cull, levels of detail]
//!     C --> D[draw]
//! ```

mod atmosphere;
mod batch;
mod canopy;
mod cull;
#[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
mod dlaa;
mod floor;
mod grade;
mod grass;
mod impostor;
mod jitter;
mod landscape;
mod look;
mod mesh;
mod occlusion;
mod photo;
mod pipeline;
mod taa;

use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{CustomPass, Graphics, ShadowCast, TextureId, wgpu};
use glam::Vec3;

use crate::clump;
use crate::math::{self, count, index};
use crate::mesh::{Finish, LEVELS, PlantMesh};
use crate::seed::{Key, Purpose, Seed};
use crate::species::{Habit, Species};
use crate::surface::Host;
pub use atmosphere::{Atmosphere, Clouds};
use batch::Batch;
use canopy::{Canopy, Crown};
use cull::{Blend, Cells, Shape, View};
#[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
pub use dlaa::{Dlaa, config as dlaa_config};
pub use floor::{FloorMaterials, floor_material, floor_vertex};
pub use grade::{Grade, Look};
use grass::Lawns;
pub use grass::{Field, LawnId};
use impostor::Baker;
pub use landscape::Landscape;
use look::Looks;
use mesh::GpuMesh;
pub use occlusion::Occlusion;
use pipeline::{Layouts, Pipelines};
pub use taa::Taa;

use crate::horizon::{Hill, Horizon};
use crate::land::Placement;
use crate::lod::SHOWN;

/// Plants of one species, from [`Plants::add_species`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpeciesId(usize);

/// The wind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breeze {
    /// The direction it blows to, on the ground. Does not need to be a unit vector.
    pub direction: [f32; 2],
    /// Its strength. 0 for calm, 1 for a fresh breeze.
    pub strength: f32,
    /// How uneven it is, from 0 to 1.
    pub gusts: f32,
}

impl Default for Breeze {
    fn default() -> Self {
        Self {
            direction: [1.0, 0.35],
            strength: 0.5,
            gusts: 0.8,
        }
    }
}

/// How many times as far as [`Settings::shadow_reach`] the impostors of plants cast shadows.
pub const IMPOSTOR_SHADOWS: f32 = 4.0;

/// How many times brighter [`Plants::exposure`] makes the picture under crowns that close the sky.
pub const ADAPTED: f32 = 2.4;

/// Settings that can change at any time.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the settings panel"
)]
pub struct Settings {
    /// The wind.
    pub wind: Breeze,
    /// How much detail to show: 2 keeps each level up to twice the distance.
    pub detail: f32,
    /// Triangles of meshes per frame, at most, without shadows and grass. Where plants stand close
    /// together, the levels of detail change earlier to stay below it, within about a second.
    pub triangles: u64,
    /// The distance in metres up to which the meshes of plants cast shadows into the shadow maps.
    /// Their impostors take over from there, up to [`IMPOSTOR_SHADOWS`] times as far, and cast a
    /// soft spot on the ground beyond, which costs next to nothing.
    pub shadow_reach: f32,
    /// Draw a sky of scattered sunlight, and fog from the depth of each pixel ([`Atmosphere`]),
    /// rather than one colour and fog in each shader. Read by the game; `Plants` ignores it.
    pub sky: bool,
    /// Give the picture the look of a film ([`Grade`]). Read by the game; `Plants` ignores it.
    pub grade: bool,
    /// Darken the corners where things meet ([`Occlusion`]). Read by the game; `Plants` ignores
    /// it.
    pub occlusion: bool,
    /// Show this level of detail everywhere: 0 for the finest, [`LEVELS`] for impostors.
    pub level: Option<usize>,
    /// Tint each level of detail in its own colour.
    pub show_levels: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            wind: Breeze::default(),
            detail: 1.0,
            triangles: 0,
            shadow_reach: 0.0,
            sky: true,
            grade: true,
            occlusion: true,
            level: None,
            show_levels: false,
        };
        settings.set_quality(Quality::default());

        settings
    }
}

impl Settings {
    /// Set what costs time on the GPU to the values of `quality`. Wind and the shown levels stay.
    pub fn set_quality(&mut self, quality: Quality) {
        let (detail, triangles, shadow_reach) = match quality {
            Quality::Low => (0.5, 250_000, 30.0),
            Quality::Medium => (0.75, 800_000, 60.0),
            Quality::High => (1.0, 2_000_000, 100.0),
            Quality::Ultra => (1.5, 4_000_000, 160.0),
        };
        self.detail = detail;
        self.triangles = triangles;
        self.shadow_reach = shadow_reach;
        self.sky = quality != Quality::Low;
        self.grade = quality != Quality::Low;
        self.occlusion = quality != Quality::Low;
    }
}

/// How much the plants may cost: from integrated graphics to a desktop card. `High` is for a
/// mid-range desktop card at 1080p and 60 frames per second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Quality {
    /// For integrated graphics and the browser.
    Low,
    /// For good integrated graphics.
    Medium,
    /// For a mid-range desktop card.
    #[default]
    High,
    /// For a fast desktop card.
    Ultra,
}

impl Quality {
    /// All of them, the cheapest first.
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    /// The samples per pixel for the game's `AppConfig::msaa_samples`. Several smooth the edges of
    /// leaves, at about half the plants' time in a dense forest; with one, leaves are cut out.
    /// The window takes them only when it opens.
    #[must_use]
    pub const fn samples(self) -> u32 {
        match self {
            Self::Low | Self::Medium => 1,
            Self::High | Self::Ultra => 4,
        }
    }

    /// The most pixels to draw the scene in, or `None` for all of the window. The time of a
    /// frame grows with its pixels, and a high-DPI window can have three times those of 1080p.
    #[must_use]
    pub const fn pixels(self) -> Option<u32> {
        match self {
            Self::Low => Some(1_000_000),
            Self::Medium => Some(1_600_000),
            Self::High => Some(2_100_000),
            Self::Ultra => None,
        }
    }

    /// The size to draw the scene in for a window of `window` pixels: `scale` of its width and
    /// height, from 0 to 1, and smaller still, with the same shape, if that has more pixels than
    /// [`Self::pixels`]. `None` for the window's own size.
    /// Give it to `Graphics::set_virtual_resolution`, with the canvas stretched and smooth.
    #[must_use]
    pub fn scene_size(self, window: (u32, u32), scale: f32) -> Option<(u32, u32)> {
        let (width, height) = (math::float(window.0), math::float(window.1));
        let most = self.pixels().map_or(f32::INFINITY, math::float);
        let scale = scale.min((most / (width * height)).sqrt());
        (scale < 1.0).then(|| {
            (
                math::round(width * scale, window.0).max(1),
                math::round(height * scale, window.1).max(1),
            )
        })
    }
}

/// What the last [`Plants::prepare`] chose to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Plants per level of detail. One in a transition counts for both levels.
    pub plants: [u32; SHOWN],
    /// Triangles per level of detail.
    pub triangles: [u64; SHOWN],
    /// Blades of grass.
    pub blades: u64,
    /// Triangles of the grass.
    pub blade_triangles: u64,
    /// What the switch heights were divided by to keep to the triangle budget, from 0.2 to 1;
    /// see [`crate::lod::next_ease`].
    pub ease: f32,
}

/// A plant on the GPU. Mirrors the instance attributes in `shaders/plant.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
struct Instance {
    /// Position of the foot.
    pos: [f32; 3],
    /// Scale.
    scale: f32,
    /// Turn around the vertical axis.
    yaw: f32,
    /// The share of the pixels to draw; negative for those that the other level leaves.
    fade: f32,
    /// A random number from 0 to 1.
    random: f32,
    /// The level of detail, for the debug view. Impostors show theirs without it, and carry the
    /// darkness of their spot of shade instead: 0 in a closed wood, whose ground the crowns hide.
    level: f32,
}

/// One grown plant, in all levels of detail.
struct Variant {
    /// The meshes from fine to coarse.
    levels: [GpuMesh; LEVELS],
    /// The pictures to show from afar, if it has any.
    impostor: Option<wgpu::BindGroup>,
    /// The box around it.
    bounds: [Vec3; 2],
    /// The height of the plants it is made of: its own, or for a clump, that of its largest member.
    part: f32,
    /// Its crown as the sky sees it, if it hides any sky.
    crown: Option<Crown>,
}

/// The plants that share their variants.
struct Group {
    /// Its textures and settings in [`Plants::looks`].
    look: usize,
    /// The plants to choose from.
    variants: Vec<Variant>,
    /// Where they stand, in patches that come and go.
    patches: BTreeMap<[i32; 2], Cells>,
    /// The distance at which the last vanish.
    reach: f32,
}

/// All plants of a scene.
///
/// Each frame, call [`Self::prepare`], then `frame.cast_shadows(&mut ctx.gfx, |cast|
/// plants.cast_shadows(cast))` before the game's own meshes, and `frame.custom(&mut ctx.gfx, |pass|
/// plants.draw(pass))` after them. They use the toolkit's camera, lights and
/// fog. `AppConfig::depth_format` must be set.
pub struct Plants {
    /// The look of all plants.
    finish: Finish,
    /// Settings that can change at any time.
    pub settings: Settings,
    /// Textures and settings per species.
    looks: Looks,
    /// Takes the pictures for impostors.
    baker: Baker,
    /// The plants by species.
    groups: Vec<Group>,
    /// The grass.
    lawns: Lawns,
    /// The ground that can hide plants.
    hills: Vec<Hill>,
    /// What it hides.
    horizon: Horizon,
    /// How early meshes get coarser now, to stay within [`Settings::triangles`].
    ease: f32,
    /// What the camera sees.
    view: Option<View>,
    /// The plants that it shows.
    batch: Batch,
    /// The plants in each shadow map. Buffers are written before any pass runs, so every map needs
    /// its own.
    shadows: Vec<Batch>,
    /// Whether [`Self::draw_first`] drew this frame.
    is_drawn_first: bool,
    /// Number of shadow maps drawn this frame.
    maps: usize,
    /// The pipelines for the targets seen so far.
    pipelines: Pipelines,
    /// How much sky the crowns leave to what is beneath them.
    canopy: Canopy,
    /// See [`Self::exposure`].
    exposure: f32,
    /// See [`Self::set_sky_sides`].
    sky_sides: Vec3,
    /// What this frame draws.
    stats: Stats,
}

impl Plants {
    /// An empty scene.
    #[must_use]
    pub fn new(gfx: &Graphics, finish: Finish) -> Self {
        let looks = Looks::new(gfx.device());
        let lawns = Lawns::new(gfx.device());
        let baker = Baker::new(gfx.device(), looks.layout());
        let canopy = Canopy::new(gfx.device(), gfx.queue());
        let layouts = Layouts {
            plants: looks.layout(),
            grass: lawns.layout(),
            impostors: baker.layout(),
            canopy: canopy.layout(),
        };

        Self {
            finish,
            settings: Settings::default(),
            groups: Vec::new(),
            hills: Vec::new(),
            horizon: Horizon::default(),
            ease: 1.0,
            view: None,
            batch: Batch::new(gfx.device()),
            shadows: Vec::new(),
            is_drawn_first: false,
            maps: 0,
            pipelines: Pipelines::new(gfx, &layouts),
            canopy,
            exposure: 1.0,
            sky_sides: Vec3::ZERO,
            baker,
            lawns,
            looks,
            stats: Stats::default(),
        }
    }

    /// Remove all plants. Textures stay for a species that comes back.
    pub fn clear(&mut self) {
        self.groups.clear();
        self.canopy.touch();
        self.batch.clear();
        self.set_hills(Vec::new());
        self.lawns.clear();
        self.looks.trim();
    }

    /// How much of the sky the crowns of the plants leave to the ground beneath them, as a texture
    /// for [`floor_material`]: draw the ground with it through `Painter::mesh_textured`. Without
    /// it, the ground under trees is lit by the whole sky.
    pub fn canopy(&mut self, gfx: &mut Graphics) -> TextureId {
        self.canopy.texture(gfx)
    }

    /// How much to brighten the picture, `Tonemap::exposure`, for eyes that get used to the shade of
    /// the crowns above the camera: from 1 under an open sky up to [`ADAPTED`], over about a
    /// second. Call once a frame after [`Self::prepare`], with the seconds since the last frame.
    pub fn exposure(&mut self, dt: f32) -> f32 {
        let open = self
            .view
            .as_ref()
            .map_or(1.0, |view| self.canopy.open_at(view.eye()));
        let target = math::powf(ADAPTED, 1.0 - open);
        let step = 1.0 - math::exp(-dt.max(0.0) / 1.2);
        self.exposure += (target - self.exposure) * step;

        self.exposure
    }

    /// Light the side of plants that faces the sun or the moon with more of the sky's light, and
    /// the other side with less, by these shares per channel: [`Atmosphere::sky_sides`]. None by
    /// default.
    pub const fn set_sky_sides(&mut self, sky_sides: Vec3) {
        self.sky_sides = sky_sides;
    }

    /// The look of all plants.
    #[must_use]
    pub const fn finish(&self) -> Finish {
        self.finish
    }

    /// Change the look. This removes all plants, as their meshes are different ones.
    pub fn set_finish(&mut self, finish: Finish) {
        self.clear();
        self.finish = finish;
    }

    /// Grow a plant of `species` for each of `variants`, to be placed with [`Self::place`]. A
    /// handful is enough for a forest.
    pub fn add_species(
        &mut self,
        gfx: &Graphics,
        species: &Species,
        variants: &[Seed],
    ) -> SpeciesId {
        let grown = variants
            .iter()
            .map(|&seed| PlantMesh::levels(species, seed, None, self.finish));

        self.add_group(gfx, species, &grown.collect::<Vec<_>>(), None)
    }

    /// Grow clumps of about `members` plants of `species`, two for each of `variants`, of sizes
    /// from [`clump::size`], to be placed with [`Self::place`] like single plants. A clump is one
    /// instance with its own levels of detail, and from afar one impostor, however many plants it
    /// has: for ferns, herbs and flowers that grow in patches.
    pub fn add_clumps(
        &mut self,
        gfx: &Graphics,
        species: &Species,
        variants: &[Seed],
        members: u32,
    ) -> SpeciesId {
        let plants: Vec<_> = variants
            .iter()
            .map(|&seed| PlantMesh::levels(species, seed, None, self.finish))
            .collect();
        let extent = |plant: &[PlantMesh; LEVELS], axes: fn(Vec3) -> f32| {
            let [low, high] = plant[0].bounds;
            axes(high - low)
        };
        let width = plants
            .iter()
            .map(|p| extent(p, |d| d.x.max(d.z)))
            .fold(0.0, f32::max);
        let height = plants.iter().map(|p| extent(p, Vec3::max_element));
        let part = height.fold(0.0, f32::max);
        let keys = variants
            .iter()
            .flat_map(|&seed| [1, 2].map(|i| Key::new(seed).child(i)));
        let clumps: Vec<_> = keys
            .map(|key| {
                let count = clump::size(key.child(0), members);
                let all = clump::members(key.child(1), count, width);
                std::array::from_fn(|level| {
                    let parts = all
                        .iter()
                        .map(|p| (&plants[variant_of(p, plants.len())][level], p));
                    PlantMesh::merge(parts)
                })
            })
            .collect();

        self.add_group(gfx, species, &clumps, Some(part))
    }

    /// Grow a climber or moss on `host` and place it there.
    pub fn add_hosted(
        &mut self,
        gfx: &Graphics,
        species: &Species,
        seed: Seed,
        host: &Host<'_>,
    ) -> SpeciesId {
        let levels = PlantMesh::levels(species, seed, Some(host), self.finish);
        let id = self.add_group(gfx, species, &[levels], None);
        self.place(
            id,
            &[Placement {
                pos: Vec3::ZERO,
                yaw: 0.0,
                scale: 1.0,
                seed: seed.0,
            }],
        );

        id
    }

    /// Add a group of grown plants, without placing any. For clumps, `part` is the height of their
    /// largest member.
    fn add_group(
        &mut self,
        gfx: &Graphics,
        species: &Species,
        grown: &[[PlantMesh; LEVELS]],
        part: Option<f32>,
    ) -> SpeciesId {
        let look = self.looks.add(gfx, species, self.finish);
        let has_impostor = matches!(
            species.habit,
            Habit::Branching(_) | Habit::Flower(_) | Habit::Cactus(_)
        );
        let variants = grown
            .iter()
            .map(|meshes| {
                let levels = meshes
                    .each_ref()
                    .map(|mesh| GpuMesh::new(gfx.device(), mesh));
                // Pictures this small do not need the finest level.
                let plant = (&meshes[1], &levels[1]);
                let (bind_group, globals) = (self.looks.bind_group(look), self.looks.globals());
                let bake = || {
                    self.baker
                        .bake(gfx, plant, bind_group, globals, self.finish)
                };
                Variant {
                    impostor: has_impostor.then(bake),
                    levels,
                    bounds: meshes[0].bounds,
                    part: part.unwrap_or_else(|| {
                        let [low, high] = meshes[0].bounds;
                        (high - low).max_element()
                    }),
                    crown: Crown::new(&meshes[0]),
                }
            })
            .collect();
        self.groups.push(Group {
            look,
            variants,
            patches: BTreeMap::new(),
            reach: f32::INFINITY,
        });

        SpeciesId(self.groups.len() - 1)
    }

    /// Let the plants of a species stand at `placements`, instead of where they stood before. An
    /// id from before [`Self::clear`] does nothing.
    pub fn place(&mut self, id: SpeciesId, placements: &[Placement]) {
        if let Some(group) = self.groups.get_mut(id.0) {
            group.patches.clear();
            self.place_patch(id, [0, 0], placements);
        }
    }

    /// Let plants of a species stand at `placements`, instead of those that were placed with the
    /// same `patch`. With no placements, the patch is gone. This way a game can add and remove parts
    /// of a large world; `patch` is any pair of numbers. [`Self::place`] replaces all patches.
    pub fn place_patch(&mut self, id: SpeciesId, patch: [i32; 2], placements: &[Placement]) {
        let Some(group) = self.groups.get_mut(id.0).filter(|g| !g.variants.is_empty()) else {
            return;
        };
        let shapes: Vec<_> = group
            .variants
            .iter()
            .map(|v| Shape {
                bounds: v.bounds,
                part: v.part,
            })
            .collect();
        let cells = Cells::new(placements, &shapes);
        self.canopy.touch();
        if cells.bounds().is_some() {
            group.patches.insert(patch, cells);
        } else {
            group.patches.remove(&patch);
        }
    }

    /// Show the plants of a species up to a distance of `metres`, with a soft edge. Without it, they
    /// are there until they are 4 pixels high.
    pub fn set_reach(&mut self, id: SpeciesId, metres: f32) {
        if let Some(group) = self.groups.get_mut(id.0) {
            group.reach = metres;
        }
    }

    /// The ground that can hide plants from the camera, from now on. Not only hills: any piece of
    /// ground with the lowest height in it. What is hidden still casts shadows.
    pub fn set_hills(&mut self, hills: Vec<Hill>) {
        self.hills = hills;
        self.horizon.clear();
    }

    /// The largest extent of a species in metres, before it is scaled.
    fn largest(&self, id: SpeciesId) -> f32 {
        let sizes = self.groups[id.0]
            .variants
            .iter()
            .map(|v| (v.bounds[1] - v.bounds[0]).max_element());

        sizes.fold(0.0, f32::max)
    }

    /// A lawn to sow in patches, if `species` is a grass.
    fn add_lawn(&mut self, gfx: &Graphics, species: &Species, seed: Seed) -> Option<LawnId> {
        self.lawns.add(
            gfx,
            self.looks.globals(),
            (species, self.finish),
            seed,
            f32::INFINITY,
        )
    }

    /// The edge of a patch of a lawn, and the distance at which its grass vanishes.
    fn lawn_extent(&self, id: LawnId) -> [f32; 2] {
        self.lawns.extent(id)
    }

    /// Sow a patch of a lawn, where `grows` says so, at the given height.
    fn sow_patch(
        &mut self,
        id: LawnId,
        patch: [i32; 2],
        height: &dyn Fn(f32, f32) -> f32,
        grows: &dyn Fn(f32, f32) -> bool,
    ) {
        self.lawns.sow_patch(id, patch, height, grows);
    }

    /// Remove a patch of a lawn.
    fn remove_grass(&mut self, id: LawnId, patch: [i32; 2]) {
        self.lawns.remove(id, patch);
    }

    /// Sow grass of `species` on `field`. Does nothing for other plants.
    pub fn sow(&mut self, gfx: &Graphics, species: &Species, seed: Seed, field: &Field<'_>) {
        let globals = self.looks.globals();
        self.lawns
            .sow(gfx, globals, (species, self.finish), seed, field);
    }

    /// The box around all plants of a species, as they are placed.
    #[must_use]
    pub fn bounds(&self, id: SpeciesId) -> [Vec3; 2] {
        self.groups
            .get(id.0)
            .and_then(|group| {
                let all = group.patches.values().filter_map(Cells::bounds);
                all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
            })
            .unwrap_or([Vec3::ZERO; 2])
    }

    /// Choose what to draw from the toolkit's camera, and send it to the GPU. Call it once per
    /// frame, before drawing.
    pub fn prepare(&mut self, gfx: &Graphics) {
        let drawn = self.stats.triangles.iter().sum();
        self.ease = crate::lod::next_ease(self.ease, drawn, self.settings.triangles);
        let view = View::new(gfx, self.ease);
        self.horizon.look(Vec3::from(gfx.camera3d.eye), &self.hills);
        let horizon = Some(&self.horizon);
        let gpu = (gfx.device(), gfx.queue());
        let (groups, settings) = (&self.groups, &self.settings);
        self.stats = self
            .batch
            .choose(gpu, groups, (&view, horizon), settings, Blend::Dither);
        self.stats.ease = self.ease;
        self.view = Some(view);
        self.maps = 0;
        self.canopy
            .update(gfx.queue(), Vec3::from(gfx.camera3d.eye), &self.groups);
        [self.stats.blades, self.stats.blade_triangles] =
            self.lawns
                .prepare(gfx, (&view, &self.horizon), self.settings.detail);
    }

    /// Number of triangles of the first plant of a species in each level of detail. 0 for the
    /// impostor if it has none.
    #[must_use]
    pub fn triangles(&self, id: SpeciesId) -> [u32; SHOWN] {
        let variant = self
            .groups
            .get(id.0)
            .and_then(|group| group.variants.first());

        variant.map_or([0; SHOWN], Variant::triangles)
    }

    /// What the last [`Self::prepare`] chose.
    #[must_use]
    pub const fn stats(&self) -> Stats {
        self.stats
    }

    /// Draw what may come before the ground and other meshes of the toolkit: the depth of the
    /// stems, leaves and moss, and the grass. The ground is then not shaded where they hide it.
    /// [`Self::draw`] draws the rest after them; without this, it draws all.
    pub fn draw_first(&mut self, pass: &mut CustomPass<'_>) {
        let Some((pipelines, mut target)) = self.begin(pass) else {
            return;
        };
        self.draw_hiding(&mut target, &pipelines);
        self.is_drawn_first = true;
    }

    /// Draw what [`Self::prepare`] chose, but for what [`Self::draw_first`] drew this frame.
    pub fn draw(&mut self, pass: &mut CustomPass<'_>) {
        let is_drawn_first = std::mem::take(&mut self.is_drawn_first);
        let Some((pipelines, mut target)) = self.begin(pass) else {
            return;
        };
        if !is_drawn_first {
            self.draw_hiding(&mut target, &pipelines);
        }
        let [stems, others] = &pipelines.plants;
        let pipelines_of = ([stems, others], &pipelines.impostors);
        self.batch
            .draw(&mut target, &self.groups, &self.looks, pipelines_of);
        // Last, so that they darken grass too.
        self.batch
            .draw_spots(&mut target, &self.groups, &pipelines.spots);
    }

    /// The pipelines for `pass`, and a render pass on it with groups 0, 1 and 3 set; `None` where
    /// plants are not drawn.
    fn begin<'a>(
        &mut self,
        pass: &'a mut CustomPass<'_>,
    ) -> Option<(pipeline::Set, wgpu::RenderPass<'a>)> {
        if pass.depth_view.is_none() || pass.is_indexed() {
            // Without depth, leaves would show in the order of their triangles.
            return None;
        }

        self.looks.update(
            pass.queue,
            (&self.settings, self.sky_sides),
            pass.multisample().count,
        );
        let pipelines = self.pipelines.get(pass);
        let (camera, scene) = (
            pass.camera3d_bind_group().clone(),
            pass.scene_bind_group().clone(),
        );
        let mut target = pipeline::begin(pass);
        target.set_bind_group(0, &camera, &[]);
        target.set_bind_group(1, &scene, &[]);
        target.set_bind_group(3, self.canopy.bind_group(), &[]);

        Some((pipelines, target))
    }

    /// Draw the depth of the meshes, if the target has one sample, and the grass after it: near
    /// trunks and leaves hide much of the grass.
    fn draw_hiding(&self, target: &mut wgpu::RenderPass<'_>, pipelines: &pipeline::Set) {
        if let Some([stems, others]) = &pipelines.plant_depth {
            self.batch
                .draw_meshes(target, &self.groups, &self.looks, [stems, others]);
        }
        if !self.lawns.is_empty() {
            target.set_pipeline(&pipelines.grass);
            self.lawns.draw(target);
        }
    }

    /// Draw the shadows of the plants into a shadow map, with the levels of detail that the camera
    /// of the last [`Self::prepare`] asks for. Grass and moss cast none.
    pub fn cast_shadows(&mut self, cast: &mut ShadowCast<'_>) {
        let Some(view) = &self.view else {
            return;
        };
        let gpu = (cast.device, cast.queue);
        if self.maps == self.shadows.len() {
            self.shadows.push(Batch::new(cast.device));
        }
        let batch = &mut self.shadows[self.maps];
        self.maps += 1;
        let view = view
            .for_shadows(&cast.view_proj)
            .up_to(self.settings.shadow_reach * IMPOSTOR_SHADOWS);
        batch.choose(
            gpu,
            &self.groups,
            (&view, None),
            &self.settings,
            Blend::Shadow,
        );

        let pipelines = self.pipelines.shadows();
        let mut pass = cast.begin_render_pass("fauna.shadows");
        let [plants, impostors] = pipelines;
        batch.draw(&mut pass, &self.groups, &self.looks, ([plants, plants], impostors));
    }
}

impl Variant {
    /// Number of triangles of each level of detail.
    fn triangles(&self) -> [u32; SHOWN] {
        let [a, b, c] = self.levels.each_ref().map(GpuMesh::triangles);

        [a, b, c, if self.impostor.is_some() { 2 } else { 0 }]
    }
}

/// `n` plants of random turn and size in a ring around the origin, from `inner` to `outer`
/// metres, none closer to another than chance wants. For demos and tests.
#[must_use]
pub fn scatter(n: u32, [inner, outer]: [f32; 2], seed: Seed) -> Vec<Placement> {
    let key = Key::new(seed);

    (0..n)
        .map(|i| {
            let key = key.child(i);
            let t = key.unit(Purpose::Place);
            let radius = (inner * inner + (outer * outer - inner * inner) * t).sqrt();
            let (s, c) = math::sin_cos(key.unit(Purpose::Azimuth) * math::TAU);
            Placement {
                pos: Vec3::new(c * radius, 0.0, s * radius),
                yaw: key.unit(Purpose::Roll) * math::TAU,
                scale: key.vary(Purpose::Length, 1.0, 0.25),
                seed: key.bits(),
            }
        })
        .collect()
}

/// The index of the variant that a placement uses.
fn variant_of(placement: &Placement, variants: usize) -> usize {
    index(placement.seed % count(variants.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_size_keeps_small_windows_and_the_shape_of_large_ones() {
        assert_eq!(Quality::High.scene_size((1600, 1000), 1.0), None);
        assert_eq!(Quality::Ultra.scene_size((5120, 2880), 1.0), None);

        let (width, height) = Quality::High.scene_size((2667, 1667), 1.0).expect("too large");
        assert!(width * height <= 2_101_000, "{width} x {height}");
        assert!((math::float(width) / math::float(height) - 1.6).abs() < 0.01);
    }

    #[test]
    fn scene_size_scales_down_and_keeps_the_smaller_of_scale_and_cap() {
        assert_eq!(Quality::Ultra.scene_size((5120, 1440), 0.5), Some((2560, 720)));
        assert_eq!(Quality::High.scene_size((1600, 1000), 0.75), Some((1200, 750)));

        // Rounding may add up to a row and a column.
        let (width, height) = Quality::High.scene_size((5120, 1440), 0.9).expect("too large");
        assert!(width * height <= 2_100_000 + width + height, "{width} x {height}");
    }
}
