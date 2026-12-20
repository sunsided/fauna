//! Endless landscapes without a renderer: which plants of which biome grow where, in squares that
//! follow the camera. A renderer takes part through [`Nursery`] while the land is made and
//! [`Garden`] while it follows the camera; [`Plants`](crate::render::Plants) of game-toolkit is
//! one of them.

use std::collections::{BTreeMap, VecDeque};

use glam::{Vec2, Vec3};

use crate::biome::{Biome, Stand};
use crate::grow::grow;
use crate::horizon::Hill;
use crate::math::{self, float, round};
use crate::seed::{Key, Purpose, Seed};
use crate::species::Species;

/// Edge of the squares of ground that can hide plants, in metres.
const HILL: f32 = 48.0;
/// Heights per edge of such a square.
const HILL_STEPS: u32 = 4;
/// Distance up to which plants are shown, relative to their size.
const REACH: f32 = 180.0;
/// Squares of plants from the camera to the edge of what is shown.
const SQUARES: f32 = 7.0;
/// Metres by which the border between two biomes is frayed.
const FRAY: f32 = 9.0;
/// Number of variants that are grown of each species.
const VARIANTS: u32 = 4;
/// The size of glades in a wood, in metres.
const GLADE: f32 = 80.0;
/// The child of a biome's key for its glades, after those of its stands.
const GLADES: u32 = 1 << 20;
/// The child of the land's key for the frayed borders of the grasses, after those of the biomes.
const BORDER: u32 = 1 << 20;
/// Plants at least this large, in metres, are trees, which leave glades.
const TREE: f32 = 5.0;
/// Rings around the camera where [`Groundwork::nearest_first`] looks for biomes.
const RINGS: u32 = 12;
/// Places on each of those rings.
const RAYS: u32 = 16;

/// The ground at a place, from the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Its height in metres.
    pub height: f32,
    /// The number of its biome in the list for [`Land::new`], or `None` where nothing grows,
    /// such as on water, rock or a road.
    pub biome: Option<usize>,
}

/// Where a plant stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Position of its foot.
    pub pos: Vec3,
    /// Turn around the vertical axis in radians.
    pub yaw: f32,
    /// Size relative to the species'.
    pub scale: f32,
    /// Picks one of the species' variants, and details that differ from plant to plant.
    pub seed: u32,
}

/// What a renderer does while a [`Land`] is made: grow the plants that it will place.
pub trait Nursery {
    /// The renderer's name for the plants of a stand.
    type Stand: Copy;
    /// The renderer's name for a kind of grass.
    type Lawn: Copy;

    /// Grow the `variants` of `species`, which [`Placement::seed`] picks from. Returns the name of
    /// the stand and the longest edge of the box around its largest variant in metres, from which
    /// the land takes how far its plants are shown. [`largest`] is one way to measure it.
    fn add_stand(&mut self, species: &Species, variants: &[Seed]) -> (Self::Stand, f32);

    /// Grow clumps of about `members` plants of `species`, one for each of `variants`, each placed
    /// and drawn as one plant: see [`Stand::clump`]. Returns what [`Self::add_stand`] returns, for the
    /// clumps. A renderer without clumps grows single plants, so the land has fewer of them.
    fn add_clumps(
        &mut self,
        species: &Species,
        variants: &[Seed],
        members: u32,
    ) -> (Self::Stand, f32) {
        let _ = members;
        self.add_stand(species, variants)
    }

    /// Show the plants of `stand` up to `metres` away, fading out towards there.
    fn set_reach(&mut self, stand: Self::Stand, metres: f32);

    /// Get ready to sow the grass `species` in squares. Returns its name, the edge of a square in
    /// metres, and the distance at which its last blades vanish; `None` to have no grass.
    fn add_lawn(&mut self, species: &Species, seed: Seed) -> Option<(Self::Lawn, [f32; 2])>;
}

/// What a renderer does while a [`Land`] follows the camera. A square is a pair of whole numbers:
/// square `[x, z]` of a stand or lawn with the edge `e` reaches from `[x * e, z * e]` to
/// `[(x + 1) * e, (z + 1) * e]`.
pub trait Garden {
    /// See [`Nursery::Stand`].
    type Stand: Copy;
    /// See [`Nursery::Lawn`].
    type Lawn: Copy;

