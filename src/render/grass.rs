//! Grass: the CPU only chooses tiles, the GPU grows the blades.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::Graphics;
use game_toolkit::prelude::wgpu::{self, util::DeviceExt};
use glam::Vec3;

use super::cull::View;
use super::look::{linear, uniform_buffer, uniform_entry};
use super::mesh::GrowBuffer;
use crate::horizon::Horizon;
use crate::math::{self, count, float, index};
use crate::mesh::Finish;
use crate::seed::{Key, Purpose, Seed};
use crate::species::{Grass, Habit, Species};

/// The most blades in a tile.
const MAX_BLADES: u32 = 2048;
/// The longest edge of a tile in metres.
const MAX_TILE: f32 = 4.0;
/// The tiles along an edge of a patch.
const PATCH: u32 = 8;
/// The most tiles along an edge of a field.
const MAX_TILES: u32 = 512;
/// Vertices per blade, with one to spare. Mirrors `STRIDE` in `shaders/grass.wgsl`.
const STRIDE: u32 = 8;
/// The vertices of the triangles of a blade, for each level of detail: 7, 5 and 3 of the vertices
/// that a blade has.
const BLADES: [&[u32]; 3] = [
    &[0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4, 4, 5, 6],
    &[0, 1, 5, 0, 5, 4, 4, 5, 6],
    &[0, 1, 6],
];
/// The widest a blade is on screen in pixels for the second and the third of [`BLADES`].
const NARROW: [f32; 2] = [90.0, 40.0];
/// How many times [`NARROW`] a blade is on screen when it starts to take the shape of the next
/// coarser level.
const MORPH: f32 = 1.6;

/// How coarse a blade `pixels` high on screen is: the level of [`BLADES`] it is drawn with, plus
/// how far it has taken the shape of the next.
fn coarseness(pixels: f32) -> f32 {
    NARROW
        .iter()
        .map(|limit| ((limit * MORPH - pixels) / (limit * (MORPH - 1.0))).clamp(0.0, 1.0))
        .sum()
}

/// A piece of ground to sow grass on.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    /// Its lowest x and z in metres.
    pub low: [f32; 2],
    /// Its highest x and z.
    pub high: [f32; 2],
    /// The height of the ground at an x and z, or `None` where no grass grows. It is called for a
    /// grid of points up to 4 m apart; between them, the ground is taken as smooth.
    pub height: &'a dyn Fn(f32, f32) -> Option<f32>,
}

/// A square of grass on the GPU. Mirrors `TileIn` in `shaders/grass.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Tile {
    /// Its lowest x and z, and its size.
    place: [f32; 3],
    /// Its random numbers.
    key: u32,
    /// The height of the ground at its corners.
    corners: [f32; 4],
    /// Where the grass grows at its corners, one bit each, in the order of `corners`: the
    /// blades follow the border between them, not the edges of the tile.
    cover: u32,
    /// Set for each frame: how coarse its blades are, from 0 for the finest of [`BLADES`] to 2
    /// for the coarsest, and the detail that the distances are divided by.
    lod: [f32; 2],
}

impl Tile {
    /// The box around it, with grass up to `height` high.
    fn bounds(&self, height: f32) -> [Vec3; 2] {
        let [x, z, size] = self.place;
        let low = self.corners.into_iter().fold(f32::MAX, f32::min);
        let high = self.corners.into_iter().fold(f32::MIN, f32::max);

        [
            Vec3::new(x, low, z),
            Vec3::new(x + size, high + height, z + size),
        ]
    }

    /// The layout as instance attributes.
    const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: size_of::<Self>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Uint32,
            2 => Float32x4,
            3 => Uint32,
            4 => Float32x2
        ],
    };
}

/// A kind of grass. Mirrors `Params` in `shaders/grass.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    /// Height, its spread, width, bend.
    shape: [f32; 4],
    /// Colour of the tips, and clumping.
    leaf: [f32; 4],
    /// Colour near the ground, and whether this is pixel art.
    shade: [f32; 4],
    /// Colour of dry blades, and their share.
    accent: [f32; 4],
    /// Movement, blades per tile, and the distances where thinning starts and ends.
    more: [f32; 4],
}

