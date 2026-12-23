//! The panels around the view: species and seed on the left, their settings on the right, levels of
//! detail at the bottom.

mod levels;
pub use levels::distance_for;
mod species_form;
mod specimen;
mod widgets;

use egui::{
    Align2, Context, CursorIcon, Id, Pos2, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use fauna::render::Settings;
use fauna::seed::Key;
use fauna::species::Habit;
use fauna::{Finish, Quality, Seed, Species, Stats};
use game_toolkit::prelude::egui;

use crate::stage::Scene;
use crate::theme;
use specimen::Specimen;
use widgets::{Unit, button, choice, focus_ring, heading, sheet, slider, toggle};

/// Width of the panels at the sides.
const WIDTH: f32 = 292.0;
/// Space around the panels.
const GAP: f32 = 12.0;
/// Space between the edge of a panel and its contents.
const MARGIN: f32 = 16.0;
/// Height of the panel at the bottom.
const STRIP: f32 = 92.0;

/// What the panels change.
pub struct Controls {
    /// The species, with the changes made to them.
    pub species: Vec<Species>,
    /// The number of the chosen one.
    pub chosen: usize,
    /// The seed.
    pub seed: u32,
    /// The look of the plants.
    pub finish: Finish,
    /// Where the plants are.
    pub scene: Scene,
    /// The time of day, in hours from midnight.
    pub hour: f32,
    /// Whether time passes.
    pub passing: bool,
    /// How far the whole sky is turned around, in degrees: where the sun rises.
    pub turn: f32,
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
    /// How much the plants may cost.
    pub quality: Quality,
    /// The share of the window's width and height to draw the scene in, scaled up to fill it.
    pub scale: f32,
}

/// What the panels show.
pub struct Status {
    /// What was drawn.
    pub stats: Stats,
    /// Triangles of each level of detail of the plant.
    pub triangles: Vec<u32>,
    /// The distances in metres at which the levels of detail switch.
    pub switches: Vec<f32>,
    /// Frames per second.
    pub fps: f32,
    /// How many of the land's species are grown, and how many there are, while it grows.
    pub growth: Option<[usize; 2]>,
}

/// The heading of a group of species, and which of them belong to it.
type Kind = (&'static str, fn(&Species) -> bool);

/// The state of the panels themselves.
#[derive(Default)]
pub struct Panels {
    /// The pictures of the species.
    specimens: Vec<(Species, Specimen)>,
    /// The text in the window for pasting a species, while it is open.
    paste: Option<String>,
    /// What went wrong with that text.
    error: Option<String>,
}

impl Panels {
    /// Show the panels. `distance` is that of the camera.
    pub fn show(
        &mut self,
        ctx: &Context,
        controls: &mut Controls,
        settings: &mut Settings,
        status: &Status,
        distance: &mut f32,
    ) {
        let screen = ctx.content_rect().shrink(GAP);
        self.refresh(ctx, controls);

        let left = Rect::from_min_size(screen.min, vec2(WIDTH, screen.height()));
        area(ctx, "left", left, |ui| self.left(ui, controls, settings));
        let right = Rect::from_min_max(pos2(screen.right() - WIDTH, screen.top()), screen.max);
        area(ctx, "right", right, |ui| self.right(ui, controls, settings));
        let strip = Rect::from_min_max(
            pos2(left.right() + GAP, screen.bottom() - STRIP),
            pos2(right.left() - GAP, screen.bottom()),
        );
        if strip.width() > 300.0 {
            area(ctx, "strip", strip, |ui| {
                levels::show(ui, settings, status, distance);
            });
        }
        self.paste_window(ctx, controls);
    }

    /// Paint the pictures of new and changed species.
    fn refresh(&mut self, ctx: &Context, controls: &Controls) {
        // While a slider moves, the old picture will do.
        if ctx.input(|i| i.pointer.any_down()) && !self.specimens.is_empty() {
            return;
        }

        for (i, species) in controls.species.iter().enumerate() {
            match self.specimens.get_mut(i) {
                None => self
                    .specimens
                    .push((species.clone(), Specimen::new(ctx, species))),
                Some(known) if known.0 != *species => {
                    *known = (species.clone(), Specimen::new(ctx, species));
                }
                Some(_) => {}
            }
        }
    }

    /// The panel with species and seed.
    fn left(&self, ui: &mut Ui, controls: &mut Controls, settings: &mut Settings) {
        title(ui);
        seed_label(ui, controls);
        ui.add_space(8.0);
        let chosen = usize::from(controls.finish == Finish::Pixel);
        controls.finish =
            [Finish::Natural, Finish::Pixel][choice(ui, &["Natural", "Pixel art"], chosen)];
        let names = Scene::ALL.map(Scene::name);
        let chosen = Scene::ALL
            .iter()
            .position(|s| *s == controls.scene)
            .unwrap_or(0);
        controls.scene = Scene::ALL[choice(ui, &names, chosen)];
        quality(ui, controls, settings);

        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| self.gallery(ui, controls));
    }

    /// The species by kind.
    fn gallery(&self, ui: &mut Ui, controls: &mut Controls) {
        const COLUMNS: usize = 3;
        let kinds: [Kind; 7] = [
            (
                "Trees",
                |s| matches!(&s.habit, Habit::Branching(b) if b.height >= 5.0),
            ),
            (
                "Bushes & ferns",
                |s| matches!(&s.habit, Habit::Branching(b) if b.height < 5.0),
            ),
            ("Flowers", |s| matches!(s.habit, Habit::Flower(_))),
            ("Cacti", |s| matches!(s.habit, Habit::Cactus(_))),
            ("Mushrooms", |s| matches!(s.habit, Habit::Mushroom(_))),
            ("Climbers", |s| matches!(s.habit, Habit::Climber(_))),
            ("Moss & grass", |s| {
                matches!(s.habit, Habit::Moss(_) | Habit::Grass(_))
            }),
        ];
        let width = (ui.available_width() - 2.0 * 6.0 - 4.0) / widgets::units(COLUMNS);
        for (kind, belongs) in kinds {
            let members: Vec<_> = (0..controls.species.len())
                .filter(|&i| belongs(&controls.species[i]))
                .collect();
            if members.is_empty() {
                continue;
            }

            heading(ui, kind);
            for row in members.chunks(COLUMNS) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &i in row {
                        if self
                            .entry(
                                ui,
                                &controls.species[i].name,
                                i,
                                width,
                                i == controls.chosen,
                            )
                            .clicked()
                        {
                            controls.chosen = i;
                            controls.scene = if controls.scene == Scene::Meadow
                                && matches!(controls.species[i].habit, Habit::Grass(_))
                            {
                                Scene::Meadow
                            } else {
                                Scene::Single
                            };
                        }
                    }
                });
            }
        }
    }

    /// The label of species number `i`.
    fn entry(&self, ui: &mut Ui, name: &str, i: usize, width: f32, chosen: bool) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 84.0), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, name));
        let painter = ui.painter();
        let fill = if chosen || response.hovered() {
            theme::LABEL
        } else {
            theme::PAPER_DEEP.gamma_multiply(0.5)
        };
        painter.rect_filled(rect, 2, fill);
        let stroke = if chosen {
            Stroke::new(2.0, theme::MOSS)
        } else {
            Stroke::new(1.0, theme::EDGE.gamma_multiply(0.6))
        };
        painter.rect_stroke(rect, 2, stroke, StrokeKind::Inside);
        if let Some((_, specimen)) = self.specimens.get(i) {
            let picture = Rect::from_center_size(rect.center() - vec2(0.0, 9.0), vec2(52.0, 52.0));
            specimen.paint(ui, picture);
        }
        // Long names would not fit: their first word is enough.
        let short = if name.len() > 13 {
            name.split(' ').next().unwrap_or(name)
        } else {
            name
        };
        let at = rect.center_bottom() - vec2(0.0, 11.0);
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            short,
            theme::italic(14.0),
            theme::INK,
        );
        focus_ring(ui, &response, rect);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }

        response
    }

    /// The panel with the settings.
    fn right(&mut self, ui: &mut Ui, controls: &mut Controls, settings: &mut Settings) {
        let species = &mut controls.species[controls.chosen];
        ui.label(egui::RichText::new(&species.name).font(theme::italic(27.0)));
        ui.horizontal(|ui| {
            if button(ui, "Copy", false)
                .on_hover_text("Copy this species as JSON")
                .clicked()
                && let Ok(text) = serde_json::to_string_pretty(species)
            {
                ui.ctx().copy_text(text);
            }
            if button(ui, "Paste", false)
                .on_hover_text("Replace this species by one in JSON")
                .clicked()
            {
                self.paste = Some(String::new());
                self.error = None;
            }
            let preset = Species::presets().into_iter().nth(controls.chosen);
            if let Some(preset) = preset.filter(|p| p != species)
                && button(ui, "Reset", false)
                    .on_hover_text("Back to how it was")
                    .clicked()
            {
                *species = preset;
            }
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            let species = &mut controls.species[controls.chosen];
            ui.push_id(controls.chosen, |ui| species_form::show(ui, species));
            weather(ui, controls, settings);
            ui.add_space(12.0);
        });
    }

    /// The window for pasting a species.
    fn paste_window(&mut self, ctx: &Context, controls: &mut Controls) {
        let Some(mut text) = self.paste.take() else {
            return;
        };
        let mut open = true;
        let mut done = false;
        egui::Window::new("Paste a species")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Paste the JSON that Copy gave you:");
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .desired_rows(10)
                            .desired_width(380.0),
                    );
                });
                if let Some(error) = &self.error {
                    ui.colored_label(theme::WAX, error);
                }
                if button(ui, "Use it", true).clicked() {
                    match serde_json::from_str(&text) {
                        Ok(species) => {
                            controls.species[controls.chosen] = species;
                            done = true;
                        }
                        Err(error) => self.error = Some(format!("This is not a species: {error}")),
                    }
                }
            });
        if open && !done {
            self.paste = Some(text);
        }
    }
}