    /// Put the plants of `stand` in `square`, in the place of those there before. Empty to clear it.
    fn place(&mut self, stand: Self::Stand, square: [i32; 2], placements: &[Placement]);

    /// Sow grass in `square` on the ground with the given `height`, where `grows` says so.
    fn sow(
        &mut self,
        lawn: Self::Lawn,
        square: [i32; 2],
        height: &dyn Fn(f32, f32) -> f32,
        grows: &dyn Fn(f32, f32) -> bool,
    );

    /// Remove the grass of `square`.
    fn unsow(&mut self, lawn: Self::Lawn, square: [i32; 2]);

    /// The ground near the camera changed: these are the squares of it, for a
    /// [`Horizon`](crate::horizon::Horizon). Does nothing unless the renderer culls behind hills.
    fn set_hills(&mut self, hills: Vec<Hill>) {
        drop(hills);
    }
}

/// The longest edge of the box around the largest of `variants` of `species` without a host, in
/// metres, as [`Nursery::add_stand`] returns it.
#[must_use]
pub fn largest(species: &Species, variants: &[Seed]) -> f32 {
    let edge = |seed: &Seed| {
        let [low, high] = grow(species, *seed, None).bounds();
        (high - low).max_element()
    };

    variants.iter().map(edge).fold(0.0, f32::max)
}

/// What a [`Layer`] puts on the ground.
#[derive(Clone, Copy, Debug)]
enum Cover<S, L> {
    /// Plants of a biome.
    Stand {
        /// The species.
        id: S,
        /// Metres between the places where a plant can stand.
        spacing: f32,
        /// See [`Stand::clumping`].
        clumping: f32,
        /// See [`Stand::scale`].
        scale: [f32; 2],
        /// Where the glades of the biome are, for trees, which leave them open.
        glades: Option<Key>,
        /// See [`Scatter::sink`].
        sink: f32,
    },
    /// Grass of a biome.
    Lawn(L),
    /// Nothing: only heights, for what hides behind hills.
    Hills,
}

/// What covering a square takes: see [`Layer::plan`].
enum Plan {
    /// The plants of a stand.
    Plants(Vec<Placement>),
    /// Grass, which the garden sows itself.
    Lawn,
    /// The heights of hills.
    Hill(Hill),
}

/// `work` for each of `items`, on all cores where there are threads, in their order.
fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        items.par_iter().map(work).collect()
    }
    #[cfg(target_arch = "wasm32")]
    {
        items.iter().map(work).collect()
    }
}

/// One kind of cover, in squares around the camera.
struct Layer<S, L> {
    /// What it is.
    cover: Cover<S, L>,
    /// The biome that it belongs to.
    biome: usize,
    /// Edge of its squares in metres.
    size: f32,
    /// The distance up to which it is there.
    reach: f32,
    /// Its random numbers.
    key: Key,
    /// The square with the camera.
    middle: Option<[i32; 2]>,
    /// The squares that are there. Those without plants count too.
    filled: BTreeMap<[i32; 2], Option<Hill>>,
    /// The squares that are still missing, nearest first, with their distance as a share of the
    /// reach.
    missing: VecDeque<(f32, [i32; 2])>,
}

/// An endless landscape. The game gives the ground, as a function from x and z to a [`Spot`]; the
/// land decides what grows there and keeps a [`Garden`] filled around the camera.
///
/// The same seed gives the same plants at each place, whatever way the camera took there.
pub struct Land<S, L> {
    /// What covers the ground.
    layers: Vec<Layer<S, L>>,
    /// How many places [`Self::update`] looks at in a frame, at most.
    pub budget: u32,
}

