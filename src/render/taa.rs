//! Temporal antialiasing (TAA): smooth edges by gathering several frames into one, for much less
//! than several samples per pixel cost where leaves overlap. Each frame the camera moves by a
//! fraction of a pixel ([`Taa::jitter`]); the effect blends the new frame into the frames before,
//! followed along the toolkit's motion vectors ([`PostPass::motion`]) and held to the colours
//! around each pixel, so that what moves leaves no trail.
//!
//! The motion vectors follow the camera only over plants, so leaves in the wind blur a little.
//! Where the toolkit has no motion vectors or depth (WebGL2), the effect passes the scene through
//! and the camera holds still.
//!
//! It can also grade the picture on its way out ([`Taa::set_look`]), which spares the pass of a
//! [`super::Grade`].

use std::cell::Cell;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{
    Camera3D, Graphics, PostEffect, PostEffectId, PostPass, PostStage, wgpu,
};

use super::grade::{Look, Uniform as LookUniform};
use super::jitter::{Jitter, shift_for};
use crate::math::float;

/// The shader, after the look it grades with.
const WGSL: &str = concat!(
    include_str!("../shaders/grade_look.wgsl"),
    include_str!("../shaders/taa.wgsl")
);

/// The share of a new frame in the picture: lower is smoother and slower to follow change.
const BLEND: f32 = 0.1;

/// TAA over the 3D scene. Make it with [`Self::new`] after the scene effects whose result it
/// should smooth (the fog) and before those that only colour it (the grade), and leave the
/// window with one sample per pixel.
pub struct Taa {
    /// The effect.
    id: PostEffectId,
    /// What the effect and this handle share.
    shared: Rc<Shared>,
    /// Where in the pixel the next frame looks.
    jitter: Jitter,
}

/// What a [`Taa`] and its effect share.
#[derive(Default)]
struct Shared {
    /// The size of the scene on the last run, in pixels; zero before the first, and while the
    /// effect cannot work, which stops the jitter.
    size: Cell<[u32; 2]>,
    /// Forget the frames before: the picture changed all at once.
    reset: Cell<bool>,
    /// The look to grade the picture with, if any.
    look: Cell<Option<Look>>,
}

impl Taa {
    /// TAA in the scene stage of `gfx`.
    pub fn new(gfx: &mut Graphics) -> Self {
        let shared = Rc::new(Shared::default());
        let effect = TaaEffect::new(gfx.device(), Rc::clone(&shared));
        let id = gfx.add_post_effect(PostStage::Scene, effect);

        Self {
            id,
            shared,
            jitter: Jitter::default(),
        }
    }

    /// Move `camera` by this frame's fraction of a pixel. Call it every frame, once the camera
    /// is in place.
    ///
    /// shortcut: it sets the lens shift, so a camera with a shift of its own loses it; keep the
    /// base shift here if a scene ever uses one.
    pub fn jitter(&mut self, camera: &mut Camera3D) {
        let size = self.shared.size.get();
        if size.contains(&0) {
            camera.shift = [0.0; 2];
            return;
        }
        camera.shift = shift_for(camera, self.jitter.next(), size);
    }

    /// Forget the frames before, where the picture changes all at once: a new scene or a jump
    /// of the camera.
    pub fn reset(&self) {
        self.shared.reset.set(true);
    }

    /// Grade the picture with `look` on its way out, or not with `None`. Turn the
    /// [`super::Grade`] off while it does.
    pub fn set_look(&self, look: Option<Look>) {
        self.shared.look.set(look);
    }

    /// Turn TAA on or off; off, the camera holds still. Pixel art wants its edges sharp.
    pub fn set_enabled(&self, gfx: &mut Graphics, on: bool) {
        if !on {
            self.shared.size.set([0; 2]);
            self.shared.reset.set(true);
        }
        gfx.set_post_effect_enabled(self.id, on);
    }
}

/// The settings of the shader. Mirrors `Params` in `shaders/taa.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    /// Width and height in pixels, [`BLEND`], and 1 to start afresh.
    size_blend_reset: [f32; 4],
    /// 1 to grade the picture.
    grade: [f32; 4],
}

/// The effect behind a [`Taa`].
struct TaaEffect {
    /// What the [`Taa`] tells it.
    shared: Rc<Shared>,
    /// The shader.
    module: wgpu::ShaderModule,
    /// The layout of its only group.
    layout: wgpu::BindGroupLayout,
    /// The [`Params`].
    params: wgpu::Buffer,
    /// The look to grade with.
    look: wgpu::Buffer,
    /// Motion vectors of nothing moving, where the toolkit has none.
    still: wgpu::TextureView,
    /// Filters the history.
    sampler: wgpu::Sampler,
    /// The pipeline and the history for the stage's size and format, once it ran.
    run: Option<Run>,
}

