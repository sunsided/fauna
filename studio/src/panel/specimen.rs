//! Small pictures of species, pressed like in a herbarium: painted from their own textures.

use egui::{
    Color32, ColorImage, Mesh, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use fauna::math::{GOLDEN_ANGLE, TAU, float, index, sin_cos};
use fauna::species::{Habit, Head};
use fauna::{Finish, Species, Textures, texture};
use game_toolkit::prelude::egui;

/// Width and height of the pictures in texels.
const SIZE: usize = 64;

/// The picture of a species.
pub struct Specimen {
    /// Layers of its textures: a leaf, a petal, the middle of a flower.
    layers: Vec<TextureHandle>,
    /// Width of its leaves as a share of their length.
    leaf_width: f32,
    /// How to put the layers together.
    pose: Pose,
}

/// How a picture is put together.
enum Pose {
    /// One leaf or sprig.
    Leaf,
    /// A blossom: number of petals, their width as a share of their length, and the radius of the
    /// middle as a share of the petals' length.
    Blossom(u32, f32, f32),
    /// Blossoms along a stem.
    Spike,
    /// A round patch.
    Patch,
    /// A tuft of blades in the given colours.
    Blades(Color32, Color32),
    /// The top of a mushroom's cap.
    Cap,
}

impl Specimen {
    /// Paint the picture of `species`.
    pub fn new(ctx: &egui::Context, species: &Species) -> Self {
        let textures = Textures::paint(species, Finish::Natural);
        let level = textures.size.ilog2() - 6;
        let texels = SIZE * SIZE * 4;
        let color = &textures.color[index(level)];
        let layers = color
            .chunks_exact(texels)
            .map(|layer| {
                let image = ColorImage::from_rgba_unmultiplied([SIZE, SIZE], layer);
                ctx.load_texture(&species.name, image, TextureOptions::LINEAR)
            })
            .collect();
        let [leaf, shade] = [species.palette.leaf, species.palette.shade].map(|color| {
            let [r, g, b] = color.map(fauna::math::unorm8);
            Color32::from_rgb(r, g, b)
        });
        let pose = match &species.habit {
            Habit::Flower(growth) => match growth.head {
                Head::Rays {
                    petals,
                    length,
                    width,
                    disc,
                    ..
                } => Pose::Blossom(petals.min(24), width / length, disc / length),
                Head::Spike { .. } => Pose::Spike,
            },
            Habit::Moss(_) | Habit::Cactus(_) => Pose::Patch,
            Habit::Mushroom(_) => Pose::Cap,
            Habit::Grass(_) => Pose::Blades(leaf, shade),
            Habit::Branching(_) | Habit::Climber(_) => Pose::Leaf,
        };

        Self {
            layers,
            leaf_width: species.leaf.card_width(),
            pose,
        }
    }

    /// Draw it into `rect`.
    pub fn paint(&self, ui: &Ui, rect: Rect) {
        let center = rect.center();
        let size = rect.height();
        match self.pose {
            Pose::Leaf => {
                let length = size * if self.leaf_width > 0.95 { 0.92 } else { 1.0 };
                let dir = Vec2::angled(-TAU / 4.0 + 0.35);
                self.card(
                    ui,
                    texture::LEAF + 3,
                    center - dir * length * 0.5,
                    dir * length,
                    self.leaf_width,
                );
            }
            Pose::Blossom(petals, width, disc) => {
                let disc = disc.max(0.12);
                let length = size * 0.5 / (1.0 + disc * 0.6);
                for i in 0..petals {
                    let dir = Vec2::angled(
                        float(i)
                            * if petals > 8 {
                                GOLDEN_ANGLE
                            } else {
                                TAU / float(petals)
                            },
                    );
                    self.card(
                        ui,
                        texture::PETAL,
                        center + dir * length * disc * 0.5,
                        dir * length,
                        width,
                    );
                }
                let dir = vec2(0.0, -2.0 * disc * length);
                self.card(ui, texture::DISC, center - dir * 0.5, dir, 1.0);
            }
            Pose::Spike => self.spike(ui, rect),
            Pose::Patch => patch(ui, rect, &self.layers[0]),
            Pose::Cap => patch(ui, rect, &self.layers[usize::from(texture::CAP)]),
            Pose::Blades(leaf, shade) => blades(ui, rect, [leaf, shade]),
        }
    }

    /// Draw one layer as a card from `base` along `along`, `width` times as wide as long.
    fn card(&self, ui: &Ui, layer: u8, base: Pos2, along: Vec2, width: f32) {
        let Some(texture) = self.layers.get(usize::from(layer)) else {
            return;
        };
        let side = along.rot90() * width * 0.5;
        let mut mesh = Mesh::with_texture(texture.id());
        for (pos, uv) in [
            (base - side, pos2(0.0, 0.0)),
            (base + side, pos2(1.0, 0.0)),
            (base + along + side, pos2(1.0, 1.0)),
            (base + along - side, pos2(0.0, 1.0)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv,
                color: Color32::WHITE,
            });
        }
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        ui.painter().add(mesh);
    }

    /// Blossoms along a stem.
    fn spike(&self, ui: &Ui, rect: Rect) {
        let at = |t: f32| pos2(rect.center().x, rect.bottom() - rect.height() * t);
        let stroke = egui::Stroke::new(1.5, Color32::from_rgb(0x7c, 0x94, 0x68));
        ui.painter().line_segment([at(0.0), at(0.95)], stroke);
        for i in 0..18_u32 {
            let t = float(i) / 18.0;
            let (side, _) = sin_cos(float(i) * GOLDEN_ANGLE);
            let dir = vec2(side * 0.8, -0.8) * rect.height() * 0.19 * (1.0 - 0.4 * t);
            self.card(ui, texture::PETAL, at(0.36 + 0.56 * t), dir, 0.7);
        }
    }
}

