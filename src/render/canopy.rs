//! How much of the sky the crowns of plants leave to what grows and lies beneath them.
//!
//! Each frame the shaders light surfaces with the sky as well as the sun. Under a tree, most of
//! the sky is hidden: what is left is the light through the gaps, and some that the leaves let
//! through, green. Shadow maps only know the sun, so [`Canopy`] keeps a map seen from above of
//! how dense the crowns around the camera are, and between which heights. The map wraps around
//! the world: a place at `x`, `z` has its texel at `x / TEXEL`, `z / TEXEL`, modulo [`TEXELS`].
//! Shaders thus need nothing but the texture, which lets a material of the toolkit read it too.

use game_toolkit::prelude::{Graphics, TextureFilter, TextureId, TextureWrap, wgpu};
use glam::{Vec2, Vec3};

use super::Group;
use super::atmosphere::half;
use crate::math;
use crate::mesh::{KIND_MOSS, PlantMesh};

/// Texels along an edge of the map. Mirrors `CANOPY_TEXELS` in `shaders/canopy.wgsl`.
const TEXELS: usize = 512;
/// The edge of a texel in metres. Mirrors `CANOPY_TEXEL` in `shaders/canopy.wgsl`.
const TEXEL: f32 = 1.5;
/// The largest optical depth that the map holds. Mirrors `CANOPY_MOST` in
/// `shaders/canopy.wgsl`.
const MOST: f32 = 16.0;
/// How far the camera may move before the map is made anew, in metres. The shaders fade the map
/// out before its edge by more than this.
const MOVE: f32 = 48.0;
/// Frames to wait before plants that came or went change the map, so that a landscape that is
/// still growing does not make it each frame.
const SETTLE: u32 = 15;
/// Crowns narrower than this, in metres, do not count: flowers and herbs.
const NARROWEST: f32 = 0.35;
/// The weights of the blur, which add up to 16.
const BINOMIAL: [f32; 5] = [1.0, 4.0, 6.0, 4.0, 1.0];

/// The leaves and stems of a plant as the sky sees them, before the plant is scaled and turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Crown {
    /// The middle of the crown, across the ground from the foot.
    middle: Vec2,
    /// The radius of a disc as wide as the crown.
    radius: f32,
    /// The height below which only a tenth of the leaves are.
    base: f32,
    /// The height of the top.
    top: f32,
    /// The optical depth through the middle: the area of the leaves and stems seen from above, per
    /// area of the disc, twice as much in the middle as on average and none at the edge.
    depth: f32,
}

impl Crown {
    /// The crown of `mesh`, if it has one that hides any sky.
    pub fn new(mesh: &PlantMesh) -> Option<Self> {
        // Each triangle as its area seen from above, its middle, and its height.
        let triangles: Vec<(f32, Vec3)> = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| {
                let corner = |i: u32| &mesh.vertices[i as usize];
                // Moss lies on the bark and hides nothing of its own.
                if corner(t[0]).normal[3] == KIND_MOSS {
                    return None;
                }
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(corner(i).pos));
                let (ab, ac) = (b - a, c - a);
                let area = 0.5 * (ab.x * ac.z - ab.z * ac.x).abs();
                Some((area, (a + b + c) / 3.0))
            })
            .filter(|(area, _)| *area > 0.0)
            .collect();
        let total: f32 = triangles.iter().map(|(area, _)| area).sum();
        if total < 1e-4 {
            return None;
        }

        let sum = |f: &dyn Fn(Vec3) -> Vec2| -> Vec2 {
            triangles.iter().map(|&(area, p)| f(p) * area).sum::<Vec2>() / total
        };
        let middle = sum(&|p| Vec2::new(p.x, p.z));
        // A disc of radius r has a mean square distance of r² / 2 from its middle.
        let spread = sum(&|p| Vec2::splat(Vec2::new(p.x, p.z).distance_squared(middle))).x;
        let radius = (2.0 * spread).sqrt().max(0.2);

        let mut heights: Vec<(f32, f32)> = triangles.iter().map(|&(area, p)| (p.y, area)).collect();
        heights.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut below = 0.0;
        let base = heights
            .iter()
            .find(|&&(_, area)| {
                below += area;
                below >= 0.1 * total
            })
            .map_or(0.0, |&(y, _)| y);

        Some(Self {
            middle,
            radius,
            base,
            top: mesh.bounds[1].y.max(base + 0.1),
            depth: 2.0 * total / (std::f32::consts::PI * radius * radius),
        })
    }
}

/// The map of crowns around the camera, on the GPU.
pub(super) struct Canopy {
    /// The map: in each texel 1 minus the optical depth over [`MOST`], and the heights of the base
    /// and of the top, times that depth, so that blending texels keeps them right.
    texture: wgpu::Texture,
    /// Its layout as bind group 3 of the plants' pipelines.
    layout: wgpu::BindGroupLayout,
    /// The map as bind group 3.
    bind_group: wgpu::BindGroup,
    /// The map in the toolkit, for materials, once asked for.
    id: Option<TextureId>,
    /// The texel in the middle of the map, once it is made.
    made_for: Option<[i32; 2]>,
    /// Frames since plants came or went, if they did since the map was made.
    changed: Option<u32>,
    /// Optical depth, and base and top times it, of each texel: scratch.
    texels: Vec<[f32; 3]>,
}