/// What the effect needs for one size and format of the scene.
struct Run {
    /// The size in pixels.
    size: [u32; 2],
    /// The format.
    format: wgpu::TextureFormat,
    /// Writes the picture and the history.
    pipeline: wgpu::RenderPipeline,
    /// The history: the frame before is read from one while this frame goes to the other.
    history: [wgpu::TextureView; 2],
    /// Which of [`Self::history`] the last frame wrote.
    last: usize,
}

impl TaaEffect {
    /// The effect, before it knows the scene.
    fn new(device: &wgpu::Device, shared: Rc<Shared>) -> Self {
        let texture = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fauna.taa"),
            entries: &[
                uniform(0),
                texture(1, false),
                texture(2, false),
                texture(3, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform(5),
            ],
        });

        Self {
            shared,
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("fauna.taa"),
                source: wgpu::ShaderSource::Wgsl(WGSL.into()),
            }),
            layout,
            params: buffer(device, size_of::<Params>()),
            look: buffer(device, size_of::<LookUniform>()),
            still: still(device),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("fauna.taa"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            run: None,
        }
    }

    /// Make the pipeline and history for `pass` anew if its size or format changed; returns
    /// whether it did.
    fn prepare(&mut self, pass: &PostPass<'_>) -> bool {
        let is_fresh = self
            .run
            .as_ref()
            .is_none_or(|run| run.size != pass.size || run.format != pass.format);
        if is_fresh {
            self.run = Some(Run::new(pass, &self.module, &self.layout));
        }
        is_fresh
    }
}

impl Run {
    /// The pipeline and an empty history for the scene of `pass`.
    fn new(
        pass: &PostPass<'_>,
        module: &wgpu::ShaderModule,
        layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let device = pass.device;
        let history = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("fauna.taa.history"),
                    size: wgpu::Extent3d {
                        width: pass.size[0],
                        height: pass.size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: pass.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fauna.taa"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fauna.taa"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_full"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs_taa"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(pass.format.into()), Some(pass.format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            size: pass.size,
            format: pass.format,
            pipeline,
            history: [history(), history()],
            last: 0,
        }
    }
}

impl PostEffect for TaaEffect {
    fn uses_motion(&self) -> bool {
        true
    }

    fn apply(&mut self, pass: &mut PostPass<'_>) {
        // Without motion to follow, the camera holds still and the scene passes through, graded.
        let motion = pass.motion.filter(|_| pass.depth.is_some());
        self.shared
            .size
            .set(if motion.is_some() { pass.size } else { [0; 2] });
        let reset = self.shared.reset.replace(false) || motion.is_none();
        let is_fresh = self.prepare(pass);
        let motion = motion.unwrap_or(&self.still);
        let look = self.shared.look.get();
        let size = pass.size.map(float);
        let fresh = if reset || is_fresh { 1.0 } else { 0.0 };
        let uniform = Params {
            size_blend_reset: [size[0], size[1], BLEND, fresh],
            grade: [if look.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        };
        pass.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&uniform));
        let graded = LookUniform::new(&look.unwrap_or(Look::NEUTRAL), pass.globals.time);
        pass.queue
            .write_buffer(&self.look, 0, bytemuck::bytes_of(&graded));
        let (params, layout, sampler) = (&self.params, &self.layout, &self.sampler);
        let run = self.run.as_mut().expect("prepared above");
        let (before, now) = (run.last, 1 - run.last);
        run.last = now;

        let history = &run.history[before];
        let buffers = [params, &self.look];
        let bind_group = bind_group(pass, layout, (buffers, sampler), (motion, history));
        let target = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut render = pass.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fauna.taa"),
            color_attachments: &[target(pass.output), target(&run.history[now])],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: pass.pass_timestamps("fauna.taa"),
            multiview_mask: None,
        });
        render.set_pipeline(&run.pipeline);
        render.set_bind_group(0, &bind_group, &[]);
        render.draw(0..3, 0..1);
    }
}

/// The group of the shader for `pass`: its `params` and look, its `sampler`, and the `motion`
/// vectors and `history` to read.
fn bind_group(
    pass: &PostPass<'_>,
    layout: &wgpu::BindGroupLayout,
    ([params, look], sampler): ([&wgpu::Buffer; 2], &wgpu::Sampler),
    (motion, history): (&wgpu::TextureView, &wgpu::TextureView),
) -> wgpu::BindGroup {
    pass.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fauna.taa"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(pass.input),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(motion),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(history),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: look.as_entire_binding(),
            },
        ],
    })
}

/// A uniform buffer of `size` bytes.
fn buffer(device: &wgpu::Device, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fauna.taa"),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Motion vectors of one pixel that holds still: the shader starts afresh where there are no
/// others, so only the binding matters.
fn still(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("fauna.taa.still"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}
