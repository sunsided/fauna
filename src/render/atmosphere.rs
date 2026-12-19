//! The sky behind the scene and the fog over it, coloured by [`crate::sky`].
//!
//! The sky is drawn first, as the background, so that edges of leaves against it keep their
//! antialiasing. The fog is a [`PostStage::Scene`] effect: it needs the depth of each pixel. Where
//! the scene effects get no depth (WebGL2, or without HDR), the fog of the shaders takes its
//! place, in the colour of the horizon.

use std::cell::Cell;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{
    Camera, Color, Fog, Frame, Graphics, HDR_FORMAT, Lights, PostEffect, PostEffectId, PostPass,
    PostStage, transform, wgpu,
};
use glam::Vec3;

use crate::math::{self, count};
use crate::sky::{Daylight, LUMINANCE, Light};

/// The shader.
const WGSL: &str = include_str!("../shaders/atmosphere.wgsl");
/// Width and height of the sky view.
const VIEW: [u32; 2] = [128, 64];
/// The sun's radius on the sky, in radians: larger than the real one, which would be a few
/// pixels.
const DISC: f32 = 0.012;
/// How strong shafts of sunlight are, through gaps in leaves and in the fog.
const SHAFTS: f32 = 0.12;

/// Mirrors `Atmosphere` in `atmosphere.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniform {
    /// Clip space to world space.
    inv_view_proj: [[f32; 4]; 4],
    /// The eye, and 1 if depth is reversed.
    eye: [f32; 4],
    /// Towards the sun, and the cosine of its radius on the sky.
    sun: [f32; 4],
    /// The light of the sun's disc, and 1 if the fog effect is on.
    disc: [f32; 4],
    /// Fog density, the mist's base, how fast it thins and its density.
    fog: [f32; 4],
    /// Where the sun is on the screen, and how strong its shafts of light are there.
    shafts: [f32; 4],
}

/// The sky and the fog of a scene. Make it once with [`Self::new`], call [`Self::update`] each
/// frame after moving the camera, and draw the sky with [`Self::draw_sky`] after clearing, before
/// the meshes.
pub struct Atmosphere {
    /// The sky view, [`VIEW`] texels.
    texture: wgpu::Texture,
    /// The [`Uniform`].
    uniform: wgpu::Buffer,
    /// The uniform and the sky view, for the sky and the fog.
    bind_group: wgpu::BindGroup,
    /// Draws the sky.
    sky: wgpu::RenderPipeline,
    /// The fog effect.
    fog: PostEffectId,
    /// Whether the fog effect got depth on its last run; `None` before its first.
    has_depth: Rc<Cell<Option<bool>>>,
    /// The daylight the sky view shows.
    shown: Option<Daylight>,
    /// The colour of the horizon, linear.
    horizon: Vec3,
    /// The light of the sun, linear.
    sun_light: Vec3,
    /// The light of the sun and the sky against a sun 60° up.
    light: Light,
}

