//! The sliders for a species.

use egui::Ui;
use fauna::Species;
use fauna::species::{
    Bark, BarkKind, Branching, Cactus, Climber, Crown, Flower, Foliage, Grass, Habit, Head, Leaf,
    LeafShape, Level, Moss, Mushroom, Wind,
};
use game_toolkit::prelude::egui;

use super::widgets::{Unit, choice, color, count, heading, slider, toggle};

/// All settings of `species`.
pub fn show(ui: &mut Ui, species: &mut Species) {
    match &mut species.habit {
        Habit::Branching(growth) => branching(ui, growth),
        Habit::Flower(growth) => flower(ui, growth),
        Habit::Climber(growth) => climber(ui, growth),
        Habit::Moss(growth) => moss(ui, growth),
        Habit::Grass(growth) => grass(ui, growth),
        Habit::Mushroom(growth) => mushroom(ui, growth),
        Habit::Cactus(growth) => cactus(ui, growth),
    }
    let has_leaves = !matches!(
        species.habit,
        Habit::Moss(_) | Habit::Grass(_) | Habit::Mushroom(_) | Habit::Cactus(_)
    );
    if has_leaves {
        leaf(ui, &mut species.leaf);
    }
    if has_leaves || matches!(species.habit, Habit::Mushroom(_) | Habit::Cactus(_)) {
        bark(ui, &mut species.bark);
    }
    colors(ui, species);
    if !matches!(
        species.habit,
        Habit::Moss(_) | Habit::Mushroom(_) | Habit::Cactus(_)
    ) {
        wind(ui, &mut species.wind, has_leaves);
    }
}

/// Trees and bushes.
fn branching(ui: &mut Ui, growth: &mut Branching) {
    heading(ui, "Shape");
    slider(ui, "Height", &mut growth.height, [0.3, 25.0], Unit::Length);
    slider(
        ui,
        "Trunk radius",
        &mut growth.radius,
        [0.005, 0.8],
        Unit::Length,
    );
    slider(
        ui,
        "Flare at the foot",
        &mut growth.flare,
        [0.0, 1.5],
        Unit::Share,
    );
    count(ui, "Trunks", &mut growth.trunks, [1, 24]);
    slider(ui, "Lean", &mut growth.lean, [0.0, 70.0], Unit::Angle);
    let crowns = [
        Crown::Column,
        Crown::Round,
        Crown::Dome,
        Crown::Cone,
        Crown::Vase,
    ];
    let chosen = crowns.iter().position(|c| *c == growth.crown).unwrap_or(0);
    growth.crown = crowns[choice(ui, &["Column", "Round", "Dome", "Cone", "Vase"], chosen)];

    for (i, level) in growth.levels.iter_mut().enumerate() {
        ui.push_id(i, |ui| match i {
            0 => {
                slider(
                    ui,
                    "Crooked trunk",
                    &mut level.gnarl,
                    [0.0, 40.0],
                    Unit::Angle,
                );
            }
            1 => branches(ui, "Branches", level),
            _ => branches(ui, "Twigs", level),
        });
    }
    foliage(ui, &mut growth.foliage);
}

/// One generation of branches.
fn branches(ui: &mut Ui, name: &str, level: &mut Level) {
    heading(ui, name);
    count(ui, "Number", &mut level.count, [0, 140]);
    slider(ui, "Length", &mut level.length, [0.05, 1.2], Unit::Share);
    slider(ui, "Start", &mut level.start, [0.0, 0.98], Unit::Share);
    slider(
        ui,
        "Lowest angle",
        &mut level.angle,
        [5.0, 130.0],
        Unit::Angle,
    );
    slider(
        ui,
        "Highest angle",
        &mut level.angle_top,
        [5.0, 130.0],
        Unit::Angle,
    );
    slider(
        ui,
        "Rise or droop",
        &mut level.lift,
        [-6.0, 2.0],
        Unit::Number,
    );
    slider(
        ui,
        "Crookedness",
        &mut level.gnarl,
        [0.0, 40.0],
        Unit::Angle,
    );
    slider(ui, "Thickness", &mut level.radius, [0.05, 1.0], Unit::Share);
}

