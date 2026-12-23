//! The program.

use std::path::PathBuf;
use std::time::Duration;

use fauna::lod::{SWITCH, SWITCH_MESH};
use fauna::math::float;
use fauna::{Daylight, Finish, Species, species::Habit};
use game_toolkit::prelude::winit::event::WindowEvent;
use game_toolkit::prelude::{
    Context, Frame, Game, Key, MouseButton, Result, ScaleFilter, ScaleMode, Ui,
};
use glam::{Vec2, Vec3};

use crate::args::Args;
use crate::meter::Meter;
use crate::orbit::Orbit;
use crate::panel::{Controls, Panels, Status, distance_for, next_seed};
use crate::stage::{EYES, Request, Scene, Sky, Stage};
use crate::theme;

/// How fast time passes when it does: a day in four minutes.
const HOURS_PER_SECOND: f32 = 0.1;
/// How much faster clouds live while time passes: not as fast as the clock, or they would race.
const HASTE: f32 = 20.0;
/// Hours from one new moon to the next.
const MOON_CYCLE: f32 = 29.53 * 24.0;
/// Radians per pixel of mouse movement.
const TURN_SPEED: f32 = 0.006;
/// Change of distance per line scrolled.
const ZOOM_STEP: f32 = 0.88;
/// Seconds until a picture is taken, so that the camera is at rest.
const SETTLE: f32 = 0.6;

/// The program.
pub struct App {
    /// Draws the panels.
    ui: Ui,
    /// The panels.
    panels: Panels,
    /// What the panels change.
    controls: Controls,
    /// The scene.
    stage: Stage,
    /// The species and the scene that the camera was last pointed at.
    framed: (usize, Scene),
    /// Where the camera is.
    orbit: Orbit,
    /// Where it is going.
    goal: Orbit,
    /// Whether the panels are hidden.
    bare: bool,
    /// Where to save a picture, until it is taken.
    screenshot: Option<PathBuf>,
    /// Whether to quit after the picture.
    is_photo: bool,
    /// Seconds since the start.
    shown_for: f32,
    /// Whether everything in view has grown.
    is_grown: bool,
    /// How fast the camera moves by itself over the endless land, in metres per second.
    travel: f32,
    /// How fast the camera turns by itself, in radians per second.
    spin: f32,
    /// Seconds to measure, with the clock once that has begun.
    measure: Option<(f32, Option<Meter>)>,
    /// How long the CPU worked on the last frame.
    cpu: Duration,
}

impl Game for App {
    fn init(ctx: &mut Context) -> Result<Self> {
        let args = Args::parse(std::env::args().skip(1))?;
        let mut species = Species::presets();
        if let Some(path) = &args.load {
            species[args.species] = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        }
        let controls = Controls {
            species,
            chosen: args.species,
            seed: args.seed,
            finish: args.finish,
            scene: args.scene,
            hour: args.hour,
            passing: false,
            turn: args.turn,
            haze: args.haze,
            clouds: args.clouds,
            moon: args.moon,
            sunlight: args.sunlight,
            moonlight: args.moonlight,
            quality: args.quality,
            scale: args.scale,
        };
        let mut stage = Stage::new(&mut ctx.gfx, args.aa() == crate::args::Aa::Taa);
        stage.show(&mut ctx.gfx, &request(&controls));
        stage.plants.settings.set_quality(args.quality);
        stage.plants.settings.level = args.level;
        stage.plants.settings.show_levels = args.show_levels;

        let mut goal = framing(&stage);
        if let Some([x, z]) = args.at.filter(|_| stage.is_endless()) {
            goal.target = Vec3::new(x, stage.height(Vec2::new(x, z)) + EYES, z);
        }
        goal.zoom(args.zoom);
        if let Some(distance) = args.distance {
            goal.zoom(distance / goal.distance);
        }
        goal.yaw = args.yaw.map_or(goal.yaw, f32::to_radians);
        goal.pitch = args.pitch.map_or(goal.pitch, f32::to_radians);

        // High-DPI windows draw the scene smaller, as the quality says, and scale it up. Stretch,
        // not fit: the shape matches up to rounding, and fit would leave a border pixel.
        ctx.gfx.set_scale_mode(ScaleMode::Stretch);
        ctx.gfx.set_scale_filter(ScaleFilter::Linear);

        let ui = Ui::new(&ctx.gfx)?;
        theme::install(&ui.ctx);

        Ok(Self {
            ui,
            panels: Panels::default(),
            framed: (controls.chosen, controls.scene),
            controls,
            stage,
            orbit: goal,
            goal,
            bare: args.bare,
            is_photo: args.screenshot.is_some(),
            screenshot: args.screenshot,
            shown_for: 0.0,
            is_grown: false,
            travel: args.travel,
            spin: args.spin.to_radians(),
            measure: args.measure.map(|seconds| (seconds, None)),
            cpu: Duration::ZERO,
        })
    }