/// A round piece of the texture.
fn patch(ui: &Ui, rect: Rect, texture: &TextureHandle) {
    let mut mesh = Mesh::with_texture(texture.id());
    let mut add = |dir: Vec2| {
        let pos = rect.center() + dir * rect.height() * 0.46;
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: (dir * 0.25 + vec2(0.5, 0.5)).to_pos2(),
            color: Color32::WHITE,
        });
    };
    add(Vec2::ZERO);
    for i in 0..28_u32 {
        let (bump, _) = sin_cos(float(i) * 2.3);
        add(Vec2::angled(float(i) / 28.0 * TAU) * (0.93 + 0.07 * bump));
    }
    mesh.indices = (0..28).flat_map(|i| [0, 1 + i, 1 + (i + 1) % 28]).collect();
    ui.painter().add(mesh);
}

/// A tuft of curved blades.
fn blades(ui: &Ui, rect: Rect, [leaf, shade]: [Color32; 2]) {
    let foot = rect.center_bottom();
    for i in 0..9_u32 {
        let tilt = (float(i) - 4.0) / 4.0;
        let (shift, _) = sin_cos(float(i) * 2.1);
        let height = rect.height() * (0.95 - 0.35 * tilt * tilt + 0.06 * shift);
        let points = [0.0, 0.25, 0.5, 0.75, 1.0_f32].map(|t| {
            foot + vec2(
                tilt * rect.width() * (0.10 + 0.36 * t * t),
                -height * t * (1.0 - 0.12 * t * tilt.abs()),
            )
        });
        for (k, piece) in (0..).zip(points.windows(2)) {
            let width = 2.6 - 0.55 * float(k);
            let color = shade.lerp_to_gamma(leaf, 0.3 + 0.2 * float(k));
            ui.painter()
                .line_segment([piece[0], piece[1]], egui::Stroke::new(width, color));
        }
    }
}