/// A panel at `rect`.
fn area(ctx: &Context, name: &str, rect: Rect, contents: impl FnOnce(&mut Ui)) {
    egui::Area::new(Id::unique(name))
        .fixed_pos(rect.min)
        .movable(false)
        .show(ctx, |ui| {
            // Claims the whole sheet, so that a drag on it does not turn the camera.
            ui.allocate_rect(rect, Sense::click_and_drag());
            sheet(ui, rect);
            let inner = rect.shrink(MARGIN);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.set_clip_rect(rect.shrink(4.0));
                contents(ui);
            });
        });
}

/// The name of the program.
fn title(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Fauna")
                .font(theme::italic(30.0))
                .color(theme::INK),
        );
        ui.add_space(-2.0);
        ui.label(
            egui::RichText::new("a studio for plants")
                .font(theme::plain(14.0))
                .color(theme::INK_SOFT),
        );
    });
}

/// The seed on a label with mounting tape. A click on the button draws a new one.
fn seed_label(ui: &mut Ui, controls: &mut Controls) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect.translate(vec2(1.0, 2.0)),
        2,
        egui::Color32::from_black_alpha(22),
    );
    painter.rect_filled(rect, 2, theme::LABEL);
    painter.rect_stroke(
        rect.shrink(4.0),
        1,
        Stroke::new(1.0, theme::EDGE),
        StrokeKind::Inside,
    );
    for corner in [rect.left_top(), rect.right_top()] {
        tape(ui, corner);
    }
    let left = rect.left() + 16.0;
    ui.painter().text(
        pos2(left, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        "Seed",
        theme::plain(13.0),
        theme::INK_SOFT,
    );
    let number = Rect::from_min_size(pos2(left - 4.0, rect.top() + 26.0), vec2(132.0, 38.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(number), |ui| {
        ui.style_mut().override_font_id = Some(theme::italic(34.0));
        ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        ui.spacing_mut().interact_size = number.size();
        ui.add(
            egui::DragValue::new(&mut controls.seed)
                .speed(0.1)
                .update_while_editing(false),
        )
        .on_hover_text(
            "Drag, or click to type a number. The same seed always grows the same plant.",
        );
    });

    let corner = Rect::from_min_size(
        pos2(rect.right() - 112.0, rect.top() + 30.0),
        vec2(100.0, 30.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(corner), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "New seed", true)
                .on_hover_text("Space")
                .clicked()
            {
                controls.seed = next_seed(controls.seed);
            }
        });
    });
}