impl<S: Copy, L: Copy> Land<S, L> {
    /// The land of `biomes` for a view up to `reach` metres. `nursery` grows all their species
    /// at once, which takes a while; [`Groundwork`] grows them one at a time.
    pub fn new<N: Nursery<Stand = S, Lawn = L>>(
        nursery: &mut N,
        biomes: &[Biome],
        seed: Seed,
        reach: f32,
    ) -> Self {
        let mut work = Groundwork::new(biomes, seed, reach);
        while !work.step(nursery) {}

        work.finish()
    }

    /// Add and remove plants for a camera at `eye`, the nearest first. Call it once per frame,
    /// before drawing. Returns whether everything up to the reach is there. Where plants grow is
    /// worked out on all cores, except on wasm; so `ground` is called from several threads.
    pub fn update<G: Garden<Stand = S, Lawn = L>>(
        &mut self,
        plants: &mut G,
        eye: Vec3,
        ground: &(dyn Fn(f32, f32) -> Spot + Sync),
    ) -> bool
    where
        S: Sync,
        L: Sync,
    {
        let eye = Vec2::new(eye.x, eye.z);
        if !eye.is_finite() {
            return false;
        }

        let mut hills_changed = self.layers[0].follow(plants, eye);
        for layer in &mut self.layers[1..] {
            layer.follow(plants, eye);
        }

        // The nearest square of any layer first, so that no layer waits for the others.
        let mut left = self.budget;
        let mut chosen = Vec::new();
        while left > 0
            && let Some((i, layer)) = self
                .layers
                .iter_mut()
                .enumerate()
                .filter(|(_, layer)| !layer.missing.is_empty())
                .min_by(|a, b| a.1.missing[0].0.total_cmp(&b.1.missing[0].0))
            && let Some((_, square)) = layer.missing.pop_front()
        {
            left = left.saturating_sub(layer.cost());
            chosen.push((i, square));
            hills_changed |= i == 0;
        }
        let layers = &self.layers;
        let planned = each(&chosen, |&(i, square)| layers[i].plan(square, ground));
        for (&(i, square), plan) in chosen.iter().zip(planned) {
            self.layers[i].fill(plants, (square, plan), ground);
        }
        let is_done = self.layers.iter().all(|layer| layer.missing.is_empty());
        if hills_changed {
            plants.set_hills(self.layers[0].filled.values().copied().flatten().collect());
        }

        is_done
    }
}

/// A [`Land`] that grows its species one at a time, so that a game can keep drawing while it
/// loads: call [`Self::step`] once a frame until it returns `true`. Meanwhile [`Self::land_mut`]
/// can already follow the camera with what is grown. [`Self::finish`] then gives the land; a game
/// may as well keep the groundwork, whose steps do nothing once all is grown.
pub struct Groundwork<S, L> {
    /// The biomes.
    biomes: Vec<Biome>,
    /// The seed of the land.
    seed: Seed,
    /// How far the land reaches, in metres.
    reach: f32,
    /// The land with the layers grown so far.
    land: Land<S, L>,
    /// What is still to grow, the next first: a biome and one of its stands. The number of its
    /// stands means its grass.
    todo: VecDeque<[usize; 2]>,
}

impl<S: Copy, L: Copy> Groundwork<S, L> {
    /// The groundwork for a land of `biomes` with a view up to `reach` metres.
    #[must_use]
    pub fn new(biomes: &[Biome], seed: Seed, reach: f32) -> Self {
        let hills = Layer::new((Cover::Hills, 0), HILL, reach, Key::new(seed));
        let todo = biomes
            .iter()
            .enumerate()
            .flat_map(|(number, biome)| (0..=biome.stands.len()).map(move |i| [number, i]));

        Self {
            biomes: biomes.to_vec(),
            seed,
            reach,
            land: Land {
                layers: vec![hills],
                budget: 2500,
            },
            todo: todo.collect(),
        }
    }

