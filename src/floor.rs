//! What the ground looks like where plants grow: one [`Floor`] per biome, blended at the borders.
//!
//! This part needs no renderer: [`weights`] gives the share of each floor at a place, from the
//! same ground function that [`Land`](crate::Land) places plants with. With the feature
//! `toolkit`, [`render::floor_material`](crate::render::floor_material) paints them.

use glam::Vec2;

use crate::land::Spot;

/// The kind of ground under the plants of a [`Biome`](crate::Biome).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Floor {
    /// Fallen leaves and twigs, as under oaks and birches.
    Litter,
    /// Brown needles, as under spruces.
    Needles,
    /// Earth with roots of grass, as in meadows.
    Soil,
    /// Wet, dark earth with puddles.
    Mud,
    /// Sand with ripples from the wind.
    Sand,
    /// A cushion of moss.
    Moss,
    /// Chips of bark.
    Mulch,
}

impl Floor {
    /// All floors, in the order of their weights in [`weights`].
    pub const ALL: [Self; 7] = [
        Self::Litter,
        Self::Needles,
        Self::Soil,
        Self::Mud,
        Self::Sand,
        Self::Moss,
        Self::Mulch,
    ];

    /// The place of this floor in [`Self::ALL`].
    #[must_use]
    pub const fn number(self) -> usize {
        self as usize
    }
}

/// How far a biome's floor reaches into the next one, in metres.
pub const BORDER: f32 = 4.0;

/// The share of each floor in [`Floor::ALL`] at `x` and `z`; they add up to 1. `floors` has the
/// floor of each biome that `ground` names. Where `ground` names no biome, the floor is
/// [`Floor::Mud`].
///
/// The shares come from the biomes at the place and around it, [`BORDER`] metres away, so that
/// floors blend over a few metres.
#[must_use]
pub fn weights(floors: &[Floor], x: f32, z: f32, ground: &dyn Fn(f32, f32) -> Spot) -> [f32; 7] {
    /// The places to look at, and how much each counts.
    const TAPS: [(Vec2, f32); 5] = [
        (Vec2::ZERO, 2.0),
        (Vec2::X, 1.0),
        (Vec2::NEG_X, 1.0),
        (Vec2::Y, 1.0),
        (Vec2::NEG_Y, 1.0),
    ];
    let mut shares = [0.0; 7];
    for (offset, weight) in TAPS {
        let at = Vec2::new(x, z) + offset * BORDER;
        let floor = ground(at.x, at.y)
            .biome
            .and_then(|biome| floors.get(biome).copied())
            .unwrap_or(Floor::Mud);
        shares[floor.number()] += weight / 6.0;
    }

    shares
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Litter west of x = 0, sand east of it.
    fn halves(x: f32, _: f32) -> Spot {
        Spot {
            height: 0.0,
            biome: Some(usize::from(x > 0.0)),
        }
    }

    #[test]
    fn floors_blend_at_borders_only() {
        let floors = [Floor::Litter, Floor::Sand];
        let share = |x| weights(&floors, x, 0.0, &halves);
        assert_eq!(share(-20.0)[Floor::Litter.number()], 1.0);
        assert_eq!(share(20.0)[Floor::Sand.number()], 1.0);
        let border = share(1.0);
        assert!(border[Floor::Litter.number()] > 0.0 && border[Floor::Sand.number()] > 0.5);
        for x in [-20.0, -1.0, 1.0, 20.0] {
            assert!((share(x).iter().sum::<f32>() - 1.0).abs() < 1e-6);
        }
        assert_eq!(
            weights(&floors, 0.0, 0.0, &|_, _| Spot {
                height: 0.0,
                biome: None
            })[3],
            1.0
        );
    }
}
