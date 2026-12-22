//! The look of a film for the 3D scene: a [`PostStage::Scene`] effect before the toolkit's
//! tonemap. Presentation only; plants look the same without it.

use std::cell::Cell;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{Graphics, PostEffect, PostEffectId, PostPass, PostStage, wgpu};
use glam::Vec3;

use super::atmosphere::full_screen;
use crate::math::count;

/// The shader.
const WGSL: &str = concat!(
    include_str!("../shaders/grade_look.wgsl"),
    include_str!("../shaders/grade.wgsl")
);

/// How a [`Grade`] changes the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Scales the light of the scene: above 1 brightens.
    pub exposure: f32,
    /// Stretches the stops around middle grey: above 1 gives deeper shadows and brighter lights.
    pub contrast: f32,
    /// How much colour stays, from 0 (grey) to 1 and above.
    pub saturation: f32,
    /// How much colour bright light loses, from 0 to 1.
    pub soften: f32,
    /// Multiplies each colour channel, linear: below 1 in blue warms the picture.
    pub white: Vec3,
    /// Multiplies the shadows, linear.
    pub shadows: Vec3,
    /// Multiplies the highlights, linear.
    pub highlights: Vec3,
    /// How much darker the corners get, from 0 to 1.
    pub vignette: f32,
    /// How strong the grain is: 0 for none, 0.05 for a lot.
    pub grain: f32,
}

impl Look {
    /// No change at all.
    pub const NEUTRAL: Self = Self {
        exposure: 1.0,
        contrast: 1.0,
        saturation: 1.0,
        soften: 0.0,
        white: Vec3::ONE,
        shadows: Vec3::ONE,
        highlights: Vec3::ONE,
        vignette: 0.0,
        grain: 0.0,
    };

    /// A film for the toolkit's [`TonemapCurve::Agx`](game_toolkit::prelude::TonemapCurve::Agx),
    /// which turns bright light white itself but leaves the picture flat: more contrast and
    /// colour, cool shadows and warm lights, dark corners and fine grain.
    pub const FILM: Self = Self {
        exposure: 1.1,
        contrast: 1.35,
        saturation: 1.4,
        soften: 0.0,
        white: Vec3::new(1.0, 0.99, 0.96),
        shadows: Vec3::new(0.95, 1.0, 1.05),
        highlights: Vec3::new(1.06, 1.0, 0.92),
        vignette: 0.25,
        grain: 0.03,
    };
}

impl Default for Look {
    fn default() -> Self {
        Self::FILM
    }
}

/// Mirrors `Look` in `grade_look.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct Uniform {
    /// Exposure, contrast, saturation and soften.
    tone: [f32; 4],
    /// White balance and vignette.
    white: [f32; 4],
    /// Shadow tint and grain.
    shadows: [f32; 4],
    /// Highlight tint and time.
    highlights: [f32; 4],
}

impl Uniform {
    /// The uniform for `look` at `time` seconds.
    pub(super) fn new(look: &Look, time: f32) -> Self {
        let with = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        Self {
            tone: [look.exposure, look.contrast, look.saturation, look.soften],
            white: with(look.white, look.vignette),
            shadows: with(look.shadows, look.grain),
            highlights: with(look.highlights, time),
        }
    }
}

/// A film look over the 3D scene. Make it once with [`Self::new`], after any other effects of
/// the scene stage such as [`super::Atmosphere`]; it only runs where the scene is HDR.
pub struct Grade {
    /// The effect.
    id: PostEffectId,
    /// The look the effect uses on its next run.
    look: Rc<Cell<Look>>,
}

impl Grade {
    /// A grade with `look`, added to the scene stage of `gfx`.
    #[must_use]
    pub fn new(gfx: &mut Graphics, look: Look) -> Self {
        let device = gfx.device();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grade.wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fauna.grade"),
            size: u64::from(count(size_of::<Uniform>())),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let [look_layout, scene_layout] = layouts(device);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.grade"),
            layout: &look_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let look = Rc::new(Cell::new(look));
        let effect = GradeEffect {
            module,
            layouts: [look_layout, scene_layout],
            uniform,
            bind_group,
            pipeline: None,
            look: Rc::clone(&look),
        };
        let id = gfx.add_post_effect(PostStage::Scene, effect);

        Self { id, look }
    }

    /// Use `look` from the next frame on.
    pub fn set_look(&self, look: Look) {
        self.look.set(look);
    }

    /// The look in use.
    #[must_use]
    pub fn look(&self) -> Look {
        self.look.get()
    }

    /// Turn the grade on or off.
    pub fn set_enabled(&self, gfx: &mut Graphics, on: bool) {
        gfx.set_post_effect_enabled(self.id, on);
    }
}

/// The effect behind a [`Grade`].
struct GradeEffect {
    /// The shader.
    module: wgpu::ShaderModule,
    /// Group 0, the look, and group 1, the scene.
    layouts: [wgpu::BindGroupLayout; 2],
    /// The [`Uniform`].
    uniform: wgpu::Buffer,
    /// Group 0.
    bind_group: wgpu::BindGroup,
    /// Made on the first run, for the stage's format.
    pipeline: Option<wgpu::RenderPipeline>,
    /// The look, shared with the [`Grade`].
    look: Rc<Cell<Look>>,
}

impl PostEffect for GradeEffect {
    /// The grade changes colours only, so the toolkit need not copy the depth for it.
    fn uses_depth(&self) -> bool {
        false
    }

    fn apply(&mut self, pass: &mut PostPass<'_>) {
        let uniform = Uniform::new(&self.look.get(), pass.globals.time);
        pass.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let device = pass.device;
        let pipeline = self.pipeline.get_or_insert_with(|| {
            let [look, scene] = &self.layouts;
            full_screen(
                device,
                &self.module,
                &[look, scene],
                "fs_grade",
                pass.format,
                wgpu::MultisampleState::default(),
                None,
            )
        });
        let scene = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.grade.scene"),
            layout: &self.layouts[1],
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(pass.input),
            }],
        });
        let timestamp_writes = pass.pass_timestamps("fauna.grade");
        let mut render = pass.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fauna.grade"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: pass.output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes,
            multiview_mask: None,
        });
        render.set_pipeline(pipeline);
        render.set_bind_group(0, &self.bind_group, &[]);
        render.set_bind_group(1, &scene, &[]);
        render.draw(0..3, 0..1);
    }
}

/// The layouts of group 0, the look, and group 1, the scene read texel by texel.
fn layouts(device: &wgpu::Device) -> [wgpu::BindGroupLayout; 2] {
    let look = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.grade"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let scene = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.grade.scene"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });

    [look, scene]
}