    /// Grow the grass and the stands of the biomes near `eye` first, the nearest biome first, so
    /// that the view fills soon. Biomes are looked for up to the reach; `ground` is the one that
    /// the land will follow. The plants at a place stay the same, whatever the order.
    pub fn nearest_first(&mut self, eye: Vec2, ground: &dyn Fn(f32, f32) -> Spot) {
        let mut near = vec![f32::INFINITY; self.biomes.len()];
        for ring in 0..=RINGS {
            // Closer together near the eye, where a small patch of a biome matters most.
            let share = float(ring) / float(RINGS);
            let radius = self.reach * share * share;
            for ray in 0..RAYS {
                let (sin, cos) = math::sin_cos(math::TAU * float(ray) / float(RAYS));
                let at = eye + Vec2::new(cos, sin) * radius;
                let biome = ground(at.x, at.y).biome;
                if let Some(distance) = biome.and_then(|b| near.get_mut(b)) {
                    *distance = distance.min(radius);
                }
            }
        }
        let is_stand = |[number, i]: [usize; 2]| i < self.biomes[number].stands.len();
        self.todo.make_contiguous().sort_by(|&a, &b| {
            let by_distance = near[a[0]].total_cmp(&near[b[0]]);
            by_distance.then(is_stand(a).cmp(&is_stand(b)))
        });
    }

    /// Grow the next stand or grass with `nursery`. Returns whether all are grown.
    pub fn step<N: Nursery<Stand = S, Lawn = L>>(&mut self, nursery: &mut N) -> bool {
        let Some([number, i]) = self.todo.pop_front() else {
            return true;
        };
        let biome = &self.biomes[number];
        let key = Key::new(self.seed).child(math::count(number) + 1);
        let glades = key.child(GLADES);
        if let Some(stand) = biome.stands.get(i) {
            let key = key.child(math::count(i));
            let layer = Layer::stand(nursery, (stand, number), self.reach, [key, glades]);
            self.land.layers.extend(layer);
        } else {
            let lawn = biome
                .grass
                .as_ref()
                .and_then(|grass| nursery.add_lawn(grass, self.seed));
            if let Some((id, [size, far])) = lawn {
                let cover = (Cover::Lawn(id), number);
                // The same for all biomes, so that their grasses meet without gaps.
                let border = Key::new(self.seed).child(BORDER);
                self.land
                    .layers
                    .push(Layer::new(cover, size, far.min(self.reach), border));
            }
        }

        self.todo.is_empty()
    }

    /// How many stands and grasses are grown, and how many there are in all.
    #[must_use]
    pub fn progress(&self) -> [usize; 2] {
        let all = self.biomes.iter().map(|biome| biome.stands.len() + 1).sum();

        [all - self.todo.len(), all]
    }

    /// The land with what is grown so far, to follow the camera while the rest grows.
    pub const fn land_mut(&mut self) -> &mut Land<S, L> {
        &mut self.land
    }

    /// The land, with what is grown so far.
    #[must_use]
    pub fn finish(self) -> Land<S, L> {
        self.land
    }
}

impl<S: Copy, L: Copy> Layer<S, L> {
    /// A layer without squares, of a cover that belongs to a biome.
    const fn new((cover, biome): (Cover<S, L>, usize), size: f32, reach: f32, key: Key) -> Self {
        Self {
            cover,
            biome,
            size,
            reach,
            key,
            middle: None,
            filled: BTreeMap::new(),
            missing: VecDeque::new(),
        }
    }

    /// The layer for a stand, unless nothing would grow. `glades` is the key of the biome's glades.
    fn stand<N: Nursery<Stand = S, Lawn = L>>(
        nursery: &mut N,
        (stand, biome): (&Stand, usize),
        reach: f32,
        [key, glades]: [Key; 2],
    ) -> Option<Self> {
        if !(stand.density > 0.0 && stand.density.is_finite()) {
            return None;
        }
        let variants: Vec<_> = (0..VARIANTS).map(|i| Seed(key.child(i).bits())).collect();
        let members = stand.clump.clamp(1, 256);
        let (id, largest) = if members > 1 {
            nursery.add_clumps(&stand.species, &variants, members)
        } else {
            nursery.add_stand(&stand.species, &variants)
        };
        let reach = reach.min(largest * REACH);
        nursery.set_reach(id, reach);
        let size = reach / SQUARES;
        // No closer than 10 cm, and at least one place per square.
        let spacing = (100.0 / (stand.density / float(members)).sqrt()).clamp(0.1, size);
        let [low, high] = stand.scale.map(|s| s.clamp(0.01, 100.0));
        let cover = Cover::Stand {
            id,
            spacing: size / float(round(size / spacing, 4096).max(1)),
            clumping: stand.clumping.clamp(0.0, 1.0),
            scale: [low.min(high), low.max(high)],
            glades: (largest >= TREE).then_some(glades),
            // A clump stands on the lowest ground under it, so that none of it floats.
            sink: if members > 1 { largest * 0.5 } else { 0.0 },
        };

        Some(Self::new((cover, biome), size, reach, key))
    }

