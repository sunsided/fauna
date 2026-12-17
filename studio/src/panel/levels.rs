//! The panel for levels of detail: which one is shown, what it costs, and from what distance.

use egui::{Align2, CursorIcon, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use fauna::math::{count, float};
use fauna::render::Settings;
use game_toolkit::prelude::egui;

use super::{Status, widgets};
use crate::theme;

/// The distances that the ruler shows, in metres.
const RANGE: [f32; 2] = [0.1, 250.0];

/// Show the panel.
pub fn show(ui: &mut Ui, settings: &mut Settings, status: &Status, distance: &mut f32) {
    buttons(ui, settings, status);
    ui.add_space(4.0);
    ruler(ui, status, distance);
}

/// A button for each level, and one to choose by distance, with what is drawn now at the right.
fn buttons(ui: &mut Ui, settings: &mut Settings, status: &Status) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if level(ui, "By distance", None, settings.level.is_none()) {
            settings.level = None;
        }
        for (i, &triangles) in status.triangles.iter().enumerate() {
            let is_picture = i == fauna::mesh::LEVELS;
            let name = if is_picture {
                "Picture".into()
            } else {
                format!("{} ▲", thousands(triangles.into()))
            };
            if level(ui, &name, Some(i), settings.level == Some(i)) {
                settings.level = Some(i);
            }
        }

        let drawn = &status.stats;
        let total = drawn.triangles.iter().sum::<u64>() + drawn.blade_triangles;
        let text = match status.growth {
            Some([done, all]) => format!(
                "Growing the land: {done} of {all}  ·  {:.0} fps",
                status.fps
            ),
            None => format!(
                "{} triangles drawn  ·  {:.0} fps",
                thousands(total),
                status.fps
            ),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let room = ui.available_width();
            let galley = ui
                .painter()
                .layout_no_wrap(text, theme::plain(14.0), theme::INK_SOFT);
            if galley.size().x < room {
                let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                ui.painter().galley(rect.min, galley, theme::INK_SOFT);
            }
        });
    });
}

/// A button for a level of detail. Returns whether it was clicked.
fn level(ui: &mut Ui, name: &str, number: Option<usize>, chosen: bool) -> bool {
    let font = theme::bold(14.0);
    let text = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font.clone(), theme::INK);
    let dot = if number.is_some() { 16.0 } else { 0.0 };
    let (rect, response) =
        ui.allocate_exact_size(vec2(text.size().x + 22.0 + dot, 26.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, name));
    let fill = if chosen {
        theme::MOSS
    } else if response.hovered() {
        theme::LABEL
    } else {
        theme::PAPER_DEEP
    };
    let ink = if chosen { theme::LABEL } else { theme::INK };
    ui.painter().rect_filled(rect, 2, fill);
    if let Some(i) = number {
        let at = pos2(rect.left() + 15.0, rect.center().y);
        ui.painter().circle(
            at,
            5.0,
            theme::LEVELS[i.min(3)],
            Stroke::new(1.0, theme::LABEL),
        );
    }
    let at = rect.right_center() - vec2(11.0, 0.0);
    ui.painter().text(at, Align2::RIGHT_CENTER, name, font, ink);
    widgets::focus_ring(ui, &response, rect);

    response.clicked()
}

/// A ruler of distances that shows where each level begins. Dragging it moves the camera.
fn ruler(ui: &mut Ui, status: &Status, distance: &mut f32) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::ResizeHorizontal);
    let [low, high] = RANGE.map(f32::ln);
    let place = |d: f32| {
        rect.left() + rect.width() * ((d.max(1e-3).ln() - low) / (high - low)).clamp(0.0, 1.0)
    };
    if let Some(pointer) = response.interact_pointer_pos() {
        let t = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        *distance = (low + (high - low) * t).exp();
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            f32::from(i.key_pressed(egui::Key::ArrowRight))
                - f32::from(i.key_pressed(egui::Key::ArrowLeft))
        });
        *distance *= 1.1_f32.powf(step);
    }
    response
        .widget_info(|| WidgetInfo::slider(true, f64::from(*distance), "Distance of the camera"));

    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 8.0));
    scale(ui, bar, &status.switches, &place);

    let painter = ui.painter();
    let x = place(*distance);
    let knob = Rect::from_center_size(pos2(x, bar.center().y), vec2(5.0, 18.0));
    painter.rect_filled(knob, 2, theme::INK);
    painter.rect_stroke(
        knob,
        2,
        Stroke::new(1.0, theme::LABEL),
        egui::StrokeKind::Outside,
    );
    widgets::focus_ring(ui, &response, rect);
}

/// The scale of the ruler: where each level of detail is shown, and some distances.
fn scale(ui: &Ui, bar: Rect, switches: &[f32], place: &impl Fn(f32) -> f32) {
    let painter = ui.painter();
    painter.rect_filled(bar, 2, theme::PAPER_DEEP);
    let mut from = bar.left();
    for (i, &switch) in switches.iter().enumerate() {
        let to = place(switch);
        let part = Rect::from_min_max(pos2(from, bar.top()), pos2(to, bar.bottom()));
        painter.rect_filled(part, 2, theme::LEVELS[i.min(3)].gamma_multiply(0.85));
        from = to;
    }
    for mark in [0.1, 1.0, 10.0, 100.0_f32] {
        let x = place(mark);
        painter.line_segment(
            [pos2(x, bar.bottom()), pos2(x, bar.bottom() + 4.0)],
            Stroke::new(1.0, theme::INK_SOFT),
        );
        let label = if mark < 1.0 {
            "10 cm".into()
        } else {
            format!("{mark:.0} m")
        };
        let anchor = if mark < 1.0 {
            Align2::LEFT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            pos2(x, bar.bottom() + 4.0),
            anchor,
            label,
            theme::plain(12.0),
            theme::INK_SOFT,
        );
    }
}

/// `n` with a thin space between groups of three digits.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }

    text
}

/// The distance at which something `size` metres high has `pixels` on a screen `height` high.
pub fn distance_for(pixels: f32, size: f32, height: u32) -> f32 {
    let focal = 1.0 / (crate::orbit::Orbit::FOV_Y * 0.5).tan();

    size * focal * float(count(height as usize)) * 0.5 / pixels.max(1e-3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped() {
        assert_eq!(thousands(12), "12");
        assert_eq!(thousands(1_234_567), "1\u{a0}234\u{a0}567");
    }
}
