//! The studio: grow plants, change their species, and look at them in scenes.

mod app;
mod args;
mod meter;
mod orbit;
mod panel;
mod stage;
mod theme;

use game_toolkit::prelude::{AppConfig, Result, run, wgpu};

/// The name of the program.
const TITLE: &str = "Fauna Studio";

fn main() -> Result<()> {
    // In the browser, game-toolkit logs to the console.
    #[cfg(not(target_arch = "wasm32"))]
    env_logger::init_from_env(
        env_logger::Env::default().default_filter_or("error,fauna=info,fauna_studio=info"),
    );

    // Measuring needs the GPU's clock, and no waiting for the screen.
    let is_measuring = std::env::args().any(|arg| arg == "--measure");
    let args = args::Args::parse(std::env::args().skip(1));
    let mut config = AppConfig::new(TITLE)
        .with_vsync(!is_measuring)
        .with_preferred_features(if is_measuring {
            meter::FEATURES
        } else {
            wgpu::Features::empty()
        })
        .with_size(1600, 1000)
        // Changing the quality later does not change this.
        .with_msaa_samples(args.as_ref().map_or(4, args::Args::samples))
        .with_depth_format(wgpu::TextureFormat::Depth32Float)
        // Keeps depth precise far out, so that leaves of far trees do not flicker.
        .with_reversed_z(true)
        .with_hdr(true)
        .with_canvas_id("game".to_string())
        .with_web_css_size(true)
        // Browsers on laptops with two GPUs can fail to show what the discrete one drew: the
        // canvas goes black and the device is lost. The browser's own GPU always can.
        .with_power_preference(if cfg!(target_arch = "wasm32") {
            wgpu::PowerPreference::LowPower
        } else {
            wgpu::PowerPreference::HighPerformance
        })
        // On a laptop whose display hangs off another GPU, the compositor holds swapchain
        // images for a while; a third frame in flight keeps the GPU busy meanwhile.
        .with_frame_latency(3);
    if args.as_ref().is_ok_and(|args| args.aa() == args::Aa::Dlaa) {
        dlaa(&mut config);
    }
    run::<app::App>(config)
}

/// Set `config` up for DLAA, where this computer can do it.
#[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
fn dlaa(config: &mut AppConfig) {
    // It says why where it can't, and the samples per pixel stay.
    fauna::render::dlaa_config(config);
}

/// DLAA needs the `dlss` feature, on desktop.
#[cfg(not(all(feature = "dlss", not(target_arch = "wasm32"))))]
fn dlaa(_config: &mut AppConfig) {
    log::warn!("no DLAA: built without the dlss feature");
}
