//! What stands where: plants, the ground, and things for climbers to grow on.

mod land;
mod props;

use fauna::math;
use fauna::render::scatter;
use fauna::render::{LawnId, Taa};
use fauna::species::{self, Habit};
use fauna::{
    Atmosphere, Biome, Clouds, Daylight, Field, Finish, Grade, Groundwork, Host, Landscape, Look,
    Occlusion, Placement, Plants, Seed, Species, SpeciesId, Surface,
};
use game_toolkit::prelude::{
    Color, DirectionalLight, DirectionalShadow, Fog, Frame, Graphics, HeightFog, Lights,
    MaterialDesc, MaterialId, MeshId, MeshInstance, Tonemap, TonemapCurve, transform, wgpu,
};
use glam::{Vec2, Vec3};

use land::{Ground, Land};
use props::Prop;

use crate::meter::{Mark, Meter};

/// The colour of the sky and of everything far away.
const MIST: [f32; 3] = [0.66, 0.74, 0.70];
/// The same at night.
const NIGHT_MIST: [f32; 3] = [0.06, 0.08, 0.14];

/// How fast the wind carries the clouds, in metres per second, in a fresh breeze.
const CLOUD_SPEED: f32 = 15.0;

/// How high the eyes of someone standing are, in metres: where the camera looks in the forest
/// and the land.
pub const EYES: f32 = 1.7;

/// The weather of the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    /// Where the sun, the moon and the stars are, and how hazy it is: 1 as usual, 0 for none.
    pub daylight: Daylight,
    /// How much of the sky the clouds cover, from 0 to 1.
    pub clouds: f32,
    /// How much faster than the clock the clouds live: faster when time passes quickly.
    pub haste: f32,
    /// How strong the sun's light on the scene is: 1 as the sky gives it.
    pub sunlight: f32,
}

impl Sky {
    /// How much it is day, from 0 at night to 1.
    fn day(self) -> f32 {
        math::smoothstep(-0.1, 0.1, self.daylight.sun.y)
    }

    /// The colour of the sky and of everything far away, where the sky is not drawn.
    fn mist(self) -> [f32; 3] {
        let day = self.day();
        std::array::from_fn(|i| math::lerp(NIGHT_MIST[i], MIST[i], day))
    }
}

/// Where the plants are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// One plant of the chosen species.
    Single,
    /// Climbers and moss on an old wall.
    Wall,
    /// Grass and flowers.
    Meadow,
    /// Thousands of trees.
    Forest,
    /// Biomes without end.
    Land,
}

impl Scene {
    /// All scenes.
    pub const ALL: [Self; 5] = [
        Self::Single,
        Self::Wall,
        Self::Meadow,
        Self::Forest,
        Self::Land,
    ];

    /// Its name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Single => "Plant",
            Self::Wall => "Wall",
            Self::Meadow => "Meadow",
            Self::Forest => "Forest",
            Self::Land => "Land",
        }
    }
}

/// What to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The scene.
    pub scene: Scene,
    /// The species in the middle of it.
    pub species: Species,
    /// The seed.
    pub seed: u32,
    /// The look of the plants.
    pub finish: Finish,
}

/// The scene.
pub struct Stage {
    /// All plants.
    pub plants: Plants,
    /// What is shown, to notice changes.
    shown: Option<Request>,
    /// The look of the ground and the props.
    stone: MaterialId,
    /// The look of the ground of the landscape.
    floor: fauna::render::FloorMaterials,
    /// The ground.
    ground: MeshId,
    /// Things to grow on, with their meshes.
    props: [(Prop, MeshId); 4],
    /// The number of the prop in use.
    prop: Option<usize>,
    /// The endless land, if it is shown.
    land: Option<(Land, Landscape)>,
    /// The land while its species grow, one a frame.
    growing: Option<(Land, Groundwork<SpeciesId, LawnId>)>,
    /// Whether nothing grows on it yet.
    is_new: bool,
    /// The ground of that.
    pieces: Ground,
    /// The single plant that is shown, if there is one.
    subject: Option<SpeciesId>,
    /// The middle of what is shown.
    pub center: Vec3,
    /// Its size.
    pub size: f32,
    /// The colour of the sky, from the last [`Self::light`].
    mist: [f32; 3],
    /// The sky and its fog.
    atmosphere: Atmosphere,
    /// Whether the last [`Self::light`] used [`Self::atmosphere`].
    has_sky: bool,
    /// How far the wind has carried the clouds, in metres along x and z.
    drift: Vec2,
    /// How long the clouds have lived, in seconds.
    cloud_age: f32,
    /// The look of a film, after the fog.
    grade: Grade,
    /// Shade where things meet, before the fog.
    occlusion: Occlusion,
    /// Edges smoothed over frames, after the fog and before the grade, where it is on.
    #[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
    dlaa: Option<fauna::render::Dlaa>,
    /// Edges smoothed over frames by TAA, where it was asked for.
    taa: Option<Taa>,
}

