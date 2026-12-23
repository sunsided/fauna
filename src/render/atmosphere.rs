//! The sky behind the scene and the fog over it, coloured by [`crate::sky`].
//!
//! The sky is drawn first, as the background, so that edges of leaves against it keep their
//! antialiasing. The fog is a [`PostStage::Scene`] effect: it needs the depth of each pixel. Where
//! the scene effects get no depth (WebGL2, or without HDR), the fog of the shaders takes its
//! place, in the colour of the horizon.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use game_toolkit::prelude::{
    Camera, Color, Fog, Frame, Graphics, HDR_FORMAT, Lights, PostEffect, PostEffectId, PostPass,
    PostStage, transform, wgpu,
};
use glam::{Vec2, Vec3};

use self::cloud_pass::CloudPass;
use self::view::SkyView;
use super::occlusion::{self, Occlusion};
use crate::math::{self, count, float};
use crate::seed::{Key, Purpose, Seed};
use crate::sky::{Daylight, LUMINANCE, Light};

mod cloud_pass;
mod view;

/// The shader.
const WGSL: &str = include_str!("../shaders/atmosphere.wgsl");
/// The sun's radius on the sky, in radians: larger than the real one, which would be a few
/// pixels.
const DISC: f32 = 0.012;
/// The moon's radius on the sky, in radians: larger than the real one, like the sun's.
const MOON_DISC: f32 = 0.016;
/// How strong shafts of sunlight are, through gaps in leaves and in the fog.
const SHAFTS: f32 = 0.85;
/// How far the eye adapts to the dark: light `b` times as bright as at [`DUSK`] looks `b` to
/// the power of 1 minus this.
const ADAPTATION: f32 = 0.5;
/// How bright it is against a sun 60° up when the eye starts to adapt: by day, haze and clouds
/// leave it as it is.
const DUSK: f32 = 0.25;
/// The most the eye brightens the night: it stays dark.
const NIGHT_EXPOSURE: f32 = 6.0;
/// How high clouds are, in metres: the middle of their layer in `atmosphere.wgsl`.
const CLOUDS: f32 = 2750.0;
/// How fast clouds change, in cells of their noise per second: a cloud takes minutes to form or
/// fade.
const CHANGE: f32 = 0.004;
/// Cells of smooth noise along each edge of the noise the clouds are made of; it repeats after
/// that many. Mirrored in `atmosphere.wgsl`.
const NOISE_CELLS: u32 = 16;
/// Texels per cell of that noise.
const NOISE_TEXELS: u32 = 4;
/// How far the sun or the moon moves, in radians, before the light of the scene is worked out
/// again. The sky view follows it every frame.
const STILL: f32 = 0.004;

/// The clouds of a sky.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clouds {
    /// How much of the sky they cover, from 0 for none to 1.
    pub cover: f32,
    /// How far the wind has carried them, in metres along x and z.
    pub drift: Vec2,
    /// How long they have lived, in seconds: as it grows, they form, merge and fade.
    pub age: f32,
}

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
    /// Where the lamp of the shafts of light is on the screen, and how strong they are there.
    shafts: [f32; 4],
    /// Towards that lamp, the sun or the moon, whichever is brighter.
    shaft_lamp: [f32; 4],
    /// The light of that lamp on the ground.
    shaft_light: [f32; 4],
    /// Towards the moon, and the cosine of its radius on the sky.
    moon: [f32; 4],
    /// The light of the moon's face where the sun lights it, and how bright the moon is against
    /// the real one.
    moon_face: [f32; 4],
    /// Towards the light of the scene, and how much the shadow of a cloud dims the scene.
    lamp: [f32; 4],
    /// Towards the light of the clouds: the sun, or the moon when it is brighter up there. How
    /// far they have changed, in cells of their noise.
    cloud_lamp: [f32; 4],
    /// That light, and how much the eye brightens everything, adapted to the dark.
    cloud_light: [f32; 4],
    /// The light of the whole sky, and how blind to colour the eye is in it.
    sky_light: [f32; 4],
    /// How much of the sky the clouds cover, and how far the wind has carried them in km.
    clouds: [f32; 4],
    /// Turns directions in the world into directions on the sky of the stars, by columns.
    stars: [[f32; 4]; 3],
}

