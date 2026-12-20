//! DLAA: NVIDIA's DLSS at the scene's own resolution, as antialiasing that holds still in
//! motion, where leaves, needles and blades of grass shimmer even with several samples per pixel.
//!
//! It needs an NVIDIA card with the Vulkan backend, and its own device, so [`config`] has to set
//! up the window before it opens. Each frame the camera moves by a fraction of a pixel
//! ([`Dlaa::jitter`]), and DLSS ([`dlss_wgpu`]) gathers the pictures of several frames into one.
//! Motion vectors tell it where each pixel was on the frame before: the toolkit's
//! ([`PostPass::motion`]). They follow the camera only over plants: what sways in the wind gets
//! the motion of the place behind it, and DLSS gives up its history there.
//!
//! The program has to find NVIDIA's library at run time: `libnvidia-ngx-dlss.so.310.9.16` (or
//! `nvngx_dlss.dll`) next to it, or in `$DLSS_SDK/lib/<platform>/rel`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dlss_wgpu::super_resolution::{
    DlssSuperResolution, DlssSuperResolutionExposure, DlssSuperResolutionRenderParameters,
};
use dlss_wgpu::{DlssFeatureFlags, DlssPerfQualityMode, DlssSdk, FeatureSupport};
use game_toolkit::prelude::{
    AppConfig, Camera3D, Graphics, PostEffect, PostPass, PostStage, Result, anyhow, wgpu,
};
use uuid::Uuid;

use crate::math::float;

/// Tells NVIDIA's library which program this is.
const PROJECT_ID: Uuid = Uuid::from_u128(0x6a1e_93f2_4c0d_4b7e_9d55_f0a7_31c8_e2b4);

/// The PCI vendor id of NVIDIA.
const NVIDIA: u32 = 0x10de;

/// Frames until the jitter repeats: 8 for DLSS without upscaling.
const PHASES: u32 = 8;

/// How many pixels the picture moves per pixel of jitter that DLSS is told about. Measured: on a
/// still wall, +1 comes closest to the same frame with 4 samples per pixel, and -1 farthest.
const PICTURE_PER_JITTER: f32 = 1.0;

/// Whether [`config`] found DLSS, and the device the toolkit made still has it.
static SUPPORTED: AtomicBool = AtomicBool::new(false);

/// Set up `app` for DLAA, if this computer can do it: Vulkan only, no multisampling, and an
/// instance and device made by [`dlss_wgpu`]. Returns `false`, and changes nothing, where it
/// can't; then [`Dlaa::new`] returns `None`.
///
/// It tries first on a device of its own, which takes a moment.
pub fn config(app: &mut AppConfig) -> bool {
    if let Err(why) = probe() {
        log::warn!("no DLAA: {why:#}");
        return false;
    }
    SUPPORTED.store(true, Ordering::Relaxed);
    app.backends = wgpu::Backends::VULKAN;
    app.msaa_samples = 1;
    app.instance_factory = Some(Arc::new(|desc| {
        let mut support = FeatureSupport::default();
        match dlss_wgpu::create_instance(PROJECT_ID, &desc, &mut support) {
            Ok(instance) => {
                keep(&support);
                instance
            }
            Err(err) => {
                log::warn!("no DLAA: {err}");
                SUPPORTED.store(false, Ordering::Relaxed);
                wgpu::Instance::new(desc)
            }
        }
    }));
    app.device_factory = Some(Arc::new(|adapter, desc| {
        let mut support = FeatureSupport::default();
        let limits = Some(desc.required_limits.clone());
        match dlss_wgpu::request_device(PROJECT_ID, adapter, desc, &mut support, limits) {
            Ok(made) => {
                keep(&support);
                Ok(made)
            }
            Err(err) => {
                log::warn!("no DLAA: {err}");
                SUPPORTED.store(false, Ordering::Relaxed);
                Ok(pollster::block_on(adapter.request_device(desc))?)
            }
        }
    }));

    true
}

/// Forget DLSS if `support` says the instance or device lacks it.
fn keep(support: &FeatureSupport) {
    if !support.super_resolution_supported {
        log::warn!("no DLAA: the device lacks the Vulkan extensions of DLSS");
        SUPPORTED.store(false, Ordering::Relaxed);
    }
}

/// Make a device the way the toolkit will, and start DLSS on it.
fn probe() -> Result<()> {
    let mut support = FeatureSupport::default();
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN;
    let instance = dlss_wgpu::create_instance(PROJECT_ID, &desc, &mut support)?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    anyhow::ensure!(info.vendor == NVIDIA, "{} is no NVIDIA card", info.name);
    let desc = wgpu::DeviceDescriptor::default();
    let (device, _queue) =
        dlss_wgpu::request_device(PROJECT_ID, &adapter, &desc, &mut support, None)?;
    anyhow::ensure!(
        support.super_resolution_supported,
        "{} lacks the Vulkan extensions of DLSS",
        info.name
    );
    DlssSdk::new(PROJECT_ID, device)?;

    Ok(())
}

