//! Impostors: pictures of a plant from many directions, to show in its place when it is far away
//! (Brucks, "Octahedral Impostors", 2018).

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{Graphics, wgpu};
use glam::Vec3;

use super::Instance;
use super::look::{uniform_buffer, uniform_entry};
use super::mesh::{GpuMesh, GrowBuffer, INSTANCE, Part, VERTEX};
use super::pipeline::BAKE_WGSL;
use crate::math::{float, index};
use crate::mesh::{Finish, PlantMesh};

/// Views along an edge of the grid. Mirrors `VIEWS` in `shaders/hemi.wgsl`.
const VIEWS: u32 = 8;
/// Number of sizes that the pictures are taken in, each half of the one before.
const MIPS: u32 = 4;
/// The format of the pictures' colours.
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The format of the pictures' normals.
const NORMAL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The format of what else the pictures hold: red is how much light comes through.
const EXTRA: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The depth format while taking pictures.
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Samples per texel.
const SAMPLES: u32 = 4;

/// The size of a picture in texels.
const fn view_size(finish: Finish) -> u32 {
    match finish {
        Finish::Natural => 64,
        Finish::Pixel => 32,
    }
}

/// Mirrors `Params` in `shaders/impostor.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    /// The middle of the ball around the plant, and its radius.
    ball: [f32; 4],
    /// Whether this is pixel art, and the size of a picture.
    look: [f32; 4],
    /// Half the size of the box around the plant along x, y and z, in radii of the ball. The box
    /// has the same middle.
    half: [f32; 4],
}

/// Takes the pictures and knows how to bind them.
pub(super) struct Baker {
    /// Draws a plant into all pictures at once.
    pipeline: wgpu::RenderPipeline,
    /// The layout of bind group 2 for drawing.
    layout: wgpu::BindGroupLayout,
    /// For [`Finish::Natural`] and [`Finish::Pixel`].
    samplers: [wgpu::Sampler; 2],
}

/// A picture in one size while it is taken: its target with several samples, and the result.
struct Target {
    /// The texture with several samples per texel.
    samples: wgpu::TextureView,
    /// The mip level that gets their averages.
    result: wgpu::TextureView,
}

impl Baker {
    /// `species` is the layout of bind group 2 for plants.
    pub fn new(device: &wgpu::Device, species: &wgpu::BindGroupLayout) -> Self {
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("fauna.impostor"),
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..wgpu::SamplerDescriptor::default()
            })
        };

        Self {
            pipeline: pipeline(device, species),
            layout: layout(device),
            samplers: [
                sampler(wgpu::FilterMode::Linear),
                sampler(wgpu::FilterMode::Nearest),
            ],
        }
    }

    /// The layout of bind group 2 for drawing impostors.
    pub const fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Take the pictures of a plant: `mesh`, of which `drawn` is the copy on the GPU, with the bind
    /// group of its `species`. Returns bind group 2 for drawing them.
    pub fn bake(
        &self,
        gfx: &Graphics,
        (mesh, drawn): (&PlantMesh, &GpuMesh),
        species: &wgpu::BindGroup,
        globals: &wgpu::Buffer,
        finish: Finish,
    ) -> wgpu::BindGroup {
        let device = gfx.device();
        let (center, radius) = ball(mesh);
        let size = view_size(finish);
        let textures = [COLOR, NORMAL, EXTRA].map(|format| texture(device, format, size * VIEWS));
        let mut views = GrowBuffer::new(device, "fauna.views");
        views.write(device, gfx.queue(), &view_instances(center, radius));

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("fauna.bake"),
        });
        for mip in 0..MIPS {
            let targets = textures
                .each_ref()
                .map(|texture| Target::new(device, texture, mip));
            let depth = samples_view(device, DEPTH, (size * VIEWS) >> mip);
            let mut pass = begin(&mut encoder, &targets, &depth);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(2, species, &[]);
            pass.set_vertex_buffer(1, views.buffer().slice(..));
            for part in [Part::Stems, Part::Others] {
                drawn.draw(&mut pass, 0..VIEWS * VIEWS, part);
            }
        }
        gfx.queue().submit([encoder.finish()]);

        let params = uniform_buffer(device, "fauna.impostor", size_of::<Params>());
        let values = Params {
            ball: center.extend(radius).to_array(),
            look: [f32::from(finish == Finish::Pixel), float(size), 0.0, 0.0],
            half: (half_box(mesh, center) / radius).extend(0.0).to_array(),
        };
        gfx.queue()
            .write_buffer(&params, 0, bytemuck::bytes_of(&values));

        self.bind(device, globals, &params, textures.each_ref(), finish)
    }

    /// Bind group 2 for drawing the pictures.
    fn bind(
        &self,
        device: &wgpu::Device,
        globals: &wgpu::Buffer,
        params: &wgpu::Buffer,
        textures: [&wgpu::Texture; 3],
        finish: Finish,
    ) -> wgpu::BindGroup {
        let [color, normal, extra] =
            textures.map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
        let sampler = &self.samplers[usize::from(finish == Finish::Pixel)];
        let resources = [
            globals.as_entire_binding(),
            params.as_entire_binding(),
            wgpu::BindingResource::TextureView(&color),
            wgpu::BindingResource::TextureView(&normal),
            wgpu::BindingResource::TextureView(&extra),
            wgpu::BindingResource::Sampler(sampler),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.impostor"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

impl Target {
    /// The target for level `mip` of `texture`.
    fn new(device: &wgpu::Device, texture: &wgpu::Texture, mip: u32) -> Self {
        Self {
            samples: samples_view(device, texture.format(), texture.width() >> mip),
            result: texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            }),
        }
    }
}

