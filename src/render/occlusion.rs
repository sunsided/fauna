//! Ambient occlusion: the sky that nearby surfaces hide, from the depth of each pixel.
//!
//! The [`Canopy`](super::canopy) darkens what stands under crowns, metres across; this darkens
//! the corners where things meet, centimetres to a metre across: the foot of a trunk on the
//! ground, the leaves deep in a cluster, the ground under a fern. A [`PostStage::Scene`] effect,
//! so it needs HDR and depth; without depth (WebGL2) it leaves the scene as it is.

use std::cell::RefCell;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{
    Graphics, PostEffect, PostEffectId, PostPass, PostStage, SceneCamera, wgpu,
};

use super::atmosphere::{full_screen, stand_in};

/// The shader.
const WGSL: &str = include_str!("../shaders/occlusion.wgsl");
/// The format of the half-size map: how much sky is left, and the distance from the eye.
const MAP: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// The radius in metres in which surfaces hide the sky.
const RADIUS: f32 = 0.9;
/// How dark the most hidden places get, 0 to 1.
const STRENGTH: f32 = 0.75;
/// The distance in metres at which it is gone: farther, depth is too coarse and the plants too
/// small for it.
const REACH: f32 = 90.0;

/// Mirrors `Occlusion` in `shaders/occlusion.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniform {
    /// World to clip space.
    view_proj: [[f32; 4]; 4],
    /// Clip to world space.
    inv_view_proj: [[f32; 4]; 4],
    /// The eye, and 1 if depth is reversed.
    eye: [f32; 4],
    /// Radius, strength, reach, and 1 if there is depth.
    params: [f32; 4],
}

/// Ambient occlusion over the 3D scene.
pub struct Occlusion {
    /// What it shares with its effect, and with the fog that may lay it over the scene.
    core: Rc<RefCell<Core>>,
}

impl Occlusion {
    /// Ambient occlusion for `gfx`, added to its scene stage. Add it before [`Atmosphere`] so that
    /// fog lies over it, and let the fog lay it over the scene with [`Atmosphere::shade_with`],
    /// which spares a pass.
    ///
    /// [`Atmosphere`]: super::Atmosphere
    /// [`Atmosphere::shade_with`]: super::Atmosphere::shade_with
    #[must_use]
    pub fn new(gfx: &mut Graphics) -> Self {
        let device = gfx.device();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("occlusion.wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fauna.occlusion"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let core = Rc::new(RefCell::new(Core {
            id: None,
            layouts: [layout(device, true), layout(device, false)],
            module,
            uniform,
            pipelines: [None, None],
            map: None,
            stand_in: None,
            is_on: true,
            is_lent: false,
            has_map: false,
        }));
        let effect = Effect {
            core: Rc::clone(&core),
        };
        let id = gfx.add_post_effect(PostStage::Scene, effect);
        core.borrow_mut().id = Some(id);

        Self { core }
    }

    /// Turn it on or off.
    pub fn set_enabled(&self, gfx: &mut Graphics, on: bool) {
        let mut core = self.core.borrow_mut();
        core.is_on = on;
        core.sync(gfx);
    }

    /// What the fog needs to lay it over the scene.
    pub(super) fn core(&self) -> Rc<RefCell<Core>> {
        Rc::clone(&self.core)
    }
}

/// The occlusion itself, shared by its handle, its effect and the fog that may lay it over the
/// scene in its own pass.
pub(super) struct Core {
    /// The effect in the toolkit, once added.
    id: Option<PostEffectId>,
    /// The shader.
    module: wgpu::ShaderModule,
    /// Group 0: the uniform and the depth; group 1: the scene and the half-size map.
    layouts: [wgpu::BindGroupLayout; 2],
    /// The [`Uniform`].
    uniform: wgpu::Buffer,
    /// Made on first use: drawing the half-size map, and laying it over the scene.
    pipelines: [Option<wgpu::RenderPipeline>; 2],
    /// The half-size map and its size, made anew when the size changes.
    map: Option<(wgpu::TextureView, [u32; 2])>,
    /// A depth of one texel, bound where the stage has none.
    stand_in: Option<wgpu::TextureView>,
    /// Whether it is on.
    is_on: bool,
    /// Whether the fog lays it over the scene, so that its own effect is off.
    is_lent: bool,
    /// Whether the last [`Self::draw_map`] drew a map.
    has_map: bool,
}

impl Core {
    /// Let the fog lay it over the scene, while `lent`, or do it itself.
    pub(super) fn lend(&mut self, gfx: &mut Graphics, lent: bool) {
        self.is_lent = lent;
        self.sync(gfx);
    }

    /// Run its own effect only when it is on and not lent to the fog.
    fn sync(&self, gfx: &mut Graphics) {
        if let Some(id) = self.id {
            gfx.set_post_effect_enabled(id, self.is_on && !self.is_lent);
        }
    }

    /// How dark the most hidden places get in the map, from 0 to 1: 0 when it is off or the
    /// last [`Self::draw_map`] had no depth to draw it from.
    pub(super) fn strength(&self) -> f32 {
        if self.is_on && self.has_map {
            STRENGTH
        } else {
            0.0
        }
    }