/// DLAA over the 3D scene. Make it with [`Self::new`] after the scene effects whose result it
/// should smooth (the fog) and before those that only colour it (the grade).
pub struct Dlaa {
    /// What the effect and this handle share.
    shared: Rc<Shared>,
    /// Frames drawn, for the jitter.
    frame: u32,
}

/// What a [`Dlaa`] and its effect share.
#[derive(Default)]
struct Shared {
    /// The size of the scene on the last run, in pixels; zero before the first.
    size: Cell<[u32; 2]>,
    /// The jitter of this frame, in pixels of the scene.
    jitter: Cell<[f32; 2]>,
    /// Forget the frames before: the picture changed all at once.
    reset: Cell<bool>,
    /// DLSS failed; the effect only passes the scene through.
    failed: Cell<bool>,
}

impl Dlaa {
    /// DLAA in the scene stage of `gfx`, or `None` unless [`config`] set the window up for it.
    #[must_use]
    pub fn new(gfx: &mut Graphics) -> Option<Self> {
        if !SUPPORTED.load(Ordering::Relaxed) {
            return None;
        }
        let shared = Rc::new(Shared::default());
        let effect = DlaaEffect {
            shared: Rc::clone(&shared),
            adapter: gfx.adapter().clone(),
            sdk: None,
            run: None,
        };
        gfx.add_post_effect(PostStage::Scene, effect);
        log::info!("DLAA is on");

        Some(Self { shared, frame: 0 })
    }

    /// Move `camera` by this frame's fraction of a pixel. Call it every frame, once the camera
    /// is in place.
    ///
    /// shortcut: it sets the lens shift, so a camera with a shift of its own loses it; keep the
    /// base shift here if a scene ever uses one.
    pub fn jitter(&mut self, camera: &mut Camera3D) {
        let size = self.shared.size.get();
        if self.shared.failed.get() || size.contains(&0) {
            camera.shift = [0.0; 2];
            self.shared.jitter.set([0.0; 2]);
            return;
        }
        self.frame = self.frame.wrapping_add(1);
        // Halton from 1: index 0 would be the corner of the pixel on every axis.
        let i = self.frame % PHASES + 1;
        let jitter = [halton(i, 2) - 0.5, halton(i, 3) - 0.5];
        self.shared.jitter.set(jitter);
        camera.shift = shift_for(camera, jitter.map(|j| j * PICTURE_PER_JITTER), size);
    }

    /// Forget the frames before, where the picture changes all at once: a new scene or a jump
    /// of the camera.
    pub fn reset(&self) {
        self.shared.reset.set(true);
    }
}

/// Element `i` of the Halton sequence of `base`, from 0 to 1.
fn halton(mut i: u32, base: u32) -> f32 {
    let mut fraction = 1.0;
    let mut result = 0.0;
    while i > 0 {
        fraction /= float(base);
        result += fraction * float(i % base);
        i /= base;
    }
    result
}

/// The lens shift that moves the picture of `camera`, `size` pixels large, by `by` pixels (right
/// and down). The picture moves in proportion to the shift, and the target stays where it is in
/// the view, so the move of the target for a shift of one tells the scale.
fn shift_for(camera: &Camera3D, by: [f32; 2], size: [u32; 2]) -> [f32; 2] {
    let size = size.map(float);
    let mut probe = *camera;
    probe.shift = [0.0; 2];
    let centre = probe.world_to_screen(probe.target, size);
    probe.shift = [1.0; 2];
    let moved = probe.world_to_screen(probe.target, size);
    let (Some(centre), Some(moved)) = (centre, moved) else {
        return [0.0; 2];
    };
    [0, 1].map(|axis| {
        let scale = moved[axis] - centre[axis];
        if scale.abs() > f32::EPSILON {
            by[axis] / scale
        } else {
            0.0
        }
    })
}

/// The effect behind a [`Dlaa`].
struct DlaaEffect {
    /// What the [`Dlaa`] tells it.
    shared: Rc<Shared>,
    /// The adapter of the device, for DLSS.
    adapter: wgpu::Adapter,
    /// DLSS, once it started.
    sdk: Option<Arc<Mutex<DlssSdk>>>,
    /// DLSS for the size of the scene, and its targets.
    run: Option<Run>,
}

/// DLSS for one size of the scene, and its targets.
struct Run {
    /// The size of the scene in pixels.
    size: [u32; 2],
    /// Whether depth is reversed.
    reversed_z: bool,
    /// DLSS itself.
    dlss: DlssSuperResolution,
    /// What DLSS writes, then copied to the output of the effect.
    output: wgpu::Texture,
}

