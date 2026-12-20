//! Textures and settings of species on the GPU.

use std::sync::LazyLock;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{Graphics, wgpu};
use glam::Vec3;

use super::Settings;
use crate::math::count;
use crate::mesh::Finish;
use crate::species::{BarkKind, Habit, Rgb, Species};
use crate::texture::{Photo, Textures};

/// The most looks to keep. The oldest unused one goes first.
const MAX_LOOKS: usize = 48;

/// What all plants share. Mirrors `Globals` in `shaders/plant.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct Globals {
    /// Direction, strength and gusts of the wind.
    wind: [f32; 4],
    /// Switches.
    debug: [f32; 4],
    /// How much more of the sky's light falls on what faces the light of the scene sideways.
    sky_sides: [f32; 4],
}

/// A species. Mirrors `Params` in `shaders/plant.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    /// Movement in metres, and moss on the bark.
    motion: [f32; 4],
    /// Colour of the moss, and whether this is pixel art.
    moss: [f32; 4],
    /// Gloss, how far up moss grows, 1 if light leaks through the shadow of its crown, and how
    /// much fine grain near bark gets.
    surface: [f32; 4],
}

impl Params {
    /// The settings of `species`.
    fn new(species: &Species, finish: Finish) -> Self {
        let wind = &species.wind;
        let (height, gloss) = match &species.habit {
            Habit::Branching(growth) => (growth.height, 0.04),
            Habit::Flower(growth) => (growth.height, 0.03),
            // Ivy and Monstera have waxy leaves.
            Habit::Climber(growth) => (growth.leaf_size * 3.0, 0.12),
            // Caps shine a little.
            Habit::Mushroom(growth) => (growth.height, 0.08),
            // Waxy skin.
            Habit::Cactus(growth) => (growth.height, 0.2),
            Habit::Moss(_) | Habit::Grass(_) => (0.0, 0.0),
        };
        let size = if height.is_finite() {
            height.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let [r, g, b] = linear([0.30, 0.40, 0.12]);
        let is_pixel = finish == Finish::Pixel;
        let has_crown = matches!(species.habit, Habit::Branching(_));
        // Spines must not repeat at a smaller size.
        let grain = match species.bark.kind {
            BarkKind::Furrowed => 1.0,
            BarkKind::Ringed => 0.7,
            // Small plates on big ones would look like a net.
            BarkKind::Scaly => 0.3,
            BarkKind::Papery | BarkKind::Smooth => 0.4,
            BarkKind::Spiny => 0.0,
        };

        Self {
            motion: [
                wind.sway * size * 0.12,
                wind.branch * size * 0.035,
                wind.flutter * size.sqrt() * 0.035,
                species.bark.moss.clamp(0.0, 1.0),
            ],
            moss: [r, g, b, f32::from(is_pixel)],
            surface: [
                if is_pixel { 0.0 } else { gloss },
                size * 0.22,
                f32::from(u8::from(has_crown && !is_pixel)),
                if is_pixel { 0.0 } else { grain },
            ],
        }
    }
}

/// An sRGB colour as linear light.
pub(super) fn linear(color: Rgb) -> Rgb {
    color.map(|c| crate::math::powf(c, 2.2))
}

/// The textures and settings of one species.
struct Look {
    /// What it was made for.
    species: Species,
    /// The finish it was made for.
    finish: Finish,
    /// Bind group 2.
    bind_group: wgpu::BindGroup,
    /// The colour and the normal textures.
    views: [wgpu::TextureView; 2],
}

/// The looks of all species.
pub(super) struct Looks {
    /// The looks made so far. Their numbers stay.
    all: Vec<Look>,
    /// The layout of bind group 2.
    layout: wgpu::BindGroupLayout,
    /// The [`Globals`].
    globals: wgpu::Buffer,
    /// For [`Finish::Natural`] and [`Finish::Pixel`].
    samplers: [wgpu::Sampler; 2],
}

impl Looks {
    /// No looks yet.
    pub fn new(device: &wgpu::Device) -> Self {
        let globals = uniform_buffer(device, "fauna.globals", size_of::<Globals>());
        let samplers = [
            // More than 2x costs a sixth of the plants' time in a far forest for little gain.
            sampler(device, wgpu::FilterMode::Linear, 2),
            sampler(device, wgpu::FilterMode::Nearest, 1),
        ];

        Self {
            all: Vec::new(),
            layout: layout(device),
            globals,
            samplers,
        }
    }

    /// The layout of bind group 2.
    pub const fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The buffer with what all plants share.
    pub const fn globals(&self) -> &wgpu::Buffer {
        &self.globals
    }

    /// Bind group 2 for look number `i`.
    pub fn bind_group(&self, i: usize) -> &wgpu::BindGroup {
        &self.all[i].bind_group
    }

    /// Forget all looks if there are many. Only valid while nothing uses their numbers.
    pub fn trim(&mut self) {
        if self.all.len() > MAX_LOOKS {
            self.all.clear();
        }
    }

