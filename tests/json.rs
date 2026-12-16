//! Species and biomes survive a trip through JSON, as the studio and games store them.
#![cfg(feature = "serde")]

use fauna::{Biome, Species};

#[test]
fn species_and_biomes_come_back_the_same() {
    for species in Species::presets() {
        let text = serde_json::to_string(&species).expect("species can be written");
        let read: Species = serde_json::from_str(&text).expect("species can be read");
        assert_eq!(read, species);
    }
    for biome in Biome::presets() {
        let text = serde_json::to_string(&biome).expect("biomes can be written");
        let read: Biome = serde_json::from_str(&text).expect("biomes can be read");
        assert_eq!(read, biome);
    }
}