/// What the light of a moment comes to, worked out on the CPU.
#[derive(Clone, Copy, Debug)]
struct Summary {
    /// The daylight it is for.
    daylight: Daylight,
    /// The colour of the horizon, linear.
    horizon: Vec3,
    /// The light of the sun, linear.
    sun_light: Vec3,
    /// The light of the moon's face.
    moon_face: Vec3,
    /// The light of the lamp and the sky against a sun 60° up.
    light: Light,
    /// The light of the whole sky.
    sky_light: Vec3,
    /// Towards the light of the clouds, and that light.
    cloud_lamp: (Vec3, Vec3),
    /// Towards the sun or the moon, whichever is brighter on the ground, and its light there:
    /// what shines in shafts.
    shaft_lamp: (Vec3, Vec3),
    /// See [`Daylight::sky_sides`].
    sky_sides: Vec3,
    /// How much the eye brightens everything, adapted to the dark.
    exposure: f32,
    /// How blind to colour the eye is in this light, from 0 by day to 1 by the moon.
    colorless: f32,
    /// How much the shadow of a cloud dims the scene: the share of its light that comes from
    /// the lamp.
    shadow: f32,
}

impl Summary {
    /// The light of `daylight`.
    fn new(daylight: Daylight) -> Self {
        let light = daylight.light();
        let lamp = daylight.lamp();
        let [sun, moon] = daylight.light_above(CLOUDS);
        let brightness = |c: Vec3| c.dot(LUMINANCE);
        let cloud_lamp = if brightness(moon) > brightness(sun) {
            (daylight.moon, moon)
        } else {
            (daylight.sun, sun)
        };
        // Roughly how much of the light on the ground comes from the lamp and from the sky.
        let [sun_light, moon_light] = [daylight.sun_light(), daylight.moon_light()];
        let shaft_lamp = if brightness(moon_light) > brightness(sun_light) {
            (daylight.moon, moon_light)
        } else {
            (daylight.sun, sun_light)
        };
        let direct = 0.55 * brightness(light.sun) * (lamp.y / 0.866).clamp(0.0, 1.0);
        let ambient = 0.45 * brightness(light.sky);
        // The eye adapts to the real moon: a brighter one ([`Daylight::moonlight`]) shows as
        // brighter instead of being half evened out.
        let real = Daylight {
            moonlight: 1.0,
            ..daylight
        }
        .light();
        let seen = 0.55 * brightness(real.sun) * (lamp.y / 0.866).clamp(0.0, 1.0)
            + 0.45 * brightness(real.sky);
        let level = (seen / DUSK).clamp(1e-6, 1.0);

        Self {
            daylight,
            horizon: daylight.horizon(),
            sun_light,
            moon_face: daylight.moon_face(),
            light,
            sky_light: daylight.sky_light(),
            cloud_lamp,
            shaft_lamp,
            sky_sides: daylight.sky_sides(),
            exposure: math::powf(level, -ADAPTATION).min(NIGHT_EXPOSURE),
            colorless: 1.0 - math::smoothstep(0.016, 0.4, level),
            shadow: direct / (direct + ambient).max(1e-6),
        }
    }

    /// Whether it still holds for `daylight`, near enough.
    fn holds_for(&self, daylight: &Daylight) -> bool {
        let was = &self.daylight;
        was.haze.to_bits() == daylight.haze.to_bits()
            && was.moonlight.to_bits() == daylight.moonlight.to_bits()
            && (was.sun - daylight.sun).length() < STILL
            && (was.moon - daylight.moon).length() < STILL
    }
}