impl Atmosphere {
    /// The sky and fog for `gfx`, with the fog effect added to its scene stage.
    #[must_use]
    pub fn new(gfx: &mut Graphics) -> Self {
        let device = gfx.device();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("atmosphere.wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let (texture, uniform, layout, bind_group) = resources(device);
        let format = if gfx.hdr_active() {
            HDR_FORMAT
        } else {
            gfx.surface_format()
        };
        let sky = full_screen(
            device,
            &module,
            &[&layout],
            "fs_sky",
            format,
            gfx.multisample(),
            gfx.depth_stencil(),
        );
        let has_depth = Rc::new(Cell::new(None));
        let effect = FogEffect {
            module,
            layout,
            bind_group: bind_group.clone(),
            scene_layout: scene_layout(device),
            pipeline: None,
            has_depth: Rc::clone(&has_depth),
            stand_in: None,
        };
        let fog = gfx.add_post_effect(PostStage::Scene, effect);

        Self {
            texture,
            uniform,
            bind_group,
            sky,
            fog,
            has_depth,
            shown: None,
            horizon: Vec3::ZERO,
            sun_light: Vec3::ZERO,
            light: Light {
                sun: Vec3::ONE,
                sky: Vec3::ONE,
            },
        }
    }

    /// Show `daylight` with `fog` (its colour is taken from the sky) from where the camera of
    /// `gfx` is now. Sets the fog of `gfx.lights` too: none where the fog effect does the work,
    /// else the shaders' fog in the colour of the horizon. Call it each frame, after moving the
    /// camera and setting the lights.
    pub fn update(&mut self, gfx: &mut Graphics, daylight: Daylight, fog: Fog) {
        if self.shown != Some(daylight) {
            self.paint(gfx, daylight);
        }
        let camera = &gfx.camera3d;
        let view_proj = if gfx.reversed_z() {
            camera.view_proj_reversed_z()
        } else {
            camera.view_proj()
        };
        let has_depth = self.has_depth.get() == Some(true);
        let sun = daylight.sun.normalize_or(Vec3::Y);
        let mist = fog.height.map_or([0.0, 1.0, 0.0], |h| {
            [h.base, h.falloff.max(1e-4), h.density]
        });
        let uniform = Uniform {
            inv_view_proj: transform::inverse(&view_proj).unwrap_or_default(),
            eye: [
                camera.eye[0],
                camera.eye[1],
                camera.eye[2],
                f32::from(u8::from(gfx.reversed_z())),
            ],
            sun: [sun.x, sun.y, sun.z, math::cos(DISC)],
            disc: [
                self.sun_light.x,
                self.sun_light.y,
                self.sun_light.z,
                f32::from(u8::from(has_depth)),
            ],
            fog: [fog.density, mist[0], mist[1], mist[2]],
            shafts: shafts(&view_proj, Vec3::from(camera.eye), sun),
        };
        gfx.queue()
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let [r, g, b] = self.horizon.to_array().map(srgb);
        gfx.lights.fog = (!has_depth).then_some(Fog {
            color: Color::rgb(r, g, b),
            ..fog
        });
    }

    /// Draw the sky into the 3D scene of `frame`: after its clear, before anything else.
    pub fn draw_sky(&self, gfx: &mut Graphics, frame: &mut Frame) {
        frame.custom(gfx, |pass| {
            let mut render = pass.begin_render_pass("fauna.sky");
            render.set_pipeline(&self.sky);
            render.set_bind_group(0, &self.bind_group, &[]);
            render.draw(0..3, 0..1);
        });
    }

    /// Turn the fog effect on or off, for scenes without this sky.
    /// Where the scene stage gives no depth, the effect stays off after its first run.
    pub fn set_enabled(&self, gfx: &mut Graphics, on: bool) {
        gfx.set_post_effect_enabled(self.fog, on && self.has_depth.get() != Some(false));
    }

    /// The light of the sun after the air, linear: for the scene's directional light.
    #[must_use]
    pub fn sun_light(&self) -> Vec3 {
        self.sun_light
    }

    /// Colour the sun and the ambient light of `lights` like the sky, and scale their strengths
    /// by how bright they are against a sun 60° up (see [`Daylight::light`]). Set `lights` for
    /// that height first; call it after [`Self::update`].
    pub fn light_scene(&self, lights: &mut Lights) {
        if let Some(sun) = lights.directional.as_mut() {
            recolor(&mut sun.color, &mut sun.intensity, self.light.sun);
        }
        recolor(
            &mut lights.ambient,
            &mut lights.ambient_intensity,
            self.light.sky,
        );
    }

    /// The colour of the horizon, linear: the colour of distant things.
    #[must_use]
    pub fn horizon(&self) -> Vec3 {
        self.horizon
    }

    /// Work out the sky view for `daylight` and upload it.
    fn paint(&mut self, gfx: &Graphics, daylight: Daylight) {
        let texels: Vec<u16> = daylight
            .sky_view(VIEW[0], VIEW[1])
            .iter()
            .flatten()
            .map(|&c| half(c))
            .collect();
        gfx.queue().write_texture(
            self.texture.as_image_copy(),
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(VIEW[0] * 8),
                rows_per_image: Some(VIEW[1]),
            },
            self.texture.size(),
        );
        self.horizon = daylight.horizon();
        self.sun_light = daylight.sun_light();
        self.light = daylight.light();
        self.shown = Some(daylight);
    }
}