    fn raw_window_event(&mut self, _ctx: &mut Context, event: &WindowEvent) -> bool {
        self.ui.on_window_event(event)
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        // Pixel art stays crisp: smooth scaling would blur its pixels.
        let size = (self.controls.finish != Finish::Pixel)
            .then(|| self.controls.quality.scene_size(ctx.gfx.window_size(), self.controls.scale))
            .flatten();
        ctx.gfx.set_virtual_resolution(size);
        self.keys(ctx);
        self.steer(ctx);
        let start = web_time::Instant::now();
        self.stage.show(&mut ctx.gfx, &request(&self.controls));
        self.follow();
        if self.stage.is_endless() {
            self.walk(ctx, dt);
        }
        self.goal.yaw += self.spin * dt;
        self.orbit.approach(&self.goal, dt);
        let eye = self.orbit.eye();
        let (floor, far) = if self.stage.is_endless() {
            (self.stage.height(Vec2::new(eye.x, eye.z)) + EYES, 1600.0)
        } else {
            (0.03, 400.0)
        };
        self.orbit.apply(&mut ctx.gfx.camera3d, floor, far);
        self.stage.jitter(&mut ctx.gfx);
        let was_grown = self.is_grown;
        self.is_grown |= self.stage.travel(&mut ctx.gfx, eye);
        if !was_grown {
            self.shown_for = 0.0;
        }

        if self.controls.passing {
            let hours = dt * HOURS_PER_SECOND;
            self.controls.hour = (self.controls.hour + hours).rem_euclid(24.0);
            self.controls.moon = (self.controls.moon + hours / MOON_CYCLE).rem_euclid(1.0);
        }
        let daylight = Daylight {
            moonlight: self.controls.moonlight,
            ..Daylight::at(self.controls.hour, self.controls.moon, self.controls.haze)
        };
        let sky = Sky {
            daylight: daylight.turned(self.controls.turn.to_radians()),
            clouds: self.controls.clouds,
            haste: if self.controls.passing { HASTE } else { 1.0 },
            sunlight: self.controls.sunlight,
        };
        self.stage.light(&mut ctx.gfx, sky, dt);

        // Loading must not count, and neither must what is still growing.
        self.shown_for += dt.min(0.1);
        // This is still the time of the last frame.
        self.take_measurement(ctx);
        self.cpu = start.elapsed();
        self.take_screenshot(ctx);
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame) {
        let start = web_time::Instant::now();
        let meter = self.measure.as_mut().and_then(|(_, meter)| meter.as_mut());
        self.stage.draw(&mut ctx.gfx, frame, meter);
        self.cpu += start.elapsed();
        if self.bare {
            return;
        }

        let status = self.status(ctx);
        let Self {
            ui,
            panels,
            controls,
            stage,
            goal,
            ..
        } = self;
        let mut distance = goal.distance;
        ui.run(&mut ctx.gfx, frame, |ectx| {
            panels.show(
                ectx,
                controls,
                &mut stage.plants.settings,
                &status,
                &mut distance,
            );
        });
        goal.zoom(distance / goal.distance);
    }
}

/// The camera that shows what `stage` shows: from about where one stands, nearly level, in the
/// forest and the land.
fn framing(stage: &Stage) -> Orbit {
    let mut orbit = Orbit::framing(stage.center, stage.size);
    if stage.is_at_eye_level() {
        // About 30 cm above the eyes at the usual distance.
        orbit.pitch = 0.02;
    }
    orbit
}

/// What `controls` ask to show.
fn request(controls: &Controls) -> Request {
    Request {
        scene: controls.scene,
        species: controls.species[controls.chosen].clone(),
        seed: controls.seed,
        finish: controls.finish,
    }
}

impl App {
    /// React to keys, unless a text field has them.
    fn keys(&mut self, ctx: &mut Context) {
        if self.ui.ctx.egui_wants_keyboard_input() {
            return;
        }

        if ctx.input.key_pressed(Key::Escape) {
            ctx.quit();
        }
        if ctx.input.key_pressed(Key::Space) {
            self.controls.seed = next_seed(self.controls.seed);
        }
        if ctx.input.key_pressed(Key::Tab) {
            self.bare = !self.bare;
        }
    }