/// The sky and the fog of a scene. Make it once with [`Self::new`], call [`Self::update`] each
/// frame after moving the camera, and draw the sky with [`Self::draw_sky`] after clearing, before
/// the meshes.
pub struct Atmosphere {
    /// The sky view.
    view: SkyView,
    /// The clouds, at half the resolution.
    clouds: CloudPass,
    /// Their picture, the map of their shadow and the sampler of both, shared with the fog.
    picture: Rc<RefCell<(wgpu::TextureView, wgpu::TextureView, wgpu::Sampler)>>,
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
    /// The ambient occlusion the fog lays over the scene, once [`Self::shade_with`] gave it.
    shade: Rc<OnceCell<Rc<RefCell<occlusion::Core>>>>,
    /// The daylight the sky view shows.
    shown: Option<Daylight>,
    /// The light of the scene, for about the daylight shown.
    summary: Option<Summary>,
    /// How overcast the sky is, from 0 to 1: how much the clouds take of the sun's light.
    overcast: f32,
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
        let view = SkyView::new(device);
        let noise = noise_volume(device, gfx.queue());
        let (uniform, layout, bind_group) = resources(device, &view.view(), &noise);
        let format = if gfx.hdr_active() {
            HDR_FORMAT
        } else {
            gfx.surface_format()
        };
        let clouds = CloudPass::new(device, &module, &layout);
        let sky = full_screen(
            device,
            &module,
            &[&layout, clouds.layout()],
            "fs_sky",
            format,
            gfx.multisample(),
            gfx.depth_stencil(),
        );
        let has_depth = Rc::new(Cell::new(None));
        let shade = Rc::new(OnceCell::new());
        let picture = Rc::new(RefCell::new(clouds.picture()));
        let effect = FogEffect {
            module,
            layout,
            bind_group: bind_group.clone(),
            scene_layout: scene_layout(device),
            pipeline: None,
            has_depth: Rc::clone(&has_depth),
            stand_in: None,
            clouds: Rc::clone(&picture),
            shade: Rc::clone(&shade),
            strength: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fauna.fog.shade"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        };
        let fog = gfx.add_post_effect(PostStage::Scene, effect);

        Self {
            view,
            clouds,
            picture,
            uniform,
            bind_group,
            sky,
            fog,
            has_depth,
            shade,
            shown: None,
            summary: None,
            overcast: 0.0,
        }
    }

    /// Show `daylight` and `clouds` with `fog` (its colour is taken from the sky) from where the
    /// camera of `gfx` is now. Sets the fog of `gfx.lights` too: none where the fog effect does
    /// the work, else the shaders' fog in the colour of the horizon. Call it each frame, after
    /// moving the camera and setting the lights.
    pub fn update(&mut self, gfx: &mut Graphics, daylight: Daylight, clouds: Clouds, fog: Fog) {
        if self.shown != Some(daylight) {
            self.view.paint(gfx, &daylight);
            self.shown = Some(daylight);
        }
        let summary = match self.summary {
            Some(summary) if summary.holds_for(&daylight) => summary,
            _ => Summary::new(daylight),
        };
        self.summary = Some(summary);
        // Scattered clouds cast shadows of their own; a closed layer takes the sun's light, and
        // its crisp shadows, from all the land.
        self.overcast = math::smoothstep(0.4, 1.0, clouds.cover);
        let has_depth = self.has_depth.get() == Some(true);
        let uniform = self.uniform(gfx, (daylight, clouds, fog), summary, has_depth);
        gfx.queue()
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        if clouds.cover > 0.0 {
            self.clouds.march(gfx, &self.bind_group);
            *self.picture.borrow_mut() = self.clouds.picture();
        }
        let horizon = self.horizon();
        let [r, g, b] = horizon.to_array().map(srgb);
        gfx.lights.fog = (!has_depth).then_some(fog.with_color(Color::rgb(r, g, b)));
    }