/// The fog over the 3D scene: a [`PostStage::Scene`] effect.
struct FogEffect {
    /// The shader.
    module: wgpu::ShaderModule,
    /// Group 0: the [`Uniform`] and the sky view.
    layout: wgpu::BindGroupLayout,
    /// Group 0 itself.
    bind_group: wgpu::BindGroup,
    /// Group 1: the scene and its depth.
    scene_layout: wgpu::BindGroupLayout,
    /// Made on the first run, for the stage's format.
    pipeline: Option<wgpu::RenderPipeline>,
    /// Set on each run: whether the stage had depth.
    has_depth: Rc<Cell<Option<bool>>>,
    /// A depth of one texel, bound where the stage has none.
    stand_in: Option<wgpu::TextureView>,
}

impl PostEffect for FogEffect {
    fn apply(&mut self, pass: &mut PostPass<'_>) {
        self.has_depth.set(Some(pass.depth.is_some()));
        let device = pass.device;
        // Without depth the shaders fog the scene, and the uniform tells this one to pass it on.
        let depth = match pass.depth {
            Some(depth) => depth,
            None => self.stand_in.get_or_insert_with(|| stand_in(device)),
        };
        let pipeline = self.pipeline.get_or_insert_with(|| {
            full_screen(
                device,
                &self.module,
                &[&self.layout, &self.scene_layout],
                "fs_fog",
                pass.format,
                wgpu::MultisampleState::default(),
                None,
            )
        });
        let scene = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fauna.fog"),
            layout: &self.scene_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(pass.input),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
            ],
        });
        let mut render = pass.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fauna.fog"),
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
            timestamp_writes: None,
            multiview_mask: None,
        });
        render.set_pipeline(pipeline);
        render.set_bind_group(0, &self.bind_group, &[]);
        render.set_bind_group(1, &scene, &[]);
        render.draw(0..3, 0..1);
    }
}

/// The sky view, the uniform, the layout of group 0 and group 0 itself.
fn resources(
    device: &wgpu::Device,
) -> (
    wgpu::Texture,
    wgpu::Buffer,
    wgpu::BindGroupLayout,
    wgpu::BindGroup,
) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.sky_view"),
        size: wgpu::Extent3d {
            width: VIEW[0],
            height: VIEW[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fauna.atmosphere"),
        size: u64::from(count(size_of::<Uniform>())),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let layout = air_layout(device);
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("fauna.sky_view"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fauna.atmosphere"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    (texture, uniform, layout, bind_group)
}

/// A depth texture of one texel.
pub(super) fn stand_in(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("fauna.fog.stand_in"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The layout of group 0: the [`Uniform`], the sky view and its sampler.
fn air_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let stages = wgpu::ShaderStages::VERTEX_FRAGMENT;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.atmosphere"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: stages,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: stages,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: stages,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The layout of group 1 of the fog: the scene and its depth, both read texel by texel.
fn scene_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.fog"),
        entries: &[texture(0), texture(1)],
    })
}

/// A pipeline that draws one triangle over the whole target with `entry`.
pub(super) fn full_screen(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layouts: &[&wgpu::BindGroupLayout],
    entry: &str,
    format: wgpu::TextureFormat,
    multisample: wgpu::MultisampleState,
    depth_stencil: Option<wgpu::DepthStencilState>,
) -> wgpu::RenderPipeline {
    let layouts: Vec<_> = layouts.iter().map(|l| Some(*l)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(entry),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_full"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(format.into())],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil,
        multisample,
        multiview_mask: None,
        cache: None,
    })
}