/// Another seed, short enough to read out.
pub const fn next_seed(seed: u32) -> u32 {
    Key::new(Seed(seed)).bits() % 10_000
}

/// A strip of mounting tape over a corner of a label.
fn tape(ui: &Ui, at: Pos2) {
    let side = if at.x > ui.max_rect().center().x {
        -1.0
    } else {
        1.0
    };
    let along = vec2(19.0, -19.0 * side);
    let across = vec2(5.0, 5.0 * side);
    let middle = at + vec2(3.0 * side, 3.0);
    let corners = vec![
        middle - along * 0.6 - across,
        middle + along * 0.6 - across,
        middle + along * 0.6 + across,
        middle - along * 0.6 + across,
    ];
    let color = egui::Color32::from_rgba_unmultiplied(0xd9, 0xcb, 0x9a, 190);
    ui.painter()
        .add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
}

/// The quality: how much the plants may cost. How edges are smoothed is chosen only at start.
fn quality(ui: &mut Ui, controls: &mut Controls, settings: &mut Settings) {
    heading(ui, "Quality");
    let chosen = Quality::ALL
        .iter()
        .position(|&q| q == controls.quality)
        .unwrap_or_default();
    let quality = Quality::ALL[choice(ui, &["Low", "Medium", "High", "Ultra"], chosen)];
    if quality != controls.quality {
        controls.quality = quality;
        settings.set_quality(quality);
    }
    // The panels stay sharp: they are drawn over the scaled-up scene.
    slider(ui, "Resolution", &mut controls.scale, [0.5, 1.0], Unit::Share);
    ui.label(
        egui::RichText::new("Leaf edges: start with --aa or --quality to change them")
            .small()
            .weak(),
    );
    // Pixel art keeps its flat colours: none of these apply to it.
    ui.add_enabled_ui(controls.finish != Finish::Pixel, |ui| {
        toggle(ui, "Sky and fog", &mut settings.sky);
        toggle(ui, "Film look", &mut settings.grade);
        toggle(ui, "Ambient occlusion", &mut settings.occlusion);
    });
}