    /// The [`Uniform`] for `daylight`, `clouds` and `fog` seen through the camera of `gfx`.
    fn uniform(
        &self,
        gfx: &Graphics,
        (daylight, clouds, fog): (Daylight, Clouds, Fog),
        summary: Summary,
        has_depth: bool,
    ) -> Uniform {
        let camera = &gfx.camera3d;
        let view_proj = if gfx.reversed_z() {
            camera.view_proj_reversed_z()
        } else {
            camera.view_proj()
        };
        let sun = daylight.sun.normalize_or(Vec3::Y);
        let shaft_lamp = summary.shaft_lamp.0.normalize_or(Vec3::Y);
        let mist = fog.height.map_or([0.0, 1.0, 0.0], |h| {
            [h.base, h.falloff.max(1e-4), h.density]
        });
        let row = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        let stars = daylight.stars.transpose();
        let drift = clouds.drift / 1000.0;
        Uniform {
            inv_view_proj: transform::inverse(&view_proj).unwrap_or_default(),
            eye: row(
                Vec3::from(camera.eye),
                f32::from(u8::from(gfx.reversed_z())),
            ),
            sun: row(sun, math::cos(DISC)),
            disc: row(summary.sun_light, f32::from(u8::from(has_depth))),
            fog: [fog.density, mist[0], mist[1], mist[2]],
            shafts: shafts(
                &view_proj,
                Vec3::from(camera.eye),
                shaft_lamp,
                1.0 - self.overcast,
            ),
            shaft_lamp: row(shaft_lamp, 0.0),
            shaft_light: row(summary.shaft_lamp.1, 0.0),
            moon: row(daylight.moon.normalize_or(Vec3::Y), math::cos(MOON_DISC)),
            moon_face: row(summary.moon_face, daylight.moonlight.max(1e-3)),
            lamp: row(daylight.lamp(), summary.shadow * (1.0 - self.overcast)),
            cloud_lamp: row(
                summary.cloud_lamp.0.normalize_or(Vec3::Y),
                clouds.age * CHANGE,
            ),
            cloud_light: row(summary.cloud_lamp.1, summary.exposure),
            sky_light: row(summary.sky_light, summary.colorless),
            clouds: [
                clouds.cover.clamp(0.0, 1.0),
                drift.x,
                drift.y,
                self.overcast,
            ],
            stars: [stars.x_axis, stars.y_axis, stars.z_axis].map(|c| row(c, 0.0)),
        }
    }

    /// Draw the sky into the 3D scene of `frame`: after its clear, before anything else.
    pub fn draw_sky(&self, gfx: &mut Graphics, frame: &mut Frame) {
        frame.custom(gfx, |pass| {
            let mut render = pass.begin_render_pass("fauna.sky");
            render.set_pipeline(&self.sky);
            render.set_bind_group(0, &self.bind_group, &[]);
            render.set_bind_group(1, self.clouds.bind_group(), &[]);
            render.draw(0..3, 0..1);
        });
    }

    /// Turn the fog effect on or off, for scenes without this sky.
    /// Where the scene stage gives no depth, the effect stays off after its first run.
    pub fn set_enabled(&self, gfx: &mut Graphics, on: bool) {
        let on = on && self.has_depth.get() != Some(false);
        gfx.set_post_effect_enabled(self.fog, on);
        if let Some(shade) = self.shade.get() {
            shade.borrow_mut().lend(gfx, on);
        }
    }

    /// Lay `occlusion` over the scene in the fog's pass, while the fog is on, which spares the
    /// occlusion a pass of its own. Call it once, after making both; later calls change nothing.
    pub fn shade_with(&self, gfx: &mut Graphics, occlusion: &Occlusion) {
        let core = occlusion.core();
        if self.shade.set(Rc::clone(&core)).is_ok() {
            core.borrow_mut().lend(gfx, true);
        }
    }

    /// The light of the sun after the air, linear.
    #[must_use]
    pub fn sun_light(&self) -> Vec3 {
        self.summary.map_or(Vec3::ZERO, |s| s.sun_light)
    }