/// Where leaves grow.
fn foliage(ui: &mut Ui, foliage: &mut Foliage) {
    heading(ui, "Foliage");
    count(ui, "Leaves per twig", &mut foliage.count, [0, 90]);
    slider(
        ui,
        "Leaf size",
        &mut foliage.size,
        [0.02, 1.2],
        Unit::Length,
    );
    slider(ui, "Angle", &mut foliage.angle, [5.0, 110.0], Unit::Angle);
    slider(
        ui,
        "Turn to the sky",
        &mut foliage.skyward,
        [0.0, 1.0],
        Unit::Share,
    );
}

/// Flowers.
fn flower(ui: &mut Ui, growth: &mut Flower) {
    heading(ui, "Shape");
    count(ui, "Stems", &mut growth.stems, [1, 60]);
    slider(ui, "Height", &mut growth.height, [0.05, 3.0], Unit::Length);
    slider(ui, "Lean", &mut growth.lean, [0.0, 50.0], Unit::Angle);
    slider(
        ui,
        "Crookedness",
        &mut growth.gnarl,
        [0.0, 20.0],
        Unit::Angle,
    );
    count(ui, "Leaves at the foot", &mut growth.rosette, [0, 60]);
    count(ui, "Leaves per stem", &mut growth.leaves, [0, 30]);
    slider(
        ui,
        "Leaf size",
        &mut growth.leaf_size,
        [0.01, 0.6],
        Unit::Length,
    );
    heading(ui, "Blossom");
    match &mut growth.head {
        Head::Rays {
            petals,
            rows,
            length,
            width,
            open,
            disc,
            nod,
        } => {
            count(ui, "Petals", petals, [1, 80]);
            count(ui, "Rows", rows, [1, 5]);
            slider(ui, "Petal length", length, [0.005, 0.3], Unit::Length);
            slider(ui, "Petal width", width, [0.002, 0.2], Unit::Length);
            slider(ui, "Open", open, [0.0, 110.0], Unit::Angle);
            slider(ui, "Middle", disc, [0.0, 0.25], Unit::Length);
            slider(ui, "Nod", nod, [0.0, 120.0], Unit::Angle);
        }
        Head::Spike {
            blossoms,
            size,
            share,
        } => {
            count(ui, "Blossoms", blossoms, [1, 120]);
            slider(ui, "Blossom size", size, [0.002, 0.08], Unit::Length);
            slider(ui, "Part of the stem", share, [0.05, 1.0], Unit::Share);
        }
    }
}

/// Climbers.
fn climber(ui: &mut Ui, growth: &mut Climber) {
    heading(ui, "Growth");
    count(ui, "Shoots", &mut growth.shoots, [1, 16]);
    slider(ui, "Length", &mut growth.length, [0.2, 15.0], Unit::Length);
    slider(ui, "Climb", &mut growth.climb, [0.0, 2.0], Unit::Number);
    slider(ui, "Wander", &mut growth.wander, [0.0, 60.0], Unit::Angle);
    slider(
        ui,
        "Branching",
        &mut growth.branching,
        [0.0, 0.4],
        Unit::Share,
    );
    slider(
        ui,
        "Stem radius",
        &mut growth.radius,
        [0.002, 0.06],
        Unit::Length,
    );
    count(ui, "Crowding", &mut growth.crowding, [1, 12]);
    toggle(ui, "Hangs where it has no hold", &mut growth.hang);
    heading(ui, "Foliage");
    slider(
        ui,
        "Leaf size",
        &mut growth.leaf_size,
        [0.02, 1.0],
        Unit::Length,
    );
    slider(
        ui,
        "Size of young leaves",
        &mut growth.leaf_young,
        [0.05, 1.0],
        Unit::Share,
    );
    slider(
        ui,
        "Leaf distance",
        &mut growth.internode,
        [0.02, 0.4],
        Unit::Length,
    );
    slider(
        ui,
        "Leaf stalk",
        &mut growth.petiole,
        [0.0, 0.9],
        Unit::Length,
    );
    slider(
        ui,
        "Aerial roots",
        &mut growth.roots,
        [0.0, 1.0],
        Unit::Share,
    );
}

