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
    /// Measure frames for this many seconds, print the result, and quit.
    pub measure: Option<f32>,
    /// How thick the haze is: 1 as usual.
    pub haze: f32,
    /// Moonlight in the place of the sun.
    pub night: bool,
    /// Save a picture there, and quit.
    pub screenshot: Option<PathBuf>,
    /// How much the plants may cost.
    pub quality: Quality,
    /// Direction of the sun in degrees around, and above the horizon.
    pub sun: Option<[f32; 2]>,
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
            yaw: None,
            pitch: None,
            bare: false,
            load: None,
            at: None,
            travel: 0.0,
            measure: None,
            haze: 1.0,
            night: false,
            screenshot: None,
            quality: Quality::default(),
            sun: None,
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
                "--yaw" => parsed.yaw = Some(value()?.parse()?),
                "--pitch" => parsed.pitch = Some(value()?.parse()?),
                "--bare" => parsed.bare = true,
                "--load" => parsed.load = Some(value()?.into()),
                "--at" => parsed.at = Some([value()?.parse()?, value()?.parse()?]),
                "--travel" => parsed.travel = value()?.parse()?,
                "--measure" => parsed.measure = Some(value()?.parse()?),
                "--haze" => parsed.haze = value()?.parse()?,
                "--night" => parsed.night = true,
                "--screenshot" => parsed.screenshot = Some(value()?.into()),
                "--quality" => parsed.quality = quality(&value()?)?,
                "--sun" => parsed.sun = Some([value()?.parse()?, value()?.parse()?]),
                _ => anyhow::bail!("unknown option {option}"),
            }
        }

        Ok(parsed)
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
        assert!(Args::parse(["--seed".into()].into_iter()).is_err());
        assert!(Args::parse(["--tree".into()].into_iter()).is_err());
    }
}