impl Run {
    /// DLSS and targets for the scene of `pass`.
    fn new(sdk: Arc<Mutex<DlssSdk>>, pass: &PostPass<'_>, reversed_z: bool) -> Result<Self> {
        let mut flags = DlssFeatureFlags::HighDynamicRange
            | DlssFeatureFlags::LowResolutionMotionVectors
            | DlssFeatureFlags::AutoExposure;
        if reversed_z {
            flags |= DlssFeatureFlags::InvertedDepth;
        }
        let dlss = DlssSuperResolution::new(
            pass.size,
            DlssPerfQualityMode::Dlaa,
            flags,
            sdk,
            pass.device,
            pass.queue,
        )?;
        let target = |label, format, usage| {
            pass.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: pass.size[0],
                    height: pass.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let output = target(
            "fauna.dlaa",
            pass.format,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );

        Ok(Self {
            size: pass.size,
            reversed_z,
            dlss,
            output,
        })
    }
}

impl PostEffect for DlaaEffect {
    fn uses_motion(&self) -> bool {
        true
    }

    fn apply(&mut self, pass: &mut PostPass<'_>) {
        self.shared.size.set(pass.size);
        if !self.shared.failed.get()
            && let Err(err) = self.smooth(pass)
        {
            log::error!("DLAA failed, the scene is no longer smoothed: {err:#}");
            self.shared.failed.set(true);
        }
        if self.shared.failed.get() {
            copy(
                pass.encoder,
                pass.input.texture(),
                pass.output.texture(),
                pass.size,
            );
        }
    }
}

impl DlaaEffect {
    /// Let DLSS smooth the scene into the output of `pass`.
    fn smooth(&mut self, pass: &mut PostPass<'_>) -> Result<()> {
        let (Some(depth), Some(camera)) = (pass.depth, pass.camera) else {
            anyhow::bail!("the scene effects get no depth");
        };
        let Some(motion) = pass.motion else {
            anyhow::bail!("the scene effects get no motion vectors");
        };
        let sdk = match &self.sdk {
            Some(sdk) => Arc::clone(sdk),
            None => Arc::clone(
                self.sdk
                    .insert(DlssSdk::new(PROJECT_ID, pass.device.clone())?),
            ),
        };
        let is_fresh = self
            .run
            .as_ref()
            .is_none_or(|run| run.size != pass.size || run.reversed_z != camera.reversed_z);
        if is_fresh {
            // Free the old one first: DLSS holds memory for each.
            self.run = None;
            self.run = Some(Run::new(sdk, pass, camera.reversed_z)?);
        }
        let reset = self.shared.reset.replace(false) || is_fresh;
        let run = self.run.as_mut().expect("made above");

        // DLSS's commands must follow everything drawn so far in the same submit.
        let next = pass
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fauna.dlaa.after"),
            });
        let mut done = std::mem::replace(pass.encoder, next);
        let output = run
            .output
            .create_view(&wgpu::TextureViewDescriptor::default());
        let params = DlssSuperResolutionRenderParameters {
            color: pass.input,
            depth,
            motion_vectors: motion,
            exposure: DlssSuperResolutionExposure::Automatic,
            bias: None,
            dlss_output: &output,
            reset,
            jitter_offset: self.shared.jitter.get(),
            partial_texture_size: None,
            motion_vector_scale: None,
        };
        match run.dlss.render(params, &mut done, &self.adapter) {
            Ok(commands) => pass.queue.submit([done.finish(), commands]),
            Err(err) => {
                // What the frame drew so far must still reach the GPU.
                pass.queue.submit([done.finish()]);
                return Err(err.into());
            }
        };
        copy(pass.encoder, &run.output, pass.output.texture(), pass.size);

        Ok(())
    }
}

/// Copy all `size` pixels of `from` to `to`.
fn copy(
    encoder: &mut wgpu::CommandEncoder,
    from: &wgpu::Texture,
    to: &wgpu::Texture,
    size: [u32; 2],
) {
    encoder.copy_texture_to_texture(
        from.as_image_copy(),
        to.as_image_copy(),
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halton_fills_the_pixel_evenly() {
        assert!((halton(1, 2) - 0.5).abs() < 1e-6);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-6);
        let points: Vec<_> = (1..=PHASES).map(|i| [halton(i, 2), halton(i, 3)]).collect();
        // Every quarter of the pixel gets two of the eight points.
        for quarter in 0..4 {
            let inside = points
                .iter()
                .filter(|[x, y]| (*x >= 0.5) == (quarter & 1 == 1) && (*y >= 0.5) == (quarter >= 2))
                .count();
            assert_eq!(inside, 2, "quarter {quarter}");
        }
    }

    #[test]
    fn the_shift_moves_the_picture_by_the_pixels_asked_for() {
        let mut camera = Camera3D::new(1.6);
        camera.eye = [3.0, 2.0, 5.0];
        camera.target = [0.0, 1.0, 0.0];
        let size = [1600, 1000];
        let place = [0.4, 1.3, -0.2];
        let before = camera
            .world_to_screen(place, [1600.0, 1000.0])
            .expect("in view");
        camera.shift = shift_for(&camera, [0.25, -0.4], size);
        let after = camera
            .world_to_screen(place, [1600.0, 1000.0])
            .expect("in view");
        assert!(
            (after[0] - before[0] - 0.25).abs() < 1e-3,
            "{before:?} {after:?}"
        );
        assert!(
            (after[1] - before[1] + 0.4).abs() < 1e-3,
            "{before:?} {after:?}"
        );
    }
}