    /// The number of the look of `species`, which is made if it is new.
    pub fn add(&mut self, gfx: &Graphics, species: &Species, finish: Finish) -> usize {
        let known = self
            .all
            .iter()
            .position(|l| l.finish == finish && l.species == *species);
        if let Some(i) = known {
            return i;
        }

        // Textures only depend on some of the settings.
        let painted = self
            .all
            .iter()
            .find(|l| l.finish == finish && same_paint(&l.species, species));
        let views = painted.map_or_else(|| paint(gfx, species, finish), |look| look.views.clone());
        let params = uniform_buffer(gfx.device(), "fauna.species", size_of::<Params>());
        gfx.queue().write_buffer(
            &params,
            0,
            bytemuck::bytes_of(&Params::new(species, finish)),
        );
        let bind_group = self.bind(gfx.device(), &params, &views, finish);
        self.all.push(Look {
            species: species.clone(),
            finish,
            bind_group,
            views,
        });

        self.all.len() - 1
    }

    /// Bind group 2 with the given settings and textures.
    fn bind(
        &self,
        device: &wgpu::Device,
        params: &wgpu::Buffer,
        views: &[wgpu::TextureView; 2],
        finish: Finish,
    ) -> wgpu::BindGroup {
        let sampler = &self.samplers[usize::from(finish == Finish::Pixel)];
        let resources = [
            self.globals.as_entire_binding(),
            params.as_entire_binding(),
            wgpu::BindingResource::TextureView(&views[0]),
            wgpu::BindingResource::TextureView(&views[1]),
            wgpu::BindingResource::Sampler(sampler),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.species"),
            layout: &self.layout,
            entries: &entries,
        })
    }

    /// Send the settings of this frame to the GPU. `samples` is the number per pixel.
    pub fn update(
        &self,
        queue: &wgpu::Queue,
        (settings, sky_sides): (&Settings, Vec3),
        samples: u32,
    ) {
        let [x, z] = settings.wind.direction;
        let length = (x * x + z * z).sqrt().max(1e-6);
        let globals = Globals {
            wind: [
                x / length,
                z / length,
                settings.wind.strength,
                settings.wind.gusts,
            ],
            debug: [
                f32::from(settings.show_levels),
                crate::math::float(samples),
                settings.shadow_reach * super::IMPOSTOR_SHADOWS,
                0.0,
            ],
            sky_sides: sky_sides.extend(0.0).to_array(),
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
    }
}

/// Whether two species have the same textures.
fn same_paint(a: &Species, b: &Species) -> bool {
    a.leaf.shape == b.leaf.shape
        && a.leaf.sprig == b.leaf.sprig
        && (a.leaf.width - b.leaf.width).abs() < 1e-6
        && a.bark == b.bark
        && a.palette == b.palette
        && std::mem::discriminant(&a.habit) == std::mem::discriminant(&b.habit)
}

/// The photo of bark that stands in for the painted `kind`, if there is one: from
/// `assets/textures`, baked by `tools/bake`.
fn bark_photo(kind: BarkKind) -> Option<&'static Photo> {
    static OAK: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/oak_bark.png")));
    static PINE: LazyLock<Photo> =
        LazyLock::new(|| decode(include_bytes!("../../assets/textures/pine_bark.png")));

    match kind {
        BarkKind::Furrowed => Some(&OAK),
        BarkKind::Scaly => Some(&PINE),
        BarkKind::Papery | BarkKind::Ringed | BarkKind::Smooth | BarkKind::Spiny => None,
    }
}

/// The square `png` from `assets/textures`.
fn decode(png: &[u8]) -> Photo {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("the baked textures are PNGs")
        .into_rgba8();
    debug_assert_eq!(
        image.width(),
        image.height(),
        "the baked textures are square"
    );

    Photo {
        size: image.width(),
        texels: image.pixels().map(|texel| texel.0).collect(),
    }
}

/// Paint and upload the textures of `species`.
fn paint(gfx: &Graphics, species: &Species, finish: Finish) -> [wgpu::TextureView; 2] {
    let photo = bark_photo(species.bark.kind).filter(|_| finish == Finish::Natural);
    let textures = Textures::paint_with_bark(species, finish, photo);
    let upload = |levels: &[Vec<u8>], format| {
        let texture = gfx.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("fauna.texture"),
            size: wgpu::Extent3d {
                width: textures.size,
                height: textures.size,
                depth_or_array_layers: textures.layers,
            },
            mip_level_count: count(levels.len()),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, bytes) in (0..).zip(levels) {
            write_level(gfx.queue(), &texture, level, bytes);
        }

        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        })
    };

    [
        upload(&textures.color, wgpu::TextureFormat::Rgba8UnormSrgb),
        upload(&textures.normal, wgpu::TextureFormat::Rgba8Unorm),
    ]
}

/// Write all layers of one mip level.
fn write_level(queue: &wgpu::Queue, texture: &wgpu::Texture, level: u32, bytes: &[u8]) {
    let edge = (texture.width() >> level).max(1);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(edge * 4),
            rows_per_image: Some(edge),
        },
        wgpu::Extent3d {
            width: edge,
            height: edge,
            depth_or_array_layers: texture.depth_or_array_layers(),
        },
    );
}

/// A sampler that repeats.
fn sampler(device: &wgpu::Device, filter: wgpu::FilterMode, anisotropy: u16) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("fauna.sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if anisotropy > 1 {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        anisotropy_clamp: anisotropy,
        ..wgpu::SamplerDescriptor::default()
    })
}

/// An empty uniform buffer.
pub(super) fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A uniform buffer in a bind group.
pub(super) const fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The layout of bind group 2: two uniform buffers, two texture arrays and a sampler.
fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let entries = [
        uniform_entry(0),
        uniform_entry(1),
        entry(2, texture),
        entry(3, texture),
        entry(4, sampler),
    ];

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.species"),
        entries: &entries,
    })
}