impl Params {
    /// The settings of `species` with `blades` per tile.
    fn new(species: &Species, growth: &Grass, finish: Finish, blades: u32) -> Self {
        let palette = &species.palette;
        let with = |color, w| {
            let [r, g, b] = linear(color);
            [r, g, b, w]
        };
        let is_pixel = finish == Finish::Pixel;
        let height = growth.height.clamp(0.0, 10.0);
        let [near, far] = reach(growth);

        Self {
            shape: [
                height,
                growth.height_spread.clamp(0.0, 1.0),
                growth.width.clamp(0.0, 1.0) * if is_pixel { 1.7 } else { 1.0 },
                growth.bend.clamp(0.0, 1.0),
            ],
            leaf: with(palette.leaf, growth.clumping.clamp(0.0, 1.0)),
            shade: with(palette.shade, f32::from(is_pixel)),
            accent: with(palette.accent, palette.accent_share.clamp(0.0, 1.0)),
            more: [species.wind.sway.clamp(0.0, 1.0), float(blades), near, far],
        }
    }
}

/// The distances up to which all blades of a grass are drawn, and at which the last vanish.
pub(super) fn reach(growth: &Grass) -> [f32; 2] {
    let height = growth.height.clamp(0.02, 10.0);

    [2.5 + height * 4.5, 60.0 + height * 190.0]
}

/// The share of blades to draw at a distance. The same as `kept` in `shaders/grass.wgsl`.
fn kept(distance: f32, [near, far]: [f32; 2]) -> f32 {
    let thin = (near / distance.max(1e-3)).min(1.0);

    thin * thin.sqrt() * (1.0 - math::smoothstep(0.7, 1.0, distance / far))
}

/// A kind of grass in [`Plants`](super::Plants), sown in squares by a [`Landscape`](super::Landscape).
#[derive(Clone, Copy, Debug)]
pub struct LawnId(usize);

/// Tiles that come and go together.
struct Patch {
    /// The tiles.
    tiles: Vec<Tile>,
    /// The middle of the ball around them.
    center: Vec3,
    /// The radius of that ball.
    radius: f32,
}

impl Patch {
    /// A patch of `tiles` with grass up to `height` high.
    fn new(tiles: Vec<Tile>, height: f32) -> Option<Self> {
        let boxes = tiles.iter().map(|tile| tile.bounds(height));
        let [low, high] = boxes.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;

        Some(Self {
            tiles,
            center: (low + high) * 0.5,
            radius: (high - low).length() * 0.5,
        })
    }
}

/// Some grass.
struct Lawn {
    /// Its tiles.
    patches: BTreeMap<[i32; 2], Patch>,
    /// Its random numbers.
    key: Key,
    /// Edge of a tile.
    size: f32,
    /// Height of the grass.
    height: f32,
    /// Width of a blade.
    width: f32,
    /// Blades per tile.
    blades: u32,
    /// See [`reach`].
    reach: [f32; 2],
    /// Bind group 2.
    bind_group: wgpu::BindGroup,
}

/// A draw of some tiles.
struct Draw {
    /// The lawn.
    lawn: usize,
    /// The level of detail in [`BLADES`].
    level: usize,
    /// Number of blades per tile.
    blades: u32,
    /// The tiles in the instance buffer.
    tiles: Range<u32>,
}

/// All grass.
pub(super) struct Lawns {
    /// The layout of bind group 2.
    layout: wgpu::BindGroupLayout,
    /// The triangles of [`MAX_BLADES`] blades for each of [`BLADES`].
    indices: [wgpu::Buffer; 3],
    /// The grass.
    all: Vec<Lawn>,
    /// The tiles of this frame.
    tiles: GrowBuffer<Tile>,
    /// The draws of this frame.
    draws: Vec<Draw>,
}