/// Wind, the time of day, haze and clouds.
fn weather(ui: &mut Ui, controls: &mut Controls, settings: &mut Settings) {
    heading(ui, "Weather");
    slider(
        ui,
        "Wind",
        &mut settings.wind.strength,
        [0.0, 1.5],
        Unit::Share,
    );
    slider(
        ui,
        "Gusts",
        &mut settings.wind.gusts,
        [0.0, 1.0],
        Unit::Share,
    );
    slider(ui, "Detail", &mut settings.detail, [0.25, 2.0], Unit::Share);
    // In thousands, as the slider counts in `u32`.
    let mut thousands = u32::try_from(settings.triangles / 1000).unwrap_or(u32::MAX);
    if widgets::count(ui, "Triangles (thousands)", &mut thousands, [250, 8000]) {
        settings.triangles = u64::from(thousands) * 1000;
    }
    slider(
        ui,
        "Time of day",
        &mut controls.hour,
        [0.0, 24.0],
        Unit::Time,
    );
    toggle(ui, "Time passes", &mut controls.passing);
    slider(
        ui,
        "Sky turned",
        &mut controls.turn,
        [-180.0, 180.0],
        Unit::Angle,
    );
    slider(ui, "Haze", &mut controls.haze, [0.0, 3.0], Unit::Share);
    slider(ui, "Clouds", &mut controls.clouds, [0.0, 1.0], Unit::Share);
    slider(
        ui,
        "Moon (50 % full)",
        &mut controls.moon,
        [0.0, 1.0],
        Unit::Share,
    );
    slider(
        ui,
        "Sunlight",
        &mut controls.sunlight,
        [0.0, 1.5],
        Unit::Share,
    );
    slider(
        ui,
        "Moonlight",
        &mut controls.moonlight,
        [0.0, 8.0],
        Unit::Share,
    );
    toggle(ui, "Tint levels of detail", &mut settings.show_levels);
}
