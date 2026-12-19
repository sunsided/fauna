//! The picture of the sky that [`super::Atmosphere`] looks up by direction, painted on the GPU
//! whenever the daylight changes, so that the sky can follow the sun as time passes.

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{Graphics, wgpu};
use glam::Vec3;

use super::{full_screen, half};
use crate::math::count;
use crate::sky::{Daylight, TABLE};

/// The shader.
const WGSL: &str = include_str!("../../shaders/sky_view.wgsl");
/// Width and height of each half of the sky view: the sun's and the moon's. Mirrored in
/// `sky_view.wgsl`.
pub(super) const VIEW: [u32; 2] = [128, 64];
/// Its format.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Mirrors `View` in `sky_view.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniform {
    /// Towards the sun, and how much haze scatters per metre at the ground.
    sun: [f32; 4],
    /// How bright the sun is.
    sun_light: [f32; 4],
    /// Towards the moon.
    moon: [f32; 4],
    /// How bright the moon is.
    moon_light: [f32; 4],
    /// The glow of the night.
    glow: [f32; 4],
}

/// The sky view: what the sun lights in its upper half, what the moon lights in its lower half.
pub(super) struct SkyView {
    /// The picture, [`VIEW`] texels twice, one above the other.
    texture: wgpu::Texture,
    /// The table of light let through towards the sun, for the haze in `haze`.
    table: wgpu::Texture,
    /// The [`Uniform`].
    uniform: wgpu::Buffer,
    /// The uniform and the table.
    bind_group: wgpu::BindGroup,
    /// Paints the picture.
    pipeline: wgpu::RenderPipeline,
    /// The haze the table is for.
    haze: Option<f32>,
}

impl SkyView {
    /// A sky view for `device`, black until [`Self::paint`].
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let picture = texture(
            device,
            [VIEW[0], VIEW[1] * 2],
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let [heights, angles] = TABLE;
        let table = texture(
            device,
            [angles, heights],
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fauna.sky_view"),
            size: u64::from(count(size_of::<Uniform>())),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = layout(device);
        let bind_group = bind_group(device, &layout, &uniform, &table);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky_view.wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipeline = full_screen(
            device,
            &module,
            &[&layout],
            "fs_view",
            FORMAT,
            wgpu::MultisampleState::default(),
            None,
        );

        Self {
            texture: picture,
            table,
            uniform,
            bind_group,
            pipeline,
            haze: None,
        }
    }

    /// The picture, to sample.
    pub(super) fn view(&self) -> wgpu::TextureView {
        self.texture
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Paint the sky of `daylight`.
    pub(super) fn paint(&mut self, gfx: &Graphics, daylight: &Daylight) {
        let haze = daylight.haze_scatter();
        if self.haze != Some(haze) {
            let texels: Vec<u16> = daylight
                .transmittance()
                .iter()
                .flat_map(|c| [c.x, c.y, c.z, 1.0])
                .map(half)
                .collect();
            gfx.queue().write_texture(
                self.table.as_image_copy(),
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TABLE[1] * 8),
                    rows_per_image: Some(TABLE[0]),
                },
                self.table.size(),
            );
            self.haze = Some(haze);
        }
        let [(sun, sun_light, glow), (moon, moon_light, _)] = daylight.lights();
        let row = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        let uniform = Uniform {
            sun: row(sun, haze),
            sun_light: row(sun_light, 0.0),
            moon: row(moon, 0.0),
            moon_light: row(moon_light, 0.0),
            glow: row(glow, 0.0),
        };
        gfx.queue()
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));

        let mut encoder = gfx
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fauna.sky_view"),
            });
        let target = self.view();
        let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fauna.sky_view"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        render.set_pipeline(&self.pipeline);
        render.set_bind_group(0, &self.bind_group, &[]);
        render.draw(0..3, 0..1);
        drop(render);
        gfx.queue().submit([encoder.finish()]);
    }
}

/// A texture of `size` in [`FORMAT`].
fn texture(device: &wgpu::Device, size: [u32; 2], usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.sky_view"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage,
        view_formats: &[],
    })
}

/// The uniform, the `table` and a sampler for it, in `layout`.
fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    table: &wgpu::Texture,
) -> wgpu::BindGroup {
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("fauna.sky_view.table"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let table = table.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fauna.sky_view"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&table),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    })
}

/// The layout of the uniform, the table and its sampler.
fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let stage = wgpu::ShaderStages::FRAGMENT;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.sky_view"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: stage,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: stage,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: stage,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}