impl Lawns {
    /// No grass yet.
    pub fn new(device: &wgpu::Device) -> Self {
        let indices = BLADES.map(|blade| {
            let all: Vec<u32> = (0..MAX_BLADES)
                .flat_map(|i| blade.iter().map(move |v| i * STRIDE + v))
                .collect();
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fauna.blades"),
                contents: bytemuck::cast_slice(&all),
                usage: wgpu::BufferUsages::INDEX,
            })
        });

        Self {
            layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("fauna.grass"),
                entries: &[uniform_entry(0), uniform_entry(1)],
            }),
            indices,
            all: Vec::new(),
            tiles: GrowBuffer::new(device, "fauna.tiles"),
            draws: Vec::new(),
        }
    }

    /// The layout of bind group 2.
    pub const fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The layout of the instances.
    pub const INSTANCE: wgpu::VertexBufferLayout<'static> = Tile::LAYOUT;

    /// Remove all grass.
    pub fn clear(&mut self) {
        self.all.clear();
        self.draws.clear();
    }

    /// Sow grass on `field`.
    pub fn sow(
        &mut self,
        gfx: &Graphics,
        globals: &wgpu::Buffer,
        kind: (&Species, Finish),
        seed: Seed,
        field: &Field<'_>,
    ) {
        let width = (field.high[0] - field.low[0]).max(0.01);
        if let Some(LawnId(id)) = self.add(gfx, globals, kind, seed, width) {
            let lawn = &mut self.all[id];
            let tiles = tiles(field, lawn.size, lawn.key, &|_, _| true);
            lawn.patches
                .extend(Patch::new(tiles, lawn.height).map(|patch| ([0, 0], patch)));
        }
    }

    /// Add a kind of grass, without sowing any. `width` is the first edge of the field, or infinite
    /// for patches.
    pub fn add(
        &mut self,
        gfx: &Graphics,
        globals: &wgpu::Buffer,
        (species, finish): (&Species, Finish),
        seed: Seed,
        width: f32,
    ) -> Option<LawnId> {
        let Habit::Grass(growth) = &species.habit else {
            return None;
        };
        let density =
            growth.density.clamp(0.1, 20_000.0) * if finish == Finish::Pixel { 0.5 } else { 1.0 };
        let size = (float(MAX_BLADES) / density).sqrt().min(MAX_TILE);
        // Whole tiles along the first edge, so that small fields have some as well.
        let size = if width.is_finite() {
            width / float(math::round(width / size + 0.49, MAX_TILES).max(1))
        } else {
            size
        };
        let blades = math::round(density * size * size, MAX_BLADES).max(1);
        let params = uniform_buffer(gfx.device(), "fauna.grass", size_of::<Params>());
        let values = Params::new(species, growth, finish, blades);
        gfx.queue()
            .write_buffer(&params, 0, bytemuck::bytes_of(&values));
        let bind_group = gfx.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.grass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params.as_entire_binding(),
                },
            ],
        });
        self.all.push(Lawn {
            patches: BTreeMap::new(),
            key: Key::new(seed),
            size,
            height: values.shape[0],
            width: values.shape[2],
            blades,
            reach: reach(growth),
            bind_group,
        });

        Some(LawnId(self.all.len() - 1))
    }

    /// The edge of a patch, and the distance at which the last blades vanish.
    pub fn extent(&self, LawnId(id): LawnId) -> [f32; 2] {
        let lawn = &self.all[id];

        [lawn.size * float(PATCH), lawn.reach[1]]
    }

    /// Sow a patch of a lawn on the ground with the given `height`, on the tiles where it `grows`.
    pub fn sow_patch(
        &mut self,
        LawnId(id): LawnId,
        patch: [i32; 2],
        height: &dyn Fn(f32, f32) -> f32,
        grows: &dyn Fn(f32, f32) -> bool,
    ) {
        let Some(lawn) = self.all.get_mut(id) else {
            return;
        };
        let edge = lawn.size * float(PATCH);
        let low = crate::land::corner(patch) * edge;
        let field = Field {
            low: low.to_array(),
            high: (low + edge).to_array(),
            height: &|x, z| Some(height(x, z)),
        };
        let key = patch
            .into_iter()
            .fold(lawn.key, |key, i| key.child(i.cast_unsigned()));
        if let Some(sown) = Patch::new(tiles(&field, lawn.size, key, grows), lawn.height) {
            lawn.patches.insert(patch, sown);
        }
    }

    /// Remove a patch of a lawn.
    pub fn remove(&mut self, LawnId(id): LawnId, patch: [i32; 2]) {
        if let Some(lawn) = self.all.get_mut(id) {
            lawn.patches.remove(&patch);
        }
    }

    /// Choose the tiles to draw. Returns how many blades and triangles that makes.
    pub fn prepare(
        &mut self,
        gfx: &Graphics,
        (view, horizon): (&View, &Horizon),
        detail: f32,
    ) -> [u64; 2] {
        self.draws.clear();
        let mut chosen = Vec::new();
        let mut total = [0, 0];
        for (number, lawn) in self.all.iter().enumerate() {
            let reach = lawn.reach[1] * detail.max(0.1);
            let patches = lawn.patches.values().filter(|p| {
                view.distance(p.center) - p.radius < reach
                    && view.sees(p.center, p.radius)
                    && !horizon.hides_ball(p.center, p.radius)
            });
            let mut seen: Vec<_> = patches
                .flat_map(|patch| &patch.tiles)
                .filter_map(|tile| lawn.look_at(tile, view, detail))
                .collect();
            // Tiles with the same number of blades go into one draw. The nearest are the fullest; they
            // come first, as they hide the others.
            seen.sort_unstable_by_key(|&(level, blades, _)| (level, Reverse(blades)));
            for same in seen.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
                let (level, blades, _) = same[0];
                let start = count(chosen.len());
                chosen.extend(same.iter().map(|&(_, _, tile)| tile));
                let tiles = start..count(chosen.len());
                let drawn = u64::from(blades) * same.len() as u64;
                total[0] += drawn;
                total[1] += drawn * BLADES[level].len() as u64 / 3;
                self.draws.push(Draw {
                    lawn: number,
                    level,
                    blades,
                    tiles,
                });
            }
        }
        self.tiles.write(gfx.device(), gfx.queue(), &chosen);

        total
    }

    /// Draw the chosen tiles. The pipeline and the groups 0 and 1 are set.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.tiles.buffer().slice(..));
        for draw in &self.draws {
            pass.set_bind_group(2, &self.all[draw.lawn].bind_group, &[]);
            pass.set_index_buffer(
                self.indices[draw.level].slice(..),
                wgpu::IndexFormat::Uint32,
            );
            let indices = draw.blades * count(BLADES[draw.level].len());
            pass.draw_indexed(0..indices, 0, draw.tiles.clone());
        }
    }

    /// Whether there is anything to draw.
    pub const fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }
}