    /// Number of places to look at in a square.
    fn cost(&self) -> u32 {
        match self.cover {
            Cover::Stand { spacing, .. } => {
                let edge = round(self.size / spacing, 4096);
                edge * edge
            }
            Cover::Lawn(_) => 81,
            Cover::Hills => (HILL_STEPS + 1) * (HILL_STEPS + 1),
        }
    }

    /// The distance between `eye` and a square.
    fn distance(&self, eye: Vec2, square: [i32; 2]) -> f32 {
        let low = corner(square) * self.size;

        eye.distance(eye.clamp(low, low + self.size))
    }

    /// Remove squares that are too far away, and list those that are missing. Returns whether the
    /// camera is in another square than before.
    fn follow<G: Garden<Stand = S, Lawn = L>>(&mut self, plants: &mut G, eye: Vec2) -> bool {
        let at = (eye / self.size).floor();
        let middle = [whole(at.x), whole(at.y)];
        if self.middle == Some(middle) {
            return false;
        }
        self.middle = Some(middle);

        // A little more than the reach, so that going back and forth does not repeat the work.
        let gone = self
            .filled
            .keys()
            .copied()
            .filter(|&s| self.distance(eye, s) > self.reach + self.size * 2.0);
        for square in gone.collect::<Vec<_>>() {
            self.filled.remove(&square);
            match self.cover {
                Cover::Stand { id, .. } => plants.place(id, square, &[]),
                Cover::Lawn(id) => plants.unsow(id, square),
                Cover::Hills => {}
            }
        }

        let n = whole((self.reach / self.size).ceil()) + 1;
        let around = (-n..=n).flat_map(|z| {
            (-n..=n).map(move |x| [middle[0].saturating_add(x), middle[1].saturating_add(z)])
        });
        // The camera can be anywhere in its square.
        let near = self.reach + self.size * 1.5;
        let mut missing: Vec<_> = around
            .filter(|s| !self.filled.contains_key(s))
            .map(|s| (self.distance(eye, s), s))
            .filter(|&(distance, _)| distance < near)
            .map(|(distance, s)| (distance / self.reach.max(1e-3), s))
            .collect();
        missing.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.missing = missing.into();

        true
    }

    /// What covering a square takes, worked out without the garden: the placements of a stand, or
    /// the heights of hills. Any thread can do it.
    fn plan(&self, square: [i32; 2], ground: &(dyn Fn(f32, f32) -> Spot + Sync)) -> Plan {
        let low = corner(square) * self.size;
        let key = self.key.child(bits(square[0])).child(bits(square[1]));
        match self.cover {
            Cover::Stand {
                spacing,
                clumping,
                scale,
                glades,
                sink,
                ..
            } => {
                let stand = Scatter {
                    low,
                    spacing,
                    clumping,
                    scale,
                    glades,
                    sink,
                    biome: self.biome,
                    clumps: self.key,
                };
                Plan::Plants(stand.placements(round(self.size / spacing, 4096), key, ground))
            }
            Cover::Lawn(_) => Plan::Lawn,
            Cover::Hills => Plan::Hill(hill(low, ground)),
        }
    }