/// Moss.
fn moss(ui: &mut Ui, growth: &mut Moss) {
    heading(ui, "Growth");
    slider(
        ui,
        "Patch radius",
        &mut growth.radius,
        [0.05, 1.2],
        Unit::Length,
    );
    slider(ui, "Cover", &mut growth.cover, [0.0, 1.0], Unit::Share);
    slider(ui, "Strands", &mut growth.pile, [0.002, 0.05], Unit::Length);
    slider(
        ui,
        "Cushion height",
        &mut growth.cushion,
        [0.0, 0.2],
        Unit::Length,
    );
    slider(
        ui,
        "Cushion size",
        &mut growth.cushion_size,
        [0.04, 0.6],
        Unit::Length,
    );
    slider(
        ui,
        "Turn to the sky",
        &mut growth.skyward,
        [0.0, 1.0],
        Unit::Share,
    );
}

/// Grass.
fn grass(ui: &mut Ui, growth: &mut Grass) {
    heading(ui, "Growth");
    slider(
        ui,
        "Blades per m²",
        &mut growth.density,
        [10.0, 4000.0],
        Unit::Count,
    );
    slider(ui, "Height", &mut growth.height, [0.02, 3.0], Unit::Length);
    slider(
        ui,
        "Uneven height",
        &mut growth.height_spread,
        [0.0, 1.0],
        Unit::Share,
    );
    slider(
        ui,
        "Blade width",
        &mut growth.width,
        [0.002, 0.05],
        Unit::Length,
    );
    slider(ui, "Bend", &mut growth.bend, [0.0, 1.0], Unit::Share);
    slider(ui, "Tufts", &mut growth.clumping, [0.0, 1.0], Unit::Share);
}

/// The outline of the leaves.
fn leaf(ui: &mut Ui, leaf: &mut Leaf) {
    heading(ui, "Leaf");
    match &mut leaf.shape {
        LeafShape::Oval { widest, teeth } => {
            slider(ui, "Widest at", widest, [0.1, 0.9], Unit::Share);
            count(ui, "Teeth", teeth, [0, 24]);
        }
        LeafShape::Lobed { lobes, depth } | LeafShape::Palmate { lobes, depth } => {
            count(ui, "Lobes", lobes, [1, 9]);
            slider(ui, "Depth of the cuts", depth, [0.0, 0.95], Unit::Share);
        }
        LeafShape::Split { splits } => {
            count(ui, "Splits", splits, [1, 10]);
        }
        LeafShape::Needles { count: needles } => {
            count(ui, "Needles", needles, [4, 60]);
        }
    }
    slider(ui, "Width", &mut leaf.width, [0.03, 1.4], Unit::Share);
    count(ui, "Leaves per sprig", &mut leaf.sprig, [1, 30]);
    slider(ui, "Fold", &mut leaf.fold, [0.0, 1.0], Unit::Share);
    slider(ui, "Droop", &mut leaf.droop, [0.0, 1.0], Unit::Share);
}

/// The look of the stems.
fn bark(ui: &mut Ui, bark: &mut Bark) {
    heading(ui, "Bark");
    let kinds = [
        BarkKind::Furrowed,
        BarkKind::Papery,
        BarkKind::Scaly,
        BarkKind::Ringed,
        BarkKind::Smooth,
        BarkKind::Spiny,
    ];
    let chosen = kinds.iter().position(|k| *k == bark.kind).unwrap_or(0);
    let names = ["Cracks", "Paper", "Scales", "Rings", "Plain", "Spines"];
    bark.kind = kinds[choice(ui, &names, chosen)];
    color(ui, "Light", &mut bark.light);
    color(ui, "Dark", &mut bark.dark);
    slider(ui, "Moss", &mut bark.moss, [0.0, 1.0], Unit::Share);
}

