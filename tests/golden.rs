//! Seeds are a promise: the same species and seed give the same plant, on every platform and in
//! every version with the same `GENERATION_VERSION`.

use fauna::species::{Habit, Species};
use fauna::{Finish, GENERATION_VERSION, PlantMesh, Seed, grow};
use glam::Vec3;

/// The hashes of all presets for seed 42. If this fails on purpose, raise `GENERATION_VERSION` and
/// copy the new numbers from the message.
const GOLDEN: [(&str, u64); 24] = [
    ("Oak", 0xb0a3_4c01_fb44_f47f),
    ("Birch", 0x30a9_1cd4_1e0a_7a58),
    ("Spruce", 0x6e3e_c5d4_45be_c771),
    ("Willow", 0x5aa8_c515_0bbd_e5ab),
    ("Palm", 0x9300_f454_9662_d333),
    ("Boxwood", 0x2053_dfef_675e_a208),
    ("Hazel", 0x96dd_4570_8bfb_bd6d),
    ("Fern", 0x1546_ceb2_676d_ee52),
    ("Daisy", 0xfea8_c4e9_60cd_4d44),
    ("Poppy", 0x6b62_0b01_cce8_45e4),
    ("Tulip", 0xae57_ddb1_c66f_4ebe),
    ("Lavender", 0x4981_61bf_0015_3b01),
    ("Sunflower", 0xda1e_c77d_3d42_582a),
    ("Ivy", 0x6d8d_e357_9569_74c9),
    ("Monstera deliciosa", 0x3921_e481_7638_2269),
    ("Liana", 0xb61f_63fd_6e82_a8e0),
    ("Sheet moss", 0x7e01_1bf2_26a9_fc72),
    ("Cushion moss", 0x093b_d334_c023_b885),
    ("Fly agaric", 0xcb19_532a_4d39_05b2),
    ("Porcini", 0x3881_a3e7_2475_c819),
    ("Chanterelle", 0x7a49_c71c_a698_741e),
    ("Saguaro", 0x6688_d376_5c71_480e),
    ("Organ pipe", 0x724f_f0c1_dfc5_1d0d),
    ("Barrel cactus", 0x23bd_89e6_732e_58f2),
];