    /// Cover a square as `plan` says.
    fn fill<G: Garden<Stand = S, Lawn = L>>(
        &mut self,
        plants: &mut G,
        (square, plan): ([i32; 2], Plan),
        ground: &dyn Fn(f32, f32) -> Spot,
    ) {
        let hill = match (self.cover, plan) {
            (Cover::Stand { id, .. }, Plan::Plants(placements)) => {
                plants.place(id, square, &placements);
                None
            }
            (Cover::Lawn(id), _) => {
                let grows = |x: f32, z: f32| covers(Vec2::new(x, z), self.biome, self.key, ground);
                plants.sow(id, square, &|x, z| ground(x, z).height, &grows);
                None
            }
            (_, Plan::Hill(hill)) => Some(hill),
            (_, Plan::Plants(_) | Plan::Lawn) => None,
        };
        self.filled.insert(square, hill);
    }
}

/// How to spread the plants of a stand in a square.
struct Scatter {
    /// The lowest corner of the square.
    low: Vec2,
    /// Metres between the places where a plant can stand.
    spacing: f32,
    /// See [`Stand::clumping`].
    clumping: f32,
    /// See [`Stand::scale`].
    scale: [f32; 2],
    /// Where the glades of the biome are, if they stay free of these plants.
    glades: Option<Key>,
    /// The radius in metres within which a plant stands on the lowest ground: for clumps, which
    /// stand on one height. 0 for plants that stand where their foot is.
    ///
    /// shortcut: on a steep slope, the uphill side of a clump sinks into the ground; tilt clumps
    /// with it if that shows.
    sink: f32,
    /// The biome.
    biome: usize,
    /// Where the clumps are, the same for all squares.
    clumps: Key,
}

impl Scatter {
    /// The plants at `n` by `n` places.
    /// The rows are worked out on all cores, except on wasm.
    fn placements(
        &self,
        n: u32,
        key: Key,
        ground: &(dyn Fn(f32, f32) -> Spot + Sync),
    ) -> Vec<Placement> {
        let rows: Vec<u32> = (0..n).collect();
        let row = |&z: &u32| -> Vec<Placement> {
            (0..n)
                .filter_map(|x| self.placement([x, z], key.child(z * n + x), ground))
                .collect()
        };

        each(&rows, row).concat()
    }

    /// The plant at one place, if any grows there.
    ///
    /// shortcut: stands do not know of each other, so a bush can stand in a tree; give trunks a
    /// shared grid when that shows.
    fn placement(
        &self,
        [x, z]: [u32; 2],
        key: Key,
        ground: &dyn Fn(f32, f32) -> Spot,
    ) -> Option<Placement> {
        let jitter = Vec2::new(key.unit(Purpose::BendX), key.unit(Purpose::BendZ));
        let at = self.low + (Vec2::new(float(x), float(z)) + jitter) * self.spacing;
        // Clumps are some plants wide.
        let wave = self
            .clumps
            .noise(Vec3::new(at.x, 0.5, at.y) / (self.spacing * 5.0 + 3.0));
        let mut share = math::lerp(1.0, math::smoothstep(0.45, 0.7, wave), self.clumping);
        // Trees leave glades, tens of metres wide, between groves.
        if let Some(glades) = self.glades {
            let grove =
                glades.noise2(at / GLADE) * 0.7 + glades.child(1).noise2(at / (GLADE * 0.3)) * 0.3;
            // A few stand alone in them.
            share *= math::lerp(0.08, 1.0, math::smoothstep(0.3, 0.55, grove));
        }
        if key.unit(Purpose::Chance) >= share || !grows(at, self.biome, key, ground) {
            return None;
        }

        let around = if self.sink > 0.0 {
            [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y].as_slice()
        } else {
            &[]
        };
        let height = around
            .iter()
            .map(|&d| at + d * self.sink)
            .fold(ground(at.x, at.y).height, |h, p| {
                h.min(ground(p.x, p.y).height)
            });

        Some(Placement {
            pos: Vec3::new(at.x, height, at.y),
            yaw: key.unit(Purpose::Roll) * math::TAU,
            scale: math::lerp(self.scale[0], self.scale[1], key.unit(Purpose::Length)),
            seed: key.bits(),
        })
    }
}