impl Canopy {
    /// An open sky.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let texture = map(device);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fauna.canopy"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // The grass looks up where it grows.
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fauna.canopy"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.canopy"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let canopy = Self {
            texture,
            layout,
            bind_group,
            id: None,
            made_for: None,
            changed: None,
            texels: vec![[0.0; 3]; TEXELS * TEXELS],
        };
        canopy.upload(queue);

        canopy
    }

    /// The layout of bind group 3.
    pub const fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The map as bind group 3.
    pub const fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// The map as a texture of the toolkit, for a material to sample.
    pub fn texture(&mut self, gfx: &mut Graphics) -> TextureId {
        if let Some(id) = self.id {
            return id;
        }
        let view = self
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let id = gfx.register_texture(self.texture.clone(), view, Some("fauna.canopy"));
        gfx.set_texture_filter(id, TextureFilter::Linear);
        gfx.set_texture_wrap(id, TextureWrap::Repeat);
        self.id = Some(id);

        id
    }

    /// Note that plants came or went.
    pub const fn touch(&mut self) {
        if self.changed.is_none() {
            self.changed = Some(0);
        }
    }

    /// The share of the sky that the crowns around `eye`, within a few metres, let through to it:
    /// what `canopy_open` in `canopy.wgsl` finds there, on average.
    pub fn open_at(&self, eye: Vec3) -> f32 {
        let middle = [eye.x, eye.z].map(texel);
        let around = (-2..=2).flat_map(|z| (-2..=2).map(move |x| [x, z]));
        let open = around.map(|[x, z]| {
            let [depth, base, top] = self.texels[index(middle[0] + x, middle[1] + z)];
            if depth < 1e-3 {
                return 1.0;
            }
            let (base, top) = (base / depth, top / depth);
            let above = ((top - eye.y) / (top - base).max(0.5)).clamp(0.0, 1.0);
            0.12 + 0.88 * math::exp(-0.35 * depth * above)
        });

        open.sum::<f32>() / 25.0
    }

    /// Make the map anew if the camera at `eye` has moved far, or plants came or went a while ago.
    pub fn update(&mut self, queue: &wgpu::Queue, eye: Vec3, groups: &[Group]) {
        let middle = [eye.x, eye.z].map(|v| texel(v + 0.5 * TEXEL));
        let has_moved = self.made_for.is_none_or(|made| {
            let far = |i: usize| metres((middle[i] - made[i]).abs());
            far(0).max(far(1)) > MOVE
        });
        let has_settled = self.changed.is_some_and(|frames| frames >= SETTLE);
        if let Some(frames) = &mut self.changed {
            *frames += 1;
        }
        if !has_moved && !has_settled {
            return;
        }

        self.made_for = Some(middle);
        self.changed = None;
        self.texels.fill([0.0; 3]);
        for group in groups {
            for cells in group.patches.values() {
                for (variant, instance) in cells.feet() {
                    if let Some(crown) = group.variants[variant].crown {
                        self.add(&crown, instance, middle);
                    }
                }
            }
        }
        self.blur();
        self.upload(queue);
    }

    /// Add the crown of the plant at `instance`, if it is on the map around the texel `middle`.
    fn add(&mut self, crown: &Crown, instance: &super::Instance, middle: [i32; 2]) {
        let scale = instance.scale;
        let radius = crown.radius * scale;
        if radius < NARROWEST {
            return;
        }
        let (s, c) = math::sin_cos(instance.yaw);
        let m = crown.middle;
        let turned = Vec2::new(c * m.x + s * m.y, c * m.y - s * m.x);
        let at = Vec2::new(instance.pos[0], instance.pos[2]) + turned * scale;
        let half = math::count(TEXELS / 2).cast_signed();
        let first = [at.x, at.y].map(|v| texel(v - radius));
        let last = [at.x, at.y].map(|v| texel(v + radius));
        let is_on = |i: usize| first[i] > middle[i] - half && last[i] < middle[i] + half;
        if !is_on(0) || !is_on(1) {
            return;
        }

        let [base, top] = [crown.base, crown.top].map(|h| instance.pos[1] + h * scale);
        for z in first[1]..=last[1] {
            for x in first[0]..=last[0] {
                let place = Vec2::new(metres(x), metres(z)) + 0.5 * TEXEL;
                let share = 1.0 - place.distance_squared(at) / (radius * radius);
                if share > 0.0 {
                    let depth = crown.depth * share;
                    let t = &mut self.texels[index(x, z)];
                    *t = [t[0] + depth, t[1] + base * depth, t[2] + top * depth];
                }
            }
        }
    }

    /// Soften the map: the sky that a place sees is not only the one straight above.
    fn blur(&mut self) {
        let mut row = vec![[0.0; 3]; TEXELS];
        for pass in 0..2 {
            for line in 0..TEXELS {
                let at = |i: usize| {
                    if pass == 0 {
                        line * TEXELS + i
                    } else {
                        i * TEXELS + line
                    }
                };
                for (i, out) in row.iter_mut().enumerate() {
                    let take = |o: usize| self.texels[at((i + o) % TEXELS)];
                    let taps = [TEXELS - 2, TEXELS - 1, 0, 1, 2].map(take);
                    *out = std::array::from_fn(|k| {
                        let sum: f32 = taps.iter().zip(BINOMIAL).map(|(t, w)| t[k] * w).sum();
                        sum / 16.0
                    });
                }
                for (i, value) in row.iter().enumerate() {
                    self.texels[at(i)] = *value;
                }
            }
        }
    }

    /// Send the map to the GPU.
    fn upload(&self, queue: &wgpu::Queue) {
        let bytes: Vec<u16> = self
            .texels
            .iter()
            .flat_map(|&[depth, base, top]| {
                [
                    half(1.0 - (depth / MOST).min(1.0)),
                    signed_half(base),
                    signed_half(top),
                    half(1.0),
                ]
            })
            .collect();
        queue.write_texture(
            self.texture.as_image_copy(),
            bytemuck::cast_slice(&bytes),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(math::count(TEXELS * 8)),
                rows_per_image: None,
            },
            self.texture.size(),
        );
    }
}