    /// Colour the directional and the ambient light of `lights` like the sun or the moon and the
    /// sky, and scale their strengths by how bright they are against a sun 60° up (see
    /// [`Daylight::light`]), brightened as the eye adapts to the dark. Set `lights` for a sun at
    /// that height first, pointing at [`Daylight::lamp`]; call it after [`Self::update`].
    pub fn light_scene(&self, lights: &mut Lights) {
        let Some(summary) = self.summary else {
            return;
        };
        let light = summary.light;
        let direct = 1.0 - self.overcast;
        if let Some(sun) = lights.directional.as_mut() {
            recolor(
                &mut sun.color,
                &mut sun.intensity,
                light.sun * summary.exposure * direct,
            );
        }
        // Under clouds the sky's light turns grey, and a little brighter with the sunlight they
        // scatter.
        let grey = Vec3::splat(light.sky.dot(LUMINANCE));
        let sky = light.sky.lerp(grey, self.overcast) * (1.0 + 0.15 * self.overcast);
        recolor(
            &mut lights.ambient,
            &mut lights.ambient_intensity,
            sky * summary.exposure,
        );
    }

    /// How much more of the sky's light falls on what faces the light of the scene than on what
    /// faces up, and less on what faces away ([`Daylight::sky_sides`]): none under a grey sky. For
    /// [`crate::render::Plants::set_sky_sides`].
    #[must_use]
    pub fn sky_sides(&self) -> Vec3 {
        self.summary
            .map_or(Vec3::ZERO, |s| s.sky_sides * (1.0 - self.overcast))
    }

    /// The colour of the horizon, linear, as the eye sees it: the colour of distant things.
    /// Mirrors `haze` in `atmosphere.wgsl`.
    #[must_use]
    pub fn horizon(&self) -> Vec3 {
        self.summary.map_or(Vec3::ZERO, |s| {
            let clear = s.horizon * s.exposure;
            let grey = Vec3::splat(clear.dot(LUMINANCE));
            clear.lerp(grey, self.overcast) * (1.0 - 0.8 * self.overcast)
        })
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
    /// The picture of the clouds, for the pixels on the edge of the sky to fade into, the map of
    /// their shadow, and the sampler of both.
    clouds: Rc<RefCell<(wgpu::TextureView, wgpu::TextureView, wgpu::Sampler)>>,
    /// The ambient occlusion to lay over the scene first, if any.
    shade: Rc<OnceCell<Rc<RefCell<occlusion::Core>>>>,
    /// How dark the occlusion makes the most hidden places, for the shader.
    strength: wgpu::Buffer,
}

impl PostEffect for FogEffect {
    fn apply(&mut self, pass: &mut PostPass<'_>) {
        self.has_depth.set(Some(pass.depth.is_some()));
        let device = pass.device;
        // Without depth the shaders fog the scene, and the uniform tells this one to pass it on.
        if self.stand_in.is_none() {
            self.stand_in = Some(stand_in(device));
        }
        let stand_in = self.stand_in.as_ref().expect("made above");
        let depth = pass.depth.unwrap_or(stand_in);
        if self.pipeline.is_none() {
            self.pipeline = Some(full_screen(
                device,
                &self.module,
                &[&self.layout, &self.scene_layout],
                "fs_fog",
                pass.format,
                wgpu::MultisampleState::default(),
                None,
            ));
        }
        // The occlusion's map, or the stand-in depth with no strength.
        let mut shade = self.shade.get().map(|core| core.borrow_mut());
        let strength = shade.as_deref_mut().map_or(0.0, |core| {
            core.draw_map(pass);
            core.strength()
        });
        pass.queue.write_buffer(
            &self.strength,
            0,
            bytemuck::cast_slice(&[strength, 0.0, 0.0, 0.0]),
        );
        let map = shade.as_deref().map_or(stand_in, occlusion::Core::map);
        let scene = self.scene_group(pass, depth, map);
        let pipeline = self.pipeline.as_ref().expect("made above");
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
            timestamp_writes: pass.pass_timestamps("fauna.fog"),
            multiview_mask: None,
        });
        render.set_pipeline(pipeline);
        render.set_bind_group(0, &self.bind_group, &[]);
        render.set_bind_group(1, &scene, &[]);
        render.draw(0..3, 0..1);
    }
}