/// The ball around a plant: its middle and its radius.
fn ball(mesh: &PlantMesh) -> (Vec3, f32) {
    let center = (mesh.bounds[0] + mesh.bounds[1]) * 0.5;
    let reach = mesh.vertices.iter().map(|v| center.distance(v.pos.into()));

    (center, reach.fold(1e-3, f32::max) * 1.01)
}

/// Half the size of the box around `mesh` with its middle at `center`.
fn half_box(mesh: &PlantMesh, center: Vec3) -> Vec3 {
    let away = mesh.vertices.iter().map(|v| (Vec3::from(v.pos) - center).abs());

    away.fold(Vec3::splat(1e-3), Vec3::max)
}

/// One instance per picture: see `vs_bake` in `shaders/bake.wgsl`.
fn view_instances(center: Vec3, radius: f32) -> Vec<Instance> {
    let mut views = Vec::with_capacity(index(VIEWS * VIEWS));
    for i in 0..VIEWS * VIEWS {
        views.push(Instance {
            pos: center.to_array(),
            scale: radius,
            yaw: float(i % VIEWS),
            fade: float(i / VIEWS),
            random: 0.0,
            level: 0.0,
        });
    }

    views
}

/// The texture for all pictures of a plant.
fn texture(device: &wgpu::Device, format: wgpu::TextureFormat, size: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.impostor"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: MIPS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// A target with several samples per texel.
fn samples_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    size: u32,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.samples"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Start to draw into `targets`, from empty pictures.
fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    targets: &[Target; 3],
    depth: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    let attachments = targets.each_ref().map(|target| {
        Some(wgpu::RenderPassColorAttachment {
            view: &target.samples,
            depth_slice: None,
            resolve_target: Some(&target.result),
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Discard,
            },
        })
    });

    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("fauna.bake"),
        color_attachments: &attachments,
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..wgpu::RenderPassDescriptor::default()
    })
}

/// The pipeline that takes the pictures.
fn pipeline(device: &wgpu::Device, species: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fauna.bake"),
        source: wgpu::ShaderSource::Wgsl(BAKE_WGSL.concat().into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("fauna.bake"),
        bind_group_layouts: &[None, None, Some(species)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("fauna.bake"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_bake"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(VERTEX), Some(INSTANCE)],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: SAMPLES,
            ..wgpu::MultisampleState::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_bake"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(COLOR.into()), Some(NORMAL.into()), Some(EXTRA.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The layout of bind group 2 for drawing impostors.
fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let fragment = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let texture = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.impostor"),
        entries: &[
            uniform_entry(0),
            uniform_entry(1),
            fragment(2, texture),
            fragment(3, texture),
            fragment(4, texture),
            fragment(
                5,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
        ],
    })
}