/// The texture of the map.
fn map(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.canopy"),
        size: wgpu::Extent3d {
            width: math::count(TEXELS),
            height: math::count(TEXELS),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The texel at `v` metres along an edge, not yet wrapped.
fn texel(v: f32) -> i32 {
    #[expect(clippy::cast_possible_truncation, reason = "the world is far smaller")]
    let texel = (v / TEXEL).floor() as i32;

    texel
}

/// Where the texel `texel` starts, in metres along an edge.
fn metres(texel: i32) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "the world is far smaller")]
    let metres = texel as f32 * TEXEL;

    metres
}

/// The place in the map of the texel `x`, `z`, wrapped.
fn index(x: i32, z: i32) -> usize {
    let n = math::count(TEXELS).cast_signed();
    let wrap = |v: i32| v.rem_euclid(n).unsigned_abs() as usize;

    wrap(z) * TEXELS + wrap(x)
}

/// `x` as a half float, negative ones too.
fn signed_half(x: f32) -> u16 {
    if x < 0.0 { 0x8000 | half(-x) } else { half(x) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{KIND_LEAF, Vertex};

    /// A flat square of `size` metres at `height`, of small square leaves side by side.
    fn square(size: f32, height: f32) -> PlantMesh {
        const N: u32 = 16;
        let corner = |x: f32, z: f32| Vertex {
            pos: [x, height, z],
            normal: [0, 127, 0, KIND_LEAF],
            uv: [0; 2],
            wind: [0; 4],
            tint: [0; 4],
        };
        let (h, step) = (size / 2.0, size / math::float(N));
        let mut mesh = PlantMesh {
            bounds: [Vec3::new(-h, 0.0, -h), Vec3::new(h, height, h)],
            ..PlantMesh::default()
        };
        for i in 0..N * N {
            let (x, z) = (math::float(i % N) * step - h, math::float(i / N) * step - h);
            let first = math::count(mesh.vertices.len());
            mesh.vertices.extend([
                corner(x, z),
                corner(x + step, z),
                corner(x + step, z + step),
                corner(x, z + step),
            ]);
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
        }

        mesh
    }

    #[test]
    fn a_crown_is_as_wide_and_as_high_as_its_leaves() {
        let crown = Crown::new(&square(4.0, 3.0)).expect("has leaves");
        // A square of 4 m has a mean square distance of 8/3 m² from its middle.
        assert!(
            (crown.radius - (16.0_f32 / 3.0).sqrt()).abs() < 0.02,
            "{}",
            crown.radius
        );
        assert!(crown.middle.length() < 1e-4);
        assert!((crown.base - 3.0).abs() < 1e-4 && (crown.top - 3.0).abs() < 0.11);
        let disc = std::f32::consts::PI * crown.radius * crown.radius;
        assert!((crown.depth - 2.0 * 16.0 / disc).abs() < 0.02);
    }

    #[test]
    fn texels_wrap_around_the_world() {
        let n = math::count(TEXELS).cast_signed();
        assert_eq!(index(0, 0), index(n, -n));
        assert_eq!(index(-1, 0), TEXELS - 1);
    }

    #[test]
    fn negative_heights_keep_their_sign() {
        assert_eq!(signed_half(-2.0), 0x8000 | half(2.0));
        assert_eq!(signed_half(0.5), half(0.5));
    }
}