impl Stage {
    /// An empty stage, with TAA if `taa`.
    pub fn new(gfx: &mut Graphics, taa: bool) -> Self {
        let ground = props::ground();
        let props = [
            props::wall(),
            props::boulder(),
            props::pole(),
            props::pergola(),
        ]
        .map(|prop| {
            let mesh = gfx.create_mesh(&prop.vertices, &prop.indices);
            (prop, mesh)
        });

        // Before the sky, so that the fog lies over it.
        let occlusion = Occlusion::new(gfx);
        let atmosphere = Atmosphere::new(gfx);
        // The fog lays the occlusion over the scene, which spares a pass.
        atmosphere.shade_with(gfx, &occlusion);
        #[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
        let dlaa = fauna::render::Dlaa::new(gfx);
        let taa = taa.then(|| Taa::new(gfx));
        Self {
            occlusion,
            atmosphere,
            #[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
            dlaa,
            taa,
            grade: Grade::new(gfx, Look::FILM),
            has_sky: false,
            drift: Vec2::ZERO,
            cloud_age: 0.0,
            plants: Plants::new(gfx, Finish::Natural),
            shown: None,
            floor: fauna::render::FloorMaterials::new(gfx),
            stone: gfx.create_material(&MaterialDesc::new(
                "studio.props",
                include_str!("stage/props.wgsl"),
            )),
            ground: gfx.create_mesh(&ground.vertices, &ground.indices),
            props,
            prop: None,
            land: None,
            growing: None,
            is_new: false,
            pieces: Ground::default(),
            subject: None,
            center: Vec3::Y,
            size: 2.0,
            mist: MIST,
        }
    }

    /// Move the camera of `gfx` by this frame's fraction of a pixel, where DLAA or TAA is on.
    /// Call it every frame, once the camera is in place.
    pub fn jitter(&mut self, gfx: &mut Graphics) {
        #[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
        if let Some(dlaa) = &mut self.dlaa {
            dlaa.jitter(&mut gfx.camera3d);
        }
        if let Some(taa) = &mut self.taa {
            taa.jitter(&mut gfx.camera3d);
        }
    }

    /// Show `request`. Does nothing if that is already there. Returns whether something changed.
    pub fn show(&mut self, gfx: &mut Graphics, request: &Request) -> bool {
        if self.shown.as_ref() == Some(request) {
            return false;
        }
        #[cfg(all(feature = "dlss", not(target_arch = "wasm32")))]
        if let Some(dlaa) = &self.dlaa {
            dlaa.reset();
        }
        if let Some(taa) = &self.taa {
            taa.reset();
        }

        self.plants.set_finish(request.finish);
        self.prop = None;
        self.subject = None;
        self.land = None;
        self.growing = None;
        self.pieces.clear(gfx);
        match request.scene {
            Scene::Single => self.show_single(gfx, request),
            Scene::Wall => self.show_wall(gfx, request),
            Scene::Meadow => self.show_meadow(gfx, request),
            Scene::Forest => self.show_forest(gfx, request),
            Scene::Land => self.show_land(request),
        }
        self.shown = Some(request.clone());

        true
    }

