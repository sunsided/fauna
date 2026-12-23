//! Command line options, mostly for taking pictures.

use std::path::PathBuf;

use fauna::{Finish, Quality, Species};
use game_toolkit::prelude::{Result, anyhow};

use crate::stage::Scene;

/// How to start.
#[derive(Clone, Debug)]
pub struct Args {
    /// Number of the species to show, in the order of the presets.
    pub species: usize,
    /// The seed.
    pub seed: u32,
    /// The look of the plants.
    pub finish: Finish,
    /// Where the plants are.
    pub scene: Scene,
    /// Show only this level of detail.
    pub level: Option<usize>,
    /// Tint the levels of detail.
    pub show_levels: bool,
    /// Distance of the camera relative to the usual one.
    pub zoom: f32,
    /// Distance of the camera in metres, in place of `zoom`.
    pub distance: Option<f32>,
    /// Angle of the camera around the plant in degrees.
    pub yaw: Option<f32>,
    /// Angle of the camera above the horizon in degrees.
    pub pitch: Option<f32>,
    /// Hide the panels.
    pub bare: bool,
    /// A file with a species in JSON to use instead of the chosen one.
    pub load: Option<PathBuf>,
    /// Where to look in the endless land: x and z in metres.
    pub at: Option<[f32; 2]>,
    /// Speed of the camera there in metres per second.
    pub travel: f32,
    /// How fast the camera turns around its target by itself, in degrees per second.
    pub spin: f32,
    /// Measure frames for this many seconds, print the result, and quit.
    pub measure: Option<f32>,
    /// How thick the haze is: 1 as usual.
    pub haze: f32,
    /// How much of the sky the clouds cover, from 0 to 1.
    pub clouds: f32,
    /// How old the moon is, as a share of its cycle: 0 new, 0.5 full.
    pub moon: f32,
    /// How strong the sun's light on the scene is: 1 as the sky gives it.
    pub sunlight: f32,
    /// How bright the moon is: 1 as the real one.
    pub moonlight: f32,
    /// Save a picture there, and quit.
    pub screenshot: Option<PathBuf>,
    /// How much the plants may cost.
    pub quality: Quality,
    /// The share of the window's width and height to draw the scene in, from 0.5 to 1.
    pub scale: f32,
    /// How to smooth edges; `None` for the default of the quality ([`Self::aa`]).
    pub aa: Option<Aa>,
    /// The time of day, in hours from midnight.
    pub hour: f32,
    /// How far the whole sky is turned around, in degrees.
    pub turn: f32,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            species: 0,
            seed: 42,
            finish: Finish::Natural,
            scene: Scene::Single,
            level: None,
            show_levels: false,
            zoom: 1.0,
            distance: None,
            yaw: None,
            pitch: None,
            bare: false,
            load: None,
            at: None,
            travel: 0.0,
            spin: 0.0,
            measure: None,
            haze: 1.0,
            clouds: 0.4,
            moon: 0.45,
            sunlight: 1.0,
            moonlight: 1.0,
            screenshot: None,
            quality: Quality::default(),
            scale: 1.0,
            aa: None,
            hour: 14.0,
            turn: 98.0,
        }
    }
}

impl Args {
    /// Read the options in `args`, without the name of the program.
    ///
    /// # Errors
    ///
    /// If there is an unknown option, or a value is missing or wrong.
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut parsed = Self::default();
        while let Some(option) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| anyhow::anyhow!("{option} needs a value"))
            };
            match option.as_str() {
                "--species" => parsed.species = species(&value()?)?,
                "--seed" => parsed.seed = value()?.parse()?,
                "--pixel" => parsed.finish = Finish::Pixel,
                "--scene" => parsed.scene = scene(&value()?)?,
                "--level" => parsed.level = Some(value()?.parse()?),
                "--show-levels" => parsed.show_levels = true,
                "--zoom" => parsed.zoom = value()?.parse()?,
                "--distance" => parsed.distance = Some(value()?.parse()?),
                "--yaw" => parsed.yaw = Some(value()?.parse()?),
                "--pitch" => parsed.pitch = Some(value()?.parse()?),
                "--bare" => parsed.bare = true,
                "--load" => parsed.load = Some(value()?.into()),
                "--at" => parsed.at = Some([value()?.parse()?, value()?.parse()?]),
                "--travel" => parsed.travel = value()?.parse()?,
                "--spin" => parsed.spin = value()?.parse()?,
                "--measure" => parsed.measure = Some(value()?.parse()?),
                "--haze" => parsed.haze = value()?.parse()?,
                "--night" => parsed.hour = 23.0,
                "--time" => parsed.hour = value()?.parse()?,
                "--turn" => parsed.turn = value()?.parse()?,
                "--clouds" => parsed.clouds = value()?.parse()?,
                "--moon" => parsed.moon = value()?.parse()?,
                "--sunlight" => parsed.sunlight = value()?.parse()?,
                "--moonlight" => parsed.moonlight = value()?.parse()?,
                "--screenshot" => parsed.screenshot = Some(value()?.into()),
                "--quality" => parsed.quality = quality(&value()?)?,
                "--scale" => parsed.scale = value()?.parse::<f32>()?.clamp(0.5, 1.0),
                "--aa" => parsed.aa = Some(aa(&value()?)?),
                _ => anyhow::bail!("unknown option {option}"),
            }
        }

        Ok(parsed)
    }
}

