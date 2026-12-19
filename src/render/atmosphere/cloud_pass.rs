//! The clouds, marched at half the resolution of the scene into a picture that the sky samples:
//! they are soft, and marching them is the dearest part of the sky.

use game_toolkit::prelude::{Graphics, wgpu};

use super::full_screen;

/// The format of the picture: the clouds' light, and how much shows through them.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The picture of the clouds, and what marches them.
pub(super) struct CloudPass {
    /// Marches the clouds.
    pipeline: wgpu::RenderPipeline,
    /// The layout of group 1 of the sky: the picture and its sampler.
    layout: wgpu::BindGroupLayout,
    /// Samples the picture.
    sampler: wgpu::Sampler,
    /// The picture, group 1 of the sky with it, and its size.
    target: (wgpu::Texture, wgpu::BindGroup, [u32; 2]),
}

impl CloudPass {
    /// A pass for `device` with `fs_clouds` of `module`, which reads the atmosphere in group 0 of
    /// `air`.
    pub(super) fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        air: &wgpu::BindGroupLayout,
    ) -> Self {
        let pipeline = full_screen(
            device,
            module,
            &[air],
            "fs_clouds",
            FORMAT,
            wgpu::MultisampleState::default(),
            None,
        );
        let layout = layout(device);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fauna.clouds"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let target = target(device, &layout, &sampler, [1, 1]);

        Self {
            pipeline,
            layout,
            sampler,
            target,
        }
    }

    /// The layout of group 1 of the sky.
    pub(super) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The picture and its sampler, for the fog.
    pub(super) fn picture(&self) -> (wgpu::TextureView, wgpu::Sampler) {
        let view = self
            .target
            .0
            .create_view(&wgpu::TextureViewDescriptor::default());
        (view, self.sampler.clone())
    }

    /// Group 1 of the sky: the picture and its sampler.
    pub(super) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.target.1
    }

    /// March the clouds of the atmosphere in `air` for the scene of `gfx`, at half its size.
    pub(super) fn march(&mut self, gfx: &Graphics, air: &wgpu::BindGroup) {
        let device = gfx.device();
        let (width, height) = gfx.size();
        let size = [width.div_ceil(2).max(1), height.div_ceil(2).max(1)];
        if self.target.2 != size {
            self.target = target(device, &self.layout, &self.sampler, size);
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("fauna.clouds"),
        });
        let view = self
            .target
            .0
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fauna.clouds"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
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
        render.set_bind_group(0, air, &[]);
        render.draw(0..3, 0..1);
        drop(render);
        gfx.queue().submit([encoder.finish()]);
    }
}

/// A picture of `size`, and group 1 of the sky with it.
fn target(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    size: [u32; 2],
) -> (wgpu::Texture, wgpu::BindGroup, [u32; 2]) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.clouds"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fauna.clouds"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (texture, bind_group, size)
}

/// The layout of group 1 of the sky: the picture at binding 2 and its sampler at 3, apart from
/// the bindings of group 1 of the fog in the same shader.
fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.clouds"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}