/// Where the sun in direction `sun` is on the screen of `view_proj` from `eye`, and how strong its
/// shafts of light are: none when it is behind the camera or far off the screen.
fn shafts(view_proj: &[[f32; 4]; 4], eye: Vec3, sun: Vec3) -> [f32; 4] {
    let far = eye + sun * 1000.0;
    let m = view_proj;
    let clip = |row: usize| m[0][row] * far.x + m[1][row] * far.y + m[2][row] * far.z + m[3][row];
    let w = clip(3);
    if w <= 1e-3 || sun.y <= 0.0 {
        return [0.0; 4];
    }
    let [x, y] = [clip(0) / w, clip(1) / w];
    let off = x.abs().max(y.abs());

    [x, y, SHAFTS * (1.0 - math::smoothstep(1.0, 1.8, off)), 0.0]
}

/// Give a light of `color` and `intensity` the colour of `light`, and scale it by the brightness
/// of `light`: a `light` as bright as white keeps the light as bright as it was.
fn recolor(color: &mut Color, intensity: &mut f32, light: Vec3) {
    let was = Vec3::new(color.r, color.g, color.b).to_array().map(linear);
    let light = light * Vec3::from(was).dot(LUMINANCE);
    let strength = light.max_element();
    if strength <= 0.0 {
        *intensity = 0.0;
        return;
    }
    let [r, g, b] = (light / strength).to_array().map(srgb);
    *color = Color::rgb(r, g, b);
    *intensity *= strength;
}

/// An sRGB colour channel in linear light.
fn linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c.max(0.0) / 12.92
    } else {
        math::powf((c + 0.055) / 1.055, 2.4)
    }
}

/// A linear colour channel in sRGB.
fn srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c.max(0.0) * 12.92
    } else {
        1.055 * math::powf(c, 1.0 / 2.4) - 0.055
    }
}

/// `x` as a half-precision float, rounded towards zero; negative numbers become 0.
pub(super) fn half(x: f32) -> u16 {
    let x = x.max(0.0);
    let bits = x.to_bits();
    let exponent = (bits >> 23) & 0xff;
    let mantissa = bits & 0x7f_ffff;
    // The exponent of a half has 5 bits, biased by 15 rather than 127.
    match exponent {
        0..=102 => 0,
        103..=112 => {
            // Too small for a normal half: a subnormal one.
            let shifted = (mantissa | 0x80_0000) >> (126 - exponent);
            u16::try_from(shifted).unwrap_or(0)
        }
        113..=142 => u16::try_from(((exponent - 112) << 10) | (mantissa >> 13)).unwrap_or(0),
        // Too large, or not a number: the largest half.
        _ => 0x7bff,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_keep_their_value() {
        assert_eq!(half(0.0), 0);
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(0.5), 0x3800);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(1e9), 0x7bff);
        assert_eq!(half(-2.0), 0);
        // The smallest subnormal half.
        assert_eq!(half(5.960_464_5e-8), 1);
    }

    #[test]
    fn recolor_keeps_the_brightness_of_a_white_light() {
        let (mut color, mut intensity) = (Color::rgb(1.0, 0.95, 0.84), 1.75);
        let before = intensity
            * Vec3::from(Vec3::new(1.0, 0.95, 0.84).to_array().map(linear)).dot(LUMINANCE);
        recolor(
            &mut color,
            &mut intensity,
            Vec3::new(0.9, 1.0, 1.2) / Vec3::new(0.9, 1.0, 1.2).dot(LUMINANCE),
        );
        let after = intensity * Vec3::from([color.r, color.g, color.b].map(linear)).dot(LUMINANCE);
        assert!((after - before).abs() < 1e-3, "{before} {after}");
        assert!(color.b > color.r);
        recolor(&mut color, &mut intensity, Vec3::ZERO);
        assert!(intensity.abs() < f32::EPSILON);
    }

    #[test]
    fn srgb_matches_its_curve() {
        assert!((linear(srgb(0.3)) - 0.3).abs() < 1e-5);
        assert!((srgb(0.0)).abs() < 1e-6);
        assert!((srgb(1.0) - 1.0).abs() < 1e-5);
        assert!((srgb(0.214_041) - 0.5).abs() < 1e-3);
    }
}
