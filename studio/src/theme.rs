//! The look of the panels: sheets of a herbarium. Cotton paper, green-black ink, mounting tape and
//! the red of a sealing wax.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use game_toolkit::prelude::egui;

/// The sheets.
pub const PAPER: Color32 = Color32::from_rgb(0xf3, 0xee, 0xe0);
/// Sunken parts of a sheet.
pub const PAPER_DEEP: Color32 = Color32::from_rgb(0xe4, 0xdc, 0xc8);
/// Labels on a sheet.
pub const LABEL: Color32 = Color32::from_rgb(0xfc, 0xf9, 0xf1);
/// Edges of paper.
pub const EDGE: Color32 = Color32::from_rgb(0xbf, 0xb3, 0x98);
/// Text.
pub const INK: Color32 = Color32::from_rgb(0x1f, 0x2b, 0x22);
/// Less important text.
pub const INK_SOFT: Color32 = Color32::from_rgb(0x5b, 0x63, 0x52);
/// What is chosen, and filled parts of sliders.
pub const MOSS: Color32 = Color32::from_rgb(0x3f, 0x66, 0x38);
/// The same under the pointer.
pub const MOSS_LIGHT: Color32 = Color32::from_rgb(0x5a, 0x85, 0x4e);
/// The main button, and what has the keyboard focus.
pub const WAX: Color32 = Color32::from_rgb(0xa9, 0x33, 0x2b);
/// The main button under the pointer.
pub const WAX_LIGHT: Color32 = Color32::from_rgb(0xc1, 0x47, 0x3c);

/// The colours of the levels of detail, like in the tinted view.
pub const LEVELS: [Color32; 4] = [
    Color32::from_rgb(0x4c, 0x9a, 0x54),
    Color32::from_rgb(0xd6, 0xa3, 0x2c),
    Color32::from_rgb(0xcf, 0x63, 0x2d),
    Color32::from_rgb(0x9a, 0x44, 0x8c),
];

/// The family for names of plants and headings.
const ITALIC: &str = "italic";
/// The family for buttons.
const BOLD: &str = "bold";

/// Plain text.
pub const fn plain(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Bold text.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// The handwriting of the herbarium, for names and headings.
pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ITALIC.into()))
}

/// Install fonts and colours.
pub fn install(ctx: &egui::Context) {
    let files: [(&str, FontFamily, &'static [u8]); 3] = [
        (
            "sans",
            FontFamily::Proportional,
            include_bytes!("../assets/fonts/AlegreyaSans-Regular.ttf"),
        ),
        (
            BOLD,
            FontFamily::Name(BOLD.into()),
            include_bytes!("../assets/fonts/AlegreyaSans-Bold.ttf"),
        ),
        (
            ITALIC,
            FontFamily::Name(ITALIC.into()),
            include_bytes!("../assets/fonts/Alegreya-Italic.ttf"),
        ),
    ];
    let mut fonts = FontDefinitions::empty();
    for (name, family, bytes) in files {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts.families.insert(family, vec![name.to_owned()]);
    }
    fonts
        .families
        .insert(FontFamily::Monospace, vec!["sans".to_owned()]);
    ctx.set_fonts(fonts);

    ctx.set_visuals(visuals());
    ctx.all_styles_mut(|style| {
        for font in style.text_styles.values_mut() {
            *font = plain(15.0);
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            ..egui::style::ScrollStyle::thin()
        };
    });
}

/// The colours of egui's own widgets.
fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(INK);
    visuals.panel_fill = PAPER;
    visuals.window_fill = PAPER;
    visuals.window_stroke = Stroke::new(1.0, EDGE);
    visuals.window_corner_radius = CornerRadius::same(3);
    visuals.extreme_bg_color = LABEL;
    visuals.selection.bg_fill = MOSS.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, INK);
    visuals.widgets.inactive.bg_fill = EDGE;
    visuals.widgets.inactive.weak_bg_fill = PAPER_DEEP;
    visuals.widgets.hovered.weak_bg_fill = LABEL;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, MOSS);
    visuals.widgets.active.weak_bg_fill = LABEL;

    visuals
}