    /// One plant, with something to grow on if it needs that.
    fn show_single(&mut self, gfx: &Graphics, request: &Request) {
        let seed = Seed(request.seed);
        let (prop, root) = match &request.species.habit {
            Habit::Climber(growth) if growth.hang => (3, Vec3::new(-1.1, 0.02, 0.1)),
            Habit::Climber(growth) if growth.leaf_size > 0.2 => (2, Vec3::new(0.0, 0.0, 0.16)),
            Habit::Climber(_) => (0, Vec3::new(-0.2, 0.0, 0.17)),
            Habit::Moss(_) => (1, Vec3::new(0.1, 0.75, 0.2)),
            Habit::Grass(growth) => {
                self.sow(gfx, &request.species, seed, 2.0 + growth.height * 2.0);
                (self.center, self.size) = (Vec3::Y * growth.height * 0.4, 1.2 + growth.height);
                return;
            }
            Habit::Branching(_) | Habit::Flower(_) | Habit::Mushroom(_) | Habit::Cactus(_) => {
                let id = self.plants.add_species(gfx, &request.species, &[seed]);
                self.plants.place(
                    id,
                    &[Placement {
                        pos: Vec3::ZERO,
                        yaw: 0.0,
                        scale: 1.0,
                        seed: 0,
                    }],
                );
                self.subject = Some(id);
                self.frame(self.plants.bounds(id));
                return;
            }
        };

        self.prop = Some(prop);
        let surface = self.props[prop].0.surface();
        let id = self.plants.add_hosted(
            gfx,
            &request.species,
            seed,
            &Host {
                surface: &surface,
                root,
            },
        );
        self.subject = Some(id);
        self.frame(self.plants.bounds(id));
    }

    /// The largest extent of the single plant.
    pub fn extent(&self) -> f32 {
        self.subject.map_or(0.0, |id| {
            let [low, high] = self.plants.bounds(id);
            (high - low).max_element()
        })
    }

    /// Triangles of the single plant in each level of detail.
    pub fn triangles(&self) -> Vec<u32> {
        self.subject.map_or_else(Vec::new, |id| {
            self.plants
                .triangles(id)
                .into_iter()
                .filter(|&n| n > 0)
                .collect()
        })
    }

    /// Sow grass up to `radius` metres from the middle.
    fn sow(&mut self, gfx: &Graphics, species: &Species, seed: Seed, radius: f32) {
        let height = |x: f32, z: f32| (x.hypot(z) < radius * 1.45).then_some(0.0);
        let field = Field {
            low: [-radius; 2],
            high: [radius; 2],
            height: &height,
        };
        self.plants.sow(gfx, species, seed, &field);
    }

    /// Look at the box `[low, high]`.
    fn frame(&mut self, [low, high]: [Vec3; 2]) {
        let size = high - low;
        self.center = (low + high) * 0.5;
        self.size = size.y.max(size.x.max(size.z) * 0.8).max(0.05);
    }