/// Whether the ground at a place belongs to a biome, with a frayed border.
fn grows(at: Vec2, biome: usize, key: Key, ground: &dyn Fn(f32, f32) -> Spot) -> bool {
    // Water and roads have sharp edges.
    if ground(at.x, at.y).biome.is_none() {
        return false;
    }
    let key = key.child(at.x.to_bits()).child(at.y.to_bits());
    let moved = at + Vec2::new(key.signed(Purpose::Angle), key.signed(Purpose::Azimuth)) * FRAY;

    ground(moved.x, moved.y).biome == Some(biome)
}

/// Whether the ground at a place belongs to a biome, with a border that `key` frays smoothly, for
/// grass: a key that all biomes share gives each place to exactly one of them.
fn covers(at: Vec2, biome: usize, key: Key, ground: &dyn Fn(f32, f32) -> Spot) -> bool {
    // Water and roads have sharp edges.
    if ground(at.x, at.y).biome.is_none() {
        return false;
    }
    let wave = |key: Key| (key.noise2(at / FRAY) - 0.5) * 2.0 * FRAY;
    let moved = at + Vec2::new(wave(key), wave(key.child(1)));

    ground(moved.x, moved.y).biome == Some(biome)
}

/// The square of ground at `low`.
fn hill(low: Vec2, ground: &dyn Fn(f32, f32) -> Spot) -> Hill {
    let steps = 0..=HILL_STEPS;
    let at = steps
        .clone()
        .flat_map(|z| steps.clone().map(move |x| Vec2::new(float(x), float(z))));
    let heights = at.map(|t| {
        let p = low + t * (HILL / float(HILL_STEPS));
        ground(p.x, p.y).height
    });

    Hill {
        low: low.to_array(),
        high: (low + HILL).to_array(),
        height: heights.fold(f32::MAX, f32::min),
    }
}

/// The lowest corner of a square with the edge 1.
#[expect(
    clippy::cast_precision_loss,
    reason = "squares further away than 16 million are not exact anyway"
)]
pub(crate) const fn corner(square: [i32; 2]) -> Vec2 {
    Vec2::new(square[0] as f32, square[1] as f32)
}

/// A whole number in the range of `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "floats saturate, and half the range is enough"
)]
const fn whole(x: f32) -> i32 {
    x as i32
}