    /// The half-size map: how much sky is left at each place, and its distance from the eye.
    /// Call it after [`Self::draw_map`].
    pub(super) fn map(&self) -> &wgpu::TextureView {
        &self.map.as_ref().expect("drawn before").0
    }

    /// Draw the half-size map from the depth of `pass`, if it has depth and the occlusion is on.
    /// Returns the bind group of the camera, for laying the map over the scene.
    pub(super) fn draw_map(&mut self, pass: &mut PostPass<'_>) -> wgpu::BindGroup {
        let device = pass.device;
        let [width, height] = pass.size;
        let half = [width.div_ceil(2), height.div_ceil(2)];
        if self.map.as_ref().is_none_or(|(_, size)| *size != half) {
            self.map = Some((map(device, half), half));
        }
        let camera = pass.camera.filter(|_| pass.depth.is_some());
        self.has_map = self.is_on && camera.is_some();
        let uniform = uniform(camera);
        pass.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        if pass.depth.is_none() {
            self.stand_in.get_or_insert_with(|| stand_in(device));
        }
        let depth = pass.depth.or(self.stand_in.as_ref()).expect("made above");
        let camera_group = self.group(
            device,
            0,
            &[
                self.uniform.as_entire_binding(),
                wgpu::BindingResource::TextureView(depth),
            ],
        );
        if self.has_map {
            let pipeline = self.pipelines[0].get_or_insert_with(|| {
                let none = wgpu::MultisampleState::default();
                full_screen(
                    device,
                    &self.module,
                    &[&self.layouts[0]],
                    "fs_ao",
                    MAP,
                    none,
                    None,
                )
            });
            let (map, _) = self.map.as_ref().expect("made above");
            let timestamp_writes = pass.pass_timestamps("fauna.occlusion");
            let mut render = begin(pass.encoder, map, timestamp_writes);
            render.set_pipeline(pipeline);
            render.set_bind_group(0, &camera_group, &[]);
            render.draw(0..3, 0..1);
        }

        camera_group
    }

    /// The bind group of `layout` with `entries`, numbered from 0.
    fn group(
        &self,
        device: &wgpu::Device,
        layout: usize,
        entries: &[wgpu::BindingResource<'_>],
    ) -> wgpu::BindGroup {
        let entries: Vec<_> = entries
            .iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: crate::math::count(i),
                resource: resource.clone(),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.occlusion"),
            layout: &self.layouts[layout],
            entries: &entries,
        })
    }
}

/// The effect of its own, where the fog does not lay it over the scene.
struct Effect {
    /// The occlusion.
    core: Rc<RefCell<Core>>,
}

impl PostEffect for Effect {
    fn apply(&mut self, pass: &mut PostPass<'_>) {
        let core = &mut *self.core.borrow_mut();
        let camera_group = core.draw_map(pass);
        let device = pass.device;
        if core.pipelines[1].is_none() {
            let layouts = [&core.layouts[0], &core.layouts[1]];
            let none = wgpu::MultisampleState::default();
            let pipeline = full_screen(
                device,
                &core.module,
                &layouts,
                "fs_apply",
                pass.format,
                none,
                None,
            );
            core.pipelines[1] = Some(pipeline);
        }
        let scene_group = core.group(
            device,
            1,
            &[
                wgpu::BindingResource::TextureView(pass.input),
                wgpu::BindingResource::TextureView(core.map()),
            ],
        );
        let pipeline = core.pipelines[1].as_ref().expect("made above");
        let timestamp_writes = pass.pass_timestamps("fauna.occlusion.apply");
        let mut render = begin(pass.encoder, pass.output, timestamp_writes);
        render.set_pipeline(pipeline);
        render.set_bind_group(0, &camera_group, &[]);
        render.set_bind_group(1, &scene_group, &[]);
        render.draw(0..3, 0..1);
    }
}

/// A render pass that writes all of `target`.
fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("fauna.occlusion"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        occlusion_query_set: None,
        timestamp_writes,
        multiview_mask: None,
    })
}

/// The half-size map of `size` texels.
fn map(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.occlusion"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: MAP,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });

    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The layout of group 0, with the uniform and the depth, if `is_first`; else of group 1, with
/// the scene and the half-size map.
fn layout(device: &wgpu::Device, is_first: bool) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let uniform = wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let entries = if is_first {
        [uniform, texture(1)]
    } else {
        [texture(0), texture(1)]
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.occlusion"),
        entries: &entries,
    })
}

/// The uniform for `camera`, or zeros without one.
fn uniform(camera: Option<SceneCamera>) -> Uniform {
    camera.map_or_else(Uniform::zeroed, |camera| Uniform {
        view_proj: camera.view_proj,
        inv_view_proj: camera.inv_view_proj,
        eye: [
            camera.eye[0],
            camera.eye[1],
            camera.eye[2],
            f32::from(u8::from(camera.reversed_z)),
        ],
        params: [RADIUS, STRENGTH, REACH, 1.0],
    })
}