impl FogEffect {
    /// Group 1 for `pass`: the scene with its `depth`, the clouds, and the occlusion's `map`.
    fn scene_group(
        &self,
        pass: &PostPass<'_>,
        depth: &wgpu::TextureView,
        map: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let (clouds, shadows, sampler) = &*self.clouds.borrow();
        pass.device.create_bind_group(&wgpu::BindGroupDescriptor {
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
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(clouds),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(map),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.strength.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(shadows),
                },
            ],
        })
    }
}

/// Smooth noise from 0 to 1 that repeats after [`NOISE_CELLS`] cells, [`NOISE_TEXELS`] texels a
/// cell: what the clouds are made of. Looked up, it costs a fraction of working it out per sample.
fn noise_volume(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let key = Key::new(Seed(0x000c_10d5));
    let wrap = |i: u32| i % NOISE_CELLS;
    let corner = |x: u32, y: u32, z: u32| {
        let cell = (wrap(z) * NOISE_CELLS + wrap(y)) * NOISE_CELLS + wrap(x);
        key.child(cell).unit(Purpose::Chance)
    };
    let size = NOISE_CELLS * NOISE_TEXELS;
    let mut texels = Vec::with_capacity(math::index(size * size * size));
    for z in 0..size {
        for y in 0..size {
            for x in 0..size {
                // The middle of the texel, in cells.
                let at = (Vec3::new(float(x), float(y), float(z)) + 0.5) / float(NOISE_TEXELS);
                let cell = at.floor();
                let t = at - cell;
                let t = t * t * (Vec3::splat(3.0) - t * 2.0);
                let [cx, cy, cz] = [cell.x, cell.y, cell.z].map(|c| math::round(c, size));
                let edge = |dy, dz| {
                    math::lerp(
                        corner(cx, cy + dy, cz + dz),
                        corner(cx + 1, cy + dy, cz + dz),
                        t.x,
                    )
                };
                let face = |dz| math::lerp(edge(0, dz), edge(1, dz), t.y);
                texels.push(math::unorm8(math::lerp(face(0), face(1), t.z)));
            }
        }
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fauna.cloud_noise"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size),
            rows_per_image: Some(size),
        },
        texture.size(),
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The uniform, the layout of group 0 and group 0 itself, with the sky view `view` and the
/// clouds' `noise`.
fn resources(
    device: &wgpu::Device,
    view: &wgpu::TextureView,
    noise: &wgpu::TextureView,
) -> (wgpu::Buffer, wgpu::BindGroupLayout, wgpu::BindGroup) {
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
    let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("fauna.cloud_noise"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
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
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(noise),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&repeat),
            },
        ],
    });
    (uniform, layout, bind_group)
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

/// The layout of group 0: the [`Uniform`], the sky view and its sampler, and the clouds' noise and
/// its sampler.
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
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: stages,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: stages,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The layout of group 1 of the fog: the scene and its depth, both read texel by texel, the
/// picture of the clouds, its sampler, the occlusion's map and strength, and the map of the
/// clouds' shadow.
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
    let filtered = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let sampler = wgpu::BindGroupLayoutEntry {
        binding: 3,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fauna.fog"),
        entries: &[
            texture(0),
            texture(1),
            filtered(2),
            sampler,
            texture(4),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            filtered(6),
        ],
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

/// Where a lamp (the sun or the moon) in direction `sun` is on the screen of `view_proj` from
/// `eye`, and how strong its shafts of light are, at most `strength`: none when it is behind the
/// camera, below the horizon or far off the screen.
fn shafts(view_proj: &[[f32; 4]; 4], eye: Vec3, sun: Vec3, strength: f32) -> [f32; 4] {
    let far = eye + sun * 1000.0;
    let m = view_proj;
    let clip = |row: usize| m[0][row] * far.x + m[1][row] * far.y + m[2][row] * far.z + m[3][row];
    let w = clip(3);
    if w <= 1e-3 || sun.y <= 0.0 {
        return [0.0; 4];
    }
    let [x, y] = [clip(0) / w, clip(1) / w];
    let off = x.abs().max(y.abs());

    [
        x,
        y,
        SHAFTS * strength * (1.0 - math::smoothstep(1.0, 1.8, off)),
        0.0,
    ]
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