/// How edges are smoothed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aa {
    /// Several samples per pixel, as many as the quality gives ([`Quality::samples`]).
    Msaa,
    /// Several frames gathered into one: one sample per pixel, at a fraction of the cost.
    Taa,
    /// NVIDIA's DLAA, where the computer can; else several samples per pixel.
    Dlaa,
}

impl Args {
    /// How to smooth edges: as asked, else TAA from medium quality up. In the browser, where
    /// WebGL2 has no motion vectors for TAA, several samples per pixel.
    pub fn aa(&self) -> Aa {
        self.aa.unwrap_or(
            if self.quality == Quality::Low || cfg!(target_arch = "wasm32") {
                Aa::Msaa
            } else {
                Aa::Taa
            },
        )
    }

    /// The samples per pixel for the window.
    pub fn samples(&self) -> u32 {
        match self.aa() {
            Aa::Taa => 1,
            // DLAA sets its own where it can.
            Aa::Msaa | Aa::Dlaa => self.quality.samples(),
        }
    }
}

/// The antialiasing called `name`.
fn aa(name: &str) -> Result<Aa> {
    match name.to_lowercase().as_str() {
        "msaa" => Ok(Aa::Msaa),
        "taa" => Ok(Aa::Taa),
        "dlaa" => Ok(Aa::Dlaa),
        _ => anyhow::bail!("no antialiasing {name}; there are msaa, taa and dlaa"),
    }
}

/// The quality called `name`.
fn quality(name: &str) -> Result<Quality> {
    Quality::ALL
        .into_iter()
        .find(|q| format!("{q:?}").eq_ignore_ascii_case(name))
        .ok_or_else(|| anyhow::anyhow!("no quality {name}; there are low, medium, high and ultra"))
}

/// The number of the preset with a name that starts with `name`.
fn species(name: &str) -> Result<usize> {
    let name = name.to_lowercase();
    let presets = Species::presets();

    presets
        .iter()
        .position(|s| s.name.to_lowercase().starts_with(&name))
        .ok_or_else(|| anyhow::anyhow!("no species {name}; there are {}", names(&presets)))
}

/// The names of all `presets`.
fn names(presets: &[Species]) -> String {
    presets
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The scene called `name`.
fn scene(name: &str) -> Result<Scene> {
    let found = Scene::ALL
        .into_iter()
        .find(|s| s.name().eq_ignore_ascii_case(name));

    found.ok_or_else(|| anyhow::anyhow!("no scene {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read() {
        let words = "--species MONST --seed 7 --pixel --scene wall --yaw -30 --quality ultra";
        let args = Args::parse(words.split(' ').map(String::from)).expect("valid options");
        assert_eq!(Species::presets()[args.species].name, "Monstera deliciosa");
        assert_eq!(
            (args.seed, args.finish, args.scene),
            (7, Finish::Pixel, Scene::Wall)
        );
        assert_eq!(args.yaw, Some(-30.0));
        assert_eq!(args.quality, Quality::Ultra);
        assert_eq!((args.aa(), args.samples()), (Aa::Taa, 1));
        let msaa = Args::parse("--quality ultra --aa MSAA".split(' ').map(String::from));
        let msaa = msaa.expect("valid options");
        assert_eq!((msaa.aa(), msaa.samples()), (Aa::Msaa, 4));
        let dlaa = Args::parse("--aa dlaa".split(' ').map(String::from));
        assert_eq!(dlaa.expect("valid options").aa(), Aa::Dlaa);
        let low = Args::parse("--quality low".split(' ').map(String::from));
        assert_eq!(low.expect("valid options").aa(), Aa::Msaa);
        let scale = Args::parse("--scale 0.2".split(' ').map(String::from));
        assert!((scale.expect("valid options").scale - 0.5).abs() < f32::EPSILON);
        assert!(Args::parse("--aa fxaa".split(' ').map(String::from)).is_err());
        assert!(Args::parse(["--seed".into()].into_iter()).is_err());
        assert!(Args::parse(["--tree".into()].into_iter()).is_err());
    }
}