    /// Move the camera's goal with the mouse.
    fn steer(&mut self, ctx: &Context) {
        // In pixels of the scene, which can be fewer than those of the window.
        let (dx, dy) = ctx.input.mouse_delta();
        let height = float(ctx.gfx.size().1.max(1));
        if ctx.input.mouse_held(MouseButton::Left) {
            let turn = TURN_SPEED * float(ctx.gfx.window_size().1) / height;
            self.goal.turn(-dx * turn, dy * turn);
        }
        if ctx.input.mouse_held(MouseButton::Right) || ctx.input.mouse_held(MouseButton::Middle) {
            self.goal.pan(-dx / height, dy / height);
        }

        let (_, lines) = ctx.input.scroll();
        self.goal.zoom(ZOOM_STEP.powf(lines));
    }

    /// Move over the endless land: with W, A, S and D, and by itself if it was told to.
    fn walk(&mut self, ctx: &Context, dt: f32) {
        let (s, c) = self.goal.yaw.sin_cos();
        let (ahead, right) = (Vec3::new(-s, 0.0, -c), Vec3::new(c, 0.0, -s));
        let mut step = ahead * self.travel;
        if !self.ui.ctx.egui_wants_keyboard_input() {
            let speed = self.goal.distance.max(8.0)
                * if ctx.input.key_held(Key::ShiftLeft) {
                    4.0
                } else {
                    1.0
                };
            for (key, direction) in [
                (Key::KeyW, ahead),
                (Key::KeyS, -ahead),
                (Key::KeyD, right),
                (Key::KeyA, -right),
            ] {
                if ctx.input.key_held(key) {
                    step += direction * speed;
                }
            }
        }
        self.goal.target += step * dt;
        let at = Vec2::new(self.goal.target.x, self.goal.target.z);
        self.goal.target.y = self.stage.height(at) + EYES;
    }

    /// Measure frames if asked to, print the result and quit.
    fn take_measurement(&mut self, ctx: &mut Context) {
        let Some((seconds, meter)) = &mut self.measure else {
            return;
        };
        if let Some(meter) = meter {
            meter.collect(&mut ctx.gfx, self.cpu);
            if self.shown_for > SETTLE + *seconds {
                println!("{}", meter.report());
                println!("{:?}", self.stage.plants.stats());
                let ((w, h), (sw, sh)) = (ctx.gfx.window_size(), ctx.gfx.size());
                println!("window {w} x {h}, scene {sw} x {sh}");
                self.measure = None;
                ctx.quit();
            }
        } else if self.shown_for > SETTLE {
            *meter = Meter::new(&mut ctx.gfx);
            if meter.is_none() {
                log::error!("this GPU has no clock to measure with");
                ctx.quit();
            }
        }
    }

    /// Point the camera at another plant or scene, but stay where it is when only a setting or the
    /// seed has changed.
    fn follow(&mut self) {
        let shown = (self.controls.chosen, self.controls.scene);
        if self.framed != shown {
            self.framed = shown;
            let yaw = self.goal.yaw;
            self.goal = framing(&self.stage);
            self.goal.yaw = yaw;
        }
    }

    /// The numbers for the panels.
    fn status(&self, ctx: &Context) -> Status {
        let is_grass = matches!(
            self.controls.species[self.controls.chosen].habit,
            Habit::Grass(_)
        );
        let height = ctx.gfx.size().1;
        let switches = if is_grass || self.controls.scene != Scene::Single {
            Vec::new()
        } else {
            let extent = self.stage.extent();
            let has_impostor = self.stage.triangles().len() > SWITCH_MESH.len();
            let limits: &[f32] = if has_impostor { &SWITCH } else { &SWITCH_MESH };
            limits
                .iter()
                .map(|&pixels| distance_for(pixels, extent, height))
                .collect()
        };

        Status {
            stats: self.stage.plants.stats(),
            triangles: self.stage.triangles(),
            switches,
            fps: ctx.time.fps,
            growth: self.stage.growth(),
        }
    }

    /// Take the picture once the view is at rest, and quit after it.
    fn take_screenshot(&mut self, ctx: &mut Context) {
        if !self.is_photo {
            return;
        }
        if self.shown_for > SETTLE
            && let Some(path) = self.screenshot.take()
        {
            let stats = self.stage.plants.stats();
            log::info!("{stats:?}, {:.0} fps", ctx.time.fps);
            ctx.gfx.request_screenshot(path);
        }
        if self.shown_for > SETTLE + 0.5 {
            ctx.quit();
        }
    }
}