impl Lawn {
    /// The level of detail and the number of blades to draw of `tile`, unless none is in view.
    fn look_at(&self, tile: &Tile, view: &View, detail: f32) -> Option<(usize, u32, Tile)> {
        /// Number of steps for the number of blades, so that many tiles share a draw.
        const STEPS: u32 = 16;
        let [low, high] = tile.bounds(self.height);
        let (center, half) = ((low + high) * 0.5, (high - low) * 0.5);
        let distance = (view.distance(center) - half.length()).max(0.0) / detail.max(0.1);
        let share = kept(distance, self.reach);
        if share <= 0.0 || !view.sees(center, half.length() + self.height * 0.5) {
            return None;
        }

        let step = math::round(share * float(STEPS) + 0.5, STEPS).max(1);
        let blades = (self.blades * step).div_ceil(STEPS);
        let pixels = view.pixels(center, half.length(), self.height);
        let level = NARROW.iter().filter(|&&limit| pixels < limit).count();
        let (level, coarse) = if self.width > 0.0 {
            (level, coarseness(pixels))
        } else {
            (2, 2.0)
        };

        Some((
            level,
            blades,
            Tile {
                lod: [coarse, detail.max(0.1)],
                ..*tile
            },
        ))
    }
}

/// The tiles of `field`, with edges of `size` metres, where the grass `grows` at a corner. Each
/// marks the corners where it grows; neighbours share theirs.
fn tiles(field: &Field<'_>, size: f32, key: Key, grows: &dyn Fn(f32, f32) -> bool) -> Vec<Tile> {
    let tiles =
        [0, 1].map(|i| math::round((field.high[i] - field.low[i]) / size + 0.49, MAX_TILES));
    let height = |x: u32, z: u32| {
        (field.height)(
            field.low[0] + float(x) * size,
            field.low[1] + float(z) * size,
        )
    };
    let heights: Vec<_> = (0..=tiles[1])
        .flat_map(|z| (0..=tiles[0]).map(move |x| (x, z)))
        .map(|(x, z)| height(x, z))
        .collect();
    let at = |x: u32, z: u32| heights[index(z * (tiles[0] + 1) + x)].filter(|h| h.is_finite());
    let lawn: Vec<bool> = (0..=tiles[1])
        .flat_map(|z| (0..=tiles[0]).map(move |x| (x, z)))
        .map(|(x, z)| {
            grows(
                field.low[0] + float(x) * size,
                field.low[1] + float(z) * size,
            )
        })
        .collect();
    let cover = |x: u32, z: u32| {
        let grows = |x: u32, z: u32| u32::from(lawn[index(z * (tiles[0] + 1) + x)]);
        grows(x, z) | grows(x + 1, z) << 1 | grows(x, z + 1) << 2 | grows(x + 1, z + 1) << 3
    };

    (0..tiles[1])
        .flat_map(|z| (0..tiles[0]).map(move |x| (x, z)))
        .filter(|&(x, z)| cover(x, z) != 0)
        .filter_map(|(x, z)| {
            Some(Tile {
                place: [
                    field.low[0] + float(x) * size,
                    field.low[1] + float(z) * size,
                    size,
                ],
                key: key.child(x).child(z).child(Purpose::Place as u32).bits(),
                corners: [at(x, z)?, at(x + 1, z)?, at(x, z + 1)?, at(x + 1, z + 1)?],
                cover: cover(x, z),
                lod: [0.0, 1.0],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    #[test]
    fn tiles_meet_and_leave_gaps_where_nothing_grows() {
        let height = |x: f32, z: f32| (x < 7.0).then_some(x * 0.1 + z);
        let field = Field {
            low: [0.0, -4.0],
            high: [10.0, 4.0],
            height: &height,
        };
        let tiles = tiles(&field, 2.0, Key::new(Seed(1)), &|_, _| true);
        assert_eq!(tiles.len(), 3 * 4);
        assert!(tiles.iter().all(|t| t.cover == 0b1111));
        for a in &tiles {
            for b in tiles.iter().filter(|b| {
                Vec2::new(a.place[0] + 2.0 - b.place[0], a.place[1] - b.place[1]).length() < 1e-4
            }) {
                assert_eq!([a.corners[1], a.corners[3]], [b.corners[0], b.corners[2]]);
            }
        }
    }

    #[test]
    fn tiles_on_a_border_mark_where_grass_grows() {
        let height = |_: f32, _: f32| Some(0.0);
        let field = Field {
            low: [0.0, 0.0],
            high: [6.0, 2.0],
            height: &height,
        };
        // Grass up to x = 3: the middle tile is half grown, the last has none.
        let tiles = tiles(&field, 2.0, Key::new(Seed(1)), &|x, _| x < 3.0);
        let covers: Vec<_> = tiles.iter().map(|t| t.cover).collect();
        assert_eq!(covers, [0b1111, 0b0101]);
    }

    #[test]
    fn blades_take_the_shape_of_the_next_level_before_it_comes() {
        for pixels in (1..400).map(|p| float(p) * 0.5) {
            let level = NARROW
                .iter()
                .filter(|&&limit| pixels < limit)
                .fold(0.0, |n, _| n + 1.0);
            let coarse = coarseness(pixels);
            assert!(
                (level..=level + 1.0).contains(&coarse),
                "{pixels} px: level {level}, coarseness {coarse}"
            );
        }
        for limit in NARROW {
            let [before, after] = [limit, limit - 1e-3].map(coarseness);
            assert!(
                (before - after).abs() < 1e-3,
                "{limit} px: {before} to {after}"
            );
        }
    }

    #[test]
    fn grass_thins_out_steadily() {
        let reach = [6.0, 60.0];
        let shares = [0.0, 5.0, 7.0, 20.0, 50.0, 60.0].map(|d| kept(d, reach));
        assert!(shares.is_sorted_by(|a, b| a >= b), "{shares:?}");
        assert_eq!((shares[0], shares[5]), (1.0, 0.0));
    }
}