/// FNV-1a over 32-bit words.
fn hash(words: impl Iterator<Item = u32>) -> u64 {
    words.fold(0xcbf2_9ce4_8422_2325, |h, word| {
        (h ^ u64::from(word)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The hash of a plant: its skeleton, or its mesh for moss, which has none.
fn plant(species: &Species, seed: Seed) -> u64 {
    if matches!(species.habit, Habit::Moss(_)) {
        let [mesh, ..] = PlantMesh::levels(species, seed, None, Finish::Natural);
        let bytes: &[u32] = bytemuck::cast_slice(&mesh.vertices);
        return hash(bytes.iter().chain(&mesh.indices).copied());
    }

    let skeleton = grow(species, seed, None);
    let bits = |p: Vec3| p.to_array().map(f32::to_bits);
    let points = skeleton.points.iter().flat_map(|p| {
        let [x, y, z] = bits(p.pos);
        [x, y, z, p.radius.to_bits()]
    });
    let organs = skeleton.organs.iter().flat_map(|o| {
        let parts = [bits(o.pos), bits(o.dir), bits(o.normal)].concat();
        parts
            .into_iter()
            .chain([o.length.to_bits(), o.rank.to_bits()])
    });

    hash(points.chain(organs))
}

#[test]
fn seeds_give_the_same_plants() {
    assert_eq!(GENERATION_VERSION, 3);
    let found: Vec<_> = Species::presets()
        .into_iter()
        .filter(|s| !matches!(s.habit, Habit::Grass(_)))
        .map(|s| (s.name.clone(), plant(&s, Seed(42))))
        .collect();
    let golden: Vec<_> = GOLDEN
        .iter()
        .map(|&(name, hash)| (name.to_owned(), hash))
        .collect();
    assert!(found == golden, "{found:#x?}");
}

#[test]
fn other_seeds_give_other_plants() {
    for species in Species::presets()
        .iter()
        .filter(|s| !matches!(s.habit, Habit::Grass(_)))
    {
        assert_ne!(
            plant(species, Seed(1)),
            plant(species, Seed(2)),
            "{}",
            species.name
        );
    }
}

#[test]
fn skeletons_are_finite_for_any_settings() {
    for mut species in Species::presets() {
        for value in [0.0, -1.0, 1e9, f32::NAN, f32::INFINITY] {
            match &mut species.habit {
                Habit::Branching(b) => {
                    (b.height, b.radius, b.lean) = (value, value, value);
                    for level in &mut b.levels {
                        (level.length, level.lift, level.gnarl, level.angle) =
                            (value, value, value, value);
                    }
                    (b.foliage.size, b.foliage.angle, b.foliage.skyward) = (value, value, value);
                }
                Habit::Flower(f) => {
                    (f.height, f.radius, f.leaf_size, f.lean) = (value, value, value, value);
                }
                Habit::Climber(c) => {
                    (c.length, c.internode, c.leaf_size, c.climb) = (value, value, value, value);
                }
                Habit::Mushroom(m) => {
                    (m.height, m.radius, m.cap, m.lean) = (value, value, value, value);
                    (m.spread, m.size_spread, m.rise) = (value, value, value);
                }
                Habit::Cactus(c) => {
                    (c.height, c.radius, c.swell, c.groove) = (value, value, value, value);
                    (c.arm_radius, c.arm_length, c.lean) = (value, value, value);
                    c.arm_place = [value, value];
                }
                Habit::Moss(_) | Habit::Grass(_) => continue,
            }
            let skeleton = grow(&species, Seed(1), None);
            let name = &species.name;
            assert!(
                skeleton
                    .points
                    .iter()
                    .all(|p| p.pos.is_finite() && p.radius.is_finite()),
                "{name} {value}"
            );
            assert!(
                skeleton.organs.iter().all(|o| o.pos.is_finite()
                    && o.dir.is_finite()
                    && o.normal.is_finite()
                    && o.length.is_finite()),
                "{name} {value}"
            );
        }
    }
}

/// Counts what a [`fauna::Land`] puts where, for [`lands_are_the_same`].
#[derive(Default)]
struct Ledger {
    /// The placements of each stand and square, as words to hash.
    words: std::collections::BTreeMap<(u32, [i32; 2]), Vec<u32>>,
    /// Squares with grass.
    lawns: u32,
}

impl fauna::Nursery for Ledger {
    type Stand = u32;
    type Lawn = ();

    fn add_stand(&mut self, species: &Species, _: &[Seed]) -> (u32, f32) {
        // Fixed sizes, so that only the land is tested.
        let size = if species.name == "Oak" { 12.0 } else { 0.6 };
        (u32::from(size > 1.0), size)
    }

    fn set_reach(&mut self, _: u32, _: f32) {}

    fn add_lawn(&mut self, _: &Species, _: Seed) -> Option<((), [f32; 2])> {
        Some(((), [16.0, 90.0]))
    }
}

impl fauna::Garden for Ledger {
    type Stand = u32;
    type Lawn = ();

    fn place(&mut self, stand: u32, [x, z]: [i32; 2], placements: &[fauna::Placement]) {
        let words = self.words.entry((stand, [x, z])).or_default();
        words.extend([stand, x.cast_unsigned(), z.cast_unsigned()]);
        for p in placements {
            let numbers = [p.pos.x, p.pos.y, p.pos.z, p.yaw, p.scale].map(f32::to_bits);
            words.extend(numbers.into_iter().chain([p.seed]));
        }
    }

    fn sow(
        &mut self,
        (): (),
        _: [i32; 2],
        _: &dyn Fn(f32, f32) -> f32,
        _: &dyn Fn(f32, f32) -> bool,
    ) {
        self.lawns += 1;
    }

    fn unsow(&mut self, (): (), _: [i32; 2]) {}
}

/// Land needs no renderer, and the same seed gives the same plants on every platform.
#[test]
fn lands_are_the_same() {
    let mut ledger = Ledger::default();
    let biomes = [fauna::biome::woodland(), fauna::biome::meadows()];
    let mut land = fauna::Land::new(&mut ledger, &biomes, Seed(5), 150.0);
    land.budget = u32::MAX;
    let ground = |x: f32, z: f32| fauna::Spot {
        height: fauna::math::sin(x * 0.02) * 3.0 + z * 0.01,
        biome: Some(usize::from(x > 20.0)),
    };
    assert!(land.update(&mut ledger, Vec3::new(10.0, 2.0, -5.0), &ground));
    let words: Vec<u32> = ledger.words.into_values().flatten().collect();
    let found = (words.len(), ledger.lawns, hash(words.into_iter()));
    assert_eq!(found, (58_074, 374, 0x0b2d_72f4_0195_3f77));
}