    /// Climbers and moss on the old wall.
    fn show_wall(&mut self, gfx: &Graphics, request: &Request) {
        self.prop = Some(0);
        let seed = Seed(request.seed);
        let field = Field {
            low: [-7.0, 0.5],
            high: [7.0, 9.0],
            height: &|_, _| Some(0.0),
        };
        self.plants.sow(gfx, &species::meadow(), seed, &field);
        let surface = self.props[0].0.surface();
        let on = |x: f32, y: f32| Vec3::new(x, y, 0.17);
        let growing = [
            (species::ivy(), on(-1.5, 0.0)),
            (species::ivy(), on(-0.7, 0.0)),
            (species::monstera(), on(1.35, 0.0)),
            (species::liana(), on(0.5, 2.75)),
            (species::sheet_moss(), on(0.45, 0.5)),
            (species::cushion_moss(), Vec3::new(-0.2, 2.8, 0.0)),
        ];
        for (i, (species, root)) in (0..).zip(growing) {
            let seed = Seed(request.seed.wrapping_add(i));
            self.plants.add_hosted(
                gfx,
                &species,
                seed,
                &Host {
                    surface: &surface,
                    root,
                },
            );
        }

        let fern = self
            .plants
            .add_species(gfx, &species::fern(), &[Seed(request.seed)]);
        let foot = |x: f32, z: f32, yaw: f32| Placement {
            pos: Vec3::new(x, 0.0, z),
            yaw,
            scale: 0.7,
            seed: 0,
        };
        self.plants.place(
            fern,
            &[
                foot(0.2, 0.6, 0.0),
                foot(-2.2, 0.55, 2.0),
                foot(2.2, 0.8, 4.0),
            ],
        );
        self.frame([Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 2.8, 0.0)]);
    }

    /// Flowers around the chosen species.
    fn show_meadow(&mut self, gfx: &Graphics, request: &Request) {
        let blooming = [
            (species::daisy(), 260),
            (species::poppy(), 160),
            (species::lavender(), 60),
            (species::tulip(), 50),
        ];
        for (i, (species, n)) in (0..).zip(blooming) {
            let seed = Seed(request.seed.wrapping_add(i * 100));
            self.scatter(gfx, &species, (n, 1), [0.4, 9.0], seed);
        }
        let grass = match request.species.habit {
            Habit::Grass(_) => &request.species,
            _ => &species::meadow(),
        };
        self.sow(gfx, grass, Seed(request.seed), 60.0);
        self.center = Vec3::Y * 0.35;
        self.size = 2.2;
    }

    /// Many trees.
    fn show_forest(&mut self, gfx: &Graphics, request: &Request) {
        // Ferns grow in patches.
        let growing = [
            (species::oak(), 600, 1),
            (species::birch(), 1200, 1),
            (species::spruce(), 800, 1),
            (species::hazel(), 1000, 1),
            (species::fern(), 3000, 14),
        ];
        for (i, (species, n, clump)) in (0..).zip(growing) {
            let seed = Seed(request.seed.wrapping_add(i * 100));
            self.scatter(gfx, &species, (n, clump), [21.0, 260.0], seed);
        }
        self.sow(gfx, &species::lawn(), Seed(request.seed), 120.0);
        self.center = Vec3::Y * EYES;
        self.size = 9.5;
    }

    /// All biomes, without end.
    fn show_land(&mut self, request: &Request) {
        let land = Land::new(request.seed);
        let mut work = Groundwork::new(&Biome::presets(), Seed(request.seed), land::VIEW);
        let start = land.clearing();
        work.nearest_first(start, &|x, z| land.spot(x, z));
        self.center = Vec3::new(start.x, land.height(start) + EYES, start.y);
        self.size = 14.0;
        self.growing = Some((land, work));
    }

    /// The shape of the land, if the scene is one.
    fn shape(&self) -> Option<Land> {
        let growing = self.growing.as_ref().map(|(land, _)| *land);

        self.land.as_ref().map(|(land, _)| *land).or(growing)
    }

    /// Whether the scene is seen from where one stands in it, rather than from above.
    pub fn is_at_eye_level(&self) -> bool {
        matches!(
            self.shown.as_ref().map(|s| s.scene),
            Some(Scene::Forest | Scene::Land)
        )
    }

    /// Whether the camera can travel.
    pub fn is_endless(&self) -> bool {
        self.shape().is_some()
    }

    /// Height of the ground.
    pub fn height(&self, at: Vec2) -> f32 {
        self.shape().map_or(0.0, |land| land.height(at))
    }

    /// How many of the land's species are grown, and how many there are, while it grows.
    pub fn growth(&self) -> Option<[usize; 2]> {
        self.growing.as_ref().map(|(_, work)| work.progress())
    }

    /// Grow what comes into view for a camera at `eye`. Returns whether all of it is there.
    pub fn travel(&mut self, gfx: &mut Graphics, eye: Vec3) -> bool {
        if let Some((land, work)) = &mut self.growing {
            // One species a frame, so that the window keeps answering while the land grows, and
            // the plants of those grown already show.
            self.pieces.update(gfx, *land, eye);
            let spot = |x, z| land.spot(x, z);
            work.land_mut().update(&mut self.plants, eye, &spot);
            if Landscape::grow(work, gfx, &mut self.plants)
                && let Some((land, work)) = self.growing.take()
            {
                self.land = Some((land, Landscape::from_groundwork(work)));
                self.is_new = true;
            }
            return false;
        }
        let Some((land, landscape)) = &mut self.land else {
            return true;
        };
        let has_ground = self.pieces.update(gfx, *land, eye);
        let spot = |x, z| land.spot(x, z);
        if std::mem::take(&mut self.is_new) {
            // Loading may take a moment. Moving must not.
            let budget = std::mem::replace(&mut landscape.budget, u32::MAX);
            landscape.update(&mut self.plants, eye, &spot);
            landscape.budget = budget;
        }

        landscape.update(&mut self.plants, eye, &spot) && has_ground
    }

    /// Place `n` plants of a species in a ring, in clumps of `clump`.
    fn scatter(
        &mut self,
        gfx: &Graphics,
        species: &Species,
        (n, clump): (u32, u32),
        ring: [f32; 2],
        seed: Seed,
    ) {
        let variants = [0, 1, 2, 3].map(|i| Seed(seed.0.wrapping_add(i)));
        let id = if clump > 1 {
            self.plants.add_clumps(gfx, species, &variants, clump)
        } else {
            self.plants.add_species(gfx, species, &variants)
        };
        self.plants
            .place(id, &scatter(n / clump.max(1), ring, seed));
    }

    /// The areas of the sun's shadow maps: the first, and the outer ones.
    fn shadow_areas(
        &self,
        gfx: &Graphics,
        is_vast: bool,
    ) -> (DirectionalShadow, Vec<DirectionalShadow>) {
        let eye = Vec3::from(gfx.camera3d.eye);
        let ahead = (Vec3::from(gfx.camera3d.target) - eye).normalize_or(Vec3::X);
        let area =
            |radius: f32| DirectionalShadow::new((eye + ahead * radius * 0.7).to_array(), radius);
        if is_vast {
            // The outer maps at half resolution: they are wide, and their leaves many. The first
            // at three quarters: less, and the shadows of needles near the eye blur.
            let outer = |radius| area(radius).with_resolution(0.5);
            (
                area(20.0).with_resolution(0.75),
                vec![outer(90.0), outer(450.0)],
            )
        } else {
            let radius = (self.size * 1.6).clamp(0.5, 60.0);
            (
                DirectionalShadow::new(self.center.to_array(), radius),
                Vec::new(),
            )
        }
    }

    /// The light for this frame, for `sky`, `dt` seconds after the last.
    pub fn light(&mut self, gfx: &mut Graphics, sky: Sky, dt: f32) {
        self.mist = sky.mist();
        let wind = self.plants.settings.wind;
        let blows = Vec2::from(wind.direction).normalize_or(Vec2::X);
        self.drift += blows * CLOUD_SPEED * (0.3 + wind.strength) * dt * sky.haste;
        self.cloud_age += dt * sky.haste;
        let is_pixel = self
            .shown
            .as_ref()
            .is_some_and(|s| s.finish == Finish::Pixel);
        self.has_sky = self.plants.settings.sky && !is_pixel;
        gfx.tonemap = Tonemap::default()
            .with_exposure(self.plants.exposure(dt))
            // Sun, sky and lit leaves roll off to white instead of clipping to their hue.
            .with_curve(TonemapCurve::Agx)
            .with_bloom_threshold(1.5)
            .with_bloom_strength(0.07);
        let [r, g, b] = self.mist;
        let is_vast = matches!(
            self.shown.as_ref().map(|s| s.scene),
            Some(Scene::Forest | Scene::Land)
        );
        let (shadow, outer) = self.shadow_areas(gfx, is_vast);
        gfx.outer_shadows = outer;
        let (density, mist, falloff) = match self.shape() {
            Some(_) => (0.0011, 0.0012, 14.0),
            None => (if is_vast { 0.002 } else { 0.004 }, 0.006, 3.0),
        };
        let haze = sky.daylight.haze.clamp(0.0, 10.0);
        let (density, mist) = (density * haze, mist * haze);
        // The sky colours the light of the day and the night itself; without it the moon is
        // pale, blue and weak, and so is the sky at night.
        let day = if self.has_sky { 1.0 } else { sky.day() };
        let mix = |night: [f32; 3], day_color: [f32; 3]| {
            let [r, g, b] = std::array::from_fn(|i| math::lerp(night[i], day_color[i], day));
            Color::rgb(r, g, b)
        };
        let sun = DirectionalLight::new(
            sky.daylight.lamp().to_array(),
            mix([0.60, 0.70, 1.0], [1.0, 0.95, 0.84]),
            math::lerp(0.35, 1.75, day) * sky.sunlight.max(0.0),
        )
        .with_shadow(shadow);
        let fog =
            Fog::new(Color::rgb(r, g, b), density).with_height(HeightFog::new(0.0, falloff, mist));
        gfx.lights = Lights::default()
            .with_ambient(mix([0.35, 0.45, 0.80], [0.80, 0.90, 1.0]))
            .with_ambient_intensity(if is_vast { 0.6 } else { 0.42 } * math::lerp(0.22, 1.0, day))
            .with_directional(sun)
            .with_fog(fog);
        self.paint_sky(gfx, sky, haze);
    }

    /// Show the sky of scattered sunlight, unless the settings or pixel art want one colour.
    /// Call it after setting the lights: it moves their fog into the scene stage.
    fn paint_sky(&mut self, gfx: &mut Graphics, sky: Sky, haze: f32) {
        let is_pixel = self
            .shown
            .as_ref()
            .is_some_and(|s| s.finish == Finish::Pixel);
        self.atmosphere.set_enabled(gfx, self.has_sky);
        // Pixel art keeps the colours of its palette, and its sharp edges. TAA grades on its
        // way out, which spares the grade's own pass.
        let grade = self.plants.settings.grade && !is_pixel;
        if let Some(taa) = &self.taa {
            taa.set_enabled(gfx, !is_pixel);
            taa.set_look(grade.then(|| self.grade.look()));
        }
        let taa_grades = self.taa.is_some() && !is_pixel;
        self.grade.set_enabled(gfx, grade && !taa_grades);
        self.occlusion
            .set_enabled(gfx, self.plants.settings.occlusion && !is_pixel);
        if let (true, Some(fog)) = (self.has_sky, gfx.lights.fog) {
            let daylight = Daylight {
                haze,
                ..sky.daylight
            };
            let clouds = Clouds {
                cover: sky.clouds,
                drift: self.drift,
                age: self.cloud_age,
            };
            self.atmosphere.update(gfx, daylight, clouds, fog);
            self.atmosphere.light_scene(&mut gfx.lights);
            self.plants.set_sky_sides(self.atmosphere.sky_sides());
        }
    }

    /// Draw everything, and read the clock of `meter` in between.
    pub fn draw(&mut self, gfx: &mut Graphics, frame: &mut Frame, mut meter: Option<&mut Meter>) {
        let mut mark = |encoder: Option<&mut wgpu::CommandEncoder>, mark| {
            if let (Some(meter), Some(encoder)) = (meter.as_deref_mut(), encoder) {
                meter.mark(encoder, mark);
            }
        };
        self.plants.prepare(gfx);
        mark(frame.encoder_mut(), Mark::Start);
        frame.cast_shadows(gfx, |cast| self.plants.cast_shadows(cast));
        mark(frame.encoder_mut(), Mark::Shadows);
        let [r, g, b] = self.mist;
        let mut painter = frame.painter(gfx);
        painter.clear(Color::rgb(r, g, b));
        drop(painter);
        if self.has_sky {
            self.atmosphere.draw_sky(gfx, frame);
        }
        // The ground covers much of the view: before it, what hides it.
        frame.custom(gfx, |pass| self.plants.draw_first(pass));
        if self.shape().is_some() {
            let canopy = self.plants.canopy(gfx);
            let toward = gfx
                .lights
                .directional
                .map_or(Vec3::Y, |d| Vec3::from(d.direction));
            self.pieces.draw(gfx, frame, (self.floor, toward), canopy);
        } else {
            let mut painter = frame.painter(gfx);
            let instance = MeshInstance::new(transform::identity(), [1.0; 4]);
            let ground = instance.with_params([1.0, 0.0, 0.0, 0.0]);
            painter.mesh_ex(self.ground, ground, self.stone);
            if let Some(i) = self.prop {
                painter.mesh_ex(self.props[i].1, instance, self.stone);
            }
            drop(painter);
        }
        frame.custom(gfx, |pass| {
            mark(Some(&mut *pass.encoder), Mark::Ground);
            self.plants.draw(pass);
            mark(Some(&mut *pass.encoder), Mark::Plants);
        });
    }
}

impl Prop {
    /// Its surface, for plants to grow on.
    fn surface(&self) -> Surface {
        let positions: Vec<_> = self.vertices.iter().map(|v| Vec3::from(v.pos)).collect();

        Surface::new(&positions, &self.indices)
    }
}