/// Mushrooms.
fn mushroom(ui: &mut Ui, growth: &mut Mushroom) {
    heading(ui, "Shape");
    count(ui, "Mushrooms", &mut growth.count, [1, 30]);
    slider(ui, "Clump", &mut growth.spread, [0.0, 0.6], Unit::Length);
    slider(ui, "Height", &mut growth.height, [0.01, 0.4], Unit::Length);
    slider(
        ui,
        "Size differences",
        &mut growth.size_spread,
        [0.0, 0.8],
        Unit::Share,
    );
    slider(
        ui,
        "Stalk radius",
        &mut growth.radius,
        [0.002, 0.05],
        Unit::Length,
    );
    slider(
        ui,
        "Cap radius",
        &mut growth.cap,
        [0.005, 0.2],
        Unit::Length,
    );
    slider(ui, "Cap height", &mut growth.rise, [-0.8, 1.5], Unit::Share);
    slider(ui, "Lean", &mut growth.lean, [0.0, 45.0], Unit::Angle);
    slider(ui, "Spots", &mut growth.spots, [0.0, 1.0], Unit::Share);
}

/// Cacti.
fn cactus(ui: &mut Ui, growth: &mut Cactus) {
    heading(ui, "Shape");
    slider(ui, "Height", &mut growth.height, [0.1, 15.0], Unit::Length);
    slider(
        ui,
        "Height differences",
        &mut growth.height_spread,
        [0.0, 0.8],
        Unit::Share,
    );
    slider(ui, "Radius", &mut growth.radius, [0.02, 0.6], Unit::Length);
    slider(ui, "Swell", &mut growth.swell, [0.0, 0.5], Unit::Share);
    count(ui, "Ribs", &mut growth.ribs, [0, 40]);
    slider(ui, "Grooves", &mut growth.groove, [0.0, 0.5], Unit::Share);
    slider(ui, "Lean", &mut growth.lean, [0.0, 30.0], Unit::Angle);
    heading(ui, "Arms");
    count(ui, "Arms", &mut growth.arms, [0, 16]);
    let [low, high] = &mut growth.arm_place;
    slider(ui, "Lowest", low, [0.0, 1.0], Unit::Share);
    slider(ui, "Highest", high, [0.0, 1.0], Unit::Share);
    slider(
        ui,
        "Thickness",
        &mut growth.arm_radius,
        [0.2, 1.0],
        Unit::Share,
    );
    slider(
        ui,
        "Length",
        &mut growth.arm_length,
        [0.0, 1.0],
        Unit::Share,
    );
}

/// The colours.
fn colors(ui: &mut Ui, species: &mut Species) {
    if matches!(species.habit, Habit::Cactus(_)) {
        // Its colours are those of the bark.
        return;
    }
    heading(ui, "Colours");
    let palette = &mut species.palette;
    if matches!(species.habit, Habit::Mushroom(_)) {
        color(ui, "Cap", &mut palette.petal);
        color(ui, "Rim of the cap", &mut palette.petal_base);
        color(ui, "Spots", &mut palette.accent);
        color(ui, "Gills", &mut palette.disc);
        return;
    }
    color(ui, "Leaves in the light", &mut palette.leaf);
    color(ui, "Leaves in the shade", &mut palette.shade);
    color(ui, "Turning leaves", &mut palette.accent);
    slider(
        ui,
        "How many turn",
        &mut palette.accent_share,
        [0.0, 1.0],
        Unit::Share,
    );
    if matches!(species.habit, Habit::Flower(_)) {
        color(ui, "Petals", &mut palette.petal);
        color(ui, "Base of the petals", &mut palette.petal_base);
        color(ui, "Middle", &mut palette.disc);
    }
}

/// How it moves.
fn wind(ui: &mut Ui, wind: &mut Wind, has_leaves: bool) {
    heading(ui, "In the wind");
    slider(ui, "Sway", &mut wind.sway, [0.0, 1.0], Unit::Share);
    if has_leaves {
        slider(ui, "Branches", &mut wind.branch, [0.0, 1.0], Unit::Share);
        slider(ui, "Flutter", &mut wind.flutter, [0.0, 1.0], Unit::Share);
    }
}