/// The bits of `i`, for hashing.
const fn bits(i: i32) -> u32 {
    i.cast_unsigned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two biomes that meet at x = 0, and water beyond z = 50.
    fn halves(x: f32, z: f32) -> Spot {
        Spot {
            height: x * 0.1,
            biome: (z < 50.0).then_some(usize::from(x > 0.0)),
        }
    }

    #[test]
    fn grasses_share_their_border() {
        let key = Key::new(Seed(3));
        let mut frayed = 0;
        for i in 0..2000 {
            // Far enough from the water that frays into nothing.
            let at = Vec2::new(float(i % 40) - 20.0, float(i / 40) * 0.6);
            let owners = (0..2).filter(|&b| covers(at, b, key, &halves)).count();
            assert_eq!(owners, 1, "{at}");
            frayed += usize::from(covers(at, usize::from(at.x <= 0.0), key, &halves));
        }
        assert!(frayed > 20, "{frayed}");
    }

    #[test]
    fn plants_stay_in_their_biome_on_the_ground() {
        let key = Key::new(Seed(1));
        let stand = Scatter {
            low: Vec2::splat(-100.0),
            spacing: 2.0,
            clumping: 0.5,
            scale: [0.5, 1.5],
            glades: None,
            sink: 0.0,
            biome: 1,
            clumps: key,
        };
        let plants = stand.placements(100, key, &halves);
        assert!(plants.len() > 1000, "{}", plants.len());
        for plant in &plants {
            assert!(plant.pos.x > -FRAY && plant.pos.z < 50.0, "{plant:?}");
            assert!((plant.pos.y - plant.pos.x * 0.1).abs() < 1e-4);
            assert!((0.5..=1.5).contains(&plant.scale));
        }
        assert_eq!(plants, stand.placements(100, key, &halves));
    }

    /// Plants in the squares of [`places_are_pinned`].
    const COUNT: u32 = 205;

    /// The same seed and ground give the same plants and hills, also after code moves.
    #[test]
    fn places_are_pinned() {
        let key = Key::new(Seed(7));
        let mut hash = Key::new(Seed(0));
        let mut count = 0;
        for (i, square) in [[-1, 0], [0, 0], [3, -2]].into_iter().enumerate() {
            let low = corner(square) * 20.0;
            let stand = Scatter {
                low,
                spacing: 1.7,
                clumping: 0.4,
                scale: [0.8, 1.2],
                glades: Some(key),
                sink: 0.0,
                biome: i % 2,
                clumps: key,
            };
            let square_key = key.child(bits(square[0])).child(bits(square[1]));
            for p in stand.placements(12, square_key, &halves) {
                count += 1;
                let numbers = [p.pos.x, p.pos.y, p.pos.z, p.yaw, p.scale];
                hash = numbers
                    .iter()
                    .fold(hash.child(p.seed), |h, n| h.child(n.to_bits()));
            }
            let hill = hill(low, &halves);
            hash = hash.child(hill.height.to_bits());
        }
        assert_eq!((count, hash.bits()), (COUNT, 2_764_241_149));
    }

    /// Remembers which squares were covered.
    #[derive(Default)]
    struct Squares(Vec<(u32, [i32; 2])>);

    impl Nursery for Squares {
        type Stand = u32;
        type Lawn = u32;

        fn add_stand(&mut self, species: &Species, _: &[Seed]) -> (u32, f32) {
            (0, if species.name == "Oak" { 12.0 } else { 0.5 })
        }

        fn set_reach(&mut self, _: u32, _: f32) {}

        fn add_lawn(&mut self, _: &Species, _: Seed) -> Option<(u32, [f32; 2])> {
            Some((1, [16.0, 90.0]))
        }
    }

    impl Garden for Squares {
        type Stand = u32;
        type Lawn = u32;

        fn place(&mut self, stand: u32, square: [i32; 2], _: &[Placement]) {
            self.0.push((stand, square));
        }

        fn sow(
            &mut self,
            lawn: u32,
            square: [i32; 2],
            _: &dyn Fn(f32, f32) -> f32,
            _: &dyn Fn(f32, f32) -> bool,
        ) {
            self.0.push((lawn, square));
        }

        fn unsow(&mut self, _: u32, _: [i32; 2]) {}
    }

    /// Dense flowers must not keep the grass away: the first frame covers the ground under the
    /// camera in every layer.
    #[test]
    fn no_layer_waits_for_the_others() {
        let mut squares = Squares::default();
        let biomes = [crate::biome::meadows()];
        let mut land = Land::new(&mut squares, &biomes, Seed(3), 300.0);
        land.update(&mut squares, Vec3::new(1.0, 0.0, 1.0), &|_, _| Spot {
            height: 0.0,
            biome: Some(0),
        });
        let stands = biomes[0].stands.len();
        let under = squares
            .0
            .iter()
            .filter(|(_, square)| *square == [0, 0])
            .count();
        assert_eq!(under, stands + 1, "{:?}", squares.0);
    }

    /// The grass of the biome under the camera grows first, and its plants show before the rest
    /// has grown.
    #[test]
    fn the_biome_in_view_grows_first() {
        let mut squares = Squares::default();
        let biomes = [crate::biome::woodland(), crate::biome::meadows()];
        let mut work = Groundwork::new(&biomes, Seed(3), 300.0);
        let eye = Vec3::new(80.0, 0.0, 0.0);
        work.nearest_first(Vec2::new(eye.x, eye.z), &halves);
        assert!(!work.step(&mut squares));

        let land = work.land_mut();
        assert!(matches!(land.layers[1].cover, Cover::Lawn(_)));
        assert_eq!(land.layers[1].biome, 1);
        land.update(&mut squares, eye, &halves);
        assert!(
            squares.0.iter().any(|&(lawn, _)| lawn == 1),
            "{:?}",
            squares.0
        );

        while !work.step(&mut squares) {}
        assert_eq!(work.progress(), [work.progress()[1]; 2]);
        let last = work.land_mut().layers.last().map(|layer| layer.biome);
        assert_eq!(last, Some(0));
    }
}
